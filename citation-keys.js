export { default as citationMetadata } from './library/src/citation-metadata.json' with { type: 'json' };

export const normalizeCitationKey = key => key.trim().replace(/[^\w:./+-]/g, '-');

export function citationKey(item) {
  const key = item.fields.citationKey || item.fields.extra?.match(/^\s*Citation Key:\s*([^\r\n]+)/im)?.[1] ||
    item.zoteroKey || 'prometheia-' + item.id.slice(-12);
  return normalizeCitationKey(key) || 'prometheia-reference';
}

export const isBibliographyReference = item => item.kind !== 'note' && item.kind !== 'attachment';

export function writingCitation(key, format) {
  if (format === 'latex') return `\\cite{${key}}`;
  if (format === 'pandoc') return `[@{${key}}]`;
  return key;
}

export function updateCitationKey(keys, id, key) {
  if (!key || key.length > 128 || key !== normalizeCitationKey(key)) {
    throw new Error('Use 1–128 characters: A–Z letters, digits, or _ : . / + -');
  }
  const folded = key.toLowerCase();
  if (Object.entries(keys).some(([owner, assigned]) => owner !== id && assigned.toLowerCase() === folded)) {
    throw new Error('This key is already reserved. Choose another key.');
  }
  return { ...keys, [id]: key };
}

export function linkedCitationKeys(items, previous) {
  const keys = new Map(Object.entries(previous));
  const used = new Set([...keys.values()].map(key => key.toLowerCase()));
  for (const item of [...items].sort((a, b) => a.id.localeCompare(b.id))) {
    if (keys.has(item.id)) continue;
    const base = citationKey(item);
    let key = base;
    for (let suffix = 2; used.has(key.toLowerCase()); suffix++) key = base + '-' + suffix;
    keys.set(item.id, key);
    used.add(key.toLowerCase());
  }
  return Object.fromEntries(keys);
}
