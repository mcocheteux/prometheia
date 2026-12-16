use prometheia_library::{
    AgentLibrary, CrossrefNotice, CrossrefNoticeKind, CrossrefUpdate, DataCiteUpdate, Library,
    ReferenceEdit,
};
use rusqlite::{Connection, params};
use serde_json::json;
use tempfile::tempdir;

#[test]
fn upgraded_citation_cache_preserves_crossref_counts_and_adds_datacite_counts() {
    let directory = tempdir().unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE crossref_metrics (doi TEXT PRIMARY KEY, citation_count INTEGER,
            reference_count INTEGER, checked_at INTEGER NOT NULL);
         INSERT INTO crossref_metrics VALUES ('10.1234/old',7,18,1760000000);",
    )
    .unwrap();
    drop(db);

    let library = Library::open(directory.path()).unwrap();
    library
        .save_datacite_updates(&[DataCiteUpdate {
            doi: "10.48550/arXiv.1234.56789".into(),
            citation_count: Some(0),
            reference_count: None,
        }])
        .unwrap();

    let existing = library.citation_metrics("10.1234/old").unwrap().unwrap();
    assert_eq!(existing.source, "Crossref");
    assert_eq!(existing.citation_count, Some(7));
    assert_eq!(existing.checked_at, 1760000000);
    let preprint = library.citation_metrics("10.48550/arxiv.1234.56789").unwrap().unwrap();
    assert_eq!(preprint.source, "DataCite");
    assert_eq!(preprint.citation_count, Some(0));
    assert_eq!(preprint.reference_count, None);
    assert!(preprint.notices.is_empty());
}

#[test]
fn openalex_replaces_registry_zeros_and_preserves_publication_notices() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let doi = "10.1234/study";
    let update = |citation_count| CrossrefUpdate {
        doi: doi.into(),
        citation_count: Some(citation_count),
        reference_count: Some(12),
        notices: vec![CrossrefNotice {
            kind: CrossrefNoticeKind::Correction,
            doi: None,
            date: None,
            source: None,
        }],
    };
    library.save_crossref_updates(&[update(0)]).unwrap();
    library.save_openalex_counts(&[(doi.into(), 27)]).unwrap();
    let broadened = library.citation_metrics(doi).unwrap().unwrap();
    assert_eq!(
        (broadened.source.as_str(), broadened.citation_count),
        ("OpenAlex", Some(27))
    );
    assert_eq!(broadened.notices[0].kind, CrossrefNoticeKind::Correction);

    library.save_crossref_updates(&[update(4)]).unwrap();
    let registry = library.citation_metrics(doi).unwrap().unwrap();
    assert_eq!(
        (registry.source.as_str(), registry.citation_count),
        ("Crossref", Some(4))
    );
    assert_eq!(registry.reference_count, Some(12));
}

