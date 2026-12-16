use prometheia_library::{
    CitationMetrics, Creator, CrossrefNotice, CrossrefNoticeKind, CrossrefUpdate, DataCiteUpdate,
    Library, normalize_doi,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

static DOI_HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .new_agent()
});
static LAST_FILTER_REQUEST: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Serialize)]
pub struct Metadata {
    fields: BTreeMap<&'static str, String>,
    creators: Vec<Creator>,
    source: &'static str,
}

impl Metadata {
    fn new(
        mut fields: BTreeMap<&'static str, String>,
        creators: Vec<Creator>,
        source: &'static str,
    ) -> Self {
        let authors = creators
            .iter()
            .filter(|person| person.role == "author")
            .map(|person| {
                format!("{} {}", person.given, person.family)
                    .trim()
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join("; ");
        fields.insert("authors", authors);
        Self {
            fields,
            creators,
            source,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoiCandidate {
    doi: String,
    title: String,
    authors: String,
    first_author_family: String,
    journal: String,
    year: String,
}

pub fn search_title(title: &str) -> Result<Vec<DoiCandidate>, String> {
    if title.trim().is_empty() {
        return Err("Enter a paper title to search Crossref.".into());
    }
    let url = format!(
        "https://api.crossref.org/works?rows=12&select=DOI,title,author,container-title,published,issued,published-print,published-online,posted&query.title={}",
        encoded(title.trim()),
    );
    let message = crossref_list(&url)?;
    title_candidates(&message)
}

fn title_candidates(message: &Value) -> Result<Vec<DoiCandidate>, String> {
    let items = message["items"]
        .as_array()
        .ok_or("Crossref returned an incomplete list of papers.")?;
    let mut seen = BTreeSet::new();
    Ok(items
        .iter()
        .filter_map(|record| {
            let doi = identifier(record["DOI"].as_str()?).ok()?;
            let info = metadata(record, &doi).ok()?;
            if !seen.insert(doi.clone()) {
                return None;
            }
            let mut names = info.fields["authors"].split("; ").filter(|name| !name.is_empty());
            let mut authors = names.by_ref().take(2).collect::<Vec<_>>().join(", ");
            if names.next().is_some() {
                authors.push_str(" et al.");
            }
            Some(DoiCandidate {
                doi,
                title: info.fields["title"].clone(),
                authors,
                first_author_family: info.creators.iter()
                    .find(|creator| creator.role == "author")
                    .map(|creator| creator.family.clone())
                    .unwrap_or_default(),
                journal: info.fields["journal"].clone(),
                year: info.fields["year"].split('-').next().unwrap_or("").into(),
            })
        })
        .take(12)
        .collect())
}

pub(crate) fn identifier(input: &str) -> Result<String, String> {
    let stripped = normalize_doi(input);
    let doi =
        if stripped.starts_with("10.") && input.trim().to_ascii_lowercase().starts_with("http") {
            let path = stripped.split(['?', '#']).next().unwrap_or(&stripped);
            percent_encoding::percent_decode_str(path)
                .decode_utf8()
                .map_err(|_| "Enter a valid DOI.")?
                .to_ascii_lowercase()
        } else {
            stripped
        };
    let Some((registration, suffix)) = doi.split_once('/') else {
        return Err("Enter a DOI such as 10.1038/s41586-020-2649-2.".into());
    };
    if !registration.strip_prefix("10.").is_some_and(|id| {
        (4..=9).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())
    }) || suffix.is_empty()
        || doi.len() > 512
        || doi.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("Enter a valid DOI.".into());
    }
    Ok(doi)
}

pub fn lookup(library: &Library, input: &str) -> Result<Metadata, String> {
    let doi = identifier(input)?;
    let Some(record) = crossref_message(&work_url(&doi))? else {
        let record = datacite_record(&doi)?.ok_or(NO_DOI_RECORD)?;
        let metadata = datacite_metadata(&record, &doi)?;
        cache_datacite(library, &doi, &record)?;
        return Ok(metadata);
    };
    let metadata = metadata(&record, &doi)?;
    cache_metrics(library, &metadata.fields["doi"], &record)?;
    Ok(metadata)
}

pub fn metrics(
    library: &Library,
    input: &str,
    refresh: bool,
) -> Result<Option<CitationMetrics>, String> {
    let doi = identifier(input)?;
    if refresh {
        let count = if let Some(record) = crossref_message(&work_url(&doi))? {
            let update = crossref_update(doi.clone(), &record);
            let count = update.citation_count;
            library
                .save_crossref_updates(&[update])
                .map_err(|error| error.to_string())?;
            count
        } else if let Some(record) = datacite_record(&doi)? {
            let update = datacite_update(doi.clone(), &record);
            let count = update.citation_count;
            library
                .save_datacite_updates(&[update])
                .map_err(|error| error.to_string())?;
            count
        } else {
            None
        };
        if count.unwrap_or(0) == 0 {
            if let Ok(Some(count)) = crate::openalex::citation_count(&doi) {
                library
                    .save_openalex_counts(&[(doi.clone(), count)])
                    .map_err(|error| error.to_string())?;
            }
        }
    }
    let metrics = library
        .citation_metrics(&doi)
        .map_err(|error| error.to_string())?;
    if refresh && metrics.is_none() {
        return Err("No citation count was available for this DOI.".into());
    }
    Ok(metrics)
}

fn cache_metrics(library: &Library, doi: &str, record: &Value) -> Result<CitationMetrics, String> {
    library
        .save_crossref_updates(&[crossref_update(doi.into(), record)])
        .map_err(|error| error.to_string())?;
    saved_metrics(library, doi)
}

fn cache_datacite(library: &Library, doi: &str, record: &Value) -> Result<CitationMetrics, String> {
    library
        .save_datacite_updates(&[datacite_update(doi.to_owned(), record)])
        .map_err(|error| error.to_string())?;
    saved_metrics(library, doi)
}

fn saved_metrics(library: &Library, doi: &str) -> Result<CitationMetrics, String> {
    library
        .citation_metrics(doi)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "Could not read the saved citation count.".into())
}

fn datacite_update(doi: String, record: &Value) -> DataCiteUpdate {
    DataCiteUpdate {
        doi,
        citation_count: count(record, "citationCount"),
        reference_count: count(record, "referenceCount"),
    }
}

fn crossref_update(doi: String, record: &Value) -> CrossrefUpdate {
    let mut notices: Vec<_> = record["updated-by"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(publication_notice)
        .collect();
    notices.sort_by(|left, right| right.date.cmp(&left.date));
    CrossrefUpdate {
        doi,
        citation_count: count(record, "is-referenced-by-count"),
        reference_count: count(record, "references-count"),
        notices,
    }
}

fn publication_notice(entry: &Value) -> Option<CrossrefNotice> {
    use CrossrefNoticeKind::*;
    let kind = match entry["type"].as_str()?.trim().to_ascii_lowercase().as_str() {
        "" => return None,
        "retraction" => Retraction,
        "partial_retraction" | "partial-retraction" => PartialRetraction,
        "expression_of_concern" | "expression-of-concern" => ExpressionOfConcern,
        "correction" | "erratum" | "corrigendum" => Correction,
        "reinstatement" => Reinstatement,
        "withdrawal" => Withdrawal,
        "removal" => Removal,
        _ => Update,
    };
    Some(CrossrefNotice {
        kind,
        doi: entry["DOI"].as_str().and_then(|doi| identifier(doi).ok()),
        date: publication_date(&entry["updated"]["date-parts"][0]),
        source: entry["source"]
            .as_str()
            .filter(|value| matches!(*value, "publisher" | "retraction-watch"))
            .map(str::to_owned),
    })
}

pub fn resolver_url(input: &str) -> Result<String, String> {
    let doi = identifier(input)?;
    let path: Vec<_> = doi.split('/').map(encoded).collect();
    Ok(format!("https://doi.org/{}", path.join("/")))
}

fn count(record: &Value, key: &str) -> Option<u32> {
    record.get(key)?.as_u64()?.try_into().ok()
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchReport {
    updated: usize,
    unavailable: usize,
    invalid: usize,
}

pub fn batch_metrics(library: &Library, inputs: &[String]) -> Result<BatchReport, String> {
    if inputs.is_empty() || inputs.len() > 20 {
        return Err("Check between 1 and 20 DOIs per request.".into());
    }
    let mut report = BatchReport::default();
    let mut dois = BTreeSet::new();
    for input in inputs {
        match identifier(input) {
            Ok(doi) => {
                dois.insert(doi);
            }
            Err(_) => report.invalid += 1,
        }
    }
    let mut known = BTreeMap::new();
    let mut group = Vec::new();
    let mut bytes = 0;
    let mut records = BTreeMap::new();
    for doi in &dois {
        // A comma is a Crossref filter separator. Use the singleton endpoint
        // for DOIs that contain it or other filter syntax.
        if doi.contains([',', ':']) {
            if let Some(record) = crossref_message(&work_url(&doi))? {
                records.insert(doi.clone(), record);
            }
            std::thread::sleep(Duration::from_millis(220));
            continue;
        }
        let length = 9 + encoded(&doi).len();
        if bytes + length > 5000 && !group.is_empty() {
            fetch_group(&group, &mut records)?;
            group.clear();
            bytes = 0;
        }
        bytes += length;
        group.push(doi.clone());
    }
    if !group.is_empty() {
        fetch_group(&group, &mut records)?;
    }
    let remaining: Vec<_> = dois
        .iter()
        .filter(|doi| !records.contains_key(*doi))
        .cloned()
        .collect();
    let updates: Vec<_> = records
        .into_iter()
        .filter_map(|(doi, record)| {
            let update = crossref_update(doi, &record);
            if let Some(count) = update.citation_count {
                known.insert(update.doi.clone(), count);
            }
            (update.citation_count.is_some() || !update.notices.is_empty()).then_some(update)
        })
        .collect();
    if !updates.is_empty() {
        library
            .save_crossref_updates(&updates)
            .map_err(|error| error.to_string())?;
    }
    let datacite = datacite_batch(&remaining)?;
    for record in &datacite {
        if let Some(count) = record.citation_count {
            known.insert(record.doi.clone(), count);
        }
    }
    if !datacite.is_empty() {
        library
            .save_datacite_updates(&datacite)
            .map_err(|error| error.to_string())?;
    }
    let fallback: Vec<_> = dois
        .iter()
        .filter(|doi| known.get(*doi).copied().unwrap_or(0) == 0)
        .cloned()
        .collect();
    let openalex = crate::openalex::citation_counts(&fallback);
    if !openalex.is_empty() {
        library
            .save_openalex_counts(&openalex)
            .map_err(|error| error.to_string())?;
        known.extend(openalex);
    }
    report.updated = known.len();
    report.unavailable = dois.len() - report.updated;
    Ok(report)
}

fn fetch_group(dois: &[String], records: &mut BTreeMap<String, Value>) -> Result<(), String> {
    let filter = dois
        .iter()
        .map(|doi| format!("doi:{doi}"))
        .collect::<Vec<_>>()
        .join(",");
    let url = format!(
        "https://api.crossref.org/works?rows={}&select=DOI,is-referenced-by-count,references-count,updated-by&filter={}",
        dois.len(),
        encoded(&filter),
    );
    let mut message = crossref_list(&url)?;
    let items = message["items"]
        .as_array_mut()
        .ok_or("Crossref returned an incomplete list of papers.")?;
    for record in items {
        if let Some(doi) = record["DOI"].as_str().and_then(|doi| identifier(doi).ok())
            && dois.contains(&doi)
        {
            records.insert(doi, record.take());
        }
    }
    Ok(())
}

fn datacite_batch(dois: &[String]) -> Result<Vec<DataCiteUpdate>, String> {
    let mut records = Vec::new();
    let terms: Vec<_> = dois
        .iter()
        .map(|doi| {
            encoded(&format!(
                "\"{}\"",
                doi.replace('\\', "\\\\").replace('"', "\\\"")
            ))
        })
        .collect();
    let mut start = 0;
    while start < terms.len() {
        let mut length = 0;
        let count = terms[start..]
            .iter()
            .take_while(|term| {
                length += term.len() + "%20OR%20".len();
                length <= 6000
            })
            .count()
            .max(1);
        let end = start + count;
        let group = &dois[start..end];
        let query = terms[start..end].join("%20OR%20");
        let url = format!(
            "https://api.datacite.org/dois?query=doi%3A%28{query}%29&fields%5Bdois%5D=doi,citationCount,referenceCount&page%5Bsize%5D={}",
            group.len()
        );
        let payload = doi_payload(&url, "DataCite")?.ok_or("DataCite returned no results page.")?;
        let items = payload["data"]
            .as_array()
            .ok_or("DataCite returned an incomplete list.")?;
        let mut seen = BTreeSet::new();
        records.extend(items.iter().filter_map(|item| {
            let record = &item["attributes"];
            let doi = identifier(record["doi"].as_str()?).ok()?;
            (group.contains(&doi) && seen.insert(doi.clone())).then(|| datacite_update(doi, record))
        }));
        start = end;
    }
    Ok(records)
}

pub(crate) fn encoded(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

fn work_url(doi: &str) -> String {
    format!("https://api.crossref.org/works/{}", encoded(doi))
}

fn crossref_list(url: &str) -> Result<Value, String> {
    let mut last = LAST_FILTER_REQUEST.lock().map_err(|error| error.to_string())?;
    if let Some(started) = *last {
        std::thread::sleep(Duration::from_millis(1050).saturating_sub(started.elapsed()));
    }
    *last = Some(Instant::now());
    crossref_message(url)?.ok_or_else(|| "Crossref returned an incomplete list of papers.".into())
}

pub(crate) fn doi_payload(url: &str, source: &str) -> Result<Option<Value>, String> {
    let mut response = match DOI_HTTP
        .get(url)
        .header(
            "User-Agent",
            concat!(
                "Prometheia/",
                env!("CARGO_PKG_VERSION"),
                " (https://mattiko.com)"
            ),
        )
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(ureq::Error::StatusCode(429)) => {
            return Err(format!("{source} is busy. Try again in a minute."));
        }
        Err(error) => return Err(format!("{source} lookup failed: {error}")),
    };
    response
        .body_mut()
        .read_json()
        .map(Some)
        .map_err(|error| format!("Cannot read {source} metadata: {error}"))
}

fn crossref_message(url: &str) -> Result<Option<Value>, String> {
    let Some(mut payload) = doi_payload(url, "Crossref")? else {
        return Ok(None);
    };
    if !payload["message"].is_object() {
        return Err("Crossref returned an incomplete record.".into());
    }
    Ok(Some(payload["message"].take()))
}

fn metadata(record: &Value, doi: &str) -> Result<Metadata, String> {
    let title = text(&record["title"][0]);
    if title.is_empty() {
        return Err("Crossref returned no title for this DOI.".into());
    }
    let creators: Vec<_> = ["author", "editor", "translator"]
        .into_iter()
        .flat_map(|role| {
            record[role]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |person| {
                    let given = text(&person["given"]);
                    let family = text(&person["family"]);
                    let literal = text(&person["name"]);
                    if given.is_empty() && family.is_empty() && literal.is_empty() {
                        return None;
                    }
                    Some(Creator {
                        literal: !literal.is_empty(),
                        given: if literal.is_empty() {
                            given
                        } else {
                            String::new()
                        },
                        family: if literal.is_empty() { family } else { literal },
                        role: role.to_owned(),
                    })
                })
        })
        .collect();
    let kind = match record["type"].as_str() {
        Some("journal-article") => "journalArticle",
        Some("book" | "monograph" | "edited-book") => "book",
        Some("book-chapter" | "book-section") => "bookSection",
        Some("proceedings-article") => "conferencePaper",
        Some("posted-content") if record["subtype"] == "preprint" => "preprint",
        Some("report") => "report",
        Some("dissertation") => "thesis",
        Some("dataset") => "dataset",
        _ => "document",
    };
    let date = [
        "published",
        "issued",
        "published-online",
        "published-print",
        "posted",
    ]
    .into_iter()
    .find_map(|key| publication_date(&record[key]["date-parts"][0]))
    .unwrap_or_default();
    let pages = record["page"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| record["article-number"].as_str().unwrap_or(""));
    let fields = BTreeMap::from([
        ("title", title),
        ("kind", kind.to_owned()),
        ("year", date),
        ("journal", text(&record["container-title"][0])),
        (
            "doi",
            record["DOI"]
                .as_str()
                .and_then(|value| identifier(value).ok())
                .unwrap_or_else(|| doi.to_owned()),
        ),
        ("volume", text(&record["volume"])),
        ("issue", text(&record["issue"])),
        ("pages", pages.trim().to_owned()),
        ("publisher", text(&record["publisher"])),
        ("issn", text(&record["ISSN"][0])),
        ("isbn", text(&record["ISBN"][0])),
        ("language", text(&record["language"])),
        ("abstractNote", text(&record["abstract"])),
    ]);
    Ok(Metadata::new(fields, creators, "Crossref"))
}

const NO_DOI_RECORD: &str = "Crossref and DataCite have no public record for this DOI.";

fn datacite_record(doi: &str) -> Result<Option<Value>, String> {
    let url = format!("https://api.datacite.org/dois/{}", encoded(doi));
    let Some(mut payload) = doi_payload(&url, "DataCite")? else {
        return Ok(None);
    };
    let record = payload["data"]["attributes"].take();
    if record["doi"]
        .as_str()
        .and_then(|value| identifier(value).ok())
        .as_deref()
        != Some(doi)
    {
        return Err("DataCite returned a record for a different DOI.".into());
    }
    Ok(Some(record))
}

fn datacite_metadata(record: &Value, doi: &str) -> Result<Metadata, String> {
    let title = datacite_entry(&record["titles"], "title", |entry| {
        entry["titleType"].is_null()
    });
    let title = if title.is_empty() {
        text(&record["titles"][0]["title"])
    } else {
        title
    };
    if title.is_empty() {
        return Err("DataCite returned no title for this DOI.".into());
    }
    let creators = record["creators"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let given = text(&entry["givenName"]);
            let family = text(&entry["familyName"]);
            let literal =
                entry["nameType"] == "Organizational" || (given.is_empty() && family.is_empty());
            let (given, family) = if literal {
                (String::new(), text(&entry["name"]))
            } else {
                (given, family)
            };
            (!given.is_empty() || !family.is_empty()).then(|| Creator {
                given,
                family,
                literal,
                role: "author".into(),
            })
        })
        .collect();
    let kind = match record["types"]["resourceTypeGeneral"].as_str() {
        Some("Preprint") => "preprint",
        Some("Dataset") => "dataset",
        Some("JournalArticle") => "journalArticle",
        Some("Book") => "book",
        Some("BookChapter") => "bookSection",
        Some("ConferencePaper") => "conferencePaper",
        Some("Dissertation") => "thesis",
        Some("Report") => "report",
        _ => "document",
    };
    let year = record["publicationYear"].as_u64().unwrap_or(0);
    let date = datacite_entry(&record["dates"], "date", |entry| {
        entry["dateType"] == "Issued"
    });
    let date = date.split('T').next().unwrap_or("");
    let parts: Option<Vec<_>> = date
        .split('-')
        .map(|part| part.parse::<u64>().ok())
        .collect();
    let date = match parts {
        Some(parts) if (1..=3).contains(&parts.len()) => {
            publication_date(&serde_json::json!(parts)).unwrap_or_default()
        }
        _ if (1..=9999).contains(&year) => year.to_string(),
        _ => String::new(),
    };
    let publisher = record["publisher"]
        .as_str()
        .unwrap_or_else(|| record["publisher"]["name"].as_str().unwrap_or(""));
    let container = &record["container"];
    let fields = BTreeMap::from([
        ("title", title),
        ("doi", doi.to_owned()),
        ("kind", kind.to_owned()),
        ("year", date),
        ("journal", text(&container["title"])),
        ("volume", text(&container["volume"])),
        ("issue", text(&container["issue"])),
        ("publisher", publisher.trim().to_owned()),
        ("language", text(&record["language"])),
        (
            "abstractNote",
            datacite_entry(&record["descriptions"], "description", |entry| {
                entry["descriptionType"] == "Abstract"
            }),
        ),
    ]);
    Ok(Metadata::new(fields, creators, "DataCite"))
}

fn datacite_entry(entries: &Value, key: &str, accepts: impl Fn(&Value) -> bool) -> String {
    entries
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| accepts(entry))
        .map(|entry| text(&entry[key]))
        .find(|value| !value.is_empty())
        .unwrap_or_default()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or("").trim().to_owned()
}

fn publication_date(parts: &Value) -> Option<String> {
    let year = parts[0].as_u64().filter(|year| (1..=9999).contains(year))?;
    let Some(month) = parts[1].as_u64().filter(|month| (1..=12).contains(month)) else {
        return Some(format!("{year:04}"));
    };
    let Some(day) = parts[2].as_u64().filter(|day| (1..=31).contains(day)) else {
        return Some(format!("{year:04}-{month:02}"));
    };
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn title_search_keeps_order_and_requires_valid_unique_dois_and_titles() {
        let response = serde_json::json!({"items":[
            {"DOI":"bad-id", "title":["Invalid identifier"]},
            {"DOI":"10.1234/without-title"},
            {"DOI":"10.1234/RESULT", "title":["The field study"],
             "author":[{"given":"Ana","family":"Muñoz"},{"family":"Kim"},{"family":"Rao"}],
             "container-title":["Journal of Methods"], "published":{"date-parts":[[2022,7]]}},
            {"DOI":"10.1234/result", "title":["Duplicate identifier"]},
            {"DOI":"10.1234/other", "title":["Related field notes"]}
        ]});
        let candidates = super::title_candidates(&response).unwrap();
        assert_eq!(candidates.len(), 2);
        let hit = &candidates[0];
        assert_eq!(hit.doi, "10.1234/result");
        assert_eq!(hit.title, "The field study");
        assert_eq!(hit.authors, "Ana Muñoz, Kim et al.");
        assert_eq!(hit.first_author_family, "Muñoz");
        assert_eq!(hit.journal, "Journal of Methods");
        assert_eq!(hit.year, "2022");
        assert_eq!(candidates[1].doi, "10.1234/other");
        assert!(super::title_candidates(&serde_json::json!({})).is_err());
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn datacite_prefers_the_main_title_and_keeps_structured_and_group_authors() {
        let record = json!({
            "doi": "10.48550/arXiv.1234.56789",
            "titles": [{"title":"Translated title","titleType":"TranslatedTitle"},{"title":"Preprint title"}],
            "types": {"resourceTypeGeneral": "Preprint"},
            "publicationYear": 2024,
            "dates": [{"dateType":"Updated","date":"2026-01-02"},{"dateType":"Issued","date":"2024-07-12T00:00:00Z"}],
            "creators": [
                {"name":"Méndez, Ana","givenName":"Ana","familyName":"Méndez"},
                {"name":"Field Study Consortium","nameType":"Organizational"},
                {"name":"T. Rao"}
            ],
            "publisher": {"name": "arXiv"},
            "descriptions": [{"descriptionType":"Methods","description":"Protocol"},
                             {"descriptionType":"Abstract","description":"Study summary"}],
            "language": "en"
        });
        let result = datacite_metadata(&record, "10.48550/arxiv.1234.56789").unwrap();
        assert_eq!(result.source, "DataCite");
        assert_eq!(result.fields["title"], "Preprint title");
        assert_eq!(
            result.fields["authors"],
            "Ana Méndez; Field Study Consortium; T. Rao"
        );
        assert_eq!(result.fields["kind"], "preprint");
        assert_eq!(result.fields["year"], "2024-07-12");
        assert_eq!(result.fields["publisher"], "arXiv");
        assert_eq!(result.fields["abstractNote"], "Study summary");
        assert_eq!(result.fields["language"], "en");
        assert!(!result.creators[0].literal);
        assert!(result.creators[1].literal);
        assert!(result.creators[2].literal);
    }

    #[test]
    fn datacite_handles_a_dataset_with_only_a_publication_year() {
        let record = json!({
            "doi": "10.5061/dryad.dataset",
            "titles": [{"title": "Field archive"}],
            "types": {"resourceTypeGeneral": "Dataset"},
            "publicationYear": 2023,
            "publisher": "Dryad",
            "citationCount": 17
        });
        let result = datacite_metadata(&record, "10.5061/dryad.dataset").unwrap();
        assert_eq!(result.fields["kind"], "dataset");
        assert_eq!(result.fields["year"], "2023");
        assert_eq!(result.fields["publisher"], "Dryad");
        assert_eq!(result.fields["authors"], "");
    }

    #[test]
    #[ignore = "queries public DOI registration agencies"]
    fn doi_lookup_reads_live_crossref_and_datacite_records() {
        let work = tempfile::tempdir().unwrap();
        let library = Library::open(work.path()).unwrap();

        let crossref = lookup(&library, "10.1038/s41586-020-2649-2").unwrap();
        assert_eq!(crossref.source, "Crossref");
        assert!(
            library
                .citation_metrics(&crossref.fields["doi"])
                .unwrap()
                .is_some()
        );

        std::thread::sleep(Duration::from_millis(1100));
        let preprint = lookup(&library, "https://doi.org/10.48550/arXiv.1706.03762").unwrap();
        assert_eq!(preprint.source, "DataCite");
        assert_eq!(preprint.fields["title"], "Attention Is All You Need");
        assert_eq!(preprint.fields["kind"], "preprint");
        assert_eq!(preprint.creators.len(), 8);
        let cached = metrics(&library, &preprint.fields["doi"], false)
            .unwrap()
            .unwrap();
        assert_eq!(cached.source, "DataCite");
        assert!(cached.citation_count.is_some());
        assert!(cached.notices.is_empty());

        std::thread::sleep(Duration::from_millis(1100));
        let dataset = lookup(&library, "10.5061/dryad.qjq2bvqhq").unwrap();
        assert_eq!(dataset.source, "DataCite");
        assert_eq!(dataset.fields["kind"], "dataset");

        std::thread::sleep(Duration::from_millis(1100));
        let refreshed = metrics(&library, &dataset.fields["doi"], true)
            .unwrap()
            .unwrap();
        assert_eq!(refreshed.source, "DataCite");
        assert!(refreshed.citation_count.is_some());

        std::thread::sleep(Duration::from_millis(1100));
        let report = batch_metrics(
            &library,
            &[
                crossref.fields["doi"].clone(),
                preprint.fields["doi"].clone(),
                dataset.fields["doi"].clone(),
            ],
        )
        .unwrap();
        assert_eq!(report.updated, 3);
        assert_eq!(report.unavailable, 0);
    }

    #[test]
    #[ignore = "queries live DataCite and OpenAlex for the same public DOI"]
    fn zero_registry_count_can_be_recovered_from_openalex() {
        let work = tempfile::tempdir().unwrap();
        let library = Library::open(work.path()).unwrap();
        let doi = "10.48550/arxiv.1602.01783";
        let registry = datacite_record(doi).unwrap().unwrap();
        let primary = count(&registry, "citationCount").unwrap();
        let single = metrics(&library, doi, true).unwrap().unwrap();
        if primary == 0 {
            assert_eq!(single.source, "OpenAlex");
            assert!(single.citation_count.unwrap() > 0);
            let bulk = tempfile::tempdir().unwrap();
            let bulk_library = Library::open(bulk.path()).unwrap();
            assert_eq!(
                batch_metrics(&bulk_library, &[doi.into()]).unwrap().updated,
                1
            );
            let cached = metrics(&bulk_library, doi, false).unwrap().unwrap();
            assert_eq!(cached.source, "OpenAlex");
            assert!(cached.citation_count.unwrap() > 0);
        } else {
            assert_eq!(single.source, "DataCite");
            assert!(single.citation_count.unwrap() > 0);
        }
    }

    #[test]
    fn normalizes_resolver_links_and_rejects_non_dois() {
        assert_eq!(
            identifier(" HTTPS://DX.DOI.ORG/10.1234/Study%23Data?from=journal#ref ").unwrap(),
            "10.1234/study#data",
        );
        assert_eq!(
            identifier("DOI:10.12345/Sample").unwrap(),
            "10.12345/sample"
        );
        for input in ["https://example.org/10.1234/abc", "10.1234/", "10.1234/a b"] {
            assert!(identifier(input).is_err(), "{input}");
        }
    }

    #[test]
    fn retains_publication_details_and_structured_creators() {
        let record = json!({
            "DOI": "10.1234/ARTICLE",
            "type": "journal-article",
            "title": ["Report"],
            "published": {"date-parts": [[2026, 8, 2]]},
            "volume": "11", "issue": "5", "article-number": "e025",
            "container-title": ["Research"], "publisher": "Press",
            "ISSN": ["2049-3630"], "ISBN": ["9780000000000"], "language": "en",
            "author": [{"given": "Lina", "family": "Van der Meer"}, {"name": "Study Group"}],
            "editor": [{"given": "Anton", "family": "Müller"}],
            "abstract": "<jats:p>Methods and findings.</jats:p>"
        });
        let result = metadata(&record, "10.1234/article").unwrap();
        assert_eq!(result.fields["doi"], "10.1234/article");
        assert_eq!(result.fields["kind"], "journalArticle");
        assert_eq!(result.fields["year"], "2026-08-02");
        assert_eq!(result.fields["pages"], "e025");
        assert_eq!(result.fields["issn"], "2049-3630");
        assert_eq!(result.fields["isbn"], "9780000000000");
        assert_eq!(result.fields["language"], "en");
        assert_eq!(result.fields["authors"], "Lina Van der Meer; Study Group");
        assert_eq!(result.creators[0].family, "Van der Meer");
        assert!(result.creators[1].literal);
        assert_eq!(result.creators[2].role, "editor");
        assert!(metadata(&json!({}), "").is_err());
    }

    #[test]
    fn caches_zero_counts_separately_from_unknown_counts_without_editing_references() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::open(directory.path()).unwrap();
        let doi = "10.1234/study";
        library
            .capture(prometheia_library::Capture {
                title: "Locally edited title".into(),
                doi: doi.into(),
                ..Default::default()
            })
            .unwrap();
        let before = serde_json::to_value(library.snapshot().unwrap()).unwrap();
        assert!(metrics(&library, doi, false).unwrap().is_none());
        let zero = cache_metrics(&library, doi, &json!({"is-referenced-by-count": 0})).unwrap();
        assert_eq!(zero.citation_count, Some(0));
        assert_eq!(zero.reference_count, None);
        let refreshed = cache_metrics(
            &library,
            doi,
            &json!({"is-referenced-by-count": 325, "references-count": 44}),
        )
        .unwrap();
        let cached = metrics(&library, "https://doi.org/10.1234/STUDY", false)
            .unwrap()
            .unwrap();
        assert_eq!(cached.citation_count, Some(325));
        assert_eq!(cached.reference_count, Some(44));
        assert_eq!(cached.checked_at, refreshed.checked_at);
        assert!(cached.checked_at > 0);
        assert_eq!(
            serde_json::to_value(library.snapshot().unwrap()).unwrap(),
            before
        );
    }

    #[test]
    fn a_batch_with_only_invalid_identifiers_finishes_locally() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::open(directory.path()).unwrap();
        let report = batch_metrics(&library, &["".into(), "https://example.com".into()]).unwrap();
        assert_eq!(
            (report.updated, report.unavailable, report.invalid),
            (0, 0, 2)
        );
        assert!(batch_metrics(&library, &[]).is_err());
        assert!(batch_metrics(&library, &vec![String::new(); 21]).is_err());
    }

