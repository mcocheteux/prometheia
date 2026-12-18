export const authors = item => item.authors.join('; ');
export const year = item => item.fields.date?.match(/\b\d{4}\b/)?.[0] || '';
const ZOTERO_DATE_PREFIX = /^\d{4}-(?:0[0-9]|1[0-2])-(?:[0-2][0-9]|3[01]) /u;
const SQL_TIMESTAMP = /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}(?::\d{2})?$/u;

export function publicationDate(item) {
  const date = item?.fields.date ?? '';
  // Zotero stores a sortable date prefix followed by the user's original text.
  if (!item?.zoteroKey || SQL_TIMESTAMP.test(date)) return date;
  return date.replace(ZOTERO_DATE_PREFIX, '');
}

export const journal = item => item.fields.publicationTitle || item.fields.bookTitle || item.fields.publisher || '';
export const hasMissingPdf = item => item.attachments.some(file => file.missingPdfReason);

export const REFERENCES_PER_PAGE = 40;
const RECENT_PAPERS_LIMIT = 40;
const RECENT_PAPERS_KEY = 'prometheia.desktop.recent-papers';
const LEGACY_RECENT_PAPER_KEY = 'prometheia.desktop.recent';

export function loadRecentPapers(storage) {
  try {
    const saved = storage.getItem(RECENT_PAPERS_KEY);
    if (saved) {
      try {
        const papers = JSON.parse(saved);
        if (Array.isArray(papers)) {
          return [...new Set(papers.filter(id => typeof id === 'string' && id))].slice(0, RECENT_PAPERS_LIMIT);
        }
      } catch {
        // A damaged history can still fall back to the last opened paper.
      }
    }
    const legacy = storage.getItem(LEGACY_RECENT_PAPER_KEY);
    return legacy ? [legacy] : [];
  } catch {
    return [];
  }
}

export function recordRecentPaper(storage, history, id) {
  if (history[0] === id) return history;
  const next = [id, ...history.filter(paper => paper !== id)].slice(0, RECENT_PAPERS_LIMIT);
  try {
    storage.setItem(RECENT_PAPERS_KEY, JSON.stringify(next));
    storage.setItem(LEGACY_RECENT_PAPER_KEY, id);
  } catch {
    // The current workspace can still use the in-memory history.
  }
  return next;
}

export function selectionRange(items, anchor, selected) {
  const end = items.findIndex(item => item.id === selected);
  if (end < 0) return [];
  const start = items.findIndex(item => item.id === anchor);
  if (start < 0) return [selected];
  return items.slice(Math.min(start, end), Math.max(start, end) + 1).map(item => item.id);
}

export function referencePage(items, selected) {
  const index = Math.max(0, items.findIndex(item => item.id === selected));
  const start = index - index % REFERENCES_PER_PAGE;
  const end = Math.min(start + REFERENCES_PER_PAGE, items.length);
  return { start, end, rows: items.slice(start, end) };
}

const SEARCH_CACHE_LIMIT = 4_000_000;
const ANNOTATION_SEARCH_CACHE_LIMIT = 8_000_000;
const compareTitles = new Intl.Collator().compare;

function sortedReferences(references, sort) {
  if (sort === 'title' || sort === 'title-desc') {
    const direction = sort === 'title' ? 1 : -1;
    return references.slice().sort((a, b) => direction * compareTitles(a.title, b.title));
  }
  if (sort === 'file' || sort === 'file-desc') {
    const rank = item => item.attachments.some(file => file.available) ? 0 : hasMissingPdf(item) ? 1 : 2;
    const direction = sort === 'file' ? 1 : -1;
    return references.slice().sort((a, b) => direction * (rank(a) - rank(b)) || compareTitles(a.title, b.title));
  }
  const dated = references.map(item => ({ item, year: Number(year(item) || -1) }));
  const direction = sort === 'year-asc' ? 1 : -1;
  dated.sort((a, b) => (a.year < 0) - (b.year < 0) || direction * (a.year - b.year) || compareTitles(a.item.title, b.item.title));
  return dated.map(({ item }) => item);
}

function searchText(text) {
  // Fold Latin accents while preserving meaningful marks in other scripts.
  return text.toLowerCase().replace(/[^\x00-\x7f]+/gu, (segment, index, lower) => {
    // A decomposed accent may be separated from its ASCII base by the match.
    const prefix = /^\p{M}/u.test(segment) ? lower.slice(Math.max(0, index - 1), index) : '';
    return (prefix + segment).normalize('NFD').replace(/(\p{Script=Latin})\p{M}+/gu, '$1')
      .normalize('NFC').slice(prefix.length);
  });
}

