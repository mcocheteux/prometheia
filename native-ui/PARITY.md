# Native preview parity audit

The GPUI implementation is still awaiting validation. This checklist compares the native interface with the shipped Tauri desktop UI at PR #24. The Rust services are shared. Availability of a service alone does not establish that its equivalent desktop workflow has been tested.

| Workflow | Native preview |
| --- | --- |
| Library browsing, folder tree, sort, search, selection, context menus | Implemented |
| Reference editing, DOI and title lookup, GitHub links, metadata, arXiv PDF recovery | Implemented; live metadata retrieval needs interactive verification |
| Zotero migration, missing-file mapping, linked base and reimport | Implemented using the same migration service; end-to-end migration UI needs broader verification |
| BibTeX/RIS import and PDF drop | Implemented; native bibliography parser is separate from the web parser |
| APA, Harvard, Vancouver, BibTeX, CSL JSON | Shared Citation.js formatting logic, unit-tested |
| Duplicate resolution, individual merge and merged annotations | Shared conservative duplicate rules, unit-tested |
| Continuous PDF reader, tabs, zoom, page jump, rotation, links, contents | PDFium and experimental Hayro; raster, text and outline regression tested |
| PDF passage search, matching modes, page links | Pagination and per-document OCR action implemented; native reader search includes page navigation and word overlays |
| Highlight and note creation, edit, deletion | Implemented with undo; imported rich HTML note display and multiline editing behavior need further verification |
| Projects, folder linking, text and image clips, evidence edit and export | Implemented; Markdown export presentation differs from Tauri |
| Agent project proposals | Select papers, searches, evidence, removals and structural edits individually; reviewable evidence fields; interactive review needs verification |
| Research map, local citations and OpenAlex enrichment | Implemented with related-paper, cited-reference and citing-paper views; detailed interaction parity needs further verification |
| Library statistics, themes, recent reading | Implemented; chart and reading-state presentation differ |
| MCP agent access and optional write/download permissions | Shared MCP service, native permission settings and periodic refresh of agent changes |
| Cloud and folder sync, backup | Shared provider setup, conflict review, automatic sync, verified-backup restoration and disconnect UI; live provider flows and end-to-end restoration need verification |
| Chromium connector and source links | Native command-line URL intent and Linux per-library single-instance activation; system registration stays with the installed Tauri release |
| Linked bibliography and writing integrations | Linked file auto-updates, external-edit protection and unlink regression tested; LaTeX/Pandoc keys and key editing implemented |
| PDF indexing | Optional incremental automatic indexing, manual retry, failure list, per-document OCR action |
| Cross-platform releases | Linux preview tested; macOS and Windows builds and platform-specific integration are unverified |

Full release parity still requires closing the remaining differences and testing the indicated workflows. Keep the native build on its draft branch until it has been validated.
