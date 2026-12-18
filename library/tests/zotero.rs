use prometheia_library::Library;
use rusqlite::Connection;
use std::fs;
use tempfile::tempdir;

// Minimal fixture using the same tables and field names as Zotero's userdata.sql.
const FIXTURE: &str = r#"
CREATE TABLE items(itemID, itemTypeID, libraryID, key);
CREATE TABLE itemTypesCombined(itemTypeID, typeName);
CREATE TABLE fieldsCombined(fieldID, fieldName);
CREATE TABLE itemData(itemID, fieldID, valueID);
CREATE TABLE itemDataValues(valueID, value);
CREATE TABLE itemCreators(itemID, creatorID, orderIndex);
CREATE TABLE creators(creatorID, firstName, lastName);
CREATE TABLE itemTags(itemID, tagID);
CREATE TABLE tags(tagID, name);
CREATE TABLE collections(collectionID, parentCollectionID, libraryID, key, collectionName);
CREATE TABLE deletedCollections(collectionID);
CREATE TABLE collectionItems(collectionID, itemID, orderIndex);
CREATE TABLE itemAttachments(itemID, parentItemID, path, contentType);
CREATE TABLE itemNotes(itemID, parentItemID, note, title);
CREATE TABLE itemAnnotations(itemID, parentItemID, type, authorName, text, comment, color, pageLabel, sortIndex, position);
CREATE TABLE deletedItems(itemID);
CREATE TABLE groups(libraryID, groupID, name);
INSERT INTO itemTypesCombined VALUES (1,'journalArticle'),(2,'attachment'),(3,'note'),(4,'annotation');
INSERT INTO items VALUES (1,1,1,'ARTICLE1'),(2,2,1,'FILEONE2'),(3,3,1,'NOTEONE3'),(4,4,1,'HIGHLIT4'),
 (5,2,1,'VANISH05'),(6,3,1,'STANDAL6'),(7,2,1,'LINKED07'),(8,1,1,'DELETED8'),
 (9,3,1,'FILETXT9'),(10,4,1,'HIGHLT10'),(12,1,3,'ARTICLE1'),(13,2,1,'TRAVER13'),
 (14,2,1,'SYMLNK14'),(15,4,1,'HITMISS5'),(16,2,1,'OUTSID16'),(17,2,1,'LINKAB17');
INSERT INTO fieldsCombined VALUES (1,'title'),(2,'date'),(3,'abstractNote'),(4,'citationKey');
INSERT INTO itemDataValues VALUES (1,'A real imported title'),(2,'2026-02-14'),(3,'A useful abstract'),(4,'unique-key');
INSERT INTO itemData VALUES (1,1,1),(1,2,2),(1,3,3),(1,4,4);
INSERT INTO creators VALUES (1,'Ada','Lovelace');
INSERT INTO itemCreators VALUES (1,1,0);
INSERT INTO tags VALUES (1,'research');
INSERT INTO itemTags VALUES (1,1);
INSERT INTO groups VALUES (3,333,'Shared research');
INSERT INTO collections VALUES (10,NULL,1,'ROOTCOL1','Root collection'),
 (11,10,1,'SUBCOLL2','Nested collection'),(12,NULL,3,'ROOTCOL1','Group collection'),
 (13,NULL,1,'TRASHCO2','Trashed collection');
INSERT INTO deletedCollections VALUES (13);
INSERT INTO collectionItems VALUES (10,1,0),(11,1,0),(11,6,1),(12,12,0),(11,8,2),(13,1,0);
INSERT INTO itemAttachments VALUES (2,1,'storage:paper.pdf','application/pdf'),
 (5,1,'storage:missing.pdf','application/pdf'),(7,1,'attachments:nested/linked.pdf','application/pdf'),
 (13,1,'storage:../escape.pdf','application/pdf'),(14,1,'storage:symlink.pdf','application/pdf'),
 (16,8,'storage:trashed.pdf','application/pdf');
INSERT INTO itemNotes VALUES (3,1,'<p>Important <em>note</em></p>','Child note'),
 (6,NULL,'<p>Independent note</p>','Standalone note'),(9,2,'<ul><li>Attachment note</li></ul>','Attached note'),
 (2,1,'<p>Legacy PDF note</p>','PDF note');
INSERT INTO itemAnnotations VALUES (4,2,1,'Reader','Important sentence','Margin note','#ffcc66','iv','00000|000010|00000',
 '{"pageIndex":0,"rects":[[20,40,130,60]]}'),
 (10,2,2,'Reader','','Sticky note','#ffcc66','iv','00000|000011|00000','{"pageIndex":0}'),
 (15,5,1,'Reader','PDF missing but highlight survives','','#ffcc66','1','00000|000012|00000','{"pageIndex":0}');
INSERT INTO deletedItems VALUES (8);
"#;

