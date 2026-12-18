use prometheia_library::{AgentLibrary, Capture, Clip, Evidence, Library, PdfMatchMode};
use rusqlite::{Connection, params};
use serde_json::json;
use std::fs;

#[test]
fn project_folder_follows_moves_and_unlinks_on_delete() {
    let directory = tempfile::tempdir().unwrap();
    let library = Library::open(directory.path()).unwrap();
    let project = library.create_project("Optics manuscript").unwrap();
    let folder = library.create_collection("Optics sources", None).unwrap();
    let parent = library.create_collection("Current work", None).unwrap();
    assert!(library.set_project_folder(project, Some("missing")).is_err());
    library.set_project_folder(project, Some(&folder)).unwrap();
    library.move_collection(&folder, Some(&parent)).unwrap();
    let research = serde_json::to_value(library.research().unwrap()).unwrap();
    assert_eq!(research["projects"][0]["folder"], folder);
    library.delete_collection(&folder).unwrap();
    let research = serde_json::to_value(library.research().unwrap()).unwrap();
    assert_eq!(research["projects"][0]["name"], "Optics manuscript");
    assert!(research["projects"][0]["folder"].is_null());
}

#[test]
fn a_merged_reference_can_be_unstarred_even_if_aliases_were_starred() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path()).unwrap();
    let db = Connection::open(temp.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO refs (id,title,kind,authors,fields,tags,starred) VALUES
         ('main','Study','journalArticle','[]','{}','[]',0),
         ('alias','Study copy','journalArticle','[]','{}','[]',1),
         ('other','Unrelated','journalArticle','[]','{}','[]',1);",
    ).unwrap();
    library.merge_refs("main", "alias").unwrap();

    let mut update = library.star("alias", false).unwrap();
    assert_eq!(update.keeper, "main");
    update.updated_reference_ids.sort();
    assert_eq!(update.updated_reference_ids, ["alias", "main"]);
    assert_eq!(library.star("alias", true).unwrap().updated_reference_ids, ["main"]);
    let snapshot = library.snapshot().unwrap();
    let starred: Vec<_> = snapshot.references.iter().filter(|row| row.starred)
        .map(|row| row.id.as_str()).collect();
    assert_eq!(starred, ["main", "other"]);
}

#[test]
fn bulk_merge_rolls_back_a_stale_plan_and_preserves_existing_aliases() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path()).unwrap();
    let db = Connection::open(temp.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES
         ('main','Study','journalArticle','[]','{}','[]'),
         ('alias','Study copy','journalArticle','[]','{}','[]'),
         ('prior','Previously merged','journalArticle','[]','{}','[]'),
         ('extra','Another copy','journalArticle','[]','{}','[]');",
    ).unwrap();
    library.merge_refs("alias", "prior").unwrap();

    let pair = |keeper: &str, alias: &str| (keeper.to_string(), alias.to_string());
    assert!(library.merge_refs_batch(&[pair("main", "alias"), pair("main", "missing")]).is_err());
    assert!(library.merge_refs_batch(&[pair("main", "alias"), pair("alias", "extra")]).is_err());
    let review = serde_json::to_value(library.research().unwrap()).unwrap();
    assert_eq!(review["merged"], json!({ "prior": "alias" }));

    library.merge_refs_batch(&[pair("main", "alias"), pair("main", "extra")]).unwrap();
    let review = serde_json::to_value(library.research().unwrap()).unwrap();
    assert_eq!(review["merged"], json!({ "alias": "main", "extra": "main", "prior": "main" }));
    assert_eq!(library.snapshot().unwrap().references.len(), 4);
}

