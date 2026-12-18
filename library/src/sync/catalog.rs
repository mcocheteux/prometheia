use super::{SyncConflict, SyncSide};
use crate::{Error, Result};
use rusqlite::{Connection, params_from_iter, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

type Row = Vec<Value>;
type Rows = BTreeMap<String, Row>;

pub(super) struct SyncReview {
    choices: BTreeMap<String, SyncSide>,
    pub fields: Vec<SyncConflict>,
}

impl SyncReview {
    pub fn new(choices: BTreeMap<String, SyncSide>) -> Self {
        Self {
            choices,
            fields: Vec::new(),
        }
    }

    pub fn complete(&self) -> bool {
        self.choices.len() == self.fields.len()
            && self
                .fields
                .iter()
                .all(|field| self.choices.contains_key(&field.id))
    }
}

struct MergeRecord<'a> {
    table: &'a Table,
    key: &'a str,
    label: String,
    review: Option<&'a mut SyncReview>,
    storage_revision: Option<&'a str>,
}

impl MergeRecord<'_> {
    fn pick<T: Serialize + Copy>(
        &mut self,
        field: &str,
        values: (T, T, T),
        preferred: Option<T>,
        display: impl Fn(T) -> Value,
    ) -> Result<T> {
        if let Some(value) = preferred {
            return Ok(value);
        }
        let (left, right, base) = values;
        let Some(review) = self.review.as_deref_mut() else {
            let section = if field == "Record" {
                self.table.name.into()
            } else {
                format!("reference {field}")
            };
            return Err(conflict(&section, self.key));
        };
        // A decision is valid only for the exact values presented for review.
        let bytes = serde_json::to_vec(&(
            self.storage_revision,
            self.table.name,
            self.key,
            field,
            left,
            right,
            base,
        ))?;
        let id = format!("{:x}", Sha256::digest(bytes));
        let side = review.choices.get(&id).copied();
        let (shown_left, shown_right) = (display(left), display(right));
        let preview = |value: &Value, other: &Value| {
            (!value.is_null()).then(|| conflict_preview(value, other))
        };
        review.fields.push(SyncConflict {
            id,
            record: self.label.clone(),
            field: field.into(),
            local: preview(&shown_left, &shown_right),
            remote: preview(&shown_right, &shown_left),
            storage_revision: self.storage_revision.map(str::to_owned),
        });
        Ok(if matches!(side, Some(SyncSide::Remote)) {
            right
        } else {
            left
        })
    }
}

fn conflict_preview(value: &Value, other: &Value) -> Value {
    const LIMIT: usize = 1800;
    if let Some(text) = value.as_str() {
        let shared_prefix = other
            .as_str()
            .filter(|other| *other != text)
            .map_or(0, |other| {
                text.chars().zip(other.chars()).take_while(|(a, b)| a == b).count()
            });
        let start = if text.chars().count() > LIMIT {
            shared_prefix.saturating_sub(LIMIT / 4)
        } else {
            0
        };
        let mut chars = text.chars().skip(start);
        let mut preview = if start > 0 { "…".into() } else { String::new() };
        preview.extend(chars.by_ref().take(LIMIT));
        if chars.next().is_some() {
            preview.push('…');
        }
        Value::String(preview)
    } else if let Some(values) = value.as_object() {
        Value::Object(values.iter().map(|(key, value)| {
            (key.clone(), conflict_preview(value, other.get(key).unwrap_or(&Value::Null)))
        }).collect())
    } else {
        value.clone()
    }
}

fn display_row(table: &Table, row: Option<&Row>) -> Value {
    let Some(row) = row else {
        return Value::Null;
    };
    Value::Object(
        table
            .columns
            .split(',')
            .zip(row)
            .skip(table.keys)
            .filter(|(name, value)| {
                !value.is_null()
                    && !name.ends_with("_id")
                    && !matches!(*name, "zotero_key" | "digest" | "position" | "sort_index")
            })
            .map(|(name, value)| (name.into(), value.clone()))
            .collect(),
    )
}

struct Table {
    name: &'static str,
    columns: &'static str,
    keys: usize,
}

