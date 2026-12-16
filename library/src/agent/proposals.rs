use super::{ALLOWED, AgentLibrary, indexed_page, not_shared, require_paper};
use crate::{Error, Library, PdfMatchMode, Result, add_collection_memberships, query_all};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::Duration;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftSearch {
    pub name: String,
    pub query: String,
    pub match_mode: PdfMatchMode,
}

#[derive(Deserialize, Serialize)]
pub struct DraftEvidence {
    pub attachment: String,
    pub page: u32,
    pub quote: String,
    pub method: String,
    pub sample: String,
    pub finding: String,
    pub limitation: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentProjectDraft {
    pub name: String,
    pub project_id: Option<i64>,
    pub collection_id: Option<String>,
    pub parent_id: Option<String>,
    pub folder_only: bool,
    pub paper_ids: Vec<String>,
    pub searches: Vec<DraftSearch>,
    pub evidence: Vec<DraftEvidence>,
    pub rename_to: Option<String>,
    pub move_from: Option<String>,
    #[serde(default)]
    pub remove_paper_ids: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct EvidenceSource {
    paper: String,
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    alias: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentProjectProposal {
    pub id: String,
    pub draft: AgentProjectDraft,
    target_folder: Option<String>,
    previous_name: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct StoredProposal {
    proposal: AgentProjectProposal,
    sources: Vec<EvidenceSource>,
}

#[derive(Deserialize)]
pub struct ReviewedEvidence {
    pub index: usize,
    pub method: String,
    pub sample: String,
    pub finding: String,
    pub limitation: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalReview {
    pub name: String,
    pub paper_ids: Vec<String>,
    pub searches: Vec<usize>,
    pub evidence: Vec<ReviewedEvidence>,
    pub rename_to: Option<String>,
    #[serde(default)]
    pub move_papers: bool,
    #[serde(default)]
    pub remove_paper_ids: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedProposal {
    pub project_id: Option<i64>,
    pub collection_id: String,
}

pub(super) fn permission(db: &Connection) -> Result<bool> {
    let upgraded = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='agent_project_permission')",
        [],
        |row| row.get::<_, bool>(0),
    )?;
    Ok(upgraded
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_project_permission p JOIN agent_config c
         USING(singleton) WHERE c.enabled=1)",
            [],
            |row| row.get(0),
        )?)
}

fn require_permission(db: &Connection) -> Result<()> {
    if !permission(db)? {
        return Err(invalid(
            "Enable Allow project proposals in Prometheia’s Agent access settings.",
        ));
    }
    Ok(())
}

fn invalid(message: &str) -> Error {
    Error::Invalid(message.into())
}

fn required(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && value.len() <= limit
}

fn evidence_fields(method: &str, sample: &str, finding: &str, limitation: &str) -> Result<()> {
    if !required(finding, 4000)
        || [method, sample, limitation]
            .iter()
            .any(|field| field.len() > 4000)
    {
        return Err(invalid(
            "Enter a finding. Each evidence field can contain up to 4,000 bytes.",
        ));
    }
    Ok(())
}

fn shared_collection(db: &Connection, folder: &str) -> Result<()> {
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_collections WHERE collection_id=?1)",
        [folder],
        |row| row.get::<_, bool>(0),
    )? {
        return Err(not_shared());
    }
    Ok(())
}

fn target_folder(db: &Connection, draft: &AgentProjectDraft) -> Result<Option<String>> {
    if let Some(parent) = &draft.parent_id {
        shared_collection(db, parent)?;
    }
    if let Some(id) = draft.project_id {
        return db
            .query_row(
                "SELECT f.collection_id FROM research_project_folders f JOIN agent_collections c
             ON c.collection_id=f.collection_id WHERE f.project_id=?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .map(Some)
            .ok_or_else(not_shared);
    }
    if let Some(folder) = &draft.collection_id {
        shared_collection(db, folder)?;
    }
    Ok(draft.collection_id.clone())
}

fn destination_name(db: &Connection, draft: &AgentProjectDraft) -> Result<Option<String>> {
    if let Some(project) = draft.project_id {
        return Ok(Some(db.query_row(
            "SELECT name FROM research_projects WHERE id=?1",
            [project],
            |row| row.get(0),
        )?));
    }
    Ok(draft
        .collection_id
        .as_ref()
        .map(|folder| {
            db.query_row(
                "SELECT name FROM collections WHERE id=?1",
                [folder],
                |row| row.get(0),
            )
        })
        .transpose()?)
}

fn require_fileable_paper(db: &Connection, paper: &str) -> Result<()> {
    require_paper(db, paper)?;
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM merged_refs WHERE alias=?1)",
        [paper],
        |row| row.get::<_, bool>(0),
    )? {
        return Err(invalid(
            "A selected paper was merged. Ask the agent to use the current reference.",
        ));
    }
    Ok(())
}

