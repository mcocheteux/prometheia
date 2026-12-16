import test from 'node:test';
import assert from 'node:assert/strict';
import { parseRis, parseRisFile } from './ris-import.js';

test('reads publisher RIS aliases and preserves author roles and bibliographic details', () => {
  const source = [
    'TY  - JOUR',
    'T1  - Mesures en terrain ouvert',
    'JF  - Journal of Field Research',
    'JA  - J Field Res',
    'A1  - García, Ana',
    'AU  - García, Ana',
    'AU  - Research Council,',
    'Y1  - 2026/03/00/',
    'Y2  - 2026/04/12',
    'N2  - Quantitative comparisons.',
    '     Répétées sur deux sites.',
    'SN  - 1234-567X',
    'SP  - 21',
    'EP  - 35',
    'VL  - 10',
    'IS  - 2',
    'KW  - calibration; photometry',
    'KW  - photometry',
    'UR  - https://doi.org/10.1000/field-methods',
    'L1  - file:///research/private.pdf',
    'N1  - A separate note',
    'ER  -',
    'TY - CHAP',
    'TI - Calibration methods',
    'BT - Handbook of field research',
    'ED - Lovelace, Ada',
    'A2 - Lovelace, Ada',
    'PB - Field Press',
    'CY - Paris',
    'SN - 978-0-000-00000-2',
    'ER -',
  ].join('\r\n');
  const { references: [article, chapter], skipped } = parseRis(source);
  assert.equal(article.title, 'Mesures en terrain ouvert');
  assert.equal(article.kind, 'journalArticle');
  assert.deepEqual(article.creators, [
    { role: 'author', given: 'Ana', family: 'García', literal: false },
    { role: 'author', given: '', family: 'Research Council', literal: true },
  ]);
  assert.deepEqual(article.fields, {
    publicationTitle: 'Journal of Field Research', journalAbbreviation: 'J Field Res',
    date: '2026-03', accessDate: '2026-04-12', abstractNote: 'Quantitative comparisons.\nRépétées sur deux sites.',
    DOI: '10.1000/field-methods', url: 'https://doi.org/10.1000/field-methods',
    pages: '21-35', volume: '10', issue: '2', ISSN: '1234-567X',
  });
  assert.deepEqual(article.tags, ['calibration', 'photometry']);
  assert.equal(chapter.kind, 'bookSection');
  assert.deepEqual(chapter.fields, {
    bookTitle: 'Handbook of field research',
    publisher: 'Field Press', place: 'Paris', ISBN: '978-0-000-00000-2',
  });
  assert.deepEqual(chapter.creators, [{ role: 'editor', given: 'Ada', family: 'Lovelace', literal: false }]);
  assert.equal(skipped, 0);
});

test('accepts Unicode BOM exports and counts records with no title', () => {
  const source = 'TY  - BOOK\nAU  - Pessoa, Fernando\nTI  - Livro do Desassossego\nPY  - 1982///\n' +
    'TY - JOUR\nDO - 10.1/untitled\nER -\nTY - RPRT\nTI - Résultats\nPY - In press';
  const utf16 = Buffer.from('\uFEFF' + source, 'utf16le');
  const { references, skipped } = parseRisFile(utf16);
  assert.deepEqual(references.map(item => [item.title, item.kind, item.fields.date]), [
    ['Livro do Desassossego', 'book', '1982'], ['Résultats', 'report', 'In press'],
  ]);
  assert.equal(skipped, 1);
  assert.deepEqual(parseRisFile(Buffer.from(source, 'utf8')), { references, skipped });
  assert.deepEqual(parseRisFile(Buffer.from(utf16).swap16()), { references, skipped });
  assert.deepEqual(parseRis('Unrelated text\nDO - 10.1/not-a-record'), { references: [], skipped: 0 });
  assert.throws(() => parseRisFile(Uint8Array.of(0xff, 0x80)));
});