const TABLES: &[Table] = &[
    Table {
        name: "refs",
        columns: "id,title,kind,authors,fields,tags,zotero_key,starred",
        keys: 1,
    },
    Table {
        name: "collections",
        columns: "id,parent_id,name,library",
        keys: 1,
    },
    Table {
        name: "memberships",
        columns: "collection_id,reference_id,sort_order",
        keys: 2,
    },
    Table {
        name: "attachments",
        columns: "id,reference_id,title,filename,digest",
        keys: 1,
    },
    Table {
        name: "notes",
        columns: "id,reference_id,attachment_id,title,html",
        keys: 1,
    },
    Table {
        name: "annotations",
        columns: "id,attachment_id,kind,text,comment,color,page_label,position,sort_index,author",
        keys: 1,
    },
    Table {
        name: "annotation_edits",
        columns: "annotation_id,text,comment,color,deleted",
        keys: 1,
    },
    Table {
        name: "note_edits",
        columns: "note_id,title,plain_text,deleted",
        keys: 1,
    },
    Table {
        name: "creator_details",
        columns: "reference_id,creators",
        keys: 1,
    },
    Table {
        name: "zotero_membership_exclusions",
        columns: "collection_id,reference_id",
        keys: 2,
    },
    Table { name: "deleted_references", columns: "reference_id", keys: 1 },
    Table {
        name: "deleted_zotero_collections",
        columns: "collection_id",
        keys: 1,
    },
];

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Catalog {
    rows: BTreeMap<String, Rows>,
}

impl Catalog {
    pub fn read(connection: &Connection) -> Result<Self> {
        let mut rows = BTreeMap::new();
        for table in TABLES {
            let mut query =
                connection.prepare(&format!("SELECT {} FROM {}", table.columns, table.name))?;
            let count = query.column_count();
            let mut found = query.query([])?;
            let mut records = BTreeMap::new();
            while let Some(row) = found.next()? {
                let mut record = Vec::new();
                for index in 0..count {
                    let value = match row.get::<_, SqlValue>(index)? {
                        SqlValue::Null => Value::Null,
                        SqlValue::Text(text) => Value::String(text),
                        SqlValue::Integer(number) => Value::from(number),
                        _ => {
                            return Err(Error::Invalid(
                                "This library contains an unsupported sync field.".into(),
                            ));
                        }
                    };
                    record.push(value);
                }
                records.insert(key(&record, table.keys)?, record);
            }
            if !records.is_empty() {
                rows.insert(table.name.into(), records);
            }
        }
        Ok(Self { rows })
    }

    pub fn validate(&self) -> Result<()> {
        for (name, rows) in &self.rows {
            let table = TABLES
                .iter()
                .find(|table| table.name == name)
                .ok_or_else(|| {
                    Error::Invalid("A remote revision contains an unsupported table.".into())
                })?;
            let count = table.columns.split(',').count();
            for (record_key, record) in rows {
                if record.len() != count || key(record, table.keys)? != *record_key {
                    return Err(Error::Invalid(
                        "A remote revision contains an invalid record.".into(),
                    ));
                }
                for value in record {
                    sql(value)?;
                }
            }
        }
        Ok(())
    }

