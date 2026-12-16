use crate::doi::{doi_payload, encoded, identifier, resolver_url};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

const API: &str = "https://api.openalex.org";
const WORK: &str = "https://openalex.org/";
const RESULT_LIMIT: usize = 12;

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
