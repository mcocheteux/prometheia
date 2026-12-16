import test from 'node:test';
import assert from 'node:assert/strict';
import { captureBookmark, duplicatePairs, duplicateResolution, mergeLibrary, pdfResults, sourceLink } from './research-ui.js';
import { formatSearchPassage, projectExport } from './project-export.js';
import { readerPageStatus } from './reading-ui.js';

const reference = (id, fields = {}) => ({
  id, kind: 'journalArticle', title: 'Findings in spatial memory', fields,
  authors: ['L. Anders'], creators: [], attachments: [{ id: id + '-pdf' }],
  notes: [{ id: id + '-note' }], annotations: [], collections: [id + '-collection'], tags: [], starred: false,
});

test('duplicate review combines sources while preserving the original attachment owner', () => {
  const first = reference('a', { DOI: 'https://doi.org/10.1000/EXAMPLE', date: '2025' });
  const second = reference('b', { DOI: '10.1000/example', date: '2025' });
  assert.equal(duplicatePairs([first, second])[0].reason, 'Same DOI');
  const [combined] = mergeLibrary([first, second], { b: 'a' });
  assert.deepEqual(combined.attachments[1], { id: 'b-pdf', sourceReference: 'b' });
  assert.equal(combined.notes.length, 2);
  assert.deepEqual(combined.collections, ['a-collection', 'b-collection']);
  assert.equal(first.attachments.length, 1);
  assert.deepEqual(duplicatePairs([first, reference('c', { DOI: '10.1000/different', date: '2025' })]), []);
});

test('duplicate resolution chooses a useful keeper consistently and preserves existing merges', () => {
  const first = reference('a', { DOI: 'https://doi.org/10.1000/SPATIAL' });
  const second = { ...reference('b', { DOI: '10.1000/spatial', date: '2025' }),
    attachments: [{ id: 'pdf', available: true }] };
  const third = reference('c', { DOI: '10.1000/spatial' });
  for (const refs of [[first, second, third], [third, first, second]]) {
    const { groups, review } = duplicateResolution(refs);
    assert.equal(review, 0);
    assert.equal(groups[0].keeper.id, second.id);
    assert.deepEqual(groups[0].copies.map(item => item.id), ['a', 'c']);
  }
  const { groups } = duplicateResolution([first, second, third], { c: 'a' });
  assert.equal(groups[0].keeper.id, 'a');
  assert.deepEqual(groups[0].copies.map(item => item.id), ['b']);
});

test('duplicate resolution skips conflicting identifiers and weak bridges', () => {
  const plain = reference('a', { date: '2025' });
  const left = reference('b', { date: '2025', DOI: '10.1000/spatial' });
  const right = reference('c', { date: '2025', DOI: '10.1000/other' });
  const bridge = { ...reference('d', { date: '2025', DOI: '10.1000/spatial' }), title: 'Optical channel calibration' };
  assert.deepEqual(duplicateResolution([plain, left, right]), { groups: [], review: 1 });
  assert.deepEqual(duplicateResolution([plain, left, bridge]), { groups: [], review: 1 });
  const missingAuthor = { ...reference('e', { date: '2025' }), authors: [] };
  assert.deepEqual(duplicateResolution([plain, left, missingAuthor]), { groups: [], review: 1 });
  assert.deepEqual(duplicateResolution([reference('g'), reference('h')]), { groups: [], review: 1 });
});

test('duplicate resolution accepts complete matching publication details without a DOI', () => {
  const first = reference('a', { date: '2025-03', publicationTitle: 'Research Methods' });
  const second = { ...reference('b', { date: '2025' }), title: 'Findings in Spatial Memory.' };
  const { groups, review } = duplicateResolution([first, second]);
  assert.equal(review, 0);
  assert.equal(groups[0].keeper.id, first.id);
  assert.equal(groups[0].reason, 'Same title, authors and year');
  const conflict = { ...second, fields: { ...second.fields, publicationTitle: 'A different journal' } };
  assert.deepEqual(duplicateResolution([first, conflict]), { groups: [], review: 1 });
});

test('copied source links round trip physical pages and PDF rectangles', () => {
  const link = new URL(sourceLink('zotero:ABC', 17, [[5, 6, 8, 10]]));
  assert.equal(link.protocol, 'prometheia:');
  assert.equal(link.searchParams.get('attachment'), 'zotero:ABC');
  assert.equal(link.searchParams.get('page'), '17');
  assert.deepEqual(JSON.parse(link.searchParams.get('rects')), [[5, 6, 8, 10]]);
  assert.match(captureBookmark(), /^javascript:/);
});