export function createReferenceView() {
  let snapshot;
  let researchSnapshot;
  let inbox;
  let searchable;
  let annotationText;
  let cachedLength;
  let annotationLength;
  let ordered;
  let byId;
  let previous;

  const view = (references, research, { filter, query, sort, recent, saved, group, starRevision }) => {
    if (references !== snapshot) {
      snapshot = references;
      searchable = new Map();
      annotationText = new Map();
      cachedLength = 0;
      annotationLength = 0;
      ordered = new Map();
      byId = undefined;
      previous = undefined;
    }
    if (research !== researchSnapshot) {
      researchSnapshot = research;
      inbox = new Set(research.inbox.map(id => research.merged[id] || id));
      previous = undefined;
    }
    const term = searchText(query.trim()).replace(
      /^(?:https?:\/\/(?:dx\.)?doi\.org\/|doi:\s*)(?=10\.\d{4,9}\/\S+$)/u, '',
    );
    const stars = filter === 'starred' ? starRevision : undefined;
    const history = filter === 'recent' ? recent : undefined;
    const sameScope = previous && previous.filter === filter && previous.sort === sort && previous.stars === stars
      && previous.history === history && previous.saved === saved && previous.group === group;
    if (sameScope && previous.term === term) return previous.items;

    let sorted;
    if (filter === 'recent') {
      const ids = new Set(history.map(id => research.merged[id] || id));
      if (ids.size) byId ??= new Map(references.map(item => [item.id, item]));
      sorted = [...ids].map(id => byId.get(id)).filter(Boolean);
      if (sort !== 'recent') sorted = sortedReferences(sorted, sort);
    } else {
      if (!ordered.has(sort)) ordered.set(sort, sortedReferences(references, sort));
      sorted = ordered.get(sort);
    }
    const terms = [...term.matchAll(/"([^"]+)"|([^\s"]+)/gu)].map(match => match[1] ?? match[2]);
    // Every earlier term must still be implied by at least one new term.
    // Backspaces, quote changes that broaden matches, and scope changes start over.
    const narrower = sameScope && previous.terms.every(part => terms.some(next => next.includes(part)));
    const candidates = narrower ? previous.items : sorted;
    const unfiltered = !terms.length && (narrower || (!group && (filter === 'library' || filter === 'recent')));
    const matches = unfiltered ? candidates : candidates.filter(item => {
      if (!narrower) {
        const inScope = (!group || group.has(item.id)) && (filter === 'library' || saved ||
          (filter === 'inbox' && inbox.has(item.id)) ||
          (filter === 'starred' && item.starred) ||
          filter === 'recent' ||
          (filter === 'missing-pdfs' && hasMissingPdf(item)) ||
          item.collections.includes(filter));
        if (!inScope || !terms.length) return inScope;
      }
      let text = searchable.get(item.id);
      if (text === undefined) {
        text = searchText([item.title, authors(item), journal(item), year(item), item.fields.DOI, item.fields.ISBN,
          item.fields.citationKey, ...item.tags, item.fields.abstractNote].join(' '));
        if (text.length <= 2048 && cachedLength + text.length <= SEARCH_CACHE_LIMIT) {
          searchable.set(item.id, text);
          cachedLength += text.length;
        }
      }
      if (terms.every(part => text.includes(part))) return true;
      if (!item.annotations.length) return false;

      // Preserve phrase matches across the metadata and annotation boundary,
      // but skip normalizing annotations when metadata already answers the query.
      let normalized = annotationText.get(item.id);
      if (normalized === undefined) {
        normalized = searchText(item.annotations.map(row => row.text).join(' '));
        if (normalized.length <= 32_768 && annotationLength + normalized.length <= ANNOTATION_SEARCH_CACHE_LIMIT) {
          annotationText.set(item.id, normalized);
          annotationLength += normalized.length;
        }
      }
      const withAnnotations = text + ' ' + normalized;
      return terms.every(part => withAnnotations.includes(part));
    });
    const items = narrower && matches.length === candidates.length ? candidates : matches;
    previous = { filter, term, terms, sort, history, saved, group, items, stars };
    return items;
  };
  view.invalidateReference = (id, orderChanged = false) => {
    if (orderChanged) ordered?.clear();
    cachedLength -= searchable?.get(id)?.length ?? 0;
    searchable?.delete(id);
    annotationLength -= annotationText?.get(id)?.length ?? 0;
    annotationText?.delete(id);
    previous = undefined;
  };
  return view;
}
