use prometheia_library::{Annotation, Attachment, Creator, Note, Reference, Snapshot};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, HashMap, hash_map::Entry};
use std::hash::Hash;

pub struct DesktopCatalog(pub Snapshot);

struct Repeated<'a, T: ?Sized> {
    indices: HashMap<&'a T, Option<usize>>,
    values: Vec<&'a T>,
}

impl<'a, T: Eq + Hash + ?Sized> Repeated<'a, T> {
    fn new() -> Self {
        Self {
            indices: HashMap::new(),
            values: Vec::new(),
        }
    }

    fn observe(&mut self, value: &'a T) {
        match self.indices.entry(value) {
            Entry::Vacant(slot) => {
                slot.insert(None);
            }
            Entry::Occupied(mut slot) if slot.get().is_none() => {
                slot.insert(Some(self.values.len()));
                self.values.push(value);
            }
            Entry::Occupied(_) => {}
        }
    }

    fn index(&self, value: &T) -> Option<usize> {
        self.indices.get(value).copied().flatten()
    }
}

impl Serialize for DesktopCatalog {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let snapshot = &self.0;
        let mut fields = Repeated::new();
        let mut authors = Repeated::new();
        let mut creators = Repeated::new();
        for item in &snapshot.references {
            for (name, value) in &item.fields {
                if value.len() >= 12 && !(name == "title" && value == &item.title) {
                    fields.observe(value.as_str());
                }
            }
            if !item.authors.is_empty() {
                authors.observe(item.authors.as_slice());
            }
            if !item.creators.is_empty() {
                creators.observe(item.creators.as_slice());
            }
        }

        let mut object = serializer.serialize_map(Some(8))?;
        object.serialize_entry("noteBodiesDeferred", &true)?;
        object.serialize_entry("latestAgentNote", &snapshot.latest_agent_note)?;
        object.serialize_entry("latestAgentPdfDownload", &snapshot.latest_agent_pdf_download)?;
        object.serialize_entry("collections", &snapshot.collections)?;
        object.serialize_entry("fieldValues", &fields.values)?;
        object.serialize_entry("authorLists", &authors.values)?;
        object.serialize_entry("creatorLists", &creators.values)?;
        object.serialize_entry(
            "references",
            &References {
                rows: &snapshot.references,
                fields: &fields,
                authors: &authors,
                creators: &creators,
            },
        )?;
        object.end()
    }
}

struct References<'a> {
    rows: &'a [Reference],
    fields: &'a Repeated<'a, str>,
    authors: &'a Repeated<'a, [String]>,
    creators: &'a Repeated<'a, [Creator]>,
}

impl Serialize for References<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut rows = serializer.serialize_seq(Some(self.rows.len()))?;
        for item in self.rows {
            rows.serialize_element(&ReferenceRow {
                id: &item.id,
                title: &item.title,
                kind: &item.kind,
                fields: Fields(&item.fields, &item.title, self.fields),
                authors: present(&item.authors).map(|list| RepeatedList::from(list, self.authors)),
                creators: present(&item.creators)
                    .map(|list| RepeatedList::from(list, self.creators)),
                tags: present(&item.tags),
                collections: present(&item.collections),
                attachments: present(&item.attachments),
                notes: present(&item.notes),
                annotations: present(&item.annotations),
                starred: item.starred,
                zotero_key: item.zotero_key.as_deref(),
            })?;
        }
        rows.end()
    }
}

fn present<T>(items: &[T]) -> Option<&[T]> {
    (!items.is_empty()).then_some(items)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReferenceRow<'a> {
    id: &'a str,
    title: &'a str,
    kind: &'a str,
    fields: Fields<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    authors: Option<RepeatedList<'a, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    creators: Option<RepeatedList<'a, Creator>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tags: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    collections: Option<&'a [String]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attachments: Option<&'a [Attachment]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<&'a [Note]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    annotations: Option<&'a [Annotation]>,
    starred: bool,
    zotero_key: Option<&'a str>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum RepeatedList<'a, T> {
    Inline(&'a [T]),
    Shared(usize),
}

impl<'a, T: Eq + Hash> RepeatedList<'a, T> {
    fn from(list: &'a [T], pool: &Repeated<'a, [T]>) -> Self {
        pool.index(list).map_or(Self::Inline(list), Self::Shared)
    }
}

struct Fields<'a>(&'a BTreeMap<String, String>, &'a str, &'a Repeated<'a, str>);

impl Serialize for Fields<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut fields = serializer.serialize_map(Some(self.0.len()))?;
        for (name, value) in self.0 {
            if name == "title" && value == self.1 {
                // Null marks a copy of the title already on this reference.
                fields.serialize_entry(name, &None::<&str>)?;
            } else if let Some(index) = self.2.index(value.as_str()) {
                fields.serialize_entry(name, &index)?;
            } else {
                fields.serialize_entry(name, value)?;
            }
        }
        fields.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reference(title: &str, field_title: &str, role: &str) -> Reference {
        Reference {
            id: title.into(),
            title: title.into(),
            kind: "journalArticle".into(),
            fields: BTreeMap::from([
                ("title".into(), field_title.into()),
                ("date".into(), "2025-01-30 January 2025".into()),
            ]),
            authors: vec!["Ada Lovelace".into()],
            creators: vec![Creator {
                given: "Ada".into(),
                family: "Lovelace".into(),
                role: role.into(),
                literal: false,
            }],
            tags: vec![],
            collections: vec![],
            attachments: vec![],
            notes: vec![],
            annotations: vec![],
            starred: false,
            zotero_key: None,
        }
    }

    #[test]
    fn shares_equal_metadata_and_preserves_a_distinct_title_and_creator_role() {
        let catalog = DesktopCatalog(Snapshot {
            references: vec![
                reference("First paper", "First paper", "author"),
                reference("Second paper", "Second paper", "author"),
                reference("Edited title", "Original title", "editor"),
            ],
            collections: vec![],
            latest_agent_note: None,
            latest_agent_pdf_download: None,
        });
        let wire = serde_json::to_value(catalog).unwrap();
        assert_eq!(wire["fieldValues"], json!(["2025-01-30 January 2025"]));
        assert_eq!(wire["authorLists"], json!([["Ada Lovelace"]]));
        assert_eq!(wire["creatorLists"].as_array().unwrap().len(), 1);
        assert_eq!(wire["creatorLists"][0][0]["role"], "author");
        for row in &wire["references"].as_array().unwrap()[..2] {
            assert_eq!(row["fields"], json!({"title": null, "date": 0}));
            assert_eq!(row["authors"], 0);
            assert_eq!(row["creators"], 0);
        }
        let edited = &wire["references"][2];
        assert_eq!(edited["fields"]["title"], "Original title");
        assert_eq!(edited["creators"][0]["role"], "editor");
    }
}
