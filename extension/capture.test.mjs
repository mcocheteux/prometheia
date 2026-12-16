import assert from 'node:assert/strict';
import { test } from 'node:test';
import { capturePage } from './capture.mjs';
import { captureBookmark } from '../research-ui.js';

function documentFixture(metadata = [], structured = []) {
  const nodes = metadata.map(([name, content]) => ({ name, content, getAttribute: () => null }));
  return {
    title: 'Untitled tab',
    querySelectorAll: selector => selector.startsWith('meta')
      ? nodes
      : structured.map(textContent => ({ textContent })),
  };
}

test('capture keeps publisher metadata, author order and the resolved PDF link', () => {
  const page = documentFixture([
    ['citation_title', 'How animals navigate'],
    ['citation_doi', 'https://doi.org/10.1000/spatial'],
    ['citation_author', 'Ana García'],
    ['citation_author', 'R. Lam'],
    ['citation_pdf_url', '../paper.pdf'],
    ['citation_volume', '42'],
    ['citation_issue', '8'],
    ['citation_firstpage', '17'],
    ['citation_lastpage', '23'],
  ]);
  const address = 'https://journal.example/articles/2026';
  const link = capturePage(page, address);
  const params = new URL(link).searchParams;
  assert.equal(params.get('title'), 'How animals navigate');
  assert.equal(params.get('doi'), '10.1000/spatial');
  assert.deepEqual(params.getAll('author'), ['Ana García', 'R. Lam']);
  assert.equal(params.get('pdfUrl'), 'https://journal.example/paper.pdf');
  assert.equal(params.get('volume'), '42');
  assert.equal(params.get('issue'), '8');
  assert.equal(params.get('pages'), '17–23');
  assert.equal(params.get('url'), address);
  const location = { href: address };
  new Function('document', 'location', captureBookmark().slice('javascript:'.length))(page, location);
  assert.equal(location.href, link);
});

test('capture reads journal metadata from JSON-LD and omits unavailable PDF links', () => {
  const article = {
    '@type': ['Thing', 'ScholarlyArticle'],
    headline: 'A new comparison',
    author: [{ name: 'Sarah Ali' }, { name: 'Erin Patel' }],
    datePublished: '2026-02-11',
    isPartOf: { name: 'Proceedings' },
    volumeNumber: 14,
    pagination: 'e216',
    identifier: { propertyID: 'DOI', value: '10.1234/5678' },
  };
  const page = documentFixture([], ['{malformed', JSON.stringify({ '@graph': [article] })]);
  const params = new URL(capturePage(page, 'https://example.org/study')).searchParams;
  assert.equal(params.get('title'), article.headline);
  assert.equal(params.get('journal'), 'Proceedings');
  assert.equal(params.get('volume'), '14');
  assert.equal(params.get('pages'), 'e216');
  assert.equal(params.has('issue'), false);
  assert.equal(params.get('date'), '2026-02-11');
  assert.equal(params.get('doi'), '10.1234/5678');
  assert.deepEqual(params.getAll('author'), ['Sarah Ali', 'Erin Patel']);
  assert.equal(params.has('pdfUrl'), false);
});

test('capture keeps long links within the desktop limit and excludes non-web PDF links', () => {
  const page = documentFixture([
    ['citation_title', '実験結果 '.repeat(400)],
    ['citation_pdf_url', 'javascript:alert(1)'],
    ['dc.identifier', 'https://example.org/catalogue'],
    ...Array.from({ length: 30 }, () => ['citation_author', 'Author name '.repeat(40)]),
  ]);
  const link = capturePage(page, 'https://example.org/?q=' + '%22'.repeat(650));
  assert.ok(link.length <= 16_384);
  const params = new URL(link).searchParams;
  assert.ok(params.get('title').startsWith('実験結果'));
  assert.equal(params.has('pdfUrl'), false);
  assert.equal(params.has('doi'), false);
  assert.ok(params.getAll('author').length > 0);
  assert.equal(capturePage(page, 'chrome://settings/'), null);
});

test('arXiv captures the requested PDF version and falls back to the preprint DOI', () => {
  const page = documentFixture([
    ['citation_title', 'A preprint'],
    ['citation_pdf_url', 'https://arxiv.org/pdf/1706.03762'],
  ]);
  const abstract = new URL(capturePage(page, 'https://arxiv.org/abs/1706.03762v1')).searchParams;
  const pdf = new URL(capturePage(documentFixture(), 'https://arxiv.org/pdf/1706.03762v1')).searchParams;

  assert.equal(abstract.get('title'), 'A preprint');
  assert.equal(abstract.get('doi'), '10.48550/arXiv.1706.03762');
  assert.equal(abstract.get('pdfUrl'), 'https://arxiv.org/pdf/1706.03762v1');
  assert.equal(pdf.get('doi'), abstract.get('doi'));
  assert.equal(pdf.get('pdfUrl'), abstract.get('pdfUrl'));
  assert.equal(abstract.has('titleFallback'), false);
  assert.equal(pdf.get('title'), 'arXiv:1706.03762v1');
  assert.equal(pdf.get('titleFallback'), '1');
});

test('direct PDF captures have a provisional filename title unless citation metadata supplies one', () => {
  const address = 'https://journal.example/files/Field%20observations.PDF#page=2';
  const direct = new URL(capturePage(documentFixture(), address)).searchParams;
  assert.equal(direct.get('title'), 'Field observations');
  assert.equal(direct.get('titleFallback'), '1');
  assert.equal(direct.get('pdfUrl'), address);

  const annotated = new URL(capturePage(documentFixture([['citation_title', 'How animals navigate']]), address)).searchParams;
  assert.equal(annotated.get('title'), 'How animals navigate');
  assert.equal(annotated.has('titleFallback'), false);
});

test('arXiv supports older identifiers and preserves an explicit journal DOI', () => {
  const address = 'https://arxiv.org/abs/hep-th/9901001';
  const doi = '10.1143/PTP.101.1155';
  const published = new URL(capturePage(documentFixture([['citation_doi', doi]]), address)).searchParams;
  const preprint = new URL(capturePage(documentFixture(), address)).searchParams;
  const anotherSite = new URL(capturePage(documentFixture(), 'https://example.org/abs/hep-th/9901001')).searchParams;

  assert.equal(published.get('doi'), doi);
  assert.equal(preprint.get('doi'), '10.48550/arXiv.hep-th/9901001');
  assert.equal(preprint.get('pdfUrl'), 'https://arxiv.org/pdf/hep-th/9901001');
  assert.equal(anotherSite.has('doi'), false);
  assert.equal(anotherSite.has('pdfUrl'), false);
});


test('arXiv capture preserves a repository URL from an abstract hyperlink', () => {
  const page = documentFixture([['citation_title', 'Optics study']]);
  page.querySelector = selector => selector === '.abstract' ? {
    textContent: 'Abstract: The code is available here.',
    querySelectorAll: () => [{ href: 'https://github.com/lab/optics' }],
  } : null;
  const params = new URL(capturePage(page, 'https://arxiv.org/abs/2405.17446')).searchParams;
  assert.equal(params.get('abstractNote'), 'The code is available here. https://github.com/lab/optics');
});
