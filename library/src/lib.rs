mod sync;
pub use sync::{SyncReport, SyncSide, SyncStatus, SyncTarget, cloud};
mod agent;
pub use agent::{
    AgentAccess, AgentArxivSource, AgentLibrary, CitationMap, CitationMapPaper, AgentProjectDraft, AgentProjectProposal, DraftEvidence, DraftSearch, ProposalReview, ReviewedEvidence, EvidenceBatch, EvidenceQuery, LibraryPassages, PaperGraph, PaperNeighborhood, PassageFilter, PassageSearch, ResearchGroup,
    ResearchGroupRef, ResearchGroups, ScopedPage, ScopedPdf,
};
mod folder_move;
pub use folder_move::FolderMove;
mod github;
pub use github::github_repository;
mod research;
pub use research::{Capture, Clip, Evidence, PdfHit, PdfMatchMode, ProjectContent, Research, Source, normalize_doi};
mod reading;
pub use reading::{HighlightPlacement, HighlightText, ReadingItems};
mod bibliography;
pub use bibliography::{export_bibtex, export_csl_json};
mod backup;
pub use backup::{BackupReport, verify_backup};
mod bibliography_import;
pub use bibliography_import::{BibliographyImportReport, BibliographyReference};
pub use bibliography_import::{BibliographyImportReport as BibtexImportReport, BibliographyReference as BibtexReference};
mod zotero;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("Sync conflict in {section} ({key}). Both versions were kept. Review the competing changes before syncing again.")]
    SyncConflict { section: String, key: String },
    #[error("SQLite: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("File access: {0}")]
    File(#[from] std::io::Error),
    #[error("Record data: {0}")]
    Serialization(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub references: usize,
    pub collections: usize,
    pub memberships: usize,
    pub notes: usize,
    pub highlights: usize,
    pub other_annotations: usize,
    pub pdfs: usize,
    pub restored_pdfs: usize,
    pub existing_references: usize,
    pub missing_pdfs: Vec<MissingPdf>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingPdf {
    pub id: String,
    pub title: String,
    pub filename: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linked_path: Option<String>,
}

#[derive(Default)]
pub struct ZoteroImportOptions<'a> {
    pub linked_base: Option<&'a Path>,
    pub previous_linked_base: Option<&'a str>,
    pub locations: Option<&'a BTreeMap<String, PathBuf>>,
}

#[derive(Debug, Serialize)]
pub struct Collection {
    pub id: String,
    pub parent: Option<String>,
    pub name: String,
    pub library: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub title: String,
    pub filename: String,
    pub available: bool,
    pub missing_pdf_reason: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub title: String,
    pub html: String,
    pub plain_text: Option<String>,
    pub attachment: Option<String>,
    pub position: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteBody {
    pub id: String,
    pub html: String,
    pub plain_text: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    pub id: String,
    pub attachment: String,
    pub kind: i64,
    pub text: String,
    pub comment: String,
    pub color: String,
    pub page_label: String,
    pub position: Value,
    pub sort_index: String,
    pub author: String,
}

#[derive(Debug, Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub struct Creator {
    pub given: String,
    pub family: String,
    pub role: String,
    pub literal: bool,
}

impl Creator {
    fn matches_name(&self, name: &str) -> bool {
        let given = self.given.trim();
        let family = self.family.trim();
        name == format!("{given} {family}").trim()
            || (!self.literal && name == format!("{family}, {given}").trim_end())
    }

    fn set_name(&mut self, name: &str) {
        if self.literal {
            self.given.clear();
            self.family = name.into();
            return;
        }
        let parts = name
            .split_once(',')
            .filter(|(family, _)| !family.trim().is_empty())
            .map(|(family, given)| (given.trim(), family.trim()))
            .or_else(|| {
                name.strip_prefix(self.given.trim())
                    .and_then(|family| family.strip_prefix(char::is_whitespace))
                    .map(|family| (self.given.trim(), family.trim()))
            })
            .or_else(|| {
                name.strip_suffix(self.family.trim())
                    .and_then(|given| given.strip_suffix(char::is_whitespace))
                    .map(|given| (given.trim(), self.family.trim()))
            })
            .or_else(|| name.rsplit_once(char::is_whitespace))
            .unwrap_or(("", name));
        (self.given, self.family) = (parts.0.to_owned(), parts.1.to_owned());
    }
}

#[derive(serde::Deserialize)]
pub struct ReferenceDraft {
    pub title: String,
    pub kind: String,
    pub authors: String,
    pub fields: BTreeMap<String, String>,
    pub tags: String,
    pub creators: Vec<Creator>,
    pub collection: Option<String>,
}

#[derive(Default, serde::Deserialize)]
pub struct ReferenceEdit {
    pub title: Option<String>,
    pub authors: Option<String>,
    pub kind: Option<String>,
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    pub tags: Option<String>,
    pub collections: Option<Vec<String>>,
    pub enrichment: Option<ReferenceEnrichment>,
}

#[derive(Debug, Serialize)]
pub struct EditedReference {
    pub title: String,
    pub kind: String,
    pub authors: Vec<String>,
    pub creators: Vec<Creator>,
    pub fields: BTreeMap<String, String>,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
}

#[derive(serde::Deserialize)]
pub struct ReferenceEnrichment {
    pub doi: String,
    pub fields: BTreeMap<String, String>,
    #[serde(default)]
    pub authors: Vec<Creator>,
}

fn fill_reference_authors(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    authors: Vec<Creator>,
) -> Result<Option<String>> {
    let encoded = tx
        .query_row(
            "SELECT creators FROM creator_details WHERE reference_id=?1",
            [id],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    let mut creators: Vec<Creator> = encoded
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?
        .unwrap_or_default();
    if creators
        .iter()
        .any(|creator| agent::is_author(&creator.role))
    {
        return Ok(None);
    }
    let authors: Vec<_> = authors
        .into_iter()
        .filter(|creator| {
            creator.role == "author"
                && !(creator.given.trim().is_empty() && creator.family.trim().is_empty())
        })
        .collect();
    if authors.is_empty() {
        return Ok(None);
    }
    let names: Vec<_> = authors
        .iter()
        .map(|creator| {
            format!("{} {}", creator.given, creator.family)
                .trim()
                .to_owned()
        })
        .collect();
    creators.extend(authors);
    tx.execute(
        "INSERT INTO creator_details (reference_id,creators) VALUES (?1,?2)
         ON CONFLICT(reference_id) DO UPDATE SET creators=excluded.creators",
        params![id, serde_json::to_string(&creators)?],
    )?;
    Ok(Some(serde_json::to_string(&names)?))
}

fn edit_creator_names(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    previous: &[String],
    current: &[&str],
) -> Result<()> {
    let Some(encoded) = tx
        .query_row(
            "SELECT creators FROM creator_details WHERE reference_id=?1",
            [id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(());
    };
    let creators: Vec<Creator> = serde_json::from_str(&encoded)?;
    let mut hidden: Vec<_> = creators.into_iter().map(Some).collect();
    let mut displayed: Vec<_> = previous
        .iter()
        .map(|name| {
            hidden
                .iter_mut()
                .find(|creator| creator.as_ref().is_some_and(|creator| creator.matches_name(name)))
                .and_then(Option::take)
        })
        .collect();
    let mut used = vec![false; previous.len()];
    let mut edited: Vec<_> = current
        .iter()
        .map(|name| {
            let position = previous.iter().enumerate().position(|(index, previous)| {
                !used[index] && (previous == name
                    || displayed[index].as_ref().is_some_and(|creator| creator.matches_name(name)))
            })?;
            used[position] = true;
            Some(displayed[position].take().unwrap_or_else(|| author_from_name(name)))
        })
        .collect();
    // Keep existing roles on replacements. When the number changes, unmatched
    // entries are additions or removals rather than a known name correction.
    let replacements = previous.len() == current.len();
    let mut unmatched = displayed
        .into_iter()
        .zip(used)
        .filter_map(|(creator, used)| (!used && replacements).then_some(creator));
    for (name, entry) in current.iter().zip(&mut edited) {
        if entry.is_none() {
            *entry = Some(
                unmatched
                    .next()
                    .flatten()
                    .map(|mut creator| {
                        creator.set_name(name);
                        creator
                    })
                    .unwrap_or_else(|| author_from_name(name)),
            );
        }
    }
    let creators: Vec<_> = edited.into_iter().chain(hidden).flatten().collect();
    tx.execute(
        "UPDATE creator_details SET creators=?2 WHERE reference_id=?1",
        params![id, serde_json::to_string(&creators)?],
    )?;
    Ok(())
}

fn author_from_name(name: &str) -> Creator {
    let mut creator = Creator {
        given: String::new(),
        family: String::new(),
        role: "author".into(),
        literal: !name.contains([',', ' ']),
    };
    creator.set_name(name);
    creator
}

#[derive(Serialize)]
pub struct ReferenceSaved {
    pub id: String,
    pub existing: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StarUpdate {
    pub keeper: String,
    pub updated_reference_ids: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CitationMetrics {
    pub source: String,
    pub citation_count: Option<u32>,
    pub reference_count: Option<u32>,
    pub checked_at: i64,
    pub notices: Vec<CrossrefNotice>,
}

pub struct DataCiteUpdate {
    pub doi: String,
    pub citation_count: Option<u32>,
    pub reference_count: Option<u32>,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CrossrefNoticeKind {
    Retraction,
    PartialRetraction,
    ExpressionOfConcern,
    Correction,
    Reinstatement,
    Withdrawal,
    Removal,
    Update,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
pub struct CrossrefNotice {
    pub kind: CrossrefNoticeKind,
    pub doi: Option<String>,
    pub date: Option<String>,
    pub source: Option<String>,
}

pub struct CrossrefUpdate {
    pub doi: String,
    pub citation_count: Option<u32>,
    pub reference_count: Option<u32>,
    pub notices: Vec<CrossrefNotice>,
}

const UPSERT_CROSSREF_METRICS: &str =
    "INSERT INTO crossref_metrics VALUES (?1,?2,?3,unixepoch())
     ON CONFLICT(doi) DO UPDATE SET citation_count=excluded.citation_count,
       reference_count=excluded.reference_count,checked_at=excluded.checked_at";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub authors: Vec<String>,
    pub creators: Vec<Creator>,
    pub fields: BTreeMap<String, String>,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
    pub attachments: Vec<Attachment>,
    pub notes: Vec<Note>,
    pub annotations: Vec<Annotation>,
    pub starred: bool,
    pub zotero_key: Option<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPdfImport {
    pub added: usize,
    pub existing: usize,
    pub failures: Vec<LocalPdfFailure>,
}

#[derive(Debug, Serialize)]
pub struct LocalPdfFailure {
    pub filename: String,
    pub reason: String,
}

#[derive(Serialize)]
pub struct Snapshot {
    #[serde(rename = "latestAgentNote")]
    pub latest_agent_note: Option<String>,
    #[serde(rename = "latestAgentPdfDownload")]
    pub latest_agent_pdf_download: Option<String>,
    pub collections: Vec<Collection>,
    pub references: Vec<Reference>,
}

#[derive(Clone)]
pub struct Library {
    directory: PathBuf,
}

const COLLECTION_REFERENCE_SELECTION: &str = "WITH selected AS MATERIALIZED (
    SELECT DISTINCT coalesce(m.keeper, j.value) AS id
    FROM json_each(?1) j LEFT JOIN merged_refs m ON m.alias=j.value
)";

fn validate_collection_selection(db: &Connection, encoded: &str, collection: &str) -> Result<()> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM collections WHERE id=?1)",
        [collection],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(Error::Invalid("That collection is no longer in the library.".into()));
    }
    let missing: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM json_each(?1) j LEFT JOIN refs r ON r.id=j.value WHERE r.id IS NULL)",
        [encoded], |row| row.get(0),
    )?;
    if missing {
        return Err(Error::Invalid("A selected reference is no longer in the library. Review the selection and try again.".into()));
    }
    Ok(())
}

fn collection_membership_scope() -> String {
    let selected = COLLECTION_REFERENCE_SELECTION;
    // A combined entry can inherit memberships from both the keeper and its aliases.
    format!("{selected}, family AS MATERIALIZED (
        SELECT id AS reference_id, id AS keeper FROM selected
        UNION ALL
        SELECT alias, keeper FROM merged_refs WHERE keeper IN (SELECT id FROM selected)
    ), removed AS MATERIALIZED (
        SELECT f.reference_id, f.keeper FROM family f
        JOIN memberships m ON m.reference_id=f.reference_id AND m.collection_id=?2
    )")

}

fn add_collection_memberships(tx: &Connection, encoded: &str, collection: &str) -> Result<usize> {
    let selected = COLLECTION_REFERENCE_SELECTION;
    tx.execute(
        &format!(
            "{selected} DELETE FROM zotero_membership_exclusions
             WHERE collection_id=?2 AND reference_id IN (SELECT id FROM selected)"
        ),
        params![encoded, collection],
    )?;
    let added = tx.execute(
        &format!(
            "{selected}, existing AS MATERIALIZED (
                SELECT coalesce(m.keeper,c.reference_id) AS id
                FROM memberships c LEFT JOIN merged_refs m ON m.alias=c.reference_id
                WHERE c.collection_id=?2
             )
             INSERT INTO memberships (collection_id,reference_id,sort_order)
             SELECT ?2,id,row_number() OVER (ORDER BY id) +
                   (SELECT coalesce(max(sort_order),-1) FROM memberships WHERE collection_id=?2)
             FROM selected WHERE id NOT IN (SELECT id FROM existing)"
        ),
        params![encoded, collection],
    )?;
    Ok(added)
}