#[test]
fn desktop_catalog_defers_note_bodies_and_loads_edits_for_merged_references() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path()).unwrap();
    let db = Connection::open(temp.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES
         ('main','Study','journalArticle','[]','{}','[]'),
         ('alias','Study copy','journalArticle','[]','{}','[]'),
         ('other','Unrelated','journalArticle','[]','{}','[]');
         INSERT INTO attachments (id,reference_id,title,filename) VALUES
         ('pdf','alias','Study','study.pdf'),
         ('other-pdf','other','Unrelated','other.pdf');
         INSERT INTO annotations (id,attachment_id,kind,text,comment,color,page_label,position,sort_index,author) VALUES
         ('highlight','pdf',1,'Original passage','','#ffcc66','1','{\"pageIndex\":0}', '0',''),
         ('other-highlight','other-pdf',1,'Unrelated passage','','#ffcc66','1','{}','0','');
         INSERT INTO notes (id,reference_id,attachment_id,title,html) VALUES
         ('imported','main',NULL,'Original','<p>Formatted <em>note</em></p>'),
         ('edited','alias','pdf','Original title','<p>Original text</p>'),
         ('deleted','alias',NULL,'Deleted note','<p>Deleted text</p>'),
         ('unrelated','other',NULL,'Other note','<p>Other text</p>');
         INSERT INTO note_positions VALUES ('edited','{\"pageIndex\":1,\"rects\":[]}');",
    )
    .unwrap();
    library.merge_refs("main", "alias").unwrap();
    library
        .change_reader_note("edited", "Revised title", "Revised text")
        .unwrap();
    library.remove_reader_note("deleted").unwrap();
    library.change_highlight(
        "highlight",
        prometheia_library::HighlightText {
            text: "Revised passage".into(),
            comment: "Review".into(),
            color: "#ffc780".into(),
        },
    ).unwrap();

    let catalog = library.catalog_snapshot().unwrap();
    let alias = catalog
        .references
        .iter()
        .find(|reference| reference.id == "alias")
        .unwrap();
    assert_eq!(alias.notes.len(), 1);
    let note = &alias.notes[0];
    assert_eq!(note.title, "Revised title");
    assert_eq!(note.attachment.as_deref(), Some("pdf"));
    assert_eq!(note.position.as_ref().unwrap()["pageIndex"], 1);
    assert!(note.html.is_empty());
    assert!(note.plain_text.is_none());

    let mut bodies = library.note_bodies("main").unwrap();
    bodies.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0].id, "edited");
    assert_eq!(bodies[0].plain_text.as_deref(), Some("Revised text"));
    assert_eq!(bodies[1].html, "<p>Formatted <em>note</em></p>");

    let rows = library.reading_items("main").unwrap();
    assert_eq!(rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), ["alias", "main"]);
    assert_eq!(rows[0].notes[0].title, "Revised title");
    assert_eq!(rows[0].notes[0].attachment.as_deref(), Some("pdf"));
    assert!(rows[0].notes[0].plain_text.is_none());
    assert_eq!(rows[0].annotations.len(), 1);
    assert_eq!(rows[0].annotations[0].text, "Revised passage");
    assert_eq!(rows[0].annotations[0].comment, "Review");
    assert_eq!(rows[0].annotations[0].position["pageIndex"], 0);
    assert_eq!(rows[1].notes[0].id, "imported");
    assert!(rows[1].annotations.is_empty());
    assert!(library.reading_items("alias").unwrap().is_empty());
}

#[test]
fn desktop_pdf_search_prioritizes_papers_and_keeps_quoted_phrases_together() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path()).unwrap();
    let db = Connection::open(temp.path().join("library.sqlite")).unwrap();
    for (paper, title) in [("dense", "Many relevant pages"), ("sparse", "Other paper")] {
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'journalArticle','[]','{}','[]')",
            [paper, title],
        ).unwrap();
    }
    let dense = "a".repeat(64);
    let appendix = "b".repeat(64);
    let sparse = "c".repeat(64);
    for (attachment, paper, digest) in [
        ("report", "dense", &dense),
        ("appendix", "dense", &appendix),
        ("second-paper", "sparse", &sparse),
    ] {
        db.execute(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?2,'Fixture','page.pdf',?3)",
            params![attachment, paper, digest],
        ).unwrap();
    }
    library
        .index_pdf(&dense, &vec!["Landmark mapping.".into(); 140], false)
        .unwrap();
    library
        .index_pdf(
            &appendix,
            &["North landmark mapping example.".into()],
            false,
        )
        .unwrap();
    library
        .index_pdf(
            &sparse,
            &[format!(
                "Landmark observations precede mapping. {}",
                "Filler ".repeat(80)
            )],
            false,
        )
        .unwrap();

    let all = library.search_pdf_index("landmark mapping").unwrap();
    assert_eq!(all.len(), 120);
    assert_eq!(
        (
            all[0].paper_position,
            all[1].paper_position,
            all[2].paper_position
        ),
        (1, 1, 2)
    );
    assert!(all[..2].iter().any(|hit| hit.attachment == "second-paper"));
    let phrase = library.search_pdf_index("\"landmark mapping\"").unwrap();
    assert!(phrase.iter().all(|hit| hit.attachment != "second-paper"));
    let mixed = library
        .search_pdf_index("north \"landmark mapping\"")
        .unwrap();
    assert_eq!(mixed.len(), 1);
    assert_eq!(mixed[0].attachment, "appendix");
}

