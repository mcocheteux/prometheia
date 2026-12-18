mod author_names;
mod citations;
pub(crate) use citations::{is_author, metadata_aliases};
mod discovery;
pub use discovery::{CitationMap, CitationMapPaper, EvidenceBatch, EvidenceQuery, LibraryPassages, PaperGraph, PaperNeighborhood, PassageFilter, PassageSearch};
mod groups;
mod proposals;
pub(crate) use proposals::pending_count as project_proposal_count;
pub use proposals::{AgentProjectDraft, AgentProjectProposal, DraftEvidence, DraftSearch, ProposalReview, ReviewedEvidence};
pub use groups::{ResearchGroup, ResearchGroupRef, ResearchGroups};

use crate::{Collection, Error, Library, Result};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccess {
    pub configured: bool,
    pub enabled: bool,
    pub allow_note_creation: bool,
    pub allow_project_proposals: bool,
    pub allow_pdf_downloads: bool,
    pub collection_ids: Vec<String>,
}

impl Library {
    pub fn agent_access(&self) -> Result<AgentAccess> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        access(&tx)
    }

    pub fn latest_agent_note(directory: impl AsRef<Path>) -> Result<Option<String>> {
        let connection = Connection::open_with_flags(
            directory.as_ref().join("library.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        connection.busy_timeout(Duration::from_secs(3))?;
        latest_note(&connection)
    }

    pub fn latest_agent_pdf_download(directory: impl AsRef<Path>) -> Result<Option<String>> {
        let connection = Connection::open_with_flags(
            directory.as_ref().join("library.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        connection.busy_timeout(Duration::from_secs(3))?;
        latest_pdf_download(&connection)
    }

    pub fn set_agent_access(&self, enabled: bool, collections: &[String]) -> Result<AgentAccess> {
        self.configure_agent_access(enabled, false, collections)
    }

    pub fn configure_agent_access(
        &self,
        enabled: bool,
        allow_note_creation: bool,
        collections: &[String],
    ) -> Result<AgentAccess> {
        self.configure_agent_permissions(enabled, allow_note_creation, false, collections)
    }

    pub fn configure_agent_permissions(
        &self,
        enabled: bool,
        allow_note_creation: bool,
        allow_project_proposals: bool,
        collections: &[String],
    ) -> Result<AgentAccess> {
        self.configure_agent_download_permissions(enabled, allow_note_creation, allow_project_proposals, false, collections)
    }

    pub fn configure_agent_download_permissions(
        &self,
        enabled: bool,
        allow_note_creation: bool,
        allow_project_proposals: bool,
        allow_pdf_downloads: bool,
        collections: &[String],
    ) -> Result<AgentAccess> {
        if enabled && collections.is_empty() {
            return Err(Error::Invalid(
                "Select at least one collection to enable agent access.".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO agent_config VALUES (1,?1) ON CONFLICT(singleton) DO UPDATE SET enabled=excluded.enabled",
            [enabled],
        )?;
        if enabled && allow_note_creation {
            tx.execute("INSERT INTO agent_note_permission VALUES (1)", [])?;
        }
        if enabled && allow_project_proposals {
            tx.execute("INSERT INTO agent_project_permission VALUES (1)", [])?;
        }
        if enabled && allow_pdf_downloads {
            tx.execute("INSERT INTO agent_pdf_permission VALUES (1)", [])?;
        }
        tx.execute("DELETE FROM agent_collections", [])?;
        for id in collections {
            tx.execute(
                "INSERT OR IGNORE INTO agent_collections (collection_id) VALUES (?1)",
                [id],
            )?;
        }
        let saved = access(&tx)?;
        tx.commit()?;
        Ok(saved)
    }
}

fn access(tx: &Transaction<'_>) -> Result<AgentAccess> {
    let enabled = tx
        .query_row(
            "SELECT enabled FROM agent_config WHERE singleton=1",
            [],
            |row| row.get::<_, bool>(0),
        )
        .optional()?;
    let mut query =
        tx.prepare("SELECT collection_id FROM agent_collections ORDER BY collection_id")?;
    let collection_ids = query
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(AgentAccess {
        configured: enabled.is_some(),
        enabled: enabled.unwrap_or(false),
        allow_note_creation: enabled.unwrap_or(false) && note_creation_allowed(tx)?,
        allow_project_proposals: enabled.unwrap_or(false) && proposals::permission(tx)?,
        allow_pdf_downloads: enabled.unwrap_or(false) && pdf_download_allowed(tx)?,
        collection_ids,
    })
}

fn note_creation_allowed(tx: &Transaction<'_>) -> Result<bool> {
    // Older libraries can still be read by MCP before the app initializes the new schema.
    let available: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='agent_note_permission' AND type='table')",
        [],
        |row| row.get(0),
    )?;
    Ok(available
        && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_note_permission WHERE singleton=1)",
            [],
            |row| row.get::<_, bool>(0),
        )?)
}

fn pdf_download_allowed(tx: &Transaction<'_>) -> Result<bool> {
    let available: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='agent_pdf_permission' AND type='table')",
        [], |row| row.get(0),
    )?;
    Ok(available && tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM agent_pdf_permission p JOIN agent_config c
         ON p.singleton=c.singleton WHERE c.enabled=1)", [], |row| row.get(0),
    )?)
}

