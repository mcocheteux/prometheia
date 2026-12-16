# Prometheia

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

Linux-first Tauri desktop app with a Rust and SQLite library, a PDF.js reader, and a static browser preview. The separate Rust benchmark exercises a synthetic SQLite full-text index.

## Users

Researchers moving an existing reference library into a local workspace.

## Product Purpose

Import a library, find a reference, open the paper, capture a passage, and cite it. The alpha supports BibTeX and formatted citation export.

## Brand Commitments

Use Zotero and Omabib as workflow references. Draw on Revolut's type hierarchy, grouped controls and concentrated color while giving the research workspace its own identity.

## Browser connector

The Manifest V3 connector adds a **Save to Prometheia** toolbar button. It previews citation tags or structured article metadata from the active tab and hands off to the existing desktop capture dialog for collection selection, DOI matching, and PDF attachment. Article links can supply a direct PDF URL.

The first version uses Prometheia's registered desktop link. A later Native Messaging host could support an in-browser library picker and attach a PDF the browser can access. Qualify browser and platform support before distributing the connector. [Chrome active-tab access](https://developer.chrome.com/docs/extensions/develop/concepts/activeTab) · [Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)
