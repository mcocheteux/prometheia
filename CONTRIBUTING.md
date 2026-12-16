# Contributing to Prometheia

Contributions to Zotero migration, accessible reading, citation workflows, and local MCP are welcome. For a substantial feature or schema change, open an issue to discuss the workflow and how it should handle an existing library.

## Set up the app

Follow the [desktop development guide](docs/DEVELOPMENT.md) to start the desktop app. Use a disposable data directory or Windows account. The [synthetic fixture generator](benchmark/make_desktop_fixture.py) creates references and PDFs for import, reader, and benchmark checks.

The Rust library and migrations live in `library/`. The Tauri app and MCP entry point are in `src-tauri/`, the frontend modules are at the repository root, and the Chromium connector is in `extension/`.

## Send a change

1. Fork the repository and create a branch from `main`.
2. Run `npm run verify:candidate` before opening the pull request. For a UI change, exercise the affected workflow with keyboard and mouse. For a migration or storage change, also open an existing disposable library and check that user edits survive.
3. Explain the behavior change and list the checks you ran. Include screenshots for visible changes when they help reviewers.

For a bug report, include the app version, OS, steps, and expected result. Include the Zotero or browser version when relevant. Share synthetic data or redact screenshots. See the [security policy](SECURITY.md) for private vulnerability reporting.

## Contribution licensing

You retain copyright in your contribution. By submitting it for inclusion, you confirm that you have the right to submit it and grant Mathieu Cocheteux a worldwide, royalty-free, nonexclusive, irrevocable license to use, modify, distribute, and sublicense it as part of Prometheia under the [GNU AGPLv3 project license](LICENSE) or separate commercial terms. Disclose any third-party code and its license in the pull request. The grant applies only to material you can license.
