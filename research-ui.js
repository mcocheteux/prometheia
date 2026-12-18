import { button, escape, quiet, value } from './reading-ui.js';
import { capturePage } from './extension/capture.mjs';

export const doiKey = input => (input || '').trim().toLowerCase().replace(/^(https?:\/\/(dx\.)?doi\.org\/|doi:\s*)/, '');
const normalize = input => input.normalize('NFKD').toLowerCase().replace(/\p{M}/gu, '').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
const validDoi = doi => /^10\.\d{4,9}\/\S+$/u.test(doi);
const eligibleReference = item => item.kind !== 'note' && item.kind !== 'attachment';
const authorKey = author => normalize(author).split(' ').sort().join(' ');
const publicationYear = item => item.fields.date?.match(/\b\d{4}\b/)?.[0] || '';

export function mergeLibrary(references, aliases) {
  const mergedIds = Object.keys(aliases);
  if (!mergedIds.length) return references;
  const keeperIds = new Set(mergedIds.map(id => aliases[id]));
  const papers = new Map(references.filter(item => !Object.hasOwn(aliases, item.id))
    .map(item => [item.id, keeperIds.has(item.id) ? { ...item } : item]));
  for (const original of references) {
    if (!Object.hasOwn(aliases, original.id)) continue;
    const keeper = papers.get(aliases[original.id]);
    if (!keeper) continue;
    keeper.attachments = [...keeper.attachments, ...original.attachments.map(file => ({ ...file, sourceReference: original.id }))];
    keeper.notes = [...keeper.notes, ...original.notes];
    keeper.annotations = [...keeper.annotations, ...original.annotations];
    keeper.collections = [...new Set([...keeper.collections, ...original.collections])];
    keeper.tags = [...new Set([...keeper.tags, ...original.tags])];
    keeper.fields = { ...original.fields, ...keeper.fields };
    if (!keeper.authors.length) keeper.authors = original.authors;
    if (!keeper.creators.length) keeper.creators = original.creators;
    keeper.starred ||= original.starred;
  }
  return [...papers.values()];
}

export function duplicatePairs(references) {
  const dois = new Map();
  const titles = new Map();
  const pairs = new Map();
  for (const item of references) {
    if (!eligibleReference(item)) continue;
    const doi = doiKey(item.fields.DOI);
    const title = normalize(item.title);
    const year = publicationYear(item);
    const author = authorKey(item.authors[0] || '');
    const titleKey = title.length >= 12 && (year || author) ? JSON.stringify([title, year, author]) : '';
    for (const [groups, key, reason] of [[dois, doi, 'Same DOI'], [titles, titleKey, 'Same title and publication details']]) {
      if (!key) continue;
      const previous = groups.get(key);
      if (previous && !(reason !== 'Same DOI' && doi && doiKey(previous.fields.DOI) && doiKey(previous.fields.DOI) !== doi)) {
        const pairKey = JSON.stringify([previous.id, item.id]);
        if (!pairs.has(pairKey)) pairs.set(pairKey, { left: previous, right: item, reason });
      } else if (!previous) groups.set(key, item);
    }
  }
  return [...pairs.values()];
}

function duplicateCandidate(item) {
  const doi = doiKey(item.fields.DOI);
  const title = normalize(item.title);
  const year = publicationYear(item);
  const authors = item.authors.map(authorKey).filter(Boolean);
  const keys = [];
  if (doi) keys.push(JSON.stringify(['doi', doi]));
  if (title.length >= 12 && (year || authors[0])) {
    keys.push(JSON.stringify(['publication', title, year, authors[0] || '']));
  }
  // Detect ambiguous titles even when a competing record is missing the author.
  if (title.length >= 12 && year) keys.push(JSON.stringify(['title-year', title, year]));
  const publication = title.length >= 12 && year && authors.length
    ? JSON.stringify([title, year, item.kind, authors]) : '';
  return { item, doi, publication, keys };
}

