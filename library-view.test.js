import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createReferenceView, loadRecentPapers, publicationDate, recordRecentPaper,
  referencePage, REFERENCES_PER_PAGE, selectionRange } from './library-view.js';

const item = (id, title, date, data = {}) => ({
  id, title, fields: { date }, authors: [], collections: [], annotations: [], tags: [], attachments: [],
  ...data,
});

test('shows the original Zotero date text and preserves ordinary dates', () => {
  const imported = date => ({ zoteroKey: 'SOURCE', fields: { date } });
  assert.equal(publicationDate(imported('2025-00-00 2025')), '2025');
  assert.equal(publicationDate(imported('2006-11-03 November 3rd, 2006')), 'November 3rd, 2006');
  assert.equal(publicationDate(imported('0000-00-00 Spring issue')), 'Spring issue');
  assert.equal(publicationDate(imported('2025-03-02 12:34:56')), '2025-03-02 12:34:56');
  assert.equal(publicationDate(imported('2025-12-01 10:30')), '2025-12-01 10:30');
  assert.equal(publicationDate(imported('2025-12-01')), '2025-12-01');
  assert.equal(publicationDate({ fields: { date: '2025-00-00 2025' } }), '2025-00-00 2025');
  assert.equal(publicationDate(undefined), '');
});

test('selects a range across pages in either direction and ignores a stale anchor', () => {
  const rows = Array.from({ length: 83 }, (_, id) => ({ id }));
  assert.deepEqual(selectionRange(rows, 38, 41), [38, 39, 40, 41]);
  assert.deepEqual(selectionRange(rows, 41, 38), [38, 39, 40, 41]);
  assert.deepEqual(selectionRange(rows, 'hidden', 41), [41]);
  assert.deepEqual(selectionRange(rows, 41, 'hidden'), []);
});

test('reference pages stay bounded and follow the selected result', () => {
  const rows = Array.from({ length: 83 }, (_, id) => ({ id }));
  assert.deepEqual(referencePage([], 'missing'), { start: 0, end: 0, rows: [] });
  assert.deepEqual(referencePage(rows, null).rows, rows.slice(0, REFERENCES_PER_PAGE));
  assert.deepEqual(referencePage(rows, 40), { start: 40, end: 80, rows: rows.slice(40, 80) });
  assert.deepEqual(referencePage(rows, 82), { start: 80, end: 83, rows: rows.slice(80) });
  assert.deepEqual(referencePage(rows.slice(70), 82).rows, rows.slice(70));
});

test('newest keeps undated papers last and uses locale title order within a year', () => {
  const rows = [
    item('unknown', 'Alpha', ''),
    item('zero', 'Beta', '0000-00-00 Original date'),
    item('cjk', '光学', '2020'),
    item('resume', 'Résumé', '2020'),
    item('latin', 'Äquator', '2020'),
    item('other', 'Zulu', '2018'),
    item('tied', 'Résumé', '2020'),
  ];
  const context = { filter: 'library', sort: 'year', query: '', recent: null, saved: false };
  const research = { inbox: [], merged: {} };
  const view = createReferenceView();
  const expected = rows.slice().sort((a, b) =>
    b.fields.date.slice(0, 4).localeCompare(a.fields.date.slice(0, 4)) || a.title.localeCompare(b.title));
  assert.deepEqual(view(rows, research, context), expected);
  assert.deepEqual(view(rows, research, { ...context, sort: 'title' }),
    rows.slice().sort((a, b) => a.title.localeCompare(b.title)));
});

test('column sorting supports both directions and keeps missing dates last', () => {
  const view = createReferenceView();
  const rows = [
    item('pdf', 'Zulu', '2022', { attachments: [{ available: true }] }),
    item('missing', 'Alpha', '2024', { attachments: [{ missingPdfReason: 'Unlinked' }] }),
    item('none', 'Beta', ''),
  ];
  const order = sort => view(rows, { inbox: [], merged: {} }, {
    filter: 'library', sort, query: '', recent: null, saved: false,
  }).map(row => row.id);
  assert.deepEqual(order('title'), ['missing', 'none', 'pdf']);
  assert.deepEqual(order('title-desc'), ['pdf', 'none', 'missing']);
  assert.deepEqual(order('year'), ['missing', 'pdf', 'none']);
  assert.deepEqual(order('year-asc'), ['pdf', 'missing', 'none']);
  assert.deepEqual(order('file'), ['pdf', 'missing', 'none']);
  assert.deepEqual(order('file-desc'), ['none', 'missing', 'pdf']);
});

