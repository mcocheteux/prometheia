<div align="center">
  <img src="src-tauri/icons/icon.png" width="72" height="72" alt="">
  <h1>Prometheia</h1>
  <p><strong>A faster home for your research papers</strong></p>
  <p>A fast, local-first reference manager <strong>built in Rust</strong>. Bring your Zotero library, give Codex or Claude access to selected papers through MCP, and sync with storage you already use.</p>
  <p><a href="docs/DEVELOPMENT.md"><strong>Build Prometheia</strong></a> · <a href="#move-from-zotero">Move from Zotero</a> · <a href="docs/USER_GUIDE.md#give-codex-or-claude-access">Connect an agent</a> · <a href="https://mattiko.com/prometheia/">Product page</a></p>
  <p>macOS and Linux · Windows open beta · GNU AGPLv3</p>
</div>

- **[Local MCP for Codex and Claude](#give-agents-sources-they-can-cite).** Let agents search the PDFs in collections you share, cite the exact pages, and draft research projects for your review.
- **[14.2× faster title search](#benchmark).** Prometheia also opened the first PDF page 4.6× faster than Zotero 10.0.10 on the same 10,000-reference Linux fixture.
- **[Sync with your own storage](#sync-with-storage-you-already-use).** Set up Dropbox, OneDrive, WebDAV, or a synced folder in the app. Google Drive works with a desktop OAuth client you provide.

![Library with a reading shortcut, folders, and the selected paper's PDF preview](docs/images/library.webp)

**Find the passage. Cite the page.**

<details>
<summary><strong>Watch the workflow in 12 seconds</strong></summary>

![Search for uncertainty across PDFs, open a result on its exact page, and review an agent's research project proposal](docs/images/workflow.gif)

</details>

## Platforms

| Platform | Release channel | Package |
| --- | --- | --- |
| macOS 13 or later on Apple silicon | Stable | Signed and notarized disk image |
| Debian or Ubuntu on x64 | Stable | Debian package |
| Windows x64 | Open beta | NSIS installer |

Check [GitHub Releases](https://github.com/mcocheteux/prometheia/releases) for available builds and their checksums. The Windows beta may be unsigned. Build from a checkout using the [development guide](docs/DEVELOPMENT.md).

## Move from Zotero

1. **Back up your library.** Download any cloud-only PDFs you want to migrate, quit Zotero, and back up the data directory.
2. **Preview the import.** In Prometheia, choose **Import → Choose database**. Select `zotero.sqlite` and keep `storage/` beside it. Point the importer at your linked PDF folder if you use one.
3. **Check a familiar paper.** Open a collection and verify a PDF, note, and highlight. Use **Locate PDF** for missing files, or reimport later to fill gaps while keeping your local edits.

[Migration and recovery guide](docs/USER_GUIDE.md#import-a-zotero-library) · [Install and build guide](docs/DEVELOPMENT.md)

## From a library of papers to a draft

### Give agents sources they can cite

Share only the collections you choose through local MCP. Agents can find passages across papers, follow related works, and cite physical PDF pages. With permission, agents can also download missing public arXiv PDFs. Let an agent propose a project, organize papers, save PDF searches, or draft an evidence table. Check the quotes, edit the findings, and approve the changes you want in Prometheia. [Set up Codex or Claude](docs/USER_GUIDE.md#give-codex-or-claude-access) · [Review a project proposal](docs/USER_GUIDE.md#review-an-agent-project-proposal)

![Review screen with selected papers, a saved search, and an editable evidence row linked to its PDF page](docs/images/agent-review.webp)

Try asking an agent to compare the methods used by three papers in a shared folder and propose an evidence table. Each row can link back to its source page.

### Search the text and reopen the evidence

Find passages across indexed PDFs and jump to the matching physical page. Compare the best match from each paper, copy a result with its citation and a page link, or annotate PDFs in tabs that remember where you left off. Projects collect source papers, evidence rows, and figures for Markdown and BibTeX export. [Research workflow](docs/USER_GUIDE.md#research-features-in-the-development-build)

![PDF search results grouped by paper with page links and Copy with citation actions](docs/images/pdf-search.webp)

<details>
<summary>See the PDF reader</summary>

![PDF reader with a highlighted passage and the annotations panel open](docs/images/reader.webp)

</details>

### Explore how papers connect

Browse authors, topics, and tags in the interactive Research Map. Open a group to see its papers or follow DOI mentions to the PDF pages where they appear. Add the same paper to several folders without making another library record. [Search and organize](docs/USER_GUIDE.md#search-and-organize)

![The full Research Map with linked topics and papers in the selected group](docs/images/research-map.webp)

### Sync with storage you already use

Connect Dropbox, OneDrive, WebDAV, or a synced folder in the app. Google Drive is supported with a desktop OAuth client you provide. Sync changes across devices or make a separate checksummed backup to restore later. [Sync setup](docs/USER_GUIDE.md#sync-across-devices) · [Backup and restore](docs/USER_GUIDE.md#back-up-and-restore-your-library)

![Library sync dialog with Dropbox selected, automatic sync, and backup controls](docs/images/sync-backup.webp)

Save papers from Chrome, Edge, or Brave with the Chromium connector included alongside the desktop builds. Review capture metadata, attach a PDF, and file the existing record if the paper is already in your library. [Connector setup](docs/USER_GUIDE.md#capture-from-a-browser)

## Benchmark

| Metric | Prometheia | Zotero | Improvement |
| --- | ---: | ---: | ---: |
| Title search | 45.6 ms | 649.0 ms | **14.2× faster** |
| Show the first PDF page | 166.2 ms | 765.2 ms | **4.6× faster** |
| Library memory footprint | 270.9 MiB | 427.4 MiB | **36.6% lighter** |
| Reader memory footprint | 305.2 MiB | 541.3 MiB | **43.6% lighter** |

Medians from two completed paired trials on Debian 12. Both apps opened copies of the same 10,000-reference synthetic fixture with 20 one-page PDFs. Speed multiples divide Zotero’s time by Prometheia’s time. Memory is process-tree proportional set size (PSS). [Method and earlier results](BENCHMARK.md) · [Raw samples](benchmark/results/linux-0.6.0-vs-zotero-10.0.10.json)

## Project links

[User guide](docs/USER_GUIDE.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Privacy and product terms](https://mattiko.com/prometheia/terms/)

Prometheia is © 2026 Mathieu Cocheteux and licensed under [GNU AGPLv3](LICENSE). Download the corresponding source and third-party notices alongside the installer you use. [Copyright](COPYRIGHT) · [Third-party notices](THIRD_PARTY.md)
