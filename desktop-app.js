import { paneDivider, mountPaneSizing } from './workspace-panels.js';
import { keyboardShortcuts } from './keyboard-shortcuts.js';
import { icon } from './icons.js';
import { contextMenu } from './context-menu.js';
import { formatSearchPassage } from './project-export.js';
import { appearance, appearanceOptions, setAppearance } from './appearance.js';
import { rememberFocus, restoreFocus } from './control-focus.js';
import * as desktop from './desktop.js';
import { createDesktopIntentQueue } from './desktop-intents.js';
import { updatePdfPreview, updateReadingPreview } from './pdf-preview.js';
import { agentAccessSummary, agentForm, agentSavedStatus, backupForm, clientConfig, clientSetupHint, isCloudProvider, settingsSwitch, syncConflictForm, syncForm } from './settings-ui.js';
import { localPdfForm } from './local-pdf-ui.js';
import { bibliographyImportForm } from './bibliography-import-ui.js';
import { mountPaperMap, paperGraphForm } from './paper-graph-ui.js';
import { collectionScope, libraryStats } from './library-stats.js';
import { citationMapGroups, mountGroupMap, researchGroupResults, researchGroupsForm } from './research-groups-ui.js';
import { linkedBibliography } from './linked-bibtex.js';
import { citationStyles, cslJsonBibliography, cslRecord } from './csl.js';
import { sanitizeBibliographyMarkup } from './citation-markup.js';
import { citationKey, citationMetadata, isBibliographyReference, writingCitation } from './citation-keys.js';
import { createResearchFlow, researchCommands, researchDialogs } from './research-flow.js';
import { doiKey, duplicatePairs, duplicatesView, mergeLibrary, pdfResults, pdfSearchPreview, projectsView } from './research-ui.js';
import { authors, createReferenceView, hasMissingPdf, journal, loadRecentPapers, publicationDate, recordRecentPaper,
  referencePage, REFERENCES_PER_PAGE, selectionRange, year } from './library-view.js';
import { escape, button, value, quiet, importedNotes, noteBody, annotationsPanel, readerAnnotations, readerTabs, readerPageStatus, readerView, searchStatus, readerZoomLevels, adjacentReaderZoom, readerContents } from './reading-ui.js';

const root = document.querySelector('#app');
const refreshPaneDividers = mountPaneSizing(root);
const dialog = document.querySelector('#import-dialog');
const form = document.querySelector('#import-form');
const toast = document.querySelector('#toast');
const readingUndo = document.querySelector('#reading-undo');
const contextual = contextMenu(reportError);
const dropTarget = document.querySelector('#pdf-drop-target');
const readerSessionKey = 'prometheia.desktop.open-pdfs';
const readerAnnotationsKey = 'prometheia.desktop.annotations-open';
const citationAutoPreference = 'prometheia.crossref.auto-check';
const automaticCitationsEnabled = () => localStorage.getItem(citationAutoPreference) === 'enabled';
const citationRefreshAge = 7 * 24 * 60 * 60; // seconds
const activeTabSelector = '[data-desktop="activate-tab"][aria-pressed="true"]';
let readerUse = 0;
let readerWheel;
let readerScrollTimer;
let dialogOpener;
let catalogRevision = 0;
let githubLookupRevision = 0;
let savedSearchesOpen = false;
let inspectorOpen = false;
const compactLibrary = matchMedia('(max-width: 940px)');
const inspectorVisible = () => compactLibrary.matches ? inspectorOpen : Boolean(root.querySelector('#reference-details h2'));
const compactReader = matchMedia('(max-width: 960px), (max-height: 560px)');
const annotationsPreference = () => readerAnnotationsKey + (compactReader.matches ? '.compact' : '');
function loadAnnotationsPreference() {
  try {
    const saved = localStorage.getItem(annotationsPreference());
    if (saved !== null) return saved === 'true';
  } catch { /* The panel is available with blocked browser storage. */ }
  return !compactReader.matches;
}
let annotationsOpen = loadAnnotationsPreference();
const expandedCollections = new Set();
const starWrites = new Set();
const state = {
  library: { references: [], collections: [] }, filter: 'library', selected: null, query: '', searchOrigin: null,
  rawReferences: [],
  selection: null, selectionAnchor: null, selectionChecks: false,
  group: null,
  research: { inbox: [], merged: {}, searches: [], projects: [] },
  project: null, projectContent: { project: null, clips: [], evidence: [] },
  pdfSearch: { collection: null, matchMode: 'all', hits: [], coverage: null, indexing: false, searching: false, error: '' },
  sort: 'year', recentSort: 'recent', ready: false, error: '', busy: false,
  source: null, linkedBase: null, previousLinkedBase: '', linkedBaseDraft: '', pdfLocations: new Map(), report: null, dialog: '', dialogError: '',
  reader: null, tabs: [], recent: loadRecentPapers(localStorage),
};

const current = () => state.library.references.find(item => item.id === state.selected);
const readable = item => item.attachments.filter(file => file.available);

const lastReadPdfKey = reference => 'prometheia.desktop.last-pdf.' + reference;
function preferredPdf(item, files = readable(item)) {
  if (files.length > 1) {
    try {
      const last = localStorage.getItem(lastReadPdfKey(item.id));
      return files.find(file => file.id === last) || files[0];
    } catch {
      return files[0];
    }
  }
  return files[0];
}

function rememberOpenedPdf(reader) {
  state.recent = recordRecentPaper(localStorage, state.recent, reader.item.id);
  try {
    localStorage.setItem(lastReadPdfKey(reader.item.id), reader.file.id);
  } catch {
    // The open tab still retains its position when browser storage is unavailable.
  }
}

const bibliography = linkedBibliography(() => ({
  references: state.rawReferences, collections: state.library.collections, aliases: state.research.merged,
}), paused => {
  if (dialog.open && state.dialog === 'bibliography' && !state.busy) {
    const active = document.activeElement;
    const position = form.querySelector('.linked-bibtex-body')?.scrollTop ?? 0;
    showBibliography();
    form.querySelector('.linked-bibtex-body').scrollTop = position;
    if (active?.name === 'bibliography_scope') form.elements.bibliography_scope.focus();
    else {
      const match = [...form.querySelectorAll('[data-desktop]')].find(element =>
        element.dataset.desktop === active?.dataset.desktop && element.dataset.value === active?.dataset.value);
      (match ?? form.querySelector('[data-desktop="link-bibliography"]')).focus();
    }
  } else if (!dialog.open && paused) notice('An automatic bibliography paused. Open Linked BibTeX for details.');
});
const currentSearch = () => state.research.searches.find(row => state.filter === 'search:' + row.id);
const pdfMode = () => state.filter === 'pdf-search' || Boolean(currentSearch()?.pdf);
const searchScope = () => state.library.collections.find(row => row.id === state.filter)?.id ?? null;
const supportsUnifiedSearch = () => !pdfMode() && !state.group && (state.filter === 'library' || Boolean(searchScope()) || Boolean(currentSearch()));
const unifiedSearch = () => supportsUnifiedSearch() && Boolean(state.query.trim());
function refreshUnifiedSearch() {
  const preview = root.querySelector('[data-unified-pdf-preview]');
  if (!preview) return;
  const bookmark = rememberFocus(preview);
  preview.innerHTML = unifiedSearch() ? pdfSearchPreview(state) : '';
  restoreFocus(preview, bookmark, () => preview.querySelector('[data-desktop="search-pdf-mode"]'));
}
function queueUnifiedSearch() {
  if (!unifiedSearch()) { researchFlow.cancelPdfSearch(); return; }
  state.pdfSearch.collection = searchScope();
  state.pdfSearch.matchMode = 'all';
  void researchFlow.queuePdfSearch();
  refreshUnifiedSearch();
}
const owner = attachment => state.library.references.find(item => item.attachments.some(file => file.id === attachment));
const researchFlow = createResearchFlow({
  state, form, dialog, root, render, openDialog, refreshLibrary, header: modalHeader,
  selectFilter, pdfMode, unifiedSearch, refreshUnifiedSearch, selectionForReader, startPdf, leaveReader, reportError, notice, queueCaptureCitationCheck, hydrateGithubRepository,
  citationKey: item => item && (bibliography.reserveKeys()[item.id] || citationKey(item)),
});
const desktopIntents = createDesktopIntentQueue({
  take: desktop.takeStartupIntent,
  blocked: () => dialog.open || state.busy,
  handle: researchFlow.startup,
  reportError,
});

function finishDesktopTask() {
  state.busy = false;
  queueMicrotask(desktopIntents.resume);
}

function collectionTree(collections) {
  const groups = new Map();
  for (const collection of collections) {
    const children = groups.get(collection.parent) || [];
    children.push(collection);
    groups.set(collection.parent, children);
  }
  const byName = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
  for (const siblings of groups.values()) siblings.sort((a, b) => byName.compare(a.name, b.name));
  const seen = new Set();
  const result = [];
  function visit(collection, depth) {
    if (seen.has(collection.id)) return;
    seen.add(collection.id);
    result.push({ ...collection, depth });
    for (const child of groups.get(collection.id) || []) visit(child, depth + 1);
  }
  for (const collection of groups.get(null) || []) visit(collection, 0);
  for (const collection of collections) visit(collection, 0);
  return result;
}

function folderPath(id, folders) {
  const ancestry = [];
  const seen = new Set();
  for (let folder = folders.get(id); folder && !seen.has(folder.id); folder = folders.get(folder.parent)) {
    seen.add(folder.id);
    ancestry.unshift(folder);
  }
  return ancestry;
}

function folderHeading(heading, count, folder) {
  if (!folder || state.group) return '';
  const byId = new Map(state.library.collections.map(row => [row.id, row]));
  const parents = folderPath(folder.id, byId).slice(0, -1);
  const children = state.library.collections.filter(row => row.parent === folder.id);
  return `<section class="folder-browser">
    <nav aria-label="Folder path"><ol class="folder-path">
      <li>${button('filter', 'Library', '', 'folder-path-link', `${value('library')} aria-label="Go to library root"`)}</li>
      ${parents.map(row => `<li>${button('filter', escape(row.name), '', 'folder-path-link', `${value(row.id)} aria-label="Go to ${escape(row.name)}"`)}</li>`).join('')}
      <li aria-current="location"><h1 tabindex="-1">${escape(heading)}</h1></li>
    </ol></nav>
    <div class="folder-browser-meta"><p>${count} ${count === 1 ? 'reference' : 'references'}</p>
      <div class="folder-controls">
        <details class="library-tools folder-actions">
          <summary class="secondary small-button">Folder actions${icon('right', 13)}</summary>
          <div class="library-tools-panel">
            ${button('collection', 'New subfolder', 'plus', 'nav-link', value(folder.id))}
            ${button('rename-folder', 'Rename folder', 'edit', 'nav-link', value(folder.id))}
            ${button('export-folder', 'Export references', 'import', 'nav-link', value(folder.id))}
            ${button('move-folder', 'Move folder', 'folder', 'nav-link', value(folder.id))}
            ${button('delete-folder', 'Delete folder', '', 'nav-link danger-button', value(folder.id))}
          </div>
        </details>
      </div></div>
    ${!state.query && children.length ? `<ul class="folder-children" aria-label="Subfolders">${children.map(row =>
      `<li>${button('filter', `<span>${escape(row.name)}</span>`, 'folder', 'folder-child', value(row.id))}</li>`).join('')}</ul>` : ''}
  </section>`;
}

const referenceView = createReferenceView();
const columnSorts = { Title: ['title', 'title-desc'], Year: ['year-asc', 'year'], File: ['file', 'file-desc'] };
const currentSort = () => state.filter === 'recent' ? state.recentSort : state.sort;
function visibleReferences() {
  return referenceView(state.library.references, state.research, {
    filter: state.filter, query: state.query, sort: currentSort(), recent: state.recent,
    saved: Boolean(currentSearch()), group: state.group?.ids, starRevision: catalogRevision,
  });
}

function sidebar(collections) {
  const libraryFilter = ['starred', 'recent', 'duplicates', 'missing-pdfs'].includes(state.filter);
  const inboxCount = new Set(state.research.inbox.map(id => state.research.merged[id] || id)).size;
  const activeFilter = state.filter === 'pdf-search'
    ? state.pdfSearch.collection || (state.searchOrigin?.startsWith('search:') ? state.searchOrigin : 'library')
    : state.filter;
  const nav = (id, name, glyph, title = name) =>
    button('filter', `<span>${escape(name)}</span>${id === 'inbox' && inboxCount ? `<span class="inbox-badge" aria-hidden="true">${inboxCount > 999 ? '999+' : inboxCount}</span>` : ''}`, glyph,
      `nav-link ${id === activeFilter || (id === 'library' && libraryFilter) ? 'active' : ''}`,
      `${value(id)} title="${escape(title)}" aria-label="${escape(name)}" ${id === activeFilter ? 'aria-current="page"' : ''} ${id === 'inbox' && inboxCount ? `aria-description="${inboxCount} ${inboxCount === 1 ? 'paper' : 'papers'} awaiting review"` : ''}`);
  const views = [
    ['library','Library','library'], ['inbox','Inbox','inbox'],
    ['research-map','Map','graph'], ['projects','Projects','folder'], ['library-stats','Statistics','stats'],
  ];
  const option = (id, name) =>
    `<option value="${escape(id)}" ${activeFilter === id ? 'selected' : ''}>${escape(name)}</option>`;
  const newCollection = button('collection', '', 'plus', 'icon-button',
    'aria-label="New collection" title="New collection"');
  const attention = Boolean(state.syncStatus?.issue);
  const settings = button('workspace-settings', `<span>Settings</span><i class="sync-attention-dot" ${attention ? '' : 'hidden'} aria-hidden="true"></i>`,
    'settings', 'nav-link', `aria-label="Settings" title="Settings${attention ? ' · Sync needs attention' : ''}"
      ${attention ? 'aria-description="Sync needs attention"' : ''}`);
  const parents = new Set(collections.map(item => item.parent));
  const foldersById = new Map(collections.map(item => [item.id, item]));
  const visibleBranches = new Map();
  const visibleCollections = collections.filter(item => {
    const visible = visibleBranches.get(item.parent) ?? true;
    visibleBranches.set(item.id, visible && expandedCollections.has(item.id));
    return visible;
  });
  return `<aside id="library-navigation" class="sidebar research-sidebar" aria-label="Library navigation">
    <div class="sidebar-sections">
      <nav class="nav-section" aria-label="Workspace">${views.map(([id,name,glyph]) => nav(id,name,glyph)).join('')}</nav>
      <div class="collection-heading"><h2 class="nav-caption" id="collections-caption">Folders</h2>${newCollection}</div>
      <div class="sidebar-folder-scroll" tabindex="0" role="region" aria-label="Folders and saved searches">
        <nav class="nav-section collection-tree" aria-labelledby="collections-caption">
          ${visibleCollections.map(item => {
            const expanded = expandedCollections.has(item.id);
            const label = `${expanded ? 'Collapse' : 'Expand'} ${item.name}`;
            const toggle = parents.has(item.id) ? button('toggle-collection-branch', '', 'right', 'icon-button collection-toggle',
              `${value(item.id)} aria-expanded="${expanded}" aria-label="${escape(label)}" title="${escape(label)}"`) : '';
            const path = folderPath(item.id, foldersById).map(folder => folder.name).join(' / ');
            return `<div class="collection-row" style="--depth:${Math.min(item.depth, 7)}">${toggle}${nav(item.id, item.name, 'folder', path)}
              <span class="folder-focus-path" aria-hidden="true">${escape(path)}</span></div>`;
          }).join('')}
        </nav>
        ${state.research.searches.length ? `<details class="saved-searches" ${savedSearchesOpen ? 'open' : ''}>
          <summary class="nav-caption">${icon('right', 14)}Saved searches</summary>
          <nav class="nav-section" aria-label="Saved searches">${state.research.searches.map(row =>
            nav('search:' + row.id, row.name, 'search')).join('')}</nav>
        </details>` : ''}
      </div>
    </div>
    <div class="compact-library-navigation"><select id="desktop-collection" aria-label="Library views">
      ${views.map(([id,name]) => option(id, id === 'inbox' && inboxCount ? `${name} (${inboxCount})` : name)).join('')}
      ${libraryFilter ? option(state.filter, ({starred:'Starred', recent:'Recently opened', duplicates:'Duplicates', 'missing-pdfs':'Missing PDFs'})[state.filter]) : ''}
      ${collections.length ? `<optgroup label="Collections">${collections.map(item =>
        option(item.id, '  '.repeat(Math.min(item.depth, 7)) + item.name)).join('')}</optgroup>` : ''}
      ${state.research.searches.length ? `<optgroup label="Saved searches">${state.research.searches.map(row =>
        option('search:' + row.id, row.name)).join('')}</optgroup>` : ''}
    </select>${newCollection}</div>
    <div class="workspace-settings-entry">${settings}
      ${button('keyboard-shortcuts', '', 'keyboard', 'icon-button keyboard-shortcuts-button',
        'aria-label="Keyboard shortcuts" title="Keyboard shortcuts · F1" aria-keyshortcuts="F1"')}
    </div>
  </aside>`;
}

function libraryShortcuts() {
  return `<div class="library-filters" role="group" aria-label="Reference filters">
    ${[['library', 'All references'], ['starred', 'Starred', 'star'], ['recent', 'Recently opened', 'clock']]
      .map(([id, label, glyph]) => button('filter', label, glyph, 'small-button library-filter',
        `${value(id)} aria-pressed="${id === state.filter && !state.group}"`)).join('')}
  </div>`;
}

function libraryMaintenanceActions() {
  const missing = state.library.references.filter(hasMissingPdf).length;
  return `${button('filter', 'Duplicates<span class="maintenance-count" data-duplicate-count hidden></span>', 'grid', 'nav-link', value('duplicates'))}
    ${button('filter', `Missing PDFs${missing ? `<span class="maintenance-count">${missing}</span>` : ''}`, 'paper', 'nav-link', value('missing-pdfs'))}`;
}

function attachmentList(item) {
  const canAttach = item.kind !== 'note';
  if (!canAttach && !item.attachments.length) return '';
  return `<div class="detail-section"><div class="section-actions attachment-actions">
    <h3>Attachments</h3>${canAttach ? button('attach-pdf', 'Attach PDF', 'plus', 'secondary small-button', value(item.id)) : ''}
    </div>${item.attachments.length ? `<div class="desktop-attachments">${item.attachments.map(file => file.available
    ? button('open-file', escape(file.title || file.filename), 'paper', 'secondary', value(file.id))
    : `<div class="missing-attachment"><span>${escape(file.title || file.filename)}</span>
      <small>${escape(file.missingPdfReason || 'File unavailable')}</small>
      ${file.missingPdfReason ? button('locate-library-pdf', 'Locate PDF', 'folder', 'secondary small-button',
        `${value(file.id)} aria-label="Locate PDF for ${escape(file.filename)}"`) : ''}</div>`).join('')}</div>` : ''}</div>`;
}

const arxivDownloads = new Set();
function hasArxivIdentifier(item) {
  return ['DOI', 'url', 'archiveID', 'extra'].some(key =>
    /(?:10\.48550\/arxiv\.|https?:\/\/(?:www\.|export\.)?arxiv\.org\/(?:abs|pdf)\/|\barxiv:)/i.test(item.fields[key] || ''));
}
function canRecoverArxiv(item) {
  return !preferredPdf(item) && Boolean(item.fields.DOI?.trim() || hasArxivIdentifier(item));
}
function availableArxivCandidates(items) {
  return items.filter(item => canRecoverArxiv(item) && !arxivDownloads.has(item.id));
}
function arxivDownloadLabel(item) {
  return hasArxivIdentifier(item) ? 'Download arXiv PDF' : 'Find arXiv PDF';
}
async function downloadArxiv(itemId) {
  if (arxivDownloads.has(itemId)) return;
  arxivDownloads.add(itemId);
  const update = () => {
    const control = root.querySelector('[data-desktop="download-arxiv-pdf"]');
    if (control?.dataset.value !== itemId) return;
    control.disabled = arxivDownloads.has(itemId);
    control.querySelector('.arxiv-download-label').textContent = control.disabled ? 'Finding PDF…' : arxivDownloadLabel(current());
  };
  update();
  try {
    const added = await desktop.research({ type: 'downloadArxivPdf', reference: itemId });
    catalogRevision++;
    await refreshLibrary();
    notice(added ? 'arXiv PDF attached.' : 'This PDF is already available on the reference.');
  } catch (error) {
    notice(error.message || String(error));
  } finally {
    arxivDownloads.delete(itemId);
    update();
  }
}
function inspector(item) {
  const panel = `<aside id="reference-details" class="inspector${inspectorOpen && item ? ' is-open' : ''}" aria-label="Reference details">`;
  if (!item) return `${panel}<div class="panel-top"><span>Reference details</span></div>${quiet('Select a reference to see its details.')}</aside>`;
  const available = readable(item);
  const file = preferredPdf(item, available);
  const arxiv = canRecoverArxiv(item);
  const resumePage = file && (state.tabs.find(tab => tab.file.id === file.id)?.page ?? readingPosition(file.id).page);
  const title = escape(item.title);
  const byId = new Map(state.library.collections.map(folder => [folder.id, folder]));
  const folders = item.collections.map(id => ({ id, path: folderPath(id, byId) })).filter(row => row.path.length);
  return `${panel}
    <div class="inspector-titlebar"><div class="details-actions">${button('star', icon('star', 19), '', `icon-button ${item.starred ? 'starred' : ''}`,
      `aria-label="Star reference" aria-pressed="${item.starred}"`)}${button('close-inspector', '', 'close', 'icon-button details-close',
      'aria-label="Close reference details" title="Close reference details"')}</div><h2 tabindex="-1">${title}</h2></div>
    <p class="detail-author">${escape(authors(item))}</p>
    ${item.fields.DOI?.trim() ? '<div class="publication-notices" data-publication-notices aria-live="polite"></div>' : ''}
    ${file ? `<button type="button" class="inspector-preview" data-pdf-preview data-desktop="open-file"
      ${value(file.id)} aria-label="Read paper">
      <span class="inspector-preview-image" aria-hidden="true">${icon('paper', 21)}</span>
      <span class="inspector-preview-label"><strong>Read paper</strong><small>${resumePage > 1 ? `Resume on page ${resumePage}` : 'Open PDF'}</small></span>
      ${icon('arrow', 16)}
    </button>` : arxiv ? button('download-arxiv-pdf', `<span class="arxiv-download-label">${arxivDownloads.has(item.id) ? 'Finding PDF…' : arxivDownloadLabel(item)}</span>`, 'import', 'primary arxiv-download', `${value(item.id)} ${arxivDownloads.has(item.id) ? 'disabled' : ''}`) : ''}
    <div class="detail-actions">
      ${button('cite', 'Cite', 'cite', file || arxiv ? 'quiet-action' : 'primary')}
      ${button('related-papers', 'Related', 'graph', 'quiet-action', 'aria-label="Related papers"')}
      <details class="library-tools paper-actions"><summary class="icon-button" aria-label="Paper actions" title="Paper actions">${icon('more')}</summary>
        <div class="library-tools-panel">${button('edit', 'Edit', 'edit', 'nav-link', value(item.id))}${item.collections.includes(state.filter) ? button('remove-collection-reference', 'Remove from folder', 'folder', 'nav-link', value(item.id)) : ''}
          ${button('delete-reference', 'Delete from library', '', 'nav-link danger-button', value(item.id))}</div>
      </details>
    </div>
    <div class="detail-section"><div class="section-actions"><h3>Publication</h3><span data-github-reference="${escape(item.id)}" hidden></span></div><dl>${[
      ['Journal', journal(item)], ['Date', publicationDate(item)], ['DOI', item.fields.DOI],
      ['PDFs', item.attachments.length ? `${available.length} of ${item.attachments.length} available` : 'None attached'],
    ].filter(([, text]) => text).map(([label, text]) => `<div><dt>${label}</dt><dd>${escape(text)}</dd></div>`).join('') || '<div><dt>Type</dt><dd>' + escape(item.kind) + '</dd></div>'}</dl></div>
    ${item.fields.DOI?.trim() ? `<div class="detail-section citation-metrics" data-citation-doi="${escape(item.fields.DOI)}">
      <div class="section-actions"><h3>Citation count</h3>
        ${button('refresh-citation-count', 'Check counts', '', 'secondary small-button', 'disabled')}
      </div>
      <div aria-live="polite">
        <p data-citation-result hidden></p>
        <p class="citation-provenance" data-citation-source hidden></p>
        <p class="citation-provenance" data-citation-status></p>
      </div>
    </div>` : ''}
    <div class="detail-section inspector-folders"><div class="section-actions"><h3>Folders</h3>
      ${button('file-reference', 'File paper', 'folder', 'secondary small-button', value(item.id))}</div>
      ${folders.length ? `<ul class="reference-folders">${folders.map(({id, path}) => `<li>${button('folder-reference',
        escape(path.map(row => row.name).join(' / ')), 'folder', 'folder-path-link', value(id))}</li>`).join('')}</ul>`
        : quiet('This paper has no folder.')}</div>
    ${item.tags.length ? `<div class="tags">${item.tags.map(tag => `<span>${escape(tag)}</span>`).join('')}</div>` : ''}
    ${item.fields.abstractNote ? `<div class="detail-section"><h3>Abstract</h3>${quiet(item.fields.abstractNote)}</div>` : ''}
    ${attachmentList(item)}${importedNotes(item.notes, available, state.library.noteBodiesDeferred)}${annotationsPanel(item.annotations, available)}
  </aside>`;
}

function libraryView() {
  const collections = collectionTree(state.library.collections);
  const collectionNames = new Map(collections.map(item => [item.id, item.name]));
  const saved = currentSearch();
  const pdf = pdfMode();
  const map = state.filter === 'research-map';
  const stats = state.filter === 'library-stats';
  if (map || stats) {
    const draft = state.groupDraft;
    const body = map ? researchGroupsForm(
      `<div class="research-page-heading"><h1 tabindex="-1">Map</h1>
        ${collectionScope('map-scope', state.library.collections, draft.collection)}</div>`, draft)
      : libraryStats(state.library, state.statsScope, state.statsTopics);
    return `<div class="shell research-shell">${sidebar(collections)}${paneDivider('navigation')}<main class="workspace">
      ${readerTabs(state.tabs, null)}<div class="workspace-content research-workspace ${map ? 'research-map-page' : 'library-stats-page'}">${body}</div>
    </main></div>`;
  }
  const special = pdf || ['projects','duplicates'].includes(state.filter);
  const heading = state.group?.label || saved?.name || collectionNames.get(state.filter) || ({ recent: 'Recently opened', starred: 'Starred', 'missing-pdfs': 'Missing PDFs', inbox: 'Inbox' }[state.filter]) || 'Library';
  const items = special ? [] : visibleReferences();
  const searchLabel = pdf ? 'Search PDF text' : state.filter === 'recent' ? 'Search recently opened' : 'Search your library';
  const top = `<header class="topbar${pdf ? ' topbar--pdf' : ''}"><div class="library-search-controls"><label class="search">${icon('search')}<input id="desktop-query" type="text"
      aria-label="${searchLabel}" aria-keyshortcuts="/ Control+K Meta+K"
      placeholder="${supportsUnifiedSearch() ? 'Search papers and PDF text' : searchLabel}" value="${escape(state.query)}"><kbd>/</kbd></label>${pdf ? button('search-papers-mode', 'All results', 'back', 'secondary small-button search-mode') : ''}</div>
      ${pdf ? '' : `<div class="top-actions">${button('import', 'Import', 'import')}${button('add', 'Add', 'plus', 'primary')}</div>`}</header>`;
  if (special) {
    const content = pdf ? pdfResults(state, saved, collections) : state.filter === 'duplicates' ? duplicatesView(duplicatePairs(state.library.references)) :
      projectsView(state, attachment => owner(attachment)?.title || 'Source PDF', bibliography.status());
    return `<div class="shell research-shell">${sidebar(collections)}${paneDivider('navigation')}<main class="workspace">${pdf ? top : ''}
      ${readerTabs(state.tabs, null)}<div class="workspace-content research-content">${content}</div></main></div>`;
  }
  return `<div class="shell desktop-library${items.some(item => item.id === state.selected) ? '' : ' details-empty'}">${sidebar(collections)}${paneDivider('navigation')}
    <main class="workspace">${top}
      ${readerTabs(state.tabs, null)}
      <div class="workspace-content">${referenceList(heading, items, saved)}</div></main>
      ${paneDivider('details')}${inspector(items.some(item => item.id === state.selected) ? current() : undefined)}
    </div>`;
}

