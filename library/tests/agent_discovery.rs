use prometheia_library::{
    AgentLibrary, EvidenceQuery, Library, PaperNeighborhood, PassageFilter, PassageSearch,
    ResearchGroupRef,
};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use tempfile::tempdir;

#[test]
fn topic_neighbors_keep_shared_titles_in_a_focused_collection() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO collections VALUES ('shared',NULL,'Retinal research','Test'),
                                      ('private',NULL,'Private','Test');",
    )
    .unwrap();
    for (number, (id, title, abstract_text, scope)) in [
        (
            "seed",
            "Retinal calibration: adaptive photometry",
            "",
            "shared",
        ),
        (
            "z-close",
            "Retinal calibration with adaptive photometry",
            "",
            "shared",
        ),
        (
            "a-abstract",
            "New measurements",
            "Retinal calibration with adaptive photometry.",
            "shared",
        ),
        ("a-broad", "Retinal calibration protocol", "", "shared"),
        ("b-broad", "Retinal calibration atlas", "", "shared"),
        ("c-broad", "Retinal calibration review", "", "shared"),
        ("d-broad", "Retinal calibration experiments", "", "shared"),
        (
            "background",
            "Optical measurement notes",
            "Retinal calibration is sometimes used.",
            "shared",
        ),
        (
            "hidden",
            "Retinal calibration: adaptive photometry",
            "",
            "private",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let fields = json!({"abstractNote": abstract_text}).to_string();
        let digest = format!("{number:064x}");
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'journalArticle','[]',?3,'[]')",
            params![id, title, fields],
        ).unwrap();
        db.execute("INSERT INTO memberships VALUES (?1,?2,0)", [scope, id])
            .unwrap();
        db.execute(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?1,?1,'fixture.pdf',?2)",
            params![id, digest],
        ).unwrap();
        let passage = match id {
            "a-broad" | "background" | "hidden" => {
                "We evaluated cross-device validation on the control group."
            }
            _ => "Optical methods for the reference group.",
        };
        library
            .index_pdf(&digest, &[passage.into()], false)
            .unwrap();
    }
    library.set_agent_access(true, &["shared".into()]).unwrap();
    let agent = AgentLibrary::new(directory.path());
    let graph = |limit| {
        serde_json::to_value(
            agent
                .related_papers_with_connection("seed", Some("shared"), limit, Some("topic"))
                .unwrap(),
        )
        .unwrap()
    };
    assert_eq!(graph(1)["edges"][0]["to"], "z-close");
    let full = graph(25);
    let edges = full["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 6);
    assert_eq!(edges[1]["to"], "a-abstract");
    let broad = edges.iter().find(|edge| edge["to"] == "a-broad").unwrap();
    assert_eq!(broad["shared_topics"], json!(["retinal calibration"]));
    assert!(
        edges
            .iter()
            .all(|edge| edge["to"] != "background" && edge["to"] != "hidden")
    );

    let evidence = serde_json::to_value(
        agent
            .search_passages(PassageSearch {
                query: "cross-device validation",
                collection: Some("shared"),
                neighborhood: Some(PaperNeighborhood {
                    paper_id: "seed",
                    connection: Some("topic"),
                    limit: Some(12),
                }),
                ..PassageSearch::default()
            })
            .unwrap(),
    )
    .unwrap();
    let hits = evidence["passages"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0]["source_url"],
        "prometheia://open?attachment=a-broad&page=1"
    );
}