test('library search preserves order and filters and invalidates when the library changes', () => {
  const view = createReferenceView();
  const recent = item('recent', 'Zulu', '2025', { starred: true, annotations: [{ text: 'RÉSUMÉ' }] });
  const older = item('older', 'Alpha', '2020', { collections: ['folder'], fields: { date: '2020', abstractNote: 'Résumé' } });
  const missing = item('missing', 'Beta', '2020', { attachments: [{ missingPdfReason: 'Unlinked' }] });
  const references = [older, recent, missing];
  const research = { inbox: ['source'], merged: { source: recent.id } };
  const lookup = (values = {}, rows = references, snapshot = research) => view(rows, snapshot, {
    filter: 'library', sort: 'year', query: '', recent: null, saved: false, ...values,
  }).map(row => row.id);
  assert.deepEqual(lookup(), ['recent', 'older', 'missing']);
  assert.deepEqual(lookup({ query: ' résumé ', sort: 'title' }), ['older', 'recent']);
  assert.deepEqual(lookup({ query: 'résumé', filter: 'folder' }), ['older']);
  const group = new Set([recent.id, missing.id]);
  assert.deepEqual(lookup({ query: 'résumé', group }), ['recent']);
  assert.deepEqual(lookup({ query: 'résumé', group, filter: 'folder' }), []);
  assert.deepEqual(lookup({ query: 'résumé', group: new Set() }), []);
  assert.deepEqual(lookup({ query: 'résumé' }), ['recent', 'older']);
  assert.deepEqual(lookup({ query: 'résumé', filter: 'starred' }), ['recent']);
  assert.deepEqual(lookup({ query: 'résumé', filter: 'search:saved', saved: true }), ['recent', 'older']);
  assert.deepEqual(lookup({ filter: 'missing-pdfs' }), ['missing']);
  assert.deepEqual(lookup({ filter: 'recent', recent: [older.id] }), ['older']);
  assert.deepEqual(lookup({ filter: 'inbox' }), ['recent']);
  assert.deepEqual(lookup({ filter: 'inbox' }, references, { ...research, inbox: [] }), []);
  assert.deepEqual(lookup({ query: 'résumé' }, [{ ...recent, annotations: [] }, older, missing]), ['older']);
});

test('reading history preserves the last paper from older installs and caps recent papers', () => {
  const saved = new Map([['prometheia.desktop.recent', 'first']]);
  const storage = { getItem: key => saved.get(key), setItem: (key, value) => saved.set(key, value) };
  assert.deepEqual(loadRecentPapers(storage), ['first']);
  saved.set('prometheia.desktop.recent-papers', '{invalid');
  assert.deepEqual(loadRecentPapers(storage), ['first']);
  let history = loadRecentPapers(storage);
  for (let index = 0; index < 45; index++) history = recordRecentPaper(storage, history, String(index));
  assert.equal(history.length, 40);
  assert.deepEqual(history.slice(0, 3), ['44', '43', '42']);
  assert.deepEqual(loadRecentPapers(storage), history);
  assert.strictEqual(recordRecentPaper(storage, history, '44'), history);
  history = recordRecentPaper(storage, history, '42');
  assert.deepEqual(history.slice(0, 4), ['42', '44', '43', '41']);
  assert.equal(saved.get('prometheia.desktop.recent'), '42');
});

test('recently opened searches within the history and resolves merged and missing references', () => {
  const view = createReferenceView();
  const references = [
    item('a', 'Calibration in winter', '2022'),
    item('b', 'Calibration in spring', '2018'),
    item('c', 'Calibration in summer', '2025'),
  ];
  const research = { inbox: [], merged: { duplicate: 'a' } };
  const history = ['removed', 'b', 'duplicate', 'a'];
  const lookup = (changes = {}) => view(references, research, {
    filter: 'recent', sort: 'recent', query: '', recent: history, ...changes,
  }).map(row => row.id);
  assert.deepEqual(lookup({ recent: [] }), []);
  assert.deepEqual(lookup(), ['b', 'a']);
  assert.deepEqual(lookup({ query: 'calibration' }), ['b', 'a']);
  assert.deepEqual(lookup({ query: 'winter' }), ['a']);
  assert.deepEqual(lookup({ query: 'summer' }), []);
  assert.deepEqual(lookup({ sort: 'year' }), ['a', 'b']);
  assert.deepEqual(lookup({ recent: ['a', 'b'] }), ['a', 'b']);
});

