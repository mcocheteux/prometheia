import test from 'node:test';
import assert from 'node:assert/strict';
import { bibliographyText, bibtex } from './bibtex-export.js';
import { citationKey, linkedCitationKeys, writingCitation } from './citation-keys.js';
import { cslJsonBibliography, cslRecord } from './csl.js';

test('exports chapters with structured creators and complete publication fields', () => {
  const item = {
    id: 'zotero:library:1:BOOKKEY1', zoteroKey: 'BOOKKEY1', title: 'R&D Methods', kind: 'bookSection', authors: [],
    creators: [
      { role: 'author', given: 'Ada', family: 'Lovelace', literal: false },
      { role: 'author', given: '', family: 'Research Council', literal: true },
      { role: 'editor', given: 'Marie', family: 'Curie', literal: false },
    ],
    fields: {
      date: '2021-06-00 June 2021', extra: 'Citation Key: methods-2021',
      bookTitle: 'Handbook of Methods', publisher: 'Academic Press', place: 'Paris',
      pages: '20–35', DOI: 'https://doi.org/10.1000/example',
    },
  };
  assert.equal(citationKey(item), 'methods-2021');
  const data = cslRecord(item);
  assert.deepEqual(data.issued, { 'date-parts': [[2021, 6]] });
  assert.equal(data.author[1].literal, 'Research Council');
  assert.equal(data.editor[0].family, 'Curie');
  assert.equal(data.DOI, '10.1000/example');
  const result = bibtex(item, 'edited-methods-2021');
  assert.equal(result.filename, 'edited-methods-2021.bib');
  assert.match(result.text, /^@incollection\{edited-methods-2021,/);
  assert.match(result.text, /booktitle = \{Handbook of \{?Methods\}?\}/);
  assert.match(result.text, /publisher = \{Academic Press\}/);
  assert.ok(result.text.replace(/[{}]/g, '').includes('R\\&D Methods'));
});

test('linked bibliographies reserve assigned keys through duplicate imports and metadata edits', () => {
  const first = { id: 'group:a', fields: { citationKey: 'Lee2025' } };
  const second = { id: 'group:b', fields: { citationKey: 'Lee2025' } };
  const initial = linkedCitationKeys([second, first], {});
  assert.deepEqual(initial, { 'group:a': 'Lee2025', 'group:b': 'Lee2025-2' });
  second.fields.citationKey = 'Changed2025';
  const third = { id: 'group:c', fields: { citationKey: 'Lee2025' } };
  assert.deepEqual(linkedCitationKeys([third, second], initial), {
    'group:a': 'Lee2025', 'group:b': 'Lee2025-2', 'group:c': 'Lee2025-3',
  });
});

test('preserves in-press dates and captured publication URLs in citations', () => {
  const record = cslRecord({
    id: 'item', kind: 'journalArticle', title: 'Calibration study', authors: ['Ada Lovelace'],
    fields: { date: '0000-00-00 In press', URL: 'https://example.org/study' },
  });
  assert.deepEqual(record.issued, { literal: 'In press' });
  assert.equal(record.URL, 'https://example.org/study');
});


test('exports a filtered bibliography with the full library’s collision-free keys', async () => {
  const full = ['a', 'b', 'c'].map(id => ({
    id, kind: 'journalArticle', title: 'Paper ' + id, authors: ['Ada Lovelace'],
    fields: { citationKey: 'Study' },
  }));
  const note = { id: 'd', kind: 'note', title: 'Private note' };
  const keys = linkedCitationKeys(full, {});
  const output = await bibliographyText([full[2], note, full[1]], keys);
  assert.deepEqual([...output.matchAll(/^@article\{([^,]+),/gm)].map(match => match[1]), ['Study-2', 'Study-3']);
  assert.doesNotMatch(output, /Study,|Private note/);
  const json = cslJsonBibliography([full[1], note, full[2]], keys);
  assert.deepEqual(JSON.parse(json).map(row => [row.id, row.title]), [
    ['Study-2', 'Paper b'], ['Study-3', 'Paper c'],
  ]);
  assert.equal(JSON.parse(cslJsonBibliography([full[0]], { a: 'writer:study' }))[0].id, 'writer:study');
  assert.equal(writingCitation(keys.b, 'latex'), '\\cite{Study-2}');
  assert.equal(writingCitation('author:year.', 'pandoc'), '[@{author:year.}]');
});
