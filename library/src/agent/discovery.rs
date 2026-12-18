use super::author_names::author_labels;
use super::citations::citation_records;
use super::groups::{
    EvidenceGroup, Kind, ResearchGroupRef, evidence_groups, group_paper_ids, topic_phrases,
    topic_word, visit_topic_phrases,
};
use super::{
    AgentLibrary, AgentPaper, clipped, has_pdf_index, not_shared, paper_from_row, require_enabled,
};
use crate::{Error, PdfMatchMode, Result};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const DEFAULT_PAGES_PER_PAPER: u32 = 2;

const DESKTOP_SCOPE: &str =
    "?1 IS NULL AND NOT EXISTS (SELECT 1 FROM merged_refs WHERE alias=r.id)";

pub(super) const SHARED_PAPERS: &str = "
    SELECT m.reference_id FROM agent_collections g
    CROSS JOIN memberships m ON m.collection_id=g.collection_id
    WHERE (?1 IS NULL OR g.collection_id=?1)";

#[derive(Serialize)]
pub struct LibraryPassages {
    indexed_pdfs: usize,
    shared_pdfs: usize,
    returned_papers: usize,
    next_offset: Option<u32>,
    passages: Vec<LibraryPassage>,
}

#[derive(Default)]
pub struct PassageSearch<'a> {
    pub query: &'a str,
    pub alternatives: &'a [String],
    pub collection: Option<&'a str>,
    pub paper_ids: Option<&'a [String]>,
    pub group: Option<ResearchGroupRef<'a>>,
    pub neighborhood: Option<PaperNeighborhood<'a>>,
    pub match_mode: Option<&'a str>,
    pub order: Option<&'a str>,
    pub pages_per_paper: Option<u32>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

pub struct PaperNeighborhood<'a> {
    pub paper_id: &'a str,
    pub connection: Option<&'a str>,
    pub limit: Option<u32>,
}

#[derive(Default)]
pub struct PassageFilter<'a> {
    pub collection: Option<&'a str>,
    pub paper_ids: Option<&'a [String]>,
    pub group: Option<&'a ResearchGroupRef<'a>>,
    pub neighborhood: Option<&'a PaperNeighborhood<'a>>,
}

pub struct EvidenceQuery<'a> {
    pub query: &'a str,
    pub alternatives: &'a [String],
    pub match_mode: Option<&'a str>,
}

#[derive(Serialize)]
pub struct EvidenceBatch {
    indexed_pdfs: usize,
    shared_pdfs: usize,
    results: Vec<EvidenceResult>,
    bibliography: Vec<serde_json::Value>,
    sources: Vec<EvidenceSource>,
    related_groups: Vec<EvidenceGroup>,
}

#[derive(Serialize)]
struct EvidenceSource {
    paper_id: String,
    attachment_id: String,
    page: u32,
    citation: String,
    source_url: String,
    doi_url: Option<String>,
    query_indices: Vec<usize>,
}

#[derive(Serialize)]
struct EvidenceResult {
    query: String,
    returned_papers: usize,
    next_offset: Option<u32>,
    passages: Vec<LibraryPassage>,
}

#[derive(Serialize)]
struct LibraryPassage {
    paper: AgentPaper,
    attachment_id: String,
    page: u32,
    excerpt: String,
    ocr: bool,
    citation: String,
    source_url: String,
    doi_url: Option<String>,
}

#[derive(Serialize)]
pub struct CitationMap {
    pub papers: Vec<CitationMapPaper>,
    pub edges: Vec<CitationMapEdge>,
    pub indexed_papers: usize,
}

#[derive(Serialize)]
pub struct CitationMapPaper {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub doi: Option<String>,
}

#[derive(Serialize)]
pub struct CitationMapEdge {
    pub from: String,
    pub to: String,
    pub attachment_id: String,
    pub page: u32,
}

#[derive(Serialize)]
pub struct PaperGraph {
    seed_id: String,
    papers: Vec<AgentPaper>,
    edges: Vec<PaperEdge>,
    groups: Vec<PaperGroup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    doi_scan_limited: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_pdf_indexed: Option<bool>,
}

#[derive(Serialize)]
struct PaperGroup {
    kind: &'static str,
    label: String,
    paper_ids: Vec<String>,
}

#[derive(Serialize)]
struct PaperEdge {
    from: String,
    to: String,
    shared_authors: Vec<String>,
    shared_tags: Vec<String>,
    shared_terms: Vec<String>,
    shared_topics: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    doi_mention: Option<DoiMention>,
}

#[derive(Serialize)]
struct DoiMention {
    doi: String,
    attachment_id: String,
    page: u32,
    excerpt: String,
    source_url: String,
    ocr: bool,
}

pub(super) fn page_source(attachment: &str, page: u32, library_id: Option<&str>) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    serializer.append_pair("attachment", attachment);
    if let Some(library_id) = library_id {
        serializer.append_pair("library", library_id);
    }
    let params = serializer
        .append_pair("page", &page.to_string())
        .finish()
        .replace('+', "%20");
    format!("prometheia://open?{params}")
}

fn paper_from_metadata(row: &rusqlite::Row<'_>) -> Result<AgentPaper> {
    let fields = serde_json::from_str(&row.get::<_, String>(4)?)?;
    paper_from_row(row, &fields, false)
}

impl AgentLibrary {
    pub fn search_library_passages(
        &self,
        query: &str,
        collection: Option<&str>,
        paper_ids: Option<&[String]>,
        group: Option<ResearchGroupRef<'_>>,
        limit: u32,
    ) -> Result<LibraryPassages> {
        self.search_passages(PassageSearch {
            query,
            collection,
            paper_ids,
            group,
            limit: Some(limit),
            ..PassageSearch::default()
        })
    }

