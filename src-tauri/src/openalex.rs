use crate::doi::{doi_payload, encoded, identifier, resolver_url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use prometheia_library::CitationMap;

const API: &str = "https://api.openalex.org";
const WORK: &str = "https://openalex.org/";
const RESULT_LIMIT: usize = 12;


const CACHE_EXPIRY_SECONDS: u64 = 30 * 24 * 60 * 60;
static CITATION_CACHE_WRITE: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Deserialize, Serialize)]
struct CachedWork {
    checked: u64,
    id: Option<String>,
    references: Vec<String>,
    #[serde(default)]
    checked_aliases: bool,
}

type CitationCache = BTreeMap<String, CachedWork>;

#[derive(Serialize)]
pub struct EnrichedCitationMap {
    #[serde(flatten)]
    local: CitationMap,
    openalex_edges: Vec<OpenAlexEdge>,
    openalex_checked: usize,
    openalex_matched: usize,
    openalex_eligible: usize,
    openalex_message: Option<String>,
}

impl EnrichedCitationMap {
    pub(crate) fn into_graph_parts(self) -> (CitationMap, Vec<(String, String)>, Option<String>) {
        let edges = self.openalex_edges.into_iter().map(|edge| (edge.from, edge.to)).collect();
        (self.local, edges, self.openalex_message)
    }
}