#[test]
fn imports_nested_collections_notes_pdf_bytes_and_annotations_without_duplication() {
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&path).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    let stored = source.path().join("storage/FILEONE2");
    let linked = source.path().join("linked");
    let symlinked = source.path().join("storage/SYMLNK14");
    fs::create_dir_all(&stored).unwrap();
    fs::create_dir_all(linked.join("nested")).unwrap();
    fs::create_dir_all(&symlinked).unwrap();
    let pdf = b"%PDF-1.4\nA mock PDF byte stream for importer verification\n%%EOF";
    fs::write(stored.join("paper.pdf"), pdf).unwrap();
    fs::write(linked.join("nested/linked.pdf"), pdf).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(stored.join("paper.pdf"), symlinked.join("symlink.pdf")).unwrap();
    source_db
        .execute(
            "INSERT INTO itemAttachments VALUES (17,1,?1,'application/pdf')",
            [linked.join("nested/linked.pdf").to_str().unwrap()],
        )
        .unwrap();
    drop(source_db);
    let source_before = fs::read(&path).unwrap();

    let library = Library::open(destination.path()).unwrap();
    let initial_preview = library.preview_zotero(&path, None).unwrap();
    assert_eq!(initial_preview.references, 3);
    assert_eq!(initial_preview.collections, 3);
    assert_eq!(initial_preview.memberships, 4);
    assert_eq!(initial_preview.pdfs, 1);
    assert_eq!(initial_preview.notes, 4);
    assert_eq!(initial_preview.highlights, 2);
    assert_eq!(initial_preview.other_annotations, 1);
    assert!(library.snapshot().unwrap().references.is_empty());

    let report = library.import_zotero(&path, Some(&linked)).unwrap();
    assert_eq!(report.pdfs, 3);
    assert_eq!(report.missing_pdfs.len(), 3);
    assert!(
        report
            .missing_pdfs
            .iter()
            .any(|entry| entry.reason == "Invalid attachment path")
    );
    assert_eq!(source_before, fs::read(&path).unwrap());
    assert_eq!(fs::read(stored.join("paper.pdf")).unwrap(), pdf);
    let snapshot = library.snapshot().unwrap();
    let root = snapshot
        .collections
        .iter()
        .find(|row| row.name == "Root collection")
        .unwrap();
    let nested = snapshot
        .collections
        .iter()
        .find(|row| row.name == "Nested collection")
        .unwrap();
    assert_eq!(nested.parent.as_deref(), Some(root.id.as_str()));
    assert_eq!(
        snapshot
            .collections
            .iter()
            .find(|row| row.name == "Group collection")
            .unwrap()
            .library,
        "Shared research"
    );
    let record = snapshot
        .references
        .iter()
        .find(|row| row.title == "A real imported title")
        .unwrap();
    assert_eq!(record.collections.len(), 2);
    assert_eq!(record.authors, ["Ada Lovelace"]);
    assert_eq!(record.tags, ["research"]);
    assert_eq!(record.fields["citationKey"], "unique-key");
    assert_eq!(record.notes.len(), 3);
    assert_eq!(
        record
            .notes
            .iter()
            .filter(|row| row.attachment.is_some())
            .count(),
        2
    );
    assert!(
        record
            .notes
            .iter()
            .any(|row| row.html == "<p>Important <em>note</em></p>")
    );
    assert_eq!(record.annotations[0].position["rects"][0][2], 130);
    assert_eq!(record.annotations[0].author, "Reader");
    assert_eq!(record.annotations[0].page_label, "iv");
    assert!(
        record
            .annotations
            .iter()
            .any(|row| row.text.starts_with("PDF missing"))
    );
    assert_eq!(
        record
            .attachments
            .iter()
            .filter(|row| row.available)
            .count(),
        3
    );
    let attachment = record
        .attachments
        .iter()
        .find(|row| row.filename == "paper.pdf")
        .unwrap();
    assert_eq!(library.pdf(&attachment.id).unwrap(), pdf);
    assert_eq!(
        fs::read_dir(destination.path().join("pdfs"))
            .unwrap()
            .count(),
        1
    );
    let standalone = snapshot
        .references
        .iter()
        .find(|row| row.kind == "note")
        .unwrap();
    assert_eq!(standalone.notes[0].title, "Standalone note");
    let record_id = record.id.clone();

    library
        .update_reference_details(
            &record_id,
            "Edited locally",
            "Local Author",
            "2026",
            Some("local tag"),
            Some(std::slice::from_ref(&nested.id)),
        )
        .unwrap();
    library.star(&record_id, true).unwrap();
    let missing = source.path().join("storage/VANISH05");
    fs::create_dir_all(&missing).unwrap();
    fs::write(missing.join("missing.pdf"), b"%PDF-1.4\nRecovered").unwrap();
    let report = library.import_zotero(&path, Some(&linked)).unwrap();
    assert_eq!(report.existing_references, 3);
    assert_eq!(report.pdfs, 4);
    assert_eq!(report.restored_pdfs, 1);
    let reopened = Library::open(destination.path()).unwrap();
    let snapshot = reopened.snapshot().unwrap();
    assert_eq!(snapshot.references.len(), 3);
    let record = snapshot
        .references
        .iter()
        .find(|row| row.id == record_id)
        .unwrap();
    assert_eq!(record.title, "Edited locally");
    assert_eq!(record.authors, ["Local Author"]);
    assert_eq!(record.tags, ["local tag"]);
    assert_eq!(
        record.collections.as_slice(),
        std::slice::from_ref(&nested.id)
    );
    assert!(record.starred);
    assert!(
        record
            .attachments
            .iter()
            .find(|row| row.filename == "missing.pdf")
            .unwrap()
            .available
    );
    assert_eq!(record.notes.len(), 3);
    assert_eq!(record.annotations.len(), 3);
}

#[test]
fn locates_missing_pdfs_in_review_or_in_the_library_and_keeps_recovered_bytes() {
    use std::collections::BTreeMap;

    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let database = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&database).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    source_db
        .execute(
            "UPDATE itemAttachments SET path='attachments:external-copy' WHERE itemID=7",
            [],
        )
        .unwrap();
    drop(source_db);

    let library = Library::open(destination.path()).unwrap();
    let preview = library.preview_zotero(&database, None).unwrap();
    let stored = preview
        .missing_pdfs
        .iter()
        .find(|file| file.filename == "paper.pdf")
        .unwrap();
    let extensionless = preview
        .missing_pdfs
        .iter()
        .find(|file| file.filename == "external-copy")
        .unwrap();
    let pdf = source.path().join("located.pdf");
    let bytes = b"%PDF-1.4\nSelected original";
    fs::write(&pdf, bytes).unwrap();
    let invalid = source.path().join("unreadable.pdf");
    fs::write(&invalid, b"Not a PDF").unwrap();
    let invalid_locations = BTreeMap::from([(stored.id.clone(), invalid.clone())]);
    assert!(
        library
            .preview_zotero_with_locations(&database, None, &invalid_locations)
            .is_err()
    );
    assert!(
        library
            .import_zotero_with_locations(&database, None, &invalid_locations)
            .is_err()
    );
    assert!(library.snapshot().unwrap().references.is_empty());

    let locations = BTreeMap::from([(stored.id.clone(), pdf.clone())]);
    let preview_with_location = library
        .preview_zotero_with_locations(&database, None, &locations)
        .unwrap();
    assert_eq!(preview_with_location.pdfs, 1);
    assert!(
        !preview_with_location
            .missing_pdfs
            .iter()
            .any(|file| file.id == stored.id)
    );
    assert!(library.snapshot().unwrap().references.is_empty());
    assert_eq!(
        library
            .import_zotero_with_locations(&database, None, &locations)
            .unwrap()
            .pdfs,
        1
    );
    assert_eq!(library.pdf(&stored.id).unwrap(), bytes);

    let snapshot = library.snapshot().unwrap();
    let reference = snapshot
        .references
        .iter()
        .find(|row| row.attachments.iter().any(|a| a.id == stored.id))
        .unwrap();
    let reference_id = reference.id.clone();
    let attachment_ids = reference
        .attachments
        .iter()
        .map(|a| a.id.clone())
        .collect::<Vec<_>>();
    let note_ids = reference
        .notes
        .iter()
        .map(|n| n.id.clone())
        .collect::<Vec<_>>();
    let highlight = &reference.annotations[0];
    let highlight_id = highlight.id.clone();
    let original_placement = highlight.position.clone();
    library
        .change_highlight(
            &highlight_id,
            prometheia_library::HighlightText {
                text: "My wording".into(),
                comment: "My local comment".into(),
                color: "#ffee66".into(),
            },
        )
        .unwrap();
    assert!(
        reference
            .attachments
            .iter()
            .any(|a| a.id == extensionless.id && a.missing_pdf_reason.is_some())
    );

    assert!(library.locate_pdf(&extensionless.id, &invalid).is_err());
    assert!(library.locate_pdf(&stored.id, &pdf).is_err());
    library.locate_pdf(&extensionless.id, &pdf).unwrap();
    assert_eq!(library.pdf(&extensionless.id).unwrap(), bytes);

    // Reimport from a source that now has a different file for a recovered attachment.
    let original = source.path().join("storage/FILEONE2");
    fs::create_dir_all(&original).unwrap();
    fs::write(
        original.join("paper.pdf"),
        b"%PDF-1.4\nDifferent Zotero file",
    )
    .unwrap();
    let report = library.import_zotero(&database, None).unwrap();
    assert_eq!(report.existing_references, 3);
    assert_eq!(report.pdfs, 2);
    assert_eq!(report.restored_pdfs, 0);
    assert!(
        !report
            .missing_pdfs
            .iter()
            .any(|file| file.id == stored.id || file.id == extensionless.id)
    );
    let after = library.snapshot().unwrap();
    let reference = after
        .references
        .iter()
        .find(|r| r.id == reference_id)
        .unwrap();
    assert_eq!(after.references.len(), 3);
    assert_eq!(
        reference
            .attachments
            .iter()
            .map(|a| a.id.clone())
            .collect::<Vec<_>>(),
        attachment_ids
    );
    assert_eq!(
        reference
            .notes
            .iter()
            .map(|n| n.id.clone())
            .collect::<Vec<_>>(),
        note_ids
    );
    let highlight = reference
        .annotations
        .iter()
        .find(|a| a.id == highlight_id)
        .unwrap();
    assert_eq!(highlight.text, "My wording");
    assert_eq!(highlight.position, original_placement);
    assert_eq!(library.pdf(&stored.id).unwrap(), bytes);
    assert_eq!(library.pdf(&extensionless.id).unwrap(), bytes);

    let objects = destination.path().join("pdfs");
    let path = fs::read_dir(objects)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::remove_file(path).unwrap();
    assert!(library.pdf(&stored.id).is_err());
    let local_state = library.snapshot().unwrap();
    let attachment = local_state
        .references
        .iter()
        .flat_map(|r| &r.attachments)
        .find(|a| a.id == stored.id)
        .unwrap();
    assert!(!attachment.available && attachment.missing_pdf_reason.is_some());
    let restored = library.import_zotero(&database, None).unwrap();
    assert_eq!(restored.restored_pdfs, 1);
    assert_eq!(
        library.pdf(&stored.id).unwrap(),
        b"%PDF-1.4\nDifferent Zotero file"
    );
}