test('reader status keeps the physical page when printed labels arrive', () => {
  const page = { page: 2, pdf: { numPages: 12 } };
  assert.equal(readerPageStatus(page), 'Page 2 of 12');
  assert.equal(readerPageStatus({ ...page, labels: ['i', 'ii'] }), 'Page 2 of 12 · ii');
  assert.equal(readerPageStatus({ ...page, labels: ['1', '2'] }), 'Page 2 of 12');
});

test('copied search passages escape Markdown and include the exact page, citation key, and OCR label', () => {
  const item = { ...reference('a', { DOI: '10.1000/SPATIAL' }), title: 'Sensor [v2]' };
  const hit = { attachment: 'a-pdf', page: 17, excerpt: ' … <sample> *matched*\ncontinued … ', ocr: true };
  assert.equal(formatSearchPassage(hit, item, 'paper/sensor-2'),
    '>  … &lt;sample&gt; \\*matched\\*\n> continued … \n\n' +
    '[Sensor \\[v2\\] · PDF p. 17](prometheia://open?attachment=a-pdf&page=17) · ' +
    '[@{paper/sensor-2}, p. 17] · [DOI](https://doi.org/10.1000/spatial) · OCR excerpt');
  assert.equal(formatSearchPassage({ ...hit, title: 'Field paper', ocr: false }, null, null).split('\n').at(-1),
    '[Field paper · PDF p. 17](prometheia://open?attachment=a-pdf&page=17)');
});

test('opening and copying a PDF search result use separate controls for the same page', () => {
  const html = pdfResults({ query: 'sensor', pdfSearch: { hits: [{
    attachment: 'file-"a', page: 2, paperPosition: 1, title: 'A & B', excerpt: '<script> fixture', ocr: false,
  }], matchMode: 'all' } }, null, []);
  assert.match(html, /data-desktop="open-pdf-hit" data-value="file-&quot;a" data-page="2"[\s\S]*?<\/button>\s*<button[^>]*data-desktop="copy-pdf-hit" data-value="file-&quot;a" data-page="2"/);
  assert.match(html, /aria-label="Copy with citation for A &amp; B, PDF page 2"/);
  assert.ok(html.includes('&lt;script&gt; fixture') && !html.includes('<script>'));
});

test('project report keeps figure paths, source pages, and unambiguous bibliography keys', () => {
  const first = { ...reference('a', { DOI: '10.1000/SPATIAL' }), title: 'Sensor [v2]' };
  const second = reference('b', { url: 'javascript:example()' });
  const result = projectExport('Field notes <north>', {
    clips: [[7, { attachment: 'a-pdf', page: 2, rects: [[5, 6, 8, 10]], text: 'Line 1\nLine 2', image: 'fig' }]],
    evidence: [[1, { attachment: 'a-pdf', page: 4, method: 'A | B', sample: 'N = 10', finding: 'One\nTwo', limitation: '' }],
      [2, { attachment: 'b-pdf', page: 1, method: '', sample: '', finding: 'Follow-up', limitation: 'Short duration' }]],
  }, [first, second], item => 'key-' + item.id);
  assert.deepEqual(result.figures, [7]);
  assert.deepEqual(result.sources, [first, second]);
  assert.deepEqual(result.keys, { a: 'key-a', b: 'key-b' });
  assert.match(result.markdown, /bibliography: references\.bib/);
  assert.ok(result.markdown.includes('# Field notes &lt;north&gt;'));
  assert.ok(result.markdown.includes('figures/clip-7.jpg'));
  assert.ok(result.markdown.includes('> Line 1\n> Line 2'));
  assert.ok(result.markdown.includes('[@{key-a}, p. 2]'));
  assert.ok(result.markdown.includes('[@{key-a}, p. 4]'));
  assert.ok(result.markdown.includes('prometheia://open?attachment=a-pdf&page=2&rects='));
  assert.ok(result.markdown.includes('[DOI](https://doi.org/10.1000/spatial)'));
  assert.ok(result.markdown.includes('A \\| B'));
  assert.ok(result.markdown.includes('One<br>Two'));
  assert.ok(!result.markdown.includes('javascript:'));
});