    pub fn search_passages(&self, search: PassageSearch<'_>) -> Result<LibraryPassages> {
        let expression = search_expression(search.query, search.alternatives, search.match_mode)?;
        let order = passage_order(search.order)?;
        let pages_per_paper = search.pages_per_paper.unwrap_or(DEFAULT_PAGES_PER_PAPER);
        if !(1..=25).contains(&pages_per_paper) {
            return Err(Error::Invalid(
                "Choose between one and 25 pages per paper.".into(),
            ));
        }
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            let scope = PassageScope::new(
                tx,
                PassageFilter {
                    collection: search.collection,
                    paper_ids: search.paper_ids,
                    group: search.group.as_ref(),
                    neighborhood: search.neighborhood.as_ref(),
                },
                self.link_library_id()?,
            )?;
            scope.find(
                tx,
                &expression,
                order,
                search.limit.unwrap_or(12).clamp(1, 25),
                search.offset.unwrap_or(0),
                pages_per_paper,
            )
        })
    }

    pub fn collect_evidence(
        &self,
        queries: &[EvidenceQuery<'_>],
        scope: PassageFilter<'_>,
        limit: u32,
    ) -> Result<EvidenceBatch> {
        if queries.is_empty() || queries.len() > 6 {
            return Err(Error::Invalid(
                "Choose between one and six evidence queries.".into(),
            ));
        }
        if !(1..=4).contains(&limit) {
            return Err(Error::Invalid(
                "Choose between one and four passages per query.".into(),
            ));
        }
        let expressions = queries
            .iter()
            .map(|query| search_expression(query.query, query.alternatives, query.match_mode))
            .collect::<Result<Vec<_>>>()?;
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            let scope = PassageScope::new(tx, scope, self.link_library_id()?)?;
            let mut results = Vec::with_capacity(queries.len());
            let mut seen = BTreeSet::new();
            let mut papers = Vec::new();
            let mut sources: Vec<EvidenceSource> = Vec::new();
            let mut source_positions = BTreeMap::new();
            for (query_index, (query, expression)) in queries.iter().zip(expressions).enumerate() {
                let hits = scope.find(
                    tx,
                    &expression,
                    PassageOrder::Papers,
                    limit,
                    0,
                    DEFAULT_PAGES_PER_PAPER,
                )?;
                for hit in &hits.passages {
                    if seen.insert(hit.paper.id.clone()) {
                        papers.push(hit.paper.id.clone());
                    }
                    let position = source_positions
                        .entry((hit.attachment_id.clone(), hit.page))
                        .or_insert_with(|| {
                            let position = sources.len();
                            sources.push(EvidenceSource {
                                paper_id: hit.paper.id.clone(),
                                attachment_id: hit.attachment_id.clone(),
                                page: hit.page,
                                citation: hit.citation.clone(),
                                source_url: hit.source_url.clone(),
                                doi_url: hit.doi_url.clone(),
                                query_indices: Vec::new(),
                            });
                            position
                        });
                    sources[*position].query_indices.push(query_index);
                }
                results.push(EvidenceResult {
                    query: query.query.into(),
                    returned_papers: hits.returned_papers,
                    next_offset: hits.next_offset,
                    passages: hits.passages,
                });
            }
            Ok(EvidenceBatch {
                indexed_pdfs: scope.indexed_pdfs,
                shared_pdfs: scope.shared_pdfs,
                results,
                bibliography: citation_records(tx, &papers)?,
                sources,
                related_groups: evidence_groups(tx, &papers)?,
            })
        })
    }

    pub fn related_papers(
        &self,
        seed_id: &str,
        collection: Option<&str>,
        limit: u32,
    ) -> Result<PaperGraph> {
        self.related_papers_with_connection(seed_id, collection, limit, None)
    }

    pub fn related_papers_with_connection(
        &self,
        seed_id: &str,
        collection: Option<&str>,
        limit: u32,
        connection: Option<&str>,
    ) -> Result<PaperGraph> {
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            let library_id = self.link_library_id()?;
            shared_paper_graph(tx, seed_id, collection, limit, connection, library_id.as_deref())
        })
    }
}

#[derive(Clone, Copy)]
enum PassageOrder {
    Papers,
    Relevance,
}

fn passage_order(order: Option<&str>) -> Result<PassageOrder> {
    match order.unwrap_or("papers") {
        "papers" => Ok(PassageOrder::Papers),
        "relevance" => Ok(PassageOrder::Relevance),
        _ => Err(Error::Invalid(
            "Choose papers or relevance for passage order.".into(),
        )),
    }
}

fn search_expression(query: &str, alternatives: &[String], mode: Option<&str>) -> Result<String> {
    if alternatives.len() > 4 {
        return Err(Error::Invalid(
            "Choose at most four alternative queries.".into(),
        ));
    }
    Ok(std::iter::once(query)
        .chain(alternatives.iter().map(String::as_str))
        .map(|query| passage_expression(query, mode.unwrap_or("all")))
        .collect::<Result<Vec<_>>>()?
        .join(" OR "))
}

struct PassageScope<'a> {
    scope: String,
    collection: Option<&'a str>,
    paper_ids: Option<String>,
    indexed_pdfs: usize,
    shared_pdfs: usize,
    library_id: Option<String>,
}

