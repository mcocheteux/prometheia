import { Cite } from '@citation-js/core';
import '@citation-js/plugin-bibtex';

const kinds = {
  'article-journal': 'journalArticle', 'article-magazine': 'magazineArticle',
  'article-newspaper': 'newspaperArticle', book: 'book', chapter: 'bookSection',
  'paper-conference': 'conferencePaper', thesis: 'thesis', report: 'report', patent: 'patent',
  webpage: 'webpage', 'post-weblog': 'blogPost', article: 'preprint', dataset: 'dataset',
  software: 'software', manuscript: 'manuscript', 'entry-encyclopedia': 'encyclopediaArticle',
  'entry-dictionary': 'dictionaryEntry', speech: 'presentation', standard: 'standard',
};

const fieldNames = {
  abstract: 'abstractNote', 'collection-title': 'seriesTitle', 'publisher-place': 'place',
  publisher: 'publisher', volume: 'volume', issue: 'issue', page: 'pages',
  'number-of-pages': 'numPages', edition: 'edition', DOI: 'DOI', URL: 'url',
  ISBN: 'ISBN', ISSN: 'ISSN', language: 'language', number: 'reportNumber',
  'citation-key': 'citationKey',
};

const text = value => String(value ?? '').trim();

function dateText(date) {
  const parts = date?.['date-parts']?.[0];
  if (!parts?.length) return text(date?.literal);
  return parts.map((part, index) => String(part).padStart(index ? 2 : 4, '0')).join('-');
}

function importedCreators(row) {
  return ['author', 'editor', 'translator'].flatMap(role => (row[role] ?? []).flatMap(person => {
    const literal = Boolean(person.literal);
    const family = literal ? text(person.literal) : [
      text(person['non-dropping-particle']), text(person.family), text(person.suffix),
    ].filter(Boolean).join(' ');
    const given = literal ? '' : text(person.given);
    return family || given ? [{ role, given, family, literal }] : [];
  }));
}

export function parseBibtex(source) {
  const rows = new Cite(source, { forceType: '@biblatex/text' }).data;
  const references = [];
  for (const row of rows) {
    const title = text(row.title);
    if (!title) continue;
    const kind = Object.hasOwn(kinds, row.type) ? kinds[row.type] : 'document';
    const container = kind === 'bookSection' ? 'bookTitle' :
      kind === 'conferencePaper' ? 'proceedingsTitle' : 'publicationTitle';
    const fields = Object.fromEntries([
      ...Object.entries(fieldNames).map(([source, destination]) => [destination, text(row[source])]),
      [container, text(row['container-title'])],
      [kind === 'thesis' ? 'thesisType' : 'reportType', text(row.genre)],
      ['date', dateText(row.issued)], ['accessDate', dateText(row.accessed)],
    ].filter(([, value]) => value));
    const tags = [...new Set(text(row.keyword).split(/[,;]/).map(tag => tag.trim()).filter(Boolean))];
    references.push({ title, kind, fields, creators: importedCreators(row), tags });
  }
  return { references, skipped: rows.length - references.length };
}