function chooseKeeper(candidates, existingKeeper) {
  if (existingKeeper) return existingKeeper.item;
  const rank = ({ item, doi }) => [
    Number(validDoi(doi)),
    Number(item.attachments.some(file => file.available)),
    Object.entries(item.fields).filter(([key, value]) => key !== 'title' && key !== 'citationKey' && value?.trim()).length,
    item.notes.length + item.annotations.length,
  ];
  return candidates.map(candidate => ({ item: candidate.item, rank: rank(candidate) })).sort((a, b) => {
    for (let index = 0; index < a.rank.length; index++) {
      if (a.rank[index] !== b.rank[index]) return b.rank[index] - a.rank[index];
    }
    return a.item.id < b.item.id ? -1 : a.item.id > b.item.id ? 1 : 0;
  })[0].item;
}

export function duplicateResolution(references, aliases = {}) {
  const candidates = mergeLibrary(references, aliases).filter(eligibleReference).map(duplicateCandidate);
  const components = new Map();
  const aliasDois = new Map();
  for (const item of references) {
    if (!Object.hasOwn(aliases, item.id)) continue;
    const keeper = aliases[item.id];
    if (!aliasDois.has(keeper)) aliasDois.set(keeper, []);
    aliasDois.get(keeper).push(doiKey(item.fields.DOI));
  }
  for (const candidate of candidates) {
    for (const key of candidate.keys) {
      if (!components.has(key)) components.set(key, []);
      components.get(key).push(candidate);
    }
  }

  const seen = new Set();
  const groups = [];
  let review = 0;
  for (const candidate of candidates) {
    if (seen.has(candidate)) continue;
    seen.add(candidate);
    const connected = [candidate];
    for (const member of connected) {
      for (const key of member.keys) {
        const neighbors = components.get(key);
        if (!neighbors) continue;
        components.delete(key);
        for (const neighbor of neighbors) {
          if (seen.has(neighbor)) continue;
          seen.add(neighbor);
          connected.push(neighbor);
        }
      }
    }
    if (connected.length < 2) continue;

    const dois = new Set(connected.flatMap(member => [member.doi, ...(aliasDois.get(member.item.id) || [])]).filter(Boolean));
    const existing = connected.filter(member => aliasDois.has(member.item.id));
    const sameDoi = validDoi(candidate.doi) && connected.every(member => member.doi === candidate.doi);
    const samePublication = candidate.publication && connected.every(member => member.publication === candidate.publication);
    const conflictingDetails = ['publicationTitle', 'ISBN', 'edition', 'volume', 'issue'].some(field => {
      const values = connected.map(({ item }) => normalize(item.fields[field] || '')).filter(Boolean);
      return new Set(values).size > 1;
    });
    // Every record must agree on one strong identity. A chain of weaker matches is review only.
    if (dois.size > 1 || existing.length > 1 || (!sameDoi && (!samePublication || conflictingDetails))) {
      review++;
      continue;
    }
    const keeper = chooseKeeper(connected, existing[0]);
    const copies = connected.map(({ item }) => item).filter(item => item.id !== keeper.id)
      .sort((a, b) => a.id < b.id ? -1 : 1);
    groups.push({ keeper, copies, reason: sameDoi ? 'Same DOI' : 'Same title, authors and year' });
  }
  groups.sort((a, b) => a.keeper.id < b.keeper.id ? -1 : 1);
  return { groups, review };
}

export function referenceSummary(item) {
  const files = item.attachments.length;
  const notes = item.notes.length;
  return [
    item.fields.date?.match(/\b\d{4}\b/)?.[0],
    item.fields.citationKey || item.zoteroKey,
    `${files} ${files === 1 ? 'file' : 'files'}`,
    notes && `${notes} ${notes === 1 ? 'note' : 'notes'}`,
    item.annotations.length && `${item.annotations.length} annotations`,
  ].filter(Boolean).join(' · ');
}