#[test]
fn citation_records_use_structured_metadata_and_respect_live_collection_grants() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO collections VALUES ('shared',NULL,'Reading group','Fixture');
         INSERT INTO collections VALUES ('private',NULL,'Private','Fixture');",
    )
    .unwrap();

    let data = [
        (
            "chapter",
            "bookSection",
            "Navigation in unfamiliar places",
            "shared",
            json!({"date":"2006-11-03 November 3rd, 2006","bookTitle":"Research in Practice",
                   "publisher":"Study Press","place":"Paris","pages":"25-40","ISBN":"9781234567897",
                   "DOI":"https://doi.org/10.2500/Navigation","URL":"https://example.org/navigation",
                   "extra":"Internal working text"}),
        ),
        (
            "article",
            "journalArticle",
            "Notes on measurement",
            "shared",
            json!({"date":"0000-00-00 In press","url":"file:///tmp/private.pdf","ISSN":"1234-5678"}),
        ),
        (
            "hidden",
            "journalArticle",
            "Other title",
            "private",
            json!({"DOI":"10.2500/private"}),
        ),
    ];
    for (id, kind, title, scope, fields) in data {
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,?3,?4,?5,'[]')",
            params![
                id,
                title,
                kind,
                json!(["Ravi Rao", "Chen, Mei"]).to_string(),
                fields.to_string()
            ],
        )
        .unwrap();
        db.execute("INSERT INTO memberships VALUES (?1,?2,0)", [scope, id])
            .unwrap();
    }
    let creators = json!([
        {"given":"Ana","family":"Muñoz","literal":false,"role":"author"},
        {"given":"","family":"Research Institute","literal":true,"role":"author"},
        {"given":"Mei","family":"Chen","literal":false,"role":"editor"},
        {"given":"Ravi","family":"Rao","literal":false,"role":"translator"},
    ]);
    db.execute(
        "INSERT INTO creator_details VALUES ('chapter',?1)",
        [creators.to_string()],
    )
    .unwrap();
    let agent = AgentLibrary::new(directory.path());
    let ids = ["chapter", "hidden", "missing", "article"].map(str::to_string);
    assert!(agent.citation_records(&ids).is_err());
    library.set_agent_access(true, &["shared".into()]).unwrap();
    let records = agent.citation_records(&ids).unwrap();
    assert_eq!(records.len(), 4);
    assert_eq!(records[0]["paper_id"], "chapter");
    assert_eq!(
        records[0]["csl_json"],
        json!({
            "id":"chapter","type":"chapter","title":"Navigation in unfamiliar places",
            "author": [{"given":"Ana","family":"Muñoz"},{"literal":"Research Institute"}],
            "editor":[{"given":"Mei","family":"Chen"}],
            "translator":[{"given":"Ravi","family":"Rao"}],
            "issued":{"date-parts":[[2006,11,3]]},"container-title":"Research in Practice",
            "publisher":"Study Press","publisher-place":"Paris","page":"25-40","ISBN":"9781234567897",
            "DOI":"10.2500/navigation","URL":"https://example.org/navigation",
        })
    );
    assert_eq!(records[1]["paper_id"], "hidden");
    assert_eq!(records[1]["error"], records[2]["error"]);
    assert!(records[1]["error"].is_string());
    assert!(records[1].get("csl_json").is_none());
    assert_eq!(
        records[3]["csl_json"]["issued"],
        json!({"literal":"In press"})
    );
    assert_eq!(
        records[3]["csl_json"]["author"],
        json!([
            {"given":"Ravi","family":"Rao"}, {"given":"Mei","family":"Chen"},
        ])
    );
    assert!(records[3]["csl_json"].get("URL").is_none());

    assert!(agent.citation_records(&[]).is_err());
    assert!(agent.citation_records(&vec!["chapter".into(); 26]).is_err());
    library.set_agent_access(false, &[]).unwrap();
    assert!(agent.citation_records(&ids).is_err());
}

#[test]
fn saving_a_reference_preserves_citation_details_and_reopens_a_doi_match() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    library.create_collection("Review", None).unwrap();
    let collection = library.snapshot().unwrap().collections.remove(0).id;
    let draft = |title: &str, doi: &str, collection: &str| {
        serde_json::from_value(json!({
            "title":title,"kind":"journalArticle","authors":"Lina Van der Meer","tags":"analysis",
            "fields":{"date":"2026-04-15","DOI":doi,"publicationTitle":"Field Methods",
                      "pages":"e123","volume":"16","issue":"4","abstractNote":"Retinal calibration."},
            "creators":[{"given":"Lina","family":"Van der Meer","role":"author","literal":false}],
            "collection":collection
        })).unwrap()
    };
    assert!(
        library
            .save_reference(draft("Unfiled", "10.1234/other", "missing"))
            .is_err()
    );
    let saved = library
        .save_reference(draft("Reviewed title", "10.1234/Sample", &collection))
        .unwrap();
    assert!(!saved.existing);
    let match_ = library
        .save_reference(draft(
            "Different title",
            "https://doi.org/10.1234/sample",
            &collection,
        ))
        .unwrap();
    assert!(match_.existing);
    assert_eq!(match_.id, saved.id);
    let snapshot = library.snapshot().unwrap();
    assert_eq!(snapshot.references.len(), 1);
    let paper = &snapshot.references[0];
    assert_eq!(paper.title, "Reviewed title");
    assert_eq!(paper.fields["abstractNote"], "Retinal calibration.");
    assert_eq!(paper.collections, [collection.clone()]);
    library.set_agent_access(true, &[collection]).unwrap();
    let agent = AgentLibrary::new(directory.path());
    let citations = agent.citation_records(&[saved.id]).unwrap();
    let citation = &citations[0]["csl_json"];
    assert_eq!(citation["type"], "article-journal");
    assert_eq!(citation["page"], "e123");
    assert_eq!(citation["volume"], "16");
    assert_eq!(citation["issue"], "4");
    assert_eq!(citation["author"][0]["family"], "Van der Meer");
}

