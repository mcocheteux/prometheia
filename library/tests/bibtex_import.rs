use prometheia_library::{BibliographyReference, BibtexReference, Library};
use serde_json::json;
use tempfile::tempdir;

fn reference(key: &str, title: &str, doi: &str) -> BibtexReference {
    serde_json::from_value(json!({
        "title": title,
        "kind": "journalArticle",
        "fields": {"citationKey":key,"DOI":doi,"date":"2026-03","publicationTitle":"Field Methods"},
        "creators": [{"given":"Ana","family":"García","role":"author","literal":false}],
        "tags": ["fieldwork"],
    }))
    .unwrap()
}

#[test]
fn previews_and_reuses_entries_in_an_existing_collection_without_overwriting_edits() {
    let path = tempdir().unwrap();
    let library = Library::open(path.path()).unwrap();
    library.create_collection("Articles", None).unwrap();
    let destination = library.snapshot().unwrap().collections.pop().unwrap();
    library
        .add_reference_details(
            "Existing paper",
            "Original author",
            "2024",
            "https://doi.org/10.1234/Test",
            "",
            "",
        )
        .unwrap();
    let input = [
        reference("withDoi", "Imported metadata", "10.1234/test"),
        reference("withoutDoi", "New paper", ""),
        reference("withoutDoi", "New paper", ""),
    ];
    let preview = library
        .import_bibtex_references(&input, Some(&destination.id), true)
        .unwrap();
    assert_eq!(
        (preview.added, preview.existing, preview.conflicts),
        (1, 2, 0)
    );
    assert_eq!(library.snapshot().unwrap().references.len(), 1);

    let imported = library
        .import_bibtex_references(&input, Some(&destination.id), false)
        .unwrap();
    assert_eq!((imported.added, imported.existing), (1, 2));
    let items = library.snapshot().unwrap().references;
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .all(|item| item.collections == [destination.id.clone()])
    );
    let new = items.iter().find(|item| item.title == "New paper").unwrap();
    assert_eq!(new.creators[0].family, "García");
    assert_eq!(new.fields["citationKey"], "withoutDoi");
    assert_eq!(new.fields["publicationTitle"], "Field Methods");
    assert!(items.iter().any(|item| item.title == "Existing paper"));

    library
        .update_reference(&new.id, "Locally edited", "Ana García", "2026-03")
        .unwrap();
    let repeat = library
        .import_bibtex_references(&input, Some(&destination.id), false)
        .unwrap();
    assert_eq!((repeat.added, repeat.existing), (0, 3));
    assert!(
        library
            .snapshot()
            .unwrap()
            .references
            .iter()
            .any(|item| item.id == new.id && item.title == "Locally edited")
    );
}

#[test]
fn skips_ambiguous_dois_and_rolls_back_invalid_batches() {
    let path = tempdir().unwrap();
    let library = Library::open(path.path()).unwrap();
    for title in ["First paper", "Second paper"] {
        library
            .add_reference_details(title, "Author", "2026", "10.1234/conflict", "", "")
            .unwrap();
    }
    let imported = library
        .import_bibtex_references(
            &[reference("duplicate", "Another copy", "10.1234/conflict")],
            None,
            false,
        )
        .unwrap();
    assert_eq!(
        (imported.added, imported.existing, imported.conflicts),
        (0, 0, 1)
    );
    assert!(
        library
            .import_bibtex_references(
                &[
                    reference("valid", "Could be inserted", ""),
                    reference("invalid", "", "")
                ],
                None,
                false,
            )
            .is_err()
    );
    assert_eq!(library.snapshot().unwrap().references.len(), 2);
}

#[test]
fn shared_bibliography_import_matches_ris_dois_and_reuses_titled_records_on_reimport() {
    let path = tempdir().unwrap();
    let library = Library::open(path.path()).unwrap();
    library
        .import_bibtex_references(
            &[reference("first", "Original BibTeX paper", "10.1234/field")],
            None,
            false,
        )
        .unwrap();
    let input: Vec<BibliographyReference> = serde_json::from_value(json!([
        {"title":"Same paper in a RIS file","kind":"journalArticle","fields":{"DOI":"https://doi.org/10.1234/field"},
         "creators":[],"tags":[]},
        {"title":"New chapter","kind":"bookSection","fields":{"bookTitle":"Handbook","date":"2025-03","pages":"25-32"},
         "creators":[{"given":"Ana","family":"García","role":"editor","literal":false}],"tags":["field methods"]}
    ])).unwrap();
    let preview = library.import_bibliography(&input, None, true).unwrap();
    assert_eq!((preview.added, preview.existing), (1, 1));
    assert_eq!(library.snapshot().unwrap().references.len(), 1);
    library.import_bibliography(&input, None, false).unwrap();
    let snapshot = library.snapshot().unwrap();
    let imported = snapshot
        .references
        .iter()
        .find(|row| row.title == "New chapter")
        .unwrap();
    assert_eq!(imported.creators[0].role, "editor");
    assert_eq!(imported.fields["bookTitle"], "Handbook");
    assert_eq!(imported.tags, ["field methods"]);
    library
        .update_reference(&imported.id, "Edited chapter", "", "2025")
        .unwrap();
    let repeated = library.import_bibliography(&input, None, false).unwrap();
    assert_eq!((repeated.added, repeated.existing), (0, 2));
    let titles = library
        .snapshot()
        .unwrap()
        .references
        .into_iter()
        .map(|row| row.title)
        .collect::<Vec<_>>();
    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"Original BibTeX paper".into()));
    assert!(titles.contains(&"Edited chapter".into()));
}