impl<'a> PassageScope<'a> {
    fn new(db: &Connection, filter: PassageFilter<'a>, library_id: Option<String>) -> Result<Self> {
        let PassageFilter {
            collection,
            paper_ids,
            group,
            neighborhood,
        } = filter;
        if paper_ids.is_some_and(|ids| ids.len() > 50) {
            return Err(Error::Invalid("Choose at most 50 papers to search.".into()));
        }
        let group_ids = group
            .map(|group| group_paper_ids(db, group, collection))
            .transpose()?;
        let neighbor_ids = neighborhood
            .map(|seed| {
                let graph = shared_paper_graph(
                    db,
                    seed.paper_id,
                    collection,
                    seed.limit.unwrap_or(12),
                    seed.connection,
                    None,
                )?;
                Ok::<_, Error>(
                    graph
                        .papers
                        .into_iter()
                        .map(|paper| paper.id)
                        .collect::<Vec<_>>(),
                )
            })
            .transpose()?;
        let mut filters = [paper_ids, group_ids.as_deref(), neighbor_ids.as_deref()]
            .into_iter()
            .flatten();
        let eligible_ids = filters.next().map(|first| {
            let mut ids = first.to_vec();
            for filter in filters {
                let filter: BTreeSet<_> = filter.iter().collect();
                ids.retain(|id| filter.contains(id));
            }
            ids
        });
        let paper_ids = eligible_ids
            .map(|ids| serde_json::to_string(&ids))
            .transpose()?;
        let scope = format!(
            "{SHARED_PAPERS} AND (?2 IS NULL OR m.reference_id IN (SELECT value FROM json_each(?2)))"
        );
        let has_index = has_pdf_index(db)?;
        let indexed_pdfs = if has_index {
            db.query_row(
                &format!(
                    "SELECT count(DISTINCT a.digest) FROM attachments a
                     JOIN pdf_indexed i ON i.digest=a.digest WHERE a.reference_id IN ({scope})"
                ),
                params![collection, paper_ids],
                |row| row.get(0),
            )?
        } else {
            0
        };
        let shared_pdfs = db.query_row(
            &format!(
                "SELECT count(DISTINCT digest) FROM attachments WHERE reference_id IN ({scope})"
            ),
            params![collection, paper_ids],
            |row| row.get(0),
        )?;
        Ok(Self {
            scope,
            collection,
            paper_ids,
            indexed_pdfs,
            shared_pdfs,
            library_id,
        })
    }

    fn find(
        &self,
        db: &Connection,
        expression: &str,
        order: PassageOrder,
        limit: u32,
        offset: u32,
        pages_per_paper: u32,
    ) -> Result<LibraryPassages> {
        let scope = &self.scope;
        let precedence = match order {
            PassageOrder::Papers => "h.position,",
            PassageOrder::Relevance => "",
        };
        let mut passages = Vec::new();
        let mut next_offset = None;
        if self.indexed_pdfs != 0 {
            // Rank matching pages first. Generate snippets only for the returned pages.
            let mut statement = db.prepare_cached(&format!(
                    "WITH eligible AS MATERIALIZED (
                        SELECT digest,min(id) AS attachment FROM attachments
                        WHERE digest IS NOT NULL AND reference_id IN ({scope}) GROUP BY digest
                     ), hits AS MATERIALIZED (
                        SELECT e.attachment,a.reference_id,p.page,p.rowid AS text_rowid,i.ocr,
                          bm25(pdf_page_text) AS score
                        FROM pdf_page_text p JOIN eligible e ON e.digest=p.digest
                        JOIN attachments a ON a.id=e.attachment JOIN pdf_indexed i ON i.digest=p.digest
                        WHERE pdf_page_text MATCH ?3
                     ), ranked AS (
                        SELECT *,row_number() OVER (PARTITION BY reference_id ORDER BY score,attachment,page) AS position
                        FROM hits
                     ), selected AS MATERIALIZED (
                        SELECT * FROM ranked h WHERE h.position<=?6
                        ORDER BY {precedence} h.score,h.reference_id,h.attachment,h.page LIMIT ?4 OFFSET ?5
                     )
                     SELECT r.id,r.title,r.authors,r.kind,r.fields,h.attachment,h.page,
                       snippet(pdf_page_text,2,'','',' … ',32),h.ocr
                     FROM selected h CROSS JOIN pdf_page_text p ON p.rowid=h.text_rowid
                     JOIN refs r ON r.id=h.reference_id
                     WHERE pdf_page_text MATCH ?3
                     ORDER BY {precedence} h.score,h.reference_id,h.attachment,h.page"
                ))?;
            let mut rows = statement.query(params![
                self.collection,
                self.paper_ids,
                expression,
                limit + 1,
                offset,
                pages_per_paper
            ])?;
            while let Some(row) = rows.next()? {
                if passages.len() == limit as usize {
                    next_offset = offset.checked_add(limit);
                    break;
                }
                let paper = paper_from_metadata(row)?;
                let attachment_id: String = row.get(5)?;
                let page = row.get(6)?;
                let source_url = page_source(&attachment_id, page, self.library_id.as_deref());
                let who = paper
                    .authors
                    .first()
                    .map_or(paper.title.as_str(), String::as_str);
                let author = if paper.authors.len() > 1 {
                    format!("{who} et al.")
                } else {
                    who.into()
                };
                let year = paper
                    .date
                    .as_deref()
                    .and_then(|date| {
                        date.split(|c: char| !c.is_ascii_digit())
                            .find(|part| part.len() == 4)
                    })
                    .unwrap_or("n.d.");
                let citation = format!("{author} ({year}), PDF p. {page}");
                let doi_url = paper.doi.as_deref().and_then(doi_link);
                passages.push(LibraryPassage {
                    paper,
                    attachment_id,
                    page,
                    excerpt: clipped(&row.get::<_, String>(7)?, 700),
                    ocr: row.get(8)?,
                    citation,
                    source_url,
                    doi_url,
                });
            }
        }
        let returned_papers = passages
            .iter()
            .map(|hit| &hit.paper.id)
            .collect::<BTreeSet<_>>()
            .len();
        Ok(LibraryPassages {
            indexed_pdfs: self.indexed_pdfs,
            shared_pdfs: self.shared_pdfs,
            returned_papers,
            next_offset,
            passages,
        })
    }
}

fn shared_paper_graph(
    db: &rusqlite::Connection,
    seed: &str,
    collection: Option<&str>,
    limit: u32,
    connection: Option<&str>,
    library_id: Option<&str>,
) -> Result<PaperGraph> {
    let scope = format!("r.id IN ({SHARED_PAPERS})");
    match connection {
        Some("doi") => return doi_mention_graph(db, &scope, seed, collection, limit, library_id),
        Some("references") => return referenced_papers_graph(db, &scope, seed, collection, limit, library_id),
        _ => {}
    }
    paper_graph(
        db,
        &scope,
        seed,
        collection,
        limit,
        connection.map(Kind::parse).transpose()?,
    )
}