#[test]
fn doi_enrichment_fills_current_blanks_and_preserves_structured_creators() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let db = Connection::open(directory.path().join("library.sqlite")).unwrap();
    let fields = json!({"DOI":"10.2500/selected","bookTitle":"Local container","volume":"5"});
    let editor = json!({"given":"Mei","family":"Chen","role":"editor","literal":false});
    db.execute(
        "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES
         ('paper','Local title','bookSection','[]',?1,'[\"local\"]')",
        [fields.to_string()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO creator_details VALUES ('paper',?1)",
        [json!([editor]).to_string()],
    )
    .unwrap();
    let edit = |doi: &str| {
        serde_json::from_value(json!({
            "fields":{"language":"fr"},
            "enrichment":{
                "doi":doi,
                "fields":{
                    "publicationTitle":"Suggested container",
                    "volume":"9",
                    "issue":"2",
                    "language":"en",
                    "date":"2020",
                    "url":"https://example.org"
                },
                "authors":[{"given":"Ana","family":"Muñoz","role":"author","literal":false}]
            }
        }))
        .unwrap()
    };
    library
        .edit_reference("paper", edit("10.2500/stale"))
        .unwrap();
    let paper = library.snapshot().unwrap().references.remove(0);
    assert!(!paper.fields.contains_key("issue"));
    assert!(paper.authors.is_empty());
    assert_eq!(paper.fields["language"], "fr");

    let saved = library
        .edit_reference_and_read("paper", edit("https://doi.org/10.2500/SELECTED"))
        .unwrap();
    let paper = library.snapshot().unwrap().references.remove(0);
    assert_eq!(saved.title, paper.title);
    assert_eq!(saved.kind, paper.kind);
    assert_eq!(saved.fields, paper.fields);
    assert_eq!(saved.authors, paper.authors);
    assert_eq!(saved.creators, paper.creators);
    assert_eq!(saved.tags, paper.tags);
    assert_eq!(saved.collections, paper.collections);
    assert_eq!(paper.title, "Local title");
    assert_eq!(paper.kind, "bookSection");
    assert_eq!(paper.tags, ["local"]);
    assert_eq!(paper.authors, ["Ana Muñoz"]);
    assert_eq!(paper.fields["bookTitle"], "Local container");
    assert_eq!(paper.fields["volume"], "5");
    assert_eq!(paper.fields["language"], "fr");
    assert_eq!(paper.fields["issue"], "2");
    assert_eq!(paper.fields["date"], "2020");
    assert!(!paper.fields.contains_key("publicationTitle"));
    assert!(!paper.fields.contains_key("url"));
    let encoded: String = db
        .query_row(
            "SELECT creators FROM creator_details WHERE reference_id='paper'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let creators: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(creators[0], editor);
    assert_eq!(creators[1]["family"], "Muñoz");

    library
        .edit_reference("paper", edit("10.2500/selected"))
        .unwrap();
    let after: String = db
        .query_row(
            "SELECT creators FROM creator_details WHERE reference_id='paper'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(after, encoded);
}

#[test]
fn editing_creator_names_preserves_roles_and_structured_name_boundaries() {
    let directory = tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let collection = library.create_collection("Review", None).unwrap();
    let records = [
        ("Ana Van der Meer; Mei Chen; Ravi Rao", "Anaa Van der Meer; Mei Chen; Ravi Rao"),
        ("Ana Van der Meer", "Anaa Van der Meer"),
    ];
    let agent = AgentLibrary::new(directory.path());
    library.set_agent_access(true, &[collection.clone()]).unwrap();
    for (prior, corrected) in records {
        let reference = library
            .save_reference(
                serde_json::from_value(json!({
                    "title":"A chapter","kind":"bookSection","authors":prior,"tags":"",
                    "fields":{},"collection":collection,
                    "creators":[
                        {"given":"Ana","family":"Van der Meer","role":"author","literal":false},
                        {"given":"Mei","family":"Chen","role":"editor","literal":false},
                        {"given":"Ravi","family":"Rao","role":"translator","literal":false},
                    ]
                }))
                .unwrap(),
            )
            .unwrap();
        let edit = |authors: &str| ReferenceEdit {
            authors: Some(authors.into()),
            ..ReferenceEdit::default()
        };
        library.edit_reference(&reference.id, edit(corrected)).unwrap();
        let citation = agent.citation_records(&[reference.id.clone()]).unwrap();
        let csl = &citation[0]["csl_json"];
        assert_eq!(csl["author"], json!([{"given":"Anaa","family":"Van der Meer"}]));
        assert_eq!(csl["editor"], json!([{"given":"Mei","family":"Chen"}]));
        assert_eq!(csl["translator"], json!([{"given":"Ravi","family":"Rao"}]));

        let with_new_author = format!("Research Institute; {corrected}");
        library.edit_reference(&reference.id, edit(&with_new_author)).unwrap();
        let citation = agent.citation_records(&[reference.id]).unwrap();
        let csl = &citation[0]["csl_json"];
        assert_eq!(csl["author"].as_array().unwrap().len(), 2);
        assert_eq!(csl["author"][1]["family"], "Van der Meer");
        assert_eq!(csl["editor"], json!([{"given":"Mei","family":"Chen"}]));
        assert_eq!(csl["translator"], json!([{"given":"Ravi","family":"Rao"}]));
    }
}
