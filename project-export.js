import { isBibliographyReference } from './citation-keys.js';
import { doiKey, sourceLink } from './research-ui.js';

const markdownText = text => String(text ?? '')
  .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
  .replace(/[\\`*_[\]{}|]/g, '\\$&');
const singleLine = text => markdownText(text).replace(/\s+/gu, ' ').trim();
const cell = text => markdownText(text).replace(/\r\n?|\n/g, '<br>');
const quotedText = text => markdownText(text).split(/\r\n?|\n/).map(line => `> ${line}`).join('\n');

function publicationLink(item, validatedUrl) {
  const doi = doiKey(item?.fields.DOI);
  if (/^10\.\d{4,9}\/\S+$/u.test(doi)) {
    const url = doi.split('/').map(encodeURIComponent).join('/').replace(/[()]/g, char => char === '(' ? '%28' : '%29');
    return `[DOI](https://doi.org/${url})`;
  }
  if (validatedUrl) {
    const link = validatedUrl(item);
    return link ? `[Publication](<${link}>)` : '';
  }
  try {
    const link = new URL(item?.fields.url);
    if (['http:', 'https:'].includes(link.protocol) && !link.username && !link.password) {
      return `[Publication](<${link.href}>)`;
    }
  } catch {
    // A source can still link to its local PDF without a public URL.
  }
  return '';
}

function citedPage(row, item, key, rects = [], options = {}) {
  const name = singleLine(item?.title || row.title || 'Source PDF');
  const parts = [`[${name} · PDF p. ${row.page}](${(options.sourceLink || sourceLink)(row.attachment, row.page, rects)})`];
  if (key) parts.push(`[@{${key}}, p. ${row.page}]`);
  const publication = publicationLink(item, options.validatedUrl);
  if (publication) parts.push(publication);
  return parts.join(' · ');
}

export function formatSearchPassage(hit, item, key) {
  return `${quotedText(hit.excerpt)}\n\n${citedPage(hit, item, key, hit.rects)}${hit.ocr ? ' · OCR excerpt' : ''}`;
}

export function projectExport(title, { clips, evidence }, references, citationKey, folderSources = [], aliases = {}, options = {}) {
  const byId = new Map(references.map(item => [item.id, item]));
  const attachments = new Map(references.flatMap(item => item.attachments.map(file => [file.id, item])));
  const sources = new Map(folderSources.filter(isBibliographyReference).map(item => [item.id, { item, key: citationKey(item) }]));
  const figures = [];
  function cite(row, rects = []) {
    const source = attachments.get(row.attachment);
    const item = byId.get(aliases[source?.id]) || source;
    if (item && isBibliographyReference(item)) {
      if (!sources.has(item.id)) sources.set(item.id, { item, key: citationKey(item) });
    }
    return citedPage(row, item, sources.get(item?.id)?.key, rects, options);
  }

  const report = [`# ${singleLine(title)}`];
  if (clips.length) {
    report.push('## Clips');
    for (const [id, clip] of clips) {
      const body = [];
      if (clip.image) {
        figures.push(id);
        body.push(`![Figure from PDF page ${clip.page}](figures/clip-${id}.jpg)`);
      }
      if (clip.text) body.push(quotedText(clip.text));
      report.push(...body, cite(clip, clip.rects));
    }
  }
  if (evidence.length) {
    report.push('## Evidence table', [
      '| Source | Method | Sample | Finding | Limitation |',
      '| --- | --- | --- | --- | --- |',
      ...evidence.map(([, row]) => `| ${[cite(row), cell(row.method), cell(row.sample), cell(row.finding), cell(row.limitation)].join(' | ')} |`),
    ].join('\n'));
  }
  if (sources.size) report.unshift('---\nbibliography: references.bib\n---');
  return {
    markdown: report.join('\n\n') + '\n',
    figures,
    sources: [...sources.values()].map(({ item }) => item),
    keys: Object.fromEntries([...sources].map(([id, { key }]) => [id, key])),
  };
}
