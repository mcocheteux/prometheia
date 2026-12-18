use prometheia_library::{AgentLibrary, Capture, Library};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use tempfile::tempdir;

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    request: u64,
}

impl Client {
    fn open(path: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_prometheia"))
            .args(["mcp", "--library"])
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            request: 0,
        }
    }

    fn send(&mut self, data: Value) {
        writeln!(self.input, "{data}").unwrap();
        self.input.flush().unwrap();
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.request += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.request,"method":method,"params":params}));
        loop {
            let mut line = String::new();
            assert!(
                self.output.read_line(&mut line).unwrap() > 0,
                "server exited during {method}"
            );
            let reply: Value = serde_json::from_str(&line).unwrap();
            if reply["id"] == json!(self.request) {
                assert!(reply["error"].is_null(), "{method}: {reply}");
                return reply["result"].clone();
            }
        }
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.rpc("tools/call", json!({"name":name,"arguments":arguments}))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn arxiv_download_permission_and_scope_are_rechecked_before_attachment() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("library");
    let pdf = directory.path().join("arxiv-fixture.pdf");
    std::fs::write(&pdf, sample_pdf()).unwrap();
    let library = Library::open(&path).unwrap();
    library.add_reference("Shared missing PDF", "Researcher", "2026").unwrap();
    library.add_reference("Private paper", "Researcher", "2026").unwrap();
    let shared = library.create_collection("Shared", None).unwrap();
    let snapshot = library.snapshot().unwrap();
    let paper = snapshot.references.iter().find(|row| row.title == "Shared missing PDF").unwrap().id.clone();
    let private = snapshot.references.iter().find(|row| row.title == "Private paper").unwrap().id.clone();
    library.file_references(std::slice::from_ref(&paper), &shared).unwrap();
    let agent = AgentLibrary::new(&path);
    library.set_agent_access(true, std::slice::from_ref(&shared)).unwrap();
    assert!(agent.prepare_arxiv_download(&paper).is_err());
    let mut client = Client::open(&path);
    client.rpc("initialize", json!({
        "protocolVersion":"2025-03-26", "capabilities":{}, "clientInfo":{"name":"fixture","version":"1"}
    }));
    client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    assert_eq!(client.tool("download_arxiv_pdfs", json!({"paper_ids":[paper]}))["isError"], true);

    library.configure_agent_download_permissions(true, false, false, true, std::slice::from_ref(&shared)).unwrap();
    assert_eq!(client.tool("list_shared_collections", json!({}))["structuredContent"]["allow_pdf_downloads"], true);
    assert!(agent.prepare_arxiv_download(&private).is_err());
    let source = agent.prepare_arxiv_download(&paper).unwrap();
    let missing = client.tool("download_arxiv_pdfs", json!({"paper_ids":[paper,private]}));
    assert_eq!(missing["structuredContent"]["papers"][0]["status"], "unavailable");
    assert_eq!(missing["structuredContent"]["papers"][1]["error"], "This item was not found in your shared collections.");
    library.set_agent_access(true, std::slice::from_ref(&shared)).unwrap();
    assert!(agent.attach_arxiv_pdf(&source, &pdf).is_err());
    assert!(library.snapshot().unwrap().references.iter().all(|row| row.attachments.is_empty()));
    let restricted = library.create_collection("Other scope", None).unwrap();
    library.configure_agent_download_permissions(true, false, false, true, std::slice::from_ref(&restricted)).unwrap();
    assert!(agent.attach_arxiv_pdf(&source, &pdf).is_err());
    library.configure_agent_download_permissions(true, false, false, true, std::slice::from_ref(&shared)).unwrap();
    let (added, attachment) = agent.attach_arxiv_pdf(&source, &pdf).unwrap();
    assert!(added);
    assert!(Library::latest_agent_pdf_download(&path).unwrap().is_some());
    assert_eq!(agent.attach_arxiv_pdf(&source, &pdf).unwrap(), (false, attachment.clone()));
    let response = client.tool("download_arxiv_pdfs", json!({"paper_ids":[paper,private]}));
    assert_eq!(response["structuredContent"]["papers"][0]["attachment_id"], attachment);
    assert_eq!(response["structuredContent"]["papers"][0]["status"], "already_available");
    assert_eq!(response["structuredContent"]["papers"][1]["status"], "unavailable");
    let page = client.tool("read_pdf_page", json!({"attachment_id": attachment, "page":1}));
    assert!(page["structuredContent"]["text"].as_str().unwrap().contains("Navigation"));
    library.configure_agent_download_permissions(false, true, true, true, &[]).unwrap();
    assert!(!library.agent_access().unwrap().allow_pdf_downloads);
    assert!(agent.attach_arxiv_pdf(&source, &pdf).is_err());
}