#[test]
fn rejects_unrelated_sqlite_and_persists_pdf_and_manual_capture() {
    let root = tempdir().unwrap();
    let unrelated = root.path().join("other.sqlite");
    Connection::open(&unrelated)
        .unwrap()
        .execute("CREATE TABLE unrelated(a)", [])
        .unwrap();
    let library = Library::open(root.path().join("data")).unwrap();
    assert!(
        library
            .preview_zotero(&unrelated, None)
            .unwrap_err()
            .to_string()
            .contains("not a supported Zotero library")
    );
    let pdf = root.path().join("paper.pdf");
    fs::write(&pdf, b"Not a PDF").unwrap();
    assert!(library.add_pdf(&pdf).is_err());
    assert!(library.snapshot().unwrap().references.is_empty());
    fs::write(&pdf, b"%PDF-1.5\nTest").unwrap();
    library.add_pdf(&pdf).unwrap();
    library.add_pdf(&pdf).unwrap();
    library
        .add_reference("My research", "Ada Lovelace; Marie Curie", "2026")
        .unwrap();
    let references = Library::open(root.path().join("data"))
        .unwrap()
        .snapshot()
        .unwrap()
        .references;
    assert_eq!(references.len(), 2);
    assert_eq!(
        references
            .iter()
            .find(|item| item.title == "My research")
            .unwrap()
            .authors
            .len(),
        2
    );
}

#[test]
fn a_failed_import_leaves_no_committed_records_or_new_pdf_objects() {
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&path).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    let stored = source.path().join("storage/FILEONE2");
    fs::create_dir_all(&stored).unwrap();
    fs::write(stored.join("paper.pdf"), b"%PDF-1.4\nA copied PDF").unwrap();
    let library = Library::open(destination.path()).unwrap();
    let destination_db = Connection::open(destination.path().join("library.sqlite")).unwrap();
    destination_db
        .execute_batch(
            "CREATE TRIGGER reject_note BEFORE INSERT ON notes
      BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;",
        )
        .unwrap();

    assert!(library.import_zotero(&path, None).is_err());
    let snapshot = library.snapshot().unwrap();
    assert!(snapshot.references.is_empty());
    assert!(snapshot.collections.is_empty());
    assert_eq!(
        fs::read_dir(destination.path().join("pdfs"))
            .unwrap()
            .count(),
        0
    );

    destination_db
        .execute_batch("DROP TRIGGER reject_note")
        .unwrap();
    assert_eq!(library.import_zotero(&path, None).unwrap().pdfs, 1);
}