function referenceList(heading, items, saved) {
  const { start, end, rows } = referencePage(items, state.selected);
  const selecting = state.selection !== null;
  const showCheckboxes = selecting && state.selectionChecks;
  const rowTabStop = (rows.find(row => row.id === state.selected) || rows[0])?.id;
  if (state.selection) {
    const visibleIds = new Set(items.map(item => item.id));
    for (const id of state.selection) if (!visibleIds.has(id)) state.selection.delete(id);
    if (!visibleIds.has(state.selectionAnchor)) state.selectionAnchor = null;
  }
  const pageControls = items.length > REFERENCES_PER_PAGE ? `<nav class="reference-pages" aria-label="Reference pages">
    ${button('reference-page', '', 'back', 'icon-button', `${value(start - REFERENCES_PER_PAGE)} aria-label="Previous reference page" ${start === 0 ? 'disabled' : ''}`)}
    <span>${(start + 1).toLocaleString()}–${end.toLocaleString()} of ${items.length.toLocaleString()}</span>
    ${button('reference-page', '', 'arrow', 'icon-button', `${value(end)} aria-label="Next reference page" ${end === items.length ? 'disabled' : ''}`)}
  </nav>` : '';
  const recentView = state.filter === 'recent';
  const sort = currentSort();
  const shortcuts = ['library','starred','recent'].includes(state.filter) && !state.group ? libraryShortcuts() : '';
  const plainLibrary = state.filter === 'library' && !state.group && !saved;
  const folder = state.library.collections.find(row => row.id === state.filter);
  const pageTitle = folderHeading(heading, items.length, folder) || `<div class="page-title${plainLibrary ? ' page-title--library' : ''}"><h1 tabindex="-1">${escape(heading)}</h1>${plainLibrary ? '' : `<p>${items.length} ${items.length === 1 ? 'reference' : 'references'}</p>`}</div>`;
  if (recentView && state.ready && !state.error && !state.query && !items.length) {
    return `${pageTitle}${shortcuts}<section class="empty-library" aria-labelledby="recent-empty-heading">
      <span class="document-icon">${icon('clock', 23)}</span><h2 id="recent-empty-heading">No recently opened papers</h2>
      ${quiet('Open a PDF to start your reading history.')}
      <div class="research-toolbar">${button('home', 'Browse library', 'library', 'primary')}</div></section>`;
  }
  const showResume = state.filter === 'library' && !state.query && !state.group && state.recent.length;
  const recent = showResume && state.recent.map(id => state.library.references.find(item => item.id === (state.research.merged[id] || id))).find(item => item && preferredPdf(item));
  const inCollection = Boolean(folder);
  const canBrowseGroups = state.library.references.length && (state.filter === 'library' || inCollection);
  const recentFile = recent && preferredPdf(recent);
  const showEmptyLibrary = state.ready && !state.error && !state.library.references.length && state.filter === 'library' && !state.query;
  const empty = state.error || (!state.ready ? 'Opening your library…' : state.filter === 'missing-pdfs' && !state.query
    ? 'No missing PDFs.' : folder && !state.query.trim() && !state.group
    ? 'No papers filed directly in this folder.' : unifiedSearch() ? 'No matching paper details.' : state.library.references.length
    ? 'No references found. Try a different search or folder.' : 'Import a Zotero library, add a PDF, or enter a reference.');
  return `${pageTitle}
      ${unifiedSearch() ? `<div data-unified-pdf-preview>${pdfSearchPreview(state)}</div>` : ''}
      ${state.group ? `<div class="research-toolbar">
        ${button('research-map-back', 'Back to map', 'back', 'secondary small-button')}
        ${button('group-clear', 'Clear group', 'close', 'secondary small-button')}</div>` : ''}
      ${state.filter === 'inbox' ? `<div class="research-toolbar">${button('capture-browser', 'Capture from browser', 'link')}${current() ? button('finish-inbox', 'Mark as reviewed', '', 'secondary', value(current().id)) : ''}</div>` : ''}
      ${state.query.trim() && !state.group && !recentView ? `<div class="research-toolbar">${saved ? button('remove-search', 'Remove saved search', '', 'secondary', value(saved.id))
        : button('save-search', 'Save search', 'plus', 'secondary')}</div>` : ''}
      ${recentFile ? `<button type="button" class="continue continue-action" data-desktop="open-file" ${value(recentFile.id)} aria-label="Resume reading">
        <span class="continue-text"><span class="continue-label">Continue reading</span><span class="continue-title" title="${escape(recent.title)}">${escape(recent.title)}</span>
        <span class="continue-byline">${escape(authors(recent) || journal(recent))}</span></span>
        <span class="cover-art" aria-hidden="true"><span class="cover-copy cover-preview" data-reading-preview ${value(recentFile.id)}>${icon('paper', 21)}</span></span>
      </button>` : ''}
      ${showEmptyLibrary ? `<section class="empty-library" aria-labelledby="empty-heading"><span class="document-icon">${icon('library', 23)}</span>
        <h2 id="empty-heading">Your library starts here</h2>${quiet(empty)}
        <div class="research-toolbar">${button('import', 'Import from Zotero', 'import', 'primary')}
          ${button('add-pdf', 'Add PDFs', 'paper')}</div></section>`
        : `<section class="list" aria-label="References"><div class="list-head${shortcuts ? ' has-library-filters' : ''}"><div class="list-heading"><h2>${state.query ? 'Search results' : 'References'}</h2>${plainLibrary && !pageControls ? `<span class="reference-total">${items.length.toLocaleString()} ${items.length === 1 ? 'reference' : 'references'}</span>` : ''}${shortcuts}</div>
      <div class="list-controls">
        ${pageControls}
        ${selecting ? '<span id="selection-count" class="selection-count" role="status"></span>' : ''}
        ${(selecting || shortcuts || canBrowseGroups || items.some(isBibliographyReference)) ? `<details class="library-tools reference-tools">
          <summary class="secondary small-button" aria-label="Reference actions" title="Reference actions">${icon('more', 17)} Actions</summary>
          <div class="library-tools-panel">
            ${selecting ? selectionActionsMarkup() : `${canBrowseGroups ? button('group-browse', 'Explore groups', 'graph', 'nav-link') : ''}
            ${items.length ? button('select-papers', 'Select papers', 'check', 'nav-link') : ''}
            ${items.length ? button('select-all-papers', 'Select all results', 'check', 'nav-link') : ''}
            ${supportsUnifiedSearch() ? button('search-pdf-mode', 'PDF search options', 'search', 'nav-link') : ''}
            ${items.some(isBibliographyReference) ? button('export-bibliography', 'Export references', 'import', 'nav-link',
              value(saved || !state.query.trim() ? heading : 'Search results')) : ''}
            ${recentView && sort !== 'recent' ? button('sort-recent', 'Restore last opened order', 'clock', 'nav-link') : ''}
            ${shortcuts ? `${canBrowseGroups || items.some(isBibliographyReference) ? '<hr class="menu-divider">' : ''}${libraryMaintenanceActions()}` : ''}`}
          </div>
        </details>` : ''}
      </div></div>
      <div class="table-label ${showCheckboxes ? 'selection-table-label' : ''}">${Object.entries(columnSorts).map(([label, [ascending, descending]]) => {
        const direction = sort === ascending ? 'ascending' : sort === descending ? 'descending' : '';
        return `<button type="button" data-desktop="sort-column" ${value(label)} aria-pressed="${Boolean(direction)}" aria-label="${label}, ${direction ? 'sorted ' + direction + '. ' : ''}Sort ${sort === ascending ? 'descending' : sort === descending ? 'ascending' : label === 'Year' ? 'descending' : 'ascending'}">${label}<span aria-hidden="true">${direction === 'ascending' ? '↑' : direction === 'descending' ? '↓' : '↕'}</span></button>`;
      }).join('')}</div>
      ${rows.length ? rows.map(item => {
        const active = item.id === state.selected;
        const selected = selecting ? state.selection.has(item.id) : active;
        const tabStop = item.id === rowTabStop;
        const missing = item.attachments.filter(file => file.missingPdfReason).length;
        const available = item.attachments.some(file => file.available);
        const format = available ? (missing ? `PDF · ${missing} missing` : 'PDF') : missing ? 'Missing' : '—';
        return `${showCheckboxes ? `<div class="reference-choice">
        <input type="checkbox" data-select-reference="${escape(item.id)}" aria-label="Select ${escape(item.title)}"${state.selection.has(item.id) ? ' checked' : ''}>` : ''}
      <button type="button" class="paper-row ${selected ? 'selected' : ''}"
          data-desktop="select" ${value(item.id)} ${active ? 'data-active-row' : ''} aria-pressed="${selected}" tabindex="${tabStop ? 0 : -1}"
          ${!selecting && item.attachments.some(file => file.available) ? 'aria-keyshortcuts="Control+Enter Meta+Enter"' : ''}><span class="file-icon">${icon('paper',20)}</span>
        <span class="row-title"><strong>${escape(item.title)}</strong><small>${escape([authors(item), journal(item)].filter(Boolean).join(' · ') || (item.kind === 'note' ? 'Zotero note' : ''))}</small></span>
        <span class="year">${year(item)}</span><span class="format">${format}</span></button>
        ${showCheckboxes ? '</div>' : ''}`;
      }).join('')
        : `<p class="empty" role="status">${escape(empty)}</p>`}
      ${pageControls}
      </section>`}`;
}

async function hydrateGithubRepository() {
  const slot = root.querySelector('[data-github-reference]');
  if (!slot) return;
  const revision = ++githubLookupRevision;
  try {
    const url = await desktop.referenceGithubRepository(slot.dataset.githubReference);
    if (!slot.isConnected || revision !== githubLookupRevision ||
        slot.querySelector('button')?.dataset.value === (url ?? undefined)) return;
    slot.hidden = !url;
    slot.innerHTML = url ? button('open-github-repository', 'GitHub', 'link', 'secondary small-button',
      `${value(url)} title="${escape(url)}" aria-label="Open GitHub repository"`) : '';
  } catch {
    // Paper details are still available if the optional repository lookup fails.
  }
}

function refreshInspectorPreview(item) {
  const button = root.querySelector('[data-pdf-preview]');
  updatePdfPreview(button, button && item ? preferredPdf(item) : null);
}

function refreshReadingPreview() {
  const cover = root.querySelector('[data-reading-preview]');
  const id = cover?.dataset.value;
  const file = id && owner(id)?.attachments.find(attachment => attachment.id === id);
  const tab = file && state.tabs.find(entry => entry.file.id === file.id);
  updateReadingPreview(cover, file, tab?.page ?? (file ? readingPosition(id).page : 1));
}

function updateReferenceInspector() {
  const item = current();
  root.querySelector('.desktop-library')?.classList.toggle('details-empty', !item);
  root.querySelector('.inspector').outerHTML = inspector(item);
  requestAnimationFrame(refreshPaneDividers);
  refreshInspectorPreview(item);
  void hydrateVisibleNotes(item);
  void hydrateCitationMetrics();
  void hydrateGithubRepository();
}

function focusInspector() {
  const panel = root.querySelector('#reference-details');
  if (!panel?.querySelector('h2')) return;
  if (compactLibrary.matches) {
    inspectorOpen = true;
    panel.classList.add('is-open');
  }
  panel.querySelector('h2').focus();
}

function closeInspector() {
  inspectorOpen = false;
  root.querySelector('#reference-details')?.classList.remove('is-open');
  root.querySelector('.paper-row[data-active-row]')?.focus();
}

compactLibrary.addEventListener('change', () => {
  inspectorOpen = false;
  root.querySelector('#reference-details')?.classList.remove('is-open');
});

async function openReferencePdf(id) {
  const item = state.library.references.find(reference => reference.id === id);
  if (!item) return;
  const file = preferredPdf(item);
  if (file) await startPdf(file.id);
  else notice('No PDF available for this paper.');
}

function paintSelection() {
  if (!state.selection) return;
  const count = root.querySelector('#selection-count');
  if (count) count.textContent = `${state.selection.size.toLocaleString()} selected`;
  const panel = root.querySelector('.reference-tools .library-tools-panel');
  if (panel && !panel.closest('details').open) panel.innerHTML = selectionActionsMarkup();
  for (const checkbox of root.querySelectorAll('[data-select-reference]')) {
    checkbox.checked = state.selection.has(checkbox.dataset.selectReference);
  }
  for (const row of root.querySelectorAll('.paper-row')) {
    const selected = state.selection.has(row.dataset.value);
    row.classList.toggle('selected', selected);
    row.setAttribute('aria-pressed', String(selected));
  }
}

function selectAllPapers() {
  const items = visibleReferences();
  if (!items.length) return;
  state.selection = new Set(items.map(item => item.id));
  state.selectionAnchor = state.selected;
  render('.paper-row[data-active-row]');
}

function selectPaper(id, { ctrlKey = false, metaKey = false, shiftKey = false, type } = {}) {
  inspectorOpen = compactLibrary.matches && type === 'click' && !ctrlKey && !metaKey && !shiftKey;
  const multiple = ctrlKey || metaKey;
  if (multiple || shiftKey) {
    const anchor = state.selectionAnchor || state.selected || id;
    const previous = state.selection ?? new Set(state.selected ? [state.selected] : []);
    state.selection = shiftKey ? new Set([...(multiple ? previous : []), ...selectionRange(visibleReferences(), anchor, id)]) : new Set(previous);
    if (!shiftKey) {
      if (state.selection.has(id)) state.selection.delete(id);
      else state.selection.add(id);
    }
    state.selectionAnchor = shiftKey ? anchor : id;
    state.selected = id;
    render('.paper-row[data-active-row]');
    return;
  }
  if (state.selection) {
    resetSelection();
    state.selected = id;
    render(inspectorOpen ? '#reference-details h2' : '.paper-row[data-active-row]');
    return;
  }
  const previous = root.querySelector('.paper-row[data-active-row]');
  const target = root.querySelector(`.paper-row[data-value="${CSS.escape(id)}"]`);
  if (!target) return;
  if (previous !== target) {
    previous?.removeAttribute('data-active-row');
    previous?.classList.remove('selected');
    previous?.setAttribute('aria-pressed', 'false');
    if (previous) previous.tabIndex = -1;
    target.tabIndex = 0;
    target.setAttribute('data-active-row', '');
    target.classList.add('selected');
    target.setAttribute('aria-pressed', 'true');
  }
  state.selected = id;
  const review = root.querySelector('[data-desktop="finish-inbox"]');
  if (review) review.dataset.value = id;
  updateReferenceInspector();
  if (inspectorOpen) focusInspector();
  else target.focus();
}

function resetSelection() {
  state.selection = null;
  state.selectionAnchor = null;
  state.selectionChecks = false;
}

function workspaceFocus() {
  return state.reader ? root.querySelector(activeTabSelector) || root.querySelector('[data-desktop="back"]') :
    root.querySelector('.paper-row[data-active-row]') || root.querySelector('#desktop-query');
}

function pdfHighlights(reader) {
  return reader.item.annotations.filter(row => row.attachment === reader.file.id && [1, 5].includes(row.kind));
}

let folderScroll = 0;

function render(focus, { preservePosition = true, revealMatch = true } = {}) {
  contextual.close();
  const bookmark = rememberFocus(root);
  const reader = state.reader;
  const prior = root.querySelector('.pdf-page');
  const samePage = reader && prior?.dataset.document === reader.file.id && Number(prior.dataset.page) === reader.page;
  if (samePage && preservePosition && !reader.pendingSourceLink) rememberScroll(reader);
  const notesScroll = reader && prior?.dataset.document === reader.file.id ? root.querySelector('.reader-notes').scrollTop : 0;
  if (prior) state.tabs.find(tab => tab.file.id === prior.dataset.document)?.engine?.cancelPaint(prior);
  const tabScroll = root.querySelector('.reader-tabs')?.scrollLeft || 0;
  const previousFolders = root.querySelector('.sidebar-folder-scroll');
  if (previousFolders?.clientHeight) folderScroll = previousFolders.scrollTop;
  root.innerHTML = reader ? readerView(reader, state.tabs, state.library.noteBodiesDeferred, annotationsOpen) : libraryView();
  requestAnimationFrame(refreshPaneDividers);
  if (!reader && state.filter === 'research-map') mountGroupMap(root.querySelector('.research-group-results'), state.groupDraft, showMapContext);
  const folders = root.querySelector('.sidebar-folder-scroll');
  if (folders?.clientHeight) folders.scrollTop = folderScroll;
  if (root.querySelector('[data-note-loading]')) void hydrateVisibleNotes(reader?.item || current());
  refreshInspectorPreview(reader ? null : current());
  refreshReadingPreview();
  if (!reader) {
    void hydrateCitationMetrics();
    void hydrateGithubRepository();
  }
  if (state.selection) paintSelection();
  const strip = root.querySelector('.reader-tabs');
  if (strip) strip.scrollLeft = tabScroll;
  const focusTarget = focus && root.querySelector(focus);
  if (focusTarget) focusTarget.focus({ preventScroll: !preservePosition });
  else restoreFocus(root, bookmark, workspaceFocus);
  if (strip && reader) {
    const active = strip.querySelector('.reader-tab.active').getBoundingClientRect();
    const bounds = strip.getBoundingClientRect();
    const inset = 5;
    if (active.right > bounds.right - inset) strip.scrollLeft += active.right - bounds.right + inset;
    else if (active.left < bounds.left + inset) strip.scrollLeft -= bounds.left - active.left + inset;
  }
  if (!reader?.pdf || reader.error) return;
  const target = root.querySelector('.pdf-page');
  const stage = target.parentElement;
  target.dataset.document = reader.file.id;
  target.dataset.page = reader.page;
  target.classList.toggle('region-selectable', Boolean(reader.clipRegion));
  stage.addEventListener('wheel', turnAtPageEdge, { passive: false });
  stage.addEventListener('scroll', scheduleReaderScrollSave, { passive: true });
  root.querySelector('.reader-notes').scrollTop = notesScroll;
  paintReaderPage(reader, target, revealMatch);
}

function paintReaderPage(reader, target, revealMatch = true) {
  const stage = target.parentElement;
  const { pdf, zoom, fit, rotation, pendingSourceLink: sourceLink } = reader;
  reader.engine.paintPdf(target, pdf, reader.page, { zoom, fit, rotation }, pdfHighlights(reader))
    .then(drawnZoom => {
      if (!target.isConnected) return;
      reader.drawnZoom = drawnZoom;
      for (const [action, direction] of [['zoom-out', -1], ['zoom-in', 1]]) {
        root.querySelector(`[data-desktop="${action}"]`).disabled = !adjacentReaderZoom(reader, direction);
      }
      target.dataset.painted = 'true';
      if (!updateReaderMarks(reader, target, revealMatch)) {
        restoreReaderScroll(reader, stage);
        const anchor = reader.zoomAnchor;
        if (anchor?.page === reader.page) {
          const bounds = target.getBoundingClientRect();
          stage.scrollLeft += bounds.left + bounds.width * anchor.x - anchor.clientX;
          stage.scrollTop += bounds.top + bounds.height * anchor.y - anchor.clientY;
          rememberScroll(reader);
        }
      }
      updateHighlightMatchControl(reader, target);
      reader.zoomAnchor = null;
      if (reader.passage?.point) rememberScroll(reader);
      if (sourceLink && sourceLink.page === Number(target.dataset.page)) {
        rememberScroll(reader);
        requestAnimationFrame(() => requestAnimationFrame(() => {
          if (!target.isConnected || reader.pendingSourceLink !== sourceLink) return;
          reader.pendingSourceLink = null;
          void desktop.reportSourceLinkOpened(target.dataset.document, sourceLink.page).catch(() => {});
        }));
      }
      if (reader.labels !== undefined) return;
      // Let the canvas paint before querying optional printed page labels.
      requestAnimationFrame(() => requestAnimationFrame(() => {
        if (!target.isConnected || reader.pdf !== pdf) return;
        void reader.engine.pageLabels(pdf).then(labels => {
          if (reader.pdf !== pdf) return;
          reader.labels = labels;
          if (state.reader === reader) {
            const status = root.querySelector('.reader-page-status');
            const label = readerPageStatus(reader);
            status.textContent = label;
            status.title = `Go to page. ${label}`;
            status.setAttribute('aria-label', status.title);
          }
        });
      }));
    })
    .catch(error => { if (target.isConnected) target.textContent = `Cannot render this page: ${error.message}`; });
}

function repaintReaderPage(reader, { preservePosition = true, revealMatch = true } = {}) {
  const previous = root.querySelector('.pdf-page[data-document]');
  if (!previous || !reader?.pdf || reader.error) return;
  if (preservePosition) rememberScroll(reader);
  reader.engine.cancelPaint(previous);
  const target = previous.cloneNode(false);
  target.removeAttribute('style');
  delete target.dataset.painted;
  target.dataset.page = reader.page;
  target.setAttribute('aria-label', `PDF page ${reader.page}`);
  target.classList.toggle('region-selectable', Boolean(reader.clipRegion));
  previous.replaceWith(target);
  updateHighlightMatchControl(reader, target);
  paintReaderPage(reader, target, revealMatch);
}

function refreshReaderPage(reader, focus, revealMatch = true) {
  const status = root.querySelector('.reader-page-status');
  const label = readerPageStatus(reader);
  status.textContent = label;
  status.title = `Go to page. ${label}`;
  status.setAttribute('aria-label', status.title);
  const editor = status.nextElementSibling;
  editor.elements.page.defaultValue = reader.page;
  closePageEditor(editor);
  const previous = root.querySelector('[data-desktop="previous"]');
  const next = root.querySelector('[data-desktop="next"]');
  previous.disabled = reader.page <= 1;
  next.disabled = reader.page >= reader.pdf.numPages;
  root.querySelector('[data-desktop="clip-region"]').setAttribute('aria-pressed', 'false');
  for (const action of root.querySelectorAll('[data-desktop="add-highlight"], [data-desktop="clip-text"]')) action.disabled = true;
  repaintReaderPage(reader, { preservePosition: false, revealMatch });
  if (focus) (root.querySelector(focus) || status).focus({ preventScroll: true });
}

function readerScrollViewport(stage) {
  const height = stage.clientHeight;
  return { maxX: stage.scrollWidth - stage.clientWidth, maxY: stage.scrollHeight - height, top: stage.scrollTop, height };
}

function restoreReaderScroll(reader, stage) {
  const viewport = readerScrollViewport(stage);
  stage.scrollLeft = reader.scroll.x * Math.max(0, viewport.maxX);
  stage.scrollTop = reader.scroll.y * Math.max(0, viewport.maxY);
}

function rememberScroll(reader) {
  const page = root.querySelector('.pdf-page[data-painted="true"]');
  if (!reader || !page || page.dataset.document !== reader.file.id || Number(page.dataset.page) !== reader.page) return;
  const stage = page.parentElement;
  const { maxX, maxY, top } = readerScrollViewport(stage);
  const x = maxX > 0 ? Math.max(0, Math.min(1, stage.scrollLeft / maxX)) : reader.scroll.x;
  const y = maxY > 0 ? Math.max(0, Math.min(1, top / maxY)) : reader.scroll.y;
  if (x === reader.scroll.x && y === reader.scroll.y) return;
  reader.scroll = { x, y };
  saveReadingPosition(reader);
}

function scheduleReaderScrollSave() {
  if (!state.reader) return;
  clearTimeout(readerScrollTimer);
  readerScrollTimer = setTimeout(() => rememberScroll(state.reader), 150);
}

function switchTab(reader, focus) {
  if (state.reader !== reader) {
    if (state.reader) state.reader.navigation++;
    dismissReaderContents(state.reader);
    rememberScroll(state.reader);
    readerWheel = null;
  }
  state.reader = reader;
  adaptReaderView(reader);
  reader.lastUsed = ++readerUse;
  state.selected = reader.item.id;
  if (reader.pdf) rememberOpenedPdf(reader);
  saveReaderSession();
  render(focus);
  // Keep the most recent inactive document ready for fast back-and-forth reading.
  const inactive = state.tabs.filter(tab => tab !== reader && (tab.pdf || tab.loading));
  inactive.sort((a, b) => b.lastUsed - a.lastUsed);
  for (const tab of inactive.slice(1)) releaseReaderDocument(tab);
}

function releaseReaderDocument(reader) {
  const { loading, pdf, find } = reader;
  reader.navigation++;
  reader.loading = null;
  reader.pdf = null;
  reader.outline = null;
  reader.jumpMatch = null;
  loading?.controller.abort();
  if (find.running) {
    clearTimeout(find.timer);
    find.revision++;
  }
  if (pdf) reader.engine.closePdf(pdf);
}

function changePage(reader, page, resetScroll = false) {
  reader.navigation++;
  setReaderPage(reader, page, resetScroll);
}

function setReaderPage(reader, page, resetScroll = false) {
  const next = Math.max(1, Math.min(reader.pdf?.numPages ?? page, page));
  if (resetScroll || next !== reader.page) reader.scroll = { x: 0, y: 0 };
  reader.page = next;
  reader.zoomAnchor = null;
  reader.passage = null;
  reader.jumpMatch = null;
  reader.pendingSourceLink = null;
  reader.clipRegion = false;
  if (reader.pdf) saveReadingPosition(reader);
}

function closePageEditor(form) {
  form.reset();
  form.hidden = true;
  form.previousElementSibling.hidden = false;
}

function readingPosition(id) {
  const fraction = value => Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
  try {
    const saved = JSON.parse(localStorage.getItem('prometheia.reader.' + id));
    const zoom = Number.isFinite(saved?.zoom) ? saved.zoom : 1;
    return {
      page: Number.isSafeInteger(saved?.page) && saved.page > 0 ? saved.page : 1,
      zoom: readerZoomLevels.reduce((closest, level) =>
        Math.abs(level - zoom) < Math.abs(closest - zoom) ? level : closest, 1),
      fit: ['page', 'width'].includes(saved?.fit) ? saved.fit : null,
      zoomPinned: saved?.zoomPinned ?? (Number.isFinite(saved?.zoom) && saved.zoom !== 1),
      rotation: [90, 180, 270].includes(saved?.rotation) ? saved.rotation : 0,
      scroll: { x: fraction(saved?.scroll?.x), y: fraction(saved?.scroll?.y) },
    };
  } catch {
    return { page: 1, zoom: 1, fit: null, rotation: 0, scroll: { x: 0, y: 0 } };
  }
}

function saveReadingPosition(reader) {
  try {
    localStorage.setItem('prometheia.reader.' + reader.file.id, JSON.stringify({
      page: reader.page, zoom: reader.zoom, fit: reader.autoCompactFit ? null : reader.fit,
      zoomPinned: reader.zoomPinned, rotation: reader.rotation, scroll: reader.scroll,
    }));
  } catch {
    // The open tab still retains its position when local storage is unavailable.
  }
}

function passagePosition(item, attachment, id) {
  if (id && typeof id === 'object') return id;
  const entry = item.annotations.find(row => row.id === id && row.attachment === attachment) ||
    item.notes.find(note => note.id === id && note.attachment === attachment);
  return entry?.position || null;
}

function adaptReaderView(reader) {
  if (reader.compact === compactReader.matches) return;
  reader.compact = compactReader.matches;
  if (reader.compact && !reader.fit) {
    reader.fit = 'width';
    reader.autoCompactFit = true;
  } else if (!reader.compact && reader.autoCompactFit) {
    reader.fit = null;
    reader.autoCompactFit = false;
  }
  reader.drawnZoom = undefined;
}

function newReader(item, file) {
  const { page, zoom, fit, zoomPinned, rotation, scroll } = readingPosition(file.id);
  return { item, file, page, zoom, fit, zoomPinned, rotation, scroll, passage: null, navigation: 0,
    compact: zoomPinned ? compactReader.matches : undefined,
    find: { open: false, query: '', hits: [], index: -1, running: false, revision: 0 } };
}

function saveReaderSession() {
  try {
    localStorage.setItem(readerSessionKey, JSON.stringify({
      tabs: state.tabs.map(tab => tab.file.id),
      active: state.reader?.file.id ?? null,
    }));
  } catch {
    // The current session still works if browser storage is unavailable.
  }
}

function restoreReaderSession() {
  try {
    const saved = JSON.parse(localStorage.getItem(readerSessionKey));
    if (!Array.isArray(saved?.tabs) || !saved.tabs.length) return null;
    const available = new Map(state.library.references.flatMap(item =>
      readable(item).map(file => [file.id, { item, file }])));
    state.tabs = [...new Set(saved.tabs)].flatMap(id => {
      const match = available.get(id);
      return match ? [newReader(match.item, match.file)] : [];
    });
    return state.tabs.some(tab => tab.file.id === saved.active) ? saved.active : null;
  } catch {
    return null;
  }
}

