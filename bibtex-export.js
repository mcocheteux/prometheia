import { Cite } from '@citation-js/core';
import '@citation-js/plugin-bibtex';
import { cslRecord } from './csl.js';
import { citationKey, isBibliographyReference, normalizeCitationKey } from './citation-keys.js';

export function bibtex(item, requestedKey = citationKey(item)) {
  const key = normalizeCitationKey(requestedKey) || citationKey(item);
  const entry = new Cite(cslRecord(item)).format('bibtex').trim()
    .replace(/^@([a-z]+)\{[^,]+,/i, (_, type) => `@${item.kind === 'bookSection' ? 'incollection' : type}{${key},`);
  return { filename: key.replace(/[^\w.+-]/g, '-') + '.bib', text: entry + '\n' };
}

export async function bibliographyText(items, keys) {
  const entries = [];
  for (const [index, item] of items.filter(isBibliographyReference).entries()) {
    if (index && index % 150 === 0) await new Promise(resolve => setTimeout(resolve, 0));
    entries.push(bibtex(item, keys[item.id]));
  }
  return entries.sort((a, b) => a.filename.localeCompare(b.filename)).map(entry => entry.text).join('\n');
}
