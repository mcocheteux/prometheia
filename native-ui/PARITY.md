# Native preview parity audit

The GPUI candidate targets the shipped Tauri desktop UI at PR #24. This audit records Linux desktop interaction tests, shared service regressions and remaining release verification. The native preview is merged through PR #26 and remains available beside the installed Tauri release.

## Linux desktop verification · December 19, 2026

The desktop tests used an isolated 10,000-reference SQLite fixture with 20 PDFs, synthetic DOI references and a dedicated X11 desktop with a GTK file chooser portal. No user library or cloud credentials were used.

| Workflow | Verification |
| --- | --- |
| Library browsing, folder tree, sort, search, selection, context menus | Native browsing and filtered navigation exercised; shared filing and deletion regression tests pass. Modal overlays now block clicks on underlying rows. |
| Research map and related graphs | All 10,000 papers, 20 directed citation links, 1,001 author groups and 1,000 true co-authorship links checked. Search, connected-only fit, hover and selected labels, browser selection, node connections, group-to-library navigation, related-paper views and source actions exercised. The layout and graph overlap regressions are covered by tests. |
| Zotero migration and reimport | Desktop preview showed three references, three folders, one available PDF and four missing PDFs. Import preserved four Zotero notes and three Zotero annotations. After a missing PDF was restored, preview reported three existing references and one restored PDF. Reimport preserved the reference count and reduced missing PDFs from four to three. |
| Reference editing, DOI and title lookup, GitHub links, arXiv recovery | Reference validation, metadata and citation cache regression tests pass. Live DOI, Crossref, DataCite and OpenAlex citing-work checks passed. MCP arXiv download attached the public 1706.03762 PDF to the isolated test library. |
| BibTeX/RIS import, export, citation formats | Shared Citation.js formatting and native parser tests pass. Linked BibTeX created via the portal and automatically updated after browser capture. External-edit protection and unlink preservation are regression tested. |
| Continuous PDF reader, tabs, zoom, links, contents | PDFium remains the default. Prior paired reader benchmarks and current full-size PDFium raster traces confirm the reader pipeline. Native text selection, highlight creation, note creation, multiline wrapping and saved newlines were exercised. |
| Annotations and imported notes | Shared geometry and editing/deletion/undo regressions pass. Imported HTML is converted to readable text; plain text notes support multiline editing. Rich formatting display differs from Tauri. |
| PDF passage search and indexing | Shared passage paging, match modes, OCR/index failure handling and page-level MCP retrieval tests pass. Per-document OCR and incremental indexing controls are implemented; the native OCR control has not been separately exercised on a scanned PDF. |
| Projects and writing export | Created project, linked folder, clipped image region, displayed preview, opened source rectangle and exported project with Markdown, bibliography and JPEG. Project export uses the shared formatter, preserving scoped PDF source links and stable citation keys. |
| MCP and agent project proposals | Native settings saved an explicit collection scope; MCP found the shared paper and excluded an unshared imported paper. Page retrieval, notes, highlights, note write, project proposal and optional PDF download exercised. Selective approval retained edited evidence and omitted a declined saved search. The source-review round trip preserved unsaved proposal edits. |
| Local folder sync and backups | Selected a real local folder through the desktop portal, synced PDFs and revisions, created and verified a backup, restored it into a new library, checked SQLite integrity and all 20 PDF hashes. Shared offline conflict review and reconnect regression tests pass. |
| WebDAV | Native UI connected to a local authenticated rclone WebDAV service and synced actual files. The explicit two-client authentication/reconnect/disconnect service test also passed. |
| Google Drive, Dropbox, OneDrive | Provider configuration and shared cloud backend are implemented. Live sign-in and sync against personal accounts still require separate verification. |
| Chromium connector and source links | Secondary native invocation delivered a capture to the existing instance and saved the reference, which appeared in linked BibTeX. Exported source links include library ID, PDF page and optional highlight bounds. OS-level registration intentionally stays with the installed Tauri release. |
| Statistics | Scoped totals, publications by decade, recurring topics and author group drill-down were exercised; selecting the imported root folder produced one reference, one author and one available PDF, and clicking the author opened that reference. |
| Cross-platform releases | Linux UI exercised. Windows and macOS binaries, system integration and packaging require separate validation. |

## Automated verification

- 24 native regression tests and 3 explicitly run live metadata tests passed.
- 74 shared library regression tests and 1 explicitly run authenticated WebDAV integration test passed.
- 46 web/Tauri frontend unit tests passed; the Vite production build succeeded.

Live OAuth account verification, OS connector registration, Windows/macOS packaging and additional accessibility and reader-format QA are release validation work. Pinned PDFium runtime preparation now supports both macOS architectures; the native macOS build must still be compiled, tested, signed and notarized on a Mac.
