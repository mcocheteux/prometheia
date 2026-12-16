use prometheia_library::{AgentLibrary, AgentProjectDraft, Library, ProposalReview};
use rusqlite::{Connection, params};
use serde_json::{Value, json};

const QUOTE: &str = "The evaluations used seven optical systems under motion.";
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct Fixture {
    _temporary: tempfile::TempDir,
    library: Library,
    agent: AgentLibrary,
    db: Connection,
    shared: String,
    hidden: String,
}

impl Fixture {
    fn new() -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let library = Library::open(temporary.path()).unwrap();
        let agent = AgentLibrary::new(temporary.path());
        let db = Connection::open(temporary.path().join("library.sqlite")).unwrap();
        let shared = library.create_collection("Optics", None).unwrap();
        let hidden = library.create_collection("Private", None).unwrap();
        db.execute_batch(
            r#"INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES
               ('a','Calibration under motion','journalArticle','["Leila Martin"]','{"date":"2026-03-01"}','[]'),
               ('b','Changing viewpoints','journalArticle','["Nora Bernard"]','{"date":"2024"}','[]'),
               ('secret','Private paper','journalArticle','["Leila Martin"]','{"date":"2026"}','[]');"#,
        ).unwrap();
        library
            .file_references(&["a".into(), "b".into()], &shared)
            .unwrap();
        library
            .file_references(&["secret".into()], &hidden)
            .unwrap();
        db.execute(
            "INSERT INTO attachments VALUES ('pdf','a','Paper','paper.pdf',?1,NULL)",
            [DIGEST],
        )
        .unwrap();
        std::fs::write(
            temporary.path().join("pdfs").join(format!("{DIGEST}.pdf")),
            b"%PDF-1.4",
        )
        .unwrap();
        library.index_pdf(DIGEST, &[QUOTE.into()], false).unwrap();
        Self {
            _temporary: temporary,
            library,
            agent,
            db,
            shared,
            hidden,
        }
    }

    fn grant(&self, papers: &[String], project: bool) {
        self.library
            .configure_agent_permissions(true, false, project, papers)
            .unwrap();
    }
}