#[test]
fn passage_modes_preserve_phrase_order_and_prioritize_distinct_papers() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    for collection in ["shared", "private"] {
        db.execute(
            "INSERT INTO collections (id,name,library) VALUES (?1,?1,'Test')",
            [collection],
        )
        .unwrap();
    }
    let dense = "Retinal calibration calibration. ".repeat(16);
    let sparse = format!(
        "Retinal response measured during calibration. {}",
        "Other results. ".repeat(100)
    );
    for (index, (paper, collection, pages)) in [
        (
            "dense",
            "shared",
            vec![dense.clone(), dense.clone(), dense.clone()],
        ),
        (
            "sparse",
            "shared",
            vec![
                sparse,
                format!("Retinal response {} calibration.", "other ".repeat(17)),
            ],
        ),
        (
            "synonym",
            "shared",
            vec!["Photometry measures light.".into()],
        ),
        ("hidden", "private", vec![dense]),
    ]
    .into_iter()
    .enumerate()
    {
        let digest = format!("{index:064x}");
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?1,'journalArticle','[]','{}','[]')",
            [paper],
        ).unwrap();
        db.execute(
            "INSERT INTO memberships VALUES (?1,?2,0)",
            [collection, paper],
        )
        .unwrap();
        db.execute(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?1,?1,'fixture.pdf',?2)",
            params![paper, digest],
        ).unwrap();
        library.index_pdf(&digest, &pages, false).unwrap();
    }
    library.set_agent_access(true, &["shared".into()]).unwrap();
    let agent = AgentLibrary::new(directory.path());
    let search = |query, match_mode, order, limit| {
        serde_json::to_value(
            agent
                .search_passages(PassageSearch {
                    query,
                    match_mode,
                    order,
                    limit: Some(limit),
                    ..PassageSearch::default()
                })
                .unwrap(),
        )
        .unwrap()
    };
    let paper_ids = |result: &Value| {
        result["passages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|hit| hit["paper"]["id"].clone())
            .collect::<Vec<_>>()
    };
    let diverse = search("retinal calibration", None, None, 2);
    assert_eq!(diverse["returned_papers"], 2);
    assert_eq!(paper_ids(&diverse), vec![json!("dense"), json!("sparse")]);
    assert_eq!(diverse["next_offset"], 2);
    for order in ["papers", "relevance"] {
        let all = search("retinal calibration", None, Some(order), 25);
        let batch = |offset| {
            serde_json::to_value(
                agent
                    .search_passages(PassageSearch {
                        query: "retinal calibration",
                        order: Some(order),
                        limit: Some(2),
                        offset: Some(offset),
                        ..PassageSearch::default()
                    })
                    .unwrap(),
            )
            .unwrap()
        };
        let first = batch(0);
        let last = batch(2);
        let mut joined = first["passages"].as_array().unwrap().clone();
        joined.extend_from_slice(last["passages"].as_array().unwrap());
        assert_eq!(json!(joined), all["passages"]);
        assert_eq!(first["next_offset"], 2);
        assert_eq!(last["next_offset"], Value::Null);
        let beyond = batch(u32::MAX);
        assert_eq!(beyond["passages"], json!([]));
        assert_eq!(beyond["next_offset"], Value::Null);
    }
    let selected = ["dense".to_owned(), "hidden".to_owned()];
    let deep_search = |pages_per_paper, offset| {
        agent
            .search_passages(PassageSearch {
                query: "retinal calibration",
                paper_ids: Some(&selected),
                pages_per_paper: Some(pages_per_paper),
                limit: Some(2),
                offset,
                ..PassageSearch::default()
            })
            .map(|hits| serde_json::to_value(hits).unwrap())
    };
    let first = deep_search(3, None).unwrap();
    assert_eq!(paper_ids(&first), [json!("dense"), json!("dense")]);
    assert_eq!(first["next_offset"], 2);
    let next = deep_search(3, Some(2)).unwrap();
    assert_eq!(paper_ids(&next), [json!("dense")]);
    assert_eq!(
        next["passages"][0]["source_url"],
        "prometheia://open?attachment=dense&page=3"
    );
    assert_eq!(next["next_offset"], Value::Null);
    assert_eq!(paper_ids(&deep_search(1, None).unwrap()), [json!("dense")]);
    assert!(deep_search(0, None).is_err());
    assert!(deep_search(26, None).is_err());

    let ranked = search("retinal calibration", None, Some("relevance"), 2);
    assert_eq!(ranked["returned_papers"], 1);
    assert_eq!(paper_ids(&ranked), vec![json!("dense"), json!("dense")]);
    let nearby = search("calibration retinal", Some("near"), None, 12);
    assert_eq!(
        paper_ids(&nearby),
        vec![json!("dense"), json!("sparse"), json!("dense")]
    );
    let sparse_hit = &nearby["passages"][1];
    assert_eq!(sparse_hit["page"], 1);
    assert_eq!(
        sparse_hit["source_url"],
        "prometheia://open?attachment=sparse&page=1"
    );
    let phrase = search("Retinal calibration calibration", Some("phrase"), None, 12);
    assert_eq!(paper_ids(&phrase), vec![json!("dense"), json!("dense")]);
    let hit = &phrase["passages"][0];
    assert_eq!(hit["page"], 1);
    assert!(
        hit["excerpt"]
            .as_str()
            .unwrap()
            .contains("Retinal calibration calibration")
    );
    assert_eq!(
        hit["source_url"],
        "prometheia://open?attachment=dense&page=1"
    );
    let any = search("retinal photometry", Some("any"), None, 3);
    assert_eq!(any["returned_papers"], 3);
    assert!(paper_ids(&any).contains(&json!("synonym")));
    assert!(paper_ids(&search("retinal photometry", Some("all"), None, 3)).is_empty());
    let queries = ["Photometry measures".to_string()];
    let combined = serde_json::to_value(
        agent
            .search_passages(PassageSearch {
                query: "Retinal calibration calibration",
                alternatives: &queries,
                match_mode: Some("phrase"),
                limit: Some(3),
                ..PassageSearch::default()
            })
            .unwrap(),
    )
    .unwrap();
    assert_eq!(combined["returned_papers"], 2);
    let ids = paper_ids(&combined);
    assert!(ids[..2].contains(&json!("dense")));
    assert!(ids[..2].contains(&json!("synonym")));
    assert_eq!(ids[2], "dense");
}