#[test]
#[ignore = "downloads a public arXiv PDF over the network"]
fn downloads_a_public_arxiv_pdf_through_stdio() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("library");
    let library = Library::open(&path).unwrap();
    library.add_reference_details("Public arXiv fixture", "Researcher", "2023", "10.48550/arxiv.2305.18290", "", "").unwrap();
    let paper = library.snapshot().unwrap().references[0].id.clone();
    let collection = library.create_collection("Shared", None).unwrap();
    library.file_references(std::slice::from_ref(&paper), &collection).unwrap();
    library.configure_agent_download_permissions(true, false, false, true, std::slice::from_ref(&collection)).unwrap();
    let mut client = Client::open(&path);
    client.rpc("initialize", json!({
        "protocolVersion":"2025-03-26", "capabilities":{}, "clientInfo":{"name":"fixture","version":"1"}
    }));
    client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let reply = client.tool("download_arxiv_pdfs", json!({"paper_ids":[paper]}));
    let result = &reply["structuredContent"]["papers"][0];
    assert_eq!(result["status"], "attached", "{reply}");
    let attachment = result["attachment_id"].as_str().unwrap();
    let page = client.tool("read_pdf_page", json!({"attachment_id":attachment,"page":1}));
    assert!(page["structuredContent"]["text"].as_str().is_some_and(|text| !text.is_empty()));
    assert_eq!(client.tool("download_arxiv_pdfs", json!({"paper_ids":[paper]}))["structuredContent"]["papers"][0]["status"], "already_available");
}