export const sourceLink = (attachment, page, rects = []) => {
  const params = new URLSearchParams({ attachment, page });
  if (rects.length) params.set('rects', JSON.stringify(rects.slice(0, 16)));
  return 'prometheia://open?' + params;
};

export const pdfMatchLabels = {
  all: 'All words', near: 'Nearby words', phrase: 'Exact phrase', any: 'Any word',
};

function highlightSearchTerms(excerpt, terms) {
  return excerpt.split(/([\p{L}\p{N}][\p{L}\p{N}\p{M}]*)/gu).map(part =>
    terms.has(normalize(part)) ? `<mark>${escape(part)}</mark>` : escape(part)).join('');
}

function pdfResultRows(pages, query) {
  const terms = new Set(normalize(query).split(' ').filter(Boolean));
  return pages.map(hit => {
    const title = escape(hit.title);
    const target = `${value(hit.attachment)} data-page="${hit.page}"`;
    return `<article class="pdf-result-row">
      ${button('open-pdf-hit', `<span class="pdf-result-heading"><strong>${title}</strong>
        <small>Open page ${hit.page}${hit.ocr ? ' · Recognized text' : ''}</small></span>
        <span class="pdf-result-excerpt">${highlightSearchTerms(hit.excerpt, terms)}</span>`, '', 'pdf-result', target)}
      ${button('copy-pdf-hit', 'Copy with citation', 'cite', 'secondary small-button pdf-result-copy',
        `${target} aria-label="Copy with citation for ${title}, PDF page ${hit.page}"`)}
    </article>`;
  }).join('');
}

export function pdfSearchPreview(state) {
  const { hits, searching, error, hasMore, coverage, collection } = state.pdfSearch;
  if (!state.query.trim()) return '';
  const status = coverage?.collection === collection ? coverage : null;
  const needsIndex = status && status.available > 0 && !status.indexed;
  const summary = searching ? 'Searching indexed PDFs…' : error ? 'PDF search unavailable' :
    hits.length ? `${hits.length.toLocaleString()}${hasMore ? '+' : ''} matching ${hits.length === 1 ? 'page' : 'pages'}` :
    needsIndex ? 'No PDFs indexed yet' : status?.available === 0 ? 'No local PDFs' : 'No matches in indexed PDFs';
  return `<section class="unified-pdf-results" aria-label="PDF text results">
    <div class="unified-pdf-heading"><h2>PDF text</h2><span role="status">${summary}</span>
      ${button('search-pdf-mode', hits.length ? 'View all pages' : needsIndex ? 'Index PDFs' : 'Search options', '', 'quiet-action small-button')}</div>
    ${!searching && hits.length ? `<div class="pdf-results">${pdfResultRows(hits.slice(0, 2), state.query)}</div>` : ''}</section>`;
}