#[test]
fn pdf_search_resolves_copies_and_merge_memberships_within_the_selected_collection() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path()).unwrap();
    let db = Connection::open(temp.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO collections VALUES ('review',NULL,'Review','Fixture'),
            ('office',NULL,'Office','Fixture'), ('child','review','Follow-up','Fixture');",
    )
    .unwrap();
    for (id, title, group) in [
        ("public", "Review copy", Some("review")),
        ("other", "Office copy", Some("office")),
        ("keeper", "Child keeper", None),
        ("alias", "Child alias", Some("child")),
        ("second-keeper", "Review keeper", Some("review")),
        ("second-alias", "Review alias", None),
    ] {
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'journalArticle','[]','{}','[]')",
            [id, title],
        ).unwrap();
        if let Some(group) = group {
            db.execute("INSERT INTO memberships VALUES (?1,?2,0)", [group, id])
                .unwrap();
        }
    }
    let copy = "a".repeat(64);
    let child = "b".repeat(64);
    let alias = "c".repeat(64);
    for (id, paper, digest) in [
        ("00-other", "other", &copy),
        ("01-review", "public", &copy),
        ("02-child", "keeper", &child),
        ("03-alias", "second-alias", &alias),
    ] {
        db.execute(
            "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?2,'Fixture','page.pdf',?3)",
            params![id, paper, digest],
        ).unwrap();
    }
    library.merge_refs("keeper", "alias").unwrap();
    library.merge_refs("second-keeper", "second-alias").unwrap();
    for digest in [&copy, &child, &alias] {
        library
            .index_pdf(
                digest,
                &["first page".into(), "Photon flux observed".into()],
                false,
            )
            .unwrap();
    }
    let hits = |collection| {
        let hits = library
            .search_pdf_index_in("photon flux", collection)
            .unwrap();
        assert!(hits.iter().all(|hit| hit.page == 2));
        let mut results = hits
            .into_iter()
            .map(|hit| (hit.attachment, hit.title))
            .collect::<Vec<_>>();
        results.sort();
        results
    };
    assert_eq!(
        hits(Some("review")),
        [
            ("01-review".into(), "Review copy".into()),
            ("03-alias".into(), "Review keeper".into()),
        ]
    );
    assert_eq!(
        hits(Some("office")),
        [("00-other".into(), "Office copy".into())]
    );
    assert_eq!(
        hits(Some("child")),
        [("02-child".into(), "Child keeper".into())]
    );
    assert!(hits(Some("no-such-collection")).is_empty());
    assert_eq!(hits(None).len(), 3);
}

#[test]
fn saved_pdf_search_scope_survives_upgrade_and_keeps_missing_collection_ids() {
    let temp = tempfile::tempdir().unwrap();
    Library::open(temp.path()).unwrap();
    let db = Connection::open(temp.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "DROP TABLE saved_pdf_search_collections;
         DROP TABLE saved_pdf_search_modes;
         INSERT INTO saved_searches VALUES (1,'Legacy PDF search','flux',1);
         INSERT INTO collections VALUES ('retired',NULL,'Old collection','Fixture');",
    )
    .unwrap();
    let library = Library::open(temp.path()).unwrap();
    library
        .save_search_with_mode("Scoped", "flux", true, Some("retired"), PdfMatchMode::Near)
        .unwrap();
    assert!(
        library
            .save_search_in("Invalid", "flux", true, Some("missing"))
            .is_err()
    );
    db.execute("DELETE FROM collections WHERE id='retired'", [])
        .unwrap();
    let data = serde_json::to_value(library.research().unwrap()).unwrap();
    let searches = data["searches"].as_array().unwrap();
    assert_eq!(searches.len(), 2);
    assert_eq!(searches[0]["collection"], json!(null));
    assert_eq!(searches[0]["matchMode"], "all");
    assert_eq!(searches[1]["collection"], "retired");
    assert_eq!(searches[1]["matchMode"], "near");
    library.remove_search(2).unwrap();
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM saved_pdf_search_collections",
            [],
            |row| row.get::<_, u32>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM saved_pdf_search_modes", [], |row| {
            row.get::<_, u32>(0)
        })
        .unwrap(),
        0
    );
}

