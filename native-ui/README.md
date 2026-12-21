# Prometheia GPUI preview

A separate native Rust desktop UI built with GPUI, using Prometheia's existing SQLite library and research services. The Tauri application remains the supported release.

## Build and run on Linux

Install the native GPUI X11 development dependencies (including libxkbcommon-dev and libxkbcommon-x11-dev). Poppler utilities (pdfinfo, pdftocairo and pdftotext) provide a fallback for documents that cannot be opened by PDFium. Use the Rust toolchain required by the GPUI dependencies.

```sh
cargo build --release --locked --manifest-path native-ui/Cargo.toml
native-ui/tooling/prepare-pdfium.sh native-ui/target/release
native-ui/target/release/prometheia-gpui --library /path/to/preview-library
```

Use a separate library directory for testing. If copying a live library, create a SQLite backup and copy its managed PDF files. Do not copy its device-specific sync or agent settings. For native cloud sync, place the existing Prometheia rclone executable beside the preview executable.

The preview also supports `prometheia-gpui mcp --library /path/to/preview-library`, using the same Rust MCP service. Agent access is controlled by the preview library's settings.

The pinned PDFium renderer uses the Chromium engine through Rust bindings and feeds its BGRA bitmap directly into GPUI. The runtime installer verifies the pinned Linux x64 or macOS arm64/x64 archive and installs the license notices. The macOS application package still requires platform testing and signing. A development override is available through `PROMETHEIA_PDFIUM_LIBRARY`. Settings also offers the experimental Hayro 0.10 renderer, selectable at launch with `PROMETHEIA_PDF_RENDERER=hayro`. Hayro draws the page in Rust, and PDFium supplies the geometry, text, outline and links. If Hayro returns an error or incompatible page geometry, the reader uses PDFium. PDFium remains the default.

## Preview scope

- Virtualized library, metadata and PDF text search, folder hierarchy, selection, context menus and reference editing.
- PDF previews, continuous reader with tabs, zoom, jump-to-page, rotation, page labels, document contents and clickable internal or web PDF links. Text selection, highlights, notes and annotation editing.
- Research map with complete group memberships, local citation links and optional OpenAlex enrichment, cursor-centred zoom, node dragging, search and source navigation. Inbox, linked project folders, evidence rows, text and image clips, shared Markdown export, scoped statistics, and light, dark and sepia themes.
- Zotero import preview and missing-PDF repair with linked-folder relocation and individual file selection. BibTeX and RIS import, PDF drag and drop, arXiv download, citation metadata lookup and backup and sync settings.
- APA, Harvard and Vancouver citations, BibTeX and CSL JSON export, in-text citations and duplicate review using the same formatting and safe automatic duplicate rules as Tauri.
- PDF passage search modes and page-level links with a copy-with-citation action. Browser capture and source-link intent handling can be exercised explicitly with the preview binary. On Linux, subsequent invocations targeting the same library activate the existing window and deliver the intent.

The native preview is still being evaluated against the shipped UI. Its current parity status is recorded in [PARITY.md](PARITY.md). The OS-level connector registration intentionally remains with the installed Tauri release while the preview is isolated. Only Linux has been exercised so far. Linked BibTeX, selective project proposal review, provider setup, sync conflict resolution and backup restoration are implemented in the native workspace.

An explicit browser-capture test can be launched with:

```sh
native-ui/target/release/prometheia-gpui --library /path/to/preview-library   'prometheia://capture?title=Example%20paper&author=Jane%20Doe'
```

The native citation and duplicate-rule bundle is generated from the same existing web modules. Rebuild it after changing the shared logic:

```sh
npm ci
node_modules/.bin/esbuild native-ui/js/logic.js --bundle --minify --platform=browser --format=iife --outfile=native-ui/assets/logic.js
```


The native text input is adapted from the GPUI Apache-2.0 example. Its license and bundled font licenses are available in assets.


## Desktop benchmark

See [benchmark results and methodology](benchmark/README.md) for the comparison with the installed Tauri build. The benchmark uses a dedicated Linux X11 desktop and a synthetic library, alternating the application order across trials.