#[test]
fn stdio_tools_read_shared_text_and_recheck_scope_after_cache_is_warm() {
    let directory = tempdir().unwrap();
    let pdf = directory.path().join("navigation.pdf");
    std::fs::write(&pdf, sample_pdf()).unwrap();
    let library = Library::open(directory.path().join("library")).unwrap();
    library.add_pdf(&pdf).unwrap();
    library
        .add_reference("Private unpublished work", "Researcher", "2026")
        .unwrap();
    library.create_collection("Agent collection", None).unwrap();
    let snapshot = library.snapshot().unwrap();
    let collection = snapshot.collections[0].id.clone();
    let paper = snapshot
        .references
        .iter()
        .find(|row| row.title == "navigation")
        .unwrap();
    let attachment = &paper.attachments[0].id;
    let private = snapshot
        .references
        .iter()
        .find(|row| row.title.starts_with("Private"))
        .unwrap();
    library
        .update_reference_details(
            &paper.id,
            "Navigation study",
            "Ada Lovelace",
            "2026",
            None,
            Some(std::slice::from_ref(&collection)),
        )
        .unwrap();
    library
        .create_reader_note(
            &paper.id,
            Some(attachment),
            "Study note",
            "Read the controls carefully.",
        )
        .unwrap();

    let mut client = Client::open(&directory.path().join("library"));
    let init = client.rpc("initialize", json!({
        "protocolVersion":"2025-03-26", "capabilities":{}, "clientInfo":{"name":"fixture","version":"1"}
    }));
    assert_eq!(init["serverInfo"]["name"], "prometheia");
    client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let tools = client.rpc("tools/list", json!({}));
    let tools = tools["tools"].as_array().unwrap();
    for name in ["list_shared_projects", "propose_research_project"] {
        assert!(tools.iter().any(|tool| tool["name"] == name), "{name}");
    }
    assert!(tools.iter().any(|tool| tool["name"] == "read_pdf_pages"));
    let search_tool = tools
        .iter()
        .find(|tool| tool["name"] == "search_library_passages")
        .unwrap();
    assert_eq!(search_tool["inputSchema"]["required"], json!(["query"]));
    assert!(search_tool["inputSchema"]["properties"]["group"].is_object());
    let collect_tool = tools
        .iter()
        .find(|tool| tool["name"] == "collect_evidence")
        .unwrap();
    assert_eq!(collect_tool["inputSchema"]["required"], json!(["queries"]));
    for tool in tools {
        let is_writer = ["create_note", "propose_research_project", "download_arxiv_pdfs"].contains(&tool["name"].as_str().unwrap_or_default());
        assert_eq!(tool["annotations"]["readOnlyHint"], !is_writer);
        assert_eq!(tool["annotations"]["destructiveHint"], false);
    }
    let note_input =
        json!({"paper_id": paper.id, "title": "Agent summary", "text": "Navigation <example>"});
    assert_eq!(
        client.tool("create_note", note_input.clone())["isError"],
        true
    );

    assert_eq!(
        client.tool("list_shared_collections", json!({}))["structuredContent"]["enabled"],
        false
    );
    assert_eq!(
        client.tool("get_paper", json!({"paper_id": paper.id}))["isError"],
        true
    );
    assert_eq!(
        client.tool("search_library_passages", json!({"query":"landmarks"}))["isError"],
        true
    );
    library
        .set_agent_access(true, std::slice::from_ref(&collection))
        .unwrap();
    assert_eq!(
        client.tool("create_note", note_input.clone())["isError"],
        true
    );
    assert_eq!(
        client.tool("list_shared_collections", json!({}))["structuredContent"]["allow_note_creation"],
        false
    );
    let result = client.tool("search_papers", json!({"query":"navigation"}));
    assert_eq!(result["structuredContent"]["papers"][0]["id"], paper.id);
    assert_eq!(
        client.tool("get_paper", json!({"paper_id": private.id}))["isError"],
        true
    );
    let citations = client.tool(
        "get_citation_records",
        json!({"paper_ids":[paper.id,private.id,"missing"]}),
    );
    let citations = citations["structuredContent"]["records"]
        .as_array()
        .unwrap();
    assert_eq!(citations[0]["csl_json"]["id"], paper.id);
    assert_eq!(citations[0]["csl_json"]["title"], "Navigation study");
    assert_eq!(citations[0]["csl_json"]["type"], "document");
    assert_eq!(citations[0]["csl_json"]["author"][0]["family"], "Lovelace");
    assert_eq!(citations[1]["error"], citations[2]["error"]);
    assert!(citations[1]["error"].is_string());
    assert!(citations[1].get("csl_json").is_none());
    let annotations = client.tool("get_annotations", json!({"paper_id":paper.id}));
    let note = &annotations["structuredContent"]["notes"][0];
    assert_eq!(note["title"], "Study note");
    let note_text = client.tool("read_note", json!({"note_id":note["id"]}));
    assert_eq!(
        note_text["structuredContent"]["text"],
        "Read the controls carefully."
    );
    let decoded = client.tool(
        "search_pdf_passages",
        json!({"attachment_id":attachment,"query":"navigation and LANDMARKS"}),
    );
    assert_eq!(decoded["structuredContent"]["passages"][0]["page"], 1);
    assert_eq!(decoded["structuredContent"]["has_selectable_text"], true);

    let source = library
        .capture(Capture {
            title: "Orientation source".into(),
            doi: "10.1111/orientation".into(),
            collection: Some(collection.clone()),
            ..Capture::default()
        })
        .unwrap();
    let (digest, _) = library.pdf_source(attachment).unwrap();
    library
        .index_pdf(
            &digest,
            &[
                "Navigation and landmarks improve recall. See https://doi.org/10.1111/orientation."
                    .into(),
            ],
            false,
        )
        .unwrap();
    let draft = json!({
        "request_id":"navigation-project", "name":"Wayfinding review", "paper_ids":[paper.id],
        "searches":[{"name":"Landmarks","query":"navigation landmarks"}],
        "evidence":[{"attachment":attachment,"page":1,"quote":"Navigation and landmarks improve recall.",
            "finding":"The study reports improved recall."}]
    });
    assert_eq!(client.tool("propose_research_project", draft.clone())["isError"], true);
    library.configure_agent_permissions(true, false, true, std::slice::from_ref(&collection)).unwrap();
    let pending = client.tool("propose_research_project", draft.clone());
    assert_eq!(pending["structuredContent"]["status"], "pending_review", "{pending}");
    assert_eq!(client.tool("propose_research_project", draft)["structuredContent"]["status"], "already_received");
    assert_eq!(library.project_proposals().unwrap().len(), 1);
    assert!(library.research().unwrap().projects.is_empty());
    assert_eq!(
        client.tool("search_papers", json!({"author":"Lovelace","year":2026}))["structuredContent"]["papers"][0]["id"],
        paper.id
    );
    let hits = client.tool(
        "search_library_passages",
        json!({"query":"navigation landmarks"}),
    );
    let hit = &hits["structuredContent"]["passages"][0];
    assert_eq!(hits["structuredContent"]["indexed_pdfs"], 1);
    assert_eq!(hits["structuredContent"]["returned_papers"], 1);
    assert_eq!(hit["paper"]["id"], paper.id);
    assert_eq!(hit["page"], 1);
    let intent = hit["source_url"].as_str().unwrap();
    assert!(intent.starts_with("prometheia://open?attachment="));
    let library_id = AgentLibrary::source_library_id(&directory.path().join("library")).unwrap();
    assert!(intent.contains(&format!("&library={library_id}&")));
    assert!(intent.ends_with("&page=1"));
    assert!(hit["citation"].as_str().unwrap().contains("PDF p. 1"));
    let phrase = client.tool(
        "search_library_passages",
        json!({"query":"navigation landmarks","match_mode":"phrase"}),
    );
    assert_eq!(phrase["structuredContent"]["returned_papers"], 0);
    let alternatives = client.tool(
        "search_library_passages",
        json!({"query":"lexicon landmarks","match_mode":"any","order":"relevance"}),
    );
    assert_eq!(
        alternatives["structuredContent"]["passages"][0]["source_url"],
        intent
    );
    let request = json!({
        "queries": [
            {"query":"navigation landmarks"},
            {"query":"wayfinding", "alternatives":["improve recall"], "match_mode":"phrase"},
            {"query":"absent"}
        ],
        "collection_id": collection,
        "neighborhood":{"paper_id":paper.id,"connection":"topic"}
    });
    let batch = client.tool("collect_evidence", request.clone());
    let batch = &batch["structuredContent"];
    assert_eq!(batch["shared_pdfs"], 1);
    assert_eq!(batch["indexed_pdfs"], 1);
    for result in batch["results"].as_array().unwrap().iter().take(2) {
        assert_eq!(result["returned_papers"], 1);
        assert_eq!(result["passages"][0]["source_url"], intent);
    }
    assert_eq!(batch["results"][2]["passages"], json!([]));
    let sources = batch["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["source_url"], intent);
    assert_eq!(sources[0]["query_indices"], json!([0, 1]));
    assert_eq!(sources[0]["paper_id"], paper.id);
    let verified = client.tool("read_pdf_pages", json!({"pages": sources}));
    assert_eq!(verified["structuredContent"]["pages"][0]["source_url"], intent);
    assert_eq!(batch["related_groups"], json!([]));
    assert_eq!(batch["bibliography"].as_array().unwrap().len(), 1);
    assert_eq!(batch["bibliography"][0]["csl_json"]["id"], paper.id);
    assert_eq!(
        batch["bibliography"][0]["csl_json"]["author"][0]["family"],
        "Lovelace"
    );
    assert_eq!(
        client.tool("collect_evidence", json!({"queries":[]}))["isError"],
        true
    );
    let mut private_request = request.clone();
    private_request["neighborhood"]["paper_id"] = json!(private.id);
    assert_eq!(
        client.tool("collect_evidence", private_request)["isError"],
        true
    );
    let graph = client.tool("related_papers", json!({"paper_id":paper.id}));
    assert_eq!(graph["structuredContent"]["seed_id"], paper.id);
    let doi_graph = client.tool(
        "related_papers",
        json!({"paper_id":source, "connection":"doi"}),
    );
    let edge = &doi_graph["structuredContent"]["edges"][0];
    assert_eq!(edge["from"], paper.id);
    assert_eq!(edge["to"], source);
    assert_eq!(edge["doi_mention"]["source_url"], intent);
    let references = client.tool(
        "related_papers",
        json!({
            "paper_id":paper.id, "connection":"references"
        }),
    );
    let edge = &references["structuredContent"]["edges"][0];
    assert_eq!(edge["from"], paper.id);
    assert_eq!(edge["to"], source);
    assert_eq!(edge["doi_mention"]["source_url"], intent);
    let doi_neighborhood = client.tool(
        "search_library_passages",
        json!({
            "query":"landmarks navigation", "match_mode":"near",
            "neighborhood":{"paper_id":source, "connection":"doi"}
        }),
    );
    assert_eq!(
        doi_neighborhood["structuredContent"]["passages"][0]["source_url"],
        intent
    );
    assert_eq!(
        graph["structuredContent"]["papers"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let evidence = client.tool(
        "search_library_passages",
        json!({
            "query":"wayfinding recall",
            "alternatives":["navigation landmarks"],
            "neighborhood":{"paper_id":paper.id,"connection":"topic"}
        }),
    );
    assert_eq!(
        evidence["structuredContent"]["passages"][0]["source_url"],
        intent
    );
    assert_eq!(
        client.tool(
            "search_library_passages",
            json!({"query":"landmarks","neighborhood":{"paper_id":private.id}}),
        )["isError"],
        true
    );
    assert_eq!(
        client.tool("related_papers", json!({"paper_id":private.id}))["isError"],
        true
    );

    let page = client.tool(
        "read_pdf_page",
        json!({"attachment_id": attachment,"page":1}),
    );
    assert!(
        page["structuredContent"]["text"]
            .as_str()
            .unwrap()
            .contains("landmarks")
    );
    assert_eq!(page["structuredContent"]["page"], 1);
    assert_eq!(page["structuredContent"]["source_url"], intent);
    let passages = client.tool(
        "search_pdf_passages",
        json!({"attachment_id":attachment,"query":"navigation and LANDMARKS"}),
    );
    assert_eq!(passages["structuredContent"]["passages"][0]["page"], 1);

    library
        .index_pdf(
            &digest,
            &["OCR recovery for navigation and landmarks.".into()],
            true,
        )
        .unwrap();
    let hit = client.tool("search_library_passages", json!({"query":"OCR recovery"}));
    assert_eq!(hit["structuredContent"]["passages"][0]["ocr"], true);
    let page = client.tool(
        "read_pdf_page",
        json!({"attachment_id": attachment,"page":1}),
    );
    assert_eq!(
        page["structuredContent"]["text"],
        "OCR recovery for navigation and landmarks."
    );
    assert_eq!(page["structuredContent"]["ocr"], true);
    assert_eq!(page["structuredContent"]["has_selectable_text"], false);
    let recognized = client.tool(
        "search_pdf_passages",
        json!({"attachment_id":attachment,"query":"OCR recovery"}),
    );
    assert_eq!(recognized["structuredContent"]["passages"][0]["page"], 1);
    assert_eq!(recognized["structuredContent"]["has_selectable_text"], true);
    assert_eq!(
        recognized["structuredContent"]["passages"][0]["text"],
        "OCR recovery for navigation and landmarks."
    );

    library
        .configure_agent_access(true, true, std::slice::from_ref(&collection))
        .unwrap();
    assert_eq!(
        client.tool("list_shared_collections", json!({}))["structuredContent"]["allow_note_creation"],
        true
    );
    let mut private_input = note_input.clone();
    private_input["paper_id"] = json!(private.id);
    assert_eq!(client.tool("create_note", private_input)["isError"], true);
    let mut invalid_input = note_input.clone();
    invalid_input["text"] = json!(" ");
    assert_eq!(client.tool("create_note", invalid_input)["isError"], true);
    let created = client.tool("create_note", note_input.clone());
    let created_id = created["structuredContent"]["note_id"].as_str().unwrap();
    assert!(created_id.starts_with("local:agent:"));
    assert_eq!(
        Library::latest_agent_note(directory.path().join("library"))
            .unwrap()
            .as_deref(),
        Some(created_id)
    );
    let created_text = client.tool("read_note", json!({"note_id": created_id}));
    assert_eq!(
        created_text["structuredContent"]["text"],
        "Navigation <example>"
    );
    let updated = library.snapshot().unwrap();
    assert_eq!(updated.latest_agent_note.as_deref(), Some(created_id));
    let updated_paper = updated
        .references
        .iter()
        .find(|row| row.id == paper.id)
        .unwrap();
    assert_eq!(updated_paper.notes.len(), 2);
    assert!(
        updated_paper
            .notes
            .iter()
            .any(|note| note.title == "Study note")
    );
    assert!(
        updated
            .references
            .iter()
            .find(|row| row.id == private.id)
            .unwrap()
            .notes
            .is_empty()
    );

    // Saving with the original API drops the write grant but keeps read access.
    library
        .set_agent_access(true, std::slice::from_ref(&collection))
        .unwrap();
    assert_eq!(
        client.tool("create_note", note_input.clone())["isError"],
        true
    );
    assert_eq!(
        client.tool("get_paper", json!({"paper_id":paper.id}))["structuredContent"]["paper"]["id"],
        paper.id
    );
    library.configure_agent_access(false, true, &[]).unwrap();
    assert_eq!(client.tool("collect_evidence", request)["isError"], true);
    assert!(!library.agent_access().unwrap().allow_note_creation);
    assert_eq!(client.tool("create_note", note_input)["isError"], true);
    assert_eq!(
        client.tool("search_library_passages", json!({"query":"landmarks"}))["isError"],
        true
    );

    assert_eq!(
        client.tool(
            "read_pdf_page",
            json!({"attachment_id": attachment,"page":1})
        )["isError"],
        true
    );
}

#[test]
fn batch_pdf_pages_preserve_order_offsets_and_shared_scope() {
    let directory = tempdir().unwrap();
    let library_path = directory.path().join("library");
    let library = Library::open(&library_path).unwrap();
    for title in ["indexed", "unindexed", "other-unindexed", "private"] {
        let pdf = directory.path().join(format!("{title}.pdf"));
        let mut bytes = sample_pdf();
        bytes.extend_from_slice(format!("% {title}\n").as_bytes());
        std::fs::write(&pdf, bytes).unwrap();
        library.add_pdf(&pdf).unwrap();
    }
    library.create_collection("Shared papers", None).unwrap();
    library
        .create_collection("Indexed paper only", None)
        .unwrap();
    let snapshot = library.snapshot().unwrap();
    let paper = |title: &str| {
        snapshot
            .references
            .iter()
            .find(|row| row.title == title)
            .unwrap()
    };
    let collection = |name: &str| {
        &snapshot
            .collections
            .iter()
            .find(|row| row.name == name)
            .unwrap()
            .id
    };
    let indexed = paper("indexed");
    let unindexed = paper("unindexed");
    let first = &indexed.attachments[0].id;
    let second = &unindexed.attachments[0].id;
    let other = paper("other-unindexed");
    let third = &other.attachments[0].id;
    let private = &paper("private").attachments[0].id;
    let shared = collection("Shared papers");
    let restricted = collection("Indexed paper only");
    library
        .file_references(
            &[indexed.id.clone(), unindexed.id.clone(), other.id.clone()],
            shared,
        )
        .unwrap();
    library
        .file_references(std::slice::from_ref(&indexed.id), restricted)
        .unwrap();
    library
        .set_agent_access(true, std::slice::from_ref(shared))
        .unwrap();
    let (digest, _) = library.pdf_source(first).unwrap();
    library
        .index_pdf(&digest, &["éáø navigation".into()], true)
        .unwrap();

    let mut client = Client::open(&library_path);
    client.rpc("initialize", json!({
        "protocolVersion":"2025-03-26", "capabilities":{}, "clientInfo":{"name":"batch-fixture","version":"1"}
    }));
    client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let input = json!({"pages":[
        {"attachment_id":first,"page":1,"offset":1},
        {"attachment_id":private,"page":1},
        {"attachment_id":second,"page":1},
        {"attachment_id":"unknown","page":1},
        {"attachment_id":first,"page":99},
        {"attachment_id":third,"page":1,"offset":1},
        {"attachment_id":second,"page":1,"offset":2},
        {"attachment_id":third,"page":99}
    ],"max_chars":3});
    let result = client.tool("read_pdf_pages", input.clone());
    let pages = result["structuredContent"]["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 8);
    assert_eq!(pages[0]["text"], "áø ");
    assert_eq!(pages[0]["next_offset"], 4);
    assert_eq!(pages[0]["page_count"], 1);
    assert_eq!(pages[0]["ocr"], true);
    assert_eq!(pages[0]["has_selectable_text"], false);
    assert_eq!(pages[0]["paper_id"], indexed.id);
    assert!(
        pages[0]["source_url"]
            .as_str()
            .unwrap()
            .ends_with("&page=1")
    );
    assert_eq!(pages[1]["attachment_id"], *private);
    assert_eq!(pages[1]["error"], pages[3]["error"]);
    assert!(pages[1]["error"].is_string());
    assert!(pages[1]["text"].is_null());
    assert_eq!(pages[2]["paper_id"], unindexed.id);
    assert_eq!(pages[2]["text"], "Nav");
    assert_eq!(pages[2]["has_selectable_text"], true);
    assert_eq!(pages[4]["error"], "Choose a page from 1 to 1.");
    assert_eq!(pages[5]["paper_id"], other.id);
    assert_eq!(pages[5]["text"], "avi");
    assert_eq!(pages[5]["next_offset"], 4);
    assert_eq!(pages[6]["paper_id"], unindexed.id);
    assert_eq!(pages[6]["text"], "vig");
    assert_eq!(pages[6]["next_offset"], 5);
    assert_eq!(pages[7]["attachment_id"], *third);
    assert_eq!(pages[7]["error"], pages[4]["error"]);

    let request = json!({"attachment_id":first,"page":1});
    for arguments in [
        json!({"pages":[]}),
        json!({"pages":vec![request.clone(); 9]}),
        json!({"pages":[request],"max_chars":4501}),
    ] {
        assert_eq!(client.tool("read_pdf_pages", arguments)["isError"], true);
    }

    for attachment in [second, private] {
        let (digest, _) = library.pdf_source(attachment).unwrap();
        library
            .index_pdf(&digest, &["navigation".into()], false)
            .unwrap();
    }
    let first_batch = client.tool(
        "search_library_passages",
        json!({"query":"navigation","limit":1}),
    );
    let first_batch = &first_batch["structuredContent"];
    assert_eq!(first_batch["next_offset"], 1);
    let continuation = json!({"query":"navigation","limit":1,"offset":first_batch["next_offset"]});
    let next_batch = client.tool("search_library_passages", continuation.clone());
    let next_batch = &next_batch["structuredContent"];
    let papers = [
        first_batch["passages"][0]["paper"]["id"].as_str().unwrap(),
        next_batch["passages"][0]["paper"]["id"].as_str().unwrap(),
    ];
    assert!(papers.contains(&indexed.id.as_str()));
    assert!(papers.contains(&unindexed.id.as_str()));
    assert_eq!(next_batch["next_offset"], Value::Null);

    library
        .set_agent_access(true, std::slice::from_ref(restricted))
        .unwrap();
    let narrowed = client.tool("search_library_passages", continuation);
    assert_eq!(narrowed["structuredContent"]["passages"], json!([]));
    assert_eq!(narrowed["structuredContent"]["next_offset"], Value::Null);
    let rechecked = client.tool("read_pdf_pages", input.clone());
    assert_eq!(
        rechecked["structuredContent"]["pages"][0]["paper_id"],
        indexed.id
    );
    assert_eq!(
        rechecked["structuredContent"]["pages"][2]["error"],
        pages[1]["error"]
    );

    library.set_agent_access(false, &[]).unwrap();
    assert_eq!(client.tool("read_pdf_pages", input)["isError"], true);
}

fn sample_pdf() -> Vec<u8> {
    let stream = "BT /F1 14 Tf 50 740 Td (Navigation and landmarks improve recall.) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".into(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
        format!("<< /Length {} >>\nstream\n{stream}\nendstream", stream.len()),
    ];
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let table = pdf.len();
    pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n"
    ));
    pdf.into_bytes()
}