    pub fn merge(
        left_catalog: &Self,
        right_catalog: &Self,
        base: &Self,
        preferred: Option<&Self>,
        mut review: Option<&mut SyncReview>,
        storage_revision: Option<&str>,
    ) -> Result<Self> {
        // A deletion tombstone applies to every replica, including a device that has not synced before.
        let deleted: BTreeSet<String> = [left_catalog, right_catalog, base].into_iter()
            .filter_map(|catalog| catalog.rows.get("deleted_references"))
            .flat_map(|rows| rows.values().filter_map(|row| row[0].as_str().map(str::to_owned))).collect();
        let cleaned_left;
        let cleaned_right;
        let cleaned_base;
        let cleaned_preferred;
        let (left_catalog, right_catalog, base, preferred) = if deleted.is_empty() {
            (left_catalog, right_catalog, base, preferred)
        } else {
            cleaned_left = left_catalog.without_deleted_references(&deleted);
            cleaned_right = right_catalog.without_deleted_references(&deleted);
            cleaned_base = base.without_deleted_references(&deleted);
            cleaned_preferred = preferred.map(|catalog| catalog.without_deleted_references(&deleted));
            (&cleaned_left, &cleaned_right, &cleaned_base, cleaned_preferred.as_ref())
        };
        let mut merged = BTreeMap::new();
        for table in TABLES {
            let left = left_catalog.rows.get(table.name);
            let right = right_catalog.rows.get(table.name);
            let base = base.rows.get(table.name);
            let keys: BTreeSet<&String> = left
                .into_iter()
                .chain(right)
                .chain(base)
                .flat_map(|rows| rows.keys())
                .collect();
            let mut records = BTreeMap::new();
            for key in keys {
                let l = left.and_then(|rows| rows.get(key));
                let r = right.and_then(|rows| rows.get(key));
                let old = base.and_then(|rows| rows.get(key));
                let removal = matches!(table.name, "zotero_membership_exclusions" | "deleted_zotero_collections" | "deleted_references");
                // An absent removal record is not an undo. A live folder or
                // membership below is the affirmative change that clears it.
                let matching = if removal { Some(l.or(r)) } else { three_way(l, r, old, None) };
                let result = match matching {
                    Some(row) => row.cloned(),
                    None => {
                        let chosen = preferred.map(|catalog| {
                            catalog.rows.get(table.name).and_then(|rows| rows.get(key))
                        });
                        let label = if review.is_some() {
                            left_catalog
                                .record_label(table, l)
                                .or_else(|| right_catalog.record_label(table, r))
                                .unwrap_or_else(|| table.name.replace('_', " "))
                        } else {
                            String::new()
                        };
                        let mut record = MergeRecord {
                            table,
                            key,
                            label,
                            review: review.as_deref_mut(),
                            storage_revision,
                        };
                        match (l, r, old, chosen) {
                            (Some(l), Some(r), Some(old), None | Some(Some(_)))
                                if table.name == "refs" =>
                            {
                                Some(merge_reference(&mut record, l, r, old, chosen.flatten())?)
                            }
                            _ => record
                                .pick("Record", (l, r, old), chosen, |row| display_row(table, row))?
                                .cloned(),
                        }
                    }
                };
                if let Some(record) = result {
                    records.insert(key.clone(), record);
                }
            }
            if !records.is_empty() {
                merged.insert(table.name.into(), records);
            }
        }
        let mut catalog = Self { rows: merged };
        catalog.promote_children_of_removed_folders([base, left_catalog, right_catalog]);
        catalog.keep_zotero_removals();
        Ok(catalog)
    }

    fn without_deleted_references(&self, deleted: &BTreeSet<String>) -> Self {
        let mut catalog = self.clone();
        let removed = |value: &Value| value.as_str().is_some_and(|id| deleted.contains(id));
        let attachments: BTreeSet<String> = catalog.rows.get("attachments").into_iter().flat_map(|rows| rows.values())
            .filter(|row| removed(&row[1])).filter_map(|row| row[0].as_str().map(str::to_owned)).collect();
        let attachment_removed = |value: &Value| value.as_str().is_some_and(|id| attachments.contains(id));
        let notes: BTreeSet<String> = catalog.rows.get("notes").into_iter().flat_map(|rows| rows.values())
            .filter(|row| removed(&row[1]) || attachment_removed(&row[2])).filter_map(|row| row[0].as_str().map(str::to_owned)).collect();
        let annotations: BTreeSet<String> = catalog.rows.get("annotations").into_iter().flat_map(|rows| rows.values())
            .filter(|row| attachment_removed(&row[1])).filter_map(|row| row[0].as_str().map(str::to_owned)).collect();
        for (table, rows) in &mut catalog.rows {
            rows.retain(|_, row| !match table.as_str() {
                "refs" | "creator_details" => removed(&row[0]),
                "memberships" | "zotero_membership_exclusions" => removed(&row[1]),
                "attachments" => attachment_removed(&row[0]),
                "notes" | "note_edits" => row[0].as_str().is_some_and(|id| notes.contains(id)),
                "annotations" | "annotation_edits" => row[0].as_str().is_some_and(|id| annotations.contains(id)),
                _ => false,
            });
        }
        catalog.rows.retain(|_, rows| !rows.is_empty());
        // Propagate tombstones even when a prior catalog lacked this table.
        let tombstones = catalog.rows.entry("deleted_references".into()).or_default();
        for id in deleted {
            let row = vec![Value::String(id.clone())];
            if let Ok(key) = key(&row, 1) { tombstones.insert(key, row); }
        }
        catalog
    }