export function pdfResults(state, saved, collections) {
  const { collection, matchMode, hits, coverage, indexing, paused, done, total, searching, hasMore,
    loadingMore, error, indexError, statusError } = state.pdfSearch;
  const unavailable = collection && !collections.some(row => row.id === collection);
  const status = !unavailable && coverage?.collection === collection ? coverage : null;
  const failures = status?.failures || [];
  const scopeLabel = collection ? 'this folder' : 'your library';
  const indexed = status?.indexed ?? 0;
  const available = status?.available ?? 0;
  const withoutText = status?.withoutText ?? 0;
  const indexLabel = paused ? 'Resume library indexing' : 'Index library PDFs';
  const morePages = hits.findIndex(hit => hit.paperPosition > 1);
  const empty = !state.query.trim() ? 'Enter words to search PDF text.'
    : !status ? 'No matching pages.'
    : !available ? `There are no local PDFs in ${scopeLabel}.`
    : !indexed ? `No PDFs in ${scopeLabel} are indexed yet. Index the library to search their text.`
    : indexed === withoutText ? `The indexed PDFs in ${scopeLabel} have no searchable text.`
    : indexed < available ? 'No matches in the PDFs indexed so far.'
    : `No matching pages in ${scopeLabel}.`;
  return `<div class="page-title"><h1>${escape(saved?.name || 'PDF text')}</h1>
    <p>Find text across indexed PDFs and open the matching page.</p></div>
    <div class="research-toolbar">
      ${collections.length || unavailable ? `<label class="research-select"><span>Search in</span>
        <select id="pdf-collection-scope">
          <option value="">Entire library</option>
          ${unavailable ? `<option value="${escape(collection)}" selected>Folder unavailable</option>` : ''}
          ${collections.map(row => `<option value="${escape(row.id)}" ${row.id === collection ? 'selected' : ''}>${'  '.repeat(Math.min(row.depth, 7))}${escape(row.name)}</option>`).join('')}
        </select></label>` : ''}
      <label class="research-select"><span>Match</span>
        <select id="pdf-match-mode">
          ${Object.entries(pdfMatchLabels).map(([mode, label]) => `<option value="${mode}" ${mode === matchMode ? 'selected' : ''}>${label}</option>`).join('')}
        </select></label>
      ${indexing ? button('pause-index', paused ? 'Pausing…' : 'Pause indexing', '', 'secondary',
          `data-pdf-index-action ${paused ? 'aria-disabled="true"' : ''}`)
        : button('index-pdfs', indexLabel, 'search', 'secondary', 'data-pdf-index-action')}
      ${saved ? button('remove-search', 'Remove saved search', '', 'secondary', value(saved.id))
        : button('save-search', 'Save search', 'plus', 'secondary', state.query.trim() && !unavailable ? '' : 'disabled')}
    </div>
    ${!unavailable ? `<p class="muted pdf-index-coverage" role="status">${status
      ? `${indexed.toLocaleString()} of ${available.toLocaleString()} local PDFs indexed in ${scopeLabel}${status.pending
        ? ` · ${status.pending.toLocaleString()} waiting` : ''}.`
      : statusError ? 'Index coverage could not be loaded.' : 'Checking PDF index coverage…'}</p>` : ''}
    ${indexing ? `<div class="pdf-index-progress">
      <label for="pdf-index-progress">Indexing PDFs</label>
      <progress id="pdf-index-progress" value="${done}" max="${total}"></progress>
      <span id="pdf-index-count" aria-hidden="true">${done.toLocaleString()} of ${total.toLocaleString()}</span>
    </div>` : paused ? quiet('Library indexing is paused.') : ''}
    ${indexError ? `<p class="form-error" role="alert">${escape(indexError)}</p>` : ''}
    ${error ? `<p class="form-error" role="alert">${escape(error)}</p>` : ''}
    ${failures.length ? `<section class="pdf-index-failures" aria-label="PDFs that could not be indexed">
      <h2>${failures.length.toLocaleString()} ${failures.length === 1 ? 'PDF needs attention' : 'PDFs need attention'}</h2>
      <ul>${failures.map(file => `<li><div><strong>${escape(file.title)}</strong>
        <p class="muted">${escape(file.filename)} · ${escape(file.reason)}</p></div>
        <div class="research-toolbar">${button('open-index-pdf', 'Open PDF', 'paper', 'secondary small-button', value(file.attachment))}
        ${button('retry-index-pdf', 'Retry', '', 'secondary small-button', `${value(file.attachment)} aria-label="Retry indexing ${escape(file.filename)}"`)}</div></li>`).join('')}</ul>
    </section>` : ''}
    ${withoutText ? quiet(`${withoutText.toLocaleString()} ${withoutText === 1 ? 'indexed PDF has' : 'indexed PDFs have'} no searchable text. Open a scanned PDF and choose Recognize text to add it to library search.`) : ''}
    ${hits.length ? `<p class="muted pdf-result-count" role="status">Showing ${hits.length.toLocaleString()} matching ${hits.length === 1 ? 'page' : 'pages'}${hasMore ? ' so far' : ''}.</p>` : ''}
    <div class="pdf-results">${unavailable ? quiet('Choose an available collection to search.') : searching ? '<p class="muted" role="status">Searching PDFs…</p>' :
      hits.length ? morePages < 0 ? pdfResultRows(hits, state.query)
        : `<h2>Best match per paper</h2>${pdfResultRows(hits.slice(0, morePages), state.query)}
          <h2>More matching pages</h2>${pdfResultRows(hits.slice(morePages), state.query)}` :
      quiet(empty)}</div>
    ${hasMore ? button('more-pdf-hits', loadingMore ? 'Loading…' : 'Show more matching pages', '', 'secondary',
      loadingMore ? 'aria-disabled="true"' : '') : ''}`;
}