fn draft(overrides: Value) -> AgentProjectDraft {
    let mut value = json!({
        "name":"Camera calibration","folderOnly":false,"paperIds":["a","b"],
        "searches":[{"name":"Motion","query":"changing viewpoints","matchMode":"phrase"}],
        "evidence":[{"attachment":"pdf","page":1,"quote":QUOTE,
          "method":"Camera benchmark","sample":"Seven systems","finding":"Motion was evaluated","limitation":""}]
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(overrides.as_object().unwrap().clone());
    serde_json::from_value(value).unwrap()
}

fn review(searches: Value) -> ProposalReview {
    serde_json::from_value(json!({
        "name":"Reviewed calibration","paperIds":["b"],"searches":searches,
        "evidence":[{"index":0,"method":"Camera benchmark","sample":"Seven systems",
          "finding":"The study tested seven systems in motion.","limitation":""}]
    }))
    .unwrap()
}

#[test]
fn approval_creates_one_project_and_keeps_source_memberships() {
    let f = Fixture::new();
    f.grant(&[f.shared.clone()], false);
    assert!(f.agent.propose_project("camera", draft(json!({}))).is_err());
    f.grant(&[f.shared.clone()], true);
    assert!(
        f.agent
            .propose_project("camera", draft(json!({"parentId":f.shared})))
            .unwrap()
    );
    assert!(!f.agent.propose_project("camera", draft(json!({}))).unwrap());
    assert_eq!(f.library.project_proposals().unwrap().len(), 1);
    assert!(f.library.research().unwrap().projects.is_empty());
    assert!(
        f.library
            .apply_project_proposal("camera", review(json!([3])))
            .is_err()
    );
    assert!(f.library.research().unwrap().projects.is_empty());
    let saved = f
        .library
        .apply_project_proposal("camera", review(json!([0])))
        .unwrap();
    let saved = serde_json::to_value(saved).unwrap();
    let folder = saved["collectionId"].as_str().unwrap();
    let project = saved["projectId"].as_i64().unwrap();
    let evidence = f.library.project(project).unwrap().evidence;
    assert_eq!(
        evidence[0].1.finding,
        "The study tested seven systems in motion."
    );
    let research = serde_json::to_value(f.library.research().unwrap()).unwrap();
    assert_eq!(research["searches"][0]["collection"], folder);
    assert_eq!(research["searches"][0]["matchMode"], "phrase");
    let memberships: i64 =
        f.db.query_row(
            "SELECT count(*) FROM memberships WHERE collection_id=?1 OR collection_id=?2",
            params![folder, f.shared],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(memberships, 4);
    assert_eq!(f.library.snapshot().unwrap().references.len(), 3);
    assert!(f.agent.shared_projects().unwrap().is_empty());
    f.grant(&[f.shared.clone(), folder.into()], true);
    assert_eq!(f.agent.shared_projects().unwrap()[0]["project_id"], project);
    assert!(
        f.library
            .apply_project_proposal("camera", review(json!([0])))
            .is_err()
    );
    assert!(!f.agent.propose_project("camera", draft(json!({}))).unwrap());

    assert!(
        f.agent
            .propose_project("append", draft(json!({"projectId":project})))
            .unwrap()
    );
    let append = f
        .library
        .apply_project_proposal("append", review(json!([])))
        .unwrap();
    assert_eq!(serde_json::to_value(append).unwrap()["projectId"], project);
    assert_eq!(f.library.research().unwrap().projects.len(), 1);
}

#[test]
fn hidden_sources_and_changed_scope_cannot_enter_an_applied_proposal() {
    let f = Fixture::new();
    f.grant(&[f.shared.clone()], true);
    assert!(
        f.agent
            .propose_project("hidden-paper", draft(json!({"paperIds":["secret"]})))
            .is_err()
    );
    assert!(
        f.agent
            .propose_project("hidden-folder", draft(json!({"parentId":f.hidden})))
            .is_err()
    );
    assert!(f.agent.propose_project("invented-quote", draft(json!({"evidence":[
        {"attachment":"pdf","page":1,"quote":"Invented sentence in a real paper","method":"","sample":"","finding":"Invented","limitation":""}
    ]}))).is_err());
    assert!(f.agent.propose_project("scope", draft(json!({}))).unwrap());
    f.grant(&[f.hidden.clone()], true);
    assert!(
        f.library
            .apply_project_proposal("scope", review(json!([0])))
            .is_err()
    );
    assert!(f.library.research().unwrap().projects.is_empty());
    f.grant(&[f.shared.clone()], true);
    assert!(
        f.agent
            .propose_project("changed", draft(json!({})))
            .unwrap()
    );
    f.library
        .index_pdf(
            DIGEST,
            &["Different text on the same PDF page.".into()],
            true,
        )
        .unwrap();
    assert!(
        f.library
            .apply_project_proposal("changed", review(json!([0])))
            .is_err()
    );
    f.library.dismiss_project_proposal("changed").unwrap();
    assert_eq!(f.library.project_proposals().unwrap().len(), 1);
}

#[test]
fn evidence_from_a_merged_attachment_requires_both_references_to_be_shared() {
    let f = Fixture::new();
    f.library.merge_refs("secret", "a").unwrap();
    let evidence_draft = || draft(json!({"paperIds": ["a", "secret"]}));

    f.grant(&[f.shared.clone()], true);
    assert!(f.agent.propose_project("keeper-hidden", evidence_draft()).is_err());
    f.grant(&[f.hidden.clone()], true);
    assert!(f.agent.propose_project("original-hidden", evidence_draft()).is_err());

    f.grant(&[f.shared.clone(), f.hidden.clone()], true);
    assert!(f.agent.propose_project("merged-evidence", evidence_draft()).unwrap());
    assert_eq!(f.library.project_proposals().unwrap()[0].draft.paper_ids, ["secret"]);
    let evidence_review = || {
        let mut selected = review(json!([]));
        selected.paper_ids.clear();
        selected
    };
    f.grant(&[f.shared.clone()], true);
    assert!(f.library.apply_project_proposal("merged-evidence", evidence_review()).is_err());
    f.grant(&[f.hidden.clone()], true);
    assert!(f.library.apply_project_proposal("merged-evidence", evidence_review()).is_err());
    assert!(f.library.research().unwrap().projects.is_empty());

    f.grant(&[f.shared.clone(), f.hidden.clone()], true);
    let saved = f.library.apply_project_proposal("merged-evidence", evidence_review()).unwrap();
    let evidence = f.library.project(saved.project_id.unwrap()).unwrap().evidence;
    assert_eq!(evidence[0].1.source.attachment, "pdf");
    let member: String = f.db.query_row(
        "SELECT reference_id FROM memberships WHERE collection_id=?1",
        [&saved.collection_id], |row| row.get(0),
    ).unwrap();
    assert_eq!(member, "secret");
}

#[test]
fn filtered_metadata_search_is_collection_scoped_even_without_a_query() {
    let f = Fixture::new();
    f.grant(&[f.shared.clone()], true);
    let matches = f
        .agent
        .search_filtered("", None, Some("martin"), Some(2026), 15)
        .unwrap();
    assert_eq!(
        matches
            .iter()
            .map(|paper| paper.id.as_str())
            .collect::<Vec<_>>(),
        ["a"]
    );
    assert!(
        f.agent
            .search_filtered("", Some(&f.hidden), None, Some(2026), 15)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn explicitly_reviewed_move_rename_and_removal_keep_papers_in_the_library() {
    let f = Fixture::new();
    let destination = f.library.create_collection("Review folder", None).unwrap();
    let archive = f.library.create_collection("Archive", None).unwrap();
    f.library
        .file_references(&["b".into()], &destination)
        .unwrap();
    f.library
        .file_references(&["a".into(), "b".into()], &archive)
        .unwrap();
    f.grant(&[f.shared.clone(), destination.clone()], true);
    assert!(f.agent.propose_project("organize", draft(json!({
        "name":"File studies","collectionId":destination,"paperIds":["a"],"evidence":[],"searches":[],
        "moveFrom":f.shared,"removePaperIds":["b"],"renameTo":"Reviewed studies"
    }))).unwrap());
    assert_eq!(
        f.library
            .snapshot()
            .unwrap()
            .collections
            .iter()
            .find(|row| row.id == destination)
            .unwrap()
            .name,
        "Review folder"
    );

    let edited = serde_json::from_value(json!({
        "name":"File studies","paperIds":["a"],"searches":[],"evidence":[],
        "movePapers":true,"removePaperIds":["b"],"renameTo":"Reviewed studies"
    }))
    .unwrap();
    f.library
        .apply_project_proposal("organize", edited)
        .unwrap();
    let membership =
        |folder: &str, paper: &str| {
            f.db.query_row(
        "SELECT EXISTS(SELECT 1 FROM memberships WHERE collection_id=?1 AND reference_id=?2)",
        params![folder,paper], |row| row.get::<_, bool>(0),
    ).unwrap()
        };
    assert!(membership(&destination, "a"));
    assert!(!membership(&destination, "b"));
    assert!(!membership(&f.shared, "a"));
    assert!(membership(&f.shared, "b"));
    assert!(membership(&archive, "a") && membership(&archive, "b"));
    assert_eq!(f.library.snapshot().unwrap().references.len(), 3);
    assert_eq!(
        f.library
            .snapshot()
            .unwrap()
            .collections
            .iter()
            .find(|row| row.id == destination)
            .unwrap()
            .name,
        "Reviewed studies"
    );
}