fn require_pdf_download(tx: &Transaction<'_>) -> Result<()> {
    if pdf_download_allowed(tx)? { Ok(()) } else {
        Err(Error::Invalid("PDF downloads are off. Enable Allow arXiv PDF downloads in Prometheia’s Agent access settings.".into()))
    }
}

pub struct AgentArxivSource {
    requested_id: String,
    pub paper_id: String,
    pub fields: BTreeMap<String, String>,
    pub existing_attachment_id: Option<String>,
}

fn arxiv_source(tx: &Transaction<'_>, library: &Library, paper: &str) -> Result<AgentArxivSource> {
    require_pdf_download(tx)?;
    require_paper(tx, paper)?;
    let keeper: String = tx.query_row(
        "SELECT coalesce((SELECT keeper FROM merged_refs WHERE alias=?1),?1)", [paper], |row| row.get(0),
    )?;
    require_paper(tx, &keeper)?;
    let mut fields = BTreeMap::new();
    for id in [keeper.as_str(), paper] {
        let encoded: String = tx.query_row(
            "SELECT fields FROM refs WHERE id=?1 AND kind<>'note'", [id], |row| row.get(0),
        ).optional()?.ok_or_else(not_shared)?;
        let metadata: BTreeMap<String, String> = serde_json::from_str(&encoded)?;
        fields.extend(metadata);
    }
    let mut query = tx.prepare(
        "SELECT id,digest FROM attachments WHERE reference_id=?1 AND digest IS NOT NULL ORDER BY id"
    )?;
    let mut rows = query.query([&keeper])?;
    let mut existing_attachment_id = None;
    while let Some(row) = rows.next()? {
        let digest: String = row.get(1)?;
        if library.available_pdf(&digest).is_some() {
            existing_attachment_id = Some(row.get(0)?);
            break;
        }
    }
    Ok(AgentArxivSource { requested_id: paper.into(), paper_id: keeper, fields, existing_attachment_id })
}

pub(crate) fn validate_arxiv_attachment(
    tx: &Transaction<'_>, library: &Library, source: &AgentArxivSource,
) -> Result<Option<String>> {
    let current = arxiv_source(tx, library, &source.requested_id)?;
    if current.paper_id != source.paper_id || current.fields != source.fields {
        return Err(Error::Invalid("The paper changed while the PDF was being downloaded. Try again.".into()));
    }
    Ok(current.existing_attachment_id)
}

#[derive(Clone)]
pub struct AgentLibrary {
    directory: PathBuf,
    scope_source_links: bool,
}

#[derive(Debug, Serialize)]
pub struct AgentScope {
    pub enabled: bool,
    pub allow_note_creation: bool,
    pub allow_project_proposals: bool,
    pub allow_pdf_downloads: bool,
    pub collections: Vec<Collection>,
}

