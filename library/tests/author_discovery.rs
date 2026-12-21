use prometheia_library::{AgentLibrary, Library, PassageSearch, ResearchGroupRef};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use tempfile::tempdir;

#[test]
fn matching_full_author_names_connect_groups_graphs_and_evidence() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO collections VALUES ('shared',NULL,'Reading group','Fixture'),
                                        ('private',NULL,'Unshared','Fixture');",
    )
    .unwrap();
    for (number, (id, names, collection)) in [
        ("seed", vec!["Ana García"], "shared"),
        ("inverted", vec!["Garcia, Ana"], "shared"),
        (
            "decomposed",
            vec!["Ana Garci\u{301}a", "ANA GARCIA"],
            "shared",
        ),
        ("initial", vec!["A. García"], "shared"),
        ("another", vec!["Diego Garcia"], "shared"),
        ("literal", vec!["Consortium, Northern Office"], "shared"),
        ("similar", vec!["Northern Office Consortium"], "shared"),
        ("kala", vec!["कला"], "shared"),
        ("kali", vec!["कलि"], "shared"),
        ("hidden", vec!["Ana García"], "private"),
    ]
    .into_iter()
    .enumerate()
    {
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?1,'journalArticle',?2,'{}','[]')",
            params![id,json!(names).to_string()],
        ).unwrap();
        db.execute("INSERT INTO memberships VALUES (?1,?2,0)", [collection, id])
            .unwrap();
        let digest = format!("{number:064x}");
        db.execute(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?1,?1,'fixture.pdf',?2)",
            params![id,digest],
        ).unwrap();
        library
            .index_pdf(
                &digest,
                &["Calibration result measured in the first trial.".into()],
                false,
            )
            .unwrap();
    }
    let literal = json!([{
        "given":"","family":"Consortium, Northern Office","role":"author","literal":true
    }]);
    db.execute(
        "INSERT INTO creator_details VALUES ('literal',?1)",
        [literal.to_string()],
    )
    .unwrap();
    library.set_agent_access(true, &["shared".into()]).unwrap();
    let agent = AgentLibrary::new(directory.path());

    for query in ["García, Ana", "Ana Garcia", "ANA  GARCÍA"] {
        let listing = serde_json::to_value(
            agent
                .list_research_groups("author", Some(query), None, 12)
                .unwrap(),
        )
        .unwrap();
        let groups = listing["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0]["key"], "ana garcia");
        assert_eq!(groups[0]["paper_count"], 3);
    }
    let listing = serde_json::to_value(
        agent
            .list_research_groups("author", Some("कला"), None, 12)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(listing["groups"][0]["example_paper_ids"], json!(["kala"]));
    assert_eq!(listing["groups"].as_array().unwrap().len(), 1);
    let literal_group = ResearchGroupRef {
        kind: "author",
        key: "consortium, northern office",
    };
    assert_eq!(
        library
            .research_group_papers(&literal_group, Some("shared"))
            .unwrap(),
        ["literal"]
    );

    let graph = serde_json::to_value(
        agent
            .related_papers_with_connection("seed", None, 12, Some("author"))
            .unwrap(),
    )
    .unwrap();
    let edges = graph["edges"].as_array().unwrap();
    assert_eq!(
        edges
            .iter()
            .map(|edge| edge["to"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["decomposed", "inverted"]
    );
    assert!(
        edges
            .iter()
            .all(|edge| edge["shared_authors"] == json!(["Ana García"]))
    );

    let evidence = |group_key| -> Value {
        serde_json::to_value(
            agent
                .search_passages(PassageSearch {
                    query: "calibration",
                    group: Some(ResearchGroupRef {
                        kind: "author",
                        key: group_key,
                    }),
                    ..PassageSearch::default()
                })
                .unwrap(),
        )
        .unwrap()
    };
    let current = evidence("ana garcia");
    assert_eq!(current, evidence("garcía, ana"));
    let links: Vec<_> = current["passages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["source_url"].as_str().unwrap())
        .collect();
    assert_eq!(
        links,
        [
            "prometheia://open?attachment=decomposed&page=1",
            "prometheia://open?attachment=inverted&page=1",
            "prometheia://open?attachment=seed&page=1"
        ]
    );
}

#[test]
fn desktop_group_graph_uses_complete_memberships_and_scope() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    db.execute(
        "INSERT INTO collections VALUES ('scope',NULL,'Scope','Fixture')",
        [],
    )
    .unwrap();
    for number in 0..15 {
        let id = format!("paper-{number:02}");
        let names = if number < 5 {
            json!(["Alice Alpha"])
        } else {
            json!(["Alice Alpha", "Bob Beta"])
        };
        db.execute("INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?1,'journalArticle',?2,'{}','[]')", params![id,names.to_string()]).unwrap();
        if number < 12 {
            db.execute("INSERT INTO memberships VALUES ('scope',?1,0)", [&id])
                .unwrap();
        }
    }
    let groups =
        serde_json::to_value(library.all_research_groups("author", None, None).unwrap()).unwrap();
    let groups = groups.as_array().unwrap();
    let keys = groups
        .iter()
        .map(|g| g["key"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        library
            .research_group_map_links("author", &keys, None)
            .unwrap(),
        vec![(0, 1, 10)]
    );
    assert_eq!(
        library
            .research_group_map_links("author", &keys, Some("scope"))
            .unwrap(),
        vec![(0, 1, 7)]
    );
    assert!(
        groups[0]["example_paper_ids"]
            .as_array()
            .unwrap()
            .iter()
            .all(|id| !groups[1]["example_paper_ids"]
                .as_array()
                .unwrap()
                .contains(id))
    );
}