#[test]
fn discovery_scopes_full_text_graph_groups_and_page_citations() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();

    for group in ["shared", "private"] {
        db.execute(
            "INSERT INTO collections (id,name,library) VALUES (?1,?1,'Test')",
            [group],
        )
        .unwrap();
    }
    let papers = [
        (
            "seed",
            "Landmark wayfinding experiments",
            "Ada Lovelace",
            "shared",
            'a',
        ),
        (
            "topic",
            "Landmark wayfinding in cities",
            "Marie Curie",
            "shared",
            'b',
        ),
        (
            "author",
            "Catalogues of natural history",
            "ada  lovelace",
            "shared",
            'c',
        ),
        (
            "unindexed",
            "Biographies and letters",
            "Another Author",
            "shared",
            'd',
        ),
        (
            "hidden",
            "Landmark wayfinding in secret cities",
            "Ada Lovelace",
            "private",
            'e',
        ),
    ];
    for (id, title, author, group, digit) in papers {
        let digest = digit.to_string().repeat(64);
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'journalArticle',?3,?4,'[]')",
            params![id,title,json!([author]).to_string(),json!({"date":"2026-03-01","DOI":"10.0000/example"}).to_string()],
        ).unwrap();
        db.execute("INSERT INTO memberships VALUES (?1,?2,0)", [group, id])
            .unwrap();
        db.execute(
            "INSERT INTO attachments (id, reference_id,title, filename,digest) VALUES (?1,?2,?2,'fixture.pdf',?3)",
            params![format!("{id}+attachment"),id,digest],
        ).unwrap();
        if id != "unindexed" {
            library
                .index_pdf(
                    &digest,
                    &[
                        format!("Landmark wayfinding helps readers. {title}."),
                        "A second landmark wayfinding passage.".into(),
                        "A third landmark wayfinding passage.".into(),
                    ],
                    id == "topic",
                )
                .unwrap();
        }
    }
    db.execute(
        "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES ('0-private-copy','hidden','Copy','fixture.pdf',?1)",
        ["a".repeat(64)],
    ).unwrap();
    library.set_agent_access(true, &["shared".into()]).unwrap();
    let agent = AgentLibrary::new(directory.path());
    let search = |scope| -> Value {
        serde_json::to_value(
            agent
                .search_library_passages("landmark wayfinding", scope, None, None, 25)
                .unwrap(),
        )
        .unwrap()
    };

    let result = search(None);
    assert_eq!(result["indexed_pdfs"], 3);
    assert_eq!(result["shared_pdfs"], 4);
    let passages = result["passages"].as_array().unwrap();
    assert_eq!(passages.len(), 6);
    assert!(
        passages.iter().all(|hit| {
            hit["paper"]["id"] != "hidden" && hit["attachment_id"] != "0-private-copy"
        })
    );
    let hit = passages
        .iter()
        .find(|hit| hit["paper"]["id"] == "topic")
        .unwrap();
    assert_eq!(hit["ocr"], true);
    assert_eq!(hit["paper"]["doi"], "10.0000/example");
    assert_eq!(hit["doi_url"], "https://doi.org/10.0000/example");
    assert!(
        hit["citation"]
            .as_str()
            .unwrap()
            .starts_with("Marie Curie (2026), PDF p.")
    );
    let link = url::Url::parse(hit["source_url"].as_str().unwrap()).unwrap();
    assert!(
        link.query_pairs()
            .any(|(key, value)| key == "attachment" && value == "topic+attachment")
    );
    assert_eq!(search(Some("private"))["passages"], json!([]));
    assert_eq!(search(Some("private"))["shared_pdfs"], 0);
    let narrowed = serde_json::to_value(
        agent
            .search_library_passages(
                "landmark wayfinding",
                None,
                Some(&["topic".into(), "hidden".into()]),
                None,
                25,
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(narrowed["shared_pdfs"], 1);
    let hits = narrowed["passages"].as_array().unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().all(|hit| hit["paper"]["id"] == "topic"));

    let topics =
        serde_json::to_value(agent.list_research_groups("topic", None, None, 12).unwrap()).unwrap();
    assert_eq!(topics["shared_papers"], 4);
    let list = topics["groups"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["key"], "landmark wayfinding");
    assert_eq!(list[0]["paper_count"], 2);
    assert_eq!(list[0]["example_paper_ids"], json!(["seed", "topic"]));
    let authors = serde_json::to_value(
        agent
            .list_research_groups("author", None, None, 12)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(authors["groups"][0]["paper_count"], 2);
    let other = serde_json::to_value(
        agent
            .list_research_groups("topic", None, Some("private"), 12)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(other["groups"], json!([]));
    let scoped = serde_json::to_value(
        agent
            .search_library_passages(
                "landmark wayfinding",
                None,
                None,
                Some(ResearchGroupRef {
                    kind: "topic",
                    key: "landmark wayfinding",
                }),
                25,
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(scoped["shared_pdfs"], 2);
    assert!(
        scoped["passages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|hit| hit["paper"]["id"] == "seed" || hit["paper"]["id"] == "topic")
    );
    let intersection = serde_json::to_value(
        agent
            .search_library_passages(
                "landmark wayfinding",
                None,
                Some(&["author".into(), "topic".into()]),
                Some(ResearchGroupRef {
                    kind: "topic",
                    key: "landmark wayfinding",
                }),
                25,
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(intersection["shared_pdfs"], 1);

    let graph = serde_json::to_value(agent.related_papers("seed", None, 10).unwrap()).unwrap();
    let edges = graph["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 2);
    assert_eq!(
        edges.iter().find(|edge| edge["to"] == "author").unwrap()["shared_authors"],
        json!(["Ada Lovelace"])
    );
    let related = edges.iter().find(|edge| edge["to"] == "topic").unwrap();
    assert_eq!(related["shared_terms"], json!(["landmark", "wayfinding"]));
    assert_eq!(related["shared_topics"], json!(["landmark wayfinding"]));
    assert!(graph["groups"].as_array().unwrap().iter().any(|group|
        group["kind"] == "topic" && group["paper_ids"] == json!(["seed","topic"])));
    assert!(agent.related_papers("hidden", None, 10).is_err());
    let neighborhood_search = |seed, connection, ids| {
        agent
            .search_passages(PassageSearch {
                query: "landmark wayfinding",
                neighborhood: Some(PaperNeighborhood {
                    paper_id: seed,
                    connection: Some(connection),
                    limit: Some(1),
                }),
                paper_ids: ids,
                ..PassageSearch::default()
            })
            .map(|result| serde_json::to_value(result).unwrap())
    };
    for (connection, expected) in [("topic", ["seed", "topic"]), ("author", ["author", "seed"])] {
        let matches = neighborhood_search("seed", connection, None).unwrap();
        assert_eq!(matches["indexed_pdfs"], 2);
        assert_eq!(matches["returned_papers"], 2);
        assert!(
            matches["passages"]
                .as_array()
                .unwrap()
                .iter()
                .all(|hit| expected.iter().any(|id| hit["paper"]["id"] == *id))
        );
    }
    let explicit = ["topic".into(), "author".into(), "hidden".into()];
    let matches = neighborhood_search("seed", "topic", Some(&explicit)).unwrap();
    assert_eq!(matches["shared_pdfs"], 1);
    assert_eq!(matches["passages"][0]["paper"]["id"], "topic");
    assert!(neighborhood_search("hidden", "topic", None).is_err());
    let desktop = serde_json::to_value(library.related_papers("seed", 10).unwrap()).unwrap();
    assert!(
        desktop["papers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|paper| paper["id"] == "hidden")
    );
    let group = ResearchGroupRef {
        kind: "topic",
        key: "landmark wayfinding",
    };
    let groups =
        serde_json::to_value(library.research_groups("topic", None, None).unwrap()).unwrap();
    assert_eq!(groups[0]["paper_count"], 3);
    assert_eq!(
        library.research_group_papers(&group, None).unwrap(),
        ["hidden", "seed", "topic"]
    );
    assert_eq!(
        library
            .research_group_papers(&group, Some("private"))
            .unwrap(),
        ["hidden"]
    );
    library.merge_refs("seed", "hidden").unwrap();
    assert_eq!(
        library
            .research_group_papers(&group, Some("private"))
            .unwrap(),
        ["seed"]
    );
    assert_eq!(
        library.research_group_papers(&group, None).unwrap(),
        ["seed", "topic"]
    );
    let desktop = serde_json::to_value(library.related_papers("seed", 10).unwrap()).unwrap();
    assert!(
        desktop["papers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|paper| paper["id"] != "hidden")
    );

    library.set_agent_access(false, &[]).unwrap();
    assert_eq!(
        library.research_groups("topic", None, None).unwrap().len(),
        1
    );
    assert!(library.related_papers("seed", 10).is_ok());
    assert!(agent.related_papers("seed", None, 10).is_err());
    assert!(agent.list_research_groups("topic", None, None, 12).is_err());
    assert!(neighborhood_search("seed", "topic", None).is_err());

    assert!(
        agent
            .search_library_passages("wayfinding", None, None, None, 5)
            .is_err()
    );
}

#[test]
fn group_search_includes_papers_beyond_its_examples_and_explicit_id_limit() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    db.execute(
        "INSERT INTO collections VALUES ('shared',NULL,'Shared','Fixture')",
        [],
    )
    .unwrap();
    let digest = "f".repeat(64);
    for n in 0..60 {
        let id = format!("paper-{n:02}");
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'journalArticle','[]',?3,'[]')",
            params![id,format!("Retinal calibration {n}"),json!({"abstractNote":"Laboratory measurements"}).to_string()],
        ).unwrap();
        db.execute(
            "INSERT INTO memberships VALUES ('shared',?1,?2)",
            params![id, n],
        )
        .unwrap();
        if n == 59 {
            db.execute(
                "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES ('last',?1,'Last','last.pdf',?2)",
                params![id, digest],
            ).unwrap();
        }
    }
    library
        .index_pdf(&digest, &["Distinctive optical result.".into()], false)
        .unwrap();
    library.set_agent_access(true, &["shared".into()]).unwrap();
    let agent = AgentLibrary::new(directory.path());
    let groups =
        serde_json::to_value(agent.list_research_groups("topic", None, None, 12).unwrap()).unwrap();
    assert_eq!(groups["groups"][0]["key"], "retinal calibration");
    assert_eq!(groups["groups"][0]["paper_count"], 60);
    assert_eq!(
        groups["groups"][0]["example_paper_ids"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    let result = serde_json::to_value(
        agent
            .search_library_passages(
                "distinctive optical",
                None,
                None,
                Some(ResearchGroupRef {
                    kind: "topic",
                    key: "retinal calibration",
                }),
                10,
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(result["indexed_pdfs"], 1);
    assert_eq!(result["passages"][0]["paper"]["id"], "paper-59");
}

#[test]
fn doi_connections_link_literal_mentions_in_shared_indexed_pdfs() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();

    for group in ["shared", "private"] {
        db.execute(
            "INSERT INTO collections (id,name,library) VALUES (?1,?1,'Test')",
            [group],
        )
        .unwrap();
    }
    for (index, (paper, collection, doi, pages)) in [
        (
            "seed",
            "shared",
            "https://doi.org/10.1111/EXAMPLE",
            vec!["Origin of the measure. DOI 10.1111/example."],
        ),
        (
            "0-prefix",
            "shared",
            "",
            vec!["See 10.1111/example.2 for luminance."],
        ),
        (
            "1-punctuation",
            "shared",
            "",
            vec!["See 10 1111 example for luminance."],
        ),
        (
            "2-copy",
            "shared",
            "10.1111/example",
            vec!["See 10.1111/example for luminance."],
        ),
        (
            "followup",
            "shared",
            "10.1111/new",
            vec![
                "No reference here.",
                "Éclairage and luminance (https://doi.org/10.1111/ExAmPlE). Also 10.1111/new and 10.1111/hidden.",
                "A repeated DOI 10.1111/example.",
            ],
        ),
        (
            "hidden",
            "private",
            "10.1111/hidden",
            vec!["Private luminance origin 10.1111/example."],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?1,'journalArticle','[]',?2,'[]')",
            params![paper,json!({"DOI":doi}).to_string()],
        ).unwrap();
        db.execute(
            "INSERT INTO memberships VALUES (?1,?2,0)",
            [collection, paper],
        )
        .unwrap();
        let digest = format!("{index:064x}");
        db.execute(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?2,?2,'fixture.pdf',?3)",
            params![format!("{paper} file"),paper,digest],
        ).unwrap();
        let pages = pages.into_iter().map(String::from).collect::<Vec<_>>();
        library
            .index_pdf(&digest, &pages, paper == "followup")
            .unwrap();
    }
    db.execute(
        "INSERT INTO attachments (id,reference_id,title,filename,digest)
          VALUES ('a-private-copy','hidden','Copy','fixture.pdf',?1)",
        [format!("{:064x}", 4)],
    )
    .unwrap();
    let agent = AgentLibrary::new(directory.path());
    let edges = |seed, scope| agent.related_papers_with_connection(seed, scope, 12, Some("doi"));
    assert!(edges("seed", None).is_err());
    library.set_agent_access(true, &["shared".into()]).unwrap();
    let result = serde_json::to_value(edges("seed", Some("shared")).unwrap()).unwrap();
    assert_eq!(result["papers"].as_array().unwrap().len(), 2);
    assert_eq!(result["papers"][1]["id"], "followup");
    let hits = result["edges"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["from"], "followup");
    assert_eq!(hits[0]["to"], "seed");
    let mention = &hits[0]["doi_mention"];
    assert_eq!(mention["doi"], "10.1111/example");
    assert_eq!(mention["page"], 2);
    assert_eq!(mention["ocr"], true);
    assert_eq!(
        mention["source_url"],
        "prometheia://open?attachment=followup%20file&page=2"
    );
    assert!(
        mention["excerpt"]
            .as_str()
            .unwrap()
            .contains("10.1111/ExAmPlE")
    );
    assert_eq!(result["doi_scan_limited"], false);
    assert!(edges("seed", Some("private")).is_err());
    assert!(edges("hidden", None).is_err());
    let desktop = serde_json::to_value(library.papers_mentioning_doi("seed", 12).unwrap()).unwrap();
    let desktop_ids: Vec<_> = desktop["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| edge["from"].as_str().unwrap())
        .collect();
    assert_eq!(desktop_ids, vec!["followup", "hidden"]);

    let search = serde_json::to_value(
        agent
            .search_passages(PassageSearch {
                query: "luminance",
                neighborhood: Some(PaperNeighborhood {
                    paper_id: "seed",
                    connection: Some("doi"),
                    limit: None,
                }),
                ..PassageSearch::default()
            })
            .unwrap(),
    )
    .unwrap();
    assert_eq!(search["returned_papers"], 1);
    assert_eq!(search["passages"][0]["paper"]["id"], "followup");

    let references = |paper, collection| {
        agent.related_papers_with_connection(paper, collection, 12, Some("references"))
    };
    let graph = serde_json::to_value(references("followup", Some("shared")).unwrap()).unwrap();
    assert_eq!(graph["source_pdf_indexed"], true);
    assert_eq!(graph["papers"].as_array().unwrap().len(), 3);
    assert_eq!(graph["papers"][1]["id"], "2-copy");
    assert_eq!(graph["papers"][2]["id"], "seed");
    assert_eq!(graph["edges"][0]["from"], "followup");
    assert_eq!(graph["edges"][1]["to"], "seed");
    assert_eq!(
        graph["edges"][0]["doi_mention"]["source_url"],
        "prometheia://open?attachment=followup%20file&page=2"
    );
    assert_eq!(graph["edges"][0]["doi_mention"]["ocr"], true);
    assert!(references("followup", Some("private")).is_err());
    assert!(references("hidden", None).is_err());
    let empty = serde_json::to_value(references("seed", None).unwrap()).unwrap();
    assert!(empty["edges"].as_array().unwrap().is_empty());

    let local =
        serde_json::to_value(library.papers_referenced_by("followup", 12).unwrap()).unwrap();
    let local_ids: Vec<_> = local["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| edge["to"].as_str().unwrap())
        .collect();
    assert_eq!(local_ids, vec!["2-copy", "seed", "hidden"]);
    library.add_reference("No PDF attached", "", "").unwrap();
    let unindexed_id = library
        .snapshot()
        .unwrap()
        .references
        .into_iter()
        .find(|paper| paper.title == "No PDF attached")
        .unwrap()
        .id;
    let unindexed =
        serde_json::to_value(library.papers_referenced_by(&unindexed_id, 12).unwrap()).unwrap();
    assert_eq!(unindexed["source_pdf_indexed"], false);
    assert!(unindexed["edges"].as_array().unwrap().is_empty());

    let search = serde_json::to_value(
        agent
            .search_passages(PassageSearch {
                query: "origin",
                neighborhood: Some(PaperNeighborhood {
                    paper_id: "followup",
                    connection: Some("references"),
                    limit: None,
                }),
                ..PassageSearch::default()
            })
            .unwrap(),
    )
    .unwrap();
    assert_eq!(search["returned_papers"], 1);
    assert_eq!(search["passages"][0]["paper"]["id"], "seed");
}

#[test]
fn topic_variants_share_groups_and_citable_neighborhoods() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO collections VALUES ('shared',NULL,'Shared','Fixture'), ('private',NULL,'Private','Fixture');",
    ).unwrap();
    for (number, (id, title, abstract_text, collection)) in [
        ("seed", "Battery sensors", "", "shared"),
        ("singular", "Battery sensor controls", "", "shared"),
        (
            "abstract",
            "Electrical equipment",
            "Battery sensors monitor load. Battery sensor study.",
            "shared",
        ),
        ("separate", "Battery. Sensors", "", "shared"),
        ("hidden", "Battery sensor controls", "", "private"),
    ]
    .into_iter()
    .enumerate()
    {
        let digest = format!("{number:064x}");
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'journalArticle','[]',?3,'[]')",
            params![id,title,json!({"abstractNote":abstract_text}).to_string()],
        ).unwrap();
        db.execute("INSERT INTO memberships VALUES (?1,?2,0)", [collection, id])
            .unwrap();
        db.execute(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?1,?1,'fixture.pdf',?2)",
            params![id,digest],
        ).unwrap();
        let text = if matches!(id, "singular" | "hidden") {
            "Results under controlled load."
        } else {
            "An overview."
        };
        library.index_pdf(&digest, &[text.into()], false).unwrap();
    }
    library.set_agent_access(true, &["shared".into()]).unwrap();
    let agent = AgentLibrary::new(directory.path());
    for query in ["battery sensor", "battery sensors"] {
        let groups = serde_json::to_value(
            agent
                .list_research_groups("topic", Some(query), None, 25)
                .unwrap(),
        )
        .unwrap();
        let group = &groups["groups"][0];
        assert_eq!(group["key"], "battery sensor");
        assert_eq!(group["paper_count"], 3);
        assert_eq!(group["label"], "battery sensors");
    }
    let ids = library
        .research_group_papers(
            &ResearchGroupRef {
                kind: "topic",
                key: "battery sensors",
            },
            Some("shared"),
        )
        .unwrap();
    assert_eq!(ids, ["abstract", "seed", "singular"]);
    let graph = serde_json::to_value(
        agent
            .related_papers_with_connection("seed", None, 25, Some("topic"))
            .unwrap(),
    )
    .unwrap();
    let edges = graph["edges"].as_array().unwrap();
    let variant = edges.iter().find(|edge| edge["to"] == "singular").unwrap();
    assert_eq!(variant["shared_topics"], json!(["battery sensors"]));
    assert!(edges.iter().all(|edge| edge["to"] != "hidden"));
    assert!(
        edges
            .iter()
            .find(|edge| edge["to"] == "separate")
            .is_none_or(|edge| edge["shared_topics"] == json!([]))
    );
    for group in [
        Some(ResearchGroupRef {
            kind: "topic",
            key: "battery sensors",
        }),
        None,
    ] {
        let use_graph = group.is_none();
        let result = serde_json::to_value(
            agent
                .search_passages(PassageSearch {
                    query: "controlled load",
                    group,
                    neighborhood: use_graph.then_some(PaperNeighborhood {
                        paper_id: "seed",
                        connection: Some("topic"),
                        limit: Some(25),
                    }),
                    ..PassageSearch::default()
                })
                .unwrap(),
        )
        .unwrap();
        let passages = result["passages"].as_array().unwrap();
        assert_eq!(passages.len(), 1);
        assert_eq!(
            passages[0]["source_url"],
            "prometheia://open?attachment=singular&page=1"
        );
    }
}

#[test]
fn topic_browsing_covers_distinct_groups_and_evidence_cites_several_shared_papers() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO collections VALUES ('shared',NULL,'Shared','Fixture'),
                                      ('private',NULL,'Private','Fixture');",
    )
    .unwrap();
    for (n, (paper, title, abstract_text, collection, page)) in [
        (
            "one",
            "Retinal calibration",
            "Adaptive photometry",
            "shared",
            "The controlled optical protocol measures repeatability.",
        ),
        (
            "two",
            "Retinal calibrations",
            "Adaptive photometry",
            "shared",
            "Dose variance limits repeatability.",
        ),
        (
            "three",
            "Stereo triangulation",
            "",
            "shared",
            "Different method.",
        ),
        (
            "four",
            "Stereo triangulation",
            "",
            "shared",
            "Different finding.",
        ),
        (
            "secret",
            "Retinal calibration",
            "Adaptive photometry",
            "private",
            "Private optical protocol and dose variance.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let authors = match paper {
            "one" => json!(["Ana García"]),
            "two" => json!(["Garcia, Ana"]),
            "secret" => json!(["Ana García", "Private Author"]),
            _ => json!([]),
        };
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'journalArticle',?3,?4,'[]')",
            params![paper, title, authors.to_string(), json!({"abstractNote":abstract_text}).to_string()],
        ).unwrap();
        db.execute(
            "INSERT INTO memberships VALUES (?1,?2,0)",
            [collection, paper],
        )
        .unwrap();
        let digest = format!("{n:064x}");
        db.execute(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?1,?1,'fixture.pdf',?2)",
            params![paper, digest],
        ).unwrap();
        library
            .index_pdf(&digest, &["Cover".into(), page.into()], false)
            .unwrap();
    }

    library.set_agent_access(true, &["shared".into()]).unwrap();
    let agent = AgentLibrary::new(directory.path());
    let groups =
        serde_json::to_value(agent.list_research_groups("topic", None, None, 25).unwrap()).unwrap();
    assert_eq!(groups["groups"].as_array().unwrap().len(), 2);
    assert_eq!(groups["groups"][0]["key"], "retinal calibration");
    assert_eq!(groups["groups"][1]["key"], "stereo triangulation");
    let alternative = serde_json::to_value(
        agent
            .list_research_groups("topic", Some("adaptive photometry"), None, 25)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(alternative["groups"][0]["paper_count"], 2);

    let queries = [
        "optical protocol",
        "dose variance",
        "repeatability",
        "absent",
    ]
    .map(|query| EvidenceQuery {
        query,
        alternatives: &[],
        match_mode: None,
    });
    let group = ResearchGroupRef {
        kind: "topic",
        key: "adaptive photometry",
    };
    let neighborhood = PaperNeighborhood {
        paper_id: "one",
        connection: Some("topic"),
        limit: None,
    };
    let read = || {
        agent.collect_evidence(
            &queries,
            PassageFilter {
                group: Some(&group),
                neighborhood: Some(&neighborhood),
                ..PassageFilter::default()
            },
            3,
        )
    };
    let response = serde_json::to_value(read().unwrap()).unwrap();
    assert_eq!(response["shared_pdfs"], 2);
    assert_eq!(response["indexed_pdfs"], 2);
    assert_eq!(response["results"][0]["query"], "optical protocol");
    assert_eq!(
        response["results"][0]["passages"][0]["source_url"],
        "prometheia://open?attachment=one&page=2"
    );
    assert_eq!(response["results"][1]["passages"][0]["paper"]["id"], "two");
    assert_eq!(response["results"][2]["returned_papers"], 2);
    assert_eq!(response["results"][3]["passages"], json!([]));
    let bibliography = response["bibliography"].as_array().unwrap();
    assert_eq!(bibliography.len(), 2);
    assert_eq!(bibliography[0]["csl_json"]["id"], "one");
    assert_eq!(bibliography[1]["csl_json"]["id"], "two");
    let sources = response["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0]["paper_id"], "one");
    assert_eq!(sources[0]["attachment_id"], "one");
    assert_eq!(sources[0]["page"], 2);
    assert_eq!(sources[0]["query_indices"], json!([0, 2]));
    assert_eq!(sources[1]["query_indices"], json!([1, 2]));
    let groups = response["related_groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2, "topic labels with identical membership collapse");
    assert_eq!(groups[0]["key"], "retinal calibration");
    assert_eq!(groups[1]["kind"], "author");
    for cluster in groups {
        assert_eq!(cluster["evidence_paper_ids"], json!(["one", "two"]));
        let group = ResearchGroupRef {
            kind: cluster["kind"].as_str().unwrap(),
            key: cluster["key"].as_str().unwrap(),
        };
        let follow_up = agent
            .search_library_passages("repeatability", None, None, Some(group), 6)
            .unwrap();
        assert_eq!(serde_json::to_value(follow_up).unwrap()["returned_papers"], 2);
    }
    assert!(!response.to_string().contains("secret"));
    assert!(!response.to_string().contains("Private Author"));

    library.set_agent_access(true, &["private".into()]).unwrap();
    assert!(read().is_err());
}