    #[test]
    fn caches_notices_with_provenance_and_keeps_distinct_updates() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::open(directory.path()).unwrap();
        let doi = "10.1234/study";
        cache_metrics(
            &library,
            doi,
            &json!({
                "is-referenced-by-count": 3,
                "updated-by": [
                    {"type": "retraction", "DOI": "10.1234/NOTICE", "source": "retraction-watch",
                     "updated": {"date-parts": [[2024, 7, 26]]}},
                    {"type": "reinstatement", "DOI": "10.1234/reinstated", "source": "publisher",
                     "updated": {"date-parts": [[2025]]}},
                    {"type": "expression_of_concern", "DOI": "https://example.com/notice"},
                    {}
                ],
                "update-to": [{"type": "correction", "DOI": "10.1234/earlier"}]
            }),
        )
        .unwrap();
        let cached = metrics(&library, doi, false).unwrap().unwrap();
        assert_eq!(cached.notices.len(), 3);
        assert_eq!(cached.notices[0].kind, CrossrefNoticeKind::Reinstatement);
        assert_eq!(cached.notices[0].date.as_deref(), Some("2025"));
        assert_eq!(cached.notices[1].kind, CrossrefNoticeKind::Retraction);
        assert_eq!(cached.notices[1].doi.as_deref(), Some("10.1234/notice"));
        assert_eq!(
            cached.notices[1].source.as_deref(),
            Some("retraction-watch")
        );
        assert_eq!(
            cached.notices[2].kind,
            CrossrefNoticeKind::ExpressionOfConcern
        );
        assert_eq!(cached.notices[2].doi, None);
        assert!(
            cache_metrics(&library, doi, &json!({"is-referenced-by-count": 4}))
                .unwrap()
                .notices
                .is_empty()
        );
        assert_eq!(
            resolver_url("10.1234/Notice?part#two").unwrap(),
            "https://doi.org/10%2E1234/notice%3Fpart%23two"
        );
        assert!(resolver_url("https://example.com/notice").is_err());
    }
}