fn doi_mention_graph(
    db: &rusqlite::Connection,
    scope: &str,
    seed_id: &str,
    collection: Option<&str>,
    limit: u32,
    library_id: Option<&str>,
) -> Result<PaperGraph> {
    let mut graph = doi_seed_graph(db, scope, seed_id, collection)?;
    let doi = graph.papers[0].doi.as_deref().and_then(valid_doi);
    let Some(doi) = doi else { return Ok(graph) };
    if !has_pdf_index(db)? {
        return Ok(graph);
    }
    // FTS supplies candidates. Verify the literal DOI against the source text before linking it.
    const CANDIDATE_PAGES: usize = 250;
    let expression = format!("text: \"{}\"", doi.replace('"', "\"\""));
    let mut statement = db.prepare(&format!(
        "WITH eligible AS MATERIALIZED (
           SELECT a.digest,min(a.id) AS attachment FROM attachments a
           JOIN refs r ON r.id=a.reference_id
           WHERE ({scope}) AND a.reference_id<>?2
             AND a.digest IS NOT NULL AND a.digest NOT IN (
                 SELECT digest FROM attachments WHERE reference_id=?2 AND digest IS NOT NULL
             )
           GROUP BY a.digest,a.reference_id
         )
         SELECT r.id,r.title,r.authors,r.kind,r.fields,a.id,p.page,p.text,i.ocr
         FROM pdf_page_text p JOIN eligible e ON e.digest=p.digest
         JOIN attachments a ON a.id=e.attachment
         JOIN refs r ON r.id=a.reference_id
         JOIN pdf_indexed i ON i.digest=p.digest
         WHERE pdf_page_text MATCH ?3
         ORDER BY r.id,a.id,p.page LIMIT ?4"
    ))?;
    let mut rows = statement.query(params![
        collection,
        seed_id,
        expression,
        CANDIDATE_PAGES + 1
    ])?;
    let mut seen = BTreeSet::new();
    let mut scanned = 0;
    while let Some(row) = rows.next()? {
        if scanned == CANDIDATE_PAGES {
            graph.doi_scan_limited = Some(true);
            break;
        }
        scanned += 1;
        let paper_id: String = row.get(0)?;
        if seen.contains(&paper_id) {
            continue;
        }
        let text: String = row.get(7)?;
        let Some(excerpt) = doi_excerpt(&text, &doi) else {
            continue;
        };
        let paper = paper_from_metadata(row)?;
        if paper
            .doi
            .as_deref()
            .map(crate::research::normalize_doi)
            .as_deref()
            == Some(&doi)
        {
            continue;
        }
        seen.insert(paper_id.clone());
        let attachment_id: String = row.get(5)?;
        let page = row.get(6)?;
        graph.edges.push(doi_edge(
            paper_id,
            seed_id.into(),
            DoiMention {
                doi: doi.clone(),
                source_url: page_source(&attachment_id, page, library_id),
                attachment_id,
                page,
                excerpt,
                ocr: row.get(8)?,
            },
        ));
        graph.papers.push(paper);
        if graph.edges.len() == limit.clamp(1, 25) as usize {
            break;
        }
    }
    Ok(graph)
}

fn doi_seed_graph(
    db: &rusqlite::Connection,
    scope: &str,
    seed: &str,
    collection: Option<&str>,
) -> Result<PaperGraph> {
    let mut statement = db.prepare(&format!(
        "SELECT r.id,r.title,r.authors,r.kind,r.fields FROM refs r
         WHERE r.id=?2 AND ({scope})"
    ))?;
    let mut rows = statement.query(params![collection, seed])?;
    let paper = paper_from_metadata(rows.next()?.ok_or_else(not_shared)?)?;
    Ok(PaperGraph {
        seed_id: seed.into(),
        papers: vec![paper],
        edges: Vec::new(),
        groups: Vec::new(),
        doi_scan_limited: Some(false),
        source_pdf_indexed: None,
    })
}

fn doi_edge(from: String, to: String, mention: DoiMention) -> PaperEdge {
    PaperEdge {
        from,
        to,
        shared_authors: Vec::new(),
        shared_tags: Vec::new(),
        shared_terms: Vec::new(),
        shared_topics: Vec::new(),
        doi_mention: Some(mention),
    }
}