#[test]
fn edit_overrides_survive_reimport_and_new_annotations_keep_geometry() {
    use prometheia_library::{HighlightPlacement, HighlightText};
    use serde_json::json;

    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&path).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    let library = Library::open(destination.path()).unwrap();
    library.import_zotero(&path, None).unwrap();

    let snapshot = library.snapshot().unwrap();
    let reference = snapshot
        .references
        .iter()
        .find(|row| row.title == "A real imported title")
        .unwrap();
    let imported = reference
        .annotations
        .iter()
        .find(|row| row.text == "Important sentence")
        .unwrap();
    let prior_geometry = imported.position.clone();
    let id = imported.id.clone();
    let local_note = reference
        .notes
        .iter()
        .find(|row| row.title == "Child note")
        .unwrap();
    let note_id = local_note.id.clone();
    let deleted = reference
        .notes
        .iter()
        .find(|row| row.title == "PDF note")
        .unwrap();
    library.remove_reader_note(&deleted.id).unwrap();
    library
        .change_reader_note(&note_id, "Edited note", "My own notes\nSecond line")
        .unwrap();
    library
        .create_reader_note_at(
            &reference.id,
            Some(&imported.attachment),
            "New note",
            "Read again.",
            Some(serde_json::from_value(json!({"pageIndex":1,"rects":[[10,20,90,35]]})).unwrap()),
        )
        .unwrap();
    library
        .change_highlight(
            &id,
            HighlightText {
                text: "My wording".into(),
                comment: "My comment".into(),
                color: "#7bb5ff".into(),
            },
        )
        .unwrap();
    let local_placement: HighlightPlacement =
        serde_json::from_value(json!({"pageIndex":1,"rects":[[10,20,90,35]]})).unwrap();
    let local = library
        .create_highlight(
            &imported.attachment,
            "ii",
            local_placement,
            HighlightText {
                text: "Read this".into(),
                comment: "Check the table".into(),
                color: "#ffcc66".into(),
            },
        )
        .unwrap();

    source_db
        .execute(
            "UPDATE itemNotes SET note='<p>Refreshed source</p>' WHERE itemID=3",
            [],
        )
        .unwrap();
    source_db
        .execute(
            "UPDATE itemAnnotations SET text='Refreshed source' WHERE itemID=4",
            [],
        )
        .unwrap();
    library.import_zotero(&path, None).unwrap();
    let reopened = Library::open(destination.path()).unwrap();
    let snapshot = reopened.snapshot().unwrap();
    let record = snapshot
        .references
        .iter()
        .find(|row| row.id == reference.id)
        .unwrap();
    let annotated = record.annotations.iter().find(|row| row.id == id).unwrap();
    assert_eq!(annotated.text, "My wording");
    assert_eq!(annotated.position, prior_geometry);
    assert_eq!(annotated.color, "#7bb5ff");
    let new = record
        .annotations
        .iter()
        .find(|row| row.id == local)
        .unwrap();
    assert_eq!(new.page_label, "ii");
    assert_eq!(
        new.position,
        json!({"pageIndex":1,"rects":[[10.0,20.0,90.0,35.0]]})
    );
    let edited = record.notes.iter().find(|row| row.id == note_id).unwrap();
    assert_eq!(edited.title, "Edited note");
    assert_eq!(edited.html, "<p>Refreshed source</p>");
    assert_eq!(
        edited.plain_text.as_deref(),
        Some("My own notes\nSecond line")
    );
    let linked_note = record
        .notes
        .iter()
        .find(|row| row.title == "New note")
        .unwrap();
    assert_eq!(
        linked_note.position,
        Some(json!({"pageIndex":1,"rects":[[10.0,20.0,90.0,35.0]]}))
    );
    assert!(!record.notes.iter().any(|row| row.title == "PDF note"));
    library.remove_highlight(&id).unwrap();
    library.import_zotero(&path, None).unwrap();
    assert!(
        !library
            .snapshot()
            .unwrap()
            .references
            .into_iter()
            .flat_map(|row| row.annotations)
            .any(|annotation| annotation.id == id)
    );
    library.restore_highlight(&id).unwrap();
    library.restore_reader_note(&deleted.id).unwrap();
    let restored = library.snapshot().unwrap();
    let record = restored
        .references
        .iter()
        .find(|row| row.id == reference.id)
        .unwrap();
    let highlight = record.annotations.iter().find(|row| row.id == id).unwrap();
    assert_eq!(highlight.text, "My wording");
    assert_eq!(highlight.position, prior_geometry);
    assert!(record.notes.iter().any(|row| row.id == deleted.id));
}

#[test]
fn agent_scope_is_opt_in_is_checked_on_every_lookup_and_does_not_inherit_children() {
    use prometheia_library::AgentLibrary;
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&path).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    let stored = source.path().join("storage/FILEONE2");
    fs::create_dir_all(&stored).unwrap();
    fs::write(stored.join("paper.pdf"), b"%PDF-1.4\nAn imported file").unwrap();
    let library = Library::open(destination.path()).unwrap();
    library.import_zotero(&path, None).unwrap();
    let data = library.snapshot().unwrap();
    let root = data
        .collections
        .iter()
        .find(|row| row.name == "Root collection")
        .unwrap();
    let nested = data
        .collections
        .iter()
        .find(|row| row.name == "Nested collection")
        .unwrap();
    let shared = data
        .references
        .iter()
        .find(|row| row.title == "A real imported title")
        .unwrap();
    let unshared = data
        .references
        .iter()
        .find(|row| row.title == "Standalone note")
        .unwrap();
    let file = shared.attachments.iter().find(|row| row.available).unwrap();
    let agent = AgentLibrary::new(destination.path());
    assert!(!library.agent_access().unwrap().configured);
    assert!(!agent.scope().unwrap().enabled);
    assert!(agent.paper(&shared.id).is_err());
    assert!(agent.pdf(&file.id).is_err());

    library
        .set_agent_access(true, std::slice::from_ref(&root.id))
        .unwrap();
    let raw = Connection::open(destination.path().join("library.sqlite")).unwrap();
    // Model an existing library that hasn't been opened by the updated app yet.
    raw.execute_batch(
        "DROP TRIGGER agent_reset_note_permission; DROP TABLE agent_note_permission;",
    )
    .unwrap();
    assert!(!agent.scope().unwrap().allow_note_creation);
    assert!(
        agent
            .create_note(&shared.id, "Legacy", "Permission is absent")
            .is_err()
    );
    let library = Library::open(destination.path()).unwrap();
    assert!(!library.agent_access().unwrap().allow_note_creation);
    assert_eq!(
        library.agent_access().unwrap().collection_ids,
        vec![root.id.clone()]
    );
    assert_eq!(agent.scope().unwrap().collections.len(), 1);
    assert_eq!(agent.search("imported title", None, 10).unwrap().len(), 1);
    assert!(
        agent
            .search("imported", Some(&nested.id), 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        agent.paper(&shared.id).unwrap().collection_ids,
        std::slice::from_ref(&root.id)
    );
    assert!(agent.paper(&unshared.id).is_err());
    assert!(agent.annotations(&unshared.id, 0, 0).is_err());
    assert!(agent.note_text(&unshared.notes[0].id, 0).is_err());
    assert_eq!(
        agent.pdf(&file.id).unwrap().bytes().unwrap(),
        b"%PDF-1.4\nAn imported file"
    );
    let annotation = agent.annotations(&shared.id, 0, 0).unwrap();
    assert!(
        annotation
            .highlights
            .iter()
            .any(|row| row.page == Some(1) && row.page_label == "iv")
    );
    let note = annotation
        .notes
        .iter()
        .find(|row| row.title == "Child note")
        .unwrap();
    assert!(
        agent.note_text(&note.id, 0).unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("Important")
    );

    library
        .configure_agent_access(true, true, std::slice::from_ref(&root.id))
        .unwrap();
    assert!(agent.scope().unwrap().allow_note_creation);
    // An older app saves the original permissions with a two-column insert.
    raw.execute("INSERT INTO agent_config VALUES (1,1) ON CONFLICT(singleton) DO UPDATE SET enabled=excluded.enabled", []).unwrap();
    assert!(!agent.scope().unwrap().allow_note_creation);

    library
        .set_agent_access(false, std::slice::from_ref(&root.id))
        .unwrap();
    assert!(agent.scope().unwrap().collections.is_empty());
    assert!(agent.pdf(&file.id).is_err());
    assert!(agent.note_text(&note.id, 0).is_err());

    library.set_agent_access(false, &[]).unwrap();
    let access = library.agent_access().unwrap();
    assert!(access.configured);
    assert!(!access.enabled);
    assert!(access.collection_ids.is_empty());
}

