use crate::{
    Creator, Error, ImportReport, Library, MissingPdf, Result, ZoteroImportOptions,
    is_pdf_filename, query_all,
    sync::{digest_file, verified_local_pdf},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, Write};
use std::path::{Component, Path, PathBuf};
use tempfile::NamedTempFile;

const ACTIVE: &str = "NOT EXISTS (SELECT 1 FROM deletedItems d WHERE d.itemID=i.itemID)";

struct Item {
    id: String,
    key: String,
    kind: String,
    fields: BTreeMap<String, String>,
    authors: Vec<String>,
    creators: Vec<Creator>,
    tags: Vec<String>,
}
impl Item {
    fn title(&self) -> &str {
        self.fields
            .get("title")
            .filter(|s| !s.trim().is_empty())
            .map(String::as_str)
            .unwrap_or(match self.kind.as_str() {
                "note" => "Untitled note",
                "attachment" => "Untitled attachment",
                _ => "Untitled reference",
            })
    }
}
struct CollectionRecord {
    id: String,
    parent: Option<i64>,
    library: String,
    name: String,
}
struct AttachmentRecord {
    item: i64,
    reference: i64,
    filename: String,
    original: String,
    file: Option<PathBuf>,
    issue: Option<String>,
    pdf: bool,
    restoring: bool,
}
struct NoteRecord {
    item: i64,
    reference: i64,
    attachment: Option<i64>,
    title: String,
    html: String,
}
struct AnnotationRecord {
    item: i64,
    attachment: i64,
    kind: i64,
    text: String,
    comment: String,
    color: String,
    label: String,
    position: String,
    sort_index: String,
    author: String,
}
struct Zotero {
    items: BTreeMap<i64, Item>,
    references: HashSet<i64>,
    collections: BTreeMap<i64, CollectionRecord>,
    memberships: Vec<(i64, i64, i64)>,
    attachments: Vec<AttachmentRecord>,
    notes: Vec<NoteRecord>,
    annotations: Vec<AnnotationRecord>,
}

struct LinkedDirectory {
    chosen: PathBuf,
    canonical: PathBuf,
    previous: Option<PreviousLinkedDirectory>,
}

struct PreviousLinkedDirectory {
    prefix: String,
    windows: bool,
}

fn windows_absolute_path(path: &str) -> bool {
    let path = path.as_bytes();
    matches!(path, [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
        || path.starts_with(b"\\\\")
        || path.starts_with(b"//")
}

fn absolute_link_path(path: &str) -> bool {
    path.starts_with('/') || windows_absolute_path(path)
}

impl PreviousLinkedDirectory {
    fn parse(path: &str) -> Result<Self> {
        let windows = windows_absolute_path(path);
        if !absolute_link_path(path) {
            return Err(Error::Invalid(
                "Enter the full path of the original linked PDF folder.".into(),
            ));
        }
        let path = if windows {
            path.replace('\\', "/")
        } else {
            path.to_owned()
        };
        if path.split('/').any(|part| matches!(part, "." | "..")) || path.contains('\0') {
            return Err(Error::Invalid(
                "Enter the original folder path without relative segments.".into(),
            ));
        }
        if path.starts_with("//")
            && path[2..].split('/').filter(|part| !part.is_empty()).count() < 2
        {
            return Err(Error::Invalid(
                "Include both the server and share in the original network folder path.".into(),
            ));
        }
        let prefix = format!("{}/", path.trim_end_matches('/'));
        Ok(Self { prefix, windows })
    }

    fn relative(&self, path: &str) -> Option<PathBuf> {
        if self.windows {
            let path = path.replace('\\', "/");
            if path
                .get(..self.prefix.len())?
                .eq_ignore_ascii_case(&self.prefix)
            {
                return Some(PathBuf::from(&path[self.prefix.len()..]));
            }
            return None;
        }
        path.strip_prefix(&self.prefix).map(PathBuf::from)
    }
}

impl LinkedDirectory {
    fn open(path: &Path, previous: Option<&str>) -> Result<Self> {
        let chosen = std::path::absolute(path)?;
        let canonical = chosen.canonicalize()?;
        if !canonical.is_dir() {
            return Err(Error::Invalid(
                "Choose a directory for Zotero's linked files.".into(),
            ));
        }
        let previous = previous.map(PreviousLinkedDirectory::parse).transpose()?;
        Ok(Self {
            chosen,
            canonical,
            previous,
        })
    }
}

fn has_table(c: &Connection, name: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=?1 AND type IN ('table','view'))",
        [name],
        |r| r.get(0),
    )
}

