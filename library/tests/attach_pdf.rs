use prometheia_library::{BibtexReference, Library};
use serde_json::json;
use std::fs;
use tempfile::tempdir;

const PDF: &[u8] = b"%PDF-1.7\nSynthetic attachment\n";

fn citation(library: &Library, key: &str) -> String {
    let reference: BibtexReference = serde_json::from_value(json!({
        "title": key,
        "kind": "journalArticle",
        "fields": {"citationKey":key,"date":"2026"},
        "creators": [],
        "tags": [],
    }))
    .unwrap();
    library
        .import_bibtex_references(&[reference], None, false)
        .unwrap();
    library
        .snapshot()
        .unwrap()
        .references
        .into_iter()
        .find(|row| row.fields["citationKey"] == key)
        .unwrap()
        .id
}

#[test]
fn associates_an_existing_citation_with_pdf_bytes_and_deduplicates_repeats() {
    let work = tempdir().unwrap();
    let root = work.path().join("library");
    let library = Library::open(&root).unwrap();
    let first = citation(&library, "first");
    let second = citation(&library, "second");
    let source = work.path().join("Study.pdf");
    fs::write(&source, PDF).unwrap();
    assert!(library.attach_pdf(&first, &source).unwrap());
    assert!(!library.attach_pdf(&first, &source).unwrap());
    assert!(library.attach_pdf(&second, &source).unwrap());

    let items = library.snapshot().unwrap().references;
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|row| row.attachments.len() == 1));
    let attachment = &items
        .iter()
        .find(|row| row.id == first)
        .unwrap()
        .attachments[0];
    assert_eq!(attachment.filename, "Study.pdf");
    let (_, object) = library.pdf_source(&attachment.id).unwrap();
    assert_eq!(fs::read(&object).unwrap(), PDF);
    assert_eq!(fs::read_dir(root.join("pdfs")).unwrap().count(), 1);
    assert_eq!(fs::read(&source).unwrap(), PDF);

    let other = Library::open(work.path().join("other-device")).unwrap();
    let same_reference = citation(&other, "first");
    assert!(other.attach_pdf(&same_reference, &source).unwrap());
    assert_eq!(
        other.snapshot().unwrap().references[0].attachments[0].id,
        attachment.id
    );
}

#[test]
fn preserves_merged_attachments_and_recovers_known_bytes_without_adding_records() {
    let work = tempdir().unwrap();
    let library = Library::open(work.path().join("library")).unwrap();
    let keeper = citation(&library, "keeper");
    let alias = citation(&library, "alias");
    let source = work.path().join("Study.pdf");
    fs::write(&source, PDF).unwrap();
    assert!(library.attach_pdf(&alias, &source).unwrap());
    let snapshot = library.snapshot().unwrap();
    let id = snapshot
        .references
        .iter()
        .find(|row| row.id == alias)
        .unwrap()
        .attachments[0]
        .id
        .clone();
    let (_, path) = library.pdf_source(&id).unwrap();
    library.merge_refs(&keeper, &alias).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(!library.attach_pdf(&keeper, &source).unwrap());
    assert_eq!(fs::read(path).unwrap(), PDF);
    assert!(!library.attach_pdf(&alias, &source).unwrap());

    let unreadable = work.path().join("Unreadable.pdf");
    fs::write(&unreadable, b"This is not a PDF").unwrap();
    assert!(library.attach_pdf(&keeper, &unreadable).is_err());
    assert!(library.attach_pdf("removed", &source).is_err());
    let snapshot = library.snapshot().unwrap();
    assert_eq!(
        snapshot
            .references
            .iter()
            .map(|row| row.attachments.len())
            .sum::<usize>(),
        1
    );
    assert_eq!(
        snapshot
            .references
            .iter()
            .find(|row| row.id == alias)
            .unwrap()
            .attachments[0]
            .id,
        id
    );

    let (_, original) = library.pdf_source(&id).unwrap();
    fs::remove_file(original).unwrap();
    let replacement = work.path().join("Replacement.pdf");
    fs::write(&replacement, b"%PDF-1.7\nReplacement attachment\n").unwrap();
    library.locate_pdf(&id, &replacement).unwrap();
    assert!(library.attach_pdf(&alias, &source).unwrap());
    assert!(!library.attach_pdf(&keeper, &source).unwrap());
}
