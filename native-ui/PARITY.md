# Native preview parity audit

The GPUI implementation is still awaiting validation. The feature checklist below compares it to the shipped Tauri desktop UI at PR #24. A shared Rust service means that the underlying library operations are available in the native executable; it does not by itself prove the equivalent interface workflow has been exercised.

| Workflow | Native preview |
| --- | --- |
| Library browsing, folder tree, sort, search, selection, context menus | Implemented |
| Reference editing, DOI lookup, metadata, arXiv PDF recovery | Implemented; expanded editing and DOI lookup need wider interactive verification |
| Zotero migration, missing-file mapping, linked base and reimport | Implemented using the same migration service; end-to-end migration UI needs broader verification |
| BibTeX/RIS import and PDF drop | Implemented; native bibliography parser is separate from the web parser |
| APA, Harvard, Vancouver, BibTeX, CSL JSON | Shared Citation.js formatting logic, unit-tested |
| Duplicate resolution, individual merge and merged annotations | Shared conservative duplicate rules, unit-tested |
| Continuous PDF reader, tabs, zoom, page jump, rotation, links, contents | Native PDFium implementation; raster, text and outline regression tested |
| PDF passage search, matching modes, page links | Implemented; advanced pagination, page-label and OCR-specific interactions still require work |
| Highlight and note creation, edit, deletion | Implemented; undo and rich note editing still require work |
| Projects, folder linking, text clips, evidence edit and export | Implemented; selected-region image clips, exact export presentation and per-item agent proposal review still require work |
| Research map, local citations and OpenAlex enrichment | Implemented; related-paper explorer and full map interaction parity remain |
| Library statistics, themes, recent reading | Implemented; exact chart and reading-state parity remain |
| MCP agent access and optional write/download permissions | Shared MCP service; native permission settings are available |
| Cloud and folder sync, backup | Shared storage backend and basic native settings; conflict review, backup verification and restoration, automatic sync controls and comprehensive provider flows require parity verification |
| Chromium connector and source links | Native command-line URL intent handling and capture review implemented; system activation/single-instance and extension registration remain isolated from the supported Tauri installation |
| Linked bibliography and writing integrations | Manual bibliography exports available; automatic linked BibTeX and writing integration controls still require work |
| Cross-platform releases | Linux preview tested; macOS and Windows builds and platform-specific integration are unverified |

Full feature parity is not yet a release claim. Keep the native build on its draft branch until the remaining workflows and platform verification have been completed.