#[test]
fn batches_local_pdfs_once_and_preserves_imported_metadata_and_local_edits() {
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let zotero = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&zotero).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    let stored = source.path().join("storage/FILEONE2");
    fs::create_dir_all(&stored).unwrap();
    let previously_imported = b"%PDF-1.4\nAn imported file";
    fs::write(stored.join("paper.pdf"), previously_imported).unwrap();

    let library = Library::open(destination.path()).unwrap();
    library.import_zotero(&zotero, None).unwrap();
    library.create_collection("Local PDF batch", None).unwrap();
    let before = library.snapshot().unwrap();
    let collection = before
        .collections
        .iter()
        .find(|row| row.name == "Local PDF batch")
        .unwrap();
    let original = before
        .references
        .iter()
        .find(|row| row.title == "A real imported title")
        .unwrap();
    library
        .update_reference(&original.id, "Edited title", "Ada Lovelace", "2026")
        .unwrap();

    let unique = source.path().join("New paper.pdf");
    let copy = source.path().join("Same bytes.pdf");
    let existing = source.path().join("Already in Zotero.pdf");
    let invalid = source.path().join("Unreadable.pdf");
    let missing = source.path().join("Missing.pdf");
    let last = source.path().join("Last paper.pdf");
    fs::write(&unique, b"%PDF-1.7\nLocal research").unwrap();
    fs::write(&copy, fs::read(&unique).unwrap()).unwrap();
    fs::write(&existing, previously_imported).unwrap();
    fs::write(&invalid, b"This is not a PDF").unwrap();
    fs::write(&last, b"%PDF-1.7\nMore research").unwrap();

    let files = [unique, copy, existing, invalid, missing, last];
    let report = library
        .add_local_pdfs(&files, Some(&collection.id))
        .unwrap();
    assert_eq!(
        (report.added, report.existing, report.failures.len()),
        (2, 2, 2)
    );
    assert_eq!(report.failures[0].filename, "Unreadable.pdf");
    assert_eq!(report.failures[1].filename, "Missing.pdf");
    let after = library.snapshot().unwrap();
    assert_eq!(after.references.len(), before.references.len() + 2);
    let imported = after
        .references
        .iter()
        .find(|row| row.id == original.id)
        .unwrap();
    assert_eq!(imported.title, "Edited title");
    assert_eq!(imported.notes.len(), original.notes.len());
    assert_eq!(imported.annotations.len(), original.annotations.len());
    assert_eq!(
        after
            .references
            .iter()
            .filter(|row| row.collections.contains(&collection.id))
            .count(),
        3
    );
    let repeated = library
        .add_local_pdfs(&files, Some(&collection.id))
        .unwrap();
    assert_eq!(
        (repeated.added, repeated.existing, repeated.failures.len()),
        (0, 4, 2)
    );
    assert_eq!(
        library.snapshot().unwrap().references.len(),
        after.references.len()
    );
}

#[test]
fn publication_edits_preserve_imported_fields_and_reject_duplicate_dois_atomically() {
    use prometheia_library::ReferenceEdit;
    use std::collections::BTreeMap;

    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&path).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    source_db.execute_batch(
        "INSERT INTO fieldsCombined VALUES (5,'bookTitle'),(6,'publisher'),(7,'DOI');
         INSERT INTO itemDataValues VALUES (5,'Book container'),(6,'Publisher'),(7,'10.1234/original');
         INSERT INTO itemData VALUES (1,5,5),(1,6,6),(1,7,7);"
    ).unwrap();
    drop(source_db);

    let library = Library::open(destination.path()).unwrap();
    library.import_zotero(&path, None).unwrap();
    let find_paper = || {
        library
            .snapshot()
            .unwrap()
            .references
            .into_iter()
            .find(|paper| paper.title == "A real imported title")
            .unwrap()
    };
    let before = find_paper();
    library
        .add_reference_details("Other paper", "", "", "10.1234/used", "", "")
        .unwrap();
    let invalid = ReferenceEdit {
        title: Some("Attempted overwrite".into()),
        fields: BTreeMap::from([("DOI".into(), "https://doi.org/10.1234/USED".into())]),
        ..ReferenceEdit::default()
    };
    let error = library.edit_reference(&before.id, invalid).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("already belongs to another reference")
    );
    assert_eq!(find_paper().fields, before.fields);

    library
        .edit_reference(
            &before.id,
            ReferenceEdit {
                kind: Some("bookSection".into()),
                fields: BTreeMap::from([
                    ("bookTitle".into(), "Corrected container".into()),
                    ("volume".into(), "2".into()),
                    ("publisher".into(), "".into()),
                    ("DOI".into(), "doi:10.1234/CORRECTED".into()),
                ]),
                ..ReferenceEdit::default()
            },
        )
        .unwrap();
    library.import_zotero(&path, None).unwrap();
    let after = find_paper();
    assert_eq!(before.id, after.id);
    assert_eq!(after.kind, "bookSection");
    assert_eq!(after.fields["bookTitle"], "Corrected container");
    assert_eq!(after.fields["volume"], "2");
    assert_eq!(after.fields["DOI"], "10.1234/corrected");
    assert!(!after.fields.contains_key("publisher"));
    for field in ["date", "citationKey", "abstractNote"] {
        assert_eq!(after.fields[field], before.fields[field]);
    }
    assert_eq!(after.creators[0].family, "Lovelace");
    assert_eq!(after.collections, before.collections);
    assert_eq!(after.notes.len(), before.notes.len());
    assert_eq!(after.attachments.len(), before.attachments.len());
}