#[derive(Debug, Serialize)]
pub struct AgentPaper {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub kind: String,
    pub date: Option<String>,
    pub doi: Option<String>,
    pub journal: Option<String>,
    pub abstract_text: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AgentAttachment {
    pub id: String,
    pub title: String,
    pub pdf_available: bool,
}

#[derive(Debug, Serialize)]
pub struct AgentPaperDetail {
    pub paper: AgentPaper,
    pub collection_ids: Vec<String>,
    pub attachments: Vec<AgentAttachment>,
}

#[derive(Debug, Serialize)]
pub struct AgentNote {
    pub id: String,
    pub title: String,
    pub text: String,
    pub attachment_id: Option<String>,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct AgentHighlight {
    pub id: String,
    pub attachment_id: String,
    pub page: Option<u64>,
    pub page_label: String,
    pub text: String,
    pub comment: String,
    pub color: String,
    pub kind: String,
}

#[derive(Debug, Serialize)]
pub struct AgentAnnotations {
    pub notes: Vec<AgentNote>,
    pub highlights: Vec<AgentHighlight>,
    pub next_note_offset: Option<u32>,
    pub next_highlight_offset: Option<u32>,
}

pub struct ScopedPdf {
    pub paper_id: String,
    pub title: String,
    pub attachment_id: String,
    digest: String,
    path: PathBuf,
    library_id: Option<String>,
}

pub struct ScopedPage {
    pub pdf: ScopedPdf,
    pub indexed: Option<(String, u32, bool)>,
}

impl ScopedPdf {
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn source_url(&self, page: u32) -> String {
        discovery::page_source(&self.attachment_id, page, self.library_id.as_deref())
    }

    pub fn bytes(&self) -> Result<Vec<u8>> {
        Ok(std::fs::read(&self.path)?)
    }
}

const ALLOWED: &str = "EXISTS (SELECT 1 FROM memberships m JOIN agent_collections g
    ON g.collection_id=m.collection_id WHERE m.reference_id=r.id)";

impl AgentLibrary {
    pub fn new(directory: impl AsRef<Path>) -> Self {
        Self {
            directory: directory.as_ref().to_owned(),
            scope_source_links: false,
        }
    }

    pub fn with_scoped_source_links(mut self) -> Self {
        self.scope_source_links = true;
        self
    }

    pub fn source_library_id(directory: &Path) -> Result<String> {
        let canonical = directory.canonicalize()?;
        Ok(format!("{:x}", Sha256::digest(canonical.as_os_str().as_encoded_bytes())))
    }

    fn link_library_id(&self) -> Result<Option<String>> {
        self.scope_source_links
            .then(|| Self::source_library_id(&self.directory))
            .transpose()
    }

