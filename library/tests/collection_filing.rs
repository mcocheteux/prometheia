use prometheia_library::Library;
use rusqlite::Connection;
use tempfile::tempdir;

#[test]
fn files_references_atomically_and_respects_existing_and_merged_memberships() {
    let work = tempdir().unwrap();
    let library = Library::open(work.path()).unwrap();
    let db = Connection::open(work.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO collections (id,name,library) VALUES ('source','Source','Fixture'),('destination','Destination','Fixture');
         INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES
          ('keeper','Keeper','journalArticle','[]','{}','[]'),('alias','Alias','journalArticle','[]','{}','[]'),
          ('paper','Paper','journalArticle','[\"Ana García\"]','{\"DOI\":\"10.1234/fixture\"}','[]');
         INSERT INTO memberships VALUES ('source','paper',0),('destination','alias',0);
         INSERT INTO zotero_membership_exclusions (collection_id,reference_id) VALUES ('destination','paper');",
    ).unwrap();
    library.merge_refs("keeper", "alias").unwrap();

    assert!(
        library
            .file_references(&["paper".into(), "deleted".into()], "destination")
            .is_err()
    );
    assert!(
        library
            .file_references(&["paper".into()], "deleted")
            .is_err()
    );
    let memberships = || {
        db.prepare("SELECT collection_id,reference_id FROM memberships ORDER BY collection_id,reference_id")
            .unwrap().query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap()
    };
    assert_eq!(
        memberships(),
        [
            ("destination".into(), "alias".into()),
            ("source".into(), "paper".into())
        ]
    );

    let ids = [
        "paper".into(),
        "keeper".into(),
        "alias".into(),
        "paper".into(),
    ];
    assert_eq!(library.file_references(&ids, "destination").unwrap(), 1);
    assert_eq!(library.file_references(&ids, "destination").unwrap(), 0);
    assert_eq!(
        memberships(),
        [
            ("destination".into(), "alias".into()),
            ("destination".into(), "paper".into()),
            ("source".into(), "paper".into())
        ]
    );
    let item = library
        .snapshot()
        .unwrap()
        .references
        .into_iter()
        .find(|item| item.id == "paper")
        .unwrap();
    assert_eq!(item.authors, ["Ana García"]);
    assert_eq!(item.fields["DOI"], "10.1234/fixture");
    let exclusions = db
        .query_row(
            "SELECT count(*) FROM zotero_membership_exclusions",
            [],
            |row| row.get::<_, usize>(0),
        )
        .unwrap();
    assert_eq!(exclusions, 0);
}

#[test]
fn files_a_whole_large_result_without_the_sql_parameter_limit() {
    let work = tempdir().unwrap();
    let library = Library::open(work.path()).unwrap();
    let db = Connection::open(work.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO collections (id,name,library) VALUES ('target','Target','Fixture');
         WITH RECURSIVE seq(id) AS (SELECT 0 UNION ALL SELECT id+1 FROM seq WHERE id<9999)
         INSERT INTO refs (id,title,kind,authors,fields,tags)
         SELECT 'ref-' || id,'Fixture','journalArticle','[]','{}','[]' FROM seq;",
    )
    .unwrap();
    let ids: Vec<_> = (0..10_000).map(|id| format!("ref-{id}")).collect();
    assert_eq!(library.file_references(&ids, "target").unwrap(), ids.len());
    let orders: (i64, i64, i64) = db
        .query_row(
            "SELECT min(sort_order),max(sort_order),count(DISTINCT sort_order) FROM memberships",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(orders, (0, 9999, 10_000));
    let removed = library
        .remove_references_from_collection(&ids, "target")
        .unwrap();
    assert_eq!(removed, ids.len());
    assert_eq!(
        library
            .remove_references_from_collection(&ids, "target")
            .unwrap(),
        0
    );
    assert_eq!(library.snapshot().unwrap().references.len(), ids.len());
}

#[test]
fn deletes_reference_family_and_dependents_without_deleting_folders() {
    let work = tempdir().unwrap();
    let library = Library::open(work.path()).unwrap();
    let db = Connection::open(work.path().join("library.sqlite")).unwrap();
    db.execute_batch("INSERT INTO collections (id,name,library) VALUES ('folder','Folder','Fixture');
        INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES ('keeper','Keeper','journalArticle','[]','{}','[]'), ('alias','Alias','journalArticle','[]','{}','[]'), ('other','Other','journalArticle','[]','{}','[]');
        INSERT INTO memberships VALUES ('folder','keeper',0),('folder','other',1);
        INSERT INTO attachments (id,reference_id,title,filename) VALUES ('pdf','alias','File','file.pdf');
        INSERT INTO notes VALUES ('note','alias','pdf','Note','Body');
        INSERT INTO note_edits (note_id,plain_text) VALUES ('note','Edited');
        INSERT INTO annotations VALUES ('mark','pdf',1,'quote','','yellow','1','{}','1','');
        INSERT INTO annotation_edits (annotation_id,text) VALUES ('mark','Edited');").unwrap();
    library.merge_refs("keeper", "alias").unwrap();
    assert!(library.delete_references(&["keeper".into(),"missing".into()]).is_err());
    assert_eq!(library.delete_references(&["keeper".into(), "alias".into()]).unwrap(), 1);
    let snapshot = library.snapshot().unwrap();
    assert_eq!(snapshot.references.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["other"]);
    assert_eq!(snapshot.collections.len(), 1);
    assert_eq!(db.query_row("SELECT count(*) FROM deleted_references", [], |r| r.get::<_,usize>(0)).unwrap(), 2);
    assert_eq!(db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_,usize>(0)).unwrap(), 0);
}
