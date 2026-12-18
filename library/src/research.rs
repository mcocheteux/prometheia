use crate::{Error, Library, Result, query_all};
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Research {
    pub inbox: Vec<String>,
    pub merged: BTreeMap<String, String>,
    pub searches: Vec<SavedSearch>,
    pub projects: Vec<Project>,
    pub proposal_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearch {
    id: i64,
    name: String,
    query: String,
    pdf: bool,
    collection: Option<String>,
    match_mode: PdfMatchMode,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfMatchMode {
    #[default]
    All,
    Any,
    Near,
    Phrase,
}

impl PdfMatchMode {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "any" => Some(Self::Any),
            "near" => Some(Self::Near),
            "phrase" => Some(Self::Phrase),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Any => "any",
            Self::Near => "near",
            Self::Phrase => "phrase",
        }
    }

    pub(crate) fn expression(self, quoted_clauses: &[String]) -> String {
        let terms = match self {
            Self::All => quoted_clauses.join(" AND "),
            Self::Any => quoted_clauses.join(" OR "),
            Self::Near => format!("NEAR({}, 16)", quoted_clauses.join(" ")),
            Self::Phrase => quoted_clauses.join(" "),
        };
        format!("text: ({terms})")
    }
}

#[derive(Serialize)]
pub struct Project {
    id: i64,
    name: String,
    folder: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub attachment: String,
    pub page: u32,
}

#[derive(Serialize, Deserialize)]
pub struct Clip {
    #[serde(flatten)]
    pub source: Source,
    pub rects: Vec<[f64; 4]>,
    pub text: String,
    pub image: String,
}