async function startPdf(attachment, page, focus = '[data-desktop="back"]', passage, externalLink = false, origin) {
  let reader = state.tabs.find(tab => tab.file.id === attachment);
  if (!reader) {
    const item = owner(attachment);
    const file = item && readable(item).find(row => row.id === attachment);
    if (!file) return;
    reader = newReader(item, file);
    state.tabs.push(reader);
  }
  if (origin) {
    const scrollRegion = root.querySelector('.workspace-content');
    reader.origin = { filter: state.filter, scroll: window.scrollY, listScroll: scrollRegion?.scrollTop ?? 0, ...origin };
  } else if (!state.reader && focus !== activeTabSelector) reader.origin = null;
  if (page) {
    dismissReaderContents(reader);
    changePage(reader, page, externalLink);
    reader.pendingSourceLink = externalLink ? { page } : null;
    reader.passage = passagePosition(reader.item, attachment, passage);
    if (state.reader === reader && reader.pdf) {
      refreshReaderPage(reader, focus);
      return { reader, navigation: reader.navigation };
    }
  }
  const { navigation } = reader;
  if (reader.loading || reader.pdf) {
    const finished = reader.loading?.finished;
    switchTab(reader, focus);
    await finished;
    return { reader, navigation };
  }
  reader.error = '';
  reader.fileMissing = false;
  const loading = reader.loading = { controller: new AbortController() };
  switchTab(reader, focus === '#pdf-reading-area' ? '[data-desktop="back"]' : focus);
  loading.finished = loadReaderDocument(reader, loading, focus);
  await loading.finished;
  return { reader, navigation };
}

async function loadReaderDocument(reader, loading, focus) {
  const { signal } = loading.controller;
  const focusWhileOpening = document.activeElement;
  const source = desktop.pdfSource(reader.file.id);
  try {
    const [engine, file] = await Promise.all([import('./pdf-reader.js'), source]);
    if (signal.aborted) {
      await file.close?.();
      return;
    }
    const pdf = await engine.openPdf(file, signal);
    if (signal.aborted) {
      engine.closePdf(pdf);
      return;
    }
    reader.engine = engine;
    reader.pdf = pdf;
    if (state.reader === reader) rememberOpenedPdf(reader);
    reader.labels = undefined;
    const fingerprint = pdf.fingerprints.join(':');
    if (reader.fingerprint !== undefined && reader.fingerprint !== fingerprint) {
      reader.find.running = Boolean(reader.find.query.trim());
    }
    reader.fingerprint = fingerprint;
    if (reader.page > pdf.numPages) setReaderPage(reader, pdf.numPages);
    else saveReadingPosition(reader);
  } catch (error) {
    void source.then(file => file.close?.()).catch(() => {});
    if (signal.aborted) return;
    const message = error.message || String(error);
    reader.fileMissing = !reader.file.available || /The PDF is unavailable on this device\.|This PDF is missing\./.test(message);
    reader.error = reader.fileMissing ? 'This PDF is missing from this device. Choose its local file to restore it.' : message;
  } finally {
    if (reader.loading === loading) reader.loading = null;
  }
  if (reader.pdf && reader.find.running) queueSearch(reader, reader.find.query);
  if (state.reader === reader) {
    const restored = focus === '#pdf-reading-area' && document.activeElement === focusWhileOpening ? focus : undefined;
    render(reader.error ? '[data-desktop="retry-pdf"]' : restored);
  }
}

function leaveReader(focus, restoreOrigin = true) {
  const reader = state.reader;
  reader.navigation++;
  const origin = restoreOrigin ? reader.origin : null;
  dismissReaderContents(reader);
  rememberScroll(reader);
  state.reader = null;
  state.selected = reader.item.id;
  saveReaderSession();
  if (origin?.modal) {
    render(focus);
    openDialog(origin.modal);
    if (origin?.selector) form.querySelector(origin.selector)?.focus();
    return;
  }
  render(focus);
  if (!origin || origin.filter !== state.filter) return;
  const scrollRegion = root.querySelector('.workspace-content');
  if (scrollRegion) scrollRegion.scrollTop = origin.listScroll;
  window.scrollTo(0, origin.scroll);
  const target = root.querySelector(origin.selector) || root.querySelector('#desktop-query');
  target?.focus({ preventScroll: true });
  target?.scrollIntoView({ block: 'nearest' });
}

function closeTab(attachment) {
  const index = state.tabs.findIndex(reader => reader.file.id === attachment);
  if (index < 0) return;
  const [closed] = state.tabs.splice(index, 1);
  if (state.reader === closed) rememberScroll(closed);
  releaseReaderDocument(closed);
  if (state.reader === closed) {
    const adjacent = state.tabs[Math.min(index, state.tabs.length - 1)];
    if (!adjacent) {
      leaveReader('#desktop-query');
      return;
    }
    state.reader = null;
    void startPdf(adjacent.file.id, undefined, activeTabSelector);
    return;
  }
  saveReaderSession();
  const next = state.tabs[Math.min(index, state.tabs.length - 1)];
  render(state.reader ? activeTabSelector :
    next ? `[data-desktop="activate-tab"][data-value="${CSS.escape(next.file.id)}"]` : '#desktop-query');
}

const contentsControl = '[data-desktop="toggle-contents"]';

function refreshReaderContents(reader, focusHeading = false) {
  if (state.reader !== reader) return;
  const panel = root.querySelector('#pdf-contents');
  const bookmark = rememberFocus(panel);
  const position = panel.scrollTop;
  const outline = reader.outline;
  panel.hidden = !outline?.open;
  root.querySelector(contentsControl).setAttribute('aria-expanded', String(Boolean(outline?.open)));
  panel.innerHTML = readerContents(outline);
  if (!outline?.open) return;
  panel.scrollTop = position;
  const heading = panel.querySelector('#pdf-contents-heading');
  if (focusHeading) heading.focus({ preventScroll: true });
  else restoreFocus(panel, bookmark, () => heading);
}

function dismissReaderContents(reader, focus = false) {
  if (!reader?.outline?.open) return;
  reader.outline.open = false;
  reader.outline.selection = null;
  if (reader.outline.entries) reader.outline.error = '';
  refreshReaderContents(reader);
  if (focus && state.reader === reader) root.querySelector(contentsControl)?.focus({ preventScroll: true });
}

async function loadReaderContents(reader) {
  const { pdf, outline, engine } = reader;
  outline.loading = true;
  outline.error = '';
  refreshReaderContents(reader, true);
  try {
    Object.assign(outline, await engine.pdfContents(pdf));
  } catch {
    outline.error = 'Could not load contents.';
  } finally {
    outline.loading = false;
    if (reader.pdf === pdf && reader.outline === outline && outline.open) refreshReaderContents(reader);
  }
}

async function openContentsSection(reader, id) {
  const { outline, pdf, engine } = reader;
  const token = {};
  outline.selection = token;
  outline.error = '';
  refreshReaderContents(reader);
  const current = () => state.reader === reader && reader.pdf === pdf && outline.selection === token;
  try {
    const destination = await engine.contentsDestination(pdf, outline.destinations.get(id));
    if (!current()) return;
    if (!destination) throw new Error('Missing PDF destination');
    dismissReaderContents(reader);
    changePage(reader, destination.page, true);
    if (destination.point) reader.passage = { pageIndex: destination.page - 1, point: destination.point };
    refreshReaderPage(reader, contentsControl);
  } catch {
    if (!current()) return;
    outline.selection = null;
    outline.error = 'This section could not be opened.';
    refreshReaderContents(reader);
  }
}

function goToMatch(reader, index) {
  const find = reader.find;
  if (!find.hits.length) return;
  find.index = (index + find.hits.length) % find.hits.length;
  changePage(reader, find.hits[find.index].page);
}

function updateReaderMarks(reader, page, revealMatch = true) {
  const { find, passage } = reader;
  const jumpMatch = reader.jumpMatch?.page === reader.page ? reader.jumpMatch : undefined;
  const matches = jumpMatch ? [jumpMatch] : find.hits.filter(hit => hit.page === reader.page);
  return reader.engine.updatePdfMarks(page, matches, jumpMatch || find.hits[find.index], passage, revealMatch);
}

function updateHighlightMatchControl(reader, page) {
  const { find } = reader;
  root.querySelector('[data-desktop="highlight-match"]').disabled =
    !find.open || find.running || !reader.engine?.selectedMatch(page, find.hits[find.index]);
}

function updateReaderFind(reader, focus) {
  const page = root.querySelector('.pdf-page');
  if (!page) return;
  const { find } = reader;
  const bar = root.querySelector('.reader-find');
  const field = bar.querySelector('#pdf-query');
  const changedHeight = bar.hidden === find.open;
  bar.hidden = !find.open;
  if (field.value !== find.query) field.value = find.query;
  bar.querySelector('.find-status').textContent = searchStatus(find);
  for (const control of bar.querySelectorAll('[data-desktop^="match-"]')) {
    control.disabled = !find.hits.length || find.running;
  }
  if (page.dataset.page && Number(page.dataset.page) !== reader.page) refreshReaderPage(reader);
  else {
    if (reader.pdf) updateReaderMarks(reader, page);
    updateHighlightMatchControl(reader, page);
    page.classList.toggle('region-selectable', Boolean(reader.clipRegion));
    root.querySelector('[data-desktop="clip-region"]').setAttribute('aria-pressed', Boolean(reader.clipRegion));
    if (changedHeight && reader.fit === 'page') repaintReaderPage(reader);
  }
  if (focus) root.querySelector(focus)?.focus({ preventScroll: true });
}

function queueSearch(reader, query) {
  const find = reader.find;
  clearTimeout(find.timer);
  const revision = ++find.revision;
  Object.assign(find, { query, hits: [], index: -1, error: false, running: Boolean(query.trim()) });
  if (state.reader === reader) updateReaderFind(reader);
  if (!find.running) return;
  const stillCurrent = () => revision === find.revision && state.tabs.includes(reader);
  find.timer = setTimeout(async () => {
    try {
      const hits = await reader.engine.searchPdf(reader.pdf, query, stillCurrent);
      if (!stillCurrent()) return;
      find.hits = hits;
      const next = hits.findIndex(hit => hit.page >= reader.page);
      goToMatch(reader, next < 0 ? 0 : next);
    } catch {
      if (stillCurrent()) find.error = true;
    } finally {
      if (stillCurrent()) {
        find.running = false;
        if (state.reader === reader) updateReaderFind(reader);
      }
    }
  }, 150);
}

function resetSearch(reader) {
  clearTimeout(reader.find.timer);
  reader.find.revision++;
  Object.assign(reader.find, { open: false, query: '', hits: [], index: -1, running: false, error: false });
  updateReaderFind(reader, '[data-desktop="find"]');
}

function selectionForReader() {
  const reader = state.reader;
  const page = root.querySelector('.pdf-page');
  return page && reader?.engine?.selectedText(page);
}

let noteBodyRequest;

function loadNoteBodies(item) {
  if (noteBodyRequest?.item === item) return noteBodyRequest.result;
  const result = desktop.referenceNoteBodies(item.id).then(rows => new Map(rows.map(row => [row.id, row])));
  noteBodyRequest = { item, result };
  void result.catch(() => {
    if (noteBodyRequest?.result === result) noteBodyRequest = undefined;
  });
  return result;
}

async function hydrateVisibleNotes(item) {
  const status = root.querySelector('[data-note-loading]');
  if (!item || !status || status.closest('[hidden]')) return;
  const section = status.closest('.reader-note-section');
  try {
    const bodies = await loadNoteBodies(item);
    if (!status.isConnected) return;
    for (const target of section.querySelectorAll('[data-note-body]')) {
      const body = bodies.get(target.dataset.noteBody);
      target.innerHTML = body ? noteBody(body) : quiet('Note unavailable.');
    }
    status.remove();
  } catch {
    if (status.isConnected) {
      status.innerHTML = `Could not load notes. ${button('retry-note-bodies', 'Retry', '', 'secondary small-button')}`;
    }
  }
}

async function refreshReadingItems(id, highlightsChanged) {
  const catalog = state.rawReferences;
  let rows;
  try {
    rows = await desktop.referenceReadingItems(id);
  } catch {
    return refreshLibrary();
  }
  if (state.rawReferences !== catalog) return refreshReadingItems(id, highlightsChanged);
  catalogRevision++;
  const reference = state.library.references.find(item => item.id === id);
  const members = state.rawReferences.filter(item => item.id === id || state.research.merged[item.id] === id);
  const byId = new Map(rows?.map(row => [row.id, row]));
  if (!reference || members.length !== byId.size || members.some(item => !byId.has(item.id))) {
    await refreshLibrary();
    return;
  }
  for (const member of members) {
    const row = byId.get(member.id);
    member.notes = row.notes;
    member.annotations = row.annotations;
  }
  const rowsInMergeOrder = [byId.get(id), ...rows.filter(row => row.id !== id)];
  reference.notes = rowsInMergeOrder.flatMap(row => row.notes);
  reference.annotations = rowsInMergeOrder.flatMap(row => row.annotations);
  if (noteBodyRequest?.item.id === id) noteBodyRequest = undefined;
  if (highlightsChanged) referenceView.invalidateReference(id);

  const reader = state.reader;
  if (!reader) {
    const visible = visibleReferences();
    if (!visible.some(item => item.id === state.selected)) state.selected = visible[0]?.id;
    render();
  } else if (reader.item.id === id) {
    reader.item = reference;
    const entries = root.querySelector('.reader-entries');
    const bookmark = rememberFocus(entries);
    entries.innerHTML = readerAnnotations(reader, state.library.noteBodiesDeferred);
    root.querySelector('.reader-notes .count').textContent =
      reference.annotations.filter(row => row.attachment === reader.file.id).length;
    restoreFocus(entries, bookmark, () => entries.querySelector('[data-desktop="new-note"]'));
    void hydrateVisibleNotes(reference);
    if (highlightsChanged && reader.pdf && !reader.error) {
      reader.engine.updatePdfAnnotations(root.querySelector('.pdf-page'), pdfHighlights(reader));
    }
  }
}

async function completeReadingEdit(editing, kind, message) {
  try {
    await refreshReadingItems(editing.item.id, kind === 'highlight');
  } catch {
    notice('The workspace could not refresh.');
  }
  if (state.editing === editing && state.dialog === kind) dialog.close();
  if (message) notice(message);
}

function readingItemControls(editing, kind) {
  const item = state.reader?.item || current();
  if (item?.id !== editing.item.id) return [];
  return [...root.querySelectorAll(`[data-desktop="edit-${kind}"]`)];
}

function offerUndo(message, label, apply, restore = () => workspaceFocus()?.focus()) {
  const row = document.createElement('div');
  row.className = 'reading-undo-notice';
  row.innerHTML = `<span role="status">${escape(message)}</span>
    <button type="button" class="secondary small-button" aria-label="Undo ${escape(label)}">Undo</button>
    <button type="button" class="icon-button small-icon" aria-label="Dismiss ${escape(label)} notice">${icon('close', 14)}</button>`;
  const [undo, dismiss] = row.querySelectorAll('button');
  const close = restored => {
    row.remove();
    readingUndo.hidden = !readingUndo.childElementCount;
    restore(restored);
  };
  undo.addEventListener('click', async () => {
    undo.disabled = dismiss.disabled = true;
    try {
      await apply();
      close(true);
    } catch (error) {
      undo.disabled = dismiss.disabled = false;
      undo.focus({ preventScroll: true });
      reportError(error);
    }
  });
  dismiss.addEventListener('click', () => close(false));
  readingUndo.hidden = false;
  readingUndo.append(row);
  readingUndo.scrollTop = readingUndo.scrollHeight;
}

function offerReadingUndo(editing, kind, index) {
  const { entry, item } = editing;
  const focusItem = restored => {
    const controls = readingItemControls(editing, kind);
    const target = controls.find(control => restored && control.dataset.value === entry.id) || controls[Math.min(index, controls.length - 1)];
    const fallback = ((state.reader?.item || current())?.id === item.id && root.querySelector('[data-desktop="new-note"]')) || workspaceFocus();
    (target || fallback)?.focus();
  };
  offerUndo(kind === 'note' ? 'Note deleted.' : 'Highlight deleted.', `${kind} deletion`, async () => {
    if (kind === 'note') await desktop.restoreReaderNote(entry.id);
    else await desktop.restoreHighlight(entry.id);
    await refreshReadingItems(item.id, kind === 'highlight');
  }, focusItem);
  focusItem(false);
}

const metricRefreshes = new Map();
const metricDate = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' });
const publicationNoticeLabels = new Map([
  ['retraction', 'Retraction'],
  ['partial-retraction', 'Partial retraction'],
  ['expression-of-concern', 'Expression of concern'],
  ['correction', 'Correction'],
  ['reinstatement', 'Reinstatement'],
  ['withdrawal', 'Withdrawal'],
  ['removal', 'Removal'],
]);

function showPublicationNotices(section, notices) {
  const region = section.closest('.inspector').querySelector('[data-publication-notices]');
  region.innerHTML = notices.length ? `<h3>Publication notices</h3><ul>${notices.map(entry => {
    const label = publicationNoticeLabels.get(entry.kind) || 'Publication update';
    const urgent = ['retraction', 'partial-retraction', 'expression-of-concern', 'withdrawal', 'removal'].includes(entry.kind);
    const source = entry.source === 'retraction-watch' ? 'Retraction Watch' :
      entry.source === 'publisher' ? 'Publisher via Crossref' : 'Crossref';
    return `<li class="${urgent ? 'publication-notice-urgent' : ''}">
      <div><strong>${label}</strong><p>${source}${entry.date ? ` · ${escape(entry.date)}` : ''}</p></div>
      ${entry.doi ? button('open-publication-notice', 'Open notice', '', 'secondary small-button',
        `${value(entry.doi)} aria-label="Open notice for ${label.toLowerCase()}${entry.date ? ` (${escape(entry.date)})` : ''}"`) : ''}
    </li>`;
  }).join('')}</ul>` : '';
}

function refreshCitationCount(doi, useCached = false) {
  const key = doiKey(doi);
  if (!metricRefreshes.has(key)) {
    const request = (async () => {
      if (useCached) {
        const cached = await desktop.citationMetrics(doi, false);
        if (cached?.citationCount > 0) return cached;
      }
      return desktop.citationMetrics(doi, true);
    })().finally(() => metricRefreshes.delete(key));
    metricRefreshes.set(key, request);
  }
  return metricRefreshes.get(key);
}

function queueCaptureCitationCheck(doi) {
  // The inspector displays failures while it is showing this DOI.
  void refreshCitationCount(doi, true).catch(() => {});
}

let citationView = 0;
let automaticCitationRequest;

async function hydrateCitationMetrics(refresh = false) {
  const section = root.querySelector('[data-citation-doi]');
  if (!section) return;
  const view = ++citationView;
  const isCurrent = () => section.isConnected && view === citationView;
  const doi = section.dataset.citationDoi;
  const trigger = section.querySelector('button');
  const status = section.querySelector('[data-citation-status]');
  const paint = metrics => {
    if (!isCurrent() || !metrics) return;
    const { citationCount, referenceCount, checkedAt, notices = [], source: registry = 'Crossref' } = metrics;
    showPublicationNotices(section, notices);
    const count = section.querySelector('[data-citation-result]');
    const source = section.querySelector('[data-citation-source]');
    count.textContent = citationCount === null ? 'Count unavailable' : citationCount === 0 ? 'No citations indexed' :
      `${citationCount.toLocaleString()} ${citationCount === 1 ? 'citation' : 'citations'}`;
    const qualifier = registry === 'Crossref' ? 'deposited' : 'linked';
    const references = referenceCount === null ? '' :
      ` · ${referenceCount.toLocaleString()} ${qualifier} ${referenceCount === 1 ? 'reference' : 'references'}`;
    source.textContent = `${registry} · ${metricDate.format(checkedAt * 1000)}${references}`;
    count.hidden = source.hidden = false;
    trigger.textContent = 'Refresh';
  };
  trigger.disabled = true;
  status.textContent = '';
  try {
    const request = refresh ? refreshCitationCount(doi) : metricRefreshes.get(doiKey(doi));
    const cachedMetrics = desktop.citationMetrics(doi, false);
    if (request) {
      status.textContent = 'Checking citation counts…';
      // A rebuilt inspector still shows saved counts and publication notices during a check.
      const [result] = await Promise.allSettled([request, cachedMetrics.then(paint)]);
      if (result.status === 'rejected') throw result.reason;
      paint(result.value);
      if (isCurrent()) status.textContent = '';
      return;
    }
    const cached = await cachedMetrics;
    if (!isCurrent()) return;
    paint(cached);
    trigger.disabled = false;
    if (!automaticCitationsEnabled() || (cached && Date.now() / 1000 - cached.checkedAt < citationRefreshAge)) return;

    // Give keyboard and search navigation time to settle on a paper.
    await new Promise(resolve => setTimeout(resolve, 1200));
    if (automaticCitationRequest) await automaticCitationRequest.catch(() => {});
    if (!isCurrent() || !automaticCitationsEnabled()) return;
    status.textContent = 'Checking citation counts…';
    trigger.disabled = true;
    const check = refreshCitationCount(doi);
    automaticCitationRequest = check;
    try {
      paint(await check);
      if (isCurrent()) status.textContent = '';
    } finally {
      automaticCitationRequest = undefined;
    }
  } catch (error) {
    if (isCurrent()) status.textContent = typeof error === 'string' ? error : 'Could not load citation counts.';
  } finally {
    if (isCurrent()) trigger.disabled = false;
  }
}

async function editReadingItem(kind, id, selection, target) {
  const item = state.reader?.item || current();
  let entry = kind === 'note' ? item?.notes.find(note => note.id === id) :
    item?.annotations.find(annotation => annotation.id === id);
  if (id && !entry) throw new Error(kind === 'note' ? 'This note is no longer available.' : 'This highlight is no longer available.');
  if (kind === 'note' && entry && state.library.noteBodiesDeferred) {
    const expired = () => !target.isConnected || dialog.open || item !== (state.reader?.item || current());
    let body;
    try {
      body = (await loadNoteBodies(item)).get(entry.id);
    } catch (error) {
      if (expired()) return;
      throw error;
    }
    if (expired()) return;
    if (!body) throw new Error('This note is no longer available.');
    entry = { ...entry, ...body };
  }
  const reader = state.reader;
  const placement = kind === 'note' && !entry && reader?.pdf
    ? selection || selectionForReader() || { pageIndex: reader.page - 1, rects: [] } : undefined;
  const pageLabels = kind === 'highlight' && !entry && selection && reader?.pdf
    ? reader.engine.pageLabels(reader.pdf) : undefined;
  state.editing = { item, entry, selection, reader, placement, pageLabels };
  openDialog(kind);
}

function plainNote(note) {
  if (!note) return '';
  if (note.plainText != null) return note.plainText;
  const body = new DOMParser().parseFromString(desktop.noteHtml(note.html), 'text/html').body;
  for (const block of body.querySelectorAll('p,li,blockquote,br,tr,h1,h2,h3,h4')) block.after('\n');
  return body.textContent.trim();
}

function showReadingEditor() {
  const { entry, selection, placement } = state.editing;
  const note = state.dialog === 'note';
  const color = /^#[0-9a-f]{6}$/i.test(entry?.color || '') ? entry.color : '#ffcc66';
  const title = note ? (entry ? 'Edit note' : 'Add note') : (entry ? 'Edit highlight' : 'Add highlight');
  form.innerHTML = `${modalHeader(title)}<div class="reference-fields">
    ${note ? `<label>Title<input name="title" value="${escape(entry?.title)}"></label>
      ${placement ? quiet(placement.rects.length ? 'Linked to the selected passage.' : 'Linked to PDF page ' + (placement.pageIndex + 1) + '.') : ''}
      <label>Note<textarea name="text" rows="5">${escape(plainNote(entry))}</textarea></label>`
      : `<label>Selected text<textarea name="text" rows="3" required>${escape(entry?.text || selection?.text)}</textarea></label>
        <label>Comment<textarea name="comment" rows="3">${escape(entry?.comment)}</textarea></label>
        <label class="color-field">Highlight color<input name="color" type="color" value="${color}"></label>`}
    </div><footer>${entry ? button('delete-reading-item', 'Delete', '', 'danger-button') : '<span></span>'}
    <button class="primary" type="submit">${entry ? 'Save changes' : title}</button></footer>`;
}

async function saveReadingItem(fields) {
  const editing = state.editing;
  const { item, entry, selection, reader, placement, pageLabels } = editing;
  const kind = state.dialog;
  if (kind === 'note') {
    await desktop.writeReaderNote({ ...fields, id: entry?.id ?? null, reference: reader?.file.sourceReference || item.id,
      attachment: entry?.attachment || reader?.file.id || null, placement: placement ?? null });
  } else if (entry) {
    await desktop.changeHighlight(entry.id, fields);
  } else {
    const { pageIndex, rects } = selection;
    const labels = await pageLabels;
    const label = labels?.[pageIndex] || String(pageIndex + 1);
    await desktop.createHighlight(reader.file.id, label, { pageIndex, rects }, fields);
  }
  await completeReadingEdit(editing, kind, kind === 'note' ? 'Note saved.' : 'Highlight saved.');
}

async function openCitation(item = state.reader?.item || current()) {
  if (!item) return;
  const engine = await import('./citations.js');
  await bibliography.refresh();
  const style = localStorage.getItem('prometheia.citation.style') || 'apa';
  const key = bibliography.reserveKeys()[item.id] || citationKey(item);
  state.citation = { item, engine, style, key, draft: key, syntax: 'key', saving: false, advanced: false };
  openDialog('citation');
}

function showCitation() {
  const { item, engine, style, key, draft, syntax, saving, advanced } = state.citation;
  const formatted = engine.formattedCitation(item, style);
  const editable = isBibliographyReference(item);
  const changed = draft !== key;
  form.innerHTML = `${modalHeader('Cite reference')}
    <div class="citation-heading"><p>${escape(item.title)}</p><label>Style<select id="citation-style">
      ${citationStyles.map(([id, name]) => `<option value="${id}" ${style === id ? 'selected' : ''}>${name}</option>`).join('')}
    </select></label></div>
    <div class="citation-output" aria-label="Formatted reference">${formatted.html}</div>
    <div class="citation-actions">
      ${button('copy-reference', 'Copy reference', 'cite', 'primary')}
      ${button('copy-in-text', 'Copy in-text citation', 'cite')}
    </div>
    <details class="citation-advanced" ${advanced ? 'open' : ''}>
    <summary>Citation key &amp; export</summary>
    <div class="citation-export">${editable ? `<div class="citation-key-editor"><label class="citation-key-field">Citation key
      <input id="citation-key" value="${escape(draft)}" spellcheck="false" autocomplete="off"
        aria-describedby="citation-key-hint citation-key-status" ${saving ? 'readonly' : ''}></label>
      <button type="submit" class="secondary" ${changed && !saving ? '' : 'disabled'}>Save key</button>
      <p class="muted" id="citation-key-hint">Used for citation copying, BibTeX export and linked bibliographies. Update any citations that use the previous key.</p>
      <p id="citation-key-status" role="status" aria-live="polite"></p></div>`
      : `<label class="citation-key-field">Citation key<input id="citation-key" value="${escape(key)}" readonly></label>`}
      <label>Copy as<select id="citation-syntax">
        ${[['key', 'BibTeX key'], ['latex', 'LaTeX'], ['pandoc', 'Pandoc / Quarto']].map(([id, name]) =>
          `<option value="${id}" ${syntax === id ? 'selected' : ''}>${name}</option>`).join('')}
      </select></label>
      ${button('copy-bibtex-key', 'Copy', '', 'secondary', `aria-label="Copy selected citation syntax" ${changed ? 'disabled' : ''}`)}
      ${editable ? button('export-citation', 'Export reference', '', 'secondary', changed ? 'disabled' : '') : ''}</div></details>`;
}

function updateCitationKeyControls() {
  const citation = state.citation;
  const changed = citation.draft !== citation.key;
  form.querySelector('#citation-key').readOnly = citation.saving;
  form.querySelector('button[type="submit"]').disabled = !changed || citation.saving;
  for (const action of ['copy-bibtex-key', 'export-citation']) {
    form.querySelector(`[data-desktop="${action}"]`).disabled = changed || citation.saving;
  }
}

async function saveCitationKey() {
  const citation = state.citation;
  if (citation.saving || citation.draft === citation.key || !isBibliographyReference(citation.item)) return;
  const open = () => dialog.open && state.dialog === 'citation' && state.citation === citation;
  const key = citation.draft.trim();
  citation.saving = true;
  updateCitationKeyControls();
  try {
    await bibliography.setKey(citation.item.id, key);
    citation.key = citation.draft = key;
    void bibliography.refresh();
    if (open()) {
      const input = form.querySelector('#citation-key');
      input.value = key;
      input.removeAttribute('aria-invalid');
      form.querySelector('#citation-key-status').textContent = 'Citation key saved.';
      input.focus();
    }
  } catch (error) {
    if (open()) {
      const input = form.querySelector('#citation-key');
      input.setAttribute('aria-invalid', 'true');
      form.querySelector('#citation-key-status').textContent = error.message || String(error);
      input.focus();
    }
  } finally {
    citation.saving = false;
    if (open()) updateCitationKeyControls();
  }
}