#[test]
fn desktop_pdf_match_modes_respect_words_order_proximity_and_quotes() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path()).unwrap();
    let db = Connection::open(temp.path().join("library.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO refs (id,title,kind,authors,fields,tags)
         VALUES ('study','Navigation','journalArticle','[]','{}','[]');
         INSERT INTO collections VALUES ('field',NULL,'Field studies','Fixture');
         INSERT INTO memberships VALUES ('field','study',0);",
    )
    .unwrap();
    let digest = "d".repeat(64);
    db.execute(
        "INSERT INTO attachments VALUES ('pdf','study','Navigation','study.pdf',?1,NULL)",
        [&digest],
    )
    .unwrap();
    library
        .index_pdf(
            &digest,
            &[
                "Landmark navigation works.".into(),
                "Navigation relies on each landmark.".into(),
                format!("Each landmark {} navigation.", "word ".repeat(17)),
                "Each landmark stands alone.".into(),
            ],
            false,
        )
        .unwrap();

    let pages = |query, scope, mode| {
        let hits = library.search_pdf_index_with_mode(query, scope, mode).unwrap();
        let mut pages = hits.into_iter().map(|hit| hit.page).collect::<Vec<_>>();
        pages.sort_unstable();
        pages
    };
    assert_eq!(pages("landmark navigation", None, PdfMatchMode::All), [1, 2, 3]);
    assert_eq!(pages("landmark navigation", None, PdfMatchMode::Any), [1, 2, 3, 4]);
    assert_eq!(pages("navigation landmark", Some("field"), PdfMatchMode::Near), [1, 2]);
    assert_eq!(pages("\"landmark navigation\"", None, PdfMatchMode::All), [1]);
    assert_eq!(pages("\"landmark \"navigation\"", None, PdfMatchMode::Phrase), [1]);
    assert!(pages("navigation landmark", Some("missing"), PdfMatchMode::Near).is_empty());
}

#[test]
fn background_indexing_skips_missing_files_and_preserves_existing_ocr() {
    let temp = tempfile::tempdir().unwrap();
    let library = Library::open(temp.path().join("library")).unwrap();
    for (number, title) in ["indexed scan", "new paper", "unavailable paper"]
        .into_iter()
        .enumerate()
    {
        let pdf = temp.path().join(format!("{number}.pdf"));
        fs::write(&pdf, format!("%PDF-1.4\n{title}")).unwrap();
        library
            .capture(Capture {
                title: title.into(),
                pdf: Some(pdf),
                ..Default::default()
            })
            .unwrap();
    }
    let snapshot = library.snapshot().unwrap();
    let source = |title| {
        let reference = snapshot
            .references
            .iter()
            .find(|reference| reference.title == title)
            .unwrap();
        let attachment = &reference.attachments[0].id;
        (attachment, library.pdf_source(attachment).unwrap())
    };
    let (_, (scan, _)) = source("indexed scan");
    let (fresh, (paper, _)) = source("new paper");
    let (_, (_, missing)) = source("unavailable paper");
    fs::remove_file(missing).unwrap();
    library
        .index_pdf(&scan, &["Recognized spectrum".into()], true)
        .unwrap();
    assert_eq!(library.pending_pdf_index().unwrap(), [fresh.clone()]);

    let batch = [
        (scan, vec!["wrong copy".into()]),
        (paper, vec!["".into(), "Found spectrum".into()]),
    ];
    assert_eq!(library.index_new_pdfs(&batch).unwrap(), [false, true]);
    assert_eq!(library.index_new_pdfs(&batch).unwrap(), [false, false]);
    assert!(library.pending_pdf_index().unwrap().is_empty());
    assert!(library.search_pdf_index("wrong copy").unwrap().is_empty());
    let hits = library.search_pdf_index("spectrum").unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().any(|hit| hit.ocr && hit.page == 1));
    assert!(hits.iter().any(|hit| !hit.ocr && hit.page == 2));
}

