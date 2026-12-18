import { invoke, Resource } from '@tauri-apps/api/core';
import { listen, TauriEvent } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import DOMPurify from 'dompurify';

const emptyRows = Object.freeze([]);
const referenceLists = ['authors', 'creators', 'tags', 'collections', 'attachments', 'notes', 'annotations'];

export async function snapshot() {
  const { fieldValues, authorLists, creatorLists, ...catalog } = await invoke('library_snapshot');
  if (fieldValues) {
    authorLists?.forEach(list => Object.freeze(list));
    creatorLists?.forEach(list => {
      list.forEach(creator => Object.freeze(creator));
      Object.freeze(list);
    });
    for (const reference of catalog.references) {
      for (const name of referenceLists) reference[name] ??= emptyRows;
      if (typeof reference.authors === 'number') reference.authors = authorLists[reference.authors];
      if (typeof reference.creators === 'number') reference.creators = creatorLists[reference.creators];
      if (reference.fields.title === null) reference.fields.title = reference.title;
      if (!fieldValues.length) continue;
      for (const name in reference.fields) {
        const value = reference.fields[name];
        if (typeof value === 'number') reference.fields[name] = fieldValues[value];
      }
    }
  }
  return catalog;
}
export const referenceGithubRepository = reference => invoke('reference_github_repository', { reference });
export const openGithubRepository = url => invoke('open_github_repository', { url });
export const referenceNoteBodies = reference => invoke('reference_note_bodies', { reference });
export const referenceReadingItems = reference => invoke('reference_reading_items', { reference });
export const reportDesktopReady = () => invoke('report_desktop_ready');
export const reportSourceLinkOpened = (attachment, page) => invoke('report_source_link_opened', { attachment, page });
export const relatedPapers = (seedId, connection) => invoke('related_papers', { seedId, connection });
export const citingWorks = input => invoke('citing_works', { input });
export const openOpenAlexWork = id => invoke('open_openalex_work', { id });
export const citationMap = (collection, enrich = false) => invoke('citation_map', { collection, enrich });
export const researchGroups = (kind, query, collection, showAll = false) =>
  invoke('research_groups', { kind, query, collection, showAll });
export const researchGroupPapers = ({ kind, key, collection }) => invoke('research_group_papers', { kind, key, collection });
export const inspectZotero = (source, linkedBase, locations, previousLinkedBase) =>
  invoke('preview_zotero', { source, linkedBase, locations, previousLinkedBase });
export const importZotero = (source, linkedBase, locations, previousLinkedBase) =>
  invoke('import_zotero', { source, linkedBase, locations, previousLinkedBase });
export const importBibliography = (references, collection, preview) => invoke('import_bibliography', { references, collection, preview });
export const selectZotero = () => open({ title: 'Choose Zotero database', filters: [{ name: 'Zotero database', extensions: ['sqlite'] }] });
export const selectLinkedFolder = () => open({ title: 'Choose linked PDF folder', directory: true });
export const selectPdf = (title = 'Add a PDF') => open({ title, filters: [{ name: 'PDF', extensions: ['pdf'] }] });
export const locatePdf = (attachment, path) => invoke('locate_pdf', { attachment, path });
export const attachPdf = (reference, path) => invoke('attach_pdf', { reference, path });
export const fileReferences = (references, collection) => invoke('file_references', { references, collection });
export const moveReferencesBetweenCollections = (references, source, destination) =>
  invoke('move_references_between_collections', { references, source, destination });
export const undoFolderMove = receipt => invoke('undo_folder_move', { receipt });
export const deleteReferences = references => invoke('delete_references', { references });
export const removeReferencesFromCollection = (references, collection) =>
  invoke('remove_references_from_collection', { references, collection });
export const selectLocalPdfs = () => open({
  title: 'Choose PDFs', multiple: true, filters: [{ name: 'PDF', extensions: ['pdf'] }],
});
export const addLocalPdfs = (paths, collection) => invoke('add_local_pdfs', { paths, collection });
export const onLocalPdfDrop = (preview, openDrop) => Promise.all([
  listen(TauriEvent.DRAG_ENTER, ({ payload }) => preview(payload.paths)),
  listen(TauriEvent.DRAG_LEAVE, () => preview([])),
  listen(TauriEvent.DRAG_DROP, ({ payload }) => { preview([]); openDrop(payload.paths); }),
]);
export const addReference = fields => invoke('add_reference', { fields });
export const updateReference = (id, fields) => invoke('update_reference', { id, fields });
export const createCollection = (name, parent) => invoke('create_collection', { name, parent });
export const renameCollection = (folder, name) => invoke('rename_collection', { folder, name });
export const moveCollection = (folder, parent) => invoke('move_collection', { folder, parent });
export const deleteCollection = folder => invoke('delete_collection', { folder });
export const citationMetrics = (input, refresh) => invoke('citation_metrics', { input, refresh });
export const citationBatchMetrics = inputs => invoke('citation_batch_metrics', { inputs });
export const openCrossrefNotice = input => invoke('open_crossref_notice', { input });
export const searchReferenceDois = title => invoke('search_reference_dois', { title });
export async function lookupDoi(input) {
  const { fields, creators, source } = await invoke('lookup_doi', { input });
  if (fields.abstractNote) {
    const fragment = DOMPurify.sanitize(fields.abstractNote.replace(/<\/(?:jats:)?p\s*>/gi, ' '), {
      ALLOWED_TAGS: [], RETURN_DOM_FRAGMENT: true,
    });
    fields.abstractNote = fragment.textContent.replace(/\s+/g, ' ').trim();
  }
  return { fields, creators, source };
}
export const setStar = (id, starred) => invoke('set_star', { id, starred });
export const bibliographyFormats = {
  bibtex: { label: 'BibTeX', extension: 'bib', command: 'save_bibtex' },
  csl: { label: 'CSL-JSON', extension: 'json', command: 'save_csl_json' },
};
export const selectBibliographyExport = (filename, format) => save({
  title: `Export ${format.label}`, defaultPath: filename,
  filters: [{ name: format.label, extensions: [format.extension] }],
});
export const saveBibliography = (path, text, format) => invoke(format.command, { path, text });
export const selectBibtex = (filename = 'references.bib') => save({ title: 'Link a new BibTeX file', defaultPath: filename,
  filters: [{ name: 'BibTeX', extensions: ['bib'] }] });