export function duplicatesView(pairs) {
  return `<div class="page-title"><h1 tabindex="-1">Duplicates</h1><p>Review matching references and choose which record leads the combined entry.</p></div>
    ${pairs.length ? `<div class="research-toolbar">${button('resolve-duplicates', 'Resolve all', 'check', 'primary')}</div>` + pairs.map((pair,index) => `<div class="duplicate-row">
      <div><small>${escape(pair.reason)}</small><strong>${escape(pair.left.title)}</strong>
      <p class="muted">${escape(referenceSummary(pair.left))}</p></div>
      <div><strong>${escape(pair.right.title)}</strong><p class="muted">${escape(referenceSummary(pair.right))}</p></div>
      ${button('review-merge', 'Review', 'arrow', 'secondary', value(index))}
    </div>`).join('') : quiet('No matching DOI or publication details were found.')}`;
}

export function projectOptions(projects, active) {
  return projects.map(row => `<option value="${row.id}" ${row.id === active ? 'selected' : ''}>${escape(row.name)}</option>`).join('');
}

function sourceButton(source, rects, title, sourceKey) {
  return button('open-research-source', escape(title), 'arrow', 'secondary small-button',
    `${value(source.attachment)} data-page="${source.page}" data-source-key="${sourceKey}"
     data-rects="${escape(JSON.stringify(rects || []))}"`);
}

export function projectSources(state, project) {
  return project?.folder ? state.library.references.filter(item => item.collections.includes(project.folder) && eligibleReference(item)) : [];
}