async function copyFormattedText({ html, plain }) {
  if (typeof ClipboardItem !== 'undefined' && navigator.clipboard?.write) {
    try {
      await navigator.clipboard.write([new ClipboardItem({
        'text/html': new Blob([html], { type: 'text/html' }),
        'text/plain': new Blob([plain], { type: 'text/plain' }),
      })]);
      return;
    } catch { /* The desktop clipboard also works when rich clipboard writes are unavailable. */ }
  }
  await desktop.copyResearch(plain);
}

async function copyCitation(inText) {
  const { item, engine, style } = state.citation;
  const citation = engine.formattedCitation(item, style);
  if (inText) await desktop.copyResearch(citation.inline);
  else await copyFormattedText(citation);
  notice(inText ? 'In-text citation copied.' : 'Reference copied.');
}

async function formatBibliography(items, style, signal) {
  const records = items.map(item => cslRecord(item, item.id));
  const worker = new Worker(new URL('./bibliography-worker.js', import.meta.url), { type: 'module' });
  try {
    return await new Promise((resolve, reject) => {
      const fail = () => reject(new Error('Could not format the bibliography. Try again or choose another style.'));
      worker.onmessage = ({ data }) => data ? resolve(data) : fail();
      worker.onerror = fail;
      worker.onmessageerror = fail;
      signal.addEventListener('abort', () => reject(signal.reason), { once: true });
      worker.postMessage({ records, style });
    });
  } finally {
    worker.terminate();
  }
}

function bibliographyFilename(scope, fallback = 'references', extension = 'bib') {
  const name = scope.normalize('NFKD').replace(/[^a-z0-9]+/gi, '-').replace(/^-|-$/g, '').slice(0, 80).toLowerCase();
  return `${name || fallback}.${extension}`;
}

function openBibliographyExport(items, scope, key = null) {
  items = items.filter(isBibliographyReference);
  if (!items.length) return;
  const style = localStorage.getItem('prometheia.citation.style') || 'apa';
  state.exportDraft = { items, scope, key, keyScope: state.rawReferences, format: 'bibtex', style };
  openDialog('export');
  form.elements.bibliography_format.focus();
}

function showBibliographyExport() {
  const { items, scope, key, format, style, formatting } = state.exportDraft;
  const formatted = format === 'formatted';
  const count = `${items.length.toLocaleString()} ${items.length === 1 ? 'reference' : 'references'}`;
  const disabled = state.busy ? 'disabled' : '';
  form.innerHTML = `${modalHeader(key === null ? 'Export references' : 'Export reference', true)}
    ${quiet(key !== null ? scope : state.selection ? `${count} selected` : `${scope} · ${count}`)}
    <div class="reference-fields"><label>Format
      <select name="bibliography_format" ${disabled}>${Object.entries(desktop.bibliographyFormats).map(([id, option]) =>
        `<option value="${id}" ${format === id ? 'selected' : ''}>${option.label} (.${option.extension})</option>`).join('')}
        ${key === null ? `<option value="formatted" ${formatted ? 'selected' : ''}>Formatted bibliography</option>` : ''}
      </select>
    </label>
    ${formatted ? `<label>Citation style<select name="bibliography_style" ${disabled}>
      ${citationStyles.map(([id, name]) => `<option value="${id}" ${style === id ? 'selected' : ''}>${name}</option>`).join('')}
    </select></label>` : ''}</div>
    ${state.busy ? `<p class="muted" role="status">${formatted ? 'Formatting bibliography…' : 'Saving references…'}</p>` : ''}
    <footer>${key === null ? button('close', 'Cancel', '', 'secondary', formatting ? '' : disabled)
      : button('export-back', 'Back to citation', 'back', 'secondary', disabled)}
      <button type="submit" class="primary" ${disabled}>${formatted ? 'Copy bibliography' : 'Export'}</button></footer>`;
}

function backFromExport() {
  state.exportDraft = null;
  openDialog('citation');
  form.querySelector('[data-desktop="export-citation"]').focus();
}

async function exportBibliography(formatId) {
  const draft = state.exportDraft;
  const { items, scope, key, keyScope, style } = draft;
  const formatted = formatId === 'formatted' && key === null;
  const format = desktop.bibliographyFormats[formatId];
  if (!formatted && !Object.hasOwn(desktop.bibliographyFormats, formatId)) return;
  draft.format = formatId;
  const formatting = formatted ? new AbortController() : null;
  draft.formatting = formatting;
  state.busy = true;
  state.dialogError = '';
  refreshDialog();
  try {
    if (formatted) {
      const { html, plain } = await formatBibliography(items, style, formatting.signal);
      draft.formatting = null;
      form.querySelector('footer [data-desktop="close"]').disabled = true;
      await copyFormattedText({ html: sanitizeBibliographyMarkup(html), plain });
      dialog.close();
      notice(`Copied ${items.length.toLocaleString()} ${items.length === 1 ? 'reference' : 'references'}.`);
      return;
    }
    const filename = key === null ? bibliographyFilename(scope, 'prometheia', format.extension) :
      `${key.replace(/[^\w.+-]/g, '-')}.${format.extension}`;
    const path = await desktop.selectBibliographyExport(filename, format);
    if (!path) return;
    const keys = key === null ? bibliography.reserveKeys(keyScope) : { [items[0].id]: key };
    let text;
    if (formatId === 'csl') {
      text = cslJsonBibliography(items, keys);
    } else {
      const engine = await import('./bibtex-export.js');
      text = key === null ? await engine.bibliographyText(items, keys) : engine.bibtex(items[0], key).text;
    }
    await desktop.saveBibliography(path, text, format);
    dialog.close();
    notice(`Exported ${items.length.toLocaleString()} ${items.length === 1 ? 'reference' : 'references'}.`);
  } catch (error) {
    if (!formatting?.signal.aborted) throw error;
    dialog.close();
  } finally {
    draft.formatting = null;
    finishDesktopTask();
    if (dialog.open && state.dialog === 'export') {
      refreshDialog();
      form.querySelector('button[type="submit"]').focus();
    }
  }
}

function modalHeader(title, compact = false) {
  const close = button('close', icon('close'), '', 'icon-button', `aria-label="Close dialog" ${state.busy ? 'disabled' : ''}`);
  const heading = `<h1 id="import-heading" tabindex="-1">${title}</h1>`;
  const error = state.dialogError ? `<p class="form-error" role="alert">${escape(state.dialogError)}</p>` : '';
  if (compact) return `<header class="dialog-top compact-dialog-top">${heading}${close}</header>${error}`;
  return `<header class="dialog-top"><span class="document-icon">${icon(state.dialog === 'import' ? 'import' : 'paper', 27)}</span>
    ${close}</header>${heading}${error}`;
}

function showImportSource() {
  form.innerHTML = `${modalHeader('Import references', true)}
    <div class="workspace-settings-options import-source-options">
      ${button('open-zotero-import', '<span><strong>Zotero library</strong><small>Bring over collections, PDFs, notes, and highlights.</small></span>', 'library', 'workspace-settings-option', 'aria-label="Zotero library"')}
      ${button('open-bibliography-import', '<span><strong>BibTeX or RIS</strong><small>Import references from a bibliography file.</small></span>', 'cite', 'workspace-settings-option', 'aria-label="BibTeX or RIS"')}
    </div>`;
}

function showImport() {
  const report = state.report;
  const disabled = state.busy ? 'disabled' : '';
  const savedLink = report?.missingPdfs.find(file => file.linkedPath)?.linkedPath;
  const mapFolders = Boolean(state.linkedBase && (savedLink || state.previousLinkedBase || state.linkedBaseDraft));
  const mappingPending = state.linkedBaseDraft.trim() !== state.previousLinkedBase;
  const summary = report ? `<section class="import-summary" aria-label="Zotero import preview" tabindex="-1">${[
      ['References', report.references], ['Collections', report.collections], ['PDFs available', report.pdfs],
    ].map(([label, count]) => `<div><strong>${count}</strong><span>${label}</span></div>`).join('')}
      <p class="import-breakdown">${[
        report.notes && `${report.notes} ${report.notes === 1 ? 'note' : 'notes'}`,
        report.highlights && `${report.highlights} ${report.highlights === 1 ? 'highlight' : 'highlights'}`,
        report.otherAnnotations && `${report.otherAnnotations} other ${report.otherAnnotations === 1 ? 'annotation' : 'annotations'}`,
        report.existingReferences && `${report.existingReferences} already in the library`,
        report.restoredPdfs && `${report.restoredPdfs} ${report.restoredPdfs === 1 ? 'PDF' : 'PDFs'} ready to restore`,
      ].filter(Boolean).join(' · ') || 'No notes or annotations'}</p>
      ${report.existingReferences ? '<p class="import-breakdown">Reimport restores missing PDFs and keeps your local edits.</p>' : ''}</section>` : '';
  form.innerHTML = `${modalHeader('Import from Zotero', true)}
    ${summary}
    <div class="zotero-import-body">
    ${quiet('Choose zotero.sqlite from your Zotero data directory. Prometheia copies the files into its own library.')}
    <div class="desktop-import-source">${button('pick-source', state.source ? 'Change database' : 'Choose database', 'folder', 'secondary', disabled)}
    ${state.source ? `<span title="${escape(state.source)}">${escape(state.source)}</span>` : ''}
    ${state.source ? button('pick-linked', state.linkedBase ? 'Change linked PDF folder' : 'Choose linked PDF folder', 'folder', 'secondary', disabled) : ''}</div>
    ${!state.source ? `<details class="zotero-location-help">
      <summary>Where to find zotero.sqlite</summary>
      <p>In Zotero, open <strong>Settings → Advanced → Files and Folders</strong> and choose <strong>Show Data Directory</strong>. Select <code>zotero.sqlite</code> from that folder here.</p>
    </details>` : ''}
    ${state.busy ? '<p class="muted" role="status">Working on the Zotero library…</p>' : ''}
    ${state.linkedBase ? `<p class="muted zotero-folder-path">${escape(state.linkedBase)}</p>` : ''}
    ${mapFolders ? `
      <details class="linked-folder-mapping" ${state.previousLinkedBase || state.linkedBaseDraft ? 'open' : ''}>
        <summary>Linked PDFs moved to a new folder</summary>
        <div class="reference-fields">
          <div class="linked-folder-entry">
            <label>Original folder path<input name="previous_linked_base" value="${escape(state.linkedBaseDraft)}"
              aria-describedby="linked-folder-help" spellcheck="false" ${disabled}></label>
            ${button('apply-linked-mapping', 'Update preview', '', 'secondary',
              state.busy || (!state.linkedBaseDraft.trim() && !state.previousLinkedBase) ? 'disabled' : '')}
          </div>
          <p id="linked-folder-help" class="muted">Prometheia keeps the same subfolder paths under the current folder.${savedLink
            ? ` One saved path is <span class="zotero-folder-path">${escape(savedLink)}</span>.` : ''}</p>
        </div>
      </details>` : ''}
    ${report ? `
      ${report.missingPdfs.length ? `<div class="missing-files"><h3>${report.missingPdfs.length} ${report.missingPdfs.length === 1 ? 'PDF is' : 'PDFs are'} missing</h3>
      ${quiet('Locate a file now or import its reference and annotations and restore it later.')}
      <ul>${report.missingPdfs.map(file =>
        `<li><div><strong>${escape(file.filename)}</strong><small>${escape(file.title)} · ${escape(file.reason)}</small></div>
        ${button('locate-import-pdf', 'Locate PDF', '', 'secondary small-button',
          `${value(file.id)} aria-label="Locate PDF for ${escape(file.filename)}" data-filename="${escape(file.filename)}" ${disabled}`)}</li>`).join('')}</ul></div>` : ''}
      ${state.pdfLocations.size ? `<div class="missing-files"><h3>Selected replacements</h3>
      <ul>${[...state.pdfLocations].map(([id, file]) => `<li><div><strong>${escape(file.filename)}</strong>
        <small>${escape(file.path.split(/[\\/]/).pop())}</small></div>
        ${button('undo-import-pdf', 'Undo', '', 'secondary small-button',
          `${value(id)} aria-label="Undo replacement for ${escape(file.filename)}" ${disabled}`)}</li>`).join('')}</ul></div>` : ''}` : ''}
    </div>
    <footer>${button('change-import-source', 'Change source', 'back', 'secondary', disabled)}
      ${button('confirm-import', report?.existingReferences ? 'Reimport library' : 'Import library', 'import', 'primary', !report || state.busy || mappingPending ? 'disabled' : '')}</footer>`;
}

function showImportResult() {
  const report = state.importResult;
  const missing = report.missingPdfs.length;
  const counts = [
    [report.references - report.existingReferences, 'New references'],
    [report.existingReferences, 'Existing references processed'],
    [report.collections, 'Collections'],
    [report.pdfs, 'PDFs available'],
    [report.notes, 'Notes processed'],
    [report.highlights, 'Highlights processed'],
  ];
  if (report.restoredPdfs) counts.push([report.restoredPdfs, 'PDFs restored']);
  if (report.otherAnnotations) counts.push([report.otherAnnotations, 'Other annotations']);
  form.innerHTML = `${modalHeader('Zotero import complete')}
    <dl class="import-results">${counts.map(([count, label]) => `<div><dt>${label}</dt><dd>${count}</dd></div>`).join('')}</dl>
    ${missing ? `<div class="import-follow-up"><strong>${missing} ${missing === 1 ? 'PDF still needs' : 'PDFs still need'} locating</strong>
      ${quiet('Open the missing PDFs list to choose files, or reimport after downloading them in Zotero.')}</div>` : ''}
    <footer>${missing ? button('view-import-library', 'Open library') : '<span></span>'}
      ${missing ? button('view-import-missing', 'Review missing PDFs', 'arrow', 'primary')
        : button('view-import-library', 'Open library', 'arrow', 'primary')}</footer>`;
}

function showBibliography() {
  const links = bibliography.status();
  const disabled = state.busy ? 'disabled' : '';
  const collections = collectionTree(state.library.collections);
  const names = new Map(collections.map(row => [row.id, row.name]));
  form.innerHTML = `${modalHeader('Linked BibTeX', true)}
    <div class="linked-bibtex-body">
      ${links.length ? `<ul class="linked-bibtex-list" aria-label="Linked files">${links.map(({ path, collection, error }) => {
        const filename = path.split(/[/\\]/u).at(-1);
        return `<li>
          <div class="linked-bibtex-file">
            <strong>${escape(collection ? names.get(collection) || 'Unavailable collection' : 'Entire library')}</strong>
            <span title="${escape(path)}">${escape(path)}</span>
            ${error ? `<p class="form-error" role="alert">${escape(error)}</p>` : ''}
          </div>
          <div class="bibliography-actions">
            ${error ? button('retry-bibliography', 'Retry', '', 'secondary small-button',
              `${value(path)} aria-label="Retry ${escape(filename)}" ${disabled}`) : ''}
            ${button('stop-bibliography', 'Unlink', '', 'secondary small-button',
              `${value(path)} aria-label="Unlink ${escape(filename)}" ${disabled}`)}
          </div>
        </li>`;
      }).join('')}</ul>` : quiet('Link a bibliography and it will update as you edit the library.')}
      <div class="reference-fields">
        <label>Include in the new file
          <select name="bibliography_scope" ${disabled}>
            <option value="">Entire library</option>
            ${collections.map(row => `<option value="${escape(row.id)}" ${row.id === state.bibliographyScope ? 'selected' : ''}>${'  '.repeat(Math.min(row.depth, 7))}${escape(row.name)}</option>`).join('')}
          </select>
        </label>
      </div>
    </div>
    <footer><span></span>${button('link-bibliography', 'Link a .bib file', 'folder', 'primary', disabled)}</footer>`;
}

const referenceKinds = [
  ['document', 'Document'], ['journalArticle', 'Journal article'], ['book', 'Book'],
  ['bookSection', 'Book chapter'], ['conferencePaper', 'Conference paper'], ['preprint', 'Preprint'],
  ['report', 'Report'], ['thesis', 'Thesis'], ['dataset', 'Dataset'],
];
const referenceFields = {
  year: ['date'], doi: ['DOI'], journal: citationMetadata.fields['container-title'],
  publisher: citationMetadata.fields.publisher, volume: ['volume'], issue: ['issue'],
  pages: ['pages'], issn: ['ISSN'], isbn: ['ISBN'], language: ['language'], abstractNote: ['abstractNote'],
};

function filledReferenceKey(item, input) {
  const keys = referenceFields[input];
  return keys.find(key => item?.fields[key]?.trim()) ?? keys[0];
}

function referenceFieldValue(item, input) {
  return input === 'year' ? publicationDate(item) : item?.fields[filledReferenceKey(item, input)] ?? '';
}

function publicationEditor(item) {
  const kind = item?.kind ?? 'document';
  const kinds = referenceKinds.some(([id]) => id === kind) ? referenceKinds
    : [...referenceKinds, [kind, kind.replace(/([a-z])([A-Z])/g, '$1 $2').replace(/^./, char => char.toUpperCase())]];
  const field = (name, label) =>
    `<label>${label}<input name="${name}" value="${escape(referenceFieldValue(item, name))}"></label>`;
  return `<details class="publication-fields"><summary>Publication details</summary>
    <div class="reference-fields">
      <label>Type<select name="kind">${kinds.map(([id, name]) => `<option value="${escape(id)}" ${id === kind ? 'selected' : ''}>${escape(name)}</option>`).join('')}</select></label>
      ${field('journal', 'Journal or publication')}
      <div class="publication-numbers">
        ${field('volume', 'Volume')}${field('issue', 'Issue')}${field('pages', 'Pages or article number')}
      </div>
      ${field('publisher', 'Publisher')}
      <div class="publication-numbers">${field('issn', 'ISSN')}${field('isbn', 'ISBN')}${field('language', 'Language')}</div>
      <label>Abstract<textarea name="abstractNote" rows="3">${escape(referenceFieldValue(item, 'abstractNote'))}</textarea></label>
    </div></details>`;
}

function editedReferenceFields(item, initial, fields) {
  const changes = {};
  for (const [input, keys] of Object.entries(referenceFields)) {
    const value = fields[input];
    if (value === undefined || value === initial.get(input)) continue;
    if (value.trim()) {
      changes[filledReferenceKey(item, input)] = value;
    } else {
      for (const key of keys) changes[key] = '';
    }
  }
  return changes;
}

function doiActionLabel(doi, editing) {
  return doi.trim() ? (editing ? 'Fill missing fields' : 'Look up') : 'Find DOI';
}

function doiSearchInputs(data) {
  return {
    title: String(data.get('title') ?? '').trim(),
    author: String(data.get('authors') ?? '').split(';').map(name => name.trim()).find(Boolean) || '',
    year: String(data.get('year') ?? '').match(/\b\d{4}\b/)?.[0] || '',
  };
}

const comparePaperTitles = new Intl.Collator(undefined, { sensitivity: 'base', ignorePunctuation: true }).compare;
const authorWords = (text = '') => text.normalize('NFD').toLowerCase().replace(/\p{M}/gu, '').match(/[\p{L}\p{N}]+/gu)?.join(' ') || '';

function doiMatches(matches, search) {
  const enteredAuthor = ` ${authorWords(search.author)} `;
  const score = match => {
    const family = authorWords(match.firstAuthorFamily);
    return 4 * (comparePaperTitles(match.title, search.title) === 0)
      + 2 * Boolean(family && enteredAuthor.includes(` ${family} `))
      + Number(Boolean(search.year && match.year === search.year));
  };
  const ranked = matches.map(match => ({ match, score: score(match) })).sort((a, b) => b.score - a.score);
  return ranked.slice(0, 5).map(({ match }) => {
    const details = [match.authors, match.journal, match.year].filter(Boolean).join(' · ');
    return `<li><button type="button" class="doi-match" data-desktop="use-doi-match" ${value(match.doi)}
      aria-label="Use DOI for ${escape(match.title)}">
      <strong>${escape(match.title)}</strong>
      ${details ? `<small>${escape(details)}</small>` : ''}
      <small>${escape(match.doi)}</small>
    </button></li>`;
  }).join('');
}

function updateDoiAction(field) {
  const action = form.querySelector('[data-doi-label]');
  action.textContent = doiActionLabel(field.value, state.dialog === 'edit');
  action.parentElement.title = field.value.trim() ? '' : 'Search Crossref by title';
}

function showEditor() {
  const collections = collectionTree(state.library.collections);
  const collectionOptions = collections.map(row =>
    `<option value="${escape(row.id)}" ${row.id === (state.dialog === 'collection' ? state.newFolderParent : state.filter) ? 'selected' : ''}>${'  '.repeat(Math.min(row.depth, 7))}${escape(row.name)}</option>`).join('');
  if (state.dialog === 'collection') {
    form.innerHTML = `${modalHeader('New folder')}<div class="reference-fields">
      <label>Name<input name="name" required></label>
      ${collections.length ? `<label>Parent folder<select name="parent"><option value="">Top level</option>${collectionOptions}</select></label>` : ''}
      </div><footer><span></span><button type="submit" class="primary">Create folder</button></footer>`;
    return;
  }
  const item = state.dialog === 'edit' ? state.editDraft.item : null;
  const bibliographic = !item || isBibliographyReference(item);
  const doi = referenceFieldValue(item, 'doi');
  form.innerHTML = `${modalHeader(item ? 'Edit reference' : 'Add reference')}
    <div class="reference-editor-body">
      ${!item ? `<div class="editor-pdf research-toolbar">${button('add-pdf', 'Add PDFs from disk', 'paper', 'secondary')}
      ${button('capture-browser', 'Capture from browser', 'link')}</div>` : ''}
      <div class="reference-fields">
        ${bibliographic ? `<div class="doi-entry"><label>DOI<input name="doi" value="${escape(doi)}" placeholder="DOI or DOI link" autocomplete="off"></label>
          ${button('doi', `<span data-doi-label>${doiActionLabel(doi, !!item)}</span>`, 'search', 'secondary',
            doi.trim() ? '' : 'title="Search Crossref by title"')}</div>
          <p class="doi-status" role="status"></p>` : ''}
        <label>Title<input name="title" required value="${escape(item?.title)}"></label>
        ${bibliographic ? '<ul class="doi-matches" aria-label="Crossref matches"></ul>' : ''}
        <label>Authors<input name="authors" value="${escape(item ? authors(item) : '')}" placeholder="Separate names with semicolons"></label>
        <label>Publication date<input name="year" value="${escape(publicationDate(item))}" placeholder="YYYY or a full date"></label>
        <label>Tags<input name="tags" value="${escape(item?.tags.join('; '))}" placeholder="Separate tags with semicolons"></label>
        ${!item && collections.length ? `<label>Collection<select name="collection"><option value="">Library only</option>${collectionOptions}</select></label>` : ''}
        ${bibliographic ? publicationEditor(item) : ''}
      </div>
      ${item && collections.length ? `<fieldset class="collection-memberships"><legend>Collections</legend>${collections.map(row =>
        `<label><input type="checkbox" name="membership" value="${escape(row.id)}" ${item.collections.includes(row.id) ? 'checked' : ''}>${escape(row.name)}</label>`).join('')}</fieldset>` : ''}
    </div>
    <footer><span></span><button type="submit" class="primary" ${state.busy ? 'disabled' : ''}>${item ? 'Save changes' : 'Add reference'}</button></footer>`;
}

function openFiling(references, mode = 'add') {
  if (!references.length) return;
  const source = state.library.collections.find(row => row.id === state.filter);
  state.filing = { references, source, destination: '', mode: source ? mode : 'add' };
  openDialog('file-selection');
  form.querySelector('select[name="destination"], [data-desktop="collection"]')?.focus();
}

function showCollectionFiling() {
  const draft = state.filing;
  const folders = collectionTree(state.library.collections).filter(row => row.id !== draft.source?.id);
  const moving = draft.mode === 'move';
  const disabled = state.busy ? 'disabled' : '';
  const count = draft.references.length;
  form.innerHTML = `${modalHeader(draft.source ? 'File from ' + escape(draft.source.name) : 'File papers', true)}
    ${quiet(`${count.toLocaleString()} ${count === 1 ? 'paper' : 'papers'} selected`)}
    <div class="reference-fields">
      ${draft.source ? `<label>Action<select name="filing_mode" ${disabled}>
        <option value="add" ${moving ? '' : 'selected'}>Add to folder</option>
        <option value="move" ${moving ? 'selected' : ''}>Move to folder</option>
      </select></label>
      <p class="muted">${moving
        ? `The selected ${count === 1 ? 'paper will leave' : 'papers will leave'} <strong>${escape(draft.source.name)}</strong>.`
        : 'The selected papers keep their current folder memberships.'}</p>` : ''}
      ${folders.length ? `<label>Destination<select name="destination" required ${disabled}>
        <option value="">Choose a folder</option>
        ${folders.map(row => `<option value="${escape(row.id)}" ${draft.destination === row.id ? 'selected' : ''}>${'  '.repeat(Math.min(row.depth, 7))}${escape(row.name)}</option>`).join('')}
      </select></label>` : quiet('Create a destination folder to file these papers.')}
    </div>
    <footer>${button('close', 'Cancel', '', 'secondary', disabled)}
      ${folders.length ? `<button type="submit" class="primary" ${disabled}>
        ${state.busy ? (moving ? 'Moving…' : 'Adding…') : moving ? 'Move papers' : 'Add to folder'}</button>`
        : button('collection', 'New folder', 'plus', 'primary')}</footer>`;
}

function showFolderAction() {
  const { folder, destination } = state.folderAction;
  const disabled = state.busy ? 'disabled' : '';
  const cancel = button('close', 'Cancel', '', 'secondary', disabled);
  const title = escape(folder.name);
  if (state.dialog === 'rename-folder') {
    form.innerHTML = `${modalHeader('Rename folder', true)}<div class="reference-fields"><label>Name<input name="folder_name" required value="${escape(state.folderAction.name ?? folder.name)}" ${disabled}></label></div>
      <footer>${cancel}<button type="submit" class="primary" ${disabled}>Rename folder</button></footer>`;
    return;
  }
  if (state.dialog === 'delete-folder') {
    form.innerHTML = `${modalHeader('Delete folder', true)}
      <p>Delete <strong>${title}</strong>? Its papers, PDFs, notes, and highlights stay in your library. Subfolders move up one level.</p>
      <footer>${cancel}<button type="submit" class="danger-button" ${disabled}>Delete folder</button></footer>`;
    return;
  }
  const byId = new Map(state.library.collections.map(row => [row.id, row]));
  const destinations = collectionTree(state.library.collections).filter(row =>
    !folderPath(row.id, byId).some(ancestor => ancestor.id === folder.id));
  form.innerHTML = `${modalHeader('Move folder', true)}
    <p>Move <strong>${title}</strong> with its subfolders and papers.</p>
    <div class="reference-fields"><label>Destination<select name="folder_destination" ${disabled}>
      <option value="" ${!destination ? 'selected' : ''}>Library root</option>
      ${destinations.map(row => `<option value="${escape(row.id)}" ${row.id === destination ? 'selected' : ''}>
        ${escape(folderPath(row.id, byId).map(ancestor => ancestor.name).join(' / '))}</option>`).join('')}
    </select></label></div>
    <footer>${cancel}<button type="submit" class="primary" ${state.busy || destination === (folder.parent || '') ? 'disabled' : ''}>Move folder</button></footer>`;
}

function showReferenceRemoval() {
  const { references, collection } = state.referenceRemoval;
  const count = references.length;
  const disabled = state.busy ? 'disabled' : '';
  const label = count === 1 ? 'reference' : 'references';
  const action = collection ? 'Remove' : 'Delete';
  form.innerHTML = `${modalHeader(collection ? 'Remove from collection' : 'Delete from library', true)}
    <p>${action} ${count.toLocaleString()} ${label} from <strong>${collection ? escape(collection.name) : 'your library and all folders'}</strong>?</p>
    ${quiet(collection ? 'The references stay in your library with their PDFs, notes, and highlights.' : 'This permanently removes the selected references, their notes, highlights, attachment links, and project evidence. The deletion also syncs to your other devices.')}
    <footer>${button('close', 'Cancel', '', 'secondary', disabled)}
      ${button('confirm-reference-removal', state.busy ? (collection ? 'Removing…' : 'Deleting…') : `${action} ${label}`, '', collection ? 'primary' : 'danger-button', disabled)}</footer>`;
}

