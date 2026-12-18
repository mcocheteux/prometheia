use prometheia_library::{AgentLibrary, Library, ReferenceEdit, SyncSide, SyncTarget};
use std::fs;
use tempfile::tempdir;

#[test]
fn folder_sync_merges_distinct_edits_and_never_transfers_agent_grants() {
    let store = tempdir().unwrap();
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    let source = first.path().join("sample.pdf");
    fs::write(&source, b"%PDF-1.4\nContent bytes").unwrap();
    let target = SyncTarget::Folder {
        path: store.path().display().to_string(),
    };
    let a = Library::open(first.path()).unwrap();
    let b = Library::open(second.path()).unwrap();
    a.add_pdf(&source).unwrap();
    a.create_collection("Shared research", None).unwrap();
    let collection = a.snapshot().unwrap().collections[0].id.clone();
    a.configure_agent_access(true, true, std::slice::from_ref(&collection))
        .unwrap();
    let paper = a.snapshot().unwrap().references[0].id.clone();
    a.update_reference_details(
        &paper,
        "Shared article",
        "Ada Lovelace",
        "2026",
        None,
        Some(std::slice::from_ref(&collection)),
    )
    .unwrap();
    a.edit_reference(
        &paper,
        ReferenceEdit {
            fields: [
                ("publisher".into(), "Original Press".into()),
                ("volume".into(), "1".into()),
            ]
            .into(),
            ..ReferenceEdit::default()
        },
    )
    .unwrap();
    let note_id = AgentLibrary::new(first.path())
        .create_note(&paper, "Agent note", "Keep this result.")
        .unwrap();
    a.configure_sync(Some(target.clone()), false).unwrap();
    assert_eq!(a.sync_configured(false).unwrap().uploaded_pdfs, 1);
    assert_eq!(b.sync(&target).unwrap().downloaded_pdfs, 1);
    let joined = b.snapshot().unwrap();
    assert_eq!(joined.references[0].title, "Shared article");
    assert_eq!(
        b.pdf(&joined.references[0].attachments[0].id).unwrap(),
        b"%PDF-1.4\nContent bytes"
    );
    assert_eq!(joined.references[0].notes[0].id, note_id);
    assert_eq!(
        joined.references[0].notes[0].plain_text.as_deref(),
        Some("Keep this result.")
    );
    let agent_access = b.agent_access().unwrap();
    assert!(!agent_access.enabled);
    assert!(!agent_access.allow_note_creation);
    assert!(b.sync_status().unwrap().target.is_none());

    a.add_reference("First machine edit", "", "").unwrap();
    b.add_reference("Second machine edit", "", "").unwrap();
    a.sync(&target).unwrap();
    assert_eq!(b.sync(&target).unwrap().references, 3);
    assert_eq!(a.sync(&target).unwrap().references, 3);
    let agent_access = a.agent_access().unwrap();
    assert!(agent_access.enabled);
    assert!(agent_access.allow_note_creation);
    assert_eq!(a.sync(&target).unwrap().uploaded_pdfs, 0);

    let reference = |library: &Library| {
        library
            .snapshot()
            .unwrap()
            .references
            .into_iter()
            .find(|row| row.id == paper)
            .unwrap()
    };
    let edit = |library: &Library, title: Option<&str>, fields: &[(&str, &str)]| {
        library
            .edit_reference(
                &paper,
                ReferenceEdit {
                    title: title.map(str::to_owned),
                    fields: fields
                        .iter()
                        .map(|(key, value)| ((*key).into(), (*value).into()))
                        .collect(),
                    ..ReferenceEdit::default()
                },
            )
            .unwrap();
    };

    // Both devices start offline from the same revision and touch different fields.
    edit(
        &a,
        Some("Revised article"),
        &[("volume", "2"), ("publisher", "")],
    );
    edit(&b, None, &[("pages", "15–25")]);
    b.star(&paper, true).unwrap();
    a.sync(&target).unwrap();
    assert_eq!(b.sync(&target).unwrap().references, 3);
    a.sync(&target).unwrap();
    for library in [&a, &b] {
        let row = reference(library);
        assert_eq!(row.title, "Revised article");
        assert!(row.starred);
        assert_eq!(row.fields["volume"], "2");
        assert_eq!(row.fields["pages"], "15–25");
        assert!(!row.fields.contains_key("publisher"));
    }

    // Competing edits to the same metadata field still require an explicit choice.
    // The local choice must preserve the remote title and independent metadata.
    edit(
        &a,
        Some("Title updated on first device"),
        &[("volume", "3"), ("issue", "5")],
    );
    edit(&b, None, &[("volume", ""), ("pages", "16–27")]);
    a.sync(&target).unwrap();
    let revisions = || {
        fs::read_dir(store.path().join("Prometheia/revisions"))
            .unwrap()
            .count()
    };
    let before = revisions();
    assert!(
        b.sync(&target)
            .unwrap_err()
            .to_string()
            .contains("Sync conflict in reference volume")
    );
    assert_eq!(revisions(), before);
    assert_eq!(reference(&b).title, "Revised article");
    assert!(!reference(&b).fields.contains_key("issue"));

    b.configure_sync(Some(target.clone()), false).unwrap();
    b.sync_configured(true).unwrap();
    a.sync(&target).unwrap();
    assert_eq!(revisions(), before + 1);
    for library in [&a, &b] {
        let row = reference(library);
        assert_eq!(row.title, "Title updated on first device");
        assert_eq!(row.fields["issue"], "5");
        assert_eq!(row.fields["pages"], "16–27");
        assert!(!row.fields.contains_key("volume"));
        assert_eq!(row.notes[0].id, note_id);
        assert_eq!(
            library.pdf(&row.attachments[0].id).unwrap(),
            b"%PDF-1.4\nContent bytes"
        );
    }

    // A competing scalar edit uses the same explicit resolution.
    edit(&a, Some("First conflicting title"), &[]);
    edit(&b, Some("Second conflicting title"), &[]);
    a.sync(&target).unwrap();
    assert!(
        b.sync(&target)
            .unwrap_err()
            .to_string()
            .contains("Sync conflict in reference title")
    );
    b.sync_configured(true).unwrap();
    a.sync(&target).unwrap();
    assert_eq!(reference(&a).title, "Second conflicting title");
}