fn referenced_papers_graph(
    db: &rusqlite::Connection,
    scope: &str,
    seed: &str,
    collection: Option<&str>,
    limit: u32,
    library_id: Option<&str>,
) -> Result<PaperGraph> {
    let mut graph = doi_seed_graph(db, scope, seed, collection)?;
    graph.source_pdf_indexed = Some(false);
    if !has_pdf_index(db)? {
        return Ok(graph);
    }
    let mut attachments = db.prepare(
        "SELECT min(a.id),a.digest,i.ocr FROM attachments a
         JOIN pdf_indexed i ON i.digest=a.digest
         WHERE a.reference_id=?1 GROUP BY a.digest,i.ocr ORDER BY min(a.id)",
    )?;
    let mut files = attachments
        .query_map([seed], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })?
        .peekable();
    if files.peek().is_none() {
        return Ok(graph);
    }
    graph.source_pdf_indexed = Some(true);
    let mut eligible = db.prepare(&format!(
        "SELECT r.id,json_extract(r.fields,'$.DOI') FROM refs r
         WHERE r.id<>?2 AND ({scope}) AND json_type(r.fields,'$.DOI')='text' ORDER BY r.id"
    ))?;
    let mut rows = eligible.query(params![collection, seed])?;
    let mut by_doi = BTreeMap::new();
    let seed_doi = graph.papers[0]
        .doi
        .as_deref()
        .map(crate::research::normalize_doi);
    while let Some(row) = rows.next()? {
        let doi: String = row.get(1)?;
        let doi = crate::research::normalize_doi(&doi);
        if !doi.is_empty() && seed_doi.as_deref() != Some(&doi) {
            by_doi
                .entry(doi)
                .or_insert_with(Vec::new)
                .push(row.get::<_, String>(0)?);
        }
    }
    if by_doi.is_empty() {
        return Ok(graph);
    }
    let mut metadata = db.prepare("SELECT id,title,authors,kind,fields FROM refs WHERE id=?1")?;
    let mut seen = BTreeSet::new();
    let mut pages = db.prepare(
        "SELECT page,text FROM pdf_page_text WHERE pdf_page_text MATCH ?1
         ORDER BY page LIMIT ?2",
    )?;
    const CANDIDATE_PAGES: usize = 250;
    let mut remaining = CANDIDATE_PAGES;
    'files: for file in files {
        let (attachment, digest, ocr) = file?;
        if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        let expression = format!("digest: \"{digest}\" AND text: \"10\"");
        let mut rows = pages.query(params![expression, remaining + 1])?;
        while let Some(row) = rows.next()? {
            if remaining == 0 {
                graph.doi_scan_limited = Some(true);
                break 'files;
            }
            remaining -= 1;
            let page: u32 = row.get(0)?;
            let text: String = row.get(1)?;
            for (candidate, start) in page_dois(&text) {
                let Some((doi, ids)) = matching_doi(candidate, &by_doi) else { continue };
                for id in ids {
                    if !seen.insert(id) {
                        continue;
                    }
                    let mut records = metadata.query([id])?;
                    let paper = paper_from_metadata(records.next()?.ok_or_else(not_shared)?)?;
                    graph.edges.push(doi_edge(
                        seed.into(),
                        paper.id.clone(),
                        DoiMention {
                            source_url: page_source(&attachment, page, library_id),
                            attachment_id: attachment.clone(),
                            page,
                            excerpt: excerpt_at(&text, start, start + doi.len()),
                            doi: doi.into(),
                            ocr,
                        },
                    ));
                    graph.papers.push(paper);
                    if graph.edges.len() >= limit.clamp(1, 25) as usize {
                        return Ok(graph);
                    }
                }
            }
        }
    }
    Ok(graph)
}

fn matching_doi<'a>(
    candidate: &str,
    by_doi: &'a BTreeMap<String, Vec<String>>,
) -> Option<(&'a str, &'a [String])> {
    let folded = candidate.to_ascii_lowercase();
    std::iter::successors(Some(folded.as_str()), |part| {
        part.strip_suffix(DOI_TRAILING_PUNCTUATION)
            .filter(|shorter| !shorter.ends_with('/'))
    })
    .find_map(|doi| {
        by_doi.get_key_value(doi).map(|(key, ids)| (key.as_str(), ids.as_slice()))
    })
}

fn page_dois(text: &str) -> impl Iterator<Item = (&str, usize)> {
    text.match_indices("10.").filter_map(|(start, _)| {
        let preceded = text[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        if preceded {
            return None;
        }
        let tail = &text[start..];
        let end = tail
            .char_indices()
            .find(|&(offset, c)| {
                offset > 512 || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'')
            })
            .map_or(tail.len(), |(offset, _)| offset);
        if end > 512 {
            return None;
        }
        let candidate = &tail[..end];
        let (prefix, suffix) = candidate.split_once('/')?;
        let registrant = prefix.strip_prefix("10.")?;
        if registrant.is_empty()
            || !registrant.bytes().all(|byte| byte.is_ascii_digit())
            || suffix.is_empty()
        {
            return None;
        }
        Some((candidate, start))
    })
}

const DOI_TRAILING_PUNCTUATION: [char; 10] = ['.', ',', ';', ':', ')', ']', '}', '"', '\'', '>'];

fn valid_doi(value: &str) -> Option<String> {
    doi_link(value).map(|_| crate::research::normalize_doi(value))
}

fn excerpt_at(text: &str, start: usize, end: usize) -> String {
    let before: String = text[..start].chars().rev().take(100).collect();
    let before: String = before.chars().rev().collect();
    let after: String = text[end..].chars().take(140).collect();
    format!("{before}{}{after}", &text[start..end])
}

fn doi_excerpt(text: &str, doi: &str) -> Option<String> {
    let folded = text.to_ascii_lowercase();
    for (start, _) in folded.match_indices(doi) {
        let end = start + doi.len();
        let trailing = text[end..].trim_start_matches(DOI_TRAILING_PUNCTUATION);
        let prefixed = text[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        if prefixed || !(trailing.is_empty() || trailing.starts_with(char::is_whitespace)) {
            continue;
        }
        return Some(excerpt_at(text, start, end));
    }
    None
}

// OpenAlex and DOI providers use the arXiv DOI even when a Zotero record only has an arXiv URL.
fn arxiv_doi(value: &str) -> Option<String> {
    let lower = value.trim().to_ascii_lowercase();
    let mut id = lower.as_str();
    for prefix in ["https://arxiv.org/abs/", "http://arxiv.org/abs/", "https://arxiv.org/pdf/", "http://arxiv.org/pdf/", "https://export.arxiv.org/abs/", "arxiv:", "10.48550/arxiv."] {
        if let Some(rest) = id.strip_prefix(prefix) { id = rest; break; }
    }
    id = id.split(['?', '#']).next()?.trim().trim_end_matches(".pdf");
    if let Some((base, version)) = id.rsplit_once('v') {
        if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) { id = base; }
    }
    let modern = id.split_once('.').is_some_and(|(month, number)| {
        month.len() == 4 && month.bytes().all(|b| b.is_ascii_digit()) &&
            (4..=5).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
    });
    let legacy = id.split_once('/').is_some_and(|(archive, number)| {
        !archive.is_empty() && archive.bytes().all(|b| b.is_ascii_lowercase() || matches!(b, b'-' | b'.')) &&
            number.len() == 7 && number.bytes().all(|b| b.is_ascii_digit())
    });
    (modern || legacy).then(|| format!("10.48550/arxiv.{id}"))
}

