use super::{ALLOWED, AgentLibrary, discovery::doi_link, not_shared, require_enabled};
use crate::{Creator, Error, Result, research::normalize_doi};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Mapping {
    types: BTreeMap<String, String>,
    fields: BTreeMap<String, Vec<String>>,
    roles: BTreeMap<String, Vec<String>>,
}

fn mapping() -> &'static Mapping {
    static MAPPING: OnceLock<Mapping> = OnceLock::new();
    MAPPING.get_or_init(|| {
        serde_json::from_str(include_str!("../citation-metadata.json"))
            .expect("citation metadata mapping is valid")
    })
}

pub(crate) fn metadata_aliases(field: &str) -> &'static [String] {
    mapping()
        .fields
        .get(field)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

pub(crate) fn is_author(role: &str) -> bool {
    mapping().roles["author"]
        .iter()
        .any(|author| author == role)
}

impl AgentLibrary {
    pub fn citation_records(&self, papers: &[String]) -> Result<Vec<Value>> {
        if papers.is_empty() || papers.len() > 25 {
            return Err(Error::Invalid(
                "Choose between one and 25 papers for citations.".into(),
            ));
        }
        self.read(|tx, enabled| {
            require_enabled(enabled)?;
            citation_records(tx, papers)
        })
    }
}

pub(super) fn citation_records(tx: &rusqlite::Connection, papers: &[String]) -> Result<Vec<Value>> {
    if papers.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = tx.prepare(&format!(
        "SELECT r.title,r.kind,r.fields,r.authors,coalesce(c.creators,'[]')
                 FROM refs r LEFT JOIN creator_details c ON c.reference_id=r.id
                 WHERE r.id=?1 AND r.kind<>'note' AND {ALLOWED}"
    ))?;
    papers
        .iter()
        .map(|id| {
            let mut rows = query.query([id])?;
            let Some(row) = rows.next()? else {
                return Ok(json!({ "paper_id": id, "error": not_shared().to_string() }));
            };
            let title: String = row.get(0)?;
            let kind: String = row.get(1)?;
            let fields = serde_json::from_str(&row.get::<_, String>(2)?)?;
            let authors = serde_json::from_str::<Vec<String>>(&row.get::<_, String>(3)?)?;
            let creators = serde_json::from_str::<Vec<Creator>>(&row.get::<_, String>(4)?)?;
            Ok(json!({
                "paper_id": id,
                "csl_json": record(id, &title, &kind, &fields, &authors, &creators)
            }))
        })
        .collect()
}

fn record(
    id: &str,
    title: &str,
    kind: &str,
    fields: &BTreeMap<String, String>,
    authors: &[String],
    creators: &[Creator],
) -> Value {
    let rules = mapping();
    let mut record = Map::new();
    let kind = rules.types.get(kind).map_or("document", String::as_str);
    record.insert("id".into(), json!(id));
    record.insert("type".into(), json!(kind));
    record.insert("title".into(), json!(title));

    for (property, names) in &rules.fields {
        if let Some(value) = names
            .iter()
            .filter_map(|name| fields.get(name))
            .find(|text| !text.trim().is_empty())
        {
            record.insert(property.clone(), json!(value));
        }
    }
    for (property, roles) in &rules.roles {
        let names = if creators.is_empty() && property == "author" {
            authors
                .iter()
                .filter_map(|author| fallback_name(author))
                .collect::<Vec<_>>()
        } else {
            creators
                .iter()
                .filter(|creator| roles.contains(&creator.role))
                .filter_map(creator_name)
                .collect()
        };
        if !names.is_empty() {
            record.insert(property.clone(), json!(names));
        }
    }
    for (source, property) in [("date", "issued"), ("accessDate", "accessed")] {
        if let Some(date) = fields.get(source).and_then(|raw| date_parts(raw)) {
            record.insert(property.into(), date);
        }
    }
    if let Some(doi) = fields.get("DOI").filter(|doi| doi_link(doi).is_some()) {
        record.insert("DOI".into(), json!(normalize_doi(doi)));
    }
    if let Some(url) = ["url", "URL"]
        .iter()
        .filter_map(|key| fields.get(*key))
        .find(|url| bibliographic_url(url))
    {
        record.insert("URL".into(), json!(url.trim()));
    }
    Value::Object(record)
}

fn bibliographic_url(raw: &str) -> bool {
    url::Url::parse(raw.trim()).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn creator_name(person: &Creator) -> Option<Value> {
    let given = person.given.trim();
    let family = person.family.trim();
    if person.literal || family.is_empty() {
        let literal = [given, family]
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        return (!literal.is_empty()).then(|| json!({"literal": literal}));
    }
    Some(personal_name(given, family))
}

fn fallback_name(raw: &str) -> Option<Value> {
    let name = raw.trim();
    if name.is_empty() {
        return None;
    }
    if let Some((family, given)) = name
        .split_once(',')
        .filter(|(family, _)| !family.trim().is_empty())
    {
        return Some(personal_name(given.trim(), family.trim()));
    }
    if let Some((given, family)) = name.rsplit_once(char::is_whitespace) {
        return Some(personal_name(given.trim(), family));
    }
    Some(json!({"literal": name}))
}

fn personal_name(given: &str, family: &str) -> Value {
    if given.is_empty() {
        json!({"family": family})
    } else {
        json!({"given": given, "family": family})
    }
}

fn date_parts(raw: &str) -> Option<Value> {
    let raw = raw
        .trim()
        .strip_prefix("0000-00-00 ")
        .unwrap_or(raw.trim())
        .trim();
    if raw.is_empty() || raw == "0000-00-00" {
        return None;
    }
    for word in raw.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-')) {
        let mut parts = word.split('-');
        let Some(year) = parts
            .next()
            .filter(|year| year.len() == 4)
            .and_then(|year| year.parse::<u16>().ok())
        else {
            continue;
        };
        let mut date = vec![year];
        if let Some(month) = parts
            .next()
            .filter(|month| month.len() == 2)
            .and_then(|month| month.parse::<u16>().ok())
            .filter(|month| (1..=12).contains(month))
        {
            date.push(month);
            if let Some(day) = parts
                .next()
                .filter(|day| day.len() == 2)
                .and_then(|day| day.parse::<u16>().ok())
                .filter(|day| (1..=31).contains(day))
            {
                date.push(day);
            }
        }
        return Some(json!({"date-parts": [date]}));
    }
    Some(json!({"literal": raw}))
}