fn require_membership(db: &Connection, folder: &str, paper: &str) -> Result<()> {
    require_fileable_paper(db, paper)?;
    let scope = crate::collection_membership_scope();
    if !db.query_row(
        &format!("{scope} SELECT EXISTS(SELECT 1 FROM removed)"),
        params![serde_json::to_string(&[paper])?, folder],
        |row| row.get::<_, bool>(0),
    )? {
        return Err(invalid(
            "A selected paper no longer belongs to the source folder.",
        ));
    }
    Ok(())
}

fn normalize_quote(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn evidence_source(
    library: &Library,
    db: &Connection,
    row: &DraftEvidence,
) -> Result<EvidenceSource> {
    if row.page == 0 || !required(&row.quote, 1200) || row.quote.trim().chars().count() < 12 {
        return Err(invalid(
            "Evidence needs a physical page and a verbatim quote of at least 12 characters.",
        ));
    }
    let source = db
        .query_row(
            &format!(
                "SELECT coalesce(m.keeper,r.id),a.digest,m.alias
                  FROM attachments a JOIN refs r ON r.id=a.reference_id
                  LEFT JOIN merged_refs m ON m.alias=r.id
                  WHERE a.id=?1 AND a.digest IS NOT NULL AND {ALLOWED}"
            ),
            [&row.attachment],
            |result| {
                Ok(EvidenceSource {
                    paper: result.get(0)?,
                    digest: result.get(1)?,
                    alias: result.get(2)?,
                })
            },
        )
        .optional()?
        .ok_or_else(not_shared)?;
    // Sharing the original attachment does not grant permission to file its keeper.
    require_fileable_paper(db, &source.paper)?;
    let unavailable =
        || invalid("Index the source PDF and provide a quote from the specified page.");
    if library.available_pdf(&source.digest).is_none() {
        return Err(unavailable());
    }
    let (page, _, _) = indexed_page(db, &source.digest, row.page)?.ok_or_else(unavailable)?;
    if !normalize_quote(&page).contains(&normalize_quote(&row.quote)) {
        return Err(invalid(
            "The quoted text was not found on the indexed source page.",
        ));
    }
    Ok(source)
}

pub(crate) fn pending_count(db: &Connection) -> Result<usize> {
    Ok(db.query_row(
        "SELECT count(*) FROM agent_project_proposals WHERE payload IS NOT NULL",
        [],
        |row| row.get(0),
    )?)
}

impl AgentLibrary {
    pub fn shared_projects(&self) -> Result<Vec<serde_json::Value>> {
        self.read(|db, enabled| {
            super::require_enabled(enabled)?;
            Ok(query_all(
                db,
                "SELECT p.id,p.name,f.collection_id FROM research_projects p
                 JOIN research_project_folders f ON f.project_id=p.id
                 JOIN agent_collections c ON c.collection_id=f.collection_id
                 ORDER BY p.name,p.id LIMIT 100",
                |row| {
                    Ok(serde_json::json!({"project_id": row.get::<_, i64>(0)?,
                    "name": row.get::<_, String>(1)?, "collection_id": row.get::<_, String>(2)?}))
                },
            )?)
        })
    }

    pub fn propose_project(&self, id: &str, mut draft: AgentProjectDraft) -> Result<bool> {
        if id.is_empty()
            || id.len() > 100
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            return Err(invalid(
                "Use a request ID of 1–100 letters, digits, hyphens or underscores.",
            ));
        }
        let existing = draft.project_id.is_some() || draft.collection_id.is_some();
        if !required(&draft.name, 200)
            || draft.paper_ids.len() > 50
            || draft.searches.len() > 8
            || draft.evidence.len() > 30
            || draft.remove_paper_ids.len() > 50
            || (!existing && (draft.rename_to.is_some() || !draft.remove_paper_ids.is_empty()))
            || draft
                .rename_to
                .as_ref()
                .is_some_and(|name| !required(name, 200))
            || draft
                .move_from
                .as_ref()
                .is_some_and(|_| draft.paper_ids.is_empty())
            || (draft.project_id.is_some() && (draft.collection_id.is_some() || draft.folder_only))
            || (existing && draft.parent_id.is_some())
            || ((draft.folder_only || draft.collection_id.is_some()) && !draft.evidence.is_empty())
            || (existing
                && draft.paper_ids.is_empty()
                && draft.searches.is_empty()
                && draft.evidence.is_empty()
                && draft.rename_to.is_none()
                && draft.remove_paper_ids.is_empty())
        {
            return Err(invalid(
                "Choose one destination, up to 50 papers, 8 searches and 30 evidence rows. Evidence requires a project.",
            ));
        }
        for search in &draft.searches {
            if !required(&search.name, 200) || !required(&search.query, 500) {
                return Err(invalid(
                    "Each search needs a name and a query of up to 500 bytes.",
                ));
            }
        }
        for row in &draft.evidence {
            evidence_fields(&row.method, &row.sample, &row.finding, &row.limitation)?;
        }
        let mut connection = Connection::open_with_flags(
            self.directory.join("library.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        connection.busy_timeout(Duration::from_secs(3))?;
        connection.pragma_update(None, "trusted_schema", false)?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_permission(&tx)?;
        let duplicate = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_project_proposals WHERE id=?1)",
            [id],
            |row| row.get::<_, bool>(0),
        )?;
        if duplicate {
            return Ok(false);
        }
        if pending_count(&tx)? >= 30 {
            return Err(invalid(
                "Review or dismiss a pending proposal before adding another.",
            ));
        }
        let target_folder = target_folder(&tx, &draft)?;
        let previous_name = destination_name(&tx, &draft)?;
        if let Some(source) = &draft.move_from {
            shared_collection(&tx, source)?;
            if target_folder.as_ref() == Some(source) {
                return Err(invalid("Choose different source and destination folders."));
            }
        }
        if let Some(folder) = &target_folder {
            for paper in &draft.remove_paper_ids {
                require_membership(&tx, folder, paper)?;
            }
        }
        let library = Library {
            directory: self.directory.clone(),
        };
        let sources = draft
            .evidence
            .iter()
            .map(|row| evidence_source(&library, &tx, row))
            .collect::<Result<Vec<_>>>()?;
        if let Some(folder) = &draft.move_from {
            for paper in &draft.paper_ids {
                require_membership(&tx, folder, paper)?;
            }
        } else {
            for paper in &mut draft.paper_ids {
                // Evidence tools may return the attachment's original reference alongside the PDF.
                if let Some(source) = sources
                    .iter()
                    .find(|source| source.alias.as_deref() == Some(paper.as_str()))
                {
                    *paper = source.paper.clone();
                }
                require_fileable_paper(&tx, paper)?;
            }
            let mut seen = BTreeSet::new();
            draft.paper_ids.retain(|paper| seen.insert(paper.clone()));
        }
        let proposal = AgentProjectProposal {
            id: id.into(),
            draft,
            target_folder,
            previous_name,
        };
        let payload = serde_json::to_string(&StoredProposal { proposal, sources })?;
        tx.execute("INSERT INTO agent_project_proposals (id,payload,created_at) VALUES (?1,?2,unixepoch())", params![id,payload])?;
        tx.commit()?;
        Ok(true)
    }
}