fn page_arxiv_dois(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut ids = Vec::new();
    for marker in ["arxiv:", "arxiv.org/abs/", "arxiv.org/pdf/"] {
        for (start, _) in lower.match_indices(marker) {
            let tail = lower[start + marker.len()..].trim_start();
            let candidate = tail.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '?' | '#')).next().unwrap_or("");
            if let Some(doi) = arxiv_doi(candidate.trim_end_matches(DOI_TRAILING_PUNCTUATION)) { ids.push(doi); }
        }
    }
    ids
}

// Scan identifier-bearing indexed pages once, retaining the attachment and physical page of the first match.
impl crate::Library {
    pub fn citation_map(&self, collection: Option<&str>) -> Result<CitationMap> {
        let mut connection = self.connect()?;
        let tx = connection.transaction()?;
        const SCOPE: &str = "
            SELECT r.id FROM refs r
            WHERE r.kind<>'note' AND NOT EXISTS (SELECT 1 FROM merged_refs WHERE alias=r.id)
            AND (?1 IS NULL OR r.id IN (
                SELECT coalesce(merged_refs.keeper,m.reference_id) FROM memberships m
                LEFT JOIN merged_refs ON merged_refs.alias=m.reference_id WHERE m.collection_id=?1
            ))";
        let mut metadata = tx.prepare(&format!(
            "SELECT r.id,r.title,r.authors,json_extract(r.fields,'$.DOI'),json_extract(r.fields,'$.url'),json_extract(r.fields,'$.archiveID') FROM refs r
             WHERE r.id IN ({SCOPE}) ORDER BY r.id"
        ))?;
        let mut rows = metadata.query([collection])?;
        let mut papers = Vec::new();
        let mut by_doi: BTreeMap<String, Vec<String>> = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let doi: Option<String> = row.get(3)?;
            let url: Option<String> = row.get(4)?;
            let archive_id: Option<String> = row.get(5)?;
            let arxiv = doi.as_deref().and_then(|value| value.to_ascii_lowercase().contains("10.48550/arxiv.").then(|| arxiv_doi(value)).flatten())
                .or_else(|| url.as_deref().filter(|url| url.contains("arxiv.org/")).and_then(arxiv_doi))
                .or_else(|| archive_id.as_deref().and_then(arxiv_doi));
            let saved_doi = doi.as_deref().and_then(valid_doi);
            let doi = if saved_doi.as_deref().is_some_and(|doi| doi.starts_with("10.48550/arxiv.")) {
                arxiv.clone().or_else(|| saved_doi.clone())
            } else { saved_doi.clone().or_else(|| arxiv.clone()) };
            for alias in [saved_doi, arxiv, doi.clone()].into_iter().flatten().collect::<BTreeSet<_>>() {
                by_doi.entry(alias).or_default().push(id.clone());
            }
            papers.push(CitationMapPaper {
                id,
                title: row.get(1)?,
                authors: serde_json::from_str(&row.get::<_, String>(2)?)?,
                doi,
            });
        }
        let mut graph = CitationMap { papers, edges: Vec::new(), indexed_papers: 0 };
        if !has_pdf_index(&tx)? {
            return Ok(graph);
        }
        let eligible = format!(
            "SELECT coalesce(m.keeper,a.reference_id) AS source, a.digest, min(a.id) AS attachment
             FROM attachments a LEFT JOIN merged_refs m ON m.alias=a.reference_id
             JOIN pdf_indexed i ON i.digest=a.digest
             WHERE i.pages>0 AND coalesce(m.keeper,a.reference_id) IN ({SCOPE})
             GROUP BY source,a.digest"
        );
        graph.indexed_papers = tx.query_row(
            &format!("SELECT COUNT(DISTINCT source) FROM ({eligible})"), [collection], |row| row.get(0)
        )?;
        if by_doi.is_empty() || graph.indexed_papers == 0 {
            return Ok(graph);
        }
        let mut pages = tx.prepare(&format!(
            "WITH eligible AS ({eligible})
             SELECT e.source,e.attachment,p.page,p.text
             FROM pdf_page_text p JOIN eligible e ON e.digest=p.digest
             WHERE pdf_page_text MATCH ?2 ORDER BY p.rowid,e.source"
        ))?;
        let mut rows = pages.query(params![collection, r#"text: "10" OR text: "arxiv""#])?;
        let mut seen = BTreeSet::new();
        while let Some(row) = rows.next()? {
            let source: String = row.get(0)?;
            let attachment: String = row.get(1)?;
            let page: u32 = row.get(2)?;
            let text: String = row.get(3)?;
            let arxiv = page_arxiv_dois(&text);
            for candidate in page_dois(&text).map(|(doi, _)| doi).chain(arxiv.iter().map(String::as_str)) {
                let Some((_, targets)) = matching_doi(candidate, &by_doi) else { continue };
                // A paper's own DOI (including duplicate records with that DOI) is not a citation.
                if targets.contains(&source) {
                    continue;
                }
                for target in targets {
                    if seen.insert((source.clone(), target.clone())) {
                        graph.edges.push(CitationMapEdge {
                            from: source.clone(), to: target.clone(), attachment_id: attachment.clone(), page,
                        });
                    }
                }
            }
        }
        Ok(graph)
    }
}

impl crate::Library {
    pub fn related_papers(&self, seed_id: &str, limit: u32) -> Result<PaperGraph> {
        let connection = self.connect()?;
        // The desktop renders the keeper for merged references.
        desktop_paper_error(paper_graph(
            &connection,
            DESKTOP_SCOPE,
            seed_id,
            None,
            limit,
            None,
        ))
    }

    pub fn papers_mentioning_doi(&self, seed_id: &str, limit: u32) -> Result<PaperGraph> {
        let connection = self.connect()?;
        desktop_paper_error(doi_mention_graph(
            &connection,
            DESKTOP_SCOPE,
            seed_id,
            None,
            limit,
            None,
        ))
    }