fn remove_collection_memberships(tx: &Connection, encoded: &str, collection: &str) -> Result<usize> {
    let scope = collection_membership_scope();
    let removed = tx.query_row(
        &format!("{scope} SELECT count(DISTINCT keeper) FROM removed"),
        params![encoded, collection],
        |row| row.get(0),
    )?;
    tx.execute(
        &format!("{scope}
            INSERT OR IGNORE INTO zotero_membership_exclusions (collection_id,reference_id)
            SELECT ?2,removed.reference_id FROM removed
            JOIN refs r ON r.id=removed.reference_id WHERE r.zotero_key IS NOT NULL"),
        params![encoded, collection],
    )?;
    tx.execute(
        &format!("{scope} DELETE FROM memberships
            WHERE collection_id=?2 AND reference_id IN (SELECT reference_id FROM removed)"),
        params![encoded, collection],
    )?;
    Ok(removed)
}

fn insert_collection(db: &Connection, name: &str, parent: Option<&str>) -> Result<String> {
    Ok(db.query_row(
        "INSERT INTO collections (id,parent_id,name,library) VALUES ('local:' || lower(hex(randomblob(16))),?1,?2,'Prometheia') RETURNING id",
        params![parent, name], |row| row.get(0),
    )?)
}

fn folder_parent(db: &Connection, folder: &str) -> Result<Option<String>> {
    db.query_row("SELECT parent_id FROM collections WHERE id=?1", [folder], |row| row.get(0))
        .optional()?
        .ok_or_else(|| Error::Invalid("This folder is no longer available.".into()))
}

fn validate_folder_tree(db: &Connection) -> Result<()> {
    let invalid = db.query_row(
        "WITH RECURSIVE tree(id) AS (
            SELECT id FROM collections WHERE parent_id IS NULL
            UNION ALL SELECT c.id FROM collections c JOIN tree t ON t.id=c.parent_id
         ) SELECT (SELECT count(*) FROM tree) <> (SELECT count(*) FROM collections)",
        [],
        |row| row.get::<_, bool>(0),
    )?;
    if invalid {
        return Err(Error::Invalid("A folder has a missing parent or forms a cycle. Review the folder hierarchy and try again.".into()));
    }
    Ok(())
}

fn record_deleted_zotero_folder(db: &Connection, folder: &str) -> Result<()> {
    if folder.starts_with("zotero:") {
        db.execute(
            "INSERT OR IGNORE INTO deleted_zotero_collections (collection_id) VALUES (?1)",
            [folder],
        )?;
    }
    Ok(())
}

impl Library {
    pub fn open(directory: impl AsRef<Path>) -> Result<Self> {
        let directory = directory.as_ref().to_owned();
        fs::create_dir_all(directory.join("pdfs"))?;
        let library = Self { directory };
        library
            .connect()?
            .execute_batch(include_str!("schema.sql"))?;
        Ok(library)
    }

    fn connect(&self) -> Result<Connection> {
        let connection = Connection::open(self.directory.join("library.sqlite"))?;
        connection.busy_timeout(Duration::from_secs(8))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        Ok(connection)
    }

    pub fn citation_metrics(&self, doi: &str) -> Result<Option<CitationMetrics>> {
        Ok(self
            .connect()?
            .query_row(
                "WITH counts AS (
                   SELECT citation_count,reference_count,checked_at,'Crossref' AS source
                   FROM crossref_metrics WHERE doi=?1
                   UNION ALL
                   SELECT citation_count,reference_count,checked_at,'DataCite'
                   FROM datacite_metrics WHERE doi=?1
                   UNION ALL
                   SELECT citation_count,NULL,checked_at,'OpenAlex'
                   FROM openalex_metrics WHERE doi=?1
                 )
                 SELECT citation_count,reference_count,checked_at,
                   (SELECT notices FROM crossref_notices WHERE doi=?1),source FROM counts
                 ORDER BY CASE
                   WHEN citation_count > 0 AND source <> 'OpenAlex' THEN 0
                   WHEN citation_count > 0 THEN 1
                   WHEN citation_count = 0 THEN 2
                   ELSE 3 END, checked_at DESC, source LIMIT 1",
                [research::normalize_doi(doi)],
                read_citation_metrics,
            )
            .optional()?)
    }

    pub fn save_openalex_counts(&self, records: &[(String, u32)]) -> Result<()> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        {
            let mut upsert = transaction.prepare(
                "INSERT INTO openalex_metrics VALUES (?1,?2,unixepoch())
                 ON CONFLICT(doi) DO UPDATE SET citation_count=excluded.citation_count,
                   checked_at=excluded.checked_at",
            )?;
            for (doi, count) in records {
                upsert.execute(params![research::normalize_doi(doi), count])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn save_datacite_updates(&self, records: &[DataCiteUpdate]) -> Result<()> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        {
            let mut upsert = transaction.prepare(
                "INSERT INTO datacite_metrics VALUES (?1,?2,?3,unixepoch())
                 ON CONFLICT(doi) DO UPDATE SET citation_count=excluded.citation_count,
                   reference_count=excluded.reference_count,checked_at=excluded.checked_at",
            )?;
            for record in records {
                upsert.execute(params![
                    research::normalize_doi(&record.doi),
                    record.citation_count,
                    record.reference_count
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn save_crossref_updates(&self, records: &[CrossrefUpdate]) -> Result<()> {
        let mut connection = self.connect()?;
        let transaction = connection.transaction()?;
        {
            let mut metrics = transaction.prepare(UPSERT_CROSSREF_METRICS)?;
            let mut notices = transaction.prepare(
                "INSERT INTO crossref_notices VALUES (?1,?2)
                 ON CONFLICT(doi) DO UPDATE SET notices=excluded.notices",
            )?;
            let mut clear_notices = transaction.prepare("DELETE FROM crossref_notices WHERE doi=?1")?;
            for record in records {
                let doi = research::normalize_doi(&record.doi);
                metrics.execute(params![doi, record.citation_count, record.reference_count])?;
                if record.notices.is_empty() {
                    clear_notices.execute([doi])?;
                } else {
                    notices.execute(params![doi, serde_json::to_string(&record.notices)?])?;
                }
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn preview_zotero(
        &self,
        source: &Path,
        linked_base: Option<&Path>,
    ) -> Result<ImportReport> {
        self.preview_zotero_with_locations(source, linked_base, &BTreeMap::new())
    }

    pub fn preview_zotero_with_locations(
        &self,
        source: &Path,
        linked_base: Option<&Path>,
        locations: &BTreeMap<String, PathBuf>,
    ) -> Result<ImportReport> {
        self.preview_zotero_with_options(
            source,
            &ZoteroImportOptions {
                linked_base,
                locations: Some(locations),
                ..Default::default()
            },
        )
    }

    pub fn preview_zotero_with_options(
        &self,
        source: &Path,
        options: &ZoteroImportOptions<'_>,
    ) -> Result<ImportReport> {
        zotero::preview(self, source, options)
    }

    pub fn import_zotero(&self, source: &Path, linked_base: Option<&Path>) -> Result<ImportReport> {
        self.import_zotero_with_locations(source, linked_base, &BTreeMap::new())
    }

    pub fn import_zotero_with_locations(
        &self,
        source: &Path,
        linked_base: Option<&Path>,
        locations: &BTreeMap<String, PathBuf>,
    ) -> Result<ImportReport> {
        self.import_zotero_with_options(
            source,
            &ZoteroImportOptions {
                linked_base,
                locations: Some(locations),
                ..Default::default()
            },
        )
    }

    pub fn import_zotero_with_options(
        &self,
        source: &Path,
        options: &ZoteroImportOptions<'_>,
    ) -> Result<ImportReport> {
        zotero::import(self, source, options)
    }

    pub fn locate_pdf(&self, attachment: &str, path: &Path) -> Result<()> {
        zotero::locate_pdf(self, attachment, path)
    }

    pub fn attach_pdf(&self, reference: &str, path: &Path) -> Result<bool> {
        zotero::attach_pdf(self, reference, path)
    }

    pub fn add_reference(&self, title: &str, authors: &str, year: &str) -> Result<()> {
        self.add_reference_details(title, authors, year, "", "", "")
    }

    pub fn add_reference_details(
        &self,
        title: &str,
        authors: &str,
        date: &str,
        doi: &str,
        journal: &str,
        tags: &str,
    ) -> Result<()> {
        let fields = [("date", date), ("DOI", doi), ("publicationTitle", journal)]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        Self::insert_reference(
            &self.connect()?,
            title,
            "document",
            &list(authors),
            &fields,
            tags,
        )?;
        Ok(())
    }

    pub fn save_reference(&self, mut draft: ReferenceDraft) -> Result<ReferenceSaved> {
        if draft.title.trim().is_empty() {
            return Err(Error::Invalid("Enter a title for this reference.".into()));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(doi) = draft.fields.get_mut("DOI") {
            *doi = research::normalize_doi(doi);
            if let Some(id) = research::find_doi(&tx, doi)? {
                let id = tx.query_row(
                    "SELECT coalesce((SELECT keeper FROM merged_refs WHERE alias=?1),?1)",
                    [&id],
                    |row| row.get(0),
                )?;
                return Ok(ReferenceSaved { id, existing: true });
            }
        }
        let id = Self::insert_reference(
            &tx,
            &draft.title,
            &draft.kind,
            &list(&draft.authors),
            &draft.fields,
            &draft.tags,
        )?;
        if !draft.creators.is_empty() {
            tx.execute(
                "INSERT INTO creator_details (reference_id,creators) VALUES (?1,?2)",
                params![id, serde_json::to_string(&draft.creators)?],
            )?;
        }
        if let Some(collection) = draft.collection {
            tx.execute(
                "INSERT INTO memberships (collection_id,reference_id,sort_order)
                 VALUES (?1,?2,coalesce((SELECT max(sort_order)+1 FROM memberships WHERE collection_id=?1),0))",
                params![collection, id],
            )?;
        }
        tx.commit()?;
        Ok(ReferenceSaved { id, existing: false })
    }

    fn insert_reference(
        db: &rusqlite::Connection,
        title: &str,
        kind: &str,
        authors: &[&str],
        fields: &BTreeMap<String, String>,
        tags: &str,
    ) -> Result<String> {
        if title.trim().is_empty() {
            return Err(Error::Invalid("Enter a title for this reference.".into()));
        }
        let fields: BTreeMap<_, _> = fields
            .iter()
            .filter_map(|(name, value)| (!value.trim().is_empty()).then_some((name, value.trim())))
            .collect();
        Ok(db.query_row(
            "INSERT INTO refs (id,title,kind,authors,fields,tags)
             VALUES ('local:' || lower(hex(randomblob(16))),?1,?2,?3,?4,?5) RETURNING id",
            params![
                title.trim(),
                kind,
                serde_json::to_string(authors)?,
                serde_json::to_string(&fields)?,
                serde_json::to_string(&list(tags))?
            ],
            |row| row.get(0),
        )?)
    }

    pub fn add_pdf(&self, source: &Path) -> Result<()> {
        zotero::add_pdf(self, &mut self.connect()?, source, None)?;
        Ok(())
    }

    pub fn add_local_pdfs(
        &self,
        sources: &[PathBuf],
        collection: Option<&str>,
    ) -> Result<LocalPdfImport> {
        let mut connection = self.connect()?;
        if let Some(id) = collection {
            let exists: bool = connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM collections WHERE id=?1)",
                [id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(Error::Invalid("Choose an existing collection.".into()));
            }
        }
        let mut report = LocalPdfImport::default();
        for source in sources {
            match zotero::add_pdf(self, &mut connection, source, collection) {
                Ok(true) => report.added += 1,
                Ok(false) => report.existing += 1,
                Err(error) => report.failures.push(LocalPdfFailure {
                    filename: source
                        .file_name()
                        .unwrap_or(source.as_os_str())
                        .to_string_lossy()
                        .into(),
                    reason: match error {
                        Error::File(error) if error.kind() == std::io::ErrorKind::NotFound => {
                            "The file could not be found. Choose it again.".into()
                        }
                        Error::File(error)
                            if error.kind() == std::io::ErrorKind::PermissionDenied =>
                        {
                            "Prometheia couldn’t read the file. Check its permissions.".into()
                        }
                        error => error.to_string(),
                    },
                }),
            }
        }
        Ok(report)
    }

    pub fn update_reference(&self, id: &str, title: &str, authors: &str, year: &str) -> Result<()> {
        self.update_reference_details(id, title, authors, year, None, None)
    }

    pub fn update_reference_details(
        &self,
        id: &str,
        title: &str,
        authors: &str,
        date: &str,
        tags: Option<&str>,
        collections: Option<&[String]>,
    ) -> Result<()> {
        self.edit_reference(
            id,
            ReferenceEdit {
                title: Some(title.into()),
                authors: Some(authors.into()),
                fields: BTreeMap::from([("date".into(), date.into())]),
                tags: tags.map(str::to_owned),
                collections: collections.map(<[String]>::to_vec),
                ..ReferenceEdit::default()
            },
        )
    }

    pub fn edit_reference(&self, id: &str, edit: ReferenceEdit) -> Result<()> {
        self.edit_reference_and_read(id, edit).map(drop)
    }

    pub fn edit_reference_and_read(&self, id: &str, edit: ReferenceEdit) -> Result<EditedReference> {
        let title = edit.title.as_deref().map(str::trim);
        if title == Some("") {
            return Err(Error::Invalid("Enter a title for this reference.".into()));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (encoded, prior_authors): (String, String) = tx.query_row(
            "SELECT fields,authors FROM refs WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mut updated_authors = None;
        if let Some(authors) = edit.authors.as_deref() {
            let names = list(authors);
            let previous: Vec<String> = serde_json::from_str(&prior_authors)?;
            if names != previous {
                edit_creator_names(&tx, id, &previous, &names)?;
            }
            updated_authors = Some(serde_json::to_string(&names)?);
        }
        let mut fields: BTreeMap<String, String> = serde_json::from_str(&encoded)?;
        for (key, value) in edit.fields {
            let value = if key == "DOI" {
                let doi = research::normalize_doi(&value);
                let prior = fields
                    .get(&key)
                    .map(|value| research::normalize_doi(value))
                    .unwrap_or_default();
                if doi != prior && research::find_doi(&tx, &doi)?.is_some() {
                    return Err(Error::Invalid(
                        "This DOI already belongs to another reference.".into(),
                    ));
                }
                doi
            } else {
                value.trim().into()
            };
            if value.is_empty() {
                fields.remove(&key);
            } else {
                fields.insert(key, value);
            }
        }
        if let Some(enrichment) = edit.enrichment {
            let doi = research::normalize_doi(&enrichment.doi);
            if !doi.is_empty()
                && fields
                    .get("DOI")
                    .is_some_and(|value| research::normalize_doi(value) == doi)
            {
                for (key, value) in enrichment.fields {
                    let aliases = match key.as_str() {
                        "publicationTitle" => agent::metadata_aliases("container-title"),
                        "publisher" => agent::metadata_aliases("publisher"),
                        "date" | "volume" | "issue" | "pages" | "ISSN" | "ISBN" | "language"
                        | "abstractNote" => &[],
                        _ => continue,
                    };
                    let populated = |key| {
                        fields
                            .get(key)
                            .is_some_and(|field| !field.trim().is_empty())
                    };
                    if !value.trim().is_empty()
                        && !populated(&key)
                        && !aliases.iter().any(populated)
                    {
                        fields.insert(key, value.trim().into());
                    }
                }
                if updated_authors.is_none()
                    && !enrichment.authors.is_empty()
                    && serde_json::from_str::<Vec<String>>(&prior_authors)?
                        .iter()
                        .all(|author| author.trim().is_empty())
                {
                    updated_authors = fill_reference_authors(&tx, id, enrichment.authors)?;
                }
            }
        }
        let tags = edit
            .tags
            .as_deref()
            .map(|tags| serde_json::to_string(&list(tags)))
            .transpose()?;
        tx.execute(
            "UPDATE refs SET title=coalesce(?2,title), authors=coalesce(?3,authors),
             fields=?4, tags=coalesce(?5,tags), kind=coalesce(?6,kind) WHERE id=?1",
            params![
                id,
                title,
                updated_authors,
                serde_json::to_string(&fields)?,
                tags,
                edit.kind
            ],
        )?;
        if let Some(selected) = edit.collections {
            let existing = tx
                .prepare("SELECT collection_id FROM memberships WHERE reference_id=?1")?
                .query_map([id], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for collection in existing
                .iter()
                .filter(|collection| !selected.contains(collection))
            {
                tx.execute(
                    "INSERT OR IGNORE INTO zotero_membership_exclusions (collection_id,reference_id)
                     SELECT c.id,r.id FROM collections c,refs r WHERE c.id=?1 AND r.id=?2 AND r.zotero_key IS NOT NULL",
                    params![collection, id],
                )?;
                tx.execute(
                    "DELETE FROM memberships WHERE collection_id=?1 AND reference_id=?2",
                    params![collection, id],
                )?;
            }
            for collection in selected
                .iter()
                .filter(|collection| !existing.contains(collection))
            {
                tx.execute(
                    "DELETE FROM zotero_membership_exclusions WHERE collection_id=?1 AND reference_id=?2",
                    params![collection, id],
                )?;
                tx.execute("INSERT INTO memberships (collection_id,reference_id,sort_order)
                    VALUES (?1,?2,coalesce((SELECT max(sort_order)+1 FROM memberships WHERE collection_id=?1),0))
                    ON CONFLICT(collection_id,reference_id) DO NOTHING", params![collection,id])?;
            }
        }
        let collections = tx
            .prepare("SELECT collection_id FROM memberships WHERE reference_id=?1 ORDER BY collection_id")?
            .query_map([id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let saved = {
            let mut statement = tx.prepare(
                "SELECT r.title,r.kind,r.authors,coalesce(c.creators,'[]'),r.tags
                 FROM refs r LEFT JOIN creator_details c ON c.reference_id=r.id WHERE r.id=?1",
            )?;
            let mut rows = statement.query([id])?;
            let row = rows.next()?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
            EditedReference {
                title: row.get(0)?,
                kind: row.get(1)?,
                authors: column_json(row, 2)?,
                creators: column_json(row, 3)?,
                tags: column_json(row, 4)?,
                fields,
                collections,
            }
        };
        tx.commit()?;
        Ok(saved)
    }

    pub fn create_collection(&self, name: &str, parent: Option<&str>) -> Result<String> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("Enter a collection name.".into()));
        }
        insert_collection(&self.connect()?, name.trim(), parent)
    }

    pub fn rename_collection(&self, folder: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("Enter a folder name.".into()));
        }
        let connection = self.connect()?;
        if connection.execute("UPDATE collections SET name=?2 WHERE id=?1", params![folder, name])? == 0 {
            return Err(Error::Invalid("This folder is no longer available.".into()));
        }
        Ok(())
    }

    pub fn move_collection(&self, folder: &str, parent: Option<&str>) -> Result<()> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if folder_parent(&tx, folder)?.as_deref() == parent {
            return Ok(());
        }
        if let Some(parent) = parent {
            folder_parent(&tx, parent)?;
            let cycle = tx.query_row(
                "WITH RECURSIVE ancestors(id) AS (
                    SELECT ?1 UNION SELECT c.parent_id FROM collections c
                    JOIN ancestors a ON c.id=a.id WHERE c.parent_id IS NOT NULL
                 ) SELECT EXISTS(SELECT 1 FROM ancestors WHERE id=?2)",
                params![parent, folder],
                |row| row.get::<_, bool>(0),
            )?;
            if cycle {
                return Err(Error::Invalid("Choose a destination outside this folder and its subfolders.".into()));
            }
        }
        tx.execute("UPDATE collections SET parent_id=?2 WHERE id=?1", params![folder, parent])?;
        tx.commit()?;
        Ok(())
    }

    /// Remove one folder and promote its immediate children to the same parent.
    /// The reference records and every membership outside this folder stay in place.
    pub fn delete_collection(&self, folder: &str) -> Result<Option<String>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let parent = folder_parent(&tx, folder)?;
        tx.execute("UPDATE collections SET parent_id=?2 WHERE parent_id=?1", params![folder, parent])?;
        tx.execute("DELETE FROM memberships WHERE collection_id=?1", [folder])?;
        record_deleted_zotero_folder(&tx, folder)?;
        tx.execute("DELETE FROM collections WHERE id=?1", [folder])?;
        tx.commit()?;
        Ok(parent)
    }

    pub fn file_references(&self, references: &[String], collection: &str) -> Result<usize> {
        if references.is_empty() {
            return Err(Error::Invalid(
                "Select references to add to the collection.".into(),
            ));
        }
        let encoded = serde_json::to_string(references)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        validate_collection_selection(&tx, &encoded, collection)?;
        let added = add_collection_memberships(&tx, &encoded, collection)?;
        tx.commit()?;
        Ok(added)
    }

    pub fn remove_references_from_collection(
        &self,
        references: &[String],
        collection: &str,
    ) -> Result<usize> {
        if references.is_empty() {
            return Err(Error::Invalid(
                "Select references to remove from the collection.".into(),
            ));
        }
        let encoded = serde_json::to_string(references)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        validate_collection_selection(&tx, &encoded, collection)?;
        let removed = remove_collection_memberships(&tx, &encoded, collection)?;
        tx.commit()?;
        Ok(removed)
    }

    /// Delete selected references together with their merged aliases and dependent reading records.
    /// Immutable PDF objects are retained because another reference or backup may use them.
    pub fn delete_references(&self, references: &[String]) -> Result<usize> {
        if references.is_empty() {
            return Err(Error::Invalid("Select references to delete.".into()));
        }
        let encoded = serde_json::to_string(references)?;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let missing: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM json_each(?1) j LEFT JOIN refs r ON r.id=j.value WHERE r.id IS NULL)",
            [&encoded], |row| row.get(0),
        )?;
        if missing { return Err(Error::Invalid("A selected reference is no longer in the library.".into())); }
        let count: usize = tx.query_row(&format!("{COLLECTION_REFERENCE_SELECTION} SELECT count(*) FROM selected"), [&encoded], |row| row.get(0))?;
        tx.execute_batch("CREATE TEMP TABLE delete_ids(id TEXT PRIMARY KEY);")?;
        tx.execute(&format!("{COLLECTION_REFERENCE_SELECTION} INSERT INTO delete_ids SELECT id FROM selected UNION SELECT alias FROM merged_refs WHERE keeper IN (SELECT id FROM selected)"), [&encoded])?;
        tx.execute_batch("INSERT OR IGNORE INTO deleted_references SELECT id FROM delete_ids;
            CREATE TEMP TABLE delete_attachments AS SELECT id FROM attachments WHERE reference_id IN (SELECT id FROM delete_ids);
            CREATE TEMP TABLE delete_notes AS SELECT id FROM notes WHERE reference_id IN (SELECT id FROM delete_ids) OR attachment_id IN (SELECT id FROM delete_attachments);
            DELETE FROM annotation_edits WHERE annotation_id IN (SELECT id FROM annotations WHERE attachment_id IN (SELECT id FROM delete_attachments));
            DELETE FROM annotations WHERE attachment_id IN (SELECT id FROM delete_attachments);
            DELETE FROM note_edits WHERE note_id IN (SELECT id FROM delete_notes);
            DELETE FROM notes WHERE id IN (SELECT id FROM delete_notes);
            DELETE FROM attachments WHERE id IN (SELECT id FROM delete_attachments);
            DELETE FROM creator_details WHERE reference_id IN (SELECT id FROM delete_ids);
            DELETE FROM memberships WHERE reference_id IN (SELECT id FROM delete_ids);
            DELETE FROM refs WHERE id IN (SELECT id FROM delete_ids);
            DROP TABLE delete_notes; DROP TABLE delete_attachments; DROP TABLE delete_ids;")?;
        tx.commit()?;
        Ok(count)
    }

    pub fn move_references_between_collections(
        &self, references: &[String], source: &str, destination: &str,
    ) -> Result<usize> {
        Ok(self.move_references_with_undo(references, source, destination)?.changed)
    }

    pub fn star(&self, id: &str, starred: bool) -> Result<StarUpdate> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let keeper: String = tx
            .query_row(
                "SELECT coalesce((SELECT keeper FROM merged_refs WHERE alias=?1),id)
                 FROM refs WHERE id=?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::Invalid("This reference is no longer available.".into()))?;
        // A merged reference is starred if any of its source records are starred.
        // Clear its source flags together so the visible reference can be unstarred.
        let updated_reference_ids = {
            let mut update = tx.prepare(
                "UPDATE refs SET starred=?2
                 WHERE id=?1 OR (NOT ?2 AND starred AND id IN (
                     SELECT alias FROM merged_refs WHERE keeper=?1
                 )) RETURNING id",
            )?;
            update
                .query_map(params![keeper, starred], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        tx.commit()?;
        Ok(StarUpdate {
            keeper,
            updated_reference_ids,
        })
    }

    pub fn pdf(&self, attachment: &str) -> Result<Vec<u8>> {
        let digest: Option<String> = self
            .connect()?
            .query_row(
                "SELECT digest FROM attachments WHERE id = ?1",
                [attachment],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let path = digest
            .as_deref()
            .and_then(|digest| self.available_pdf(digest))
            .ok_or_else(|| {
                Error::Invalid("This PDF is missing. Use Locate PDF to restore it.".into())
            })?;
        Ok(fs::read(path)?)
    }

    fn available_pdf(&self, digest: &str) -> Option<PathBuf> {
        if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let path = self.directory.join("pdfs").join(format!("{digest}.pdf"));
        fs::symlink_metadata(&path)
            .ok()?
            .file_type()
            .is_file()
            .then_some(path)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.snapshot_with_note_bodies(true)
    }

    pub fn catalog_snapshot(&self) -> Result<Snapshot> {
        self.snapshot_with_note_bodies(false)
    }

    pub fn reference_fields(&self, reference: &str) -> Result<BTreeMap<String, String>> {
        let db = self.connect()?;
        let mut statement = db.prepare(
            "SELECT fields FROM refs WHERE id=?1 OR id IN
             (SELECT alias FROM merged_refs WHERE keeper=?1)
             ORDER BY (id=?1), id DESC",
        )?;
        let mut rows = statement.query([reference])?;
        let mut fields = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let item_fields: BTreeMap<String, String> = column_json(row, 0)?;
            fields.extend(item_fields);
        }
        Ok(fields)
    }

    pub fn note_bodies(&self, reference: &str) -> Result<Vec<NoteBody>> {
        let db = self.connect()?;
        let mut statement = db.prepare(
            "WITH members(id) AS (
                SELECT ?1 UNION ALL SELECT alias FROM merged_refs WHERE keeper=?1
             )
             SELECT n.id,CASE WHEN e.plain_text IS NULL THEN n.html ELSE '' END,e.plain_text
             FROM members JOIN notes n ON n.reference_id=members.id
             LEFT JOIN note_edits e ON e.note_id=n.id
             WHERE coalesce(e.deleted,0)=0",
        )?;
        Ok(statement
            .query_map([reference], |row| {
                Ok(NoteBody {
                    id: row.get(0)?,
                    html: row.get(1)?,
                    plain_text: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn snapshot_with_note_bodies(&self, include_note_bodies: bool) -> Result<Snapshot> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        let mut refs = Vec::new();
        visit_rows(
            &tx,
            "SELECT r.id,r.title,r.kind,r.authors,r.fields,r.tags,r.starred,r.zotero_key,coalesce(c.creators,'[]')
             FROM refs r LEFT JOIN creator_details c ON c.reference_id=r.id ORDER BY r.id",
            |row| {
                let record = Reference {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    kind: row.get(2)?,
                    authors: column_json(row, 3)?,
                    fields: column_json(row, 4)?,
                    tags: column_json(row, 5)?,
                    starred: row.get(6)?,
                    zotero_key: row.get(7)?,
                    creators: column_json(row, 8)?,
                    collections: Vec::new(),
                    attachments: Vec::new(),
                    notes: Vec::new(),
                    annotations: Vec::new(),
                };
                refs.push(record);
                Ok(())
            },
        )?;
        let collections = query_all(
            &tx,
            "SELECT id, parent_id, name, library FROM collections ORDER BY name COLLATE NOCASE",
            |row| {
                Ok(Collection {
                    id: row.get(0)?,
                    parent: row.get(1)?,
                    name: row.get(2)?,
                    library: row.get(3)?,
                })
            },
        )?;
        visit_rows(
            &tx,
            "SELECT reference_id, collection_id FROM memberships ORDER BY collection_id, sort_order",
            |row| {
                let id = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
                reference_mut(&mut refs, id)
                    .collections
                    .push(row.get(1)?);
                Ok(())
            },
        )?;
        visit_rows(
            &tx,
            "SELECT a.reference_id,a.id,a.title,a.filename,a.digest,z.attachment_id IS NOT NULL,z.issue
             FROM attachments a LEFT JOIN zotero_pdf_status z ON z.attachment_id=a.id ORDER BY a.title,a.id",
            |row| {
                let id = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
                let reference = reference_mut(&mut refs, id);
                let filename: String = row.get(3)?;
                let digest = row.get_ref(4)?.as_str_or_null().map_err(rusqlite::Error::from)?;
                let known_pdf: bool = row.get(5)?;
                let available = digest.and_then(|digest| self.available_pdf(digest)).is_some();
                let missing_pdf_reason = if !available && (known_pdf || digest.is_some() || is_pdf_filename(&filename)) {
                    Some(row.get::<_, Option<String>>(6)?.unwrap_or_else(|| "PDF file is missing from this library".into()))
                } else {
                    None
                };
                reference.attachments.push(Attachment {
                    id: row.get(1)?,
                    title: row.get(2)?,
                    filename,
                    available,
                    missing_pdf_reason,
                });
                Ok(())
            },
        )?;
        reading::visit_notes(&tx, None, include_note_bodies, |id, note| {
            reference_mut(&mut refs, id).notes.push(note);
        })?;
        reading::visit_annotations(&tx, None, |id, annotation| {
            reference_mut(&mut refs, id).annotations.push(annotation);
        })?;
        Ok(Snapshot {
            latest_agent_note: agent::latest_note(&tx)?,
            latest_agent_pdf_download: agent::latest_pdf_download(&tx)?,
            collections,
            references: refs,
        })
    }
}

fn read_citation_metrics(row: &rusqlite::Row<'_>) -> rusqlite::Result<CitationMetrics> {
    let notices = row.get::<_, Option<String>>(3)?
        .map(|json| serde_json::from_str(&json))
        .transpose()
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            Box::new(error),
        ))?
        .unwrap_or_default();
    Ok(CitationMetrics {
        source: row.get(4)?,
        citation_count: row.get(0)?,
        reference_count: row.get(1)?,
        checked_at: row.get(2)?,
        notices,
    })
}

fn reference_mut<'a>(references: &'a mut [Reference], id: &str) -> &'a mut Reference {
    let index = references.binary_search_by(|record| record.id.as_str().cmp(id))
        .expect("related row refers to a reference");
    &mut references[index]
}

fn visit_rows(
    connection: &Connection,
    sql: &str,
    mut visit: impl FnMut(&rusqlite::Row<'_>) -> Result<()>,
) -> Result<()> {
    let mut statement = connection.prepare(sql)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        visit(row)?;
    }
    Ok(())
}

fn column_json<T: serde::de::DeserializeOwned>(row: &rusqlite::Row<'_>, index: usize) -> Result<T> {
    let text = row
        .get_ref(index)?
        .as_str()
        .map_err(rusqlite::Error::from)?;
    Ok(serde_json::from_str(text)?)
}

fn query_all<T>(
    connection: &Connection,
    sql: &str,
    map: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    connection.prepare(sql)?.query_map([], map)?.collect()
}

fn list(text: &str) -> Vec<&str> {
    text.split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect()
}

fn is_pdf_filename(filename: &str) -> bool {
    Path::new(filename)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}