impl Zotero {
    fn read(path: &Path, options: &ZoteroImportOptions<'_>) -> Result<Self> {
        let path = path.canonicalize()?;
        let root = path
            .parent()
            .ok_or_else(|| Error::Invalid("Select the Zotero database file.".into()))?;
        let previous = options
            .previous_linked_base
            .map(str::trim)
            .filter(|path| !path.is_empty());
        if previous.is_some() && options.linked_base.is_none() {
            return Err(Error::Invalid(
                "Choose the current linked PDF folder first.".into(),
            ));
        }
        let linked_base = options
            .linked_base
            .map(|path| LinkedDirectory::open(path, previous))
            .transpose()?;
        let mut connection = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        connection.busy_timeout(std::time::Duration::from_secs(3))?;
        connection.pragma_update(None, "query_only", true)?;
        connection.pragma_update(None, "trusted_schema", false)?;
        let c = connection.transaction()?;
        for name in [
            "items",
            "itemTypesCombined",
            "itemData",
            "itemDataValues",
            "fieldsCombined",
            "collections",
            "collectionItems",
            "itemAttachments",
            "itemNotes",
            "deletedItems",
        ] {
            if !has_table(&c, name)? {
                return Err(Error::Invalid("This file is not a supported Zotero library. Choose the zotero.sqlite file from the Zotero data directory.".into()));
            }
        }
        let groups: HashMap<i64, (i64, String)> = if has_table(&c, "groups")? {
            query_all(&c, "SELECT libraryID, groupID, name FROM groups", |r| {
                Ok((r.get(0)?, (r.get(1)?, r.get(2)?)))
            })?
            .into_iter()
            .collect()
        } else {
            HashMap::new()
        };
        let namespace = |library: i64| {
            groups.get(&library).map_or_else(
                || format!("library:{library}"),
                |(id, _)| format!("group:{id}"),
            )
        };
        let mut items: BTreeMap<_, _> = query_all(
            &c,
            &format!(
                "SELECT i.itemID, i.libraryID, i.key, t.typeName FROM items i
             JOIN itemTypesCombined t ON t.itemTypeID = i.itemTypeID WHERE {ACTIVE}"
            ),
            |r| {
                let item = r.get::<_, i64>(0)?;
                let key: String = r.get(2)?;
                Ok((
                    item,
                    Item {
                        id: format!("zotero:{}:{key}", namespace(r.get(1)?)),
                        key,
                        kind: r.get(3)?,
                        fields: BTreeMap::new(),
                        authors: Vec::new(),
                        creators: Vec::new(),
                        tags: Vec::new(),
                    },
                ))
            },
        )?
        .into_iter()
        .collect();

        for (id, name, value) in query_all(&c,
            "SELECT d.itemID, f.fieldName, CAST(v.value AS TEXT) FROM itemData d
             JOIN fieldsCombined f ON f.fieldID=d.fieldID JOIN itemDataValues v ON v.valueID=d.valueID
             WHERE v.value IS NOT NULL", |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?)))? {
            if let Some(item) = items.get_mut(&id) { item.fields.insert(name, value); }
        }
        let creator_columns =
            query_all(&c, "PRAGMA table_info(creators)", |r| r.get::<_, String>(1))?;
        let field_mode = if creator_columns.iter().any(|field| field == "fieldMode") {
            "coalesce(c.fieldMode,0)"
        } else {
            "0"
        };
        let (role, join) = if has_table(&c, "creatorTypes")? {
            (
                "coalesce(t.creatorType,'author')",
                "LEFT JOIN creatorTypes t ON t.creatorTypeID=ic.creatorTypeID",
            )
        } else {
            ("'author'", "")
        };
        for (id, creator) in query_all(&c, &format!(
            "SELECT ic.itemID,coalesce(c.firstName,''),coalesce(c.lastName,''),{role},{field_mode}
             FROM itemCreators ic JOIN creators c ON c.creatorID=ic.creatorID {join} ORDER BY ic.itemID,ic.orderIndex"
        ), |r| Ok((r.get::<_, i64>(0)?, Creator {
            given:r.get(1)?, family:r.get(2)?, role:r.get(3)?, literal:r.get(4)?,
        })))? {
            let name = format!("{} {}", creator.given, creator.family).trim().to_owned();
            if let Some(item) = items.get_mut(&id).filter(|_| !name.is_empty()) {
                item.authors.push(name);
                item.creators.push(creator);
            }
        }
        for (id, tag) in query_all(
            &c,
            "SELECT it.itemID, t.name FROM itemTags it JOIN tags t ON t.tagID=it.tagID ORDER BY t.name",
            |r| Ok((r.get::<_, i64>(0)?, r.get(1)?)),
        )? {
            if let Some(item) = items.get_mut(&id) {
                item.tags.push(tag);
            }
        }

        let collection_sql = if has_table(&c, "deletedCollections")? {
            "SELECT collectionID, parentCollectionID, libraryID, key, collectionName FROM collections
             WHERE collectionID NOT IN (SELECT collectionID FROM deletedCollections)"
        } else {
            "SELECT collectionID, parentCollectionID, libraryID, key, collectionName FROM collections"
        };
        let collections: BTreeMap<_, _> = query_all(&c, collection_sql, |r| {
            let library = r.get(2)?;
            Ok((
                r.get::<_, i64>(0)?,
                CollectionRecord {
                    id: format!("zotero:{}:{}", namespace(library), r.get::<_, String>(3)?),
                    parent: r.get(1)?,
                    name: r.get(4)?,
                    library: groups
                        .get(&library)
                        .map_or_else(|| "My Library".into(), |(_, name)| name.clone()),
                },
            ))
        })?
        .into_iter()
        .collect();

        let mut references: HashSet<_> = items
            .iter()
            .filter(|(_, row)| !matches!(row.kind.as_str(), "note" | "attachment" | "annotation"))
            .map(|(id, _)| *id)
            .collect();
        let mut parent_map = HashMap::new();
        let mut attachments = Vec::new();
        let raw_files = query_all(
            &c,
            "SELECT itemID, parentItemID, coalesce(path,''), coalesce(contentType,'') FROM itemAttachments",
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )?;
        for (id, parent, original, mime) in raw_files {
            let Some(item) = items.get(&id) else { continue };
            let reference = parent.unwrap_or(id);
            if !items.contains_key(&reference) {
                continue;
            }
            let filename = original
                .trim_start_matches("storage:")
                .trim_start_matches("attachments:")
                .rsplit(['/', '\\'])
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("Attachment")
                .to_owned();
            let pdf = mime.eq_ignore_ascii_case("application/pdf") || is_pdf_filename(&filename);
            let (file, issue) = if pdf {
                match resolve_attachment(root, linked_base.as_ref(), &item.key, &original) {
                    Ok(file) => (Some(file), None),
                    Err(reason) => (None, Some(reason.into())),
                }
            } else {
                (None, None)
            };
            references.insert(reference);
            parent_map.insert(id, reference);
            attachments.push(AttachmentRecord {
                item: id,
                reference,
                filename,
                original,
                file,
                issue,
                pdf,
                restoring: false,
            });
        }

        let mut notes = Vec::new();
        for (id, parent, title, html) in query_all(
            &c,
            "SELECT itemID, parentItemID, coalesce(title,''), coalesce(note,'') FROM itemNotes",
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )? {
            let Some(item) = items.get_mut(&id) else {
                continue;
            };
            if item.kind == "note" && !title.is_empty() {
                item.fields
                    .entry("title".into())
                    .or_insert_with(|| title.clone());
            }
            let owner = if parent_map.contains_key(&id) {
                id
            } else {
                parent.unwrap_or(id)
            };
            let attached = parent_map.contains_key(&owner);
            let reference = parent_map.get(&owner).copied().unwrap_or(owner);
            if !items.contains_key(&reference) {
                continue;
            }
            references.insert(reference);
            notes.push(NoteRecord {
                item: id,
                reference,
                attachment: attached.then_some(owner),
                title,
                html,
            });
        }

        let mut annotations = Vec::new();
        if has_table(&c, "itemAnnotations")? {
            let columns = query_all(&c, "PRAGMA table_info(itemAnnotations)", |r| {
                r.get::<_, String>(1)
            })?;
            let author = if columns.iter().any(|name| name == "authorName") {
                "coalesce(authorName,'')"
            } else {
                "''"
            };
            annotations = query_all(&c, &format!(
                "SELECT itemID,parentItemID,type,coalesce(text,''),coalesce(comment,''),coalesce(color,''),
                 coalesce(pageLabel,''),coalesce(position,''),coalesce(sortIndex,''),{author} FROM itemAnnotations"),
                |r| Ok(AnnotationRecord { item:r.get(0)?, attachment:r.get(1)?, kind:r.get(2)?,
                    text:r.get(3)?, comment:r.get(4)?, color:r.get(5)?, label:r.get(6)?,
                    position:r.get(7)?, sort_index:r.get(8)?, author:r.get(9)? }))?;
            annotations.retain(|row| {
                items.contains_key(&row.item) && parent_map.contains_key(&row.attachment)
            });
        }

        let memberships = query_all(
            &c,
            "SELECT collectionID, itemID, orderIndex FROM collectionItems",
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )?
        .into_iter()
        .filter_map(|(collection, item, order)| {
            let reference = if references.contains(&item) {
                item
            } else {
                *parent_map.get(&item).or_else(|| {
                    notes
                        .iter()
                        .find(|row| row.item == item)
                        .map(|row| &row.reference)
                })?
            };
            collections
                .contains_key(&collection)
                .then_some((collection, reference, order))
        })
        .collect();

        Ok(Self {
            items,
            references,
            collections,
            memberships,
            attachments,
            notes,
            annotations,
        })
    }

    fn exclude_deleted_references(&mut self, db: &Connection) -> Result<()> {
        let deleted: HashSet<String> = query_all(db, "SELECT reference_id FROM deleted_references", |row| row.get(0))?.into_iter().collect();
        let removed: HashSet<_> = self.references.iter().copied().filter(|id| deleted.contains(&self.items[id].id)).collect();
        if removed.is_empty() { return Ok(()); }
        let attachments: HashSet<_> = self.attachments.iter().filter(|row| removed.contains(&row.reference)).map(|row| row.item).collect();
        self.references.retain(|id| !removed.contains(id));
        self.memberships.retain(|(_, reference, _)| !removed.contains(reference));
        self.attachments.retain(|row| !attachments.contains(&row.item));
        self.notes.retain(|row| !removed.contains(&row.reference) && !row.attachment.is_some_and(|id| attachments.contains(&id)));
        self.annotations.retain(|row| !attachments.contains(&row.attachment));
        Ok(())
    }

    fn resolve_pdfs(
        &mut self,
        library: &Library,
        db: &Connection,
        locations: Option<&BTreeMap<String, PathBuf>>,
    ) -> Result<()> {
        let mut existing = db.prepare("SELECT digest FROM attachments WHERE id=?1")?;
        let mut unmatched: HashSet<_> = locations.into_iter().flat_map(BTreeMap::keys).collect();
        for row in self.attachments.iter_mut().filter(|row| row.pdf) {
            let id = &self.items[&row.item].id;
            unmatched.remove(id);
            let digest: Option<Option<String>> =
                existing.query_row([id], |r| r.get(0)).optional()?;
            if let Some(digest) = digest.as_ref().and_then(Option::as_deref)
                && let Some(path) = library.available_pdf(digest)
                && verified_local_pdf(&path, digest)?
            {
                row.file = None;
                row.issue = None;
                continue;
            }
            if let Some(selected) = locations.and_then(|paths| paths.get(id)) {
                let path = selected_pdf(selected)?;
                row.file = Some(path);
                row.issue = None;
            }
            row.restoring = digest.is_some() && row.file.is_some();
        }
        if !unmatched.is_empty() {
            return Err(Error::Invalid(
                "The Zotero database changed. Review the missing PDFs again.".into(),
            ));
        }
        Ok(())
    }

    fn report(&self, db: &Connection) -> Result<ImportReport> {
        let mut existing = db.prepare("SELECT EXISTS(SELECT 1 FROM refs WHERE id=?1)")?;
        let mut existing_references = 0;
        for id in &self.references {
            if existing.query_row([&self.items[id].id], |r| r.get(0))? {
                existing_references += 1;
            }
        }
        let highlights = self.annotations.iter().filter(|row| row.kind == 1).count();
        let mut missing_pdfs: Vec<_> = self
            .attachments
            .iter()
            .filter_map(|row| {
                row.issue.as_ref().map(|reason| MissingPdf {
                    id: self.items[&row.item].id.clone(),
                    title: self.items[&row.reference].title().into(),
                    filename: row.filename.clone(),
                    reason: reason.clone(),
                    linked_path: absolute_link_path(&row.original).then(|| row.original.clone()),
                })
            })
            .collect();
        missing_pdfs.sort_by(|a, b| (&a.title, &a.filename).cmp(&(&b.title, &b.filename)));
        Ok(ImportReport {
            references: self.references.len(),
            collections: self.collections.len(),
            memberships: self.memberships.len(),
            notes: self.notes.len(),
            highlights,
            other_annotations: self.annotations.len() - highlights,
            pdfs: self
                .attachments
                .iter()
                .filter(|row| row.pdf && row.issue.is_none())
                .count(),
            restored_pdfs: self.attachments.iter().filter(|row| row.restoring).count(),
            existing_references,
            missing_pdfs,
        })
    }

    fn write(&self, tx: &Connection, objects: &mut ObjectFiles) -> Result<()> {
        for id in &self.references {
            let item = &self.items[id];
            tx.execute(
                "INSERT INTO refs (id,title,kind,authors,fields,tags,zotero_key) VALUES (?1,?2,?3,?4,?5,?6,?7)
                 ON CONFLICT(id) DO NOTHING",
                params![item.id,item.title(),item.kind,serde_json::to_string(&item.authors)?,
                    serde_json::to_string(&item.fields)?,serde_json::to_string(&item.tags)?,item.key],
            )?;
            if !item.creators.is_empty() {
                tx.execute(
                    "INSERT INTO creator_details (reference_id,creators)
                     SELECT id,?2 FROM refs WHERE id=?1 AND authors=?3
                     ON CONFLICT(reference_id) DO NOTHING",
                    params![
                        item.id,
                        serde_json::to_string(&item.creators)?,
                        serde_json::to_string(&item.authors)?
                    ],
                )?;
            }
        }
        let deleted_folders: HashSet<String> = query_all(
            tx, "SELECT collection_id FROM deleted_zotero_collections", |row| row.get(0),
        )?.into_iter().collect();
        for collection in self.collections.values() {
            if deleted_folders.contains(&collection.id) {
                continue;
            }
            // A new Zotero subfolder under a removed folder belongs under its nearest surviving ancestor.
            let mut parent = collection.parent.and_then(|id| self.collections.get(&id));
            let mut seen = HashSet::new();
            while let Some(folder) = parent.filter(|folder| deleted_folders.contains(&folder.id)) {
                if !seen.insert(&folder.id) {
                    parent = None;
                    break;
                }
                parent = folder.parent.and_then(|id| self.collections.get(&id));
            }
            // Folder names and parents may have been edited in Prometheia. Keep them on reimport.
            tx.execute(
                "INSERT INTO collections (id,parent_id,name,library) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(id) DO UPDATE SET library=excluded.library",
                params![collection.id,parent.map(|row| &row.id),collection.name,collection.library],
            )?;
        }
        crate::validate_folder_tree(tx)?;
        for (collection, reference, order) in &self.memberships {
            tx.execute(
                "INSERT INTO memberships (collection_id,reference_id,sort_order)
                 SELECT ?1,?2,?3 WHERE EXISTS (SELECT 1 FROM collections WHERE id=?1) AND NOT EXISTS (
                     SELECT 1 FROM zotero_membership_exclusions WHERE collection_id=?1 AND reference_id=?2
                 ) ON CONFLICT(collection_id,reference_id) DO NOTHING",
                params![
                    self.collections[collection].id,
                    self.items[reference].id,
                    order
                ],
            )?;
        }
        for record in &self.attachments {
            let item = &self.items[&record.item];
            let digest = record
                .file
                .as_deref()
                .map(|file| objects.copy_pdf(file))
                .transpose()?;
            tx.execute(
                "INSERT INTO attachments (id,reference_id,title,filename,digest,source_path) VALUES (?1,?2,?3,?4,?5,?6)
                 ON CONFLICT(id) DO UPDATE SET title=excluded.title, filename=excluded.filename,
                    digest=coalesce(excluded.digest,attachments.digest), source_path=excluded.source_path",
                params![item.id,self.items[&record.reference].id,item.fields.get("title").unwrap_or(&record.filename),
                    record.filename,digest,record.original])?;
            if record.pdf {
                tx.execute(
                    "INSERT INTO zotero_pdf_status (attachment_id,issue) VALUES (?1,?2)
                     ON CONFLICT(attachment_id) DO UPDATE SET issue=excluded.issue",
                    params![item.id, record.issue],
                )?;
            }
        }
        for record in &self.notes {
            tx.execute("INSERT INTO notes (id,reference_id,attachment_id,title,html) VALUES (?1,?2,?3,?4,?5)
                        ON CONFLICT(id) DO UPDATE SET title=excluded.title, html=excluded.html",
                params![self.items[&record.item].id,self.items[&record.reference].id,
                    record.attachment.map(|id| &self.items[&id].id),record.title,record.html])?;
        }
        for record in &self.annotations {
            tx.execute("INSERT INTO annotations (id,attachment_id,kind,text,comment,color,page_label,position,sort_index,author)
                        VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                        ON CONFLICT(id) DO UPDATE SET kind=excluded.kind,text=excluded.text,comment=excluded.comment,
                        color=excluded.color,page_label=excluded.page_label,position=excluded.position,
                        sort_index=excluded.sort_index,author=excluded.author",
                params![self.items[&record.item].id,self.items[&record.attachment].id,record.kind,
                    record.text,record.comment,record.color,record.label,record.position,record.sort_index,record.author])?;
        }
        Ok(())
    }
}

fn resolve_attachment(
    root: &Path,
    linked: Option<&LinkedDirectory>,
    key: &str,
    content: &str,
) -> std::result::Result<PathBuf, &'static str> {
    let stored = content.strip_prefix("storage:");
    let (base, relative) = if let Some(name) = stored {
        if key.is_empty() || !key.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err("Invalid Zotero attachment key");
        }
        (root.join("storage").join(key), PathBuf::from(name))
    } else {
        let linked = linked.ok_or("Choose the linked PDF folder")?;
        let relative = if let Some(relative) = content.strip_prefix("attachments:") {
            PathBuf::from(relative.replace('\\', "/"))
        } else {
            // Compare against the path as selected as well as its canonical form.
            // In particular, Windows canonical paths use a different drive prefix.
            let absolute = Path::new(content);
            absolute
                .strip_prefix(&linked.chosen)
                .or_else(|_| absolute.strip_prefix(&linked.canonical))
                .map(Path::to_owned)
                .ok()
                .or_else(|| linked.previous.as_ref()?.relative(content))
                .ok_or("Outside the selected linked PDF folder")?
        };
        (linked.canonical.clone(), relative)
    };
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("Invalid attachment path");
    }
    let base = if stored.is_some() {
        let base = base.canonicalize().map_err(|_| "Attachment not found")?;
        if !base.starts_with(root.join("storage")) {
            return Err("Outside the Zotero storage folder");
        }
        base
    } else {
        base
    };
    let path = base
        .join(relative)
        .canonicalize()
        .map_err(|_| "Attachment not found")?;
    if !path.starts_with(&base) || !path.is_file() {
        return Err("Outside the expected attachment folder");
    }
    let file = File::open(&path).map_err(|_| "Attachment is unreadable")?;
    if !pdf_header(file).unwrap_or(false) {
        return Err("File is not a readable PDF");
    }
    Ok(path)
}