function showArxivBatch() {
  const { papers, skipped, next, attached, existing, failures, stopping } = state.arxivBatch;
  const total = papers.length;
  const remaining = total - next;
  const count = value => value.toLocaleString();
  form.innerHTML = `${modalHeader('Download arXiv PDFs', true)}
    ${quiet('Prometheia looks for a matching arXiv version using each paper’s identifier or DOI.')}
    <div class="citation-batch-progress">
      <progress aria-label="arXiv download progress" max="${total}" value="${next}"></progress>
      <p role="status">${count(next)} of ${count(total)} checked · ${count(attached)} attached${existing ? ` · ${count(existing)} already available` : ''}${failures.length ? ` · ${count(failures.length)} unavailable or failed` : ''}</p>
    </div>
    ${skipped ? quiet(`${count(skipped)} selected papers skipped because they already have a PDF, lack an identifier, or are being downloaded.`) : ''}
    ${!state.busy && remaining ? quiet(`${count(remaining)} ${remaining === 1 ? 'paper' : 'papers'} left unchecked.`) : ''}
    ${!state.busy && failures.length ? `<details class="arxiv-batch-failures"><summary>View unavailable PDFs and errors</summary><ul>${failures.map(({ title, message }) => `<li><strong>${escape(title)}</strong><small>${escape(message)}</small></li>`).join('')}</ul></details>` : ''}
    <footer><span></span>${state.busy
      ? button('stop-arxiv-batch', stopping ? 'Stopping…' : 'Stop after current paper', '', 'secondary', stopping ? 'disabled' : '')
      : button('close', 'Done', '', 'primary')}</footer>`;
}

async function downloadArxivBatch(items) {
  const papers = availableArxivCandidates(items);
  if (!papers.length || state.busy) return;
  const batch = state.arxivBatch = {
    papers, skipped: items.length - papers.length, next: 0, attached: 0, existing: 0, failures: [], stopping: false
  };
  for (const paper of papers) arxivDownloads.add(paper.id);
  state.busy = true;
  openDialog('arxiv-batch');
  form.querySelector('[data-desktop="stop-arxiv-batch"]')?.focus();
  try {
    while (batch.next < papers.length && !batch.stopping) {
      const paper = papers[batch.next];
      try {
        const added = await desktop.research({ type: 'downloadArxivPdf', reference: paper.id });
        if (added) batch.attached++;
        else batch.existing++;
      } catch (error) {
        batch.failures.push({ title: paper.title, message: error.message || String(error) });
      }
      batch.next++;
      refreshDialog();
    }
    if (batch.attached || batch.existing) {
      catalogRevision++;
      await refreshLibrary();
    }
  } catch (error) {
    state.dialogError = error.message || String(error);
  } finally {
    for (const paper of papers) arxivDownloads.delete(paper.id);
    if (root.querySelector('.inspector')) updateReferenceInspector();
    paintSelection();
    finishDesktopTask();
    refreshDialog();
    form.querySelector('footer .primary')?.focus();
  }
}

function showCitationBatch() {
  const { dois, withoutDoi, next, updated, unavailable, invalid, error, stopping } = state.citationBatch;
  const total = dois.length;
  const complete = next === total;
  const number = new Intl.NumberFormat();
  form.innerHTML = `${modalHeader('Check citation counts', true)}
    ${quiet(`Prometheia sends only the ${number.format(total)} ${total === 1 ? 'DOI' : 'DOIs'} to Crossref or DataCite. Results are kept in your library for offline use.`)}
    ${withoutDoi ? quiet(`${number.format(withoutDoi)} selected ${withoutDoi === 1 ? 'reference has' : 'references have'} no DOI.`) : ''}
    ${next || state.busy || error ? `<div class="citation-batch-progress">
      <progress aria-label="Citation lookup progress" max="${total}" value="${next}"></progress>
      <p role="status">${number.format(next)} of ${number.format(total)} checked · ${number.format(updated)} updated
        ${unavailable ? ` · ${number.format(unavailable)} unavailable` : ''}
        ${invalid ? ` · ${number.format(invalid)} invalid` : ''}</p>
    </div>` : ''}
    ${error ? `<p class="form-error" role="alert">${escape(error)}</p>` : ''}
    <footer>${state.busy
      ? '<span></span>' + button('stop-citation-batch', stopping ? 'Stopping…' : 'Stop after this batch', '', 'secondary', stopping ? 'disabled' : '')
      : complete ? '<span></span>' + button('close', 'Done', '', 'primary')
        : button('close', 'Close', '', 'secondary') + button('run-citation-batch',
          error ? 'Retry' : next ? 'Check remaining' : 'Check counts', '', 'primary')}</footer>`;
}

async function runCitationBatch() {
  const batch = state.citationBatch;
  batch.error = '';
  batch.stopping = false;
  state.busy = true;
  refreshDialog();
  form.querySelector('[data-desktop="stop-citation-batch"]')?.focus();
  try {
    while (batch.next < batch.dois.length && !batch.stopping) {
      const inputs = batch.dois.slice(batch.next, batch.next + 20);
      const report = await desktop.citationBatchMetrics(inputs);
      batch.next += inputs.length;
      batch.updated += report.updated;
      batch.unavailable += report.unavailable;
      batch.invalid += report.invalid;
      refreshDialog();
    }
  } catch (error) {
    batch.error = typeof error === 'string' ? error : 'Could not check the remaining citation counts.';
  } finally {
    finishDesktopTask();
    refreshDialog();
    form.querySelector('footer .primary')?.focus();
    void hydrateCitationMetrics();
  }
}

function openLocalPdfImport(paths) {
  const collection = state.library.collections.find(row => row.id === state.filter)?.id || '';
  state.localImport = { paths: [...new Set(paths)], collection, report: null };
  openDialog('local-pdfs');
}

async function pickLocalPdfs() {
  const draft = state.localImport;
  const files = await desktop.selectLocalPdfs();
  if (!files?.length || !dialog.open || draft !== state.localImport || state.dialog !== 'local-pdfs') return;
  draft.paths = [...new Set(Array.isArray(files) ? files : [files])];
  state.dialogError = '';
  refreshDialog();
  form.querySelector('button[type="submit"]')?.focus();
}

async function previewBibliography(file) {
  if (!file || state.busy || !dialog.open || state.dialog !== 'bibliography-import') return;
  const draft = state.bibliographyImportDraft;
  state.busy = true;
  state.dialogError = '';
  Object.assign(draft, { filename: file.name, references: [], skipped: 0, preview: null });
  refreshDialog();
  try {
    if (file.size > 8 * 1024 * 1024) throw new Error('Choose a bibliography smaller than 8 MB.');
    const ris = /\.(ris|txt)$/i.test(file.name);
    if (!ris && !/\.bib$/i.test(file.name)) throw new Error('Choose a BibTeX (.bib) or RIS (.ris or .txt) file.');
    let result;
    try {
      const bytes = await file.arrayBuffer();
      if (ris) {
        const { parseRisFile } = await import('./ris-import.js');
        result = parseRisFile(bytes);
      } else {
        const { parseBibtex } = await import('./bibtex-import.js');
        const source = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
        result = parseBibtex(source);
      }
    } catch (error) {
      if (ris) throw new Error('Couldn’t read this RIS file. Save it as UTF-8 or Unicode with a byte-order mark.');
      const detail = error.message?.split('\n')[0] || '';
      throw new Error(`Couldn’t read this .bib file. Use valid BibTeX saved as UTF-8. ${detail}`);
    }
    if (!result.references.length) {
      throw new Error(ris
        ? 'No titled RIS references were found. Choose a RIS export from your publisher or reference manager.'
        : 'The file has no references with a title.');
    }
    Object.assign(draft, result);
    draft.preview = await desktop.importBibliography(draft.references, null, true);
  } catch (error) {
    state.dialogError = error.message || String(error);
  } finally {
    finishDesktopTask();
    refreshDialog();
    form.querySelector(draft.preview ? 'select[name="bibliography_import_collection"]' : '[data-desktop="choose-bibliography"]')?.focus();
  }
}

async function exploreRelated(id, history = [], mode = 'related', focusMode = false, view = 'map') {
  const item = state.library.references.find(row => row.id === id);
  const draft = { id, title: item?.title || 'this paper', doi: item?.fields.DOI?.trim(),
    history, mode, view, graph: null, group: '', error: '', existing: new Map() };
  state.related = draft;
  openDialog('related');
  const modeSelector = '[data-desktop="related-mode"][aria-pressed="true"]';
  if (focusMode) form.querySelector(modeSelector)?.focus();
  try {
    if (mode === 'cited') {
      if (draft.doi) {
        draft.citing = await desktop.citingWorks(draft.doi);
        const found = new Set(draft.citing?.results.map(work => work.doi).filter(Boolean));
        if (found.size) {
          for (const reference of state.library.references) {
            const key = doiKey(reference.fields.DOI);
            if (found.delete(key)) draft.existing.set(key, reference.id);
          }
        }
      }
    } else {
      draft.graph = await desktop.relatedPapers(id, mode === 'related' ? null : mode);
    }
  } catch (error) {
    draft.error = error.message || String(error);
  }
  if (state.related !== draft || !dialog.open || state.dialog !== 'related') return;
  refreshDialog();
  const focus = draft.error ? '[data-desktop="related-retry"]' :
    focusMode ? modeSelector :
    draft.history.length ? '[data-desktop="related-back"]' :
    draft.graph?.groups.length ? '#related-group' : modeSelector;
  form.querySelector(focus)?.focus();
}

function openRelatedReference(id) {
  if (!state.library.references.some(row => row.id === id)) {
    reportError('This reference is no longer in the library.');
    return;
  }
  dialog.close();
  if (state.reader) state.reader.navigation++;
  rememberScroll(state.reader);
  state.reader = null;
  saveReaderSession();
  selectFilter('library', id);
  root.querySelector('.paper-row[data-active-row]')?.scrollIntoView({ block: 'nearest' });
}

function groupDraft(collection, kind = 'topic', query = '') {
  return { collection: collection?.id ?? null, collectionName: collection?.name || 'your library',
    kind, view: 'map', query, groups: [], loading: true, showAll: true, listPage: 0 };
}

function browseGroups() {
  const collection = state.library.collections.find(row => row.id === state.filter);
  state.groupDraft = groupDraft(collection, state.group?.kind);
  selectFilter('research-map');
  root.querySelector('#research-group-query')?.focus();
}

function mapPaperTitles(draft) {
  draft.paperTitles = new Map(state.library.references.map(item => [item.id, item.title]));
}

function groupsSurface(draft) {
  if (!state.reader && state.filter === 'research-map' && state.groupDraft === draft) return root;
}

function paintGroups(draft) {
  const results = groupsSurface(draft)?.querySelector('.research-group-results');
  if (!results) return;
  results.setAttribute('aria-busy', draft.loading || draft.opening);
  results.innerHTML = researchGroupResults(draft);
  mountGroupMap(results, draft, showMapContext);
}

async function loadStatsTopics() {
  const collection = state.statsScope ?? null;
  const request = state.statsTopics = { loading: true };
  render();
  try {
    request.groups = await desktop.researchGroups('topic', null, collection);
  } catch (error) {
    request.error = error.message || String(error);
  }
  request.loading = false;
  if (state.statsTopics === request && state.filter === 'library-stats' && !state.reader) render();
}

function loadGroups(draft, delay = 0) {
  clearTimeout(draft.timer);
  const request = draft.request = Symbol();
  draft.error = '';
  draft.loading = true;
  draft.opening = false;
  draft.selectedGroup = undefined;
  draft.camera = undefined;
  draft.listPage = 0;
  paintGroups(draft);
  draft.timer = setTimeout(async () => {
    if (!groupsSurface(draft)) return;
    try {
      let groups;
      if (draft.kind === 'paper') {
        const scope = draft.collection;
        let map = draft.citationMap;
        if (!map || map.scope !== scope) {
          const result = await desktop.citationMap(scope);
          if (draft.request !== request) return;
          map = draft.citationMap = { ...result, scope };
        }
        groups = citationMapGroups(map, draft.query, draft.showAll);
      } else {
        groups = await desktop.researchGroups(draft.kind, draft.query.trim() || null, draft.collection, draft.showAll);
      }
      if (draft.request === request) {
        draft.groups = groups;
        if (draft.paperTitles && draft.query.trim()) {
          const label = draft.query.trim().toLowerCase();
          draft.selectedGroup = groups.find(group => group.label.toLowerCase() === label)?.key;
        }
      }
    } catch (error) {
      if (draft.request === request) draft.error = error.message || String(error);
    }
    if (draft.request !== request) return;
    draft.loading = false;
    paintGroups(draft);
  }, delay);
}

async function openResearchGroup(key) {
  const draft = state.groupDraft;
  const group = draft.groups.find(row => row.key === key);
  if (!group || draft.loading || draft.opening) return;
  const request = draft.request;
  const scope = { kind: draft.kind, key, label: group.label, collection: draft.collection };
  draft.selectedGroup = key;
  draft.opening = true;
  paintGroups(draft);
  try {
    const ids = await desktop.researchGroupPapers(scope);
    if (!groupsSurface(draft) || draft.request !== request) return;
    draft.opening = false;
    state.filter = draft.collection ?? 'library';
    state.group = { ...scope, ids: new Set(ids) };
    resetSelection();
    state.query = '';
    state.selected = visibleReferences()[0]?.id;
    window.scrollTo(0, 0);
    render('.page-title h1');
  } catch (error) {
    if (draft.request !== request) return;
    draft.error = error.message || String(error);
    draft.opening = false;
    paintGroups(draft);
    groupsSurface(draft)?.querySelector('[data-desktop="group-retry"]')?.focus();
  }
}

function renderAgentSettings() {
  const agent = state.agent;
  form.innerHTML = agentForm(modalHeader('Agent access', true), agent.draft,
    collectionTree(state.library.collections), agent.setup, agent.client);
}

function updateAgentSummary() {
  const { setup, draft } = state.agent;
  form.querySelector('#agent-scope-summary').textContent = agentAccessSummary(draft, state.library.collections.length);
  form.querySelector('#agent-saved-status').textContent = agentSavedStatus(setup.access, draft);
}

async function openAgentSettings() {
  const setup = await desktop.agentSetup();
  state.agent = {
    setup, client: 'codex',
    draft: {
      enabled: setup.access.enabled,
      allowNoteCreation: setup.access.allowNoteCreation ?? false,
      allowProjectProposals: setup.access.allowProjectProposals ?? false,
      collectionIds: new Set(setup.access.configured
        ? setup.access.collectionIds
        : state.library.collections.map(collection => collection.id)),
    },
  };
  openDialog('agent');
}

function draftSync(status) {
  return {
    kind: status.target?.kind === 'cloud' ? status.target.provider : status.target?.kind || 'folder',
    path: status.target?.path || '',
    remote: status.target?.remote || '',
    directory: status.target?.directory || '',
    automatic: status.automatic,
    remotes: [],
    remoteError: '',
    webdav: { url: '', username: '', vendor: 'other' },
    googleId: '',
    reconnect: false,
    connecting: false,
    question: null,
  };
}

async function listRemotes(draft) {
  try {
    draft.remotes = await desktop.rcloneRemotes();
    draft.remoteError = '';
  } catch (error) {
    draft.remoteError = error.message || String(error);
  }
  if (state.syncDraft !== draft || state.dialog !== 'sync' || draft.kind !== 'rclone' || !dialog.open) return;
  const list = form.querySelector('#rclone-remotes');
  list.replaceChildren(...draft.remotes.map(name => new Option(name, name)));
  const hint = form.querySelector('#rclone-remote-error');
  hint.textContent = draft.remoteError;
  hint.hidden = !draft.remoteError;
}

function setSyncStatus(status) {
  state.syncStatus = status;
  const settings = root.querySelector('[data-desktop="workspace-settings"]');
  if (!settings) return;
  const attention = Boolean(status?.issue);
  settings.title = attention ? 'Settings · Sync needs attention' : 'Settings';
  settings.querySelector('.sync-attention-dot').hidden = !attention;
  if (attention) settings.setAttribute('aria-description', 'Sync needs attention');
  else settings.removeAttribute('aria-description');
}

async function openSyncSettings() {
  const [status, hasGoogleClient] = await Promise.all([desktop.syncStatus(), desktop.hasGoogleClient()]);
  setSyncStatus(status);
  state.hasGoogleClient = hasGoogleClient;
  state.syncDraft = draftSync(state.syncStatus);
  openDialog('sync');
  if (state.syncDraft.kind === 'rclone') await listRemotes(state.syncDraft);
}

async function syncLibrary(manual, choices = null) {
  if (state.syncing || state.busy || (!manual && (dialog.open || ['conflicts', 'remoteHistory'].includes(state.syncStatus?.issue?.type)))) return;
  state.syncing = true;
  if (manual) {
    state.busy = true;
    state.dialogError = '';
    refreshDialog();
  }
  try {
    const report = await desktop.syncNow(choices);
    setSyncStatus(await desktop.syncStatus());
    if (report.updatedLibrary) await refreshLibrary();
    if (choices && dialog.open) openDialog('sync');
    if (manual || report.updatedLibrary) notice('Library synced.');
  } catch (error) {
    const status = await desktop.syncStatus().catch(() => state.syncStatus);
    setSyncStatus(status);
    if (manual && !['conflicts', 'remoteHistory'].includes(status?.issue?.type)) reportError(error);
    if (choices && status?.issue?.type === 'conflicts') {
      state.dialogError = 'The current versions still need review. Check the values shown below.';
    }
  } finally {
    state.syncing = false;
    if (manual) {
      finishDesktopTask();
      refreshDialog();
    } else if (dialog.open && state.dialog === 'settings') {
      refreshDialog();
    } else if (dialog.open && state.dialog === 'sync' && !state.syncDraft.reconnect && !state.syncDraft.connecting
      && state.syncDraft.kind === (state.syncStatus.target?.provider || state.syncStatus.target?.kind)) {
      refreshDialog();
    }
  }
}

async function connectCloudSettings(draft, fields) {
  const question = draft.question;
  draft.connecting = true;
  refreshDialog();
  form.querySelector('[data-desktop="cancel-cloud"]').focus();
  try {
    const result = await (question
      ? desktop.answerCloud(fields.cloud_answer)
      : desktop.connectCloud({
        provider: draft.kind, directory: draft.kind === 'drive' && state.hasGoogleClient ? '' : draft.directory.trim(),
        automatic: draft.automatic,
        webdav: draft.kind === 'webdav' ? { ...draft.webdav, password: fields.webdav_password } : null,
        google: draft.kind === 'drive' && !state.hasGoogleClient
          ? { clientId: draft.googleId.trim(), clientSecret: fields.google_secret.trim() } : null,
      }));
    draft.question = result.step === 'question' ? result.question : null;
    if (result.step === 'connected') {
      setSyncStatus(result.status);
      state.syncDraft = draftSync(state.syncStatus);
      notice('Sync connection saved.');
    }
  } catch (error) {
    await desktop.cancelCloud().catch(() => {});
    draft.question = null;
    throw error;
  } finally {
    draft.connecting = false;
    finishDesktopTask();
    refreshDialog();
    form.querySelector('[name="cloud_answer"], #sync-kind')?.focus();
  }
}

async function cancelCloudSettings() {
  const draft = state.syncDraft;
  if (!draft.connecting && !draft.question) return;
  await desktop.cancelCloud();
  draft.question = null;
  if (!draft.connecting) {
    refreshDialog();
    form.querySelector('#sync-kind')?.focus();
  }
}

async function saveSyncSettings(fields) {
  const draft = state.syncDraft;
  const current = state.syncStatus.target;
  const directory = draft.directory.trim();
  if (isCloudProvider(draft.kind) && (draft.reconnect || current?.provider !== draft.kind || draft.question)) {
    await connectCloudSettings(draft, fields);
    return;
  }
  if (draft.kind === 'folder' && !draft.path) throw new Error('Choose a synced folder first.');
  let target;
  if (draft.kind === 'folder') target = { kind: 'folder', path: draft.path };
  else if (draft.kind === 'rclone') target = { kind: 'rclone', remote: draft.remote.trim(), directory };
  else target = { ...current, directory };
  setSyncStatus(await desktop.saveSync(target, draft.automatic));
  state.syncDraft = { ...draftSync(state.syncStatus), remotes: draft.remotes, remoteError: draft.remoteError };
  notice('Sync connection saved.');
}

function refreshDialog() {
  const bookmark = dialog.open ? rememberFocus(form) : null;
  renderDialog();
  restoreFocus(form, bookmark, () => form.querySelector('#import-heading'));
}

function renderDialog() {
  if (researchDialogs.has(state.dialog)) researchFlow.show();
  else if (state.dialog === 'settings') {
    const options = [
      ['sync-settings', 'Sync &amp; backup', state.syncStatus?.issue ? 'Sync needs attention' : 'Connect storage or make a local backup.', 'cloud'],
      ['agent-settings', 'Agent access', 'Choose what local MCP clients can access.', 'link'],
      ['bibliography-settings', 'Linked BibTeX', 'Keep bibliography files up to date.', 'cite'],
    ];
    form.innerHTML = `${modalHeader('Settings', true)}
      <label class="workspace-appearance">
        <strong>Appearance</strong>
        <select name="appearance">${appearanceOptions.map(([value, name]) =>
          `<option value="${value}" ${value === appearance ? 'selected' : ''}>${name}</option>`).join('')}</select>
      </label>
      <div class="workspace-settings-options">${options.map(([action, name, description, glyph]) =>
      button(action, `<span><strong>${name}</strong><small>${description}</small></span>${icon('right', 16)}`,
        glyph, 'workspace-settings-option', `aria-label="${name}"`)).join('')}</div>
      <div class="workspace-settings-citations">
        ${settingsSwitch('citation_auto', 'Automatic citation counts',
          'Check Crossref, DataCite, or OpenAlex for missing or outdated counts as you view papers.',
          automaticCitationsEnabled())}
      </div>`;
  }
  else if (state.dialog === 'keyboard-shortcuts') {
    form.innerHTML = `${modalHeader('Keyboard shortcuts', true)}${keyboardShortcuts()}`;
  }
  else if (state.dialog === 'agent') renderAgentSettings();
  else if (state.dialog === 'related') {
    form.innerHTML = paperGraphForm(modalHeader('Related papers', true), state.related);
    mountPaperMap(form, state.related);
  }
  else if (state.dialog === 'local-pdfs') {
    form.innerHTML = localPdfForm(modalHeader(state.localImport.report ? 'PDF import results' : 'Add PDFs', true),
      state.localImport, collectionTree(state.library.collections), state.busy);
  }
  else if (state.dialog === 'sync') form.innerHTML = syncForm(modalHeader('Library sync', true),
    state.syncDraft, state.syncStatus, state.busy || state.syncing, state.hasGoogleClient);
  else if (state.dialog === 'sync-review') form.innerHTML = syncConflictForm(modalHeader('Review sync conflicts', true),
    state.syncStatus.issue?.fields || [], state.syncChoices, state.busy);
  else if (state.dialog === 'backup') {
    const title = state.backupMode.startsWith('restored') ? 'Library restored' :
      state.backupReport ? state.backupMode === 'create' ? 'Backup saved' : 'Backup verified' : 'Backup &amp; restore';
    form.innerHTML = backupForm(modalHeader(title, true), state.backupReport, state.busy, state.backupMode, state.canRestoreBackup);
  }
  else if (['move-folder', 'rename-folder', 'delete-folder'].includes(state.dialog)) showFolderAction();
  else if (state.dialog === 'file-selection') showCollectionFiling();
  else if (state.dialog === 'paper-removal') showReferenceRemoval();
  else if (state.dialog === 'citation-batch') showCitationBatch();
  else if (state.dialog === 'arxiv-batch') showArxivBatch();
  else if (state.dialog === 'import-source') showImportSource();
  else if (state.dialog === 'import') showImport();
  else if (state.dialog === 'bibliography-import') form.innerHTML = bibliographyImportForm(
    modalHeader(state.bibliographyImportDraft.report ? 'Import complete' : 'Import bibliography', true),
    state.bibliographyImportDraft, collectionTree(state.library.collections), state.busy);
  else if (state.dialog === 'import-result') showImportResult();
  else if (state.dialog === 'bibliography') showBibliography();
  else if (state.dialog === 'export') showBibliographyExport();
  else if (state.dialog === 'citation') showCitation();
  else if (state.dialog === 'note' || state.dialog === 'highlight') showReadingEditor();
  else if (state.dialog) showEditor();
}
function openDialog(kind) {
  if (!dialog.open) dialogOpener = rememberFocus(root);
  state.dialog = kind;
  state.dialogError = '';
  refreshDialog();
  if (!dialog.open) dialog.showModal();
}
function importPaths(locations = state.pdfLocations) {
  return Object.fromEntries([...locations].map(([id, file]) => [id, file.path]));
}
async function inspectImport(locations = state.pdfLocations, linkedBase = state.linkedBase,
  previousLinkedBase = state.previousLinkedBase) {
  state.busy = true;
  state.dialogError = '';
  refreshDialog();
  try {
    state.report = await desktop.inspectZotero(state.source, linkedBase, importPaths(locations), previousLinkedBase || null);
    state.linkedBase = linkedBase;
    state.previousLinkedBase = previousLinkedBase;
    state.pdfLocations = locations;
  } finally {
    finishDesktopTask();
    refreshDialog();
  }
}

async function refreshLibrary() {
  const group = state.group;
  const revision = catalogRevision;
  const [snapshot, research] = await Promise.all([desktop.snapshot(), desktop.research({ type: 'load' })]);
  if (group && state.group === group) {
    try {
      const ids = await desktop.researchGroupPapers(group);
      if (state.group === group) group.ids = new Set(ids);
    } catch {
      if (state.group === group) {
        state.group = null;
        notice('Could not refresh the group. Showing the full view.');
      }
    }
  }
  if (revision !== catalogRevision) return refreshLibrary();
  if (state.library.collections.some(row => row.id === state.filter) &&
      !snapshot.collections.some(row => row.id === state.filter)) {
    expandedCollections.delete(state.filter);
    state.filter = 'library';
    state.group = null;
    state.query = '';
    resetSelection();
  }
  state.rawReferences = snapshot.references;
  state.research = research;
  state.library = { ...snapshot, references: mergeLibrary(snapshot.references, research.merged) };
  noteBodyRequest = undefined;
  const restoreActive = state.ready ? null : restoreReaderSession();
  if (state.tabs.length) {
    const byAttachment = new Map(state.library.references.flatMap(item => item.attachments.map(file => [file.id, { item, file }])));
    state.tabs = state.tabs.filter(tab => {
      const match = byAttachment.get(tab.file.id);
      if (!match) {
        if (state.reader === tab) state.reader = null;
        releaseReaderDocument(tab);
        return false;
      }
      tab.item = match.item;
      tab.file = match.file;
      return true;
    });
    saveReaderSession();
  }
  state.ready = true;
  state.error = '';
  renderUpdatedLibrary();
  if (state.groupDraft) {
    const draft = state.groupDraft;
    const scope = state.library.collections.find(row => row.id === draft.collection);
    draft.collection = scope?.id ?? null;
    draft.collectionName = scope?.name || 'your library';
    draft.citationMap = undefined;
    mapPaperTitles(draft);
    if (groupsSurface(draft)) loadGroups(draft);
    else draft.loading = true;
  }
  if (state.filter === 'library-stats') {
    if (!state.library.collections.some(row => row.id === state.statsScope)) state.statsScope = null;
    void loadStatsTopics();
  }
  return restoreActive;
}

function renderUpdatedLibrary() {
  const items = visibleReferences();
  if (!items.some(item => item.id === state.selected)) state.selected = items[0]?.id;
  render();
  void bibliography.refresh();
  researchFlow.afterRefresh();
}

async function applyReferenceEdit(id, catalog, saved) {
  catalogRevision++;
  const raw = catalog.find(item => item.id === id);
  const reference = state.library.references.find(item => item.id === id);
  if (!saved || !reference || raw !== reference || state.rawReferences !== catalog || state.group
    || saved.collections.some(id => !state.library.collections.some(collection => collection.id === id))) {
    await refreshLibrary();
    return;
  }
  const orderChanged = reference.title !== saved.title || reference.fields.date !== saved.fields.date;
  Object.assign(reference, saved);
  referenceView.invalidateReference(id, orderChanged);
  renderUpdatedLibrary();
}

async function toggleStar(item) {
  if (!item || starWrites.has(item.id)) return;
  starWrites.add(item.id);
  const starred = !item.starred;
  try {
    const { keeper, updatedReferenceIds } = await desktop.setStar(item.id, starred);
    catalogRevision++;
    const reference = state.library.references.find(row => row.id === keeper);
    if (!reference || keeper !== item.id || updatedReferenceIds.some(id =>
      id !== keeper && state.research.merged[id] !== keeper)) {
      await refreshLibrary();
      return;
    }
    const changed = new Set(updatedReferenceIds);
    for (const raw of state.rawReferences) {
      if (changed.has(raw.id)) raw.starred = starred;
    }
    reference.starred = starred;
    if (state.reader) return;
    if (state.filter === 'starred') {
      const visible = visibleReferences();
      const removed = !visible.some(row => row.id === state.selected);
      if (removed) state.selected = visible[0]?.id;
      render(removed ? (visible.length ? '.paper-row[data-active-row]' : '#desktop-query') : undefined);
    } else if (state.selected === keeper) {
      const control = root.querySelector('[data-desktop="star"]');
      control?.classList.toggle('starred', starred);
      control?.setAttribute('aria-pressed', String(starred));
    }
  } finally {
    starWrites.delete(item.id);
  }
}