    pub fn papers_referenced_by(&self, seed_id: &str, limit: u32) -> Result<PaperGraph> {
        let connection = self.connect()?;
        desktop_paper_error(referenced_papers_graph(
            &connection,
            DESKTOP_SCOPE,
            seed_id,
            None,
            limit,
            None,
        ))
    }
}

fn desktop_paper_error(result: Result<PaperGraph>) -> Result<PaperGraph> {
    result.map_err(|error| match error {
        Error::Invalid(_) => Error::Invalid("This reference is no longer in the library.".into()),
        error => error,
    })
}

struct RelatedPaper<'a> {
    score: f64,
    paper: AgentPaper,
    shared_authors: Vec<String>,
    shared_tags: Vec<String>,
    shared_terms: Vec<&'a str>,
    shared_topics: Vec<&'a str>,
}

fn paper_graph(
    db: &rusqlite::Connection,
    scope: &str,
    seed_id: &str,
    collection: Option<&str>,
    limit: u32,
    connection: Option<Kind>,
) -> Result<PaperGraph> {
    let mut statement = db.prepare(&format!(
        "SELECT r.id,r.title,r.authors,r.kind,r.fields,r.tags,coalesce(c.creators,'[]')
                 FROM refs r LEFT JOIN creator_details c ON c.reference_id=r.id
                 WHERE ({scope}) ORDER BY (r.id=?2) DESC,r.id"
    ))?;
    let mut rows = statement.query(params![collection, seed_id])?;
    let row = rows.next()?.ok_or_else(not_shared)?;
    if row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)? != seed_id {
        return Err(not_shared());
    }
    let fields: BTreeMap<String, String> = serde_json::from_str(&row.get::<_, String>(4)?)?;
    let seed = paper_from_row(row, &fields, false)?;
    let seed_tags: Vec<String> = serde_json::from_str(&row.get::<_, String>(5)?)?;
    let seed_tags = normalize_labels(seed_tags.iter());
    let seed_authors = author_labels(
        &seed.authors,
        row.get_ref(6)?.as_str().map_err(rusqlite::Error::from)?,
    )?;
    let abstract_text = fields.get("abstractNote").map_or("", String::as_str);
    let seed_terms = thematic_terms(&seed.title, abstract_text);
    let seed_topics = topic_phrases(&seed.title, abstract_text);
    let seed_topic_words: BTreeSet<_> = seed_topics.keys().flat_map(|key| key.split(' ')).collect();
    let mut count = 1;
    let mut frequency = BTreeMap::<&str, usize>::new();
    let mut phrase_frequency = BTreeMap::<&str, usize>::new();
    let mut candidates = Vec::new();
    while let Some(row) = rows.next()? {
        count += 1;
        let fields: BTreeMap<String, String> = serde_json::from_str(&row.get::<_, String>(4)?)?;
        let paper = paper_from_row(row, &fields, false)?;
        let tags: Vec<String> = serde_json::from_str(&row.get::<_, String>(5)?)?;
        let authors = author_labels(
            &paper.authors,
            row.get_ref(6)?.as_str().map_err(rusqlite::Error::from)?,
        )?;
        let shared_authors = common_labels(&seed_authors, &authors);
        let shared_tags = common_labels(&seed_tags, &normalize_labels(tags.iter()));
        let abstract_text = fields.get("abstractNote").map_or("", String::as_str);
        let terms = thematic_terms(&paper.title, abstract_text);
        let overlap: Vec<_> = seed_terms
            .iter()
            .filter(|term| terms.contains(*term))
            .map(String::as_str)
            .collect();
        for term in &overlap {
            *frequency.entry(term).or_insert(1) += 1;
        }
        let mut shared_topics = BTreeMap::new();
        if !seed_topic_words.is_empty()
            && terms
                .iter()
                .map(|term| topic_word(term))
                .filter(|term| seed_topic_words.contains(term.as_ref()))
                .take(2)
                .count()
                == 2
        {
            visit_topic_phrases(&paper.title, abstract_text, |first, second, from_title| {
                let first = topic_word(first);
                let second = topic_word(second);
                if seed_topic_words.contains(first.as_ref())
                    && seed_topic_words.contains(second.as_ref())
                {
                    let key = format!("{first} {second}");
                    if let Some(topic) = seed_topics.get(&key) {
                        shared_topics
                            .entry(topic.name.as_str())
                            .or_insert(from_title && topic.from_title);
                    }
                }
            });
        }
        if !shared_authors.is_empty()
            || !shared_tags.is_empty()
            || overlap.len() >= 2
            || !shared_topics.is_empty()
        {
            for (phrase, _) in &shared_topics {
                *phrase_frequency.entry(phrase).or_insert(1) += 1;
            }
            candidates.push((paper, shared_authors, shared_tags, overlap, shared_topics));
        }
    }
    let distinctive = |frequency| count < 6 || frequency * 2 <= count;
    let mut related = Vec::new();
    for (paper, shared_authors, shared_tags, terms, phrases) in candidates {
        let mut shared_topics = phrases
            .into_iter()
            .filter_map(|(phrase, in_both_titles)| {
                let df = phrase_frequency[phrase];
                // A common theme can still connect two titles in a focused collection.
                let strength: f64 = if distinctive(df) {
                    if in_both_titles { 3.0 } else { 2.0 }
                } else if in_both_titles {
                    0.5
                } else {
                    return None;
                };
                Some((strength, df, phrase))
            })
            .collect::<Vec<_>>();
        shared_topics.sort_unstable_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.cmp(b.2))
        });
        shared_topics.truncate(4);
        let mut topics: Vec<_> = terms
            .iter()
            .filter_map(|term| {
                let df = frequency[*term];
                distinctive(df).then_some((df, *term))
            })
            .collect();
        topics.sort_unstable();
        let thematic = !shared_topics.is_empty() || topics.len() >= 2;
        let matches = match connection {
            Some(Kind::Author) => !shared_authors.is_empty(),
            Some(Kind::Tag) => !shared_tags.is_empty(),
            Some(Kind::Topic) => thematic,
            None => thematic || !shared_authors.is_empty() || !shared_tags.is_empty(),
        };
        if !matches {
            continue;
        }
        let author_score = shared_authors.len() as f64 * 4.0;
        let tag_score = shared_tags.len() as f64 * 3.0;
        let topic_score = shared_topics
            .iter()
            .map(|(strength, _, _)| strength)
            .sum::<f64>()
            + topics
                .iter()
                .take(6)
                .map(|(df, _)| ((count + 1) as f64 / (*df + 1) as f64).ln() + 0.5)
                .sum::<f64>();
        let score = match connection {
            Some(Kind::Author) => author_score,
            Some(Kind::Tag) => tag_score,
            Some(Kind::Topic) => topic_score,
            None => author_score + tag_score + topic_score,
        };
        let shared_terms = topics.into_iter().take(6).map(|(_, term)| term).collect();
        related.push(RelatedPaper {
            score,
            paper,
            shared_authors,
            shared_tags,
            shared_terms,
            shared_topics: shared_topics
                .into_iter()
                .map(|(_, _, phrase)| phrase)
                .collect(),
        });
    }
    let limit = limit.clamp(1, 25) as usize;
    let compare = |a: &RelatedPaper<'_>, b: &RelatedPaper<'_>| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.paper.id.cmp(&b.paper.id))
    };
    if related.len() > limit {
        related.select_nth_unstable_by(limit, compare);
        related.truncate(limit);
    }
    related.sort_unstable_by(compare);
    let mut papers = vec![seed];
    let mut edges = Vec::new();
    for RelatedPaper {
        paper,
        shared_authors,
        shared_tags,
        shared_terms,
        shared_topics,
        ..
    } in related
    {
        edges.push(PaperEdge {
            from: seed_id.into(),
            to: paper.id.clone(),
            shared_authors,
            shared_tags,
            shared_terms: shared_terms.into_iter().map(str::to_owned).collect(),
            shared_topics: shared_topics.into_iter().map(str::to_owned).collect(),
            doi_mention: None,
        });
        papers.push(paper);
    }
    let mut grouped = BTreeMap::<(&str, &str), Vec<String>>::new();
    for edge in &edges {
        for (kind, labels) in [
            ("author", &edge.shared_authors),
            ("tag", &edge.shared_tags),
            (
                "topic",
                if edge.shared_topics.is_empty() {
                    &edge.shared_terms
                } else {
                    &edge.shared_topics
                },
            ),
        ] {
            for label in labels {
                grouped
                    .entry((kind, label))
                    .or_insert_with(|| vec![seed_id.into()])
                    .push(edge.to.clone());
            }
        }
    }
    let mut groups: Vec<_> = grouped
        .into_iter()
        .map(|((kind, label), paper_ids)| PaperGroup {
            kind,
            label: label.into(),
            paper_ids,
        })
        .collect();
    groups.sort_by_key(|group| std::cmp::Reverse(group.paper_ids.len()));
    groups.truncate(20);
    Ok(PaperGraph {
        seed_id: seed_id.into(),
        papers,
        edges,
        groups,
        doi_scan_limited: None,
        source_pdf_indexed: None,
    })
}