#[test]
fn absolute_links_accept_the_selected_path_and_reject_paths_outside_it() {
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let database = source.path().join("zotero.sqlite");
    let actual = source.path().join("Linked articles");
    let outside = source.path().join("Linked articles backup");
    fs::create_dir(&actual).unwrap();
    fs::create_dir(&outside).unwrap();
    let pdf = b"%PDF-1.4\nSelected linked article";
    fs::write(actual.join("inside.pdf"), pdf).unwrap();
    fs::write(outside.join("outside.pdf"), b"%PDF-1.4\nUnselected").unwrap();
    #[cfg(unix)]
    let chosen = {
        let alias = source.path().join("As selected");
        std::os::unix::fs::symlink(&actual, &alias).unwrap();
        std::os::unix::fs::symlink(outside.join("outside.pdf"), actual.join("escape.pdf")).unwrap();
        alias
    };
    #[cfg(not(unix))]
    let chosen = actual.clone();

    let source_db = Connection::open(&database).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    source_db
        .execute(
            "INSERT INTO itemAttachments (itemID,parentItemID,path,contentType)
         VALUES (17,1,?1,'application/pdf')",
            [chosen.join("inside.pdf").to_str().unwrap()],
        )
        .unwrap();
    source_db
        .execute(
            "UPDATE itemAttachments SET path=?1 WHERE itemID=7",
            [outside.join("outside.pdf").to_str().unwrap()],
        )
        .unwrap();
    #[cfg(unix)]
    source_db
        .execute(
            "UPDATE itemAttachments SET path=?1 WHERE itemID=14",
            [chosen.join("escape.pdf").to_str().unwrap()],
        )
        .unwrap();
    drop(source_db);

    let library = Library::open(destination.path()).unwrap();
    let report = library.import_zotero(&database, Some(&chosen)).unwrap();
    assert_eq!(report.pdfs, 1);
    assert!(report.missing_pdfs.iter().any(|entry| {
        entry.filename == "outside.pdf" && entry.reason == "Outside the selected linked PDF folder"
    }));
    #[cfg(unix)]
    assert!(report.missing_pdfs.iter().any(|entry| {
        entry.filename == "escape.pdf" && entry.reason == "Outside the expected attachment folder"
    }));
    let snapshot = library.snapshot().unwrap();
    let attachment = snapshot
        .references
        .iter()
        .flat_map(|paper| &paper.attachments)
        .find(|file| file.filename == "inside.pdf")
        .unwrap();
    assert!(attachment.available);
    assert_eq!(library.pdf(&attachment.id).unwrap(), pdf);
}

#[test]
fn remaps_linked_pdfs_from_another_machine_without_guessing_by_filename() {
    use prometheia_library::ZoteroImportOptions;

    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let database = source.path().join("zotero.sqlite");
    let linked = source.path().join("Current folder");
    fs::create_dir_all(linked.join("sub")).unwrap();
    let right_pdf = b"%PDF-1.4\nNested PDF";
    fs::write(linked.join("sub/paper.pdf"), right_pdf).unwrap();
    fs::write(
        linked.join("paper.pdf"),
        b"%PDF-1.4\nDifferent PDF with the same name",
    )
    .unwrap();
    fs::write(source.path().join("escape.pdf"), b"%PDF-1.4\nOutside root").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        source.path().join("escape.pdf"),
        linked.join("external.pdf"),
    )
    .unwrap();

    let source_db = Connection::open(&database).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    for (id, path) in [
        (2, r"c:\Research\Library\sub\paper.pdf"),
        (5, r"C:\Research\Library-backup\paper.pdf"),
        (7, "attachments:sub/paper.pdf"),
        (13, r"C:\Research\Library\..\escape.pdf"),
        (14, r"C:\Research\Library\external.pdf"),
    ] {
        source_db
            .execute(
                "UPDATE itemAttachments SET path=?2 WHERE itemID=?1",
                (id, path),
            )
            .unwrap();
    }
    let library = Library::open(destination.path()).unwrap();
    let initial = library.import_zotero(&database, Some(&linked)).unwrap();
    assert_eq!(initial.pdfs, 1);
    let unresolved = initial
        .missing_pdfs
        .iter()
        .find(|row| row.id.ends_with("FILEONE2"))
        .unwrap();
    assert_eq!(
        unresolved.linked_path.as_deref(),
        Some(r"c:\Research\Library\sub\paper.pdf")
    );
    let reference = library
        .snapshot()
        .unwrap()
        .references
        .into_iter()
        .find(|row| row.id == "zotero:library:1:ARTICLE1")
        .unwrap();
    library
        .edit_reference(
            &reference.id,
            prometheia_library::ReferenceEdit {
                title: Some("Title edited locally".into()),
                ..Default::default()
            },
        )
        .unwrap();

    let options = ZoteroImportOptions {
        linked_base: Some(&linked),
        previous_linked_base: Some(r"C:\Research\Library\"),
        ..Default::default()
    };
    let preview = library
        .preview_zotero_with_options(&database, &options)
        .unwrap();
    assert_eq!(preview.pdfs, 2);
    assert_eq!(preview.restored_pdfs, 1);
    assert_eq!(
        library
            .import_zotero_with_options(&database, &options)
            .unwrap(),
        preview
    );
    assert!(
        preview
            .missing_pdfs
            .iter()
            .any(|row| row.id.ends_with("VANISH05"))
    );
    assert!(
        preview
            .missing_pdfs
            .iter()
            .any(|row| row.reason == "Invalid attachment path")
    );
    #[cfg(unix)]
    assert!(
        preview
            .missing_pdfs
            .iter()
            .any(|row| row.reason == "Outside the expected attachment folder")
    );
    assert_eq!(library.pdf(&unresolved.id).unwrap(), right_pdf);

    // Reimport can resolve another moved root without replacing the recovered attachment.
    source_db
        .execute(
            "UPDATE itemAttachments SET path=?1 WHERE itemID=5",
            ["/Users/reader/Previous/paper.pdf"],
        )
        .unwrap();
    let second = ZoteroImportOptions {
        previous_linked_base: Some("/Users/reader/Previous"),
        ..options
    };
    let report = library
        .import_zotero_with_options(&database, &second)
        .unwrap();
    assert_eq!(report.pdfs, 3);
    assert_eq!(report.restored_pdfs, 1);
    let snapshot = library.snapshot().unwrap();
    assert_eq!(snapshot.references.len(), 3);
    let updated = snapshot
        .references
        .iter()
        .find(|row| row.id == reference.id)
        .unwrap();
    assert_eq!(updated.title, "Title edited locally");
    assert_eq!(updated.notes.len(), reference.notes.len());
    assert_eq!(updated.annotations.len(), reference.annotations.len());
    assert_eq!(library.pdf(&unresolved.id).unwrap(), right_pdf);
    let invalid = ZoteroImportOptions {
        previous_linked_base: Some("Only a folder name"),
        ..second
    };
    assert!(
        library
            .preview_zotero_with_options(&database, &invalid)
            .is_err()
    );
}