export function projectsView(state, titleFor, bibliographies = []) {
  const { projects } = state.research;
  const { clips, evidence } = state.projectContent;
  const report = state.projectExport?.project === state.project ? state.projectExport : null;
  const project = projects.find(row => row.id === state.project);
  const busy = state.projectExporting ? 'disabled' : '';
  const folder = state.library.collections.find(row => row.id === project?.folder);
  const papers = projectSources(state, project);
  const links = bibliographies.filter(item => folder && item.collection === folder.id);
  const canExport = state.projectContent.project === project?.id && Boolean(clips.length || evidence.length || papers.length);
  return `<div class="page-title"><h1>Projects</h1><p>Keep clips and evidence together with their source pages.</p></div>
    <div class="research-toolbar">${projects.length ? `<label class="research-select"><span>Project</span><select id="research-project">${projectOptions(projects, state.project)}</select></label>` : ''}
      ${button('new-project', 'New project', 'plus', projects.length ? 'secondary' : 'primary')}
      ${button('agent-proposals', state.research.proposalCount ? `Agent proposals (${state.research.proposalCount})` : 'Agent proposals', '', 'secondary')}
      ${project ? `${button('rename-project', 'Rename', 'edit', 'secondary', `${busy} aria-label="Rename project"`)}
        ${button('export-project', state.projectExporting ? 'Exporting project…' : 'Export project',
          'folder', 'secondary', state.projectExporting || !canExport ? 'disabled' : '')}
        ${button('delete-project', 'Delete', '', 'secondary danger-button', `${busy} aria-label="Delete project"`)}` : ''}</div>
    ${report ? `<div class="project-export-result">
      <div class="bibliography-location"><strong>Export folder</strong><span>${escape(report.directory)}</span></div>
      ${button('copy-project-export', 'Copy folder path', 'link', 'secondary small-button')}
    </div>` : ''}
    ${project ? `<section class="research-section project-sources">
      <div class="section-actions"><h2>Sources${folder ? ` <small>${papers.length}</small>` : ''}</h2>
        ${button('project-folder', folder ? 'Change folder' : 'Link a folder', 'folder', 'secondary small-button')}</div>
      ${folder ? `<div class="project-source-actions">
        ${button('filter', escape(folder.name), 'folder', 'secondary small-button', value(folder.id))}
        ${button('bibliography-settings', links.length ? 'Manage linked BibTeX' : 'Link BibTeX', 'cite', 'secondary small-button', value(folder.id))}
        ${links.length ? `<span class="muted">${links.length} linked ${links.length === 1 ? 'file' : 'files'}</span>` : ''}
      </div>
      ${papers.length ? `<ul class="project-source-list">${papers.slice(0, 6).map(item =>
        `<li>${button('open-project-reference', escape(item.title), 'paper', 'folder-path-link', value(item.id))}</li>`).join('')}</ul>
        ${papers.length > 6 ? button('filter', `View all ${papers.length} sources`, 'arrow', 'secondary small-button', value(folder.id)) : ''}`
        : quiet('Add papers to this folder as you find sources.')}`
      : quiet('Link a folder to bring its reading list and bibliography into this project.')}
      </section>` : ''}
    ${state.project ? `<section class="research-section"><div class="section-actions"><h2>Clips <small>${clips.length}</small></h2></div>
      ${clips.length ? clips.map(([id,clip]) => `<article class="research-clip">${clip.image ? `<img src="${escape(clip.image)}" alt="${escape(clip.text || 'Clipped PDF region')}">` : ''}
        ${clip.text ? `<p>${escape(clip.text)}</p>` : ''}<div class="research-toolbar">
          ${sourceButton(clip, clip.rects, `Page ${clip.page} · ${titleFor(clip.attachment)}`, `clip-${id}`)}
          ${button('copy-clip', 'Copy with citation', 'cite', 'secondary small-button', value(id))}
          ${button('remove-clip', 'Remove', '', 'secondary small-button', value(id))}
        </div></article>`).join('') : quiet('Open a PDF and choose Clip text or Clip region to save something here.')}</section>
      <section class="research-section"><div class="section-actions"><h2>Evidence table</h2>
       <div class="research-toolbar">${button('draft-evidence', 'Review agent draft', '', 'secondary small-button')}
       ${button('new-evidence', 'Add row', 'plus', 'primary small-button')}</div></div>
       ${evidence.length ? `<div class="evidence-table"><table role="table" aria-label="Project evidence">
         <thead role="rowgroup"><tr role="row">${['Source', 'Method', 'Sample', 'Finding', 'Limitation', 'Actions']
           .map(label => `<th scope="col" role="columnheader">${label}</th>`).join('')}</tr></thead>
         <tbody role="rowgroup">${evidence.map(([id,row]) => `<tr role="row">
            <td role="cell">${sourceButton(row, [], `p. ${row.page} · ${titleFor(row.attachment)}`, `evidence-${id}`)}</td>
            ${[['method','Method'],['sample','Sample'],['finding','Finding'],['limitation','Limitation']]
              .map(([field,label]) => `<td role="cell"><span class="evidence-field-label" aria-hidden="true">${label}</span>${escape(row[field])}</td>`).join('')}
            <td role="cell">${button('edit-evidence', 'Edit', 'edit', 'secondary small-button', value(id))}</td></tr>`).join('')}</tbody></table></div>`
          : quiet('Add a finding with its PDF page, or review evidence drafted by an agent.')}</section>`
      : quiet('Create a project to start saving clips and comparing papers.')}`;
}

export function captureBookmark() {
  return `javascript:(()=>{const link=(${capturePage.toString()})();if(link)location.href=link})()`;
}
