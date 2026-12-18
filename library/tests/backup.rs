use prometheia_library::{Library, verify_backup};
use rusqlite::Connection;
use std::fs;
use tempfile::tempdir;

#[test]
fn backs_up_committed_library_and_pdfs_and_restores_with_no_device_grants() {
    let work = tempdir().unwrap();
    let source = work.path().join("live");
    let library = Library::open(&source).unwrap();
    let db = Connection::open(source.join("library.sqlite")).unwrap();
    db.execute_batch(
        "PRAGMA wal_autocheckpoint=0;
         INSERT INTO collections (id,name,library) VALUES ('study','Study','Fixture');
         INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES ('paper','First title','journalArticle','[]','{}','[]');
         INSERT INTO memberships VALUES ('study','paper',0);
         INSERT INTO notes (id,reference_id,title,html) VALUES ('note','paper','Field notes','<p>Committed note</p>');
         INSERT INTO research_projects VALUES (1,'Evidence review');
         INSERT INTO sync_config VALUES (1,'fixture-connection',1);
         INSERT INTO sync_checkpoint VALUES ('folder','fixture-revision',123);
         INSERT INTO attachments (id,reference_id,title,filename) VALUES ('missing','paper','Lost PDF','lost.pdf');",
    ).unwrap();
    let pdf = work.path().join("source.pdf");
    fs::write(&pdf, b"%PDF-1.7\nSynthetic attachment\n").unwrap();
    library.attach_pdf("paper", &pdf).unwrap();
    let attachment = library.snapshot().unwrap().references[0]
        .attachments
        .iter()
        .find(|file| file.available)
        .unwrap()
        .id
        .clone();
    let (digest, _) = library.pdf_source(&attachment).unwrap();
    library
        .index_pdf(&digest, &["Retained full-text index".into()], false)
        .unwrap();
    db.execute_batch(
        "INSERT INTO annotations (id,attachment_id,kind,text,comment,color,page_label,position,sort_index,author)
         SELECT 'highlight',id,1,'Retained excerpt','Check this','#ffdd55','1','{}','1','Reader'
         FROM attachments WHERE digest IS NOT NULL;
         INSERT INTO saved_searches (name,query,pdf) VALUES ('Find the study','title',0);",
    ).unwrap();
    library.configure_agent_download_permissions(true, false, false, true, &["study".into()]).unwrap();
    fs::write(source.join("cloud-credentials.txt"), "fixture credentials").unwrap();
    db.execute_batch(
        "INSERT INTO sync_checkpoint VALUES ('folder:/fixture','revision',0);
         INSERT INTO sync_membership_checkpoint VALUES ('folder:/fixture','revision');
         UPDATE refs SET title='Committed title' WHERE id='paper';
         BEGIN IMMEDIATE;
         UPDATE refs SET title='Uncommitted title' WHERE id='paper';",
    )
    .unwrap();

    let backup = library.create_backup(work.path()).unwrap();
    assert_eq!(
        (backup.references, backup.pdfs, backup.missing_pdfs),
        (1, 1, 1)
    );
    assert!(!backup.directory.join("cloud-credentials.txt").exists());
    assert!(!backup.directory.join("library.sqlite-wal").exists());
    let saved = Connection::open(backup.directory.join("library.sqlite")).unwrap();
    let saved_checkpoints: usize = saved
        .query_row(
            "SELECT count(*) FROM sync_membership_checkpoint",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(saved_checkpoints, 0);
    drop(saved);
    let verified = verify_backup(&backup.directory).unwrap();
    assert_eq!(
        (verified.references, verified.pdfs, verified.missing_pdfs),
        (1, 1, 1)
    );

    let destination = work.path().join("restored");
    let restored = Library::open(&destination).unwrap();
    assert!(restored.can_restore_backup().unwrap());
    let result = restored.restore_backup(&backup.directory).unwrap();
    assert!(!restored.can_restore_backup().unwrap());
    assert_eq!(
        (result.references, result.pdfs, result.missing_pdfs),
        (1, 1, 1)
    );
    assert!(
        restored
            .restore_backup(&backup.directory)
            .unwrap_err()
            .to_string()
            .contains("empty library")
    );
    let snapshot = restored.snapshot().unwrap();
    let paper = &snapshot.references[0];
    assert_eq!(paper.title, "Committed title");
    assert_eq!(paper.collections, ["study"]);
    assert_eq!(paper.notes[0].html, "<p>Committed note</p>");
    assert_eq!(paper.annotations[0].text, "Retained excerpt");
    assert_eq!(restored.research().unwrap().projects.len(), 1);
    assert_eq!(restored.research().unwrap().searches.len(), 1);
    let attachment = paper
        .attachments
        .iter()
        .find(|file| file.available)
        .unwrap();
    assert_eq!(
        fs::read(restored.pdf_source(&attachment.id).unwrap().1).unwrap(),
        fs::read(&pdf).unwrap()
    );
    assert!(!restored.agent_access().unwrap().enabled);
    assert!(!restored.agent_access().unwrap().allow_pdf_downloads);
    assert_eq!(
        restored
            .search_pdf_index("retained full-text")
            .unwrap()
            .len(),
        1
    );
    assert!(!fs::read_dir(&destination).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("restore-")
    }));
    db.execute_batch("ROLLBACK;").unwrap();
    assert!(library.agent_access().unwrap().enabled);
    assert!(library.agent_access().unwrap().allow_pdf_downloads);
    let archived = Connection::open(destination.join("library.sqlite")).unwrap();
    assert_eq!(
        archived
            .query_row("SELECT count(*) FROM sync_config", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM sync_config", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );

    let archived_pdf = fs::read_dir(backup.directory.join("pdfs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(archived_pdf, b"Corrupted PDF").unwrap();
    assert!(
        verify_backup(&backup.directory)
            .unwrap_err()
            .to_string()
            .contains("failed its checksum")
    );
    let bad_destination = work.path().join("bad-restore");
    let empty = Library::open(&bad_destination).unwrap();
    assert!(
        empty
            .restore_backup(&backup.directory)
            .unwrap_err()
            .to_string()
            .contains("failed its checksum")
    );
    assert!(empty.snapshot().unwrap().references.is_empty());
    let new_parent = work.path().join("new-libraries");
    fs::create_dir(&new_parent).unwrap();
    assert!(
        empty
            .restore_backup_as_new(&backup.directory, &new_parent)
            .is_err()
    );
    assert_eq!(fs::read_dir(&new_parent).unwrap().count(), 0);
    assert_eq!(
        fs::read_dir(bad_destination.join("pdfs")).unwrap().count(),
        0
    );
}

#[test]
fn rejects_backing_up_inside_the_library_and_cleans_up_a_failed_copy() {
    let work = tempdir().unwrap();
    let source = work.path().join("live");
    let destination = work.path().join("backups");
    fs::create_dir(&destination).unwrap();
    let library = Library::open(&source).unwrap();
    assert!(library.create_backup(&source).is_err());
    library.add_reference("Paper", "Author", "2026").unwrap();
    let pdf = work.path().join("source.pdf");
    fs::write(&pdf, b"%PDF-1.7\nOriginal attachment\n").unwrap();
    let reference = library.snapshot().unwrap().references.pop().unwrap();
    library.attach_pdf(&reference.id, &pdf).unwrap();
    let attachment = &library.snapshot().unwrap().references[0].attachments[0].id;
    fs::write(
        library.pdf_source(attachment).unwrap().1,
        b"Corrupted source PDF",
    )
    .unwrap();
    assert!(
        library
            .create_backup(&destination)
            .unwrap_err()
            .to_string()
            .contains("failed its checksum")
    );
    assert_eq!(fs::read_dir(destination).unwrap().count(), 0);
}

#[test]
fn older_backups_restore_once_and_preserve_existing_library_data() {
    use sha2::{Digest, Sha256};
    let temp = tempdir().unwrap();
    let library = Library::open(temp.path().join("original")).unwrap();
    library.add_reference("Restored paper", "", "").unwrap();
    let backup = library.create_backup(temp.path()).unwrap();
    let backup_database = backup.directory.join("library.sqlite");
    let connection = Connection::open(&backup_database).unwrap();
    connection
        .execute("DROP TABLE saved_pdf_search_modes", [])
        .unwrap();
    drop(connection);
    let manifest = backup.directory.join("backup.json");
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    metadata["database_sha256"] =
        format!("{:x}", Sha256::digest(fs::read(backup_database).unwrap())).into();
    fs::write(&manifest, serde_json::to_vec(&metadata).unwrap()).unwrap();

    let existing = Library::open(temp.path().join("existing")).unwrap();
    existing
        .create_collection("Local collection", None)
        .unwrap();
    assert!(!existing.can_restore_backup().unwrap());
    assert!(existing.restore_backup(&backup.directory).is_err());
    assert!(
        existing
            .restore_backup_as_new(&backup.directory, &backup.directory)
            .is_err()
    );
    let earlier = fs::read(&manifest).unwrap();
    let separate = existing
        .restore_backup_as_new(&backup.directory, temp.path())
        .unwrap();
    assert_ne!(separate.directory, backup.directory);
    assert_eq!(separate.references, 1);
    assert_eq!(fs::read(&manifest).unwrap(), earlier);
    let restored = Library::open(separate.directory).unwrap();
    assert_eq!(
        restored.snapshot().unwrap().references[0].title,
        "Restored paper"
    );
    let snapshot = existing.snapshot().unwrap();
    assert!(snapshot.references.is_empty());
    assert_eq!(snapshot.collections[0].name, "Local collection");

    let empty = Library::open(temp.path().join("empty")).unwrap();
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let restore = || {
            barrier.wait();
            empty.restore_backup(&backup.directory)
        };
        let first = scope.spawn(restore);
        let second = scope.spawn(restore);
        let results = [first.join().unwrap(), second.join().unwrap()];
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert!(
            results
                .into_iter()
                .find_map(|result| result.err())
                .unwrap()
                .to_string()
                .contains("empty library")
        );
    });
    let snapshot = empty.snapshot().unwrap();
    assert_eq!(snapshot.references.len(), 1);
    assert_eq!(snapshot.references[0].title, "Restored paper");
}
