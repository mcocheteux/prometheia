import { Cite } from '@citation-js/core';
import '@citation-js/plugin-csl';
import { citationStyles, cslRecord } from './csl.js';
import { sanitizeBibliographyMarkup } from './citation-markup.js';

export function formattedCitation(item, style) {
  const cite = new Cite(cslRecord(item));
  const options = { template: citationStyles.some(([id]) => id === style) ? style : 'apa', lang: 'en-US' };
  const markup = cite.format('bibliography', { ...options, format: 'html' });
  return {
    html: sanitizeBibliographyMarkup(markup),
    plain: cite.format('bibliography', { ...options, format: 'text' }).trim(),
    inline: cite.format('citation', { ...options, format: 'text' }).trim(),
  };
}