function notice(message) {
  toast.textContent = message;
  toast.hidden = false;
  clearTimeout(notice.timer);
  notice.timer = setTimeout(() => { toast.hidden = true; }, 3500);
}
function reportError(error) {
  const message = error.message || String(error);
  if (dialog.open) {
    state.dialogError = message;
    if (state.dialog === 'import') {
      refreshDialog();
      if (state.linkedBaseDraft.trim() !== state.previousLinkedBase) form.elements.previous_linked_base?.focus();
    } else {
      form.querySelector('.form-error')?.remove();
      const alert = document.createElement('p');
      alert.setAttribute('role', 'alert');
      alert.className = 'form-error';
      alert.textContent = message;
      form.querySelector('h1').after(alert);
      if (state.dialog === 'edit' && message === 'This DOI already belongs to another reference.') {
        const doi = form.elements.namedItem('doi');
        alert.id = 'edit-doi-error';
        doi.setAttribute('aria-invalid', 'true');
        doi.setAttribute('aria-describedby', alert.id);
        doi.focus();
      }
    }
  } else notice(message);
}
function selectFilter(filter, referenceId) {
  researchFlow.cancelPdfSearch();
  state.searchOrigin = null;
  inspectorOpen = false;
  const fromShortcut = document.activeElement?.matches('.library-filter');
  if (filter.startsWith('search:')) savedSearchesOpen = true;
  const parents = new Map(state.library.collections.map(item => [item.id, item.parent]));
  const seen = new Set([filter]);
  for (let parent = parents.get(filter); parent && !seen.has(parent); parent = parents.get(parent)) {
    expandedCollections.add(parent);
    seen.add(parent);
  }
  state.filter = filter;
  state.group = null;
  resetSelection();
  const saved = currentSearch();
  state.query = saved?.query || '';
  state.pdfSearch.collection = saved?.collection ?? null;
  state.pdfSearch.matchMode = saved?.matchMode ?? 'all';
  if (filter === 'research-map') {
    state.groupDraft ??= groupDraft();
    mapPaperTitles(state.groupDraft);
    if (state.groupDraft.kind === 'paper') {
      state.groupDraft.citationMap = undefined;
      state.groupDraft.loading = true;
    }
  }
  state.selected = referenceId || visibleReferences()[0]?.id;
  if (filter === 'research-map' || filter === 'library-stats') window.scrollTo(0, 0);
  render(referenceId ? '.paper-row[data-active-row], .inspector h2' : undefined);
  if (pdfMode()) {
    void researchFlow.indexAll();
    void researchFlow.queuePdfSearch(true);
  }
  else if (unifiedSearch()) queueUnifiedSearch();
  if (filter === 'projects') {
    researchFlow.loadProject().catch(reportError);
    refreshAgentProposalCount().catch(reportError);
  }
  if (filter === 'library-stats') void loadStatsTopics();
  if (filter === 'research-map' && (state.groupDraft.loading || !state.groupDraft.groups.length)) loadGroups(state.groupDraft);
  if (!referenceId) {
    const active = [...root.querySelectorAll(fromShortcut ? '.library-filter' : '.nav-link, .library-filter')]
      .find(item => item.dataset.value === filter && item.getClientRects().length);
    if (active) active.focus({ preventScroll: true });
    else if (filter === 'duplicates' || filter === 'missing-pdfs') root.querySelector('.workspace-content h1')?.focus();
  }
}
function openReferenceEdit(item) {
  if (!item) return;
  state.doiDraft = null;
  state.editDraft = { item };
  openDialog('edit');
  state.editDraft.initial = new FormData(form);
}

function openFolderAction(folder, action) {
  state.folderAction = { folder, destination: folder.parent || '', name: folder.name };
  openDialog(action);
  form.querySelector(action === 'delete-folder' ? 'footer [data-desktop="close"]' : action === 'rename-folder' ? 'input[name="folder_name"]' : 'select')?.focus();
}

function exportFolder(folder) {
  openBibliographyExport(state.library.references.filter(item => item.collections.includes(folder.id)), folder.name);
}

function openPaperRemoval(references, collection = null) {
  state.referenceRemoval = { references, collection };
  openDialog('paper-removal');
  form.querySelector('footer [data-desktop="close"]')?.focus();
}

function openSelectionCitations() {
  const dois = new Map();
  let withoutDoi = 0;
  for (const item of visibleReferences()) {
    if (!state.selection?.has(item.id)) continue;
    const doi = item.fields.DOI?.trim();
    if (doi) dois.set(doiKey(doi), doi);
    else withoutDoi++;
  }
  if (!dois.size) return;
  state.citationBatch = { dois: [...dois.values()], withoutDoi, next: 0, updated: 0,
    unavailable: 0, invalid: 0, error: '', stopping: false };
  openDialog('citation-batch');
  form.querySelector('footer [data-desktop="close"]')?.focus();
}

function selectionActionsMarkup() {
  const selected = visibleReferences().filter(item => state.selection?.has(item.id));
  const controls = [
    ['file-selection', 'File papers', 'folder'],
    ...(state.library.collections.some(folder => folder.id === state.filter) ? [
      ['move-selection', 'Move papers', 'folder'], ['remove-collection-selection', 'Remove from folder', 'folder']
    ] : []),
    ['export-bibliography', 'Export selection', 'import', !selected.some(isBibliographyReference)],
    ['citation-batch', 'Check citations', 'cite', !selected.some(item => item.fields.DOI?.trim())],
    ['download-arxiv-selection', 'Download arXiv PDFs', 'import', !availableArxivCandidates(selected).length],
    ['select-all-papers', 'Select all results', 'check'],
    ['clear-selection', 'Clear selection', 'close'],
    ['delete-selection', 'Delete from library', 'trash']
  ];
  return controls.map(([command, label, symbol, disabled]) => button(command, label, symbol,
    `nav-link${command === 'delete-selection' ? ' danger-button' : ''}`,
    disabled || (!selected.length && !['select-all-papers', 'clear-selection'].includes(command)) ? 'disabled' : '')).join('');
}

function showPaperContext(event, item, opener) {
  if (state.selection?.has(item.id)) {
    const selected = visibleReferences().filter(row => state.selection.has(row.id));
    const ids = selected.map(row => row.id);
    const folder = state.library.collections.find(row => row.id === state.filter && selected.every(item => item.collections.includes(row.id)));
    contextual.open(event, `${ids.length} ${ids.length === 1 ? 'paper' : 'papers'} selected`, [
      { label: 'File papers', icon: 'folder', run: () => openFiling(ids) },
      ...(folder ? [
        { label: 'Move papers', icon: 'folder', run: () => openFiling(ids, 'move') },
        { label: 'Remove from folder', icon: 'folder', run: () => openPaperRemoval(ids, folder) },
      ] : []),
      { label: 'Export selection', icon: 'import', disabled: !selected.some(isBibliographyReference), run: () => openBibliographyExport(selected, 'Selected references') },
      { label: 'Check citations', icon: 'cite', disabled: !selected.some(item => item.fields.DOI?.trim()), run: openSelectionCitations },
      { label: 'Download arXiv PDFs', icon: 'import', disabled: !availableArxivCandidates(selected).length, run: () => downloadArxivBatch(selected) },
      null,
      { label: 'Select all results', icon: 'check', run: selectAllPapers },
      { label: 'Clear selection', icon: 'close', run: () => { resetSelection(); render('.paper-row[data-active-row]'); } },
      { label: 'Delete from library', icon: 'trash', danger: true, run: () => openPaperRemoval(ids) },
    ], opener);
    return;
  }
  const folder = state.library.collections.find(row => row.id === state.filter && item.collections.includes(row.id));
  contextual.open(event, 'Paper actions', [
    { label: 'Read paper', icon: 'paper', run: () => openReferencePdf(item.id), disabled: !preferredPdf(item) },
    ...(canRecoverArxiv(item) ? [{ label: arxivDownloadLabel(item), icon: 'import', disabled: arxivDownloads.has(item.id), run: () => downloadArxiv(item.id) }] : []),
    { label: 'Cite', icon: 'cite', run: () => openCitation(item), disabled: !isBibliographyReference(item) },
    { label: 'Edit reference', icon: 'edit', run: () => openReferenceEdit(item) },
    { label: 'Related papers', icon: 'graph', run: () => exploreRelated(item.id) },
    { label: item.starred ? 'Unstar paper' : 'Star paper', icon: 'star', run: () => toggleStar(item) },
    null,
    { label: 'File paper', icon: 'folder', run: () => openFiling([item.id]) },
    ...(folder ? [{ label: 'Move paper', icon: 'folder', run: () => openFiling([item.id], 'move') }] : []),
    ...(folder ? [{ label: 'Remove from folder', icon: 'folder', run: () => openPaperRemoval([item.id], folder) }] : []),
    { label: 'Select all results', icon: 'check', run: selectAllPapers },
    { label: 'Delete from library', icon: 'trash', danger: true, run: () => openPaperRemoval([item.id]) },
  ], opener);
}

function showFolderContext(event, folder, opener) {
  contextual.open(event, 'Folder actions', [
    { label: 'New subfolder', icon: 'plus', run: () => { state.newFolderParent = folder.id; openDialog('collection'); } },
    { label: 'Rename folder', icon: 'edit', run: () => openFolderAction(folder, 'rename-folder') },
    { label: 'Move folder', icon: 'folder', run: () => openFolderAction(folder, 'move-folder') },
    { label: 'Export references', icon: 'import', run: () => exportFolder(folder), disabled: !state.library.references.some(item => item.collections.includes(folder.id) && isBibliographyReference(item)) },
    null,
    { label: 'Delete folder', icon: 'trash', danger: true, run: () => openFolderAction(folder, 'delete-folder') },
  ], opener);
}

function showReaderContext(event, opener) {
  const reader = state.reader;
  const selection = selectionForReader();
  if (!reader?.pdf) return;
  const copy = async cited => {
    const item = reader.item;
    const key = isBibliographyReference(item) ? bibliography.reserveKeys()[item.id] || citationKey(item) : null;
    await desktop.copyResearch(cited ? formatSearchPassage({ attachment: reader.file.id, page: selection.pageIndex + 1, excerpt: selection.text, rects: selection.rects }, item, key) : selection.text);
    notice(cited ? 'Passage and source copied.' : 'Text copied.');
  };
  contextual.open(event, 'PDF actions', [
    { label: 'Copy text', icon: 'copy', disabled: !selection, run: () => copy(false) },
    { label: 'Copy with citation', icon: 'cite', disabled: !selection, run: () => copy(true) },
    { label: 'Highlight', icon: 'highlight', disabled: !selection, run: () => editReadingItem('highlight', null, selection) },
    { label: 'Add note', icon: 'edit', run: () => editReadingItem('note', null, selection) },
  ], opener);
}

function showMapContext(event, group, select, opener) {
  if (state.busy || dialog.open || !group) return;
  const item = group.isPaper && state.library.references.find(row => row.id === group.key);
  const connections = () => {
    select();
    const details = root.querySelector('.paper-map-details .map-selection-more');
    if (details) details.open = true;
  };
  contextual.open(event, group.isPaper ? 'Paper map actions' : 'Group actions', [
    ...(item ? [
      { label: 'Open PDF', icon: 'paper', disabled: !preferredPdf(item), run: () => openReferencePdf(item.id) },
      { label: 'View paper details', icon: 'info', run: () => selectFilter(state.groupDraft.collection || 'library', item.id) },
    ] : [{ label: 'View papers', icon: 'paper', run: () => openResearchGroup(group.key) }]),
    { label: 'Explore connections', icon: 'graph', run: connections },
  ], opener);
}

const editableTarget = target => target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"])');
document.addEventListener('contextmenu', event => {
  if (editableTarget(event.target)) return;
  event.preventDefault();
  if (dialog.open || state.busy || !root.contains(event.target)) return;
  const folderLink = event.target.closest('.collection-row [data-desktop="filter"], .folder-child, .folder-path-link');
  const folder = state.library.collections.find(row => row.id === (folderLink?.dataset.value || (event.target.closest('.folder-browser') ? state.filter : null)));
  if (folder) { showFolderContext(event, folder, folderLink || root.querySelector('.folder-browser h1')); return; }
  const row = event.target.closest('.paper-row[data-value]');
  const item = row ? state.library.references.find(item => item.id === row.dataset.value) :
    event.target.closest('#reference-details') ? current() : null;
  if (item) {
    if (row && (state.selection ? !state.selection.has(item.id) : item.id !== state.selected)) selectPaper(item.id);
    const opener = row ? root.querySelector(`.paper-row[data-value="${CSS.escape(item.id)}"]`) : root.querySelector('#reference-details h2');
    showPaperContext(event, item, opener || row);
    return;
  }
  if (state.reader && event.target.closest('.pdf-page')) showReaderContext(event, root.querySelector('#pdf-reading-area') || event.target);
});
document.addEventListener('keydown', event => {
  if (editableTarget(event.target) || (event.key !== 'ContextMenu' && !(event.shiftKey && event.key === 'F10'))) return;
  event.preventDefault();
  event.stopPropagation();
  event.target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
}, true);