    fn read<T>(&self, action: impl FnOnce(&Transaction<'_>, bool) -> Result<T>) -> Result<T> {
        let file = self.directory.join("library.sqlite");
        if !file.is_file() {
            return Err(Error::Invalid(
                "Open Prometheia and set Agent access before connecting.".into(),
            ));
        }
        let mut connection = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        connection.busy_timeout(Duration::from_secs(3))?;
        connection.pragma_update(None, "query_only", true)?;
        connection.pragma_update(None, "trusted_schema", false)?;
        let tx = connection.transaction()?;
        let enabled = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_config WHERE singleton=1 AND enabled=1)",
            [], |row| row.get(0),
        ).or_else(|error| {
            let upgraded = tx.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='agent_config' AND type='table')",
                [], |row| row.get::<_, bool>(0))?;
            if !upgraded { Ok(false) } else { Err(error) }
        })?;
        action(&tx, enabled)
    }

    pub fn scope(&self) -> Result<AgentScope> {
        self.read(|tx, enabled| {
            if !enabled {
                return Ok(AgentScope { enabled, allow_note_creation: false, allow_project_proposals: false, allow_pdf_downloads: false, collections: Vec::new() });
            }
            let collections = crate::query_all(tx,
                "SELECT c.id,c.name,c.library,parent.collection_id FROM collections c
                 JOIN agent_collections g ON c.id=g.collection_id
                 LEFT JOIN agent_collections parent ON c.parent_id=parent.collection_id
                 ORDER BY c.name COLLATE NOCASE,c.id",
                |row| Ok(Collection { id: row.get(0)?, name: row.get(1)?, library: row.get(2)?, parent: row.get(3)? }),
            )?;
            Ok(AgentScope { enabled, allow_note_creation: note_creation_allowed(tx)?, allow_project_proposals: proposals::permission(tx)?, allow_pdf_downloads: pdf_download_allowed(tx)?, collections })
        })
    }

    pub fn search(
        &self,
        query: &str,
        collection: Option<&str>,
        limit: u32,
    ) -> Result<Vec<AgentPaper>> {
        self.search_filtered(query, collection, None, None, limit)
    }

    pub fn search_filtered(
        &self, query: &str, collection: Option<&str>, author: Option<&str>, year: Option<u16>, limit: u32,
    ) -> Result<Vec<AgentPaper>> {
        let author = author.map(str::trim).filter(|author| !author.is_empty()).map(str::to_lowercase);
        let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() && author.is_none() && year.is_none() {
            return Err(Error::Invalid(
                "Enter a title, author, DOI, tag, or other search term.".into(),
            ));
        }
        let limit = limit.clamp(1, 50) as usize;
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            // Start with the shared collections and their membership index. IN also
            // deduplicates papers that belong to multiple shared collections.
            let mut statement = tx.prepare(
                "SELECT r.id,r.title,r.authors,r.kind,r.fields,r.tags FROM refs r
                 WHERE r.id IN (
                   SELECT m.reference_id FROM agent_collections g
                   CROSS JOIN memberships m ON m.collection_id=g.collection_id
                   WHERE ?1 IS NULL OR g.collection_id=?1
                 )
                 ORDER BY r.title COLLATE NOCASE,r.id",
            )?;
            let mut rows = statement.query([collection])?;
            let mut matches: Vec<Vec<AgentPaper>> = (0..=words.len()).map(|_| Vec::new()).collect();
            while let Some(row) = rows.next()? {
                let title = clipped(
                    row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?,
                    500,
                )
                .to_lowercase();
                let score = words
                    .iter()
                    .filter(|word| title.contains(word.as_str()))
                    .count();
                // Rows arrive in tie-break order. A full bucket can never contribute
                // another result, even if higher-ranked matches are found later.
                if matches[score].len() == limit {
                    continue;
                }
                let fields: BTreeMap<String, String> =
                    serde_json::from_str(&row.get::<_, String>(4)?)?;
                let paper = paper_from_row(row, &fields, false)?;
                if author.as_ref().is_some_and(|author| !paper.authors.iter().any(|name| name.to_lowercase().contains(author)))
                    || year.is_some_and(|year| !paper.date.as_deref().is_some_and(|date| {
                        date.split(|c: char| !c.is_ascii_digit()).any(|part| part.len() == 4 && part.parse() == Ok(year))
                    }))
                {
                    continue;
                }

                if score != words.len() {
                    let tags: String = row.get(5)?;
                    let haystack = format!(
                        "{title} {} {} {} {} {} {}",
                        paper.authors.join(" "),
                        paper.doi.as_deref().unwrap_or_default(),
                        paper.date.as_deref().unwrap_or_default(),
                        paper.journal.as_deref().unwrap_or_default(),
                        fields.get("abstractNote").map_or("", String::as_str),
                        tags
                    )
                    .to_lowercase();
                    if !words.iter().all(|word| haystack.contains(word)) {
                        continue;
                    }
                }
                matches[score].push(paper);
                if score == words.len() && matches[score].len() == limit {
                    break;
                }
            }
            Ok(matches.into_iter().rev().flatten().take(limit).collect())
        })
    }

    pub fn paper(&self, id: &str) -> Result<AgentPaperDetail> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            let mut query = tx.prepare(&format!("SELECT r.id,r.title,r.authors,r.kind,r.fields FROM refs r WHERE r.id=?1 AND {ALLOWED}"))?;
            let mut rows = query.query([id])?;
            let row = rows.next()?.ok_or_else(not_shared)?;
            let fields = serde_json::from_str(&row.get::<_, String>(4)?)?;
            let paper = paper_from_row(row, &fields, true)?;
            let mut query = tx.prepare(
                "SELECT m.collection_id FROM memberships m JOIN agent_collections g
                 ON g.collection_id=m.collection_id WHERE m.reference_id=?1 ORDER BY m.collection_id",
            )?;
            let collection_ids = query.query_map([id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
            let mut query = tx.prepare("SELECT id,title,digest IS NOT NULL FROM attachments WHERE reference_id=?1 ORDER BY title,id")?;
            let attachments = query.query_map([id], |row| Ok(AgentAttachment {
                id: row.get(0)?, title: clipped(&row.get::<_, String>(1)?, 500), pdf_available: row.get(2)?,
            }))?.collect::<rusqlite::Result<_>>()?;
            Ok(AgentPaperDetail { paper, collection_ids, attachments })
        })
    }

    pub fn prepare_arxiv_download(&self, paper: &str) -> Result<AgentArxivSource> {
        let library = Library { directory: self.directory.clone() };
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            arxiv_source(tx, &library, paper)
        })
    }

    pub fn attach_arxiv_pdf(&self, source: &AgentArxivSource, path: &Path) -> Result<(bool, String)> {
        let library = Library { directory: self.directory.clone() };
        crate::zotero::attach_agent_pdf(&library, source, path)
    }

    pub fn create_note(&self, paper: &str, title: &str, text: &str) -> Result<String> {
        let title = title.trim();
        let text = text.trim();
        if title.is_empty()
            || title.chars().count() > 200
            || text.is_empty()
            || text.chars().count() > 16_000
        {
            return Err(Error::Invalid(
                "Enter a title of 1–200 characters and note text of 1–16,000 characters.".into(),
            ));
        }

        // Open only an existing library. Recheck both permissions and membership under
        // the same write lock as insertion so a concurrent scope change cannot slip in.
        let mut connection = Connection::open_with_flags(
            self.directory.join("library.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        connection.busy_timeout(Duration::from_secs(3))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "trusted_schema", false)?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !note_creation_allowed(&tx)?
            || !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM agent_config WHERE singleton=1 AND enabled=1)",
                [],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(Error::Invalid(
                "Note creation is off. Enable Allow note creation in Prometheia’s Agent access settings.".into(),
            ));
        }
        require_paper(&tx, paper)?;
        let id = crate::reading::insert_note(&tx, "local:agent:", paper, None, title, text)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn annotations(
        &self,
        id: &str,
        note_offset: u32,
        highlight_offset: u32,
    ) -> Result<AgentAnnotations> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            require_paper(tx, id)?;
            let mut query = tx.prepare(
                "SELECT n.id,coalesce(e.title,n.title), e.plain_text,n.html,n.attachment_id
                 FROM notes n LEFT JOIN note_edits e ON e.note_id=n.id
                 WHERE n.reference_id=?1 AND coalesce(e.deleted,0)=0 ORDER BY n.id LIMIT 9 OFFSET ?2"
            )?;
            let mut notes = Vec::new();
            let mut rows = query.query(params![id, note_offset])?;
            while let Some(row) = rows.next()? {
                let text = if let Some(text) = row.get::<_, Option<String>>(2)? { text } else {
                    html2text::from_read(row.get_ref(3)?.as_str().map_err(rusqlite::Error::from)?.as_bytes(), 100)
                        .unwrap_or_else(|_| "[Could not decode note text]".into())
                };
                notes.push(AgentNote {
                    id: row.get(0)?, title: clipped(&row.get::<_, String>(1)?, 500),
                    truncated: text.chars().count() > 2000, text: clipped(&text, 2000), attachment_id: row.get(4)?,
                });
            }
            let mut query = tx.prepare(
                "SELECT n.id,n.attachment_id,n.kind,n.page_label,n.position,
                    coalesce(e.text,n.text),coalesce(e.comment,n.comment),coalesce(e.color,n.color)
                 FROM annotations n JOIN attachments a ON a.id=n.attachment_id
                 LEFT JOIN annotation_edits e ON e.annotation_id=n.id
                 WHERE a.reference_id=?1 AND n.kind IN (1,5) AND coalesce(e.deleted,0)=0
                 ORDER BY n.attachment_id,n.sort_index,n.id LIMIT 13 OFFSET ?2"
            )?;
            let mut rows = query.query(params![id, highlight_offset])?;
            let mut highlights = Vec::new();
            while let Some(row) = rows.next()? {
                let position: Value = serde_json::from_str(&row.get::<_, String>(4)?).unwrap_or_default();
                highlights.push(AgentHighlight {
                    id: row.get(0)?, attachment_id: row.get(1)?,
                    kind: if row.get::<_, i64>(2)? == 5 { "underline" } else { "highlight" }.into(),
                    page_label: row.get(3)?, page: position["pageIndex"].as_u64().and_then(|index| index.checked_add(1)),
                    text: clipped(&row.get::<_, String>(5)?, 1000), comment: clipped(&row.get::<_, String>(6)?, 1000),
                    color: row.get(7)?,
                });
            }
            let next_note_offset = (notes.len() > 8).then(|| note_offset.saturating_add(8));
            let next_highlight_offset = (highlights.len() > 12).then(|| highlight_offset.saturating_add(12));
            notes.truncate(8);
            highlights.truncate(12);
            Ok(AgentAnnotations { notes, highlights, next_note_offset, next_highlight_offset })
        })
    }

    pub fn note_text(&self, id: &str, offset: usize) -> Result<Value> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            let mut query = tx.prepare(&format!(
                "SELECT n.reference_id,coalesce(e.title,n.title),e.plain_text,n.html
                 FROM notes n JOIN refs r ON r.id=n.reference_id LEFT JOIN note_edits e ON e.note_id=n.id
                 WHERE n.id=?1 AND coalesce(e.deleted,0)=0 AND {ALLOWED}"
            ))?;
            let mut matched = query.query([id])?;
            let row = matched.next()?.ok_or_else(not_shared)?;
            let plain = row.get::<_, Option<String>>(2)?.unwrap_or_else(|| {
                row.get::<_, String>(3).ok().and_then(|html| html2text::from_read(html.as_bytes(),100).ok())
                    .unwrap_or_else(|| "[Could not decode note text]".into())
            });
            let total = plain.chars().count();
            let offset = offset.min(total);
            let text: String = plain.chars().skip(offset).take(4500).collect();
            let next = offset + text.chars().count();
            Ok(serde_json::json!({
                "paper_id": row.get::<_, String>(0)?, "note_id": id,
                "title": clipped(&row.get::<_, String>(1)?, 500), "text": text,
                "next_offset": (next < total).then_some(next),
            }))
        })
    }

    pub fn indexed_pdf_pages(&self, attachment: &str, digest: &str) -> Result<Option<Vec<String>>> {
        Ok(self.indexed_pdf_text(attachment, digest)?
            .and_then(|(pages, ocr)| (!ocr).then_some(pages)))
    }

    pub fn indexed_pdf_text(
        &self,
        attachment: &str,
        digest: &str,
    ) -> Result<Option<(Vec<String>, bool)>> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            require_attachment(tx, attachment, digest)?;
            crate::research::indexed_pages(tx, digest)
        })
    }

    pub fn indexed_page(&self, pdf: &ScopedPdf, page: u32) -> Result<Option<(String, u32, bool)>> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            require_attachment(tx, &pdf.attachment_id, &pdf.digest)?;
            if !has_pdf_index(tx)? {
                return Ok(None);
            }
            indexed_page(tx, &pdf.digest, page)
        })
    }

    /// Resolve authorized attachments and their indexed pages in a single read snapshot.
    pub fn lookup_pdf_pages(&self, requests: &[(&str, u32)]) -> Result<Vec<Result<ScopedPage>>> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            let indexed = has_pdf_index(tx)?;
            Ok(requests
                .iter()
                .map(|(attachment, page)| {
                    let pdf = self.scoped_pdf(tx, attachment)?;
                    let indexed = if indexed {
                        indexed_page(tx, &pdf.digest, *page)?
                    } else {
                        None
                    };
                    Ok(ScopedPage { pdf, indexed })
                })
                .collect())
        })
    }

    /// Recheck attachments before returning content that took time to extract.
    pub fn recheck_pdf_access(&self, attachments: &[(&str, &str)]) -> Result<Vec<Result<()>>> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            Ok(attachments
                .iter()
                .map(|(attachment, digest)| require_attachment(tx, attachment, digest))
                .collect())
        })
    }

    pub fn pdf(&self, attachment: &str) -> Result<ScopedPdf> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            self.scoped_pdf(tx, attachment)
        })
    }

    fn scoped_pdf(&self, tx: &Connection, attachment: &str) -> Result<ScopedPdf> {
        let record = tx
            .query_row(
                &format!(
                "SELECT r.id,r.title,a.digest FROM attachments a JOIN refs r ON a.reference_id=r.id
                 WHERE a.id=?1 AND {ALLOWED}"
            ),
                [attachment],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()?;
        let (paper_id, title, digest) = record.ok_or_else(not_shared)?;
        let digest = digest
            .filter(|digest| digest.len() == 64 && digest.bytes().all(|ch| ch.is_ascii_hexdigit()))
            .ok_or_else(|| Error::Invalid("This selected attachment has no local PDF.".into()))?;
        let root = self.directory.join("pdfs").canonicalize()?;
        let path = root.join(format!("{digest}.pdf")).canonicalize()?;
        if !path.starts_with(&root) || !path.is_file() {
            return Err(Error::Invalid(
                "This selected attachment has no local PDF.".into(),
            ));
        }
        Ok(ScopedPdf {
            paper_id,
            title: clipped(&title, 500),
            attachment_id: attachment.into(),
            digest,
            path,
            library_id: self.link_library_id()?,
        })
    }
}