#[derive(Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct OpenAlexEdge {
    from: String,
    to: String,
    work_id: String,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn load_cache(path: &Path) -> CitationCache {
    std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn save_cache(path: &Path, cache: &CitationCache) -> Result<(), String> {
    let mut staged = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing cache directory")?)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut staged, cache).map_err(|e| e.to_string())?;
    staged.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn citation_records(payload: &Value, requested: &[String], checked: u64) -> Result<CitationCache, String> {
    let records = payload["results"].as_array().ok_or("OpenAlex returned incomplete citation metadata.")?;
    let mut cache = CitationCache::new();
    for record in records {
        let Some(id) = record["id"].as_str().and_then(work_id) else { continue };
        let Some(references) = record["referenced_works"].as_array() else { return Err("OpenAlex returned an incomplete reference list.".into()) };
        let references: Vec<_> = references.iter().filter_map(|value| value.as_str().and_then(work_id).map(str::to_owned)).collect();
        let mut aliases = BTreeSet::new();
        for candidate in std::iter::once(&record["doi"]).chain(record["locations"].as_array().into_iter().flatten().map(|location| &location["doi"])) {
            if let Some(doi) = candidate.as_str().and_then(|value| identifier(value).ok()) { aliases.insert(doi); }
        }
        if let Some(arxiv) = record["ids"]["arxiv"].as_str() {
            let id = arxiv.strip_prefix("https://arxiv.org/abs/").or_else(|| arxiv.strip_prefix("http://arxiv.org/abs/")).unwrap_or(arxiv);
            if let Ok(doi) = identifier(&format!("10.48550/arxiv.{id}")) { aliases.insert(doi); }
        }
        for doi in aliases.into_iter().filter(|doi| requested.contains(doi)) {
            let work = CachedWork { checked, id: Some(id.to_owned()), references: references.clone(), checked_aliases: true };
            cache.entry(doi).and_modify(|previous| {
                if previous.id != work.id { previous.id = None; previous.references.clear(); }
            }).or_insert(work);
        }
    }
    for doi in requested {
        cache.entry(doi.clone()).or_insert_with(|| CachedWork { checked, id: None, references: Vec::new(), checked_aliases: true });
    }
    Ok(cache)
}

fn citation_edges(map: &CitationMap, cache: &CitationCache) -> Vec<OpenAlexEdge> {
    let matched: Vec<_> = map.papers.iter().filter_map(|paper| {
        let work = cache.get(&identifier(paper.doi.as_deref()?).ok()?)?;
        Some((paper.id.as_str(), work.id.as_deref()?, &work.references))
    }).collect();
    let mut by_work = BTreeMap::<&str, Vec<&str>>::new();
    for (paper, work, _) in &matched { by_work.entry(*work).or_default().push(*paper); }
    let mut edges = BTreeSet::new();
    for (from, work, references) in matched {
        for target in references {
            if target == work { continue; }
            for to in by_work.get(target.as_str()).into_iter().flatten() {
                edges.insert(OpenAlexEdge { from: from.into(), to: (*to).into(), work_id: work.into() });
            }
        }
    }
    edges.into_iter().collect()
}

pub fn enrich_citation_map(local: CitationMap, directory: &Path, enrich: bool) -> EnrichedCitationMap {
    let path = directory.join("openalex-citation-cache.json");
    let dois: BTreeSet<_> = local.papers.iter().filter_map(|paper| identifier(paper.doi.as_deref()?).ok())
        .filter(|doi| doi.len() <= 128 && !doi.contains([',', '|', '"', '+', '!'])).collect();
    let mut cache = load_cache(&path);
    let mut message = None;
    if enrich {
        if let Ok(_writer) = CITATION_CACHE_WRITE.try_lock() {
            cache = load_cache(&path);
            let checked = now();
            let pending: Vec<_> = dois.iter().filter(|doi| cache.get(*doi).is_none_or(|work| (!work.checked_aliases && work.id.is_none()) || checked.saturating_sub(work.checked) >= CACHE_EXPIRY_SECONDS)).cloned().collect();
            for group in pending.chunks(40) {
                let filters = group.iter().map(|doi| format!("https://doi.org/{doi}")).collect::<Vec<_>>().join("|");
                let url = format!("{API}/works?filter={}&per_page=100&select=id,doi,ids,locations,referenced_works", encoded(&format!("doi:{filters}")));
                let result = doi_payload(&url, "OpenAlex").and_then(|payload| {
                    citation_records(&payload.ok_or("OpenAlex returned no results page.")?, group, checked)
                });
                match result {
                    Ok(records) => {
                        cache.extend(records);
                        if let Err(error) = save_cache(&path, &cache) { message = Some(format!("Could not save citation cache: {error}")); break; }
                    }
                    Err(error) => { message = Some(error); break; }
                }
            }
        } else {
            message = Some("An OpenAlex citation lookup is already running.".into());
        }
    }
    let openalex_checked = dois.iter().filter(|doi| cache.contains_key(*doi)).count();
    let openalex_matched = dois.iter().filter(|doi| cache.get(*doi).is_some_and(|work| work.id.is_some())).count();
    let openalex_edges = citation_edges(&local, &cache);
    EnrichedCitationMap { local, openalex_edges, openalex_checked, openalex_matched, openalex_eligible: dois.len(), openalex_message: message }
}

pub fn citation_count(doi: &str) -> Result<Option<u32>, String> {
    let resolver = resolver_url(doi)?;
    let url = format!("{API}/works/{resolver}?select=doi,cited_by_count");
    Ok(doi_payload(&url, "OpenAlex")?
        .and_then(|record| count_record(&record))
        .filter(|(found, _)| found == doi)
        .map(|(_, count)| count))
}

pub fn citation_counts(dois: &[String]) -> Vec<(String, u32)> {
    let eligible: Vec<_> = dois
        .iter()
        .filter(|doi| doi.len() <= 128 && !doi.contains([',', '|']))
        .collect();
    let mut counts = Vec::new();
    for group in eligible.chunks(8) {
        let filters = group
            .iter()
            .map(|doi| format!("https://doi.org/{doi}"))
            .collect::<Vec<_>>()
            .join("|");
        let url = format!(
            "{API}/works?filter={}&per_page={}&select=doi,cited_by_count",
            encoded(&format!("doi:{filters}")),
            group.len()
        );
        let Ok(Some(response)) = doi_payload(&url, "OpenAlex") else {
            break;
        };
        counts.extend(
            response["results"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|record| {
                    let (doi, count) = count_record(record)?;
                    group.contains(&&doi).then_some((doi, count))
                }),
        );
    }
    counts
}

fn count_record(record: &Value) -> Option<(String, u32)> {
    let doi = identifier(record["doi"].as_str()?).ok()?;
    let count = record["cited_by_count"].as_u64()?.try_into().ok()?;
    Some((doi, count))
}

#[derive(Serialize)]
pub struct CitingWorks {
    seed: String,
    total: u64,
    results: Vec<Work>,
}

#[derive(Serialize)]
struct Work {
    id: String,
    doi: Option<String>,
    title: String,
    authors: Vec<String>,
    year: Option<u64>,
    publication: String,
    kind: &'static str,
}

pub fn citing_works(input: &str) -> Result<Option<CitingWorks>, String> {
    let doi = identifier(input)?;
    let resolver = resolver_url(&doi)?;
    let url = format!("{API}/works/{resolver}?select=id,doi");
    let Some(record) = doi_payload(&url, "OpenAlex")? else {
        return Ok(None);
    };
    if record["doi"]
        .as_str()
        .and_then(|value| identifier(value).ok())
        .as_deref()
        != Some(doi.as_str())
    {
        return Ok(None);
    }
    let seed = work_id(record["id"].as_str().unwrap_or(""))
        .ok_or("OpenAlex returned an incomplete source record.")?;
    let url = format!(
        "{API}/works?filter=cites:{seed}&sort=publication_date:desc&per_page={RESULT_LIMIT}&select=id,doi,display_name,publication_year,authorships,primary_location,type"
    );
    let payload = doi_payload(&url, "OpenAlex")?.ok_or("OpenAlex returned no results page.")?;
    citing_results(seed, &payload).map(Some)
}

pub fn work_url(id: &str) -> Result<String, String> {
    if !valid_id(id) {
        return Err("OpenAlex returned an invalid work identifier.".into());
    }
    Ok(format!("{WORK}{id}"))
}

fn valid_id(id: &str) -> bool {
    id.strip_prefix('W').is_some_and(|number| {
        (1..=15).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn work_id(url: &str) -> Option<&str> {
    url.strip_prefix(WORK).filter(|id| valid_id(id))
}

fn citing_results(seed: &str, payload: &Value) -> Result<CitingWorks, String> {
    let items = payload["results"]
        .as_array()
        .ok_or("OpenAlex returned an incomplete results page.")?;
    let total = payload["meta"]["count"]
        .as_u64()
        .unwrap_or(items.len() as u64);
    let mut seen = BTreeSet::new();
    let results = items
        .iter()
        .filter_map(|item| {
            let id = work_id(item["id"].as_str()?)?;
            let title = text(&item["display_name"], 600);
            if id == seed || title.is_empty() || !seen.insert(id) {
                return None;
            }
            let authors = item["authorships"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| text(&entry["author"]["display_name"], 150))
                .filter(|name| !name.is_empty())
                .take(30)
                .collect();
            let kind = match item["type"].as_str() {
                Some("article" | "review") => "journalArticle",
                Some("preprint") => "preprint",
                Some("book") => "book",
                Some("book-chapter") => "bookSection",
                Some("dataset") => "dataset",
                Some("dissertation") => "thesis",
                Some("report") => "report",
                _ => "document",
            };
            Some(Work {
                id: id.into(),
                doi: item["doi"]
                    .as_str()
                    .and_then(|value| identifier(value).ok()),
                title,
                authors,
                year: item["publication_year"]
                    .as_u64()
                    .filter(|year| (1..=9999).contains(year)),
                publication: text(&item["primary_location"]["source"]["display_name"], 300),
                kind,
            })
        })
        .take(RESULT_LIMIT)
        .collect();
    Ok(CitingWorks {
        seed: seed.into(),
        total,
        results,
    })
}

fn text(value: &Value, limit: usize) -> String {
    value
        .as_str()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn citation_records_match_preprint_doi_to_published_work() {
        let requested = vec!["10.48550/arxiv.2305.18290".to_owned(), "10.1234/target".to_owned()];
        let cache = citation_records(&json!({"results":[
            {"id":"https://openalex.org/W1","doi":"https://doi.org/10.1234/published", "ids":{"arxiv":"https://arxiv.org/abs/2305.18290"}, "locations":[{"doi":"https://doi.org/10.48550/arXiv.2305.18290"}],"referenced_works":["https://openalex.org/W2"]},
            {"id":"https://openalex.org/W2","doi":"https://doi.org/10.1234/target","referenced_works":[]}
        ]}), &requested, now()).unwrap();
        assert_eq!(cache[&requested[0]].id.as_deref(), Some("W1"));
        assert_eq!(cache[&requested[0]].references, ["W2"]);
        assert!(cache[&requested[0]].checked_aliases);
    }

    #[test]
    fn citation_cache_matches_scoped_ids_persists_and_ignores_external_references() {
        let local = CitationMap {
            papers: [("a", "10.1234/a"), ("b", "10.1234/b"), ("missing", "10.1234/missing")]
                .into_iter().map(|(id, doi)| prometheia_library::CitationMapPaper {
                    id: id.into(), title: id.into(), authors: vec![], doi: Some(doi.into()),
                }).collect(),
            edges: vec![], indexed_papers: 0,
        };
        let requested: Vec<_> = local.papers.iter().filter_map(|paper| paper.doi.clone()).collect();
        let cache = citation_records(&json!({"results": [
            {"id":"https://openalex.org/W1","doi":"https://doi.org/10.1234/A", "referenced_works":["https://openalex.org/W2", "https://openalex.org/W2", "https://openalex.org/W1", "https://openalex.org/W7"]},
            {"id":"https://openalex.org/W2","doi":"https://doi.org/10.1234/b", "referenced_works":[]},
            {"id":"https://openalex.org/W7","doi":"https://doi.org/10.1234/outside", "referenced_works":[]}
        ]}), &requested, now()).unwrap();
        assert_eq!(cache.len(), 3);
        assert!(cache["10.1234/missing"].id.is_none());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("openalex-citation-cache.json");
        save_cache(&path, &cache).unwrap();
        let restored = load_cache(&path);
        assert_eq!(citation_edges(&local, &restored), vec![OpenAlexEdge { from: "a".into(), to: "b".into(), work_id: "W1".into() }]);
        let graph = enrich_citation_map(local, dir.path(), false);
        assert_eq!(graph.openalex_checked, 3);
        assert_eq!(graph.openalex_edges.len(), 1);
    }

    #[test]
    fn citation_count_requires_a_numeric_value_and_normalizes_the_doi() {
        assert_eq!(
            count_record(&json!({"doi":"https://doi.org/10.1234/Study","cited_by_count":17})),
            Some(("10.1234/study".into(), 17))
        );
        assert!(count_record(&json!({"doi":"https://doi.org/10.1234/study"})).is_none());
        assert!(count_record(&json!({"doi":null,"cited_by_count":17})).is_none());
    }

    #[test]
    fn citing_works_keep_reviewable_metadata_and_ignore_duplicate_or_invalid_rows() {
        let paper = json!({
            "id": "https://openalex.org/W2",
            "doi": "https://doi.org/10.1234/Article",
            "display_name": "A follow-up",
            "publication_year": 2025,
            "type": "preprint",
            "authorships": [{"author":{"display_name":"Ana García"}}],
            "primary_location": {"source":{"display_name":"arXiv"}}
        });
        let response = json!({
            "meta": {"count": 24},
            "results": [paper, paper, {"id":"https://other.invalid/W3","display_name":"Invalid"},
                        {"id":"https://openalex.org/W1","display_name":"Seed"}]
        });
        let result = citing_results("W1", &response).unwrap();
        assert_eq!(result.total, 24);
        assert_eq!(result.results.len(), 1);
        let first = &result.results[0];
        assert_eq!(first.doi.as_deref(), Some("10.1234/article"));
        assert_eq!(first.publication, "arXiv");
        assert_eq!(first.authors, ["Ana García"]);
        assert_eq!(first.kind, "preprint");
        assert_eq!(work_url("W2").unwrap(), "https://openalex.org/W2");
        assert!(work_url("W2?redirect=https://example.com").is_err());
    }

    #[test]
    #[ignore = "queries OpenAlex without an API key"]
    fn finds_recent_works_citing_a_live_article() {
        let works = citing_works("10.1038/s41586-020-2649-2").unwrap().unwrap();
        assert_eq!(works.seed, "W3035965352");
        assert!(works.total > RESULT_LIMIT as u64);
        assert!(!works.results.is_empty());
        assert!(works.results.len() <= RESULT_LIMIT);
    }
}