async function controls(target, event) {
  const { desktop: command, value, page, passage } = target.dataset;
  if (target.tagName === 'A') target.blur();
  if (researchCommands.has(command)) {
    await researchFlow.controls(command, target);
    return;
  }
  switch (command) {
    case 'open-github-repository':
      await desktop.openGithubRepository(value);
      break;
    case 'open-publication-notice':
      await desktop.openCrossrefNotice(value);
      break;
    case 'refresh-citation-count':
      await hydrateCitationMetrics(true);
      break;
    case 'search-pdf-mode': {
      state.searchOrigin = currentSearch() ? state.filter : null;
      state.pdfSearch.collection = searchScope();
      state.pdfSearch.matchMode = 'all';
      state.filter = 'pdf-search';
      state.group = null;
      resetSelection();
      render('#desktop-query');
      void researchFlow.indexAll();
      void researchFlow.queuePdfSearch(true);
      break;
    }
    case 'search-papers-mode': {
      const folder = state.library.collections.some(row => row.id === state.pdfSearch.collection) ? state.pdfSearch.collection : null;
      const saved = state.research.searches.some(row => 'search:' + row.id === state.searchOrigin && !row.pdf);
      state.filter = folder || (saved ? state.searchOrigin : 'library');
      state.searchOrigin = null;
      state.selected = visibleReferences()[0]?.id;
      queueUnifiedSearch();
      render('#desktop-query');
      break;
    }
    case 'filter':
      selectFilter(value || 'library');
      break;
    case 'toggle-collection-branch':
      if (expandedCollections.has(value)) expandedCollections.delete(value);
      else expandedCollections.add(value);
      render();
      break;
    case 'select':
      selectPaper(value, event);
      break;
    case 'close-inspector':
      closeInspector();
      break;
    case 'sort-column': {
      const [ascending, descending] = columnSorts[value];
      const sort = currentSort();
      const direction = sort === ascending ? descending : sort === descending ? ascending : value === 'Year' ? descending : ascending;
      if (state.filter === 'recent') state.recentSort = direction;
      else state.sort = direction;
      state.selectionAnchor = null;
      render(`[data-desktop="sort-column"][data-value="${value}"]`);
      break;
    }
    case 'sort-recent':
      state.recentSort = 'recent';
      state.selectionAnchor = null;
      render('.reference-tools summary');
      break;
    case 'select-papers':
      state.selection = new Set();
      state.selectionChecks = true;
      state.selectionAnchor = state.selected;
      render('[data-select-reference]');
      break;
    case 'select-all-papers':
      selectAllPapers();
      break;
    case 'clear-selection':
      resetSelection();
      render('.paper-row[data-active-row]');
      break;
    case 'folder-reference':
      selectFilter(value, state.selected);
      break;
    case 'file-reference':
      openFiling([value]);
      break;
    case 'move-selection':
      openFiling([...(state.selection || [])], 'move');
      break;
    case 'file-selection':
      openFiling([...(state.selection || [])]);
      break;
    case 'remove-collection-reference':
    case 'remove-collection-selection':
    case 'delete-reference':
    case 'delete-selection': {
      const folderOnly = command.startsWith('remove-collection');
      const collection = folderOnly ? state.library.collections.find(row => row.id === state.filter) : null;
      const references = command.endsWith('-selection') ? [...(state.selection || [])] : [value];
      if (!references.length || (folderOnly && !collection)) break;
      openPaperRemoval(references, collection);
      break;
    }
    case 'confirm-reference-removal': {
      const { references, collection } = state.referenceRemoval;
      state.busy = true;
      state.dialogError = '';
      refreshDialog();
      try {
        const count = collection ? await desktop.removeReferencesFromCollection(references, collection.id) : await desktop.deleteReferences(references);
        catalogRevision++;
        resetSelection();
        dialog.close();
        await refreshLibrary();
        root.querySelector('#desktop-query')?.focus();
        notice(`${collection ? 'Removed' : 'Deleted'} ${count.toLocaleString()} ${count === 1 ? 'reference' : 'references'}${collection ? ` from ${collection.name}` : ' from the library'}.`);
      } finally {
        finishDesktopTask();
        if (dialog.open) {
          refreshDialog();
          form.querySelector('footer [data-desktop="close"]')?.focus();
        }
      }
      break;
    }
    case 'download-arxiv-selection':
      await downloadArxivBatch(visibleReferences().filter(item => state.selection?.has(item.id)));
      break;
    case 'stop-arxiv-batch':
      state.arxivBatch.stopping = true;
      refreshDialog();
      break;
    case 'citation-batch':
      openSelectionCitations();
      break;
    case 'run-citation-batch':
      await runCitationBatch();
      break;
    case 'stop-citation-batch':
      state.citationBatch.stopping = true;
      refreshDialog();
      break;
    case 'reference-page': {
      const item = visibleReferences()[Number(value)];
      if (!item) break;
      state.selected = item.id;
      window.scrollTo(0, 0);
      render('.paper-row[data-active-row]');
      break;
    }
    case 'finish-inbox':
      await desktop.research({ type: 'inboxDone', reference: value });
      await refreshLibrary();
      break;
    case 'star':
      await toggleStar(current());
      break;
    case 'related-papers': {
      const item = state.reader?.item || current();
      if (item) await exploreRelated(item.id);
      break;
    }
    case 'related-view':
      if (value !== state.related.view) {
        state.related.view = value;
        refreshDialog();
      }
      break;
    case 'related-mode':
      if (value !== state.related.mode) {
        await exploreRelated(state.related.id, state.related.history, value, true, state.related.view);
      }
      break;
    case 'related-explore':
      await exploreRelated(value, [...state.related.history, state.related.id], state.related.mode, false, state.related.view);
      break;
    case 'related-back': {
      const history = state.related.history.slice();
      const last = history.pop();
      if (last) await exploreRelated(last, history, state.related.mode, false, state.related.view);
      break;
    }
    case 'related-retry':
      await exploreRelated(state.related.id, state.related.history, state.related.mode, false, state.related.view);
      break;
    case 'related-source':
      dialog.close();
      await researchFlow.startup({ type: 'open', source: { attachment: value, page } });
      break;
    case 'related-open':
      openRelatedReference(value);
      break;
    case 'related-cited-open':
      await desktop.openOpenAlexWork(value);
      break;
    case 'related-cited-add': {
      const work = state.related.citing?.results.find(row => row.id === value);
      if (!work) break;
      openDialog('add');
      for (const [field, content] of Object.entries({
        title: work.title, doi: work.doi, authors: work.authors.join('; '), kind: work.kind,
        year: work.year, journal: work.publication,
      })) {
        if (content) form.elements.namedItem(field).value = content;
      }
      updateDoiAction(form.elements.namedItem('doi'));
      form.elements.namedItem('title').focus();
      break;
    }
    case 'group-browse':
      browseGroups();
      break;
    case 'research-map-back':
      selectFilter('research-map');
      root.querySelector('.research-map-page h1')?.focus();
      break;
    case 'stats-topic':
    case 'stats-author': {
      const collection = state.library.collections.find(row => row.id === state.statsScope);
      state.groupDraft = groupDraft(collection, command === 'stats-topic' ? 'topic' : 'author', value);
      selectFilter('research-map');
      root.querySelector('#research-group-query')?.focus();
      break;
    }
    case 'stats-retry':
      void loadStatsTopics();
      root.querySelector('#stats-scope')?.focus();
      break;
    case 'group-openalex-source':
      await desktop.openOpenAlexWork(value);
      break;
    case 'group-enrich': {
      const draft = state.groupDraft;
      if (draft.enriching) break;
      draft.enriching = true;
      const scope = draft.collection;
      const control = groupsSurface(draft)?.querySelector('[data-desktop="group-enrich"]');
      if (control) { control.disabled = true; control.textContent = 'Looking up citations…'; }
      try {
        const map = await desktop.citationMap(scope, true);
        if (draft.collection === scope) draft.citationMap = { ...map, scope };
      } catch (error) {
        if (draft.citationMap && draft.collection === scope) draft.citationMap.openalex_message = error.message || String(error);
      } finally {
        draft.enriching = false;
        if (groupsSurface(draft) && draft.kind === 'paper' && draft.collection === scope) loadGroups(draft);
      }
      break;
    }
    case 'group-source':
      await researchFlow.startup({ type: 'open', source: { attachment: value, page } });
      break;
    case 'group-paper':
      selectFilter(state.groupDraft.collection || 'library', value);
      break;
    case 'group-show-all': {
      const draft = state.groupDraft;
      draft.showAll = !draft.showAll;
      render('[data-desktop="group-show-all"]');
      loadGroups(draft);
      break;
    }
    case 'group-kind':
    case 'group-view': {
      const draft = state.groupDraft;
      const field = command === 'group-kind' ? 'kind' : 'view';
      if (draft[field] === value) break;
      draft[field] = value;
      if (field === 'kind' && value === 'paper') draft.showAll = true;
      const focus = `[data-desktop="${command}"][aria-pressed="true"]`;
      render(focus);
      if (field === 'kind') loadGroups(draft);
      break;
    }
    case 'group-retry':
      loadGroups(state.groupDraft);
      groupsSurface(state.groupDraft)?.querySelector('#research-group-query')?.focus();
      break;
    case 'group-list-page': {
      const draft = state.groupDraft;
      draft.listPage = Number(value);
      paintGroups(draft);
      groupsSurface(draft)?.querySelector('[data-desktop="group-list-page"]:not(:disabled)')?.focus();
      break;
    }
    case 'group-open':
      await openResearchGroup(value);
      break;
    case 'group-clear':
      state.group = null;
      resetSelection();
      render('[data-desktop="group-browse"]');
      break;
    case 'cite':
      await openCitation();
      break;
    case 'copy-reference':
    case 'copy-in-text':
      await copyCitation(command === 'copy-in-text');
      break;
    case 'copy-bibtex-key': {
      const { key } = state.citation;
      await desktop.copyResearch(writingCitation(key, state.citation.syntax));
      notice(state.citation.syntax === 'key' ? 'BibTeX key copied.' : 'Citation copied.');
      break;
    }
    case 'export-citation': {
      const { item, key } = state.citation;
      openBibliographyExport([item], item.title, key);
      break;
    }
    case 'export-bibliography': {
      const items = visibleReferences();
      openBibliographyExport(
        state.selection ? items.filter(item => state.selection.has(item.id)) : items,
        state.selection ? 'Selected references' : value,
      );
      break;
    }
    case 'export-back':
      backFromExport();
      break;
    case 'download-arxiv-pdf':
      await downloadArxiv(value);
      break;
    case 'open-file':
      await startPdf(value, Number(page), undefined, passage);
      break;
    case 'activate-tab':
      await startPdf(value, undefined, activeTabSelector);
      break;
    case 'close-tab':
      closeTab(value);
      break;
    case 'back':
      leaveReader('.paper-row[data-active-row]');
      break;
    case 'retry-pdf':
      await startPdf(state.reader.file.id, undefined, '#pdf-reading-area');
      break;
    case 'locate-reader-pdf': {
      const reader = state.reader;
      state.busy = true;
      target.disabled = true;
      try {
        const path = await desktop.selectPdf(`Locate ${reader.file.filename || 'PDF'}`);
        if (!path) return;
        await desktop.locatePdf(reader.file.id, path);
        await refreshLibrary();
        reader.error = '';
        reader.fileMissing = false;
        if (state.reader === reader) await startPdf(reader.file.id, undefined, '#pdf-reading-area');
        notice('PDF restored.');
      } finally {
        finishDesktopTask();
        target.disabled = false;
      }
      break;
    }
    case 'jump-page': {
      const editor = target.nextElementSibling;
      target.hidden = true;
      editor.hidden = false;
      editor.elements.page.focus();
      editor.elements.page.select();
      break;
    }
    case 'previous':
    case 'next':
      changePage(state.reader, state.reader.page + (command === 'previous' ? -1 : 1));
      refreshReaderPage(state.reader, `[data-desktop="${command}"]:not(:disabled)`);
      break;
    case 'toggle-contents': {
      const reader = state.reader;
      if (reader.outline?.open) dismissReaderContents(reader, true);
      else {
        const outline = reader.outline ??= { expanded: new Set() };
        outline.open = true;
        if (outline.entries === undefined && !outline.loading && !outline.error) await loadReaderContents(reader);
        else refreshReaderContents(reader, true);
      }
      break;
    }
    case 'close-contents':
      dismissReaderContents(state.reader, true);
      break;
    case 'retry-contents':
      await loadReaderContents(state.reader);
      break;
    case 'toggle-annotations':
    case 'close-annotations': {
      const reader = state.reader;
      const stage = root.querySelector('#pdf-reading-area');
      const previousWidth = stage.clientWidth;
      rememberScroll(reader);
      annotationsOpen = !annotationsOpen;
      try {
        localStorage.setItem(annotationsPreference(), String(annotationsOpen));
      } catch { /* The current session still keeps the panel state. */ }
      root.querySelector('.desktop-reader').classList.toggle('annotations-collapsed', !annotationsOpen);
      root.querySelector('#reader-annotations').hidden = !annotationsOpen;
      const toggle = root.querySelector('[data-desktop="toggle-annotations"]');
      toggle.setAttribute('aria-expanded', String(annotationsOpen));
      if (annotationsOpen) void hydrateVisibleNotes(reader.item);
      else {
        if (reader.clipRegion) researchFlow.clearRegion();
        if (command === 'close-annotations') toggle.focus({ preventScroll: true });
      }
      if (reader.fit === 'page' || (reader.fit && stage.clientWidth !== previousWidth)) repaintReaderPage(reader, { preservePosition: false });
      else if (stage.clientWidth !== previousWidth || compactReader.matches) restoreReaderScroll(reader, stage);
      break;
    }
    case 'expand-contents': {
      const expanded = state.reader.outline.expanded;
      if (!expanded.delete(value)) expanded.add(value);
      refreshReaderContents(state.reader);
      break;
    }
    case 'open-contents-section':
      await openContentsSection(state.reader, value);
      break;
    case 'open-pdf-link': {
      const reader = state.reader;
      const page = target.closest('.pdf-page');
      if (!reader?.pdf || reader.clipRegion || !page) break;
      const destination = reader.engine.pdfLinkDestination(page, value);
      let location;
      try {
        location = await reader.engine.contentsDestination(reader.pdf, destination);
      } catch {
        // A broken link leaves the current page open.
      }
      if (!page.isConnected || state.reader !== reader) break;
      if (!location) {
        notice('This PDF link could not be opened.');
        break;
      }
      changePage(reader, location.page, true);
      if (location.point) reader.passage = { pageIndex: location.page - 1, point: location.point };
      refreshReaderPage(reader, '#pdf-reading-area');
      break;
    }
    case 'rotate-pdf': {
      const reader = state.reader;
      reader.rotation = (reader.rotation + 90) % 360;
      repaintReaderPage(reader);
      saveReadingPosition(reader);
      break;
    }
    case 'zoom-out':
    case 'zoom-in': {
      const reader = state.reader;
      const direction = command === 'zoom-out' ? -1 : 1;
      const level = adjacentReaderZoom(reader, direction);
      if (level) applyReaderZoom(reader, level,
        level === readerZoomLevels.at(direction < 0 ? 0 : -1) ? '#pdf-zoom' : `[data-desktop="${command}"]`);
      break;
    }
    case 'find':
      state.reader.find.open = true;
      updateReaderFind(state.reader, '#pdf-query');
      break;
    case 'close-find':
      resetSearch(state.reader);
      break;
    case 'match-previous':
    case 'match-next':
      goToMatch(state.reader, state.reader.find.index + (command === 'match-next' ? 1 : -1));
      updateReaderFind(state.reader, `[data-desktop="${command}"]`);
      break;
    case 'add-highlight': {
      const selected = selectionForReader();
      if (selected) await editReadingItem('highlight', null, selected);
      break;
    }
    case 'highlight-match': {
      const reader = state.reader;
      const match = reader.find.hits[reader.find.index];
      const selected = reader.engine.selectedMatch(root.querySelector('.pdf-page'), match);
      if (selected) await editReadingItem('highlight', null, selected);
      break;
    }
    case 'edit-highlight':
      await editReadingItem('highlight', value);
      break;
    case 'new-note':
    case 'edit-note':
      await editReadingItem('note', value, undefined, target);
      break;
    case 'retry-note-bodies':
      target.parentElement.textContent = 'Loading notes…';
      await hydrateVisibleNotes(state.reader?.item || current());
      break;
    case 'delete-reading-item': {
      const editing = state.editing;
      const kind = state.dialog;
      const index = Math.max(0, readingItemControls(editing, kind).findIndex(control =>
        control.dataset.value === editing.entry.id));
      state.busy = true;
      target.disabled = true;
      try {
        if (kind === 'note') await desktop.removeReaderNote(editing.entry.id);
        else await desktop.removeHighlight(editing.entry.id);
        await completeReadingEdit(editing, kind);
        offerReadingUndo(editing, kind, index);
      } finally {
        finishDesktopTask();
        target.disabled = false;
      }
      break;
    }
    case 'keyboard-shortcuts':
      openDialog(command);
      break;
    case 'workspace-settings':
      openDialog('settings');
      break;
    case 'agent-settings':
      await openAgentSettings();
      break;
    case 'bibliography-settings': {
      const folder = value || state.filter;
      state.bibliographyScope = state.library.collections.some(row => row.id === folder) ? folder : '';
      openDialog('bibliography');
      break;
    }
    case 'link-bibliography':
    case 'stop-bibliography':
    case 'retry-bibliography': {
      state.busy = true;
      state.dialogError = '';
      showBibliography();
      try {
        if (command === 'link-bibliography') {
          const scope = state.library.collections.find(row => row.id === state.bibliographyScope)?.name || 'references';
          const path = await desktop.selectBibtex(bibliographyFilename(scope));
          if (path) await bibliography.link(path, state.bibliographyScope);
        } else if (command === 'stop-bibliography') await bibliography.stop(value);
        else await bibliography.refresh(value);
      } finally {
        finishDesktopTask();
        if (dialog.open) {
          showBibliography();
          form.querySelector('[data-desktop="link-bibliography"]').focus();
        }
      }
      break;
    }
    case 'select-agent-collections':
    case 'clear-agent-collections': {
      const checked = command === 'select-agent-collections';
      const fields = form.querySelectorAll('input[name="shared_collection"]');
      state.agent.draft.collectionIds.clear();
      for (const field of fields) {
        field.checked = checked;
        if (checked) state.agent.draft.collectionIds.add(field.value);
      }
      updateAgentSummary();
      break;
    }
    case 'copy-mcp':
      await desktop.copyResearch(clientConfig(state.agent.setup, state.agent.client));
      notice('MCP configuration copied.');
      break;
    case 'sync-settings':
      await openSyncSettings();
      break;
    case 'backup-settings':
      state.backupReport = null;
      state.canRestoreBackup = false;
      state.backupMode = 'create';
      openDialog('backup');
      form.querySelector('[data-desktop="choose-backup-folder"]')?.focus();
      break;
    case 'backup-back':
      openDialog('sync');
      form.querySelector('[data-desktop="backup-settings"]')?.focus();
      break;
    case 'choose-backup-folder':
    case 'verify-backup-folder': {
      const verifying = command === 'verify-backup-folder';
      state.backupMode = verifying ? 'verify' : 'create';
      state.busy = true;
      state.dialogError = '';
      try {
        const folder = await desktop.selectBackupFolder(verifying);
        if (!folder) return;
        refreshDialog();
        if (verifying) {
          const [report, canRestore] = await Promise.all([
            desktop.verifyLibraryBackup(folder), desktop.backupRestoreEligible(),
          ]);
          state.backupReport = report;
          state.canRestoreBackup = canRestore;
        } else state.backupReport = await desktop.createLibraryBackup(folder);
      } finally {
        finishDesktopTask();
        refreshDialog();
        form.querySelector(state.backupReport ? (verifying ? '[data-desktop="restore-backup-as-new"]' : '[data-desktop="copy-backup-path"]') :
          `[data-desktop="${command}"]`)?.focus();
      }
      break;
    }
    case 'restore-backup':
    case 'restore-backup-as-new': {
      if (!state.backupReport || state.backupMode !== 'verify') break;
      const separate = command === 'restore-backup-as-new';
      if (!separate && !state.canRestoreBackup) break;
      const parent = separate ? await desktop.selectRestoreParent() : null;
      if (separate && !parent) break;
      state.backupMode = separate ? 'restore-new' : 'restore';
      state.busy = true;
      state.dialogError = '';
      refreshDialog();
      try {
        const source = state.backupReport.directory;
        state.backupReport = await (separate ? desktop.restoreLibraryAsNew(source, parent) : desktop.restoreLibraryBackup(source));
        state.backupMode = separate ? 'restored-new' : 'restored';
        if (!separate) await refreshLibrary();
      } finally {
        if (state.backupMode.startsWith('restore') && !state.backupMode.startsWith('restored')) state.backupMode = 'verify';
        finishDesktopTask();
        refreshDialog();
        form.querySelector(state.backupMode === 'restored-new' ? '[data-desktop="open-library-folder"]'
          : state.backupMode === 'restored' ? 'footer [data-desktop="close"]' : `[data-desktop="${command}"]`)?.focus();
      }
      break;
    }
    case 'open-library-folder': {
      const path = state.backupMode === 'restored-new' ? state.backupReport.directory : await desktop.selectLibraryFolder();
      if (path) await desktop.openLibraryFolder(path);
      break;
    }
    case 'copy-backup-path':
      await desktop.copyResearch(state.backupReport.directory);
      notice('Folder path copied.');
      break;
    case 'pick-sync-folder': {
      const path = await desktop.selectSyncFolder();
      if (path) {
        state.syncDraft.path = path;
        state.dialogError = '';
        refreshDialog();
      }
      break;
    }
    case 'reconnect-cloud':
      state.syncDraft.reconnect = true;
      state.dialogError = '';
      refreshDialog();
      form.querySelector('[name="webdav_url"], button[type="submit"]')?.focus();
      break;
    case 'google-privacy':
      await desktop.openGooglePrivacy();
      break;
    case 'google-setup-guide':
      await desktop.openGoogleSetup();
      break;
    case 'cancel-cloud':
      await cancelCloudSettings();
      break;
    case 'sync-now':
      await syncLibrary(true);
      break;
    case 'review-sync':
      state.syncChoices = Object.create(null);
      openDialog('sync-review');
      form.querySelector('input[type="radio"]')?.focus();
      break;
    case 'sync-review-back':
      openDialog('sync');
      form.querySelector('[data-desktop="review-sync"]')?.focus();
      break;
    case 'apply-sync-review': {
      const fields = state.syncStatus.issue?.fields || [];
      if (fields.length && fields.every(({ id }) => state.syncChoices[id])) {
        await syncLibrary(true, Object.fromEntries(fields.map(({ id }) => [id, state.syncChoices[id]])));
      }
      break;
    }
    case 'disconnect-sync':
      setSyncStatus(await desktop.saveSync(null, false));
      state.syncDraft = draftSync(state.syncStatus);
      state.dialogError = '';
      refreshDialog();
      notice('Sync disconnected.');
      break;
    case 'import': {
      const draft = state.bibliographyImportDraft;
      const kind = state.lastImportSource === 'bibliography-import' && draft?.preview && !draft.report
        ? 'bibliography-import' : state.lastImportSource === 'import' && state.report ? 'import' : 'import-source';
      openDialog(kind);
      break;
    }
    case 'change-import-source':
      openDialog('import-source');
      form.querySelector(state.lastImportSource === 'import'
        ? '[data-desktop="open-zotero-import"]' : '[data-desktop="open-bibliography-import"]')?.focus();
      break;
    case 'open-zotero-import':
      state.lastImportSource = 'import';
      openDialog('import');
      if (state.source && !state.report) await inspectImport();
      form.querySelector(state.report ? '.import-summary' : '[data-desktop="pick-source"]')?.focus();
      break;
    case 'open-bibliography-import':
      state.lastImportSource = 'bibliography-import';
      if (!state.bibliographyImportDraft || state.bibliographyImportDraft.report) {
        state.bibliographyImportDraft = { filename: '', references: [], skipped: 0, preview: null, report: null,
          collection: state.library.collections.find(row => row.id === state.filter)?.id || '' };
      }
      openDialog('bibliography-import');
      form.querySelector('[data-desktop="choose-bibliography"]')?.focus();
      break;
    case 'choose-bibliography':
      form.querySelector('#bibliography-import-file').click();
      break;
    case 'add':
      state.doiDraft = null;
      openDialog(command);
      break;
    case 'edit':
      openReferenceEdit(state.library.references.find(item => item.id === value) || current());
      break;
    case 'move-folder':
    case 'rename-folder':
    case 'delete-folder': {
      const folder = state.library.collections.find(row => row.id === value);
      if (!folder) return;
      const menu = target.closest('details');
      if (menu) { menu.open = false; menu.querySelector('summary')?.focus(); }
      openFolderAction(folder, command);
      break;
    }
    case 'export-folder': {
      const folder = state.library.collections.find(row => row.id === value);
      if (folder) exportFolder(folder);
      break;
    }
    case 'collection':
      state.newFolderParent = value || '';
      openDialog(command);
      break;
    case 'close':
      if (state.dialog === 'export' && state.exportDraft?.formatting) {
        state.exportDraft.formatting.abort();
      } else if (state.dialog === 'sync' && (state.syncDraft.connecting || state.syncDraft.question)) {
        await cancelCloudSettings();
      } else if (!state.busy) dialog.close();
      break;
    case 'pick-source': {
      const source = await desktop.selectZotero();
      if (!source) return;
      state.source = source;
      state.linkedBase = null;
      state.previousLinkedBase = '';
      state.linkedBaseDraft = '';
      state.pdfLocations = new Map();
      state.report = null;
      state.dialogError = '';
      await inspectImport();
      break;
    }
    case 'pick-linked': {
      const path = await desktop.selectLinkedFolder();
      if (!path) return;
      await inspectImport(state.pdfLocations, path);
      form.querySelector('[data-desktop="pick-linked"]')?.focus();
      break;
    }
    case 'apply-linked-mapping': {
      await inspectImport(state.pdfLocations, state.linkedBase, state.linkedBaseDraft.trim());
      form.querySelector('.import-summary')?.focus();
      break;
    }
    case 'locate-import-pdf': {
      const file = await desktop.selectPdf(`Locate ${target.dataset.filename}`);
      if (!file) return;
      const locations = new Map(state.pdfLocations);
      locations.set(value, { path: file, filename: target.dataset.filename });
      await inspectImport(locations);
      form.querySelector('[data-desktop="confirm-import"]')?.focus();
      break;
    }
    case 'undo-import-pdf': {
      const locations = new Map(state.pdfLocations);
      locations.delete(value);
      await inspectImport(locations);
      [...form.querySelectorAll('[data-desktop="locate-import-pdf"]')].find(row => row.dataset.value === value)?.focus();
      break;
    }
    case 'locate-library-pdf': {
      const attachment = current()?.attachments.find(file => file.id === value);
      if (!attachment) return;
      const path = await desktop.selectPdf(`Locate ${attachment.filename}`);
      if (!path) return;
      state.busy = true;
      target.disabled = true;
      try {
        await desktop.locatePdf(attachment.id, path);
        await refreshLibrary();
        notice('PDF restored.');
      } finally {
        finishDesktopTask();
        target.disabled = false;
      }
      break;
    }
    case 'attach-pdf': {
      state.busy = true;
      target.disabled = true;
      const label = target.innerHTML;
      try {
        const path = await desktop.selectPdf('Attach PDF');
        if (!path) return;
        target.textContent = 'Attaching…';
        const added = await desktop.attachPdf(value, path);
        await refreshLibrary();
        if (state.selected === value && !state.reader) {
          root.querySelector('[data-desktop="attach-pdf"]')?.focus();
        }
        notice(added ? 'PDF attached.' : 'This PDF is available on the reference.');
      } finally {
        finishDesktopTask();
        if (target.isConnected) {
          target.disabled = false;
          target.innerHTML = label;
          if (state.selected === value && !state.reader) target.focus();
        }
      }
      break;
    }
    case 'confirm-import': {
      state.busy = true;
      state.dialogError = '';
      refreshDialog();
      try {
        state.importResult = await desktop.importZotero(state.source, state.linkedBase, importPaths(),
          state.previousLinkedBase || null);
        state.filter = 'library';
        resetSelection();
        state.query = '';
        state.report = null;
        state.pdfLocations = new Map();
        state.dialog = 'import-result';
        await refreshLibrary();
      } finally {
        finishDesktopTask();
        if (dialog.open) refreshDialog();
      }
      form.querySelector('footer .primary')?.focus();
      break;
    }
    case 'view-import-library':
    case 'view-import-missing': {
      if (state.dialogError) await refreshLibrary();
      dialog.close();
      selectFilter(command === 'view-import-missing' ? 'missing-pdfs' : 'library');
      break;
    }
    case 'use-doi-match': {
      const field = form.elements.namedItem('doi');
      field.value = value;
      form.querySelector('.doi-matches').replaceChildren();
      form.querySelector('.doi-status').textContent = 'DOI added to the draft.';
      updateDoiAction(field);
      field.focus();
      break;
    }
    case 'doi': {
      const field = form.elements.namedItem('doi');
      const before = new FormData(form);
      const fillingMissing = state.dialog === 'edit';
      const lookupDoi = field.value.trim();
      const status = form.querySelector('.doi-status');
      const matches = form.querySelector('.doi-matches');
      const search = lookupDoi ? null : doiSearchInputs(before);
      status.dataset.lookup = search ? 'title' : 'doi';
      matches.replaceChildren();
      if (search && !search.title) {
        status.textContent = 'Enter a paper title to search Crossref.';
        form.elements.namedItem('title').focus();
        return;
      }
      const save = form.querySelector('button[type="submit"]');
      form.querySelector('.form-error')?.remove();
      state.busy = true;
      save.disabled = true;
      field.readOnly = true;
      target.disabled = true;
      status.textContent = search ? 'Searching Crossref…' : 'Looking up DOI…';
      try {
        if (search) {
          const candidates = await desktop.searchReferenceDois(search.title);
          const current = doiSearchInputs(new FormData(form));
          if (!Object.keys(search).every(key => search[key] === current[key])) {
            status.textContent = 'Search again with the updated details.';
            return;
          }
          matches.innerHTML = doiMatches(candidates, search);
          status.textContent = candidates.length ? 'Choose the matching paper to use its DOI.'
            : 'No matches found. Check the title or enter the DOI manually.';
          if ([document.body, dialog, field, target].includes(document.activeElement)) {
            matches.querySelector('button')?.focus();
          }
          return;
        }
        const { fields, creators, source = 'Crossref' } = await desktop.lookupDoi(lookupDoi);
        const values = {};
        for (const [name, text] of Object.entries(fields)) {
          const input = form.elements.namedItem(name);
          if (!input || input.value !== before.get(name)) continue;
          if (fillingMissing && (input.value.trim() || state.editDraft.initial.get(name)?.trim() || !text.trim()
            || (name !== 'authors' && (name === 'doi' || !Object.hasOwn(referenceFields, name))))) continue;
          if (text || input.value === state.doiDraft?.values[name]) {
            input.value = text;
            values[name] = text;
          }
        }
        const count = Object.keys(values).length;
        if (!fillingMissing || count) {
          state.doiDraft = {
            lookupDoi,
            values: { ...(fillingMissing ? state.doiDraft?.values : {}), ...values },
            originals: { ...(fillingMissing ? state.doiDraft?.originals : {}),
              ...Object.fromEntries(Object.keys(values).map(name => [name, before.get(name)])) },
            creators: Object.hasOwn(values, 'authors') || !fillingMissing ? creators : state.doiDraft?.creators,
          };
        }
        if (fillingMissing && Object.keys(values).some(name => !['authors', 'year'].includes(name))) {
          form.querySelector('.publication-fields').open = true;
        }
        status.textContent = fillingMissing
          ? (count ? `${count} ${count === 1 ? 'field' : 'fields'} filled from ${source}. Review before saving.`
            : 'No additional details found for the empty fields.')
          : `${source} details filled in. Review them before saving.`;
      } catch (error) {
        status.textContent = '';
        throw error;
      } finally {
        finishDesktopTask();
        save.disabled = false;
        target.disabled = false;
        field.readOnly = false;
        updateDoiAction(field);
        if (dialog.open && [document.body, dialog].includes(document.activeElement)) target.focus();
      }
      break;
    }
    case 'add-pdf': {
      const files = await desktop.selectLocalPdfs();
      if (files?.length) openLocalPdfImport(Array.isArray(files) ? files : [files]);
      break;
    }
    case 'pick-local-pdfs':
      await pickLocalPdfs();
      break;
  }
}

document.addEventListener('click', event => {
  for (const tools of root.querySelectorAll('.library-tools[open]')) {
    if (!tools.contains(event.target)) tools.open = false;
  }
  if (state.reader?.outline?.open && !event.target.closest(`#pdf-contents, ${contentsControl}`)) {
    dismissReaderContents(state.reader);
  }
  const target = event.target.closest('[data-desktop]');
  if (!target || target.disabled) return;
  if (state.busy && !['cancel-cloud', 'close', 'stop-citation-batch', 'stop-arxiv-batch'].includes(target.dataset.desktop)) return;
  const referenceTools = target.closest('.reference-tools[open], .paper-actions[open], .folder-actions[open]');
  if (referenceTools) {
    referenceTools.open = false;
    referenceTools.querySelector('summary').focus();
  }
  if (target.tagName === 'A') event.preventDefault();
  controls(target, event).catch(reportError);
});
root.addEventListener('dblclick', event => {
  const row = event.target.closest('.paper-row[data-desktop="select"]');
  if (row && !dialog.open && !state.selection && !state.busy) {
    openReferencePdf(row.dataset.value).catch(reportError);
  }
});
root.addEventListener('toggle', ({ target }) => {
  if (target.matches('.saved-searches') && target.isConnected) savedSearchesOpen = target.open;
  if (target.matches('.library-tools[open]') && target.isConnected) {
    const badge = target.querySelector('[data-duplicate-count]');
    if (!badge) return;
    const count = duplicatePairs(state.library.references).length;
    badge.hidden = count === 0;
    badge.textContent = count.toLocaleString();
  }
}, true);
root.addEventListener('keydown', event => {
  const tools = event.target.closest('.library-tools[open]');
  if (event.key === 'Escape' && tools) {
    event.preventDefault();
    tools.open = false;
    tools.querySelector('summary').focus();
  }
});
dialog.addEventListener('cancel', event => {
  if (state.dialog === 'export' && state.exportDraft?.formatting) {
    event.preventDefault();
    state.exportDraft.formatting.abort();
  } else if (state.dialog === 'sync' && (state.syncDraft.connecting || state.syncDraft.question)) {
    event.preventDefault();
    cancelCloudSettings().catch(reportError);
  } else if (state.busy) event.preventDefault();
  else if (state.dialog === 'export' && state.exportDraft && state.exportDraft.key !== null) {
    event.preventDefault();
    backFromExport();
  }
});
form.addEventListener('toggle', ({ target }) => {
  if (state.dialog === 'citation' && target.isConnected && target.matches('.citation-advanced')) state.citation.advanced = target.open;
}, true);
form.addEventListener('keydown', event => {
  if (event.key !== 'Enter' || event.isComposing) return;
  if (['add', 'edit', 'capture'].includes(state.dialog) && event.target.name === 'doi') {
    event.preventDefault();
    const action = state.dialog === 'capture' ? 'capture-lookup-doi' : 'doi';
    form.querySelector(`[data-desktop="${action}"]`).click();
  }
  if (state.dialog === 'import' && event.target.name === 'previous_linked_base') {
    event.preventDefault();
    form.querySelector('[data-desktop="apply-linked-mapping"]').click();
  }
});
form.addEventListener('submit', event => {
  event.preventDefault();
  if (state.dialog === 'citation') {
    void saveCitationKey();
    return;
  }
  if (state.dialog === 'export') {
    if (!state.busy) exportBibliography(form.elements.bibliography_format.value).catch(reportError);
    return;
  }
  if (state.busy || (!researchDialogs.has(state.dialog) &&
      !['add', 'edit', 'collection', 'note', 'highlight', 'agent', 'sync', 'local-pdfs', 'bibliography-import', 'file-selection', 'move-folder', 'rename-folder', 'delete-folder'].includes(state.dialog))) return;
  const data = new FormData(form);
  const { membership: _membership, ...fields } = Object.fromEntries(data);
  const submit = event.submitter;
  if (submit) submit.disabled = true;
  state.busy = true;
  state.dialogError = '';
  const task = async () => {
    if (researchDialogs.has(state.dialog)) {
      await researchFlow.save(fields);
      return;
    }
    if (['move-folder', 'rename-folder', 'delete-folder'].includes(state.dialog)) {
      const { folder } = state.folderAction;
      const deleting = state.dialog === 'delete-folder';
      let next = folder.id;
      if (deleting) {
        next = await desktop.deleteCollection(folder.id) || 'library';
        expandedCollections.delete(folder.id);
      } else if (state.dialog === 'rename-folder') {
        await desktop.renameCollection(folder.id, fields.folder_name);
      } else {
        await desktop.moveCollection(folder.id, fields.folder_destination || null);
      }
      await refreshLibrary();
      dialog.close();
      selectFilter(state.library.collections.some(row => row.id === next) ? next : 'library');
      root.querySelector('.folder-browser h1')?.focus();
      notice(deleting ? 'Folder deleted. Its papers are still in your library.' : state.dialog === 'rename-folder' ? 'Folder renamed.' : 'Folder moved.');
      return;
    }
    if (state.dialog === 'file-selection') {
      const draft = state.filing;
      if (!fields.destination) return;
      draft.destination = fields.destination;
      const moving = draft.mode === 'move';
      refreshDialog();
      const receipt = moving
        ? await desktop.moveReferencesBetweenCollections(draft.references, draft.source.id, draft.destination)
        : null;
      const changed = moving ? receipt.changed : await desktop.fileReferences(draft.references, draft.destination);
      const destination = state.library.collections.find(row => row.id === draft.destination)?.name ?? 'the folder';
      resetSelection();
      dialog.close();
      await refreshLibrary();
      const target = moving ? '.paper-row[data-active-row]' : '#desktop-query';
      (root.querySelector(target) ?? root.querySelector('#desktop-query'))?.focus();
      if (changed) {
        const message = `${moving ? 'Moved' : 'Added'} ${changed.toLocaleString()} ${changed === 1 ? 'paper' : 'papers'} to ${destination}.`;
        if (receipt) offerUndo(message, 'folder move', async () => {
          await desktop.undoFolderMove(receipt);
          await refreshLibrary();
          notice('Folder move undone.');
        });
        else notice(message);
      } else notice(moving ? 'The selected papers are already out of this folder.' : 'The selected papers already appear in that folder.');
      return;
    }
    if (state.dialog === 'bibliography-import') {
      const draft = state.bibliographyImportDraft;
      if (!draft.preview || draft.report || !draft.preview.added && !draft.preview.existing) return;
      refreshDialog();
      try {
        draft.report = await desktop.importBibliography(draft.references, draft.collection || null, false);
        draft.references = [];
        await refreshLibrary();
        selectFilter(draft.collection || 'library');
      } finally {
        finishDesktopTask();
        if (dialog.open) refreshDialog();
      }
      form.querySelector('footer [data-desktop="close"]')?.focus();
      return;
    }
    if (state.dialog === 'local-pdfs') {
      const draft = state.localImport;
      if (!draft.paths.length || draft.report) return;
      refreshDialog();
      try {
        draft.report = await desktop.addLocalPdfs(draft.paths, draft.collection || null);
        await refreshLibrary();
        if (draft.report.added || draft.report.existing) {
          const destination = state.library.collections.find(row => row.id === draft.collection);
          selectFilter(destination?.id || 'library');
        }
      } finally {
        finishDesktopTask();
        refreshDialog();
      }
      form.querySelector('footer [data-desktop="close"]')?.focus();
      return;
    }
    if (state.dialog === 'agent') {
      const { enabled, allowNoteCreation, allowProjectProposals, collectionIds } = state.agent.draft;
      const saved = [...collectionIds];
      await desktop.saveAgentAccess(enabled, allowNoteCreation, saved, allowProjectProposals);
      state.agent.setup.access = { configured: true, enabled, allowNoteCreation, allowProjectProposals, collectionIds: saved };
      updateAgentSummary();
      notice('Agent access saved.');
      return;
    }
    if (state.dialog === 'sync') {
      await saveSyncSettings(fields);
      return;
    }
    if (state.dialog === 'note' || state.dialog === 'highlight') {
      await saveReadingItem(fields);
      return;
    }
    if (state.dialog === 'collection') {
      const id = await desktop.createCollection(fields.name, fields.parent || null);
      await refreshLibrary();
      dialog.close();
      selectFilter(id);
      root.querySelector('.folder-browser h1')?.focus();
      notice('Folder created.');
      return;
    }
    if (state.dialog === 'add') {
      const { doiDraft } = state;
      const creators = doiDraft && fields.authors === doiDraft.values.authors && fields.doi === doiDraft.values.doi
        ? doiDraft.creators : [];
      const saved = await desktop.addReference({
        title: fields.title, kind: fields.kind, authors: fields.authors, tags: fields.tags,
        collection: fields.collection || null, creators,
        fields: Object.fromEntries(Object.entries(referenceFields).map(([input, [key]]) => [key, fields[input]])),
      });
      await refreshLibrary();
      dialog.close();
      selectFilter(saved.existing ? 'library' : fields.collection || 'library', saved.id);
      notice(saved.existing ? 'This DOI is already in your library. Opened the existing reference.' : 'Reference saved.');
      return;
    } else {
      const { item, initial } = state.editDraft;
      const collections = data.getAll('membership');
      const changes = editedReferenceFields(item, initial, fields);
      const draft = state.doiDraft;
      const hasSuggestions = draft && doiKey(fields.doi) === doiKey(draft.lookupDoi);
      const suggestedAuthors = hasSuggestions && Object.hasOwn(draft.values, 'authors')
        && fields.authors === draft.values.authors;
      const suggestedFields = {};
      if (hasSuggestions) {
        for (const [input, value] of Object.entries(draft.values)) {
          if (!Object.hasOwn(referenceFields, input) || fields[input] !== value) continue;
          const key = filledReferenceKey(item, input);
          if (Object.hasOwn(changes, key)) {
            suggestedFields[key] = value;
            delete changes[key];
          }
        }
      }
      const catalog = state.rawReferences;
      const saved = await desktop.updateReference(item.id, {
        title: fields.title === initial.get('title') ? undefined : fields.title,
        authors: suggestedAuthors || fields.authors === initial.get('authors') ? undefined : fields.authors,
        tags: fields.tags === initial.get('tags') ? undefined : fields.tags,
        kind: fields.kind === initial.get('kind') ? undefined : fields.kind,
        collections: collections.length === item.collections.length && collections.every(id => item.collections.includes(id))
          ? undefined : collections,
        fields: changes,
        enrichment: hasSuggestions && (suggestedAuthors || Object.keys(suggestedFields).length) ? {
          doi: draft.lookupDoi,
          fields: suggestedFields,
          authors: suggestedAuthors ? draft.creators : undefined,
        } : undefined,
      });
      await applyReferenceEdit(item.id, catalog, saved);
      dialog.close();
      notice('Reference saved.');
      return;
    }
    await refreshLibrary();
    dialog.close();
    notice('Collection created.');
  };
  task().catch(reportError).finally(() => {
    const shouldRefresh = state.busy && state.dialog === 'sync' && dialog.open && !state.dialogError;
    finishDesktopTask();
    if (submit) submit.disabled = false;
    if (shouldRefresh) refreshDialog();
  });
});
function disableSyncNow() {
  const sync = form.querySelector('[data-desktop="sync-now"]');
  if (sync) sync.disabled = true;
}