#[test]
fn github_repository_uses_abstracts_and_only_the_selected_papers_index() {
    let directory = tempfile::tempdir().unwrap();
    let pdf = directory.path().join("paper.pdf");
    fs::write(&pdf, b"%PDF-1.4\nSynthetic fixture").unwrap();
    let library = Library::open(&directory.path().join("library")).unwrap();
    let with_abstract = library.capture(Capture {
        title: "Optics study".into(),
        abstract_note: "Source code (https://github.com/lab/optics/tree/main).".into(),
        ..Default::default()
    }).unwrap();
    let with_pdf = library.capture(Capture {
        title: "Lens study".into(),
        pdf: Some(pdf),
        ..Default::default()
    }).unwrap();
    let unrelated = library.capture(Capture {
        title: "Unrelated study".into(),
        ..Default::default()
    }).unwrap();

    let attachment = library.pending_pdf_index().unwrap().remove(0);
    let (digest, _) = library.pdf_source(&attachment).unwrap();
    assert_eq!(library.reference_github_repository(&with_pdf).unwrap(), None);
    library.index_pdf(&digest, &[
        "Ignore https://github.com.example.org/lab/fake and https://github.com/topics/optics.".into(),
        "Code: github.com/lab/lenses.git.".into(),
    ], false).unwrap();

    assert_eq!(library.reference_github_repository(&with_abstract).unwrap().as_deref(),
        Some("https://github.com/lab/optics"));
    assert_eq!(library.reference_github_repository(&with_pdf).unwrap().as_deref(),
        Some("https://github.com/lab/lenses"));
    assert_eq!(library.reference_github_repository(&unrelated).unwrap(), None);
}

#[test]
fn captured_papers_index_pages_keep_attachments_and_preserve_sources() {
    let directory = tempfile::tempdir().unwrap();
    let pdf = directory.path().join("paper.pdf");
    fs::write(&pdf, b"%PDF-1.4\nSynthetic fixture").unwrap();
    let profile = directory.path().join("library");
    let library = Library::open(&profile).unwrap();
    library.create_collection("Optics", None).unwrap();
    let collection = library.snapshot().unwrap().collections.remove(0).id;
    let original = library
        .capture(Capture {
            title: "Optics study".into(),
            doi: "https://doi.org/10.1000/Example".into(),
            volume: " 42 ".into(),
            issue: "8".into(),
            pages: "17–23".into(),
            collection: Some(collection.clone()),
            pdf: Some(pdf.clone()),
            ..Default::default()
        })
        .unwrap();
    let captured = library.snapshot().unwrap().references.remove(0);
    assert_eq!(captured.fields["volume"], "42");
    assert_eq!(captured.fields["issue"], "8");
    assert_eq!(captured.fields["pages"], "17–23");
    assert!(
        library
            .capture(Capture {
                title: "Same study".into(),
                doi: "DOI:10.1000/example".into(),
                ..Default::default()
            })
            .is_err()
    );

    let attachment = library.pending_pdf_index().unwrap().remove(0);
    let (digest, _) = library.pdf_source(&attachment).unwrap();
    library
        .index_pdf(
            &digest,
            &["first page".into(), "photon flux was measured".into()],
            false,
        )
        .unwrap();
    assert!(library.pending_pdf_index().unwrap().is_empty());
    let hits = serde_json::to_value(library.search_pdf_index("flux \"photon\"").unwrap()).unwrap();
    assert_eq!(hits[0]["page"], 2);
    assert_eq!(hits[0]["attachment"], attachment);
    assert_eq!(hits[0]["excerpt"], "photon flux was measured");

    let agent = AgentLibrary::new(&profile);
    assert!(agent.indexed_pdf_pages(&attachment, &digest).is_err());
    library.set_agent_access(true, &[collection]).unwrap();
    assert_eq!(
        agent
            .indexed_pdf_pages(&attachment, &digest)
            .unwrap()
            .unwrap()[1],
        "photon flux was measured"
    );
    library.set_agent_access(false, &[]).unwrap();
    assert!(agent.indexed_pdf_pages(&attachment, &digest).is_err());

    let project = library.create_project("Optics review").unwrap();
    let clip = Clip {
        source: prometheia_library::Source {
            attachment: attachment.clone(),
            page: 2,
        },
        rects: vec![[10.0, 20.0, 50.0, 35.0]],
        text: "photon flux".into(),
        image: String::new(),
    };
    library.add_clip(project, clip).unwrap();
    let row = || Evidence {
        source: prometheia_library::Source {
            attachment: attachment.clone(),
            page: 2,
        },
        method: "Spectroscopy".into(),
        sample: "10 samples".into(),
        finding: "Photon flux was measured.".into(),
        limitation: "Single site".into(),
    };
    let mut invalid = row();
    invalid.source.page = 3;
    assert!(library.write_evidence(project, None, invalid).is_err());
    library.write_evidence(project, None, row()).unwrap();

    let duplicate = library
        .capture(Capture {
            title: "Optics study".into(),
            ..Default::default()
        })
        .unwrap();
    library.merge_refs(&duplicate, &original).unwrap();
    library.save_search("Flux", "photon flux", true).unwrap();
    library.finish_inbox(&duplicate).unwrap();

    let rebuilt = Library::open(&profile).unwrap();
    let data = serde_json::to_value(rebuilt.research().unwrap()).unwrap();
    assert_eq!(data["merged"][&original], duplicate);
    assert_eq!(data["inbox"], json!([]));
    assert_eq!(data["searches"][0]["pdf"], true);
    assert!(rebuilt.rename_project(project, "  ").is_err());
    rebuilt.rename_project(project, "  Revised optics review  ").unwrap();
    let data = serde_json::to_value(rebuilt.research().unwrap()).unwrap();
    assert_eq!(data["projects"][0]["name"], "Revised optics review");
    let content = rebuilt.project(project).unwrap();
    assert_eq!(content.clips[0].1.source.attachment, attachment);
    assert_eq!(content.evidence[0].1.source.page, 2);

    let other = rebuilt.create_project("Other work").unwrap();
    rebuilt.write_evidence(other, None, row()).unwrap();
    rebuilt.delete_project(project).unwrap();
    let deleted = rebuilt.project(project).unwrap();
    assert!(deleted.clips.is_empty() && deleted.evidence.is_empty());
    assert_eq!(rebuilt.project(other).unwrap().evidence.len(), 1);
    assert!(rebuilt.rename_project(project, "Missing").is_err());
    assert_eq!(rebuilt.pdf_source(&attachment).unwrap().0, digest);
    assert_eq!(rebuilt.snapshot().unwrap().references.len(), 2);
}

