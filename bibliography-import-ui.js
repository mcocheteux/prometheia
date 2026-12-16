import { button, escape, quiet } from './reading-ui.js';

function sampleReference(row) {
  const author = row.creators.find(person => person.role === 'author') || row.creators[0];
  const name = author && [author.given, author.family].filter(Boolean).join(' ');
  const year = row.fields.date?.match(/\b\d{4}\b/)?.[0];
  const detail = [name, year, row.fields.citationKey].filter(Boolean).join(' · ');
  return `<li><strong>${escape(row.title)}</strong>${detail ? `<small>${escape(detail)}</small>` : ''}</li>`;
}

export function bibliographyImportForm(header, draft, collections, busy) {
  const { filename, references, skipped, preview, report, collection } = draft;
  const disabled = busy ? 'disabled' : '';
  const totals = report || preview;
  const counts = totals ? `<dl class="import-results">${[
    ['New references', totals.added], ['Matching references', totals.existing],
    ...(totals.conflicts ? [['Ambiguous DOI', totals.conflicts]] : []),
    ...(skipped ? [['Missing title', skipped]] : []),
  ].map(([label, count]) => `<div><dt>${label}</dt><dd>${count}</dd></div>`).join('')}</dl>` : '';
  const conflicts = totals?.conflicts ? quiet('Entries with a DOI already on several library records are skipped.') : '';
  if (report) return `${header}<div class="bibliography-import-body">${counts}${conflicts}</div>
    <footer><span></span>${button('close', 'Done', '', 'primary')}</footer>`;
  return `${header}
    <div class="bibliography-import-body">
    ${quiet('Add references from a BibTeX or RIS file. Attach PDFs separately.')}
    <input id="bibliography-import-file" type="file" accept=".bib,.ris,.txt" hidden ${disabled}>
    <div class="desktop-import-source">
      ${button('choose-bibliography', filename ? 'Change file' : 'Choose file', 'folder', 'secondary', disabled)}
      ${filename ? `<span title="${escape(filename)}">${escape(filename)}</span>` : ''}
    </div>
    ${busy ? '<p class="muted" role="status">Working on the bibliography…</p>' : ''}
    ${counts}${conflicts}
    ${preview ? `<div class="reference-fields pdf-import-fields"><label>Destination
      <select name="bibliography_import_collection" ${disabled}><option value="">Library</option>
        ${collections.map(row => `<option value="${escape(row.id)}" ${row.id === collection ? 'selected' : ''}>
          ${'  '.repeat(Math.min(row.depth, 7))}${escape(row.name)}</option>`).join('')}
      </select></label></div>
      <ul class="pdf-import-files" aria-label="Sample references">
      ${references.slice(0, 3).map(sampleReference).join('')}</ul>` : ''}
    </div>
    <footer>${button('change-import-source', 'Change source', 'back', 'secondary', disabled)}
      <button type="submit" class="primary" ${!preview || !preview.added && !preview.existing || busy ? 'disabled' : ''}>
        Import references</button></footer>`;
}
