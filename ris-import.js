const types = {
  JOUR: 'journalArticle', EJOUR: 'journalArticle', JFULL: 'journalArticle',
  MGZN: 'magazineArticle', NEWS: 'newspaperArticle',
  BOOK: 'book', EBOOK: 'book', EDBOOK: 'book', CHAP: 'bookSection', ECHAP: 'bookSection',
  CONF: 'conferencePaper', CPAPER: 'conferencePaper', THES: 'thesis', RPRT: 'report',
  PAT: 'patent', ELEC: 'webpage', BLOG: 'blogPost', DATA: 'dataset', COMP: 'software',
  MANSCPT: 'manuscript', UNPB: 'manuscript', STAND: 'standard', ENCYC: 'encyclopediaArticle',
};

const tagLine = /^([A-Z][A-Z0-9])\s+-[ \t]?(.*)$/u;
const plainLine = value => value.replace(/\s+/gu, ' ').trim();

function risDate(raw) {
  const match = raw.match(/^(\d{4})(?:[/-](\d{0,2})(?:[/-](\d{0,2}))?)?(?:\/.*)?$/u);
  if (!match) return raw;
  const [year, month, day] = match.slice(1).map(Number);
  const parts = [String(year).padStart(4, '0')];
  if (month >= 1 && month <= 12) {
    parts.push(String(month).padStart(2, '0'));
    if (day >= 1 && day <= 31) parts.push(String(day).padStart(2, '0'));
  }
  return parts.join('-');
}

function creator(name, role) {
  const [last, given, ...suffix] = name.split(',').map(part => part.trim());
  if (!given) return { role, given: '', family: last || name, literal: true };
  const family = [last, ...suffix].filter(Boolean).join(' ');
  return { role, given, family, literal: false };
}

function reference(entries) {
  const first = (...tags) => {
    for (const tag of tags) {
      const field = entries.find(entry => entry.tag === tag && entry.text);
      if (field) return field.text;
    }
    return '';
  };
  const unique = (...tags) => [...new Set(entries
    .filter(entry => tags.includes(entry.tag) && entry.text)
    .map(entry => plainLine(entry.text)).filter(Boolean))];

  const type = first('TY').toUpperCase();
  const kind = types[type] ?? 'document';
  const title = plainLine(first('TI', 'T1', 'CT', ...(kind === 'book' ? ['BT'] : [])));
  if (!title) return null;
  const creators = [];
  const names = new Set();
  for (const person of [
    ...unique('AU', 'A1').map(name => creator(name, type === 'EDBOOK' ? 'editor' : 'author')),
    ...unique('ED', 'A2').map(name => creator(name, 'editor')),
  ]) {
    const key = JSON.stringify(person);
    if (!names.has(key)) {
      names.add(key);
      creators.push(person);
    }
  }

  const container = {
    bookSection: 'bookTitle', conferencePaper: 'proceedingsTitle', webpage: 'websiteTitle', blogPost: 'blogTitle',
  }[kind] ?? 'publicationTitle';
  const containerTitle = kind === 'book' ? '' :
    kind === 'bookSection' ? first('BT', 'T2') : first('JF', 'JO', 'T2', 'BT', 'JA', 'J2');
  const start = first('SP');
  const end = first('EP');
  const hasRange = start.endsWith('-' + end) || start.endsWith('–' + end);
  const pages = start && end && start !== end && !hasRange ? `${start}-${end}` : start || end;
  const url = first('UR');
  const fields = Object.fromEntries(Object.entries({
    [container]: plainLine(containerTitle), journalAbbreviation: plainLine(first('JA', 'J2')),
    abstractNote: first('AB', 'N2'),
    date: risDate(first('Y1', 'DA', 'PY')), accessDate: risDate(first('Y2')),
    DOI: first('DO') || url.match(/^https?:\/\/(?:dx\.)?doi\.org\/(10\.\S+)$/iu)?.[1],
    url, publisher: first('PB'), place: first('CY', 'PP'), language: first('LA'),
    volume: first('VL'), issue: first('IS'), pages, edition: first('ET'),
  }).filter(([, value]) => value));
  for (const serial of unique('SN')) {
    if (/^\d{4}-?\d{3}[\dX]$/iu.test(serial)) fields.ISSN ??= serial;
    else if (/^(?:\d{9}[\dX]|\d{13})$/iu.test(serial.replace(/[ -]/gu, ''))) fields.ISBN ??= serial;
  }
  const tags = [...new Set(unique('KW').flatMap(value => value.split(';').map(tag => tag.trim())).filter(Boolean))];
  return { title, kind, fields, creators, tags };
}

export function parseRis(source) {
  const references = [];
  let skipped = 0;
  let entries = null;
  function finish() {
    if (!entries) return;
    const item = reference(entries);
    if (item) references.push(item);
    else skipped++;
    entries = null;
  }
  for (const line of source.replace(/^\uFEFF/u, '').split(/\r\n|\n|\r/u)) {
    const field = tagLine.exec(line.trimEnd());
    if (field?.[1] === 'TY') {
      finish();
      entries = [];
    }
    if (!entries) continue;
    if (field?.[1] === 'ER') {
      finish();
    } else if (field) {
      entries.push({ tag: field[1], text: field[2].trim() });
    } else if (line.trim() && entries.length) {
      const last = entries.at(-1);
      last.text = [last.text, line.trim()].filter(Boolean).join('\n');
    }
  }
  finish();
  return { references, skipped };
}

export function parseRisFile(buffer) {
  const bytes = new Uint8Array(buffer);
  const encoding = bytes[0] === 0xff && bytes[1] === 0xfe ? 'utf-16le'
    : bytes[0] === 0xfe && bytes[1] === 0xff ? 'utf-16be' : 'utf-8';
  return parseRis(new TextDecoder(encoding, { fatal: true }).decode(bytes));
}