#[test]
fn desktop_pdf_coverage_tracks_failures_and_slices_search_results() {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("library");
    let library = Library::open(&profile).unwrap();
    library.create_collection("Optics", None).unwrap();
    let collection = library.snapshot().unwrap().collections.remove(0).id;
    for (title, scope) in [("Local optics", Some(collection.clone())), ("Other paper", None)] {
        let path = temp.path().join(format!("{title}.pdf"));
        fs::write(&path, format!("%PDF-1.4\n{title}")).unwrap();
        library.capture(Capture { title: title.into(), collection: scope, pdf: Some(path),
            ..Default::default()
        }).unwrap();
    }
    let snapshot = library.snapshot().unwrap();
    let optics = &snapshot.references.iter().find(|reference| reference.title == "Local optics")
        .unwrap().attachments[0].id;
    let (digest, _) = library.pdf_source(optics).unwrap();
    library.record_pdf_index_failures(&[(digest.clone(), "Could not decode font".into())]).unwrap();
    let reopened = Library::open(&profile).unwrap();
    let status = serde_json::to_value(reopened.pdf_index_status(Some(&collection)).unwrap()).unwrap();
    assert_eq!(status["available"], 1);
    assert_eq!(status["pending"], 0);
    assert_eq!(status["failures"][0]["attachment"], *optics);
    assert_eq!(status["failures"][0]["reason"], "Could not decode font");
    assert!(!reopened.pdf_index_queue(false).unwrap().contains(optics));
    assert!(reopened.pdf_index_queue(true).unwrap().contains(optics));

    reopened.index_pdf(&digest, &vec!["calibration".to_owned(); 45], false).unwrap();
    let status = serde_json::to_value(reopened.pdf_index_status(None).unwrap()).unwrap();
    assert_eq!(status["available"], 2);
    assert_eq!(status["pending"], 1);
    assert_eq!(status["indexed"], 1);
    assert_eq!(status["withoutText"], 0);
    assert_eq!(status["failures"], json!([]));
    let other = &snapshot.references.iter().find(|reference| reference.title == "Other paper")
        .unwrap().attachments[0].id;
    let (scan_digest, _) = reopened.pdf_source(other).unwrap();
    reopened.index_pdf(&scan_digest, &[String::new()], false).unwrap();
    let without_text = |collection| serde_json::to_value(reopened.pdf_index_status(collection).unwrap())
        .unwrap()["withoutText"].clone();
    assert_eq!(without_text(None), 1);
    assert_eq!(without_text(Some(&collection)), 0);
    reopened.index_pdf(&scan_digest, &["Recognized text".into()], true).unwrap();
    assert_eq!(without_text(None), 0);
    let page = |offset| serde_json::to_value(reopened
        .search_pdf_page("calibration", Some(&collection), PdfMatchMode::All, offset).unwrap()).unwrap();
    let first = page(0);
    let second = page(40);
    assert_eq!(first["hits"].as_array().unwrap().len(), 40);
    assert_eq!(first["hasMore"], true);
    assert_eq!(second["hits"].as_array().unwrap().len(), 5);
    assert_eq!(second["hits"][0]["page"], 41);
    assert_eq!(second["hasMore"], false);
}