fn search_terms(text: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    words(text)
        .map(str::to_lowercase)
        .filter(|word| seen.insert(word.clone()))
        .collect()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn passage_expression(query: &str, mode: &str) -> Result<String> {
    if query.chars().count() > 256 || words(query).next().is_none() {
        return Err(Error::Invalid(
            "Enter words to find in the shared PDFs, up to 256 characters.".into(),
        ));
    }
    let mode = PdfMatchMode::parse(mode).ok_or_else(|| {
        Error::Invalid("Choose all, any, near, or phrase for passage matching.".into())
    })?;
    if mode == PdfMatchMode::Phrase {
        let phrase = words(query).collect::<Vec<_>>().join(" ");
        return Ok(mode.expression(&[format!("\"{phrase}\"")]));
    }
    let terms = search_terms(query)
        .into_iter()
        .take(16)
        .map(|word| format!("\"{word}\""))
        .collect::<Vec<_>>();
    Ok(mode.expression(&terms))
}

pub(super) fn doi_link(value: &str) -> Option<String> {
    let doi = crate::research::normalize_doi(value);
    let (prefix, suffix) = doi.split_once('/')?;
    let registrant = prefix.strip_prefix("10.")?;
    if registrant.is_empty()
        || !registrant.bytes().all(|byte| byte.is_ascii_digit())
        || suffix.is_empty()
        || doi.contains(char::is_whitespace)
    {
        return None;
    }
    let mut url = url::Url::parse("https://doi.org/").ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(doi.split('/'));
    Some(url.into())
}

fn thematic_terms(title: &str, abstract_text: &str) -> BTreeSet<String> {
    let text = format!("{title} {}", clipped(abstract_text, 2400));
    search_terms(&text)
        .into_iter()
        .filter(|term| is_thematic_term(term))
        .collect()
}

pub(super) fn is_thematic_term(term: &str) -> bool {
    term.len() >= 4
        && term.chars().any(char::is_alphabetic)
        && !matches!(
            term,
            "about"
                | "after"
                | "also"
                | "among"
                | "analysis"
                | "based"
                | "data"
                | "from"
                | "have"
                | "into"
                | "methods"
                | "more"
                | "other"
                | "paper"
                | "research"
                | "results"
                | "show"
                | "study"
                | "than"
                | "their"
                | "these"
                | "this"
                | "using"
                | "were"
                | "when"
                | "which"
                | "with"
        )
}

pub(super) fn normalize_labels<'a>(
    labels: impl IntoIterator<Item = &'a String>,
) -> BTreeMap<String, String> {
    labels
        .into_iter()
        .filter_map(|label| {
            let text = label.split_whitespace().collect::<Vec<_>>().join(" ");
            (!text.is_empty()).then(|| (text.to_lowercase(), text))
        })
        .collect()
}

fn common_labels(left: &BTreeMap<String, String>, right: &BTreeMap<String, String>) -> Vec<String> {
    left.iter()
        .filter(|(key, _)| right.contains_key(*key))
        .map(|(_, label)| label.clone())
        .collect()
}