test('library search combines metadata terms and accepts exact phrases and DOI links', () => {
  const view = createReferenceView();
  const references = [
    item('lead', 'Retinal calibration', '2022', {
      authors: ['Ana Muñoz'],
      fields: { date: '2022', DOI: '10.1234/Retina.A1', ISBN: '9781234567897', citationKey: 'munozRetina' },
    }),
    item('neighbor', 'Calibration of retinal implants', '2021', {
      authors: ['Ravi Rao'], annotations: [{ text: 're\u0301sonance' }],
    }),
    item('unicode', 'कला', '2020'),
  ];
  const research = { inbox: [], merged: {} };
  const lookup = query => view(references, research, {
    filter: 'library', sort: 'year', query, recent: null, saved: false,
  }).map(row => row.id);
  assert.deepEqual(lookup('calibration munoz 2022'), ['lead']);
  assert.deepEqual(lookup('calibration retinal'), ['lead', 'neighbor']);
  assert.deepEqual(lookup('"retinal calibration"'), ['lead']);
  assert.deepEqual(lookup('munoz "retinal calibration"'), ['lead']);
  assert.deepEqual(lookup('https://doi.org/10.1234/retina.a1'), ['lead']);
  assert.deepEqual(lookup('doi: 10.1234/Retina.A1'), ['lead']);
  assert.deepEqual(lookup('9781234567897'), ['lead']);
  assert.deepEqual(lookup('munozRetina'), ['lead']);
  assert.deepEqual(lookup('resonance'), ['neighbor']);
  assert.deepEqual(lookup('कला'), ['unicode']);
  assert.deepEqual(lookup('कलि'), []);
});

test('typing reuses unchanged matches and broadening searches the whole current scope', () => {
  const view = createReferenceView();
  const references = [
    item('lead', 'Spatial navigation Quartz', '2022'),
    item('paper', 'Spatial navigation Amber', '2021', { collections: ['review'] }),
    item('other', 'Navigation in spatial contexts', '2020', { collections: ['review'] }),
  ];
  const research = { inbox: [], merged: {} };
  const lookup = (query, filter = 'library', sort = 'year') =>
    view(references, research, { filter, sort, query, recent: null, saved: false });
  assert.strictEqual(lookup('spa'), lookup('spatial'));
  const phrase = lookup('"spatial navigation"');
  assert.deepEqual(phrase.map(row => row.id), ['lead', 'paper']);
  assert.strictEqual(phrase, lookup('"spatial navigation" on'));
  assert.deepEqual(lookup('spatial navigation').map(row => row.id), ['lead', 'paper', 'other']);
  assert.deepEqual(lookup('spatial navigation quartz').map(row => row.id), ['lead']);
  assert.deepEqual(lookup('spatial navigation qua', 'review'), []);
  assert.deepEqual(lookup('spatial navigation', 'review').map(row => row.id), ['paper', 'other']);
  assert.deepEqual(lookup('', 'review', 'title').map(row => row.id), ['other', 'paper']);
});

test('search checks annotation text when metadata cannot satisfy the whole query', () => {
  const view = createReferenceView();
  const annotated = item('annotated', 'Spatial navigation', '', {
    fields: { abstractNote: 'Visual markers' },
    annotations: [{ text: 'résumé  Étienne' }, { text: 'second note' + ' details'.repeat(300) }],
  });
  const research = { inbox: [], merged: {} };
  const lookup = query => view([annotated], research, {
    filter: 'library', sort: 'year', query, recent: null, saved: false,
  }).map(row => row.id);
  assert.deepEqual(lookup('spatial markers'), ['annotated']);
  assert.deepEqual(lookup('spatial etienne'), ['annotated']);
  assert.deepEqual(lookup('"markers resume"'), ['annotated']);
  assert.deepEqual(lookup('"etienne second"'), ['annotated']);
  assert.deepEqual(lookup('"resume etienne"'), []);
});

test('editing one reference invalidates its search text, scope, and sort order', () => {
  const view = createReferenceView();
  const first = item('first', 'Alpha', '2023', { collections: ['review'] });
  const second = item('second', 'Beta', '2023', { collections: ['review'] });
  const refs = [first, second];
  const research = { inbox: [], merged: {} };
  const lookup = (query = '', sort = 'year', filter = 'library') =>
    view(refs, research, { filter, sort, query }).map(reference => reference.id);
  assert.deepEqual(lookup(), ['first', 'second']);
  assert.deepEqual(lookup('', 'title'), ['first', 'second']);
  assert.deepEqual(lookup('alpha', 'year', 'review'), ['first']);
  first.title = 'Zulu';
  first.fields.date = '2021';
  first.collections = ['archive'];
  view.invalidateReference(first.id, true);
  assert.deepEqual(lookup('alpha', 'year', 'review'), []);
  assert.deepEqual(lookup('zulu', 'year', 'review'), []);
  assert.deepEqual(lookup('zulu 2021', 'year', 'archive'), ['first']);
  assert.deepEqual(lookup(), ['second', 'first']);
  assert.deepEqual(lookup('', 'title'), ['second', 'first']);
});