#[test]
fn corrupt_remote_pdf_does_not_apply_partial_catalog() {
    let store = tempdir().unwrap();
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    let source = first.path().join("sample.pdf");
    fs::write(&source, b"%PDF-1.4\nOriginal").unwrap();
    let target = SyncTarget::Folder {
        path: store.path().display().to_string(),
    };
    let a = Library::open(first.path()).unwrap();
    let b = Library::open(second.path()).unwrap();
    a.add_pdf(&source).unwrap();
    a.sync(&target).unwrap();
    let object = fs::read_dir(store.path().join("Prometheia/pdfs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(object, b"%PDF-1.4\nIncorrect").unwrap();
    assert!(
        b.sync(&target)
            .unwrap_err()
            .to_string()
            .contains("checksum")
    );
    assert!(b.snapshot().unwrap().references.is_empty());
    assert_eq!(fs::read_dir(second.path().join("pdfs")).unwrap().count(), 0);
}

#[test]
fn a_device_can_learn_a_removal_even_if_it_missed_both_membership_changes() {
    let store = tempdir().unwrap();
    let source = tempdir().unwrap();
    let peer = tempdir().unwrap();
    let writer = Library::open(source.path()).unwrap();
    let reader = Library::open(peer.path()).unwrap();
    let target = SyncTarget::Folder {
        path: store.path().display().to_string(),
    };
    rusqlite::Connection::open(source.path().join("library.sqlite"))
        .unwrap()
        .execute_batch(
            "INSERT INTO collections (id,name,library) VALUES ('review','Review','Fixture');
             INSERT INTO refs (id,title,kind,authors,fields,tags,zotero_key)
             VALUES ('paper','Paper','journalArticle','[]','{}','[]','SOURCE');",
        )
        .unwrap();
    writer.sync(&target).unwrap();
    reader.sync(&target).unwrap();

    let references = ["paper".to_owned()];
    writer.file_references(&references, "review").unwrap();
    writer.sync(&target).unwrap();
    writer
        .remove_references_from_collection(&references, "review")
        .unwrap();
    writer.sync(&target).unwrap();

    assert!(!reader.sync(&target).unwrap().updated_library);
    let db = rusqlite::Connection::open(peer.path().join("library.sqlite")).unwrap();
    let excluded: String = db
        .query_row(
            "SELECT reference_id FROM zotero_membership_exclusions WHERE collection_id='review'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(excluded, "paper");
}

#[test]
fn reviewed_sync_retains_health_and_rejects_stale_choices() {
    let workspace = tempdir().unwrap();
    let remote = workspace.path().join("remote");
    fs::create_dir(&remote).unwrap();
    let target = SyncTarget::Folder {
        path: remote.display().to_string(),
    };
    let a = Library::open(workspace.path().join("a")).unwrap();
    let b_path = workspace.path().join("b");
    let b = Library::open(&b_path).unwrap();
    a.add_reference("Paper", "Researcher", "2026").unwrap();
    let paper = a.snapshot().unwrap().references[0].id.clone();
    a.sync(&target).unwrap();
    b.configure_sync(Some(target.clone()), true).unwrap();
    let before = b.sync_reviewed(Default::default()).unwrap().last_sync;
    let edit = |library: &Library, title: &str, volume: &str, pages: &str| {
        library
            .edit_reference(
                &paper,
                ReferenceEdit {
                    title: Some(title.into()),
                    fields: [
                        ("volume".into(), volume.into()),
                        ("pages".into(), pages.into()),
                    ]
                    .into(),
                    ..ReferenceEdit::default()
                },
            )
            .unwrap();
    };
    edit(&a, "Remote title", "2", "4–7");
    edit(&b, "Local title", "3", "");
    a.sync(&target).unwrap();
    assert!(b.sync_reviewed(Default::default()).is_err());

    let b = Library::open(b_path).unwrap();
    let status = serde_json::to_value(b.sync_status().unwrap()).unwrap();
    assert_eq!(status["lastSync"], before);
    assert!(status["lastAttempt"].as_i64().unwrap() >= before);
    assert_eq!(status["issue"]["type"], "conflicts");
    let conflicts = status["issue"]["fields"].as_array().unwrap();
    assert_eq!(conflicts.len(), 2);
    assert!(conflicts.iter().any(|field| field["field"] == "title"
        && field["record"] == "Local title"
        && field["local"] == "Local title"
        && field["remote"] == "Remote title"));
    let choices = |conflicts: &[serde_json::Value]| {
        conflicts
            .iter()
            .map(|field| {
                let side = if field["field"] == "title" {
                    SyncSide::Remote
                } else {
                    SyncSide::Local
                };
                (field["id"].as_str().unwrap().to_string(), side)
            })
            .collect()
    };

    edit(&a, "New remote title", "2", "4–7");
    a.sync(&target).unwrap();
    assert!(b.sync_reviewed(choices(conflicts)).is_err());
    assert_eq!(b.snapshot().unwrap().references[0].title, "Local title");
    let current = serde_json::to_value(b.sync_status().unwrap()).unwrap();
    b.sync_reviewed(choices(current["issue"]["fields"].as_array().unwrap()))
        .unwrap();
    assert!(b.sync_status().unwrap().issue.is_none());
    a.sync(&target).unwrap();
    for library in [&a, &b] {
        let snapshot = library.snapshot().unwrap();
        let record = &snapshot.references[0];
        assert_eq!(record.title, "New remote title");
        assert_eq!(record.fields["volume"], "3");
        assert_eq!(record.fields["pages"], "4–7");
    }
    b.configure_sync(None, false).unwrap();
    assert!(b.sync_status().unwrap().last_attempt.is_none());
}

#[test]
fn reviews_conflicting_storage_heads_and_converges_with_independent_edits() {
    let work = tempdir().unwrap();
    let storage = work.path().join("remote");
    fs::create_dir(&storage).unwrap();
    let revisions = storage.join("Prometheia/revisions");
    let target = SyncTarget::Folder { path: storage.display().to_string() };
    let a = Library::open(work.path().join("a")).unwrap();
    let b = Library::open(work.path().join("b")).unwrap();
    a.add_reference("Initial title", "", "").unwrap();
    let paper = a.snapshot().unwrap().references[0].id.clone();
    a.configure_sync(Some(target.clone()), false).unwrap();
    b.configure_sync(Some(target), false).unwrap();
    a.sync_reviewed(Default::default()).unwrap();
    b.sync_reviewed(Default::default()).unwrap();
    let initial = fs::read_dir(&revisions).unwrap().next().unwrap().unwrap().file_name();

    let edit = |library: &Library, title: &str, field: &str, value: &str| {
        library.edit_reference(&paper, ReferenceEdit {
            title: Some(title.into()),
            fields: [(field.into(), value.into())].into(),
            ..Default::default()
        }).unwrap();
    };
    edit(&a, "Title from A", "volume", "42");
    a.sync_reviewed(Default::default()).unwrap();
    let delayed = fs::read_dir(&revisions).unwrap().map(|item| item.unwrap().file_name())
        .find(|name| name != &initial).unwrap();
    // B sees only the common revision until its own update has been published.
    fs::rename(revisions.join(&delayed), work.path().join(&delayed)).unwrap();
    edit(&b, "Title from B", "pages", "12–17");
    b.sync_reviewed(Default::default()).unwrap();
    fs::rename(work.path().join(&delayed), revisions.join(&delayed)).unwrap();

    assert!(a.sync_reviewed(Default::default()).is_err());
    let status = serde_json::to_value(a.sync_status().unwrap()).unwrap();
    let fields = status["issue"]["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 1);
    let conflict = &fields[0];
    assert_eq!(conflict["field"], "title");
    assert!(conflict["storageRevision"].is_string());
    assert_eq!(fs::read_dir(&revisions).unwrap().count(), 3);
    let choice = if conflict["local"] == "Title from A" { SyncSide::Local } else { SyncSide::Remote };
    a.sync_reviewed([(conflict["id"].as_str().unwrap().into(), choice)].into()).unwrap();
    b.sync_reviewed(Default::default()).unwrap();
    assert_eq!(fs::read_dir(&revisions).unwrap().count(), 4);
    for device in [&a, &b] {
        let note = &device.snapshot().unwrap().references[0];
        assert_eq!(note.title, "Title from A");
        assert_eq!(note.fields["volume"], "42");
        assert_eq!(note.fields["pages"], "12–17");
        assert!(device.sync_status().unwrap().issue.is_none());
    }
}

#[test]
fn presents_differing_text_at_the_end_of_long_note_conflicts() {
    let work = tempdir().unwrap();
    let storage = work.path().join("remote");
    fs::create_dir(&storage).unwrap();
    let target = SyncTarget::Folder { path: storage.display().to_string() };
    let a = Library::open(work.path().join("a")).unwrap();
    let b = Library::open(work.path().join("b")).unwrap();
    a.add_reference("Paper", "", "").unwrap();
    let reference = a.snapshot().unwrap().references[0].id.clone();
    a.create_reader_note(&reference, None, "Research note", "Original note").unwrap();
    let note = a.snapshot().unwrap().references[0].notes[0].id.clone();
    a.sync(&target).unwrap();
    b.configure_sync(Some(target.clone()), false).unwrap();
    b.sync_reviewed(Default::default()).unwrap();
    let common = "Common paragraph. ".repeat(200);
    a.change_reader_note(&note, "Research note", &format!("{common}ENDING FROM A")).unwrap();
    b.change_reader_note(&note, "Research note", &format!("{common}ENDING FROM B")).unwrap();
    a.sync(&target).unwrap();
    assert!(b.sync_reviewed(Default::default()).is_err());
    let status = serde_json::to_value(b.sync_status().unwrap()).unwrap();
    let conflict = &status["issue"]["fields"][0];
    let local = conflict["local"]["plain_text"].as_str().unwrap();
    let remote = conflict["remote"]["plain_text"].as_str().unwrap();
    assert!(local.ends_with("ENDING FROM B"));
    assert!(remote.ends_with("ENDING FROM A"));
    assert!(local.chars().count() <= 1802);
    assert!(remote.chars().count() <= 1802);
}

#[test]
fn repairs_a_corrupt_local_pdf_with_the_verified_saved_object() {
    let store = tempdir().unwrap();
    let device = tempdir().unwrap();
    let source = device.path().join("paper.pdf");
    let original = b"%PDF-1.4\nOriginal content";
    fs::write(&source, original).unwrap();
    let target = SyncTarget::Folder { path: store.path().display().to_string() };
    let library = Library::open(device.path()).unwrap();
    library.add_pdf(&source).unwrap();
    let attachment = library.snapshot().unwrap().references[0].attachments[0].id.clone();
    let path = library.pdf_source(&attachment).unwrap().1;
    library.sync(&target).unwrap();
    library.sync(&target).unwrap();
    fs::write(&path, b"Truncated").unwrap();
    assert_eq!(library.sync(&target).unwrap().downloaded_pdfs, 1);
    assert_eq!(library.pdf(&attachment).unwrap(), original);
    let remote = store.path().join("Prometheia/pdfs").join(path.file_name().unwrap());
    fs::write(&remote, b"Incorrect remote contents").unwrap();
    fs::write(&path, b"Unreadable").unwrap();
    assert!(library.sync(&target).unwrap_err().to_string().contains("checksum"));
    assert_eq!(fs::read(path).unwrap(), b"Unreadable");
}

#[test]
fn deleted_reference_stays_deleted_across_sync_and_offline_edits() {
    let first = tempdir().unwrap();
    let second = tempdir().unwrap();
    let remote = tempdir().unwrap();
    let a = Library::open(first.path()).unwrap();
    let b = Library::open(second.path()).unwrap();
    let target = SyncTarget::Folder { path: remote.path().display().to_string() };
    a.add_reference("To delete", "", "").unwrap();
    a.add_reference("Keep", "", "").unwrap();
    a.sync(&target).unwrap();
    b.sync(&target).unwrap();
    let id = a.snapshot().unwrap().references.into_iter().find(|r| r.title == "To delete").unwrap().id;
    b.star(&id, true).unwrap();
    a.delete_references(&[id]).unwrap();
    a.sync(&target).unwrap();
    b.sync(&target).unwrap();
    assert_eq!(b.snapshot().unwrap().references.len(), 1);
    assert_eq!(b.snapshot().unwrap().references[0].title, "Keep");
    a.sync(&target).unwrap();
    assert_eq!(a.snapshot().unwrap().references.len(), 1);
}
