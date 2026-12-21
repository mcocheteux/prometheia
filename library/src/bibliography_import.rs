use crate::{Creator, Error, Library, Result, research::normalize_doi};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Deserialize)]
pub struct BibliographyReference {
    pub title: String,
    pub kind: String,
    pub fields: BTreeMap<String, String>,
    pub creators: Vec<Creator>,
    pub tags: Vec<String>,
}

#[derive(Default, Debug, Serialize)]
pub struct BibliographyImportReport {
    pub added: usize,
    pub existing: usize,
    pub conflicts: usize,
}

impl Library {
    pub fn import_bibtex_references(
        &self,
        references: &[BibliographyReference],
        collection: Option<&str>,
        preview: bool,
    ) -> Result<BibliographyImportReport> {
        self.import_bibliography(references, collection, preview)
    }

    pub fn import_bibliography(
        &self,
        references: &[BibliographyReference],
        collection: Option<&str>,
        preview: bool,
    ) -> Result<BibliographyImportReport> {
        if references.is_empty() || references.len() > 10_000 {
            return Err(Error::Invalid(
                "Choose a bibliography containing 1 to 10,000 titled references.".into(),
            ));
        }
        let mut connection = self.connect()?;
        let behavior = if preview {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        };
        let tx = connection.transaction_with_behavior(behavior)?;
        if let Some(id) = collection {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM collections WHERE id=?1)",
                [id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(Error::Invalid("Choose an existing collection.".into()));
            }
        }

        let mut ids = HashMap::new();
        let mut dois: HashMap<String, HashSet<String>> = HashMap::new();
        {
            let mut statement = tx.prepare(
                "SELECT r.id,coalesce(m.keeper,r.id),coalesce(json_extract(r.fields,'$.DOI'),'')
                 FROM refs r LEFT JOIN merged_refs m ON m.alias=r.id
                 WHERE r.kind NOT IN ('note','attachment')",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let id: String = row.get(0)?;
                let keeper: String = row.get(1)?;
                let doi: String = row.get(2)?;
                if let Some(doi) = normalized_doi(&doi) {
                    dois.entry(doi).or_default().insert(keeper.clone());
                }
                ids.insert(id, keeper);
            }
        }
        let destination = collection.filter(|_| !preview);
        let mut next_order: i64 = match destination {
            Some(id) => tx.query_row(
                "SELECT coalesce(max(sort_order)+1,0) FROM memberships WHERE collection_id=?1",
                [id],
                |row| row.get(0),
            )?,
            None => 0,
        };
        let mut report = BibliographyImportReport::default();
        for reference in references {
            let title = reference.title.trim();
            if title.is_empty() {
                return Err(Error::Invalid(
                    "Every imported reference needs a title.".into(),
                ));
            }
            let doi = reference
                .fields
                .get("DOI")
                .and_then(|value| normalized_doi(value));
            let key = reference
                .fields
                .get("citationKey")
                .map_or("", String::as_str);
            let authors = author_names(&reference.creators);
            let identity = serde_json::to_vec(&(
                key,
                title.to_lowercase(),
                &reference.kind,
                &authors,
                reference.fields.get("date"),
            ))?;
            // Keep the original prefix so older BibTeX imports keep their identities.
            let id = format!("bibtex:{:x}", Sha256::digest(identity));
            let keeper = if let Some(keeper) = ids.get(&id) {
                Some(keeper.clone())
            } else if let Some(candidates) = doi.as_ref().and_then(|doi| dois.get(doi)) {
                if candidates.len() != 1 {
                    report.conflicts += 1;
                    continue;
                }
                candidates.iter().next().cloned()
            } else {
                None
            };
            let reference_id = if let Some(keeper) = keeper {
                report.existing += 1;
                keeper
            } else {
                report.added += 1;
                if !preview {
                    tx.execute(
                        "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,?3,?4,?5,?6)",
                        params![id,title,reference.kind,serde_json::to_string(&authors)?,
                            serde_json::to_string(&reference.fields)?,serde_json::to_string(&reference.tags)?],
                    )?;
                    if !reference.creators.is_empty() {
                        tx.execute(
                            "INSERT INTO creator_details (reference_id,creators) VALUES (?1,?2)",
                            params![id, serde_json::to_string(&reference.creators)?],
                        )?;
                    }
                }
                if let Some(doi) = doi {
                    dois.entry(doi).or_default().insert(id.clone());
                }
                id.clone()
            };
            ids.insert(id, reference_id.clone());
            if let Some(collection) = destination {
                let inserted = tx.execute(
                    "INSERT INTO memberships (collection_id,reference_id,sort_order) VALUES (?1,?2,?3)
                     ON CONFLICT(collection_id,reference_id) DO NOTHING",
                    params![collection, reference_id, next_order],
                )?;
                next_order += inserted as i64;
            }
        }
        tx.commit()?;
        Ok(report)
    }
}

fn normalized_doi(value: &str) -> Option<String> {
    let doi = normalize_doi(value);
    (doi.starts_with("10.") && doi.contains('/') && !doi.contains(char::is_whitespace))
        .then_some(doi)
}

fn author_names(creators: &[Creator]) -> Vec<String> {
    let names = |role| {
        creators
            .iter()
            .filter(move |creator| creator.role == role)
            .map(|creator| {
                [creator.given.as_str(), creator.family.as_str()]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
    };
    let authors = names("author");
    if authors.is_empty() {
        names("editor")
    } else {
        authors
    }
}