impl Library {
    pub fn project_proposal_count(&self) -> Result<usize> {
        pending_count(&self.connect()?)
    }

    pub fn project_proposals(&self) -> Result<Vec<AgentProjectProposal>> {
        query_all(
            &self.connect()?,
            "SELECT payload FROM agent_project_proposals WHERE payload IS NOT NULL
            ORDER BY created_at DESC,rowid DESC",
            |row| row.get::<_, String>(0),
        )?
        .iter()
        .map(|payload| Ok(serde_json::from_str::<StoredProposal>(payload)?.proposal))
        .collect()
    }

    pub fn dismiss_project_proposal(&self, id: &str) -> Result<()> {
        self.connect()?.execute(
            "UPDATE agent_project_proposals SET payload=NULL WHERE id=?1",
            [id],
        )?;
        Ok(())
    }

    pub fn apply_project_proposal(
        &self,
        id: &str,
        review: ProposalReview,
    ) -> Result<AppliedProposal> {
        if !required(&review.name, 200)
            || review.paper_ids.len() > 50
            || review.searches.len() > 8
            || review.evidence.len() > 30
            || review.remove_paper_ids.len() > 50
            || review
                .rename_to
                .as_ref()
                .is_some_and(|name| !required(name, 200))
        {
            return Err(invalid("Review the project name and selected items."));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_permission(&tx)?;
        let payload = tx
            .query_row(
                "SELECT payload FROM agent_project_proposals WHERE id=?1 AND payload IS NOT NULL",
                [id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| invalid("This proposal was already reviewed or dismissed."))?;
        let StoredProposal { proposal, sources } = serde_json::from_str(&payload)?;
        let draft = proposal.draft;
        if target_folder(&tx, &draft)? != proposal.target_folder {
            return Err(invalid(
                "The destination changed after this proposal. Ask the agent to submit a new one.",
            ));
        }

        if review.rename_to.is_some()
            && (draft.rename_to.is_none()
                || destination_name(&tx, &draft)? != proposal.previous_name)
        {
            return Err(invalid(
                "The destination name changed or is outside this proposal.",
            ));
        }
        let move_source = if review.move_papers {
            let source = draft
                .move_from
                .as_deref()
                .ok_or_else(|| invalid("This proposal does not include a move."))?;
            shared_collection(&tx, source)?;
            Some(source)
        } else {
            None
        };
        if proposal.target_folder.is_some()
            && review.rename_to.is_none()
            && review.paper_ids.is_empty()
            && review.remove_paper_ids.is_empty()
            && review.searches.is_empty()
            && review.evidence.is_empty()
        {
            return Err(invalid("Select at least one change to apply."));
        }
        let mut papers = BTreeSet::new();
        for paper in &review.paper_ids {
            if !draft.paper_ids.contains(paper) {
                return Err(invalid("Select papers from the proposal."));
            }
            if let Some(source) = move_source {
                require_membership(&tx, source, paper)?;
            } else {
                require_fileable_paper(&tx, paper)?;
            }
            papers.insert(paper.as_str());
        }
        let mut evidence_indices = BTreeSet::new();
        for reviewed in &review.evidence {
            evidence_fields(
                &reviewed.method,
                &reviewed.sample,
                &reviewed.finding,
                &reviewed.limitation,
            )?;
            let original = draft
                .evidence
                .get(reviewed.index)
                .filter(|_| evidence_indices.insert(reviewed.index))
                .ok_or_else(|| invalid("Select each proposed evidence row once."))?;
            let source = evidence_source(self, &tx, original)?;
            let stored = &sources[reviewed.index];
            if source.digest != stored.digest || source.paper != stored.paper || source.alias != stored.alias
            {
                return Err(invalid(
                    "A source PDF changed. Ask the agent to verify the current version and submit a new proposal.",
                ));
            }
            papers.insert(stored.paper.as_str());
        }

        if !review.remove_paper_ids.is_empty() {
            let folder = proposal
                .target_folder
                .as_deref()
                .ok_or_else(|| invalid("This proposal does not include a removal."))?;
            for paper in &review.remove_paper_ids {
                if !draft.remove_paper_ids.contains(paper) || papers.contains(paper.as_str()) {
                    return Err(invalid(
                        "Select only proposed removals. A paper cannot be filed and removed together.",
                    ));
                }
                require_membership(&tx, folder, paper)?;
            }
        }

        let folder = if let Some(folder) = proposal.target_folder {
            folder
        } else {
            crate::insert_collection(&tx, review.name.trim(), draft.parent_id.as_deref())?
        };
        let project_id = if draft.folder_only || draft.collection_id.is_some() {
            None
        } else if let Some(project) = draft.project_id {
            Some(project)
        } else {
            let project = crate::research::insert_project(&tx, review.name.trim())?;
            tx.execute(
                "INSERT INTO research_project_folders (project_id,collection_id) VALUES (?1,?2)",
                params![project, folder],
            )?;
            Some(project)
        };
        add_collection_memberships(&tx, &serde_json::to_string(&papers)?, &folder)?;
        if let Some(source) = move_source {
            crate::remove_collection_memberships(
                &tx,
                &serde_json::to_string(&review.paper_ids)?,
                source,
            )?;
        }
        if !review.remove_paper_ids.is_empty() {
            crate::remove_collection_memberships(
                &tx,
                &serde_json::to_string(&review.remove_paper_ids)?,
                &folder,
            )?;
        }
        if let Some(name) = review.rename_to {
            if let Some(project) = draft.project_id {
                tx.execute(
                    "UPDATE research_projects SET name=?1 WHERE id=?2",
                    params![name.trim(), project],
                )?;
            } else {
                tx.execute(
                    "UPDATE collections SET name=?1 WHERE id=?2",
                    params![name.trim(), folder],
                )?;
            }
        }

        for index in review.searches.into_iter().collect::<BTreeSet<_>>() {
            let search = draft
                .searches
                .get(index)
                .ok_or_else(|| invalid("Select searches from the proposal."))?;
            crate::research::insert_search(
                &tx,
                &search.name,
                &search.query,
                true,
                Some(&folder),
                search.match_mode,
            )?;
        }
        for row in review.evidence {
            let source = &draft.evidence[row.index];
            crate::research::insert_evidence(
                &tx,
                project_id.ok_or_else(|| invalid("Evidence requires a project."))?,
                &crate::Evidence {
                    source: crate::Source {
                        attachment: source.attachment.clone(),
                        page: source.page,
                    },
                    method: row.method,
                    sample: row.sample,
                    finding: row.finding,
                    limitation: row.limitation,
                },
            )?;
        }
        tx.execute(
            "UPDATE agent_project_proposals SET payload=NULL WHERE id=?1",
            [id],
        )?;
        tx.commit()?;
        Ok(AppliedProposal {
            project_id,
            collection_id: folder,
        })
    }
}
