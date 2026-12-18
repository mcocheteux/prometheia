import { icon } from './icons.js';

const papers = [
  { id: 'memory', title: 'The architecture of spatial memory', authors: 'M. Sato and L. Anders', journal: 'Journal of Spatial Cognition', year: 2025, collection: 'Spatial cognition', tags: ['Spatial memory', 'Wayfinding'], pages: 2, summary: 'How landmarks, movement, and repeated exposure shape the mental maps people use to navigate unfamiliar spaces.' },
  { id: 'streets', title: 'Reading the city through its street network', authors: 'E. Marin and J. Torres', journal: 'Urban Studies Review', year: 2024, collection: 'Urban systems', tags: ['Street networks'], pages: 2, summary: 'A practical account of how route choices change as pedestrians learn the structure of an unfamiliar city.' },
  { id: 'interfaces', title: 'Designing interfaces for spatial reasoning', authors: 'A. Chen and P. Walker', journal: 'Design Research Notes', year: 2024, collection: 'Interface research', tags: ['Interaction design'], pages: 2, summary: 'An exploratory study of interface patterns that make relationships between places easier to understand.' },
  { id: 'landmarks', title: 'The role of landmarks in route learning', authors: 'S. Patel and N. Klein', journal: 'Journal of Spatial Cognition', year: 2023, collection: 'Spatial cognition', tags: ['Landmarks'], pages: 2, summary: 'A comparison of distinctive objects, route junctions, and directional cues in early route learning.' },
  { id: 'maps', title: 'Maps as instruments of inquiry', authors: 'R. Meier', journal: 'Methods in Geography', year: 2023, collection: 'Interface research', tags: ['Cartography'], pages: 2, summary: 'A survey of visual techniques for exploring geographic data and recording questions that emerge along the way.' },
  { id: 'public', title: 'Measuring the legibility of public space', authors: 'I. Duarte and C. Bell', journal: 'Urban Studies Review', year: 2022, collection: 'Urban systems', tags: ['Public space'], pages: 2, summary: 'A field study on how entrances, sightlines, and paths influence the perception of public space.' },
];
const incoming = [
  { id: 'routes', title: 'Route choice and the everyday city', authors: 'D. Okada', journal: 'Urban Field Notes', year: 2025, collection: 'Urban systems', tags: [], pages: 2, summary: 'A study of everyday pedestrian routes and the decisions people make at junctions.' },
  { id: 'districts', title: 'Navigating unfamiliar districts', authors: 'T. Rahman', journal: 'Applied Geography Notes', year: 2024, collection: 'Spatial cognition', tags: [], pages: 0, summary: 'Field observations on how terminal landmarks influence route selection.' },
];
const collections = ['Spatial cognition', 'Urban systems', 'Interface research'];
const samples = [
  'Participants recalled routes more accurately when landmarks were placed at points where they had to make a decision.',
  'Following the same route twice improved recall of the sequence of turns. Seeing a landmark once was sufficient for most participants to recognise it again.',
];
const app = document.querySelector('#app');
const dialog = document.querySelector('#import-dialog');
const form = document.querySelector('#import-form');
const toast = document.querySelector('#toast');
const storageKey = 'prometheia-demo';
const restored = JSON.parse(
  localStorage.getItem(storageKey) ?? localStorage.getItem('folio-demo') ?? '{}',
);
const state = {
  view: 'library', filter: 'Library', query: '', selected: 'memory', recent: restored.recent || 'memory',
  page: 1, lastPages: restored.lastPages || {}, zoom: 1, stars: new Set(restored.stars || ['memory']),
  highlights: restored.highlights || { 'memory:1': [{ text: samples[0], note: 'Useful for the wayfinding literature review.' }] },
  imported: restored.imported || false, sort: 'year', importTab: 'all', citing: false,
};
if (state.imported) papers.push(...incoming);
const save = () => localStorage.setItem(storageKey, JSON.stringify({
  stars: [...state.stars], highlights: state.highlights, imported: state.imported, recent: state.recent, lastPages: state.lastPages,
}));
const paper = () => papers.find(item => item.id === state.selected);
const escapeHtml = value => String(value).replace(/[&<>"']/g, char => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[char]);
const action = (name, label, glyph, className = '', attributes = '') =>
  `<button type="button" class="${className}" data-action="${name}" ${attributes}>${glyph ? icon(glyph) : ''}${label}</button>`;
const notify = message => {
  toast.textContent = message;
  toast.hidden = false;
  clearTimeout(notify.timeout);
  notify.timeout = setTimeout(() => { toast.hidden = true; }, 2700);
};

function sidebar() {
  const links = [['Library', 'library'], ['Recently opened', 'clock'], ['Starred', 'star']];
  const nav = (label, glyph) => `<button type="button" class="nav-link ${state.view === 'library' && state.filter === label ? 'active' : ''}" data-action="filter" title="${label}" aria-label="${label}" data-value="${label}">${icon(glyph)}<span>${label}</span></button>`;
  return `<aside class="sidebar" aria-label="Library navigation">
    <div class="nav-section">${links.map(([label, glyph]) => nav(label, glyph)).join('')}</div>
    <div class="nav-section"><p class="nav-caption">Collections</p>${collections.map(label => nav(label, 'folder')).join('')}</div>
    <label class="compact-collections"><select id="collection-picker" aria-label="Collections">
      <option value="Library">Collections</option>
      ${collections.map(name => `<option value="${name}" ${state.filter === name ? 'selected' : ''}>${name}</option>`).join('')}
    </select></label>
    <div class="sidebar-foot">
      ${action('import', 'Import library', 'import', 'nav-link import-link')}
      <p class="local"><span></span> Local workspace</p>
    </div>
  </aside>`;
}
function searchBar() {
  return `<label class="search">${icon('search')}<input id="query" type="text" inputmode="search" placeholder="Search your library" value="${escapeHtml(state.query)}" aria-label="Search your library"><kbd>/</kbd></label>`;
}
function filteredPapers() {
  const query = state.query.trim().toLowerCase();
  return papers.filter(item => {
    const matchesText = [item.title, item.authors, item.journal, item.summary, ...(item.id === 'memory' ? samples : [])].join(' ').toLowerCase().includes(query);
    if (!matchesText) return false;
    if (state.filter === 'Starred') return state.stars.has(item.id);
    if (state.filter === 'Recently opened') return item.id === state.recent;
    return state.filter === 'Library' || item.collection === state.filter;
  }).sort((a, b) => state.sort === 'title' ? a.title.localeCompare(b.title) : b.year - a.year);
}
function paperRows(items) {
  return items.length ? items.map(item => `<button type="button" class="paper-row ${item.id === state.selected ? 'selected' : ''}" data-action="select" data-value="${item.id}" aria-pressed="${item.id === state.selected}">
    <span class="file-icon">${icon('paper', 20)}</span><span class="row-title"><strong>${item.title}</strong><small>${item.authors} <span>·</span> ${item.journal}</small></span><span class="year">${item.year}</span><span class="format">${item.pages ? 'PDF' : '—'}</span>
  </button>`).join('') : '<p class="empty">No references found. Try a different search or collection.</p>';
}
function paperHero() {
  const recent = papers.find(item => item.id === state.recent) || papers[0];
  return `<button type="button" class="continue continue-action" data-action="open" data-value="${recent.id}" data-page="${state.lastPages[recent.id] || 1}" aria-label="Resume reading">
    <span class="continue-text"><span class="continue-label">Continue reading</span><span class="continue-title">${recent.title}</span><span class="continue-byline">${recent.authors} · ${recent.year}</span></span>
    <span class="cover-art" aria-hidden="true"><span class="cover-copy"><span class="cover-journal">${recent.journal}</span><b>${recent.title}</b><span>${recent.authors}</span><span class="cover-figure"><i></i><i></i><i></i><i></i></span></span></span>
  </button>`;
}
function inspector(item) {
  if (!item) return `<aside class="inspector" aria-label="Reference details">
    <div class="panel-top"><span>Reference details</span></div><p class="muted">Select a reference to see its details.</p></aside>`;
  const annotations = Object.entries(state.highlights).filter(([key]) => key.startsWith(`${item.id}:`)).flatMap(([key, values]) => values.map(value => ({ ...value, page: key.split(':')[1] })));
  return `<aside class="inspector" aria-label="Reference details">
    <div class="panel-top"><span>Reference details</span>${action('star', icon('star', 19), '', `icon-button ${state.stars.has(item.id) ? 'starred' : ''}`, `aria-label="Star reference" aria-pressed="${state.stars.has(item.id)}"`)}</div>
    <h2>${item.title}</h2><p class="detail-author">${item.authors}</p>
    <div class="detail-actions">${action('open', 'Read paper', 'paper', 'primary', item.pages ? '' : 'disabled')}${action('cite', 'Cite', 'cite', 'secondary', 'aria-haspopup="true"')}</div>
    ${state.citing ? `<div class="citation-options">${action('copy', 'Copy formatted citation', 'cite', 'secondary')}${action('bibtex', 'Download BibTeX', 'import', 'secondary')}</div>` : ''}
    <div class="detail-section"><h3>Abstract</h3><p>${item.summary}</p></div>
    <div class="detail-section"><h3>Publication</h3><dl><div><dt>Journal</dt><dd>${item.journal}</dd></div><div><dt>Year</dt><dd>${item.year}</dd></div><div><dt>Collection</dt><dd>${item.collection}</dd></div></dl></div>
    ${item.tags.length ? `<div class="tags">${item.tags.map(tag => `<span>${tag}</span>`).join('')}</div>` : ''}
    ${annotations.length ? `<div class="detail-section annotation-preview"><h3>Highlights <span>${annotations.length}</span></h3>${annotations.map(value => `<button type="button" data-action="open" data-page="${value.page}">“${escapeHtml(value.text)}” <small>Page ${value.page} ${icon('arrow', 13)}</small></button>`).join('')}</div>` : ''}
  </aside>`;
}
function library() {
  const items = filteredPapers();
  return `<div class="shell">${sidebar()}
    <main class="workspace"><header class="topbar">${searchBar()}${action('import', 'Import', 'import', 'secondary top-import')}</header>
      <div class="workspace-content"><div class="page-title${state.filter === 'Library' ? ' page-title--library' : ''}"><h1>${state.filter}</h1><p>${items.length} ${items.length === 1 ? 'reference' : 'references'}</p></div>
      ${state.filter === 'Library' && !state.query ? paperHero() : ''}
      <section class="list" aria-label="References"><div class="list-head"><h2>${state.query ? 'Search results' : 'References'}</h2>
      <label class="sort"><span>Sort by</span><select id="sort"><option value="year" ${state.sort === 'year' ? 'selected' : ''}>Newest</option><option value="title" ${state.sort === 'title' ? 'selected' : ''}>Title A–Z</option></select></label></div>
      <div class="table-label"><span>Title</span><span>Year</span><span>File</span></div><div id="rows">${paperRows(items)}</div></section></div>
      <footer class="workspace-foot">Illustrative library · Data stays in this browser</footer>
    </main>${inspector(items.some(item => item.id === state.selected) ? paper() : undefined)}</div>`;
}
function markedText(text, highlights) {
  let output = '';
  let offset = 0;
  while (offset < text.length) {
    const matches = highlights.map(({ text: quote }) => ({ quote, start: text.indexOf(quote, offset) }))
      .filter(match => match.start >= 0)
      .sort((a, b) => a.start - b.start || b.quote.length - a.quote.length);
    const match = matches[0];
    if (!match) return output + escapeHtml(text.slice(offset));
    output += escapeHtml(text.slice(offset, match.start));
    output += `<mark>${escapeHtml(match.quote)}</mark>`;
    offset = match.start + match.quote.length;
  }
  return output;
}
function reader() {
  const item = paper();
  const key = `${item.id}:${state.page}`;
  const highlights = state.highlights[key] || [];
  const excerpt = item.id === 'memory' ? samples[state.page - 1] : item.summary;
  return `<div class="reader-shell">
    <header class="reader-top">${action('back', 'Library', 'back', 'secondary')}<div><strong>${item.title}</strong><small>${item.authors} · ${item.year} · Sample document</small></div>
    <div class="reader-controls">${action('prev', icon('back'), '', 'icon-button', `aria-label="Previous page" ${state.page === 1 ? 'disabled' : ''}`)}<span>Page ${state.page} of ${item.pages}</span>${action('next', icon('arrow'), '', 'icon-button', `aria-label="Next page" ${state.page === item.pages ? 'disabled' : ''}`)}<span class="divider"></span>${action('zoom-out', icon('minus'), '', 'icon-button', `aria-label="Zoom out" ${state.zoom <= .75 ? 'disabled' : ''}`)}<span>${Math.round(state.zoom * 100)}%</span>${action('zoom-in', icon('plus'), '', 'icon-button', `aria-label="Zoom in" ${state.zoom >= 1.5 ? 'disabled' : ''}`)}</div></header>
    <main class="reader-stage"><article class="paper-page" style="--zoom:${state.zoom}">
      <header class="journal-line">${item.journal}<span>${item.year}</span></header>
      <h1>${state.page === 1 ? item.title : 'Observations and discussion'}</h1>
      <div class="paper-author">${item.authors}</div>
      <h2>${state.page === 1 ? 'Abstract' : 'Discussion'}</h2><p>${markedText(item.summary, highlights)}</p>
      <h2>${state.page === 1 ? '1. Introduction' : '2. Findings'}</h2>
      <p>${markedText("Moving through an unfamiliar place requires learning which features are reliable enough to guide a decision. A street name, a distinctive building, or the shape of an intersection can each serve that purpose.", highlights)}</p>
      <p>${markedText(excerpt, highlights)}</p>
      <h2>${state.page === 1 ? 'Study setting' : 'Interpretation'}</h2><p>${markedText("Each route was reviewed in the order it was encountered. Observations were recorded separately from participants’ later accounts, allowing both immediate decisions and recalled details to be examined.", highlights)}</p>
      <footer>Illustrative research paper <span>${state.page}</span></footer>
    </article></main>
    <aside class="reader-notes"><div class="panel-top"><span>Annotations</span><span class="count">${highlights.length}</span></div><p class="muted">Select text to capture a passage.</p>
      ${action('highlight', 'Add highlight', 'highlight', 'primary')}
      <div class="note-list">${highlights.map((value, index) => `<article><p>“${escapeHtml(value.text)}”</p><label>Note<textarea data-note="${index}" placeholder="Add a note">${escapeHtml(value.note || '')}</textarea></label><small>Page ${state.page}</small></article>`).join('')}</div>
    </aside></div>`;
}
function importPreview() {
  const fixtures = [...incoming, papers[0]];
  const shown = state.importTab === 'attention' ? fixtures.filter(item => item.id === 'memory' || !item.pages) : fixtures;
  form.innerHTML = `<header class="dialog-top"><span class="document-icon">${icon('import', 27)}</span>${action('close-import', icon('close'), '', 'icon-button', 'aria-label="Close import preview"')}</header>
    <h1 id="import-heading">Review Zotero import</h1><p class="muted">Preview how Prometheia handles a sample Zotero collection.</p>
    <div class="import-summary"><div><strong>3</strong><span>References found</span></div><div><strong>1</strong><span>Missing attachment</span></div><div><strong>1</strong><span>Duplicate</span></div></div>
    <div class="import-tabs" aria-label="Filter preview">
      ${action('import-tab', 'All references', '', '', `data-value="all" aria-pressed="${state.importTab === 'all'}"`)}
      ${action('import-tab', 'Needs attention', '', '', `data-value="attention" aria-pressed="${state.importTab === 'attention'}"`)}
    </div>
    <div class="import-rows">${shown.map(item => `<div><span class="file-icon">${icon('paper')}</span><span><strong>${item.title}</strong><small>${item.authors} · ${item.year}</small></span><span class="import-status ${item.id === 'memory' || !item.pages ? 'attention' : ''}">${item.id === 'memory' ? 'Skip duplicate' : item.pages ? 'Ready' : 'Metadata only'}</span></div>`).join('')}</div>
    <footer><span>${state.imported ? 'Sample references already added.' : 'The sample Zotero library stays untouched.'}</span>${action('confirm-import', 'Add 2 references', 'plus', 'primary', state.imported ? 'disabled' : '')}</footer>`;
}
function render() {
  app.innerHTML = state.view === 'reader' ? reader() : library();
}
function updateLibraryFromSearch(value) {
  const caret = document.querySelector('#query').selectionStart;
  state.query = value;
  if (!filteredPapers().some(item => item.id === state.selected)) {
    state.selected = filteredPapers()[0]?.id || state.selected;
  }
  render();
  const next = document.querySelector('#query');
  next?.focus();
  next?.setSelectionRange(caret, caret);
}
function openPaper(id, page = 1) {
  const entry = papers.find(item => item.id === id);
  if (!entry?.pages) {
    notify('No PDF available for this paper.');
    return;
  }
  selectedPassage = '';
  state.selected = id;
  state.recent = id;
  state.page = page;
  state.lastPages[id] = page;
  state.zoom = 1;
  state.view = 'reader';
  state.citing = false;
  save();
  render();
  document.querySelector('.reader-top button')?.focus();
}
function formatted(item) {
  return `${item.authors} (${item.year}). ${item.title}. ${item.journal}.`;
}
function downloadBibtex(item) {
  const bibtex = `@article{${item.id}${item.year},\n  title = {${item.title}},\n  author = {${item.authors}},\n  journal = {${item.journal}},\n  year = {${item.year}}\n}\n`;
  const url = URL.createObjectURL(new Blob([bibtex], { type: 'application/x-bibtex' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = `${item.id}.bib`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  notify('BibTeX exported');
}
let selectedPassage = '';
document.addEventListener('selectionchange', () => {
  const selection = window.getSelection();
  const node = selection?.anchorNode;
  if (node && document.querySelector('.paper-page')?.contains(node)) {
    selectedPassage = selection.toString().trim();
  }
});
document.addEventListener('click', async event => {
  const target = event.target.closest('[data-action]');
  if (!target || target.disabled) return;
  const { action: command, value, page } = target.dataset;
  if (target.tagName === 'A') event.preventDefault();
  switch (command) {
    case 'filter':
      Object.assign(state, { view: 'library', filter: value || 'Library', query: '', citing: false });
      state.selected = filteredPapers()[0]?.id || state.selected;
      render();
      [...app.querySelectorAll('.nav-link')].find(button => button.dataset.value === state.filter)?.focus();
      break;
    case 'select': {
      const previous = app.querySelector('.paper-row.selected');
      if (previous !== target) {
        previous?.classList.remove('selected');
        previous?.setAttribute('aria-pressed', 'false');
        target.classList.add('selected');
        target.setAttribute('aria-pressed', 'true');
      }
      state.selected = value;
      state.citing = false;
      app.querySelector('.inspector').outerHTML = inspector(paper());
      target.focus();
      break;
    }
    case 'open':
      openPaper(value || state.selected, Number(page || 1));
      break;
    case 'back':
      state.view = 'library';
      render();
      app.querySelector('.paper-row.selected')?.focus();
      break;
    case 'star':
      if (state.stars.has(state.selected)) state.stars.delete(state.selected);
      else state.stars.add(state.selected);
      save();
      render();
      (app.querySelector('[data-action="star"]') || app.querySelector('.nav-link.active'))?.focus();
      break;
    case 'cite':
      state.citing = !state.citing;
      render();
      app.querySelector('[data-action="cite"]')?.focus();
      break;
    case 'copy':
      try {
        await navigator.clipboard.writeText(formatted(paper()));
        notify('Formatted citation copied');
      } catch {
        notify('Clipboard unavailable. Download BibTeX instead.');
      }
      break;
    case 'bibtex':
      downloadBibtex(paper());
      break;
    case 'prev':
    case 'next':
    case 'zoom-out':
    case 'zoom-in': {
      if (command === 'prev') state.page--;
      if (command === 'next') state.page++;
      state.lastPages[state.selected] = state.page;
      save();
      if (command === 'zoom-out') state.zoom -= .25;
      if (command === 'zoom-in') state.zoom += .25;
      selectedPassage = '';
      render();
      const control = app.querySelector(`[data-action="${command}"]`);
      (control.disabled ? app.querySelector('.reader-top button') : control)?.focus();
      break;
    }
    case 'highlight': {
      if (!selectedPassage) {
        notify('Select a passage on the page first.');
        break;
      }
      const key = `${state.selected}:${state.page}`;
      const highlights = state.highlights[key] ||= [];
      if (highlights.some(item => item.text === selectedPassage)) {
        notify('This passage is already highlighted.');
        break;
      }
      highlights.push({ text: selectedPassage, note: '' });
      selectedPassage = '';
      save();
      render();
      app.querySelector('.note-list article:last-child textarea')?.focus();
      break;
    }
    case 'import':
      state.importTab = 'all';
      importPreview();
      dialog.showModal();
      break;
    case 'close-import':
      dialog.close();
      break;
    case 'import-tab':
      state.importTab = value;
      importPreview();
      form.querySelector('[aria-pressed=true]')?.focus();
      break;
    case 'confirm-import':
      if (state.imported) break;
      papers.push(...incoming);
      Object.assign(state, { imported: true, query: '', filter: 'Library', selected: incoming[0].id });
      save();
      dialog.close();
      render();
      app.querySelector('.paper-row.selected')?.focus();
      notify('2 references added. 1 duplicate skipped.');
      break;
  }
});
app.addEventListener('dblclick', event => {
  const row = event.target.closest('.paper-row[data-action="select"]');
  if (row && !dialog.open) openPaper(row.dataset.value);
});
document.addEventListener('input', event => {
  if (event.target.id === 'query') updateLibraryFromSearch(event.target.value);
  if (event.target.matches('[data-note]')) {
    state.highlights[`${state.selected}:${state.page}`][Number(event.target.dataset.note)].note = event.target.value;
    save();
  }
});
document.addEventListener('change', event => {
  if (event.target.id === 'collection-picker') {
    const filter = event.target.value;
    [...app.querySelectorAll('.nav-link')].find(button => button.dataset.value === filter)?.click();
    app.querySelector('#collection-picker')?.focus();
  }
  if (event.target.id === 'sort') {
    state.sort = event.target.value;
    render();
    app.querySelector('#sort')?.focus();
  }
});
document.addEventListener('keydown', event => {
  if (event.key === '/' && !dialog.open && !event.target.matches('input, textarea, select')) {
    event.preventDefault();
    document.querySelector('#query')?.focus();
  }
  if (event.key === 'Enter' && event.target.id === 'query' && filteredPapers()[0]?.pages) {
    event.preventDefault();
    const item = filteredPapers()[0];
    const query = state.query.trim().toLowerCase();
    const matchingPage = item.id === 'memory' && query
      ? samples.findIndex(sample => sample.toLowerCase().includes(query)) + 1
      : 0;
    openPaper(item.id, matchingPage || 1);
  }
});
render();