#[test]
fn removes_a_combined_reference_from_one_collection_across_reimport_and_sync() {
    use prometheia_library::{AgentLibrary, SyncTarget};

    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let peer = tempdir().unwrap();
    let new_device = tempdir().unwrap();
    let shared = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&path).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    // Give the combined reference membership through both original Zotero items.
    source_db
        .execute("INSERT INTO collectionItems VALUES (10,12,1)", [])
        .unwrap();
    let folder = source.path().join("storage/FILEONE2");
    fs::create_dir_all(&folder).unwrap();
    let content = b"%PDF-1.4\nCalibration";
    fs::write(folder.join("paper.pdf"), content).unwrap();

    let local = Library::open(destination.path()).unwrap();
    let other = Library::open(peer.path()).unwrap();
    let newcomer = Library::open(new_device.path()).unwrap();
    let target = SyncTarget::Folder {
        path: shared.path().display().to_string(),
    };
    local.import_zotero(&path, None).unwrap();
    let data = local.snapshot().unwrap();
    let root = data
        .collections
        .iter()
        .find(|row| row.name == "Root collection")
        .unwrap();
    let paper = data
        .references
        .iter()
        .find(|row| row.title == "A real imported title")
        .unwrap();
    let alias = "zotero:group:333:ARTICLE1".to_owned();
    let pdf = paper
        .attachments
        .iter()
        .find(|file| file.available)
        .unwrap();
    local.merge_refs(&paper.id, &alias).unwrap();
    local
        .set_agent_access(true, std::slice::from_ref(&root.id))
        .unwrap();
    let agent = AgentLibrary::new(destination.path());
    assert!(agent.pdf(&pdf.id).is_ok());

    local.sync(&target).unwrap();
    other.sync(&target).unwrap();
    assert!(
        local
            .remove_references_from_collection(&[paper.id.clone(), "missing".into()], &root.id)
            .is_err()
    );
    assert!(agent.pdf(&pdf.id).is_ok());
    let selected = [paper.id.clone(), alias.clone()];
    assert_eq!(
        local
            .remove_references_from_collection(&selected, &root.id)
            .unwrap(),
        1
    );
    assert_eq!(
        local
            .remove_references_from_collection(&selected, &root.id)
            .unwrap(),
        0
    );
    assert!(agent.pdf(&pdf.id).is_err());

    // A reimport must honor the exclusions of both original Zotero records.
    local.import_zotero(&path, None).unwrap();
    local.sync(&target).unwrap();
    other.sync(&target).unwrap();
    other.import_zotero(&path, None).unwrap();

    // A device joining after the removal has never seen the old memberships locally.
    newcomer.sync(&target).unwrap();
    newcomer.import_zotero(&path, None).unwrap();

    // Simulate an older app that already synced the deletion before upgrading.
    let peer_db = Connection::open(peer.path().join("library.sqlite")).unwrap();
    peer_db
        .execute_batch(
            "DELETE FROM sync_membership_checkpoint; DELETE FROM zotero_membership_exclusions;",
        )
        .unwrap();
    assert!(!other.sync(&target).unwrap().updated_library);
    other.import_zotero(&path, None).unwrap();

    for library in [&local, &other, &newcomer] {
        let after = library.snapshot().unwrap();
        assert_eq!(after.references.len(), data.references.len());
        let record = after
            .references
            .iter()
            .find(|row| row.id == paper.id)
            .unwrap();
        let other_record = after.references.iter().find(|row| row.id == alias).unwrap();
        assert_eq!(record.collections.len(), 1);
        assert!(record.collections.iter().all(|id| id != &root.id));
        assert_eq!(other_record.collections.len(), 1);
        assert!(other_record.collections.iter().all(|id| id != &root.id));
        assert_eq!(record.notes.len(), paper.notes.len());
        assert_eq!(record.annotations.len(), paper.annotations.len());
        assert_eq!(library.pdf(&pdf.id).unwrap(), content);
    }
    assert_eq!(
        local
            .file_references(std::slice::from_ref(&paper.id), &root.id)
            .unwrap(),
        1
    );
    local.sync(&target).unwrap();
    other.sync(&target).unwrap();
    let remaining_exclusions: Vec<String> = peer_db
        .prepare("SELECT reference_id FROM zotero_membership_exclusions WHERE collection_id=?1")
        .unwrap()
        .query_map([&root.id], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(remaining_exclusions, [alias]);
    assert!(agent.pdf(&pdf.id).is_ok());
}

#[test]
fn folder_moves_and_deletions_keep_papers_through_sync_and_zotero_reimport() {
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let peer = tempdir().unwrap();
    let fresh = tempdir().unwrap();
    let remote = tempdir().unwrap();
    let target = prometheia_library::SyncTarget::Folder { path: remote.path().display().to_string() };
    let path = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&path).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    let stored = source.path().join("storage/FILEONE2");
    let pdf = b"%PDF-1.4\nFolder test";
    fs::create_dir_all(&stored).unwrap();
    fs::write(stored.join("paper.pdf"), pdf).unwrap();

    let library = Library::open(destination.path()).unwrap();
    let other = Library::open(peer.path()).unwrap();
    library.import_zotero(&path, None).unwrap();
    let before = library.snapshot().unwrap();
    let root = before.collections.iter().find(|row| row.name == "Root collection").unwrap();
    let nested = before.collections.iter().find(|row| row.name == "Nested collection").unwrap();
    let paper = before.references.iter().find(|row| row.title == "A real imported title").unwrap();
    let attachment = paper.attachments.iter().find(|row| row.available).unwrap();

    let manuscript = library.create_collection("Manuscript", None).unwrap();
    assert!(library.move_collection(&root.id, Some(&nested.id)).is_err());
    assert!(library.move_collection(&root.id, Some(&root.id)).is_err());
    assert!(library.move_collection(&root.id, Some("missing")).is_err());
    library.move_collection(&root.id, Some(&manuscript)).unwrap();
    assert!(library.rename_collection(&root.id, " ").is_err());
    assert!(library.rename_collection("missing", "New name").is_err());
    library.rename_collection(&root.id, " Renamed root ").unwrap();
    library.sync(&target).unwrap();
    other.sync(&target).unwrap();
    other.import_zotero(&path, None).unwrap();
    assert_eq!(other.snapshot().unwrap().collections.iter().find(|row| row.id == root.id)
        .unwrap().parent.as_deref(), Some(manuscript.as_str()));
    assert_eq!(other.snapshot().unwrap().collections.iter().find(|row| row.id == root.id).unwrap().name, "Renamed root");

    // One device deletes the folder while the other adds a subfolder and files another known paper.
    assert_eq!(library.delete_collection(&root.id).unwrap(), Some(manuscript.clone()));
    let concurrent_child = other.create_collection("Offline subfolder", Some(&root.id)).unwrap();
    let extra_paper = other.capture(prometheia_library::Capture {
        title: "Offline paper".into(),
        ..Default::default()
    }).unwrap();
    other.file_references(&[extra_paper.clone()], &root.id).unwrap();
    library.sync(&target).unwrap();
    other.sync(&target).unwrap();
    library.sync(&target).unwrap();
    let newly_synced = Library::open(fresh.path()).unwrap();
    newly_synced.sync(&target).unwrap();

    for library in [&library, &other, &newly_synced] {
        library.import_zotero(&path, None).unwrap();
        let data = library.snapshot().unwrap();
        assert!(!data.collections.iter().any(|row| row.id == root.id));
        for child in [&nested.id, &concurrent_child] {
            let folder = data.collections.iter().find(|row| &row.id == child).unwrap();
            assert_eq!(folder.parent.as_deref(), Some(manuscript.as_str()));
        }
        let retained = data.references.iter().find(|row| row.id == paper.id).unwrap();
        assert_eq!(retained.collections, [nested.id.clone()]);
        assert_eq!(retained.notes.len(), paper.notes.len());
        assert_eq!(retained.annotations.len(), paper.annotations.len());
        assert_eq!(library.pdf(&attachment.id).unwrap(), pdf);
        assert!(data.references.iter().any(|row| row.id == extra_paper));
    }
}

