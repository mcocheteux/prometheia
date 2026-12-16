use prometheia_library::Library;
use prometheia_library::export_csl_json;
use std::fs;

#[test]
fn linked_exports_update_generated_content_and_preserve_external_edits() {
    let temp = tempfile::tempdir().unwrap();
    let app_data = temp.path().join("app");
    let path = temp.path().join("references.bib");
    let library = Library::open(&app_data).unwrap();
    let first = library
        .update_linked_bibtex(&path, "% first", None)
        .unwrap();
    assert!(
        library
            .update_linked_bibtex(&path, "% replacement", None)
            .is_err()
    );
    let library = Library::open(&app_data).unwrap();
    let second = library
        .update_linked_bibtex(&path, "% second", Some(&first))
        .unwrap();
    assert_ne!(first, second);
    assert_eq!(
        library
            .update_linked_bibtex(&path, "% second", Some(&first))
            .unwrap(),
        second
    );
    fs::write(&path, "% edited by another app").unwrap();
    assert!(
        library
            .update_linked_bibtex(&path, "% third", Some(&second))
            .is_err()
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "% edited by another app");
}

#[test]
fn one_off_bibtex_export_replaces_the_selected_file() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("collection.bib");
    std::fs::write(&file, "Earlier bibliography").unwrap();

    prometheia_library::export_bibtex(&file, "@book{example}\n").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "@book{example}\n");

    let other = directory.path().join("collection.txt");
    std::fs::write(&other, "Existing notes").unwrap();
    assert!(prometheia_library::export_bibtex(&other, "Invalid destination").is_err());
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "Existing notes");
}

#[test]
fn one_off_csl_json_export_checks_extension_and_replaces_the_selected_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("references.json");
    std::fs::write(&path, "previous contents").unwrap();
    let contents = "[{\"id\":\"Study-2\",\"type\":\"article-journal\"}]\n";
    export_csl_json(&path, contents).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), contents);
    let wrong = dir.path().join("references.bib");
    std::fs::write(&wrong, "keep the BibTeX").unwrap();
    assert!(export_csl_json(&wrong, contents).is_err());
    assert_eq!(std::fs::read_to_string(&wrong).unwrap(), "keep the BibTeX");
}