fn selected_pdf(path: &Path) -> Result<PathBuf> {
    let path = path.canonicalize()?;
    if !path.is_file() || !pdf_header(File::open(&path)?)? {
        return Err(Error::Invalid("Choose a readable PDF file.".into()));
    }
    Ok(path)
}

fn pdf_header(mut file: impl Read) -> std::io::Result<bool> {
    let mut buffer = Vec::new();
    (&mut file).take(1024).read_to_end(&mut buffer)?;
    Ok(buffer.windows(5).any(|window| window == b"%PDF-"))
}

struct ObjectFiles {
    directory: PathBuf,
    added: Vec<PathBuf>,
    committed: bool,
}
impl ObjectFiles {
    fn new(library: &Library) -> Self {
        Self {
            directory: library.directory.join("pdfs"),
            added: Vec::new(),
            committed: false,
        }
    }
    fn copy_pdf(&mut self, path: &Path) -> Result<String> {
        let mut input = BufReader::new(File::open(path)?);
        if !input.get_ref().metadata()?.is_file() || !pdf_header(&mut input)? {
            return Err(Error::Invalid(
                "The attachment is not a readable PDF.".into(),
            ));
        }
        input.rewind()?;
        let mut staged = NamedTempFile::new_in(&self.directory)?;
        let mut hash = Sha256::new();
        let mut buffer = [0; 64 * 1024];
        loop {
            let size = input.read(&mut buffer)?;
            if size == 0 {
                break;
            }
            hash.update(&buffer[..size]);
            staged.write_all(&buffer[..size])?;
        }
        let digest = format!("{:x}", hash.finalize());
        let target = self.directory.join(format!("{digest}.pdf"));
        staged.as_file().sync_all()?;
        match staged.persist_noclobber(&target) {
            Ok(_) => self.added.push(target),
            Err(error)
                if error.error.kind() == std::io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(&target)?.file_type().is_file() => {
                if digest_file(&target)? != digest {
                    error.file.persist(&target).map_err(|error| error.error)?;
                }
            }
            Err(error) => return Err(error.error.into()),
        }
        Ok(digest)
    }
}
impl Drop for ObjectFiles {
    fn drop(&mut self) {
        if !self.committed {
            for path in &self.added {
                let _ = fs::remove_file(path);
            }
        }
    }
}