    pub fn has_reference_removals(&self) -> bool {
        self.rows.contains_key("deleted_references")
    }

    pub fn has_zotero_removals(&self) -> bool {
        self.rows.contains_key("zotero_membership_exclusions")
            || self.rows.contains_key("deleted_zotero_collections")
    }

    pub fn same_library(&self, other: &Self) -> bool {
        TABLES.iter().filter(|table| {
            !matches!(table.name, "zotero_membership_exclusions" | "deleted_zotero_collections" | "deleted_references")
        }).all(|table| self.rows.get(table.name) == other.rows.get(table.name))
    }

    fn keep_zotero_removals(&mut self) {
        if let Some(mut rows) = self.rows.remove("zotero_membership_exclusions") {
            let memberships = self.rows.get("memberships");
            let collections = self.rows.get("collections");
            let references = self.rows.get("refs");
            let exists = |records: Option<&Rows>, id: &[Value]| {
                records.is_some_and(|records| key(id, 1).is_ok_and(|id| records.contains_key(&id)))
            };
            rows.retain(|id, row| {
                exists(collections, &row[..1]) && exists(references, &row[1..])
                    && !memberships.is_some_and(|records| records.contains_key(id))
            });
            if !rows.is_empty() {
                self.rows.insert("zotero_membership_exclusions".into(), rows);
            }
        }
        if let Some(mut rows) = self.rows.remove("deleted_zotero_collections") {
            rows.retain(|id, _| !self.rows.get("collections").is_some_and(|table| table.contains_key(id)));
            if !rows.is_empty() {
                self.rows.insert("deleted_zotero_collections".into(), rows);
            }
        }
    }

    fn promote_children_of_removed_folders(&mut self, sources: [&Self; 3]) {
        let known_parents: BTreeMap<_, _> = sources.iter().rev()
            .filter_map(|source| source.rows.get("collections"))
            .flat_map(|folders| folders.values().filter_map(|row| row[0].as_str().map(|id| (id, &row[1]))))
            .collect();
        let folders = self.rows.entry("collections".into()).or_default();
        let surviving: BTreeSet<_> = folders.values().filter_map(|row| row[0].as_str().map(str::to_owned)).collect();
        for row in folders.values_mut() {
            let mut parent = row[1].clone();
            let mut seen = BTreeSet::new();
            while let Some(id) = parent.as_str().filter(|id| !surviving.contains(*id)) {
                if !seen.insert(id.to_owned()) {
                    break;
                }
                let Some(old) = known_parents.get(id) else { break };
                parent = (*old).clone();
            }
            row[1] = parent;
        }
        if folders.is_empty() {
            self.rows.remove("collections");
        }
        if let Some(memberships) = self.rows.get_mut("memberships") {
            memberships.retain(|_, row| row[0].as_str().is_none_or(|id|
                surviving.contains(id) || !known_parents.contains_key(id)));
            if memberships.is_empty() {
                self.rows.remove("memberships");
            }
        }
    }

