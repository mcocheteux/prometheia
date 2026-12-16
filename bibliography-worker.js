import { Cite } from '@citation-js/core';
import '@citation-js/plugin-csl';
import { citationStyles } from './csl.js';

self.onmessage = ({ data: { records, style } }) => {
  try {
    const cite = new Cite(records);
    const options = { template: citationStyles.some(([id]) => id === style) ? style : 'apa', lang: 'en-US' };
    self.postMessage({
      html: cite.format('bibliography', { ...options, format: 'html' }),
      plain: cite.format('bibliography', { ...options, format: 'text' }).trim(),
    });
  } catch {
    self.postMessage(null);
  }
};