pub(super) fn preview(
    library: &Library,
    path: &Path,
    options: &ZoteroImportOptions<'_>,
) -> Result<ImportReport> {
    let mut source = Zotero::read(path, options)?;
    let mut db = library.connect()?;
    let tx = db.transaction()?;
    source.exclude_deleted_references(&tx)?;
    source.resolve_pdfs(library, &tx, options.locations)?;
    source.report(&tx)
}

pub(super) fn import(
    library: &Library,
    path: &Path,
    options: &ZoteroImportOptions<'_>,
) -> Result<ImportReport> {
    let mut source = Zotero::read(path, options)?;
    let mut db = library.connect()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut objects = ObjectFiles::new(library);
    source.exclude_deleted_references(&tx)?;
    source.resolve_pdfs(library, &tx, options.locations)?;
    let report = source.report(&tx)?;
    source.write(&tx, &mut objects)?;
    // Once SQLite starts committing, a later import can safely reuse these immutable objects.
    objects.committed = true;
    tx.commit()?;
    Ok(report)
}

pub(super) fn locate_pdf(library: &Library, attachment: &str, path: &Path) -> Result<()> {
    let path = selected_pdf(path)?;
    let mut db = library.connect()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let (filename, digest, known_pdf): (String, Option<String>, bool) = tx
        .query_row(
            "SELECT a.filename,a.digest,z.attachment_id IS NOT NULL FROM attachments a
         LEFT JOIN zotero_pdf_status z ON a.id=z.attachment_id WHERE a.id=?1",
            [attachment],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| Error::Invalid("This attachment is no longer in the library.".into()))?;
    if !known_pdf && digest.is_none() && !is_pdf_filename(&filename) {
        return Err(Error::Invalid("This attachment is not a PDF.".into()));
    }
    if let Some(digest) = digest.as_deref()
        && let Some(path) = library.available_pdf(digest)
        && verified_local_pdf(&path, digest)?
    {
        return Err(Error::Invalid(
            "This attachment already has a local PDF.".into(),
        ));
    }
    let mut objects = ObjectFiles::new(library);
    let digest = objects.copy_pdf(&path)?;
    tx.execute(
        "UPDATE attachments SET digest=?1 WHERE id=?2",
        params![digest, attachment],
    )?;
    tx.execute(
        "UPDATE zotero_pdf_status SET issue=NULL WHERE attachment_id=?1",
        [attachment],
    )?;
    objects.committed = true;
    tx.commit()?;
    Ok(())
}