    pub fn removed_zotero_folders<'a>(
        &self,
        history: impl Iterator<Item = &'a Self>,
    ) -> BTreeSet<&'a str> {
        let current = self.rows.get("collections");
        history
            .filter_map(|catalog| catalog.rows.get("collections"))
            .flat_map(|folders| folders.iter())
            .filter(|(key, _)| !current.is_some_and(|folders| folders.contains_key(*key)))
            .filter_map(|(_, row)| row[0].as_str().filter(|id| id.starts_with("zotero:")))
            .collect()
    }

    fn record_label(&self, table: &Table, row: Option<&Row>) -> Option<String> {
        let row = row?;
        let value = |index: usize| row.get(index)?.as_str();
        let lookup = |name: &str, id: &str| {
            self.rows
                .get(name)?
                .get(&serde_json::to_string(&[id]).ok()?)
        };
        let title = |id| lookup("refs", id)?.get(1)?.as_str();
        let annotation_title = |row: &Row| {
            let attachment = lookup("attachments", row.get(1)?.as_str()?)?;
            title(attachment.get(1)?.as_str()?).map(|title| format!("Highlight · {title}"))
        };
        let label = match table.name {
            "refs" => value(1)?.into(),
            "collections" => format!("Collection · {}", value(2)?),
            "memberships" => format!("Collection membership · {}", title(value(1)?)?),
            "attachments" => format!("Attachment · {}", value(3)?),
            "notes" => format!("Note · {}", title(value(1)?)?),
            "annotations" => annotation_title(row)?,
            "creator_details" => format!("Authors · {}", title(value(0)?)?),
            "note_edits" => format!(
                "Note · {}",
                title(lookup("notes", value(0)?)?.get(1)?.as_str()?)?
            ),
            "annotation_edits" => annotation_title(lookup("annotations", value(0)?)?)?,
            _ => return None,
        };
        Some(label.chars().take(400).collect())
    }

    pub fn apply(&self, before: &Self, tx: &Connection) -> Result<()> {
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        for table in TABLES.iter().rev() {
            let Some(previous) = before.rows.get(table.name) else {
                continue;
            };
            let next = self.rows.get(table.name);
            let predicate = table
                .columns
                .split(',')
                .take(table.keys)
                .enumerate()
                .map(|(index, column)| format!("{column}=?{}", index + 1))
                .collect::<Vec<_>>()
                .join(" AND ");
            let mut delete =
                tx.prepare(&format!("DELETE FROM {} WHERE {predicate}", table.name))?;
            for (key, old_row) in previous {
                if !next.is_some_and(|records| records.contains_key(key)) {
                    delete.execute(params_from_iter(
                        old_row[..table.keys]
                            .iter()
                            .map(sql)
                            .collect::<Result<Vec<_>>>()?,
                    ))?;
                }
            }
        }
        for table in TABLES {
            let Some(next) = self.rows.get(table.name) else {
                continue;
            };
            let previous = before.rows.get(table.name);
            let columns: Vec<_> = table.columns.split(',').collect();
            let arguments = (1..=columns.len())
                .map(|index| format!("?{index}"))
                .collect::<Vec<_>>()
                .join(",");
            let updates = columns[table.keys..]
                .iter()
                .map(|name| format!("{name}=excluded.{name}"))
                .collect::<Vec<_>>()
                .join(",");
            let keys = columns[..table.keys].join(",");
            let conflict = if updates.is_empty() {
                "DO NOTHING".into()
            } else {
                format!("DO UPDATE SET {updates}")
            };
            let mut upsert = tx.prepare(&format!("INSERT INTO {} ({}) VALUES ({arguments}) ON CONFLICT({keys}) {conflict}", table.name, table.columns))?;
            for (key, new_row) in next {
                if previous.and_then(|records| records.get(key)) != Some(new_row) {
                    upsert.execute(params_from_iter(
                        new_row.iter().map(sql).collect::<Result<Vec<_>>>()?,
                    ))?;
                }
            }
        }
        Ok(())
    }

    pub fn removed_memberships<'a>(
        &self,
        history: impl Iterator<Item = &'a Self>,
    ) -> BTreeSet<(&'a str, &'a str)> {
        let memberships = self.rows.get("memberships");
        history
            .filter_map(|catalog| catalog.rows.get("memberships"))
            .flat_map(|rows| rows.iter())
            .filter(|(key, _)| !memberships.is_some_and(|rows| rows.contains_key(*key)))
            .filter_map(|(_, row)| row[0].as_str().zip(row[1].as_str()))
            .collect()
    }

    pub fn reconcile_zotero_memberships(
        tx: &Connection,
        removed: BTreeSet<(&str, &str)>,
    ) -> Result<()> {
        let mut exclude = tx.prepare(
            "INSERT OR IGNORE INTO zotero_membership_exclusions (collection_id,reference_id)
             SELECT c.id,r.id FROM collections c JOIN refs r ON r.id=?2 AND r.zotero_key IS NOT NULL
             WHERE c.id=?1",
        )?;
        for (collection, reference) in removed {
            exclude.execute([collection, reference])?;
        }
        // An explicitly re-added member in the merged catalog is live again.
        tx.execute(
            "DELETE FROM zotero_membership_exclusions AS old
             WHERE EXISTS (
                SELECT 1 FROM memberships m
                WHERE m.collection_id=old.collection_id AND m.reference_id=old.reference_id
             )",
            [],
        )?;
        Ok(())
    }

    pub fn references(&self) -> usize {
        self.rows.get("refs").map_or(0, BTreeMap::len)
    }

    pub fn pdfs(&self) -> Result<BTreeSet<String>> {
        self.rows
            .get("attachments")
            .into_iter()
            .flat_map(|rows| rows.values())
            .filter_map(|row| row.get(4))
            .filter(|value| !value.is_null())
            .map(|value| {
                value
                    .as_str()
                    .filter(|digest| super::digest_name(digest))
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        Error::Invalid("A remote revision contains an invalid PDF digest.".into())
                    })
            })
            .collect()
    }
}

