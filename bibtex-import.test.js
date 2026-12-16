import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseBibtex } from './bibtex-import.js';
import { bibtex } from './bibtex-export.js';

test('parses bibliography macros, BibLaTeX dates, and structured contributors', () => {
  const { references, skipped } = parseBibtex(String.raw`
    @string{journal="Field Methods"}
    @article{garcia2026, title={A {Maps} Report}, author={García, Ana and van Dijk, Pieter},
      journal=journal, year={2026}, month=mar, pages={10--12}, doi={10.1234/AB},
      keywords={one, two; three}, file={/tmp/source.pdf}}
    @incollection{chapter, title={A chapter}, editor={Doe, Jane}, booktitle={Example},
      publisher={Press}, year={2024}}
    @online{archive, title={An archive}, date={2023-02-05}, url={https://example.com/archive}}
    @misc{untitled, year={2026}}
  `);
  assert.equal(skipped, 1);
  assert.equal(references.length, 3);
  const [article, chapter, online] = references;
  assert.equal(article.title, 'A Maps Report');
  assert.equal(article.fields.publicationTitle, 'Field Methods');
  assert.equal(article.fields.citationKey, 'garcia2026');
  assert.equal(article.fields.date, '2026-03');
  assert.equal(article.fields.DOI, '10.1234/AB');
  assert.equal(article.fields.pages, '10-12');
  assert.deepEqual(article.tags, ['one', 'two', 'three']);
  assert.equal(article.creators[0].family, 'García');
  assert.equal(article.creators[1].family, 'van Dijk');
  assert.equal(article.fields.file, undefined);
  assert.equal(chapter.kind, 'bookSection');
  assert.equal(chapter.fields.bookTitle, 'Example');
  assert.equal(chapter.creators[0].role, 'editor');
  assert.match(bibtex({ ...chapter, authors: [] }).text, /^@incollection\{chapter,/);
  assert.equal(online.fields.date, '2023-02-05');
  assert.equal(online.fields.url, 'https://example.com/archive');
});

test('rejects unfinished entries instead of providing a partial import', () => {
  assert.throws(() => parseBibtex('@book{first,title={Good}} @article{bad,title={incomplete}'));
});