pub(super) fn attach_pdf(library: &Library, reference: &str, source: &Path) -> Result<bool> {
    Ok(attach_pdf_checked(library, reference, source, None)?.0)
}

pub(super) fn attach_agent_pdf(
    library: &Library, source: &crate::AgentArxivSource, path: &Path,
) -> Result<(bool, String)> {
    attach_pdf_checked(library, &source.paper_id, path, Some(source))
}

fn attach_pdf_checked(
    library: &Library, reference: &str, source: &Path, agent: Option<&crate::AgentArxivSource>,
) -> Result<(bool, String)> {
    let path = selected_pdf(source)?;
    let mut db = if agent.is_some() {
        let connection = Connection::open_with_flags(
            library.directory.join("library.sqlite"), rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        connection.busy_timeout(std::time::Duration::from_secs(8))?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "trusted_schema", false)?;
        connection
    } else { library.connect()? };
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(agent) = agent {
        if let Some(id) = crate::agent::validate_arxiv_attachment(&tx, library, agent)? {
            return Ok((false, id));
        }
    }
    let reference: String = tx
        .query_row(
            "SELECT id FROM refs WHERE id=coalesce((SELECT keeper FROM merged_refs WHERE alias=?1),?1)
             AND kind<>'note'",
            [reference], |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| Error::Invalid("Choose an existing reference to attach this PDF.".into()))?;

    let mut objects = ObjectFiles::new(library);
    let digest = objects.copy_pdf(&path)?;
    // An agent may only return attachment IDs from the authorized keeper. A shared
    // PDF can reuse identical stored bytes even if an unshared alias owns those bytes.
    let existing: Option<String> = tx.query_row(
        "SELECT id FROM attachments WHERE digest=?2 AND
         (reference_id=?1 OR (?3 AND reference_id IN (SELECT alias FROM merged_refs WHERE keeper=?1)))
         ORDER BY id LIMIT 1",
        params![reference, digest, agent.is_none()], |row| row.get(0),
    ).optional()?;
    let added = existing.is_none();
    let id = if let Some(id) = existing { id } else {
        let filename = source.file_name().and_then(|name| name.to_str()).unwrap_or("Paper.pdf");
        let id = format!("ref-pdf:{:x}", Sha256::digest(format!("{reference}\0{digest}")));
        tx.query_row(
            "INSERT INTO attachments (id,reference_id,title,filename,digest)
             VALUES (CASE WHEN EXISTS (SELECT 1 FROM attachments WHERE id=?1)
                          THEN 'local:' || lower(hex(randomblob(16))) ELSE ?1 END,?2,?3,?3,?4)
             RETURNING id",
            params![id, reference, filename, digest], |row| row.get(0),
        )?
    };
    if agent.is_some() {
        tx.execute(
            "INSERT INTO agent_pdf_activity VALUES (1,lower(hex(randomblob(16))))
             ON CONFLICT(singleton) DO UPDATE SET revision=excluded.revision", [],
        )?;
    }
    tx.commit()?;
    objects.committed = true;
    Ok((added, id))
}

