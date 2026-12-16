import { icon } from './icons.js';
import { noteHtml } from './desktop.js';

export const escape = text => String(text ?? '').replace(/[&<>"']/g, char =>
  ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[char]);
export const button = (action, label, glyph, css = 'secondary', attributes = '') =>
  `<button type="button" class="${css}" data-desktop="${action}" ${attributes}>${glyph ? icon(glyph) : ''}${label}</button>`;
export const value = item => `data-value="${escape(item)}"`;
export const quiet = message => `<p class="muted">${escape(message)}</p>`;
export const annotationPage = annotation => Number.isSafeInteger(annotation.position?.pageIndex) ? annotation.position.pageIndex + 1 : null;

export function noteBody(note) {
  return note.plainText == null ? noteHtml(note.html) : `<p class="plain-note">${escape(note.plainText)}</p>`;
}

export function importedNotes(notes, available, deferBodies) {
  const availableIds = new Set(available.map(file => file.id));
  return `<section class="detail-section reader-note-section"><div class="section-actions"><h3>Notes</h3>
    ${button('new-note', 'Add note', 'plus', 'secondary small-button')}</div>
    ${deferBodies && notes.length ? '<p class="muted" role="status" data-note-loading>Loading notes…</p>' : ''}
    ${notes.map(note => `<article class="imported-note">
      <div class="section-actions"><strong>${escape(note.title || 'Untitled note')}</strong>
      ${button('edit-note', icon('edit', 15), '', 'icon-button small-icon',
        `${value(note.id)} aria-label="Edit note: ${escape(note.title || 'Untitled note')}"`)}</div>
      ${note.id.startsWith('local:agent:') ? '<p class="agent-note-origin">Added by an agent</p>' : ''}
      ${deferBodies ? `<div data-note-body="${escape(note.id)}"></div>` : `<div>${noteBody(note)}</div>`}
      ${availableIds.has(note.attachment) && annotationPage(note) ? button('open-file', 'Go to page ' + annotationPage(note), 'arrow',
        'secondary small-button', `${value(note.attachment)} data-passage="${escape(note.id)}" data-page="${annotationPage(note)}"`) : ''}
    </article>`).join('')}</section>`;
}

export function annotationsPanel(annotations, available, heading = true) {
  if (!annotations.length) return '';
  const availableIds = new Set(available.map(file => file.id));
  const rows = [...annotations].sort((a, b) => (annotationPage(a) || 0) - (annotationPage(b) || 0) ||
    a.sortIndex.localeCompare(b.sortIndex));
  return `<section class="detail-section annotation-preview">
    ${heading ? `<h3>Annotations <span>${annotations.length}</span></h3>` : ''}
    ${rows.map(row => {
      const editable = row.kind === 1 || row.kind === 5;
      const label = `<span>${escape(row.text || row.comment || 'Annotation')}</span>
        ${row.text && row.comment ? `<span class="annotation-comment">${escape(row.comment)}</span>` : ''}
        <small>${row.pageLabel ? 'Page ' + escape(row.pageLabel) : 'Open source page'}</small>`;
      return `<article class="annotation-entry">
        ${availableIds.has(row.attachment) && annotationPage(row)
          ? button('open-file', label, '', 'annotation-link', `${value(row.attachment)} data-passage="${escape(row.id)}" data-page="${annotationPage(row)}"`)
          : `<div class="annotation-link">${label}</div>`}
        ${editable ? button('edit-highlight', icon('edit', 15), '', 'icon-button small-icon',
          `${value(row.id)} aria-label="Edit highlight"`) : ''}
      </article>`;
    }).join('')}
  </section>`;
}

export function readerTabs(tabs, active) {
  if (!tabs.length) return '';
  return `<div class="reader-tabs" role="group" aria-label="Open documents" aria-keyshortcuts="Control+Tab Control+Shift+Tab">${tabs.map((reader, index) => {
    const sharedTitle = reader.item.attachments.filter(file => file.available).length > 1;
    const title = escape(sharedTitle ? reader.file.filename || reader.file.title || reader.item.title : reader.item.title);
    const description = sharedTitle ? `${escape(reader.item.title)} · ${title}` : title;
    const numbers = [index < 8 ? index + 1 : null, index === tabs.length - 1 ? 9 : null].filter(Boolean);
    const shortcuts = numbers.map(number => `Control+${number} Meta+${number}`).join(' ');
    const current = reader === active;
    return `<div class="reader-tab ${current ? 'active' : ''}">
      ${button('activate-tab', `<span>${title}</span>`, 'paper', 'reader-tab-label',
        `${value(reader.file.id)} title="${description}" aria-pressed="${current}" ${shortcuts ? `aria-keyshortcuts="${shortcuts}"` : ''}`)}
      ${button('close-tab', icon('close', 14), '', 'icon-button close-tab',
        `${value(reader.file.id)} aria-label="Close ${title}" aria-keyshortcuts="Delete"`)}
    </div>`;
  }).join('')}</div>`;
}

export function searchStatus(find) {
  if (find.error) return 'Could not search this document';
  if (!find.query.trim()) return '';
  if (find.running) return 'Finding…';
  return find.hits.length ? `${find.index + 1} of ${find.hits.length}` : 'No matches';
}

export function readerPageStatus({ page, pdf, labels }) {
  if (!pdf) return 'PDF';
  const label = labels?.[page - 1];
  return `Page ${page} of ${pdf.numPages}${label && label !== String(page) ? ' · ' + label : ''}`;
}

export function readerAnnotations(reader, deferNoteBodies) {
  const { item, file } = reader;
  const annotations = item.annotations.filter(annotation => annotation.attachment === file.id);
  return `${annotationsPanel(annotations, [file], false)}
    ${importedNotes(item.notes.filter(note => !note.attachment || note.attachment === file.id), [file], deferNoteBodies)}`;
}

export const readerZoomLevels = [.75, 1, 1.25, 1.5, 1.75, 2];

export function adjacentReaderZoom(reader, direction) {
  const scale = reader.fit ? reader.drawnZoom : reader.zoom;
  return direction < 0
    ? readerZoomLevels.findLast(level => level < scale - .001)
    : readerZoomLevels.find(level => level > scale + .001);
}

function contentsList(entries, expanded) {
  return `<ul class="reader-contents-list">${entries.map(entry => {
    const open = expanded.has(entry.id);
    return `<li><div class="reader-contents-row">
      ${entry.children.length ? button('expand-contents', icon('right', 14), '', 'icon-button contents-disclosure',
        `${value(entry.id)} aria-expanded="${open}" aria-label="Subsections of ${escape(entry.title)}"`) : ''}
      ${entry.link ? button('open-contents-section', escape(entry.title), '', 'contents-section', value(entry.id))
        : `<span class="contents-section">${escape(entry.title)}</span>`}
      </div>${open ? contentsList(entry.children, expanded) : ''}</li>`;
  }).join('')}</ul>`;
}

export function readerContents(outline) {
  if (!outline?.open) return '';
  const status = outline.loading ? 'Loading contents…' : outline.selection ? 'Opening section…' : outline.error;
  const empty = !status && !outline.entries?.length ? 'This PDF has no table of contents.' : '';
  return `<div class="reader-contents-header">
    <h2 id="pdf-contents-heading" tabindex="-1">Contents</h2>
    ${button('close-contents', icon('close', 16), '', 'icon-button', 'aria-label="Close contents"')}
  </div>
  ${status || empty ? `<p class="reader-contents-status" role="status">${escape(status || empty)}</p>` : ''}
  ${outline.entries?.length ? contentsList(outline.entries, outline.expanded) : ''}
  ${outline.error && outline.entries === undefined
    ? button('retry-contents', 'Try again', '', 'secondary small-button') : ''}`;
}

export function readerView(reader, tabs, deferNoteBodies, annotationsOpen) {
  const { item, file, page, pdf, zoom, fit, error, find } = reader;
  const pageStatus = escape(readerPageStatus(reader));
  const annotationCount = item.annotations.filter(annotation => annotation.attachment === file.id).length;
  const attachments = item.attachments.filter(attachment => attachment.available);
  const filename = attachment => attachment.filename || attachment.title || 'PDF';
  const control = (action, glyph, label, disabled, shortcut = '') =>
    button(action, icon(glyph), '', 'icon-button',
      `aria-label="${label}" title="${label}${shortcut ? ` (${shortcut})` : ''}" ${disabled ? 'disabled' : ''}`);
  return `<div class="reader-shell desktop-reader${annotationsOpen ? '' : ' annotations-collapsed'}">
    ${readerTabs(tabs, reader)}
    <div class="reader-chrome"><header class="reader-top">
      ${button('back', reader.origin?.label || 'Library', 'back', 'secondary reader-back')}
      <div class="reader-title"><strong>${escape(item.title)}</strong>
        ${attachments.length > 1 ? `<select id="reader-attachment" aria-label="PDF attachment" title="${escape(filename(file))}">
          ${attachments.map(attachment => `<option value="${escape(attachment.id)}"
            ${attachment.id === file.id ? 'selected' : ''}>${escape(filename(attachment))}</option>`).join('')}
        </select>` : `<small>${escape(filename(file))}</small>`}
      </div>
      <div class="reader-controls">
        <div class="reader-tools" role="group" aria-label="Document tools">
          ${control('find', 'search', 'Find in PDF', !pdf)}
          ${button('toggle-contents', icon('contents'), '', 'icon-button',
            `aria-label="PDF contents" title="PDF contents" aria-controls="pdf-contents" aria-expanded="${Boolean(reader.outline?.open)}" ${pdf ? '' : 'disabled'}`)}
          ${control('cite', 'cite', 'Cite this reference', false)}
          ${control('related-papers', 'graph', 'Related papers', false)}
          ${control('rotate-pdf', 'rotate', 'Rotate PDF clockwise', !pdf)}
          ${button('toggle-annotations', `${icon('panel')}<span>Annotations</span>`, '', 'reader-annotations-toggle',
            `aria-label="Annotations and notes" aria-controls="reader-annotations" aria-expanded="${annotationsOpen}" title="Show or hide annotations and notes"`)}
        </div>
        <div class="reader-view-controls">
          <div class="reader-page-controls" role="group" aria-label="Page navigation">
            ${control('previous', 'back', 'Previous page', !pdf || page <= 1, 'Left arrow')}
            ${button('jump-page', pageStatus, '', 'reader-page-status',
              `title="Go to page. ${pageStatus}" aria-label="Go to page. ${pageStatus}" ${pdf ? '' : 'disabled'}`)}
            ${pdf ? `<form class="reader-page-form" hidden>
              <input name="page" type="number" inputmode="numeric" min="1" max="${pdf.numPages}"
                required value="${page}" aria-label="PDF page number" aria-describedby="reader-page-total">
              <span id="reader-page-total">of ${pdf.numPages}</span>
              <button type="submit" class="secondary small-button">Go</button>
            </form>` : ''}
            ${control('next', 'arrow', 'Next page', !pdf || page >= pdf.numPages, 'Right arrow')}
          </div>
          <div class="reader-zoom" role="group" aria-label="Zoom controls">
            ${control('zoom-out', 'minus', 'Zoom out', !pdf || !adjacentReaderZoom(reader, -1), 'Ctrl or Command −')}
            <select id="pdf-zoom" aria-label="PDF zoom" ${pdf ? '' : 'disabled'}>
              <option value="page" ${fit === 'page' ? 'selected' : ''}>Fit page</option>
              <option value="width" ${fit === 'width' ? 'selected' : ''}>Fit width</option>
              ${readerZoomLevels.map(level => `<option value="${level}" ${!fit && level === zoom ? 'selected' : ''}>${Math.round(level * 100)}%</option>`).join('')}
            </select>
            ${control('zoom-in', 'plus', 'Zoom in', !pdf || !adjacentReaderZoom(reader, 1), 'Ctrl or Command +')}
          </div>
        </div>
      </div>
    <div class="reader-find" role="search" ${find.open ? '' : 'hidden'}>
      <label class="search">${icon('search')}<input id="pdf-query" type="text" inputmode="search" aria-label="Find in PDF"
        placeholder="Find in this PDF" value="${escape(find.query)}" ${pdf ? '' : 'disabled'}></label>
      <span class="find-status" role="status">${searchStatus(find)}</span>
      ${control('match-previous', 'back', 'Previous match', !find.hits.length || find.running)}
      ${control('match-next', 'arrow', 'Next match', !find.hits.length || find.running)}
      ${control('highlight-match', 'highlight', 'Highlight current match', true)}
      ${control('close-find', 'close', 'Close search', false)}
    </div>
    </header>
    <nav id="pdf-contents" class="reader-contents" aria-label="PDF contents" ${reader.outline?.open ? '' : 'hidden'}>
      ${readerContents(reader.outline)}
    </nav>
    </div>
    <main id="pdf-reading-area" class="reader-stage" aria-label="PDF reading area"
      ${pdf && !error ? 'tabindex="0" aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown PageUp PageDown Space Shift+Space Home End Control+Equal Control+Minus Control+0 Meta+Equal Meta+Minus Meta+0"' : ''}
      ${fit ? 'data-fit' : ''}>${error ? `<section class="reader-recovery" aria-label="PDF unavailable">
        <h2>This PDF could not open</h2><p class="muted" role="status">${escape(error)}</p>
        <div class="reader-recovery-actions">
          ${button('retry-pdf', 'Retry', 'rotate', 'primary small-button')}
          ${reader.fileMissing ? button('locate-reader-pdf', 'Locate PDF', 'folder', 'secondary small-button') : ''}
        </div></section>` : `<div class="pdf-page" aria-label="PDF page ${page}">${pdf ? '' : '<p class="muted" role="status">Opening PDF…</p>'}</div>`}</main>
    <aside id="reader-annotations" class="reader-notes" aria-label="Annotations and notes" ${annotationsOpen ? '' : 'hidden'}>
      <div class="panel-top"><h2>Annotations <span class="count">${annotationCount}</span></h2>
        ${button('close-annotations', icon('close', 16), '', 'icon-button small-icon', 'aria-label="Close annotations"')}</div>
      <div class="reader-annotate">${button('add-highlight', 'Highlight', 'highlight', 'primary small-button', 'disabled')}
        ${button('clip-text', 'Clip text', 'cite', 'secondary small-button', 'disabled')}
        ${button('clip-region', 'Clip region', 'grid', 'secondary small-button',
          `aria-pressed="${Boolean(reader.clipRegion)}" ${pdf ? '' : 'disabled'}`)}
        ${button('ocr-pdf', reader.ocrRunning ? 'Recognizing text…' : 'Recognize text', 'search', 'secondary small-button',
          `title="Recognize text for library search" ${pdf ? '' : 'disabled'} ${reader.ocrRunning ? 'aria-disabled="true"' : ''}`)}</div>
      ${reader.ocrMessage ? `<div class="reader-ocr-result"><p class="muted" role="status">${escape(reader.ocrMessage)}</p>
        ${reader.ocrSearchable ? button('search-recognized-pdf', 'Search PDFs', 'search', 'secondary small-button') : ''}</div>` : ''}
      <div class="reader-entries">${readerAnnotations(reader, deferNoteBodies)}</div>
    </aside>
  </div>`;
}
