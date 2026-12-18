# Prometheia user guide

[Platforms and downloads](../README.md#platforms)

In the development build, **Settings → Appearance** lets you choose **System**, **Light**, **Dark**, or **Sepia** for this device. PDF pages keep their original colors.

## Import a Zotero library

1. In the development build, choose **Import → Zotero library**, then choose the `zotero.sqlite` file from your [Zotero data directory](https://www.zotero.org/support/zotero_data). Keep the adjacent `storage` folder in place.
2. If you have linked PDFs, also choose the folder that corresponds to Zotero’s [Linked Attachment Base Directory](https://www.zotero.org/support/preferences/advanced#linked_attachment_base_directory). For absolute links, choose a folder containing those paths on this machine. Check that the PDFs are available locally, including files from a sync provider.
3. Review the counts and missing-PDF list. Use **Locate PDF** beside an entry to select the matching file before importing. You can also import first and restore files later from **Actions → Missing PDFs** in the current build, or **Missing PDFs** in the 0.5.0 beta sidebar.
4. Reimport the same Zotero database after its files become available to fill any remaining gaps. Already readable local PDFs stay attached to their existing records.

In the development build, you can recover multiple absolute links when the linked folder moved. Choose the folder that holds the PDFs on this machine, open **Linked PDFs moved to a new folder**, and enter the full path of the original folder. Select **Update preview** to check the matches before importing. Keep the same subfolders under the new folder. For several original folders, reimport with each folder mapping in turn.

Prometheia reads the Zotero database in read-only mode. It preserves nested collection membership, locally available PDFs, standalone notes, child and attachment notes, and Zotero’s annotation records. Imported PDF highlights retain their text, comments, color, page label, and geometry. Missing PDF entries keep their Zotero attachment IDs, notes, and highlights when recovered. Reference IDs are stable across retries. Reimport preserves local reference and annotation edits and respects collection removals made in Prometheia. Reimporting refreshes the underlying Zotero notes and annotations and can add new memberships. It doesn’t mirror source deletions.

The importer copies PDF bytes. Other attachments can retain records, but their files and note images do not migrate in this milestone. Original note HTML is stored. The desktop displays a sanitized formatting subset without fetching external resources. Cloud-only attachments need to be downloaded into Zotero first.

<a id="import-a-bibtex-bibliography"></a>

## Import a bibliography

In the development build, choose **Import → BibTeX or RIS**, then select a BibTeX `.bib` file or an RIS export with a `.ris` or `.txt` extension. Use UTF-8 for BibTeX. RIS also accepts UTF-16 files with a byte-order mark.

Review the new and matching references, choose a destination collection, and select **Import references**. Prometheia keeps publication details and contributor roles on new references and retains citation keys from BibTeX. Matching DOIs and repeated entries reuse library records and preserve local edits. Ambiguous DOIs and entries without a title are skipped. To add the paper, select its reference and choose **Attach PDF**. [About RIS](https://www.zotero.org/support/dev/data_formats#ris)

## Add local PDFs

In the development build, choose **Add → Add PDFs from disk** or drop PDFs onto the library. Review the files and choose a destination. If you started from a collection, it is selected for you.

Prometheia copies the files into its library and reuses an existing reference when it finds the same PDF. When you select a collection, an unambiguous match is added to that collection with its metadata and annotations intact. The results list any files that couldn’t be added. You can try those files again after resolving the reported issue.

To add a paper or a supplement to a specific reference, select it and choose **Attach PDF**. Prometheia copies the PDF into local storage and keeps the reference’s citation and notes. Selecting the same file again reuses its attachment. To recover a missing Zotero PDF and keep its annotations, use **Locate PDF** beside the missing attachment.

## Read, annotate, and cite

- Open a second attachment from the library to keep both PDFs in tabs. Each tab keeps its page, zoom, and search while it is open.
- With several tabs open, Prometheia keeps the active PDF and the most recently viewed PDF loaded. Older tabs reload when you select them.
- When a reference has several PDFs, use the attachment picker under the reader title to switch files. **Continue reading** previews the saved page of the last PDF you read, or page 1 if there’s no saved position. Click anywhere in the **Continue reading** banner to reopen that page. The **Read paper** thumbnail in Reference details opens the PDF at its saved page. On desktop, drag either sidebar divider or focus it and use the arrow keys to change its width. Double-click a divider to reset the width. The thumbnail depicts the first page.
- Reference details follow your selection. In a compact window, click a paper to open its details. Press **Ctrl+I** or **⌘I** to focus its details. **Esc** returns focus to the list. Click the Title, Year or File header to change the sort order. When a paper has no local PDF, **Download arXiv PDF** retrieves a recorded arXiv version, and **Find arXiv PDF** looks for a matching version using its DOI. Select several papers with Ctrl/Cmd or Shift, then right-click and choose **Download arXiv PDFs** to retrieve available versions in a batch.
- Choose **PDF contents** beside Find to browse a PDF’s embedded table of contents. Expand subsections and select a heading to jump there at your current zoom.
- In the reader, press **Ctrl+F** (**⌘F** on Mac) or click **Find in PDF**. Use **Enter** and **Shift+Enter** to move between matches, then choose **Highlight current match** to highlight with the keyboard. Reader Find uses the document’s text layer. For image-only scans, **Recognize text** makes the text available in **PDF text**.
- Select PDF text and click **Highlight**. You can edit the excerpt, color, and comment, or delete the highlight. Use **Add note** to write a note on a reference or its open attachment. Imported notes can be edited as plain text, with the original HTML retained in the database. After removing a note or highlight, choose **Undo** to restore it.
- Edits and deletions are local to Prometheia. Reimporting Zotero refreshes the source records while keeping local highlight and note edits.
- **Cite** formats the reference and in-text citation in APA, Harvard, or Vancouver. Both the reader and library can copy citations and export a BibTeX file. The default key uses the Zotero citation key when present.

Use **Add** for a local PDF, manual metadata, or a DOI lookup. Prometheia checks Crossref first and tries DataCite when Crossref has no record. This covers DataCite records such as arXiv preprints and Dryad datasets. The DOI is the only library information sent for that lookup, and the draft names the metadata source. Edit an item to update its title, authors, date, tags, or collection memberships. [DataCite public API](https://support.datacite.org/docs/rest-api)

DOI lookup stores the citation count supplied by Crossref or DataCite and the date it was checked. Find the count and its source under **Citation count** in the reference inspector. For older or imported references, choose **Check counts** or turn on **Settings → Automatic citation counts**. Prometheia checks when you pause on a paper whose count is missing or at least seven days old. Choose **Refresh** for an immediate check. The saved count and publication notices remain available offline and stay visible while a refresh runs or if it fails. Refreshing preserves your library edits. Each registry counts the citation links it tracks, so coverage varies by publication. [Crossref Cited-by](https://www.crossref.org/documentation/cited-by/) · [DataCite citation links](https://support.datacite.org/docs/consuming-citations-and-references)

A Crossref check also looks for **Publication notices**, including retractions, corrections, and expressions of concern. Reported notices appear near the paper title in the inspector and remain available offline. Choose **Open notice** to view the source when it has a DOI. Coverage varies by update type and publisher. [Crossref and Retraction Watch](https://www.crossref.org/documentation/retrieve-metadata/retraction-watch/)

In the development build, **Check counts** and **Refresh** also check OpenAlex when Crossref or DataCite supplies zero or has no count. Prometheia accepts OpenAlex counts for the same DOI and displays the source that supplied the count. The inspector says **No citations indexed** when a source records zero. [OpenAlex citation data](https://help.openalex.org/data/works/citations/)

To check a collection or search result in bulk, select the papers with Ctrl/Cmd-click or Shift-click, then choose **Check citations → Check counts**. Only the selected DOIs are sent. References without a DOI are skipped. The dialog reports unavailable counts and lets you stop after the current batch, keeping the counts already saved. [Crossref access and request limits](https://www.crossref.org/documentation/retrieve-metadata/rest-api/access-and-authentication)

In the development build, paste a DOI or DOI link into **Add → Add reference** and press **Enter** or choose **Look up**. Review the title and authors, then open **Publication details** to adjust the type, journal, volume, issue, pages or article number, publisher, and abstract when available. Choose a collection before saving. If the DOI already exists in your library, Prometheia opens the existing reference and keeps its metadata and collection memberships.

When a reference has a title and an empty DOI field, choose **Find DOI**. Prometheia sends the title to Crossref and uses your author and year fields locally to help order the results. Choose a match to put its DOI in the draft.

To complete an existing reference, open **Edit**, enter or confirm its DOI, and choose **Fill missing fields**. Review the suggested authors, publication date, and publication details, then choose **Save changes**. Prometheia fills blank fields and preserves the title, reference type, and existing metadata. This also works for references imported from Zotero. A DOI that belongs to another reference is flagged before the edit is saved.

### In the development build

- After a Zotero import, review the results and choose **Review missing PDFs** to go straight to attachment recovery.
- Open tabs and the active PDF are restored when you restart Prometheia. Use **Ctrl+Tab** and **Ctrl+Shift+Tab** to move between them, or focus a tab and use the arrow keys. If you quit from the library, Prometheia returns there with your tabs ready.
- Press **Ctrl+K** (**⌘K** on Mac) to jump from the reader to workspace search and keep your PDF open. Double-click a reference row, or press **Ctrl+Enter** (**⌘Enter** on Mac) while the row is focused, to open its PDF. Prometheia returns to your last-used PDF when a paper has multiple attachments.
- Use **Ctrl+1** through **Ctrl+8** (**⌘1** through **⌘8** on Mac) to open a numbered tab and **Ctrl+9** (**⌘9** on Mac) for the last tab. Press **Delete** (**Fn+Delete** on a Mac keyboard with no forward Delete key) while a PDF tab is focused to close that tab. Tabs for different attachments on the same reference show the PDF filenames.
- Use the zoom menu for **Fit page**, **Fit width**, or a fixed zoom step. Choose **Rotate PDF clockwise** beside zoom to turn the view by 90 degrees. The reader remembers each attachment’s rotation, page, zoom mode, and scroll position on this device. Click an annotation to go to its marked passage. In the reader, select text before choosing **Add note** to link the note to that passage. A note added without a selection links to the current page. Note positions are local to the device.
- Use **Annotations** in the reader toolbar to hide or reopen the notes and highlights panel. The reader remembers your choice on this device.
- Press **Ctrl +** or **Ctrl −** (**⌘ +** or **⌘ −** on Mac) to zoom the PDF. **Ctrl+0** (**⌘0** on Mac) resets to 100%. Hold **Ctrl** or **⌘** while scrolling over the PDF to zoom around the pointer.
- Select the page number in the reader toolbar, enter a physical PDF page, and press **Enter** or choose **Go**. PDF pages appear in one continuous vertical stream. Scroll naturally through the document and the page counter follows your position.
- With the PDF reading area focused, **←** and **→** turn the page, and **↑** and **↓** scroll a little at a time. **Page Down**, **Page Up**, **Space**, and **Shift+Space** scroll by almost a screen. Scrolling keys continue across page boundaries. **Home** and **End** go to the start or end of the document.
- Open **Actions → Export references** above the list and pick **BibTeX (.bib)** or **CSL-JSON (.json)**. A collection, library view, or search exports matching references across all pages. To export a subset, select references with Ctrl/Cmd-click or Shift-click, and choose **Export selection**. For one paper, use **Cite → Export reference**.
- CSL-JSON uses the same citation keys as BibTeX, including when titles or imported keys collide. In a Pandoc draft, cite those keys using `@key` and pass the file with `--citeproc --bibliography references.json`. [Pandoc citation guide](https://pandoc.org/MANUAL.html#citations)
- To paste a bibliography into a draft, choose **Export references** or **Export selection**, then **Formatted bibliography**. Pick APA, Harvard, or Vancouver and choose **Copy bibliography**.
- In **Cite**, use **Copy as** to copy a BibTeX key, a LaTeX citation, or a Pandoc / Quarto citation. Choose **Save key** to use an edited key for copying, exports and linked bibliographies on this device. Prometheia checks for collisions with reserved keys. Update citations in your writing that used the previous key.
- Open **Settings → Linked BibTeX**, choose **Entire library** or a collection, and link a new `.bib` file. You can link separate files for different writing projects. Use **Cite → Copy as** to copy the same key into your document. If another app changes a linked file, Prometheia pauses that link at the next update. Other files continue updating. **Unlink** stops updates for that file and leaves it in place.

## Research features in the development build

### Search and organize

Right-click a paper, folder, PDF selection, or graph node for its contextual actions. With an item focused, press **Shift+F10** and use the arrow keys, Enter, or Esc. Text fields retain standard editing menus. The visible Paper actions and Folder actions menus remain available. Choose **Keyboard shortcuts** beside Settings or press **F1** for the shortcut guide. The sidebar keeps workspace buttons and Settings in view while you scroll through folders.

- Use the arrows beside the reference range to move between pages. With a reference focused, **Up** and **Down** move through results and continue across page boundaries.
- Open a folder to see its immediate subfolders and the papers filed directly inside it. Use the breadcrumb to go up a level. Choose **New subfolder** to create and open a child folder.
- Open a folder and choose **Folder actions → Move folder** to place it at the library root or inside another folder. Its papers and subfolders move with it.
- Right-click a folder or choose **Folder actions** to add a subfolder, rename, move, export its references, or delete it. Folder names edited locally survive Zotero reimport. Choose **Folder actions → Delete folder** to remove the folder. Its papers remain in **All references** and any other folders. Its subfolders move up one level.
- From inside a folder, use **File paper** in Reference details or right-click selected papers and choose **File papers**. **Add to folder** keeps the original folder memberships. Choose **Move to folder** to remove the source membership, and use **Undo** in the confirmation to recover it.
- Click a paper, then hold **Ctrl** (or **Cmd** on Mac) while clicking to toggle individual papers, or **Shift** to select a contiguous range. Right-click any selected paper to file, move, remove, export or delete the selection together. **Ctrl/Cmd+A** or **Actions → Select all results** includes every matching paper across pages. **Esc** clears the batch selection. For checkbox selection, choose **Actions → Select papers**. Changing the search keeps selected papers that still match.
- In a collection, use the paper’s **Paper actions → Remove from folder** or right-click selected papers and choose **Remove from folder** to remove several references together. They stay in your library with their PDFs, notes, highlights, and other collection memberships. Reimporting Zotero respects the removal on this device and on devices that have synced it. To permanently delete a paper and its notes, highlights, attachment links and project evidence from all folders, choose **Paper actions → Delete from library**. For several papers, select them and choose **Delete from library**. Confirm the deletion. Sync carries deletion records to updated devices, and Zotero reimport does not recreate deleted references. Immutable PDF objects are retained for shared attachments and backups.
- In **Search your library**, combine terms such as `munoz calibration 2022`, put a phrase in double quotes, or paste a DOI, DOI link, ISBN, or stored citation key. Latin names match with or without accents. Search stays within the current collection or view.
- In Library, choose **Starred** or **Recently opened** above the reference list. Recent history keeps up to 40 papers on this device, with the most recently opened first. Select a result and press **Ctrl+Enter** (**⌘Enter** on Mac) to resume its PDF.
- Open **Statistics** for reference and PDF counts, distinct author names, publications by decade, and the most represented authors and topics. Pick a collection to narrow the figures. Select an author or topic to explore it in **Map**.
- Open **Map** from the sidebar, or choose **Actions → Explore groups** within the library or a folder, to browse recurring topics, authors, and tags. Larger nodes represent groups with more papers. Connections are based on shared example papers, and connected groups sit together on the map. The map starts with all groups in the current scope, including groups with one paper. Turn off **All groups** for a smaller overview of recurring groups. Scroll over the map to zoom at the pointer, drag the background to pan, and choose **Fit** to return to the overview. Choose a connected group within the selection card or use **Browse groups** to move the selection. Click the map background or press Escape to clear it. **List** gives you the same full set when **All groups** is active. Large maps use a paginated group navigator and keep all nodes available for zooming and selection. Topics come from phrases in titles and abstracts. Select a group and choose **View papers** to search or export its references. **Clear group** returns to the surrounding view. The **Papers** view maps individual papers and directed DOI and arXiv identifier mentions found in indexed local PDFs. Select a paper to inspect incoming and outgoing links and open the matching PDF page. Search includes direct neighbors of matching papers. Turn off **All papers** to hide papers without links. The index coverage above the map explains how much of the library has been scanned; use **Index PDFs** to open PDF text and index more attachments. Select **Enrich with OpenAlex** to send DOI and arXiv identifiers in the current folder scope to OpenAlex and retrieve its citation links. The result is cached locally for 30 days and reused across folders, including links for papers without indexed PDFs. Select a link to see its source (OpenAlex, PDF, or both). Interrupted requests retain completed batches and can be resumed. PDF identifier mentions and OpenAlex each have incomplete citation coverage. OpenAlex lookup also resolves preprint identifiers to published versions when its records link them.
- Enter a query in the library search bar to see matching references and the first matching indexed PDF passages together. Searching within a folder also limits PDF matches to that folder. Choose **View all pages** or **Search options** within the results for the complete matching-page list, scope filters, match options and indexing controls. Choose **Index library PDFs** to make local PDFs searchable. **Actions → PDF search options** opens indexing controls without a query. Select a result to open the matching page, then choose **Back to search** to return to the result. Choose **Show more matching pages** when available. After the first index, Prometheia indexes new PDFs when it refreshes the library.
- Choose **Copy with citation** on a PDF result to paste its displayed excerpt into a Markdown draft. The clip includes the physical page, a link that reopens that page in Prometheia, and the paper’s Pandoc citation key when available. Export the corresponding bibliography to render the citation.
- Use **Match** to find **All words** on a page, **Nearby words** in any order, an **Exact phrase**, or **Any word** from your query. You can also put a phrase in double quotes, such as `"landmark navigation"`, within a longer query. Search shows the best match from each paper first and groups additional pages below.
- Use **Search in** to limit PDF text search to a collection. Choose a child collection separately to search it. A saved PDF search remembers the query, collection, and match mode. **Entire library** searches every indexed PDF.
- Use **Pause indexing** to stop after the current batch. Completed PDFs stay searchable, and the pause survives a restart. Choose **Resume library indexing** to continue. The current search scope shows how many local PDFs are indexed. If indexing fails, the affected filename and error stay visible. Use **Open PDF** to inspect the file or **Retry** after repairing or replacing it. Files unavailable on this device are listed under **Missing PDFs**.
- For a scan, open it in the reader and choose **Recognize text**. On Debian and Ubuntu this uses `poppler-utils`, `tesseract-ocr`, and `tesseract-ocr-eng`. Prometheia adds the recognized English text to the local search index and keeps the original PDF file. Choose **Search PDF text** when recognition finishes to search the text.
- Choose **Save search** in a library or PDF search to keep a live shortcut in the sidebar.
- Open **Actions → Duplicates** to review DOI and publication matches. Choose the main record. The combined entry displays attachments, notes, highlights, tags, and collections from both records. Original source IDs and existing linked BibTeX keys remain available.
- Choose **Resolve all** to preview a batch of high-confidence duplicate groups. The preview names the main record for each group. Confirm to combine the batch, then use individual review for ambiguous groups.
- Open **Related papers** from a reference’s details or the reader toolbar to explore its connections. Filter by author name, tag, or topic. In **Map**, select a paper to see what connects it to the starting paper. Drag a paper to move it, zoom with **+** and **−**, or choose **Fit** to see the whole map. Use **Explore from here** to make the selected paper the starting point. Switch to **List** to scan all connections and their reasons. The desktop graph uses your local library. Agent access still follows your shared collection settings.

- Choose **Mentioned by** in **Related papers** to find indexed PDFs that name the starting paper’s DOI. Choose **References** to match DOIs in the starting paper to other papers in your library. Each result includes an excerpt and a button that opens the PDF page containing the DOI.
- Choose **Cited by** to look up to 12 recent citing works in OpenAlex. Prometheia sends the starting paper’s DOI when you choose this view. Select a result’s title to open it in your browser. **Open reference** takes you to a DOI match already in your library, and **Review and add** fills the Add reference form for a new work. [OpenAlex citation coverage](https://help.openalex.org/data/works/citations/)

### Capture from a browser

The private desktop candidate includes a **Save-to-Prometheia** ZIP. Extract it and open your browser’s extensions page. Use `chrome://extensions` in Chrome, `edge://extensions` in Edge, or `brave://extensions` in Brave. Enable **Developer mode**, choose **Load unpacked**, and select the extracted `extension` folder. A repository checkout also contains [the connector folder](../extension/). [Chrome installation guide](https://developer.chrome.com/docs/extensions/get-started/tutorial/hello-world#load-unpacked) · [Edge installation guide](https://learn.microsoft.com/microsoft-edge/extensions-chromium/getting-started/extension-sideloading)

Open a paper in the browser, click **Save to Prometheia** in the toolbar, then choose **Review in Prometheia**. The first handoff may prompt you to open the desktop app. Review the reference, choose a collection, and save it from the desktop app. The connector reads the current tab when you open it.

On arXiv, start from the abstract page to capture the title and authors. If you open a specific version, the connector links to that version’s PDF. It uses the preprint DOI when the page supplies no journal DOI.

If you start on a PDF tab, the connector previews the arXiv identifier or the PDF filename when citation metadata is unavailable. In the desktop review, enter a DOI if needed, then press **Enter** in the DOI field or choose **Look up DOI**. Prometheia replaces the temporary title, fills blank fields from Crossref or DataCite, and keeps your edits and the linked PDF. If you change the DOI, it clears the details filled for the previous DOI and keeps any values you edited. If the desktop app doesn’t open, expand **App didn’t open?** to retry or copy the capture link.

When a paper links to a GitHub repository, **GitHub** appears under **Publication** in the reference details. Prometheia checks the saved abstract and other source metadata, then any indexed PDF text. Use **Search PDF text** to index an attachment if the link appears only inside the PDF.

In the development build, **Publication details** shows the volume, issue, and pages or article number when the site supplies them. **Check citation counts on capture** is on by default and fetches a count after saving a reference with a DOI. Prometheia remembers your choice for future captures and reuses cached positive counts. The lookup sends the DOI to the citation providers. You can turn the option off the next time you save a capture or refresh an individual count from its reference inspector.

When a DOI matches a reference in your library, choose **Attach PDF to existing** to keep your metadata and notes. Confirm the linked PDF or choose a local copy. If Prometheia cannot download a linked PDF, your review stays open. Download the file in your browser and choose **Choose local PDF** to continue with the same metadata and collection.

To use the capture bookmark:

1. Open **Add → Capture from browser → Copy capture bookmark**. Create a browser bookmark and paste the copied link into its URL field.
2. Open the bookmark from a publisher page or preprint, and allow the browser to open Prometheia when prompted. The Debian package registers the local link handler.
3. Check the title, authors, DOI, and collection. **Download the linked PDF** is selected when the page supplies a direct HTTPS link. You can uncheck it or choose a local PDF instead. Prometheia flags existing DOIs before adding a duplicate. If a link requires sign-in or redirects, download it through the browser and attach the local copy.
4. Open **Inbox** to review new captures. Its sidebar badge shows the number awaiting review. **Mark as reviewed** clears an item from the inbox and keeps it in the library.

### Clip and compare evidence

- In the reader, select a passage and choose **Clip text**, or choose **Clip region** and drag around a figure or table. Save it to a research project. **Copy with citation** includes the paper, its page, and a Prometheia source link. Figure clips also place an image on the Linux clipboard.
- Under **Projects**, use **New project** to create a workspace, then use **Rename** or **Delete** for the selected project. Deleting a project removes its clips and evidence rows. Its source papers and PDFs stay in the library.
- Use **Sources → Link a folder** to bring an existing reading list into the project. Open individual references, jump to the full folder, or set up **Linked BibTeX** for that folder. The project export includes sources from the linked folder and from saved clips and evidence.
- In the **Evidence table**, compare methods, samples, findings, and limitations alongside the PDF page that supports each row.
- **Review agent draft** gives you a prompt for an agent with opt-in read-only MCP access. Paste its JSON and review each row, use **Check source page**, and save the rows you want.
- Choose **Export project**, then select a destination folder. Prometheia creates a new folder containing `project.md`, `references.bib`, and any saved figures. The report includes clips, evidence rows, links to exact PDF pages, and DOI or publication links when available. Keep the files together to render the citations and figures. [Pandoc citation guide](https://pandoc.org/MANUAL.html#citations)
- The PDF index, research projects, saved searches, inbox state, and duplicate grouping are stored on the current device. Source links open the corresponding attachment in that device's library.

## Give Codex or Claude access

1. Open **Settings → Agent access** and turn on **Allow agent access**. In the 0.5.0 beta, open **Agent access** in the sidebar and choose **Allow read-only access**. Review the selected collections and save. On first setup, all current collections are selected. Use **Select all**, **Unselect all**, or individual checkboxes, including for subcollections. Sharing a paper includes its local PDF attachments, notes, and highlights.
2. Choose **Codex**, **Claude Code**, or **Claude Desktop** and copy the configuration. Run the generated command in PowerShell on Windows or your terminal on macOS and Linux. Claude Code saves the connection for your user account so it is available across projects. For Claude Desktop, merge the `prometheia` entry into **Settings → Developer → Edit Config**, then restart the client.

The server runs through standard input/output with no listening port. Access starts disabled. Every request checks the current settings, including requests to cached PDFs. A selected collection grants access to its direct members. Codex and Claude decide which retrieved passages to send to their models.

In the development build, **Allow note creation** lets agents call `create_note` to add a plain-text note to a paper in a shared collection. This switch starts off. Agents can add notes, and editing or deleting existing records stays in the app. New notes appear under **Notes** on the paper when you return to Prometheia, labeled **Added by an agent**. Sync carries the note to your other devices as part of the library, and access settings stay on the device where you grant them. Turn the switch off and save to revoke note creation on the next request.

Enable **Allow arXiv PDF downloads** to let an agent call `download_arxiv_pdfs` at your request. The tool accepts up to five shared paper IDs, finds public arXiv copies using recorded arXiv identifiers or DOI metadata, skips existing local PDFs, and attaches successful downloads. It returns attachment IDs for immediate page retrieval and a status for each paper. The permission starts off and applies only to shared collections. Downloaded PDFs are included in normal library sync and backup.


On a normal Linux installation, the generated CLI commands look like this:

```sh
codex mcp add prometheia -- /usr/bin/prometheia mcp
claude mcp add --transport stdio --scope user prometheia -- /usr/bin/prometheia mcp
```

Add `--library /path/to/data-directory` after `mcp` to target a specific library. The app’s copied configuration includes its exact data path. The tools list shared collections, search paper metadata, retrieve paper and attachment IDs, read or search selectable PDF text by physical page, and retrieve notes and highlights. Scanned PDFs require OCR before the server can search their text.

### Review an agent project proposal

1. In **Settings → Agent access**, turn on **Allow project proposals** and save. This permission starts off and is independent of note creation. Index the source PDFs before asking for page-quoted evidence.
2. In **Projects → Agent proposals**, choose **Copy example prompt** or ask your MCP client to search your shared folders for a question. It can propose a new project with a linked folder, a standalone folder, or changes to a shared folder or project. An agent can propose a rename, move papers from a shared folder, or remove papers from a folder. An existing project is visible to an agent only if its linked folder is shared.
3. Open **Agent proposals → Review**. Choose the papers, saved PDF searches, and evidence rows to include. Edit rows and open their cited pages before selecting **Apply selected changes**. The quotes are matched to indexed text. Check that the quote actually supports the finding.

Filing keeps previous folder memberships by default. Choose a proposed move or removal explicitly to change those memberships. Papers stay in the library. The agent cannot apply proposals or grant access to new folders. Pending proposals and permissions stay on this device. Approved folders and paper filing changes sync across devices. Research projects, their evidence and clips, and saved searches stay in the local library and are included in backups. Use the existing folder and project controls to delete a folder or project.

For comparisons, ask the agent to organize evidence by method, flag disagreement, and report questions the indexed papers cannot answer. `search_papers` also accepts an author name and a four-digit publication year, with or without a keyword query.

### Find evidence across papers

In the development build, choose **Actions → PDF search options → Index library PDFs** to make your library searchable across documents. Prometheia uses the local index, including any recognized text you’ve added. The MCP tools still require access to the selected collections.

- Ask the agent to call `list_research_groups` to discover recurring topic phrases, author names, or tags in a shared collection. Topic groups come from neighboring words in titles and abstracts. A group can include wording variants such as “battery sensor” and “battery sensors.” Each group includes its paper count and a few example paper IDs. Use its group key with `search_library_passages` to search the whole group.
- Ask the agent to call `search_library_passages` with distinctive terms. By default, all words must occur on the same page. Use `match_mode: "near"` to require the words to appear close together in any order, with at most 16 tokens between the outermost matches. Use `"phrase"` for consecutive words in order or `"any"` for alternative terms. The default order shows one passage per paper before repeats. Choose `order: "relevance"` to put the best-matching pages first. By default, a paper contributes at most two matches. Set `pages_per_paper` from 1 to 25 to change that cap. For a closer read, pass the paper ID in `paper_ids` and raise the cap. Continue with `next_offset` as `offset` using the same query and settings.
- Use `alternatives` for up to four additional ways the literature might describe the same concept. With the default match mode, all the words from at least one query must occur on a page. For example, search for `landmark wayfinding` with `["landmark navigation", "spatial orientation"]` as alternatives.
- Each result includes an excerpt, authors, title, publication date, the physical PDF page, a local `source_url` to that page, and a public `doi_url` when available. The response reports index coverage and the number of distinct papers in that batch. Pass `next_offset` as `offset` to get the next batch with the same query, filters, and order. The search returns up to two passages per paper across all batches. Results can shift if the library or PDF index changes between requests.
- Ask it to call `read_pdf_pages` with the attachment IDs and page numbers from the search results to verify up to eight source pages at once. The result follows the request order and gives each unavailable page its own error. Pass a page’s `next_offset` as its `offset` to continue reading. Cite the paper and page for each claim. Use the DOI for the public work and the Prometheia link to reopen the exact local page.
- New MCP source links identify the library folder where they were created. If your system opens Prometheia with another library, switch to the cited library and use the PDF title and page from the citation. After moving a library folder, request fresh links from its MCP server.
- For a comparison, call `collect_evidence` with up to six separate keyword queries. Apply one collection, group, paper list, or graph neighborhood to the whole search. The tool returns up to four passages per query, the number of indexed PDFs in scope, and one bibliography entry per paper found. Each `csl_json` record uses the same ID as the matching passages. If a query has more results, use its `next_offset` with `search_library_passages` and the same query settings and scope.
- In the evidence response, `sources` lists each distinct PDF page once. Its zero-based `query_indices` point to each entry in `results` that returned this page. Pass up to eight of those pages to `read_pdf_pages` to check the surrounding text before citing a claim. Use `paper_id` to join the source to its bibliography entry, `source_url` to link to the exact local page, and `doi_url` for the public publication when available.
- The response also lists up to three topic groups and three author groups in `related_groups`. Each group connects at least two papers from the returned passages. Follow one by passing its `kind` and `key` as the `group` filter on a new search. Keep the same collection filter to stay within that collection. The group's evidence paper IDs describe the current results. The follow-up can find additional papers in the group within the filters you set.
- Call `get_citation_records` with up to 25 paper IDs to build a bibliography. Collect the successful `csl_json` objects into a JSON array for a CSL-compatible editor or citation processor. The record IDs match the IDs returned by paper search. For a specific claim, keep the physical PDF page and source link from the passage. [CSL-JSON format](https://github.com/citation-style-language/schema/blob/master/schemas/input/csl-data.json)
- Ask it to call `related_papers` with the ID of a useful paper to see connections based on shared author names, tags, and themes in titles and abstracts. Distinctive phrases rank higher, especially when they match in both titles. A common phrase can still connect two titles in a focused collection. Author groups match full names such as `Ana García`, `Garcia, Ana`, and `Ana Garcia`. Initials stay separate, and people with identical names can appear in the same group.
- Set `connection: "doi"` in `related_papers` to find indexed shared PDFs that mention a paper’s DOI. Each directed edge goes from the matching paper to the seed and includes one excerpt and exact page link. Read the page in context before treating the mention as a citation. This search uses the DOI as it appears in the indexed PDF text.
- Set `connection: "references"` in `related_papers` to follow DOIs from the starting paper’s indexed PDFs to other shared papers. Each result links to the page in the starting paper where the DOI appears. This works even when the starting paper has no DOI of its own.
- Pass `neighborhood: {"paper_id": "...", "connection": "topic"}` to `search_library_passages` to search the seed paper and its closest thematic neighbors. Use `"author"` for shared author names, `"tag"` for shared tags, `"doi"` for incoming DOI mentions, or `"references"` for outgoing DOI references. Omit `connection` to combine author, tag, and topic matches. The search stays within shared collections and respects any additional collection, group, or paper filters.

For example, ask “Find my shared papers about landmark wayfinding. Compare their methods, findings, and limitations. Cite each claim with the title, PDF page, and page link, and include a bibliography.”

## Back up and restore your library

In the development build, open **Settings → Sync & backup → Backup & restore → Create backup**. Prometheia creates a new **Prometheia backup** folder in the selected destination. It contains a consistent copy of the library database, available PDFs, and a checksum manifest. It includes collections, notes, highlights, saved searches, and research projects. The result shows any PDFs that were already missing. Sync connections, credentials, and agent permissions stay on the original device.

To check a saved copy, choose **Verify backup** and select the backup folder. Prometheia verifies the database and PDF checksums. The command-line equivalent is `prometheia verify-backup DIRECTORY`.

On a fresh installation, open **Settings → Sync & backup → Backup & restore → Verify backup**. Choose the backup folder, review the reference and PDF counts, then choose **Restore here**. Prometheia checks the files again and opens the restored references. Set up any agent permissions and sync connections on the new device.

On an existing installation, verify the backup and choose **Restore as a new library**. Pick a location for the new folder, then choose **Open restored library** to inspect it in a separate window. To reopen it later, use **Backup & restore → Open a library** and select the new library folder. Your current library and the original backup stay in place.

| Platform | Default application data folder |
| --- | --- |
| Linux | `~/.local/share/com.mattiko.prometheia/`, or the equivalent under `$XDG_DATA_HOME` |
| macOS | `~/Library/Application Support/com.mattiko.prometheia/` |
| Windows | `%LOCALAPPDATA%\com.mattiko.prometheia\` |

## Sync across devices

Open **Settings → Sync & backup** and select one sync destination on each device. In the 0.5.0 beta, the sidebar action is called **Sync settings**.

- **Synced folder** works with a folder managed by a desktop storage client or a tool like Syncthing.
- **Dropbox** and **OneDrive** open sign-in in your default browser. Choose your drive in Prometheia if Microsoft offers several.
- **Google Drive** opens the same browser flow. If the build has no Prometheia OAuth client, create a [Google OAuth desktop client](https://rclone.org/drive/#making-your-own-client-id) and enter its ID and secret in Sync settings. Enable the Google Drive API and use the same client across your devices. The built-in client uses Google’s per-file permission and a Prometheia folder in My Drive. An independently configured legacy rclone remote remains available for an existing sync folder. See the [Prometheia privacy notice](https://mattiko.com/prometheia/privacy/).
- **WebDAV** connects with the server URL and, if required, your username and password or app password. Choose Nextcloud, ownCloud, or generic WebDAV. Use HTTPS for authenticated connections outside localhost.
- **Existing rclone remote** keeps existing connections available and supports other providers. Choose a configured remote name. The Debian package includes the rclone helper for both direct connections and existing remotes.

For a managed release with a Google sign-in button that needs no client fields, supply `PROMETHEIA_GOOGLE_CLIENT_ID` and `PROMETHEIA_GOOGLE_CLIENT_SECRET` when building the desktop package. These values are desktop app credentials and are embedded in the binary. Configure Google’s consent screen and Drive API access for that OAuth client before distributing the build.

Save the connection and choose **Sync now** for the initial transfer. Automatic sync is optional and runs at launch and every five minutes while the app is open. Disconnecting stops sync on that device and leaves both copies of the library in place.

Prometheia publishes checksummed revisions under a `Prometheia` directory in the destination. The revisions carry library records, and PDF objects are reused by checksum. The live SQLite database, linked Zotero source paths, and agent access settings stay local. For in-app cloud connections, credentials stay in user-only files under the application data directory. Disconnecting removes that saved connection from the device.

Sync folders with Zotero removal records require this update or a newer build on every device.

Sync combines changes to different records and edits to separate fields of the same reference. If two devices change the same reference field differently, sync stops and keeps both versions. The same applies when one device deletes a reference that the other edits, or when devices make competing edits to another type of record. Open **Review conflicts** in Sync & backup and choose **This device** or **In storage** for each conflicting field or record. Prometheia merges independent edits and keeps prior revisions in the sync destination. Sync & backup shows the last attempt and last successful sync, and Settings marks a failed attempt until it is resolved.