export const updateLinkedBibtex = (path, text, previous) => invoke('update_linked_bibtex', { path, text, previous });
export function noteHtml(html) {
  return DOMPurify.sanitize(html, {
    ALLOWED_TAGS: ['p', 'div', 'span', 'strong', 'b', 'em', 'i', 's', 'u', 'blockquote', 'br', 'ul', 'ol', 'li', 'code', 'pre', 'sub', 'sup', 'h1', 'h2', 'h3', 'h4', 'table', 'thead', 'tbody', 'tr', 'th', 'td'],
    ALLOWED_ATTR: [],
    ALLOW_DATA_ATTR: false,
  });
}
export async function pdfSource(attachment, preview = false) {
  const bytes = new Uint8Array(await invoke('open_reader_pdf', { attachment, preview }));
  const header = new DataView(bytes.buffer, bytes.byteOffset, 12);
  const length = Number(header.getBigUint64(0, true));
  const initialData = bytes.slice(12);
  if (length === initialData.byteLength) return { initialData, length };

  const resource = new Resource(header.getUint32(8, true));
  let closed = false;
  return {
    initialData, length,
    async read(begin, end) {
      const limit = 4 * 1024 * 1024;
      if (end - begin <= limit) {
        return new Uint8Array(await invoke('read_reader_pdf_range', { resource: resource.rid, begin, end }));
      }
      const bytes = new Uint8Array(end - begin);
      for (let position = begin; position < end; position += limit) {
        bytes.set(await this.read(position, Math.min(end, position + limit)), position - begin);
      }
      return bytes;
    },
    close() {
      if (closed) return Promise.resolve();
      closed = true;
      return resource.close();
    },
  };
}
export const createHighlight = (attachment, pageLabel, placement, content) =>
  invoke('create_highlight', { attachment, pageLabel, placement, content });
export const changeHighlight = (id, content) => invoke('change_highlight', { id, content });
export const removeHighlight = id => invoke('remove_highlight', { id });
export const restoreHighlight = id => invoke('restore_highlight', { id });
export const writeReaderNote = fields => invoke('write_reader_note', fields);
export const removeReaderNote = id => invoke('remove_reader_note', { id });
export const restoreReaderNote = id => invoke('restore_reader_note', { id });
export const agentSetup = () => invoke('agent_setup');
export const saveAgentAccess = (enabled, allowNoteCreation, collectionIds, allowProjectProposals = false, allowPdfDownloads = false) =>
  invoke('set_agent_access', { enabled, allowNoteCreation, allowProjectProposals, allowPdfDownloads, collectionIds });
export const latestAgentNote = () => invoke('latest_agent_note');
export const latestAgentPdfDownload = () => invoke('latest_agent_pdf_download');
export const syncStatus = () => invoke('sync_status');
export const saveSync = (target, automatic) => invoke('configure_sync', { target, automatic });
export const syncNow = (choices = null) => invoke('sync_now', { choices });
export const rcloneRemotes = () => invoke('rclone_remotes');
export const selectSyncFolder = () => open({ title: 'Choose a synced folder', directory: true });
export const selectProjectExportFolder = () => open({ title: 'Choose where to export the project', directory: true });
export const selectBackupFolder = verifying => open({
  title: verifying ? 'Choose a Prometheia backup' : 'Choose where to save the library backup',
  directory: true,
});
export const createLibraryBackup = parent => invoke('create_library_backup', { parent });
export const verifyLibraryBackup = path => invoke('verify_library_backup', { path });
export const selectRestoreParent = () => open({ title: 'Choose where to create the restored library', directory: true });
export const selectLibraryFolder = () => open({ title: 'Choose a Prometheia library folder', directory: true });
export const backupRestoreEligible = () => invoke('backup_restore_eligible');
export const restoreLibraryAsNew = (path, parent) => invoke('restore_library_as_new', { path, parent });
export const openLibraryFolder = path => invoke('open_library_folder', { path });
export const restoreLibraryBackup = path => invoke('restore_library_backup', { path });

export const connectCloud = (details) => invoke('connect_cloud', { details });
export const answerCloud = (answer) => invoke('answer_cloud', { answer });
export const cancelCloud = () => invoke('cancel_cloud');
export const hasGoogleClient = () => invoke('has_google_client');
export const openGoogleSetup = () => invoke('open_google_setup');
export const openGooglePrivacy = () => invoke('open_google_privacy');

export const research = action => invoke('research_action', { action });
export const takeStartupIntent = () => invoke('take_startup_intent');
export const onDesktopIntent = handler => listen('desktop-intent-ready', handler);
export const copyResearch = (text, image = null) => invoke('copy_research_content', { text, image });
