import { button, escape } from './reading-ui.js';

function filename(path) {
  return path.split(/[\\/]/).at(-1) || path;
}

export function localPdfForm(header, draft, collections, busy) {
  const { paths, collection, report } = draft;
  const disabled = busy ? 'disabled' : '';
  if (report) {
    const { added, existing, failures } = report;
    return `${header}
      <dl class="import-results">${[
        ['New PDFs', added], ['Already in library', existing], ['Couldn’t add', failures.length],
      ].map(([label, count]) => `<div><dt>${label}</dt><dd>${count}</dd></div>`).join('')}</dl>
      ${failures.length ? `<ul class="pdf-import-files" aria-label="Files that couldn’t be added">
        ${failures.map(file => `<li><strong>${escape(file.filename)}</strong><small>${escape(file.reason)}</small></li>`).join('')}</ul>` : ''}
      <footer><span></span>${button('close', 'Done', '', 'primary')}</footer>`;
  }
  return `${header}
    <div class="reference-fields pdf-import-fields">
      <label>Destination
        <select name="pdf_collection" ${disabled}>
          <option value="">Library</option>
          ${collections.map(row => `<option value="${escape(row.id)}" ${row.id === collection ? 'selected' : ''}>
            ${'  '.repeat(Math.min(row.depth, 7))}${escape(row.name)}
          </option>`).join('')}
        </select>
      </label>
    </div>
    <ul class="pdf-import-files" aria-label="Selected PDF files">
      ${paths.map(path => `<li>${escape(filename(path))}</li>`).join('')}
    </ul>
    <footer>${button('pick-local-pdfs', 'Change files', 'folder', 'secondary', disabled)}
      <button type="submit" class="primary" ${disabled}>${busy ? 'Adding PDFs…' :
        paths.length === 1 ? 'Add PDF' : `Add ${paths.length} PDFs`}</button></footer>`;
}