pub(super) fn add_pdf(
    library: &Library,
    db: &mut Connection,
    source: &Path,
    collection: Option<&str>,
) -> Result<bool> {
    if !source.metadata()?.is_file() {
        return Err(Error::Invalid("Choose a readable PDF file.".into()));
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut objects = ObjectFiles::new(library);
    let digest = objects.copy_pdf(source)?;
    let matched = {
        let mut query = tx.prepare(
            "SELECT DISTINCT reference_id FROM attachments WHERE digest=?1 ORDER BY reference_id LIMIT 2",
        )?;
        query
            .query_map([&digest], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let local_id = format!("pdf:{digest}");
    let (id, added) = match matched.as_slice() {
        [] => {
            let title = source.file_stem().and_then(|name| name.to_str()).unwrap_or("Untitled PDF");
            let filename = source.file_name().and_then(|name| name.to_str()).unwrap_or("Document.pdf");
            // Keep the content-derived IDs used by existing local PDF imports.
            let added = tx.execute(
                "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES (?1,?2,'attachment','[]','{}','[]')
                 ON CONFLICT(id) DO NOTHING", params![local_id,title],
            )? != 0;
            tx.execute(
                "INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES (?1,?1,?2,?3,?4)
                 ON CONFLICT(id) DO NOTHING",
                params![local_id, title, filename, digest],
            )?;
            (local_id, added)
        }
        [id] => (id.clone(), false),
        [id, ..] if collection.is_none() => (id.clone(), false),
        _ => return Err(Error::Invalid(
            "This PDF belongs to multiple references. Add the right reference to the collection manually.".into(),
        )),
    };
    if let Some(collection) = collection {
        tx.execute(
            "DELETE FROM zotero_membership_exclusions WHERE collection_id=?1 AND reference_id=?2",
            params![collection, id],
        )?;
        tx.execute(
            "INSERT INTO memberships (collection_id,reference_id,sort_order)
             VALUES (?1,?2,coalesce((SELECT max(sort_order)+1 FROM memberships WHERE collection_id=?1),0))
             ON CONFLICT(collection_id,reference_id) DO NOTHING",
            params![collection, id],
        )?;
    }
    // Once SQLite starts committing, a later import can safely reuse these immutable objects.
    objects.committed = true;
    tx.commit()?;
    Ok(added)
}

pub(super) fn capture(library: &Library, source: crate::Capture) -> Result<String> {
    use crate::research::{find_doi, normalize_doi, source_url};

    if source.title.trim().is_empty() {
        return Err(Error::Invalid("Enter a title for this capture.".into()));
    }
    let mut db = library.connect()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let doi = normalize_doi(&source.doi);
    if find_doi(&tx, &doi)?.is_some() {
        return Err(Error::Invalid(
            "A reference with this DOI is already in your library.".into(),
        ));
    }
    let url = source_url(&source.url).unwrap_or_default();
    let fields = serde_json::json!({
        "date": source.date,
        "DOI": doi,
        "URL": url,
        "publicationTitle": source.journal,
        "abstractNote": source.abstract_note.trim(),
        "volume": source.volume.trim(),
        "issue": source.issue.trim(),
        "pages": source.pages.trim(),
    });
    let id: String = tx.query_row(
        "INSERT INTO refs (id,title,kind,authors,fields,tags) VALUES ('local:' || lower(hex(randomblob(16))),?1,'journalArticle',?2,?3,'[]') RETURNING id",
        params![source.title.trim(),serde_json::to_string(&source.authors)?,fields.to_string()],
        |r| r.get(0),
    )?;
    tx.execute("INSERT INTO reading_inbox VALUES (?1)", [&id])?;
    if let Some(collection) = source.collection {
        tx.execute(
            "INSERT INTO memberships (collection_id,reference_id,sort_order) VALUES (?1,?2,0)",
            params![collection, id],
        )?;
    }
    let mut objects = ObjectFiles::new(library);
    if let Some(path) = source.pdf {
        let digest = objects.copy_pdf(&path)?;
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Paper.pdf");
        tx.execute("INSERT INTO attachments (id,reference_id,title,filename,digest) VALUES ('local:' || lower(hex(randomblob(16))),?1,?2,?2,?3)",
            params![id,filename,digest])?;
    }
    objects.committed = true;
    tx.commit()?;
    Ok(id)
}