form.addEventListener('input', ({ target, isComposing }) => {
  if (state.dialog === 'rename-folder' && target.name === 'folder_name') state.folderAction.name = target.value;
  if (target.id === 'citation-key') {
    state.citation.draft = target.value;
    target.removeAttribute('aria-invalid');
    form.querySelector('#citation-key-status').textContent = '';
    updateCitationKeyControls();
    return;
  }
  if (target.name === 'previous_linked_base') {
    state.linkedBaseDraft = target.value;
    const draft = target.value.trim();
    form.querySelector('[data-desktop="confirm-import"]').disabled = draft !== state.previousLinkedBase;
    form.querySelector('[data-desktop="apply-linked-mapping"]').disabled = !draft && !state.previousLinkedBase;
    return;
  }
  const status = ['add', 'edit'].includes(state.dialog) ? form.querySelector('.doi-status') : null;
  if (status && ['title', 'authors', 'year', 'doi'].includes(target.name)) {
    form.querySelector('.doi-matches').replaceChildren();
    if (status.dataset.lookup === 'title' && !state.busy) status.textContent = '';
    if (target.name === 'doi') {
      updateDoiAction(target);
      const draft = state.doiDraft;
      if (draft && doiKey(target.value) !== doiKey(draft.values.doi ?? draft.lookupDoi)) {
        for (const [name, value] of Object.entries(draft.values)) {
          const input = form.elements.namedItem(name);
          if (name !== 'doi' && input.value === value) input.value = draft.originals[name];
        }
        state.doiDraft = null;
        status.textContent = target.value.trim() ? 'DOI changed. Look up details for the new DOI.' : '';
      }
    }
  }
  if (state.dialog === 'edit' && target.getAttribute('aria-describedby') === 'edit-doi-error') {
    target.removeAttribute('aria-invalid');
    target.removeAttribute('aria-describedby');
    form.querySelector('#edit-doi-error')?.remove();
    state.dialogError = '';
  }
  if (state.dialog !== 'sync') return;
  if (target.name === 'sync_remote') state.syncDraft.remote = target.value;
  if (target.name === 'sync_directory') state.syncDraft.directory = target.value;
  if (target.name === 'google_id') state.syncDraft.googleId = target.value;
  if (target.name === 'webdav_url') state.syncDraft.webdav.url = target.value;
  if (target.name === 'webdav_username') state.syncDraft.webdav.username = target.value;
  if (target.name === 'webdav_vendor') state.syncDraft.webdav.vendor = target.value;
  if (['sync_remote', 'sync_directory'].includes(target.name)) disableSyncNow();
});
form.addEventListener('change', ({ target }) => {
  if (state.dialog === 'move-folder' && target.name === 'folder_destination') {
    state.folderAction.destination = target.value;
    form.querySelector('button[type="submit"]').disabled = target.value === (state.folderAction.folder.parent || '');
  }
  if (state.dialog === 'file-selection' && target.name === 'filing_mode') {
    state.filing.mode = target.value;
    refreshDialog();
    form.elements.filing_mode.focus();
    return;
  }
  if (state.dialog === 'file-selection' && target.name === 'destination') {
    state.filing.destination = target.value;
  }
  if (state.dialog === 'sync-review' && target.name.startsWith('conflict-')) {
    state.syncChoices[target.name.slice('conflict-'.length)] = target.value;
    const fields = state.syncStatus.issue?.fields || [];
    form.querySelector('[data-desktop="apply-sync-review"]').disabled = fields.some(({ id }) => !state.syncChoices[id]);
  }
  if (target.name === 'appearance') setAppearance(target.value);
  if (target.name === 'citation_auto') {
    localStorage.setItem(citationAutoPreference, target.checked ? 'enabled' : 'disabled');
    void hydrateCitationMetrics();
  }
  if (target.name === 'bibliography_scope') state.bibliographyScope = target.value;
  if (target.id === 'bibliography-import-file') void previewBibliography(target.files[0]);
  if (target.name === 'bibliography_import_collection') state.bibliographyImportDraft.collection = target.value;
  if (target.id === 'related-group') {
    state.related.group = target.value;
    refreshDialog();
    form.querySelector('#related-group')?.focus();
  }
  if (target.name === 'pdf_collection') state.localImport.collection = target.value;
  if (target.name === 'agent_enabled') {
    state.agent.draft.enabled = target.checked;
    for (const [name, permission] of [['agent_write', 'allowNoteCreation'], ['agent_projects', 'allowProjectProposals']]) {
      const field = form.elements[name];
      field.disabled = !target.checked;
      if (field.disabled) {
        field.checked = false;
        state.agent.draft[permission] = false;
      }
    }
  }
  if (target.name === 'agent_write') state.agent.draft.allowNoteCreation = target.checked;
  if (target.name === 'agent_projects') state.agent.draft.allowProjectProposals = target.checked;
  if (target.name === 'shared_collection') {
    if (target.checked) state.agent.draft.collectionIds.add(target.value);
    else state.agent.draft.collectionIds.delete(target.value);
  }
  if (['agent_enabled', 'agent_write', 'agent_projects', 'shared_collection'].includes(target.name)) updateAgentSummary();
  if (target.id === 'mcp-client') {
    state.agent.client = target.value;
    const field = form.querySelector('#mcp-config-text');
    field.value = clientConfig(state.agent.setup, state.agent.client);
    field.rows = target.value === 'claude-desktop' ? 5 : 2;
    form.querySelector('#mcp-config-hint').textContent = clientSetupHint(state.agent.setup.platform, state.agent.client);
  }
  if (target.id === 'sync-kind') {
    state.syncDraft.kind = target.value;
    state.syncDraft.reconnect = false;
    state.dialogError = '';
    refreshDialog();
    form.querySelector('#sync-kind').focus();
    if (target.value === 'rclone') listRemotes(state.syncDraft);
  }
  if (target.name === 'sync_automatic') {
    state.syncDraft.automatic = target.checked;
    disableSyncNow();
  }
  if (target.name === 'bibliography_format' && state.dialog === 'export') {
    state.exportDraft.format = target.value;
    refreshDialog();
    form.elements.bibliography_format.focus();
  }
  if (target.name === 'bibliography_style' && state.dialog === 'export') {
    state.exportDraft.style = target.value;
    localStorage.setItem('prometheia.citation.style', target.value);
  }
  if (target.id === 'citation-syntax') state.citation.syntax = target.value;
  if (target.id === 'citation-style') {
    state.citation.style = target.value;
    localStorage.setItem('prometheia.citation.style', target.value);
    refreshDialog();
    form.querySelector('#citation-style').focus();
  }
});
root.addEventListener('input', ({ target, isComposing }) => {
  if (isComposing) return;
  if (target.id === 'research-group-query' && state.filter === 'research-map') {
    state.groupDraft.query = target.value;
    loadGroups(state.groupDraft, 150);
    return;
  }
  if (target.id === 'pdf-query') {
    queueSearch(state.reader, target.value);
    return;
  }
  if (target.id !== 'desktop-query') return;
  if (pdfMode()) {
    state.query = target.value;
    void researchFlow.queuePdfSearch();
    return;
  }
  const leavingResearch = ['projects','duplicates'].includes(state.filter);
  const previousQuery = state.query;
  const previousItems = leavingResearch ? null : visibleReferences();
  state.query = target.value;
  if (leavingResearch) state.filter = 'library';
  queueUnifiedSearch();
  const items = visibleReferences();
  const selected = state.selected;
  if (!items.some(item => item.id === selected)) state.selected = items[0]?.id;
  if (!state.selected || leavingResearch) inspectorOpen = false;

  if (leavingResearch) {
    const { selectionStart, selectionEnd, selectionDirection } = target;
    render('#desktop-query');
    root.querySelector('#desktop-query').setSelectionRange(selectionStart, selectionEnd, selectionDirection);
    return;
  }
  if (items === previousItems && selected === state.selected
      && Boolean(previousQuery) === Boolean(state.query)
      && Boolean(previousQuery.trim()) === Boolean(state.query.trim())) {
    window.scrollTo(0, 0);
    return;
  }
  // Update the results without replacing the input under the user's caret.
  const content = root.querySelector('.workspace-content');
  const heading = content.querySelector('h1').textContent;
  content.innerHTML = referenceList(heading, items, currentSearch());
  if (!state.query) refreshReadingPreview();
  if (state.selection) paintSelection();
  window.scrollTo(0, 0);
  if (selected !== state.selected) updateReferenceInspector();
});
root.addEventListener('click', event => {
  const checkbox = event.target;
  if (!state.selection || !checkbox.matches('input[type="checkbox"]')) return;
  const items = visibleReferences();
  if (checkbox.dataset.selectReference) {
    const id = checkbox.dataset.selectReference;
    const affected = event.shiftKey ? selectionRange(items, state.selectionAnchor, id) : [id];
    for (const reference of affected) {
      if (checkbox.checked) state.selection.add(reference);
      else state.selection.delete(reference);
    }
    state.selectionAnchor = id;
  } else return;
  paintSelection();
});
root.addEventListener('submit', event => {
  const editor = event.target;
  const reader = state.reader;
  if (!reader?.pdf || !editor.matches('.reader-page-form')) return;
  event.preventDefault();
  const page = editor.elements.page.valueAsNumber;
  if (!Number.isSafeInteger(page) || page < 1 || page > reader.pdf.numPages) return;
  if (page === reader.page) {
    closePageEditor(editor);
    editor.previousElementSibling.focus();
  } else {
    changePage(reader, page);
    refreshReaderPage(reader, '.reader-page-status');
  }
});
root.addEventListener('focusout', ({ target, relatedTarget }) => {
  const editor = target.closest('.reader-page-form');
  if (editor && relatedTarget && !editor.contains(relatedTarget)) closePageEditor(editor);
});
function openReaderPageAtEdge(reader, page, fromBottom) {
  changePage(reader, page, true);
  if (fromBottom) {
    reader.scroll.y = 1;
    saveReadingPosition(reader);
  }
}

function applyReaderZoom(reader, level, focus, point) {
  const page = root.querySelector('.pdf-page[data-painted="true"]');
  if (page && point) {
    const bounds = page.getBoundingClientRect();
    const fraction = (offset, start, size) => Math.max(0, Math.min(1, (offset - start) / size));
    reader.zoomAnchor = { page: reader.page, clientX: point.clientX, clientY: point.clientY,
      x: fraction(point.clientX, bounds.left, bounds.width), y: fraction(point.clientY, bounds.top, bounds.height) };
  }
  reader.autoCompactFit = false;
  reader.zoomPinned = true;
  reader.fit = null;
  reader.zoom = level;
  saveReadingPosition(reader);
  render(focus, { revealMatch: false });
}

function readerPageKey(event) {
  const reader = state.reader;
  const { key, target } = event;
  const pageKey = key === 'PageDown' || key === 'PageUp';
  const horizontal = key === 'ArrowLeft' || key === 'ArrowRight';
  const vertical = key === 'ArrowUp' || key === 'ArrowDown';
  if (!reader?.pdf || reader.outline?.open || reader.clipRegion || event.defaultPrevented ||
      event.ctrlKey || event.metaKey || event.altKey || (event.shiftKey && key !== ' ') ||
      (!pageKey && !horizontal && !vertical && ![' ', 'Home', 'End'].includes(key)) ||
      target.closest?.('input, textarea, select, [contenteditable], .reader-notes, .reader-page-form, .pdf-internal-link') ||
      !document.getSelection()?.isCollapsed) return false;

  const stageSelector = '#pdf-reading-area';
  const stage = root.querySelector(stageSelector);
  if (!stage || (!pageKey && !horizontal && !stage.contains(target))) return false;
  event.preventDefault();
  if (stage.firstElementChild?.dataset.painted !== 'true') return true;
  stage.focus({ preventScroll: true });

  const viewport = readerScrollViewport(stage);
  const end = Math.max(0, viewport.maxY);
  const direction = ['PageUp', 'ArrowUp', 'ArrowLeft'].includes(key) || (key === ' ' && event.shiftKey) ? -1 : 1;
  if (horizontal) {
    const next = reader.page + direction;
    if (!event.repeat && next >= 1 && next <= reader.pdf.numPages) {
      changePage(reader, next, true);
      refreshReaderPage(reader, stageSelector, false);
    }
  } else if (key === 'Home' || key === 'End') {
    const last = key === 'End';
    const page = last ? reader.pdf.numPages : 1;
    if (page === reader.page) stage.scrollTop = last ? end : 0;
    else {
      openReaderPageAtEdge(reader, page, last);
      refreshReaderPage(reader, stageSelector, false);
    }
  } else {
    const top = Math.max(0, Math.min(end, viewport.top));
    const atEdge = direction > 0 ? end - top <= 2 : top <= 2;
    if (!atEdge) {
      const step = vertical ? 48 : Math.max(1, Math.floor(viewport.height * .9));
      stage.scrollTop = Math.max(0, Math.min(end, top + direction * step));
    } else {
      const next = reader.page + direction;
      if (!event.repeat && next >= 1 && next <= reader.pdf.numPages) {
        openReaderPageAtEdge(reader, next, direction < 0);
        refreshReaderPage(reader, stageSelector, false);
      }
    }
  }
  return true;
}

function turnAtPageEdge(event) {
  const reader = state.reader;
  const stage = event.currentTarget;
  if (!reader?.pdf || dialog.open || reader.clipRegion || event.buttons || event.altKey ||
      Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
  if (event.ctrlKey || event.metaKey) {
    event.preventDefault();
    const level = adjacentReaderZoom(reader, event.deltaY < 0 ? 1 : -1);
    if (level && stage.firstElementChild?.dataset.painted === 'true' &&
        event.timeStamp - (reader.lastWheelZoom ?? -Infinity) >= 90) {
      reader.lastWheelZoom = event.timeStamp;
      readerWheel = null;
      applyReaderZoom(reader, level, undefined, event);
    }
    return;
  }
  if (event.shiftKey) return;
  const direction = Math.sign(event.deltaY);
  const sameBurst = readerWheel?.attachment === reader.file.id &&
    readerWheel.page === reader.page && readerWheel.direction === direction &&
    event.timeStamp - readerWheel.time < 170;
  if (sameBurst && readerWheel.turned) {
    // Let the new page settle before applying the next wheel gesture.
    event.preventDefault();
    readerWheel.time = event.timeStamp;
    return;
  }
  const atEdge = direction > 0 ? stage.scrollHeight - stage.scrollTop - stage.clientHeight <= 2 :
    stage.scrollTop <= 2;
  const next = reader.page + direction;
  if (!atEdge || next < 1 || next > reader.pdf.numPages ||
      stage.firstElementChild?.dataset.painted !== 'true' ||
      !document.getSelection()?.isCollapsed) {
    readerWheel = null;
    return;
  }
  const scale = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16 :
    event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? stage.clientHeight : 1;
  const distance = (sameBurst ? readerWheel.distance : 0) + Math.abs(event.deltaY * scale);
  readerWheel = { attachment: reader.file.id, page: reader.page, direction, time: event.timeStamp, distance, turned: false };
  if (distance < 32) return;
  event.preventDefault();
  openReaderPageAtEdge(reader, next, direction < 0);
  readerWheel.page = next;
  readerWheel.turned = true;
  refreshReaderPage(reader, undefined, false);
}
root.addEventListener('change', ({ target }) => {
  if (target.id === 'reader-attachment' && state.reader && target.value !== state.reader.file.id) {
    void startPdf(target.value, undefined, '#reader-attachment', undefined, false, state.reader.origin);
  }
  if (target.id === 'pdf-zoom' && state.reader) {
    const reader = state.reader;
    reader.autoCompactFit = false;
    reader.zoomPinned = true;
    reader.fit = ['page', 'width'].includes(target.value) ? target.value : null;
    if (!reader.fit) reader.zoom = Number(target.value);
    reader.drawnZoom = undefined;
    saveReadingPosition(reader);
    render('#pdf-zoom');
  }
  if (target.id === 'research-project') researchFlow.loadProject(Number(target.value)).catch(reportError);
  if (target.id === 'pdf-collection-scope') {
    state.pdfSearch.collection = target.value || null;
    void researchFlow.queuePdfSearch(true);
  }
  if (target.id === 'pdf-match-mode') {
    state.pdfSearch.matchMode = target.value;
    void researchFlow.queuePdfSearch(true);
  }
  if (target.id === 'stats-scope') {
    state.statsScope = target.value || null;
    void loadStatsTopics();
    root.querySelector('#stats-scope')?.focus();
    return;
  }
  if (target.id === 'map-scope') {
    const collection = state.library.collections.find(row => row.id === target.value);
    const previous = state.groupDraft;
    state.groupDraft = { ...groupDraft(collection, previous.kind, previous.query), view: previous.view, showAll: previous.showAll };
    mapPaperTitles(state.groupDraft);
    render('#map-scope');
    loadGroups(state.groupDraft);
    return;
  }
  if (target.id === 'desktop-collection') {
    selectFilter(target.value);
    root.querySelector('#desktop-collection')?.focus();
  }

});
document.addEventListener('selectionchange', () => {
  const actions = root.querySelectorAll('[data-desktop="add-highlight"], [data-desktop="clip-text"]');
  if (actions.length) {
    const selected = selectionForReader();
    for (const action of actions) action.disabled = !selected;
  }
});
root.addEventListener('pointerdown', event => {
  if (event.target.closest('[data-desktop="add-highlight"]:not(:disabled),[data-desktop="clip-text"]:not(:disabled)') ||
      (event.target.closest('[data-desktop="new-note"]') && selectionForReader())) event.preventDefault();
});
document.addEventListener('keydown', event => {
  if (event.isComposing || event.keyCode === 229 || dialog.open) return;
  if (event.key === 'F1' && !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey) {
    event.preventDefault();
    openDialog('keyboard-shortcuts');
    return;
  }
  if (event.key === 'Escape' && state.reader?.outline?.open) {
    event.preventDefault();
    dismissReaderContents(state.reader, true);
    return;
  }
  if (event.key === 'Escape' && event.target.closest?.('.reader-page-form')) {
    event.preventDefault();
    const editor = event.target.closest('.reader-page-form');
    closePageEditor(editor);
    editor.previousElementSibling.focus();
    return;
  }
  if (event.key === 'Escape' && event.target.closest?.('#reader-annotations')) {
    event.preventDefault();
    root.querySelector('[data-desktop="close-annotations"]')?.click();
    return;
  }
  const command = (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;
  const reader = state.reader;
  if (reader?.pdf && !reader.clipRegion && !reader.outline?.open &&
      (event.ctrlKey || event.metaKey) && !event.altKey && ['+', '=', '-', '0'].includes(event.key) &&
      !event.target.closest?.('input, textarea, select, [contenteditable], .reader-notes')) {
    event.preventDefault();
    const level = event.key === '0' ? 1 : adjacentReaderZoom(reader, event.key === '-' ? -1 : 1);
    if (level && (reader.fit || level !== reader.zoom)) applyReaderZoom(reader, level);
    return;
  }
  if (command && event.key.toLowerCase() === 'k') {
    event.preventDefault();
    if (state.reader) leaveReader('#desktop-query', false);
    if (!root.querySelector('#desktop-query')) selectFilter('library');
    const search = root.querySelector('#desktop-query');
    search?.focus();
    search?.select();
    return;
  }
  if (state.tabs.length) {
    const focusedTab = event.target.closest?.('[data-desktop="activate-tab"]');
    const digit = Number(/^Digit([1-9])$/.exec(event.code)?.[1] ||
      (/^[1-9]$/.test(event.key) ? event.key : 0));
    const direct = command && digit ? state.tabs[digit === 9 ? state.tabs.length - 1 : digit - 1] : null;
    if (direct) {
      event.preventDefault();
      if (state.reader !== direct) void startPdf(direct.file.id, undefined, activeTabSelector);
      else root.querySelector(activeTabSelector)?.focus();
      return;
    }
    if (focusedTab && event.key === 'Delete' && !event.repeat &&
        !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey) {
      event.preventDefault();
      closeTab(focusedTab.dataset.value);
      return;
    }
    const cycle = (event.key === 'Tab' || event.code === 'Tab') && event.ctrlKey && !event.altKey && !event.metaKey;
    const move = focusedTab && !event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey &&
      ['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key);
    if (cycle || move) {
      event.preventDefault();
      const { tabs, reader } = state;
      const index = cycle ? tabs.indexOf(reader) : tabs.findIndex(tab => tab.file.id === focusedTab.dataset.value);
      const backwards = cycle ? event.shiftKey : event.key === 'ArrowLeft';
      const next = event.key === 'Home' ? 0 : event.key === 'End' ? tabs.length - 1 :
        index < 0 ? (backwards ? tabs.length - 1 : 0) : (index + (backwards ? -1 : 1) + tabs.length) % tabs.length;
      if (reader !== tabs[next]) void startPdf(tabs[next].file.id, undefined, activeTabSelector);
      else root.querySelector(activeTabSelector)?.focus();
      return;
    }
  }
  if (state.reader?.pdf && command && event.key.toLowerCase() === 'f') {
    event.preventDefault();
    state.reader.find.open = true;
    updateReaderFind(state.reader, '#pdf-query');
    return;
  }
  if (event.target.id === 'pdf-query' && event.key === 'Enter' && !state.reader.find.running) {
    event.preventDefault();
    goToMatch(state.reader, state.reader.find.index + (event.shiftKey ? -1 : 1));
    updateReaderFind(state.reader);
    return;
  }
  if (event.key === 'Escape' && state.reader?.clipRegion) {
    event.preventDefault();
    researchFlow.clearRegion();
    return;
  }
  if (event.key === 'Escape' && state.reader?.find.open) {
    event.preventDefault();
    resetSearch(state.reader);
    return;
  }
  if (readerPageKey(event)) return;
  if (!state.reader) {
    if (event.key === 'Escape' && inspectorVisible() && (compactLibrary.matches
      ? root.querySelector('#reference-details.is-open') : event.target.closest?.('#reference-details'))) {
      event.preventDefault();
      closeInspector();
      return;
    }
    if (command && !event.altKey && event.key.toLowerCase() === 'i' && root.querySelector('#reference-details h2')) {
      event.preventDefault();
      focusInspector();
      return;
    }
    if (event.key === 'Escape' && state.selection) {
      event.preventDefault();
      resetSelection();
      render('.paper-row[data-active-row]');
      return;
    }
    if (event.target.matches('.paper-row') && command && !event.altKey && event.key.toLowerCase() === 'a') {
      event.preventDefault();
      selectAllPapers();
      return;
    }
    if (event.target.matches('.paper-row') && command && event.key === ' ') {
      event.preventDefault();
      selectPaper(event.target.dataset.value, event);
      return;
    }
    if (event.target.matches('.paper-row') && !event.altKey && !event.ctrlKey && !event.metaKey &&
        ['ArrowUp', 'ArrowDown'].includes(event.key)) {
      const items = visibleReferences();
      const index = items.findIndex(item => item.id === event.target.dataset.value);
      const step = event.key === 'ArrowUp' ? -1 : 1;
      const next = index + step;
      event.preventDefault();
      if (index >= 0 && items[next]) {
        if (Math.floor(next / REFERENCES_PER_PAGE) !== Math.floor(index / REFERENCES_PER_PAGE)) window.scrollTo(0, 0);
        if (event.shiftKey) selectPaper(items[next].id, event);
        else {
          resetSelection();
          state.selected = items[next].id;
          render('.paper-row[data-active-row]');
        }
      }
      return;
    }
    const paperRow = command && event.key === 'Enter' && !state.selection && event.target.closest?.('.paper-row');
    if (paperRow) {
      event.preventDefault();
      openReferencePdf(paperRow.dataset.value).catch(reportError);
      return;
    }
    const slash = event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey &&
      !event.target.matches('input, textarea, select, [contenteditable]');
    if (slash) {
      event.preventDefault();
      if (!root.querySelector('#desktop-query')) selectFilter('library');
      root.querySelector('#desktop-query')?.focus();
      return;
    }
  }
  if (event.key === 'Enter' && event.target.id === 'desktop-query') {
    event.preventDefault();
    if (pdfMode()) {
      const first = root.querySelector('[data-desktop="open-pdf-hit"]');
      if (first) researchFlow.controls('open-pdf-hit', first).catch(reportError);
      return;
    }
    const item = visibleReferences()[0];
    const file = item && preferredPdf(item);
    if (file) startPdf(file.id);
    else if (unifiedSearch()) {
      const first = root.querySelector('[data-desktop="open-pdf-hit"]');
      if (first) researchFlow.controls('open-pdf-hit', first).catch(reportError);
    }
  }
});
let resizeTimer;
const libraryScrollbarTimers = new WeakMap();
document.addEventListener('scroll', event => {
  const library = root.firstElementChild;
  if (!library?.classList.contains('desktop-library')) return;
  const pane = event.target === document ? document.scrollingElement : event.target;
  if (pane !== document.documentElement && !pane.matches?.('.desktop-library > .inspector')) return;
  pane.classList.add('is-scrolling');
  clearTimeout(libraryScrollbarTimers.get(pane));
  libraryScrollbarTimers.set(pane, setTimeout(() => {
    pane.classList.remove('is-scrolling');
    libraryScrollbarTimers.delete(pane);
  }, 650));
}, { capture: true, passive: true });
window.addEventListener('scroll', scheduleReaderScrollSave, { passive: true });
window.addEventListener('pagehide', () => rememberScroll(state.reader));
compactReader.addEventListener('change', () => {
  const reader = state.reader;
  annotationsOpen = loadAnnotationsPreference();
  if (!reader) return;
  rememberScroll(reader);
  if (!annotationsOpen && reader.clipRegion) researchFlow.clearRegion();
  adaptReaderView(reader);
  render(undefined, { preservePosition: false, revealMatch: false });
});
window.addEventListener('resize', () => {
  clearTimeout(resizeTimer);
  if (!state.reader?.pdf || dialog.open) return;
  resizeTimer = setTimeout(() => {
    if (!dialog.open) repaintReaderPage(state.reader);
  }, 120);
});
render();
refreshLibrary().catch(error => {
  state.error = `Could not open your library: ${error.message || error}`;
  render();
}).then(async restoreActive => {
  if (state.ready && !state.error) {
    requestAnimationFrame(() => requestAnimationFrame(() => {
      void desktop.reportDesktopReady().catch(() => {});
    }));
  }
  await desktop.onDesktopIntent(desktopIntents.request);
  const handled = await desktopIntents.request();
  if (!handled && restoreActive && !state.reader && !dialog.open) await startPdf(restoreActive);
}).catch(reportError)
  .then(() => desktop.syncStatus()).then(status => {
  setSyncStatus(status);
  if (status.target && status.automatic) syncLibrary(false);
}).catch(() => {});

async function refreshAgentProposalCount() {
  if (!state.ready || state.reader || state.filter !== 'projects' || dialog.open) return;
  const count = await desktop.research({ type: 'agentProposalCount' });
  if (Number.isSafeInteger(count) && count !== state.research.proposalCount && !state.reader && state.filter === 'projects' && !dialog.open) {
    state.research.proposalCount = count;
    render();
  }
}

let checkingAgentNotes = false;
async function refreshAgentNotes() {
  if (!state.ready || state.busy || dialog.open || checkingAgentNotes) return;
  checkingAgentNotes = true;
  try {
    const latest = await desktop.latestAgentNote();
    if (latest !== state.library.latestAgentNote && !state.busy && !dialog.open) await refreshLibrary();
  } finally {
    checkingAgentNotes = false;
  }
}
const canDropPdfs = paths => state.ready && !state.reader && !state.busy && !dialog.open &&
  Array.isArray(paths) && paths.some(path => /\.pdf$/i.test(path));
desktop.onLocalPdfDrop(
  paths => { dropTarget.hidden = !canDropPdfs(paths); },
  paths => { if (canDropPdfs(paths)) openLocalPdfImport(paths); },
).catch(reportError);

window.addEventListener('focus', () => {
  refreshAgentNotes().catch(reportError);
  refreshAgentProposalCount().catch(reportError);
});
dialog.addEventListener('close', () => {
  if (dialog.open) return;
  if (state.dialog === 'bibliography-import') state.bibliographyImportDraft = null;
  if (state.dialog === 'paper-removal') state.referenceRemoval = null;
  if (state.dialog === 'arxiv-batch') state.arxivBatch = null;
  if (['move-folder', 'rename-folder', 'delete-folder'].includes(state.dialog)) state.folderAction = null;
  if (state.dialog === 'edit') state.editDraft = null;
  if (state.dialog === 'export') state.exportDraft = null;
  if (state.dialog === 'bibliography' && state.filter === 'projects') render();
  if (!root.contains(document.activeElement) && !readingUndo.contains(document.activeElement) && !document.activeElement?.closest('.context-menu')) restoreFocus(root, dialogOpener, workspaceFocus);
  dialogOpener = null;
  desktopIntents.resume();
  refreshAgentNotes().catch(reportError);
});

window.setInterval(() => {
  if (state.syncStatus?.target && state.syncStatus.automatic) syncLibrary(false);
}, 5 * 60 * 1000);