fn has_pdf_index(db: &Connection) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='pdf_page_text')",
        [],
        |row| row.get(0),
    )?)
}

fn indexed_page(db: &Connection, digest: &str, page: u32) -> Result<Option<(String, u32, bool)>> {
    Ok(db
        .query_row(
            "SELECT p.text,i.pages,i.ocr FROM pdf_page_text p
         JOIN pdf_indexed i ON i.digest=p.digest WHERE pdf_page_text MATCH ?1 AND p.page=?2",
            params![format!(r#"digest: "{digest}""#), page],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?)
}

fn require_enabled(enabled: bool) -> Result<()> {
    if !enabled {
        return Err(Error::Invalid(
            "Agent access is off. Enable access to selected collections in Prometheia.".into(),
        ));
    }
    Ok(())
}

fn not_shared() -> Error {
    Error::Invalid("This item was not found in your shared collections.".into())
}

fn require_attachment(tx: &Transaction<'_>, attachment: &str, digest: &str) -> Result<()> {
    tx.query_row(
        &format!(
            "SELECT 1 FROM attachments a JOIN refs r ON a.reference_id=r.id
                  WHERE a.id=?1 AND a.digest=?2 AND {ALLOWED}"
        ),
        params![attachment, digest],
        |_| Ok(()),
    )
    .optional()?
    .ok_or_else(not_shared)
}

fn require_paper(tx: &Connection, id: &str) -> Result<()> {
    let allowed: bool = tx.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM refs r WHERE r.id=?1 AND {ALLOWED})"),
        [id],
        |row| row.get(0),
    )?;
    if allowed { Ok(()) } else { Err(not_shared()) }
}

fn paper_from_row(
    row: &rusqlite::Row<'_>,
    fields: &BTreeMap<String, String>,
    include_abstract: bool,
) -> Result<AgentPaper> {
    let field = |key| fields.get(key).map(|value| clipped(value, 500));
    Ok(AgentPaper {
        id: row.get(0)?,
        title: clipped(&row.get::<_, String>(1)?, 500),
        authors: serde_json::from_str(&row.get::<_, String>(2)?)?,
        kind: row.get(3)?,
        date: field("date"),
        doi: field("DOI"),
        journal: field("publicationTitle").or_else(|| field("bookTitle")),
        abstract_text: if include_abstract {
            fields.get("abstractNote").map(|value| clipped(value, 4000))
        } else {
            None
        },
    })
}

pub fn clipped(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

pub(crate) fn latest_note(connection: &Connection) -> Result<Option<String>> {
    Ok(connection
        .query_row(
            "SELECT id FROM notes WHERE id GLOB 'local:agent:*' ORDER BY rowid DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?)
}

pub(crate) fn latest_pdf_download(connection: &Connection) -> Result<Option<String>> {
    Ok(connection.query_row(
        "SELECT revision FROM agent_pdf_activity WHERE singleton=1",
        [], |row| row.get(0),
    ).optional()?)
}