#[derive(Serialize, Deserialize)]
pub struct Evidence {
    #[serde(flatten)]
    pub source: Source,
    pub method: String,
    pub sample: String,
    pub finding: String,
    pub limitation: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContent {
    pub clips: Vec<(i64, Clip)>,
    pub evidence: Vec<(i64, Evidence)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfHit {
    pub attachment: String,
    pub title: String,
    pub page: u32,
    pub excerpt: String,
    pub ocr: bool,
    pub paper_position: u32,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfIndexStatus {
    available: usize,
    indexed: usize,
    pending: usize,
    without_text: usize,
    failures: Vec<PdfIndexFailure>,
}

#[derive(Serialize)]
struct PdfIndexFailure {
    attachment: String,
    title: String,
    filename: String,
    reason: String,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSearchPage {
    pub hits: Vec<PdfHit>,
    pub has_more: bool,
}

const PDF_SCOPE: &str = "WITH keepers AS MATERIALIZED (
    SELECT DISTINCT coalesce(m.keeper, c.reference_id) AS id
    FROM memberships c LEFT JOIN merged_refs m ON m.alias=c.reference_id
    WHERE c.collection_id=:collection
), collection_refs AS MATERIALIZED (
    SELECT id FROM keepers
    UNION ALL SELECT m.alias FROM merged_refs m JOIN keepers k ON k.id=m.keeper
), eligible AS MATERIALIZED (
    SELECT digest,min(id) AS attachment FROM attachments
    WHERE digest IS NOT NULL AND (:collection IS NULL OR reference_id IN (SELECT id FROM collection_refs))
    GROUP BY digest
)";

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Capture {
    pub title: String,
    pub authors: Vec<String>,
    pub date: String,
    pub doi: String,
    pub journal: String,
    pub abstract_note: String,
    pub volume: String,
    pub issue: String,
    pub pages: String,
    pub url: String,
    pub collection: Option<String>,
    pub pdf: Option<PathBuf>,
}

pub fn normalize_doi(value: &str) -> String {
    let value = value.trim().to_ascii_lowercase();
    [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
        "doi:",
    ]
    .iter()
    .find_map(|prefix| value.strip_prefix(prefix))
    .unwrap_or(&value)
    .trim()
    .into()
}

pub(crate) fn insert_search(
    db: &rusqlite::Connection, name: &str, query: &str, pdf: bool, collection: Option<&str>, match_mode: PdfMatchMode,
) -> Result<()> {
    db.execute(
        "INSERT INTO saved_searches (name,query,pdf) VALUES (?1,?2,?3)",
        params![name.trim(), query.trim(), pdf],
    )?;
    let search_id = db.last_insert_rowid();
    if let Some(collection) = collection {
        let added = db.execute(
            "INSERT INTO saved_pdf_search_collections (search_id,collection_id)
             SELECT ?1,id FROM collections WHERE id=?2",
            params![search_id, collection],
        )?;
        if added == 0 {
            return Err(Error::Invalid(
                "Choose a collection that is still in the library.".into(),
            ));
        }
    }
    if match_mode != PdfMatchMode::All {
        db.execute(
            "INSERT INTO saved_pdf_search_modes (search_id,mode) VALUES (?1,?2)",
            params![search_id, match_mode.as_str()],
        )?;
    }
    Ok(())
}

pub(crate) fn insert_project(db: &rusqlite::Connection, name: &str) -> Result<i64> {
    Ok(db.query_row("INSERT INTO research_projects (name) VALUES (?1) RETURNING id", [name], |row| row.get(0))?)
}

pub(crate) fn insert_evidence(db: &rusqlite::Connection, project: i64, row: &Evidence) -> Result<()> {
    db.execute("INSERT INTO evidence_rows (attachment,page,method,sample,finding,limitation,project_id) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![row.source.attachment,row.source.page,row.method,row.sample,row.finding,row.limitation,project])?;
    Ok(())
}

impl Library {
    pub fn research(&self) -> Result<Research> {
        let db = self.connect()?;
        Ok(Research {
            proposal_count: crate::agent::project_proposal_count(&db)?,
            inbox: query_all(&db, "SELECT reference_id FROM reading_inbox", |r| r.get(0))?,
            merged: query_all(&db, "SELECT alias, keeper FROM merged_refs", |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .into_iter()
            .collect(),
            searches: query_all(
                &db,
                "SELECT s.id,s.name,s.query,s.pdf,c.collection_id,coalesce(m.mode,'all')
                 FROM saved_searches s
                 LEFT JOIN saved_pdf_search_collections c ON c.search_id=s.id
                 LEFT JOIN saved_pdf_search_modes m ON m.search_id=s.id ORDER BY s.name,s.id",
                |r| {
                    Ok(SavedSearch {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        query: r.get(2)?,
                        pdf: r.get(3)?,
                        collection: r.get(4)?,
                        match_mode: PdfMatchMode::parse(&r.get::<_, String>(5)?).unwrap_or_default(),
                    })
                },
            )?,
            projects: query_all(
                &db,
                "SELECT p.id,p.name,f.collection_id FROM research_projects p
                 LEFT JOIN research_project_folders f ON f.project_id=p.id ORDER BY p.name,p.id",
                |r| {
                    Ok(Project {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        folder: r.get(2)?,
                    })
                },
            )?,
        })
    }

    pub fn finish_inbox(&self, reference: &str) -> Result<()> {
        self.connect()?.execute("DELETE FROM reading_inbox WHERE reference_id=?1 OR reference_id IN (SELECT alias FROM merged_refs WHERE keeper=?1)", [reference])?;
        Ok(())
    }

    pub fn save_search(&self, name: &str, query: &str, pdf: bool) -> Result<()> {
        self.save_search_in(name, query, pdf, None)
    }

    pub fn save_search_in(
        &self,
        name: &str,
        query: &str,
        pdf: bool,
        collection: Option<&str>,
    ) -> Result<()> {
        self.save_search_with_mode(name, query, pdf, collection, PdfMatchMode::All)
    }

    pub fn save_search_with_mode(
        &self,
        name: &str,
        query: &str,
        pdf: bool,
        collection: Option<&str>,
        match_mode: PdfMatchMode,
    ) -> Result<()> {
        if name.trim().is_empty() || query.trim().is_empty() {
            return Err(Error::Invalid("Enter a name and a search query.".into()));
        }
        if !pdf && (collection.is_some() || match_mode != PdfMatchMode::All) {
            return Err(Error::Invalid(
                "Choose PDF search to save a collection scope or match mode.".into(),
            ));
        }
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        insert_search(&tx, name.trim(), query.trim(), pdf, collection, match_mode)?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_search(&self, id: i64) -> Result<()> {
        self.connect()?
            .execute("DELETE FROM saved_searches WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn merge_refs(&self, keeper: &str, alias: &str) -> Result<()> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        merge_reference_pair(&tx, keeper, alias)?;
        tx.commit()?;
        Ok(())
    }

    pub fn merge_refs_batch(&self, pairs: &[(String, String)]) -> Result<()> {
        let keepers: HashSet<_> = pairs.iter().map(|(keeper, _)| keeper).collect();
        let mut aliases = HashSet::new();
        if pairs.iter().any(|(_, alias)| keepers.contains(alias) || !aliases.insert(alias)) {
            return Err(Error::Invalid("This merge plan contains overlapping groups.".into()));
        }
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (keeper, alias) in pairs {
            merge_reference_pair(&tx, keeper, alias)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create_project(&self, name: &str) -> Result<i64> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("Enter a project name.".into()));
        }
        insert_project(&self.connect()?, name.trim())
    }

    pub fn set_project_folder(&self, project: i64, folder: Option<&str>) -> Result<()> {
        let db = self.connect()?;
        if let Some(folder) = folder {
            let linked = db.execute(
                "INSERT INTO research_project_folders (project_id,collection_id)
                 SELECT p.id,c.id FROM research_projects p, collections c WHERE p.id=?1 AND c.id=?2
                 ON CONFLICT(project_id) DO UPDATE SET collection_id=excluded.collection_id",
                params![project, folder],
            )?;
            if linked == 0 {
                return Err(Error::Invalid("This project or folder is no longer available.".into()));
            }
        } else {
            db.execute("DELETE FROM research_project_folders WHERE project_id=?1", [project])?;
        }
        Ok(())
    }

    pub fn rename_project(&self, project: i64, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Invalid("Enter a project name.".into()));
        }
        let updated = self.connect()?.execute(
            "UPDATE research_projects SET name=?1 WHERE id=?2",
            params![name, project],
        )?;
        if updated == 0 {
            return Err(Error::Invalid("This project is no longer available.".into()));
        }
        Ok(())
    }

    pub fn delete_project(&self, project: i64) -> Result<()> {
        // The foreign keys cascade to clips and evidence, leaving source attachments intact.
        self.connect()?.execute("DELETE FROM research_projects WHERE id=?1", [project])?;
        Ok(())
    }

    pub fn project(&self, id: i64) -> Result<ProjectContent> {
        let db = self.connect()?;
        let mut clips = db.prepare("SELECT id,attachment,page,rects,text,image FROM research_clips WHERE project_id=?1 ORDER BY id DESC")?;
        let clips = clips
            .query_map([id], |r| {
                let rects: String = r.get(3)?;
                Ok((
                    r.get(0)?,
                    Clip {
                        source: Source {
                            attachment: r.get(1)?,
                            page: r.get(2)?,
                        },
                        rects: serde_json::from_str(&rects).unwrap_or_default(),
                        text: r.get(4)?,
                        image: r.get(5)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut evidence = db.prepare("SELECT id,attachment,page,method,sample,finding,limitation FROM evidence_rows WHERE project_id=?1 ORDER BY id")?;
        let evidence = evidence
            .query_map([id], |r| {
                Ok((
                    r.get(0)?,
                    Evidence {
                        source: Source {
                            attachment: r.get(1)?,
                            page: r.get(2)?,
                        },
                        method: r.get(3)?,
                        sample: r.get(4)?,
                        finding: r.get(5)?,
                        limitation: r.get(6)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ProjectContent { clips, evidence })
    }

    pub fn add_clip(&self, project: i64, clip: Clip) -> Result<()> {
        if clip.source.page == 0
            || clip.rects.is_empty()
            || clip.rects.len() > 256
            || clip
                .rects
                .iter()
                .flatten()
                .any(|coordinate| !coordinate.is_finite())
            || clip
                .rects
                .iter()
                .any(|[x1, y1, x2, y2]| x2 <= x1 || y2 <= y1)
            || (clip.text.trim().is_empty() && clip.image.is_empty())
            || clip.text.len() > 100_000
            || clip.image.len() > 4_000_000
            || (!clip.image.is_empty() && !clip.image.starts_with("data:image/jpeg;base64,"))
        {
            return Err(Error::Invalid(
                "Choose a passage or a smaller region in a PDF.".into(),
            ));
        }
        self.connect()?.execute("INSERT INTO research_clips (project_id,attachment,page,rects,text,image) VALUES (?1,?2,?3,?4,?5,?6)",
            params![project,clip.source.attachment,clip.source.page,serde_json::to_string(&clip.rects)?,clip.text,clip.image])?;
        Ok(())
    }

    pub fn remove_clip(&self, project: i64, id: i64) -> Result<()> {
        self.connect()?.execute(
            "DELETE FROM research_clips WHERE project_id=?1 AND id=?2",
            params![project, id],
        )?;
        Ok(())
    }

    pub fn write_evidence(&self, project: i64, id: Option<i64>, row: Evidence) -> Result<()> {
        if row.source.page == 0
            || row.finding.trim().is_empty()
            || [&row.method, &row.sample, &row.finding, &row.limitation]
                .iter()
                .any(|value| value.len() > 16_000)
        {
            return Err(Error::Invalid(
                "Choose a PDF page and enter a finding.".into(),
            ));
        }
        let db = self.connect()?;
        let known_pages: Option<usize> = db.query_row(
            "SELECT i.pages FROM attachments a JOIN pdf_indexed i ON i.digest=a.digest WHERE a.id=?1",
            [&row.source.attachment], |r| r.get(0)
        ).optional()?;
        if known_pages.is_some_and(|pages| row.source.page as usize > pages) {
            return Err(Error::Invalid(
                "This page is beyond the end of the source PDF.".into(),
            ));
        }
        if let Some(id) = id {
            db.execute("UPDATE evidence_rows SET attachment=?1,page=?2,method=?3,sample=?4,finding=?5,limitation=?6 WHERE project_id=?7 AND id=?8",
                params![row.source.attachment,row.source.page,row.method,row.sample,row.finding,row.limitation,project,id])?;
        } else {
            insert_evidence(&db, project, &row)?;
        }
        Ok(())
    }

    pub fn remove_evidence(&self, project: i64, id: i64) -> Result<()> {
        self.connect()?.execute(
            "DELETE FROM evidence_rows WHERE project_id=?1 AND id=?2",
            params![project, id],
        )?;
        Ok(())
    }

    pub fn capture(&self, capture: Capture) -> Result<String> {
        crate::zotero::capture(self, capture)
    }

    pub fn pending_pdf_index(&self) -> Result<Vec<String>> {
        self.pdf_index_queue(true)
    }

    pub fn pdf_index_queue(&self, retry: bool) -> Result<Vec<String>> {
        let db = self.connect()?;
        let mut statement = db.prepare(
            "SELECT min(a.id),a.digest FROM attachments a
             LEFT JOIN pdf_indexed i ON i.digest=a.digest
             LEFT JOIN pdf_index_failures f ON f.digest=a.digest
             WHERE a.digest IS NOT NULL AND i.digest IS NULL AND (?1 OR f.digest IS NULL)
             GROUP BY a.digest ORDER BY min(a.id)",
        )?;
        let pending = statement.query_map(
            [retry],
            |r| Ok((r.get(0)?, r.get::<_, String>(1)?)),
        )?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(pending
            .into_iter()
            .filter_map(|(id, digest)| self.available_pdf(&digest).map(|_| id))
            .collect())
    }

    pub fn pdf_index_status(&self, collection: Option<&str>) -> Result<PdfIndexStatus> {
        let db = self.connect()?;
        let mut statement = db.prepare(&format!(
            "{PDF_SCOPE}
             SELECT a.id, e.digest, i.digest IS NOT NULL, coalesce(keeper.title,r.title),
                    a.filename, f.reason,
                    CASE WHEN i.digest IS NOT NULL THEN NOT EXISTS (
                        SELECT 1 FROM pdf_page_text
                        WHERE pdf_page_text MATCH ('digest: \"' || e.digest || '\"')
                          AND trim(text) <> ''
                    ) ELSE 0 END
             FROM eligible e JOIN attachments a ON a.id=e.attachment
             JOIN refs r ON r.id=a.reference_id
             LEFT JOIN merged_refs m ON m.alias=r.id
             LEFT JOIN refs keeper ON keeper.id=m.keeper
             LEFT JOIN pdf_indexed i ON i.digest=e.digest
             LEFT JOIN pdf_index_failures f ON f.digest=e.digest
             ORDER BY coalesce(keeper.title,r.title), a.id",
        ))?;
        let mut status = PdfIndexStatus::default();
        let mut rows = statement.query(rusqlite::named_params! { ":collection": collection })?;
        while let Some(row) = rows.next()? {
            let digest: String = row.get(1)?;
            if self.available_pdf(&digest).is_none() {
                continue;
            }
            status.available += 1;
            if row.get::<_, bool>(2)? {
                status.indexed += 1;
                status.without_text += usize::from(row.get::<_, bool>(6)?);
            } else if let Some(reason) = row.get(5)? {
                status.failures.push(PdfIndexFailure {
                    attachment: row.get(0)?,
                    title: row.get(3)?,
                    filename: row.get(4)?,
                    reason,
                });
            } else {
                status.pending += 1;
            }
        }
        Ok(status)
    }

    pub fn record_pdf_index_failures(&self, failures: &[(String, String)]) -> Result<()> {
        if failures.is_empty() {
            return Ok(());
        }
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut statement = tx.prepare(
                "INSERT INTO pdf_index_failures(digest,reason)
                 SELECT ?1,?2 WHERE NOT EXISTS (SELECT 1 FROM pdf_indexed WHERE digest=?1)
                 ON CONFLICT(digest) DO UPDATE SET reason=excluded.reason",
            )?;
            for (digest, reason) in failures {
                statement.execute(params![digest, reason])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn pdf_source(&self, attachment: &str) -> Result<(String, PathBuf)> {
        let digest: Option<String> = self
            .connect()?
            .query_row(
                "SELECT digest FROM attachments WHERE id=?1",
                [attachment],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        digest
            .and_then(|digest| self.available_pdf(&digest).map(|path| (digest, path)))
            .ok_or_else(|| Error::Invalid("The PDF is unavailable on this device.".into()))
    }

    pub fn index_pdf(&self, digest: &str, pages: &[String], ocr: bool) -> Result<()> {
        let mut db = self.connect()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !ocr
            && tx
                .query_row(
                    "SELECT ocr FROM pdf_indexed WHERE digest=?1",
                    [digest],
                    |r| r.get::<_, bool>(0),
                )
                .optional()?
                == Some(true)
        {
            return Ok(());
        }
        tx.execute(
            "DELETE FROM pdf_page_text WHERE pdf_page_text MATCH ?1",
            [format!(r#"digest: "{digest}""#)],
        )?;
        {
            let mut statement =
                tx.prepare("INSERT INTO pdf_page_text(digest,page,text) VALUES (?1,?2,?3)")?;
            for (page, text) in pages.iter().enumerate() {
                statement.execute(params![digest, page + 1, text])?;
            }
        }
        tx.execute(
            "INSERT INTO pdf_indexed(digest,pages,ocr) VALUES (?1,?2,?3)
            ON CONFLICT(digest) DO UPDATE SET pages=excluded.pages,ocr=excluded.ocr",
            params![digest, pages.len(), ocr],
        )?;
        tx.execute("DELETE FROM pdf_index_failures WHERE digest=?1", [digest])?;
        tx.commit()?;
        Ok(())
    }

    /// Index documents that still need text, leaving any existing OCR or text intact.
    pub fn index_new_pdfs(&self, documents: &[(String, Vec<String>)]) -> Result<Vec<bool>> {
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut indexed = Vec::with_capacity(documents.len());
        {
            let mut document = tx.prepare(
                "INSERT INTO pdf_indexed(digest,pages,ocr) VALUES (?1,?2,0)
                 ON CONFLICT(digest) DO NOTHING",
            )?;
            let mut page =
                tx.prepare("INSERT INTO pdf_page_text(digest,page,text) VALUES (?1,?2,?3)")?;
            let mut clear_failure = tx.prepare("DELETE FROM pdf_index_failures WHERE digest=?1")?;
            for (digest, pages) in documents {
                let added = document.execute(params![digest, pages.len()])? != 0;
                clear_failure.execute([digest])?;
                if added {
                    for (number, text) in pages.iter().enumerate() {
                        page.execute(params![digest, number + 1, text])?;
                    }
                }
                indexed.push(added);
            }
        }
        tx.commit()?;
        Ok(indexed)
    }

    pub fn search_pdf_index(&self, query: &str) -> Result<Vec<PdfHit>> {
        self.search_pdf_index_in(query, None)
    }

    pub fn search_pdf_index_in(
        &self,
        query: &str,
        collection: Option<&str>,
    ) -> Result<Vec<PdfHit>> {
        self.search_pdf_index_with_mode(query, collection, PdfMatchMode::All)
    }

    pub fn search_pdf_index_with_mode(
        &self,
        query: &str,
        collection: Option<&str>,
        match_mode: PdfMatchMode,
    ) -> Result<Vec<PdfHit>> {
        self.pdf_hits(query, collection, match_mode, 120, 0)
    }

    pub fn search_pdf_page(
        &self,
        query: &str,
        collection: Option<&str>,
        match_mode: PdfMatchMode,
        offset: usize,
    ) -> Result<PdfSearchPage> {
        const PAGE_SIZE: usize = 40;
        let mut hits = self.pdf_hits(query, collection, match_mode, PAGE_SIZE + 1, offset)?;
        let has_more = hits.len() > PAGE_SIZE;
        hits.truncate(PAGE_SIZE);
        Ok(PdfSearchPage { hits, has_more })
    }

    fn pdf_hits(
        &self,
        query: &str,
        collection: Option<&str>,
        match_mode: PdfMatchMode,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<PdfHit>> {
        let Some(expression) = desktop_pdf_expression(query, match_mode) else {
            return Ok(Vec::new());
        };
        let db = self.connect()?;
        // Generate excerpts only for the selected pages, after ranking one match per paper first.
        let mut statement = db.prepare(&format!(
            "{PDF_SCOPE}, matching AS MATERIALIZED (
                SELECT a.id AS attachment, coalesce(m.keeper,r.id) AS paper,
                       coalesce(primary_item.title,r.title) AS title, p.page, p.rowid AS text_rowid,
                       i.ocr, bm25(pdf_page_text) AS score
                FROM pdf_page_text p JOIN eligible e ON e.digest=p.digest
                JOIN attachments a ON a.id=e.attachment
                JOIN pdf_indexed i ON i.digest=p.digest
                JOIN refs r ON r.id=a.reference_id
                LEFT JOIN merged_refs m ON m.alias=r.id
                LEFT JOIN refs primary_item ON primary_item.id=m.keeper
                WHERE pdf_page_text MATCH :query
            ), ranked AS (
                SELECT *, row_number() OVER (PARTITION BY paper ORDER BY score,attachment,page) AS paper_position
                FROM matching
            ), selected AS MATERIALIZED (
                SELECT * FROM ranked ORDER BY paper_position,score,title,attachment,page
                LIMIT :limit OFFSET :offset
            )
            SELECT s.attachment,s.title,s.page,snippet(pdf_page_text,2,'','',' … ',24),s.ocr,s.paper_position
            FROM pdf_page_text p CROSS JOIN selected s ON s.text_rowid=p.rowid
            WHERE pdf_page_text MATCH :query
            ORDER BY s.paper_position,s.score,s.title,s.attachment,s.page",
        ))?;
        Ok(statement
            .query_map(rusqlite::named_params! {
                ":query": expression,
                ":collection": collection,
                ":limit": limit,
                ":offset": offset,
            }, |r| {
                Ok(PdfHit {
                    attachment: r.get(0)?,
                    title: r.get(1)?,
                    page: r.get(2)?,
                    excerpt: r.get(3)?,
                    ocr: r.get(4)?,
                    paper_position: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }
}

fn merge_reference_pair(tx: &Transaction<'_>, keeper: &str, alias: &str) -> Result<()> {
    let visible: usize = tx.query_row(
        "SELECT count(*) FROM refs WHERE id IN (?1,?2) AND id NOT IN (SELECT alias FROM merged_refs)",
        params![keeper, alias],
        |r| r.get(0),
    )?;
    if keeper == alias || visible != 2 {
        return Err(Error::Invalid(
            "Choose two separate references from the library.".into(),
        ));
    }
    tx.execute(
        "UPDATE merged_refs SET keeper=?1 WHERE keeper=?2",
        params![keeper, alias],
    )?;
    tx.execute(
        "INSERT INTO merged_refs (alias,keeper) VALUES (?1,?2)",
        params![alias, keeper],
    )?;
    Ok(())
}

fn desktop_pdf_expression(query: &str, match_mode: PdfMatchMode) -> Option<String> {
    if match_mode == PdfMatchMode::Phrase {
        return query.chars().any(char::is_alphanumeric).then(|| {
            let phrase = query.replace('"', "\"\"");
            match_mode.expression(&[format!("\"{phrase}\"")])
        });
    }
    let clauses = query
        .split('"')
        .enumerate()
        .flat_map(|(index, part)| {
            let phrase = (index % 2 != 0).then_some(part.trim());
            let words = if phrase.is_none() { part } else { "" };
            phrase.into_iter().chain(words.split_whitespace())
        })
        .filter(|clause| clause.chars().any(char::is_alphanumeric))
        .take(16)
        .map(|clause| format!("\"{clause}\""))
        .collect::<Vec<_>>();
    (!clauses.is_empty()).then(|| match_mode.expression(&clauses))
}

pub(crate) fn indexed_pages(
    db: &rusqlite::Connection,
    digest: &str,
) -> Result<Option<(Vec<String>, bool)>> {
    if db
        .query_row(
            "SELECT 1 FROM sqlite_schema WHERE name='pdf_indexed'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_none()
    {
        return Ok(None);
    }
    let ocr = db
        .query_row(
            "SELECT ocr FROM pdf_indexed WHERE digest=?1",
            [digest],
            |row| row.get::<_, bool>(0),
        )
        .optional()?;
    let Some(ocr) = ocr else {
        return Ok(None);
    };
    let mut statement =
        db.prepare("SELECT text FROM pdf_page_text WHERE pdf_page_text MATCH ?1 ORDER BY page")?;
    let pages = statement
        .query_map([format!(r#"digest: "{digest}""#)], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some((pages, ocr)))
}

pub(crate) fn source_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

pub(crate) fn find_doi(db: &rusqlite::Connection, doi: &str) -> Result<Option<String>> {
    if doi.is_empty() {
        return Ok(None);
    }
    let mut statement = db.prepare("SELECT id,coalesce(json_extract(fields,'$.DOI'),'') FROM refs WHERE kind NOT IN ('note','attachment') ORDER BY id")?;
    for row in statement.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (id, value) = row?;
        if normalize_doi(&value) == doi {
            return Ok(Some(id));
        }
    }
    Ok(None)
}
