import { citationKey, citationMetadata as metadata, isBibliographyReference } from './citation-keys.js';

export const citationStyles = [
  ['apa', 'APA'],
  ['harvard1', 'Harvard'],
  ['vancouver', 'Vancouver'],
];

function cslDate(raw) {
  raw = raw?.trim().replace(/^0000-00-00(?:\s+|$)/u, '');
  const match = raw?.match(/\b(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?\b/);
  if (!match) return raw?.trim() ? { literal: raw.trim() } : undefined;
  const [year, month, day] = match.slice(1).map(Number);
  const parts = [year];
  if (month >= 1 && month <= 12) {
    parts.push(month);
    if (day >= 1 && day <= 31) parts.push(day);
  }
  return { 'date-parts': [parts] };
}

function fallbackName(name) {
  const comma = name.indexOf(',');
  if (comma >= 0) return { family: name.slice(0, comma).trim(), given: name.slice(comma + 1).trim() };
  const last = name.trim().lastIndexOf(' ');
  return last < 0 ? { literal: name.trim() } : { given: name.slice(0, last).trim(), family: name.slice(last + 1).trim() };
}

function structuredNames(creators, roles) {
  return creators.filter(person => roles.includes(person.role)).map(person => person.literal || !person.family
    ? { literal: [person.given, person.family].filter(Boolean).join(' ') }
    : { family: person.family, given: person.given || undefined });
}

export function cslRecord(item, key = citationKey(item)) {
  const fields = item.fields;
  const creators = item.creators || [];
  const author = creators.length ? structuredNames(creators, metadata.roles.author) : item.authors.map(fallbackName);
  const editor = structuredNames(creators, metadata.roles.editor);
  const translator = structuredNames(creators, metadata.roles.translator);
  const record = Object.fromEntries(Object.entries({
    id: key, type: metadata.types[item.kind] || 'document', title: item.title,
    author: author.length ? author : undefined, editor: editor.length ? editor : undefined,
    translator: translator.length ? translator : undefined,
    issued: cslDate(fields.date), accessed: cslDate(fields.accessDate),
    DOI: fields.DOI?.replace(/^https?:\/\/(?:dx\.)?doi\.org\//i, ''),
    URL: fields.url || fields.URL,
  }).filter(([, value]) => value !== undefined && value !== ''));
  for (const [property, keys] of Object.entries(metadata.fields)) {
    const key = keys.find(key => String(fields[key] ?? '').trim());
    if (key) record[property] = fields[key];
  }
  return record;
}


export function cslJsonBibliography(items, keys) {
  const records = items.filter(isBibliographyReference).map(item => cslRecord(item, keys[item.id]));
  return JSON.stringify(records, null, 2) + '\n';
}
