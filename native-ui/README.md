# Prometheia GPUI preview

A separate native Rust desktop UI built with GPUI, using Prometheia's existing SQLite library and research services. The Tauri application remains the supported release.

## Build and run on Linux

Install the native GPUI X11 development dependencies (including libxkbcommon-dev and libxkbcommon-x11-dev) and Poppler utilities (pdfinfo, pdftocairo and pdftotext). Use the Rust toolchain required by the GPUI dependencies.

```sh
cargo build --release --locked --manifest-path native-ui/Cargo.toml
native-ui/target/release/prometheia-gpui --library /path/to/preview-library
```

Use a separate library directory for testing. If copying a live library, create a SQLite backup and copy its managed PDF files. Do not copy its device-specific sync or agent settings. For native cloud sync, place the existing Prometheia rclone executable beside the preview executable.

The preview also supports `prometheia-gpui mcp --library /path/to/preview-library`, using the same Rust MCP service. Agent access is controlled by the preview library's settings.

## Preview scope

- Virtualized library, metadata and PDF text search, folder hierarchy, selection, context menus and reference editing.
- PDF previews, continuous reader with tabs, zoom, page controls, text selection and annotations.
- Research map with local citation links and optional OpenAlex enrichment, inbox, projects, statistics, and light, dark and sepia themes.
- Zotero, BibTeX and RIS import previews, local PDF import and missing-file location, arXiv download, basic citation and bibliography export, backup and sync settings.

The native preview is still being evaluated against the shipped UI. Full Zotero repair workflows, complete citation-style support, advanced bibliography import options, browser connector/deep links, platform packaging, and parts of the project and sync workflows require further parity work. Only Linux has been exercised so far. The shipped application is the reference for production workflows.

The native text input is adapted from the GPUI Apache-2.0 example. Its license and bundled font licenses are available in assets.


## Desktop benchmark

See [benchmark results and methodology](benchmark/README.md) for the comparison with the installed Tauri build. The benchmark uses a dedicated Linux X11 desktop and a synthetic library, alternating the application order across trials.