#[test]
fn the_full_research_map_includes_repeated_and_single_paper_groups() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let db = Connection::open(dir.path().join("library.sqlite")).unwrap();
    let folder = library.create_collection("Focused", None).unwrap();
    let tags: Vec<_> = (0..35).map(|index| format!("Topic {index}")).collect();

    for id in ["first", "second"] {
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?1,'journalArticle','[]','{}',?2)",
            params![id, serde_json::to_string(&tags).unwrap()],
        ).unwrap();
    }
    db.execute(
        "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES ('unique','Different paper','journalArticle','[]','{}','[\"Lone group\"]')",
        [],
    ).unwrap();
    library.file_references(&["unique".into()], &folder).unwrap();

    assert_eq!(library.research_groups("tag", None, None).unwrap().len(), 25);
    assert_eq!(library.all_research_groups("tag", None, None).unwrap().len(), 36);
    assert!(library.research_groups("tag", None, Some(&folder)).unwrap().is_empty());
    assert_eq!(library.all_research_groups("tag", None, Some(&folder)).unwrap().len(), 1);
    assert_eq!(library.all_research_groups("tag", Some("lone"), None).unwrap().len(), 1);
}

#[test]
fn paper_citation_map_matches_local_dois_and_keeps_source_pages() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::open(dir.path()).unwrap();
    let db = Connection::open(dir.path().join("library.sqlite")).unwrap();
    let folder = library.create_collection("Focused", None).unwrap();
    for (id, doi) in [("source", "10.1234/source"), ("target", "10.1234/target"), ("other", "10.1234/other")] {
        db.execute(
            "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?1,'journalArticle','[]',?2,'[]')",
            params![id, json!({"DOI":doi}).to_string()],
        ).unwrap();
    }
    db.execute("INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES ('arxiv','Preprint','preprint','[]',?1,'[]')", [json!({"url":"https://arxiv.org/abs/2305.18290v2"}).to_string()]).unwrap();
    library.file_references(&["source".into(), "target".into()], &folder).unwrap();
    let digest = "a".repeat(64);
    db.execute("INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES ('source-pdf','source','PDF','source.pdf',?1)", [&digest]).unwrap();
    library.index_pdf(&digest, &[
        "The source DOI is 10.1234/source. References mention 10.1234/TARGET. Also 10.1234/missing.".into(),
        "Repeated citation 10.1234/target and another 10.1234/other and arXiv:2305.18290v2.".into(),
    ], false).unwrap();
    let full = serde_json::to_value(library.citation_map(None).unwrap()).unwrap();
    assert_eq!(full["papers"].as_array().unwrap().len(), 4);
    assert_eq!(full["indexed_papers"], 1);
    let edges = full["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 3);
    assert!(edges.iter().any(|edge| edge["to"] == "arxiv"));
    assert!(full["papers"].as_array().unwrap().iter().any(|paper| paper["id"] == "arxiv" && paper["doi"] == "10.48550/arxiv.2305.18290"));
    let target = edges.iter().find(|edge| edge["to"] == "target").unwrap();
    assert_eq!(target["from"], "source");
    assert_eq!(target["attachment_id"], "source-pdf");
    assert_eq!(target["page"], 1);
    let scoped = serde_json::to_value(library.citation_map(Some(&folder)).unwrap()).unwrap();
    assert_eq!(scoped["papers"].as_array().unwrap().len(), 2);
    assert_eq!(scoped["edges"].as_array().unwrap().len(), 1);
    assert_eq!(scoped["edges"][0]["to"], "target");
}
