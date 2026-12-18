use crate::doi::{doi_payload, identifier, resolver_url};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn arxiv_id(input: &str) -> Option<String> {
    let input = input.trim();
    let lower = input.to_ascii_lowercase();
    let candidate = if let Some(id) = lower.strip_prefix("10.48550/arxiv.") {
        id
    } else if let Some(id) = lower.strip_prefix("arxiv:") {
        id.trim()
    } else {
        let uri = lower.parse::<ureq::http::Uri>().ok()?;
        if !matches!(uri.scheme_str(), Some("https" | "http"))
            || !matches!(uri.authority()?.as_str(), "arxiv.org" | "www.arxiv.org" | "export.arxiv.org" | "doi.org")
        {
            return None;
        }
        let path = uri.path();
        // Keep the candidate independent of the URI's lifetime.
        return if uri.host() == Some("doi.org") {
            arxiv_id(path.strip_prefix('/')?)
        } else {
            validated_id(path.strip_prefix("/abs/").or_else(|| path.strip_prefix("/pdf/"))?.trim_end_matches(".pdf"))
        };
    };
    validated_id(candidate)
}

fn validated_id(candidate: &str) -> Option<String> {
    let base = match candidate.rsplit_once('v') {
        Some((base, version)) if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => candidate,
    };
    let valid = if let Some((archive, number)) = base.split_once('/') {
        !archive.is_empty() && !archive.contains("..")
            && archive.bytes().all(|b| b.is_ascii_alphabetic() || b.is_ascii_digit() || b == b'-' || b == b'.')
            && number.len() == 7 && number.bytes().all(|b| b.is_ascii_digit())
    } else if let Some((date, number)) = base.split_once('.') {
        date.len() == 4 && date.bytes().all(|b| b.is_ascii_digit())
            && (4..=5).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
    } else { false };
    valid.then(|| candidate.to_owned())
}

fn unique_id(ids: impl Iterator<Item = String>) -> Option<String> {
    let ids: BTreeSet<_> = ids.map(|id| {
        if let Some((base, version)) = id.rsplit_once('v') {
            if !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit()) { return base.to_owned(); }
        }
        id
    }).collect();
    if ids.len() == 1 { ids.into_iter().next() } else { None }
}

fn from_record(record: &Value, doi: &str) -> Option<String> {
    let found = record["doi"].as_str().and_then(|value| identifier(value).ok());
    if found.as_deref() != Some(doi) { return None; }
    let locations = record["locations"].as_array().into_iter().flatten();
    let candidates = locations.flat_map(|location| [
        &location["landing_page_url"], &location["pdf_url"], &location["doi"]
    ]).chain(std::iter::once(&record["ids"]["arxiv"]));
    unique_id(candidates.filter_map(Value::as_str).filter_map(|value| {
        arxiv_id(value).or_else(|| validated_id(value))
    }))
}

pub fn resolve(fields: &BTreeMap<String, String>) -> Result<String, String> {
    let doi = fields.get("DOI").and_then(|value| identifier(value).ok());
    let direct = doi.as_deref().and_then(arxiv_id).or_else(|| unique_id(
        ["url", "archiveID", "extra"].into_iter().filter_map(|key| fields.get(key)).flat_map(|field| field.lines()).filter_map(arxiv_id)
    ));
    if let Some(id) = direct { return Ok(id); }
    let doi = doi.ok_or("No arXiv identifier or DOI is available for this paper.")?;
    let resolver = resolver_url(&doi)?;
    let url = format!("https://api.openalex.org/works/{resolver}?select=doi,ids,locations");
    doi_payload(&url, "OpenAlex")?
        .as_ref()
        .and_then(|record| from_record(record, &doi))
        .ok_or_else(|| "No confirmed arXiv version was found for this DOI.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_arxiv_identifiers_and_hosts() {
        assert_eq!(arxiv_id("10.48550/arXiv.2305.18290").as_deref(), Some("2305.18290"));
        assert_eq!(arxiv_id("https://arxiv.org/pdf/hep-th/9901001v2.pdf").as_deref(), Some("hep-th/9901001v2"));
        assert_eq!(arxiv_id("https://arxiv.org.evil.com/pdf/2305.18290"), None);
        assert_eq!(arxiv_id("https://arxiv.org/pdf/../2305.18290"), None);
    }

    #[test]
    fn only_uses_locations_of_matching_work() {
        let record = json!({"doi":"https://doi.org/10.1234/paper", "locations":[{"pdf_url":"https://arxiv.org/pdf/2305.18290"}]});
        assert_eq!(from_record(&record, "10.1234/paper").as_deref(), Some("2305.18290"));
        assert_eq!(from_record(&record, "10.1234/different"), None);
    }
}