#[test]
fn moves_a_combined_reference_between_folders_without_refiling_on_reimport() {
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    let source_db = Connection::open(&path).unwrap();
    source_db.execute_batch(FIXTURE).unwrap();
    source_db
        .execute("INSERT INTO collectionItems VALUES (10,12,1)", [])
        .unwrap();

    let library = Library::open(destination.path()).unwrap();
    library.import_zotero(&path, None).unwrap();
    let before = library.snapshot().unwrap();
    let original = before.collections.iter().find(|row| row.name == "Root collection").unwrap();
    let paper = before.references.iter().find(|row| row.title == "A real imported title").unwrap();
    let alias = "zotero:group:333:ARTICLE1".to_owned();
    library.merge_refs(&paper.id, &alias).unwrap();
    let target = library.create_collection("Filed", Some(&original.id)).unwrap();
    let another = library.create_collection("Background", None).unwrap();
    library.file_references(std::slice::from_ref(&paper.id), &another).unwrap();

    let selected = vec![paper.id.clone(), alias.clone()];
    assert!(library.move_references_between_collections(&selected, &original.id, "missing").is_err());
    library.file_references(std::slice::from_ref(&paper.id), &target).unwrap();
    let receipt = library.move_references_with_undo(&selected, &original.id, &target).unwrap();
    assert_eq!(receipt.changed, 1);
    library.undo_folder_move(receipt).unwrap();
    let restored = library.snapshot().unwrap();
    for id in &selected {
        assert!(restored.references.iter().find(|row| row.id == *id).unwrap().collections.contains(&original.id));
    }
    assert!(restored.references.iter().find(|row| row.id == paper.id).unwrap().collections.contains(&target));
    assert_eq!(library.move_references_between_collections(&selected, &original.id, &target).unwrap(), 1);
    assert_eq!(library.move_references_between_collections(&selected, &original.id, &target).unwrap(), 0);

    library.import_zotero(&path, None).unwrap();
    let after = library.snapshot().unwrap();
    assert_eq!(before.references.len(), after.references.len());
    let record = after.references.iter().find(|row| row.id == paper.id).unwrap();
    assert!(record.collections.contains(&target));
    assert!(record.collections.contains(&another));
    assert_eq!(paper.notes.len(), record.notes.len());
    assert_eq!(paper.annotations.len(), record.annotations.len());
    for id in &selected {
        let row = after.references.iter().find(|row| &row.id == id).unwrap();
        assert!(!row.collections.contains(&original.id));
    }
}

#[test]
fn reimport_honors_zotero_removals_from_the_first_sync_revision() {
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let peer = tempdir().unwrap();
    let storage = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    Connection::open(&path).unwrap().execute_batch(FIXTURE).unwrap();
    let target = prometheia_library::SyncTarget::Folder { path: storage.path().display().to_string() };
    let a = Library::open(destination.path()).unwrap();
    let b = Library::open(peer.path()).unwrap();
    a.import_zotero(&path, None).unwrap();
    let snapshot = a.snapshot().unwrap();
    let paper = snapshot.references.iter().find(|row| row.title == "A real imported title").unwrap();
    let folder = |name| snapshot.collections.iter().find(|row| row.name == name).unwrap();
    let root = &folder("Root collection").id;
    let nested = &folder("Nested collection").id;
    let removed = a.remove_references_from_collection(std::slice::from_ref(&paper.id), root).unwrap();
    assert_eq!(removed, 1);
    a.delete_collection(nested).unwrap();
    a.sync(&target).unwrap();
    b.sync(&target).unwrap();
    b.import_zotero(&path, None).unwrap();
    let imported = b.snapshot().unwrap();
    assert!(!imported.collections.iter().any(|row| &row.id == nested));
    assert!(!imported.references.iter().find(|row| row.id == paper.id).unwrap().collections.contains(root));
    b.file_references(std::slice::from_ref(&paper.id), root).unwrap();
    b.sync(&target).unwrap();
    a.sync(&target).unwrap();
    a.import_zotero(&path, None).unwrap();
    let imported = a.snapshot().unwrap();
    assert!(!imported.collections.iter().any(|row| &row.id == nested));
    assert!(imported.references.iter().find(|row| row.id == paper.id).unwrap().collections.contains(root));
}

#[test]
fn can_locate_the_verified_original_when_the_local_object_is_corrupt() {
    let directory = tempdir().unwrap();
    let source = directory.path().join("paper.pdf");
    let original = b"%PDF-1.4\nOriginal attachment";
    fs::write(&source, original).unwrap();
    let library = Library::open(directory.path()).unwrap();
    library.add_pdf(&source).unwrap();
    let attachment = library.snapshot().unwrap().references[0].attachments[0].id.clone();
    let path = library.pdf_source(&attachment).unwrap().1;
    fs::write(&path, b"Truncated").unwrap();
    library.locate_pdf(&attachment, &source).unwrap();
    assert_eq!(fs::read(path).unwrap(), original);
    assert_eq!(library.pdf(&attachment).unwrap(), original);
}

#[test]
fn reimport_does_not_restore_deleted_reference_or_its_children() {
    let source = tempdir().unwrap();
    let destination = tempdir().unwrap();
    let path = source.path().join("zotero.sqlite");
    Connection::open(&path).unwrap().execute_batch(FIXTURE).unwrap();
    let library = Library::open(destination.path()).unwrap();
    library.import_zotero(&path, None).unwrap();
    let item = library.snapshot().unwrap().references.into_iter().find(|r| r.title == "A real imported title").unwrap();
    library.delete_references(&[item.id.clone()]).unwrap();
    library.import_zotero(&path, None).unwrap();
    let snapshot = library.snapshot().unwrap();
    assert!(!snapshot.references.iter().any(|r| r.id == item.id));
    assert!(!snapshot.collections.is_empty());
}
