use prometheia_library::{AgentLibrary, Library};
use rusqlite::{Connection, params};
use serde_json::json;
use tempfile::tempdir;

#[test]
fn shared_search_deduplicates_and_preserves_title_ranking_and_metadata_matches() {
    let dir = tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let db = Connection::open(dir.path().join("library.sqlite")).unwrap();

    for group in ["first", "second", "private"] {
        db.execute(
            "INSERT INTO collections (id,name,library) VALUES (?1,?1,'Test')",
            [group],
        )
        .unwrap();
    }
    for (id, title, groups) in [
        ("direct", "Élan Navigation", vec!["first", "second"]),
        ("tied", "Élan Navigation", vec!["first"]),
        ("author", "Elaborate methods", vec!["first"]),
        ("private", "01 Élan Navigation", vec!["private"]),
    ] {
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'journalArticle',?3,?4,?5)",
            params![
                id,
                title,
                json!(["Élan Researcher"]).to_string(),
                json!({"abstractNote": "Navigation methods", "DOI": "10.0000/abc123"}).to_string(),
                json!(["keyword"]).to_string(),
            ],
        )
        .unwrap();
        for group in groups {
            db.execute("INSERT INTO memberships VALUES (?1,?2,0)", [group, id])
                .unwrap();
        }
    }

    library
        .set_agent_access(true, &["first".into(), "second".into()])
        .unwrap();
    let agent = AgentLibrary::new(dir.path());
    let search = |query, scope, limit| {
        agent
            .search(query, scope, limit)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(search("ÉLAN navi", None, 3), ["direct", "tied", "author"]);
    assert_eq!(search("ÉLAN navi", None, 1), ["direct"]);
    assert_eq!(search("ÉLAN navi", Some("second"), 50), ["direct"]);
    assert!(search("ÉLAN navi", Some("private"), 50).is_empty());
    assert_eq!(
        search("10.0000/abc123 keyWORD", Some("first"), 50),
        ["author", "direct", "tied"]
    );
    library.set_agent_access(true, &["second".into()]).unwrap();
    assert_eq!(search("ÉLAN navi", None, 50), ["direct"]);
    assert!(search("ÉLAN navi", Some("first"), 50).is_empty());
    assert!(agent.paper("tied").is_err());

    // MCP can start before the upgraded app creates its new index.
    db.execute("DROP INDEX memberships_by_reference", [])
        .unwrap();
    assert_eq!(search("ÉLAN navi", None, 50), ["direct"]);
    let upgraded = Library::open(dir.path()).unwrap();
    assert_eq!(upgraded.agent_access().unwrap().collection_ids, ["second"]);
    assert_eq!(search("ÉLAN navi", None, 50), ["direct"]);
}