// A missing value is itself a possible change. The outer option records whether
// the caller supplied a preference or whether the values could be reconciled.
fn three_way<T: PartialEq + Copy>(left: T, right: T, base: T, preferred: Option<T>) -> Option<T> {
    if left == right || right == base {
        Some(left)
    } else if left == base {
        Some(right)
    } else {
        preferred
    }
}

fn conflict(section: &str, key: &str) -> Error {
    Error::SyncConflict {
        section: section.into(),
        key: key.into(),
    }
}

fn merge_reference(
    record: &mut MergeRecord<'_>,
    left: &Row,
    right: &Row,
    base: &Row,
    preferred: Option<&Row>,
) -> Result<Row> {
    record
        .table
        .columns
        .split(',')
        .enumerate()
        .map(|(index, column)| {
            let (left, right, base) = (&left[index], &right[index], &base[index]);
            let preferred = preferred.map(|row| &row[index]);
            if let Some(value) = three_way(left, right, base, None) {
                return Ok(value.clone());
            }
            if column == "fields" {
                return merge_reference_fields(record, left, right, base, preferred);
            }
            Ok(record
                .pick(column, (left, right, base), preferred, Value::clone)?
                .clone())
        })
        .collect()
}

fn merge_reference_fields(
    record: &mut MergeRecord<'_>,
    left: &Value,
    right: &Value,
    base: &Value,
    preferred: Option<&Value>,
) -> Result<Value> {
    fn decode(value: &Value) -> Result<BTreeMap<String, String>> {
        let text = value
            .as_str()
            .ok_or_else(|| Error::Invalid("Invalid synced reference metadata.".into()))?;
        Ok(serde_json::from_str(text)?)
    }
    let (left, right, base) = (decode(left)?, decode(right)?, decode(base)?);
    let preferred = preferred.map(decode).transpose()?;
    let fields: BTreeSet<_> = left.keys().chain(right.keys()).chain(base.keys()).collect();
    let mut merged = BTreeMap::new();
    for field in fields {
        let values = (left.get(field), right.get(field), base.get(field));
        let chosen = preferred.as_ref().map(|fields| fields.get(field));
        let value = if let Some(value) = three_way(values.0, values.1, values.2, chosen) {
            value
        } else {
            record.pick(field, values, chosen, |value| {
                value.map_or(Value::Null, |text| Value::String(text.clone()))
            })?
        };
        if let Some(value) = value {
            merged.insert(field, value);
        }
    }
    Ok(Value::String(serde_json::to_string(&merged)?))
}

fn key(record: &[Value], columns: usize) -> Result<String> {
    let identity = &record[..columns];
    if identity.iter().any(|value| !value.is_string()) {
        return Err(Error::Invalid("A sync record has an invalid ID.".into()));
    }
    Ok(serde_json::to_string(identity)?)
}

fn sql(value: &Value) -> Result<SqlValue> {
    match value {
        Value::Null => Ok(SqlValue::Null),
        Value::String(text) => Ok(SqlValue::Text(text.clone())),
        Value::Number(number) => number
            .as_i64()
            .map(SqlValue::Integer)
            .ok_or_else(|| Error::Invalid("A sync record has an invalid number.".into())),
        _ => Err(Error::Invalid("A sync record has an invalid field.".into())),
    }
}
