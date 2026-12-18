mod catalog;
pub mod cloud;
mod storage;

use crate::{Error, Library, Result};
use catalog::{Catalog, SyncReview};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use storage::Storage;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SyncTarget {
    Folder {
        path: String,
    },
    Rclone {
        remote: String,
        directory: String,
    },
    Cloud {
        provider: cloud::CloudProvider,
        connection: String,
        directory: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub target: Option<SyncTarget>,
    pub automatic: bool,
    pub last_sync: Option<i64>,
    pub last_attempt: Option<i64>,
    pub issue: Option<SyncIssue>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncSide {
    Local,
    Remote,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SyncConflict {
    pub id: String,
    pub record: String,
    pub field: String,
    pub local: Option<Value>,
    pub remote: Option<Value>,
    #[serde(
        default,
        rename = "storageRevision",
        skip_serializing_if = "Option::is_none"
    )]
    pub storage_revision: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SyncIssue {
    Interrupted,
    Retry,
    RemoteHistory,
    Conflicts { fields: Vec<SyncConflict> },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub references: usize,
    pub downloaded_pdfs: usize,
    pub uploaded_pdfs: usize,
    pub updated_library: bool,
    pub last_sync: i64,
}

#[derive(Debug, Deserialize, Serialize)]
struct Revision {
    schema: u32,
    parents: Vec<String>,
    catalog: Catalog,
}

impl Library {
    pub fn sync_status(&self) -> Result<SyncStatus> {
        let connection = self.connect()?;
        let config: Option<(String, bool)> = connection
            .query_row(
                "SELECT target,automatic FROM sync_config WHERE singleton=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((encoded, automatic)) = config else {
            return Ok(SyncStatus {
                target: None,
                automatic: false,
                last_sync: None,
                last_attempt: None,
                issue: None,
            });
        };
        let target = serde_json::from_str(&encoded)?;
        let last_sync = if let Ok(storage) = Storage::new(&target, &self.directory) {
            connection
                .query_row(
                    "SELECT synced_at FROM sync_checkpoint WHERE destination=?1",
                    [storage.label()],
                    |row| row.get(0),
                )
                .optional()?
        } else {
            None
        };
        let attempt: Option<(i64, Option<String>)> = connection
            .query_row(
                "SELECT attempted_at,issue FROM sync_health WHERE singleton=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let (last_attempt, issue) = match attempt {
            Some((time, issue)) => (
                Some(time),
                issue.as_deref().map(serde_json::from_str).transpose()?,
            ),
            None => (None, None),
        };
        Ok(SyncStatus {
            target: Some(target),
            automatic,
            last_sync,
            last_attempt,
            issue,
        })
    }

    pub fn configure_sync(
        &self,
        target: Option<SyncTarget>,
        automatic: bool,
    ) -> Result<SyncStatus> {
        let _lock = self.lock_sync()?;
        let previous = self.sync_status()?.target;
        let mut connection = self.connect()?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(target) = &target {
            Storage::new(target, &self.directory)?;
            let encoded = serde_json::to_string(target)?;
            tx.execute("DELETE FROM sync_health WHERE NOT EXISTS (SELECT 1 FROM sync_config WHERE target=?1)", [&encoded])?;
            tx.execute(
                "INSERT INTO sync_config VALUES (1,?1,?2)
                 ON CONFLICT(singleton) DO UPDATE SET target=excluded.target,automatic=excluded.automatic",
                params![encoded, automatic],
            )?;
        } else {
            tx.execute("DELETE FROM sync_health", [])?;
            tx.execute("DELETE FROM sync_config", [])?;
        }
        tx.commit()?;
        if let Some(SyncTarget::Cloud { connection, .. }) = &previous
            && !matches!(&target, Some(SyncTarget::Cloud { connection: next, .. }) if next == connection)
            && let Ok(path) = cloud::config_path(&self.directory, connection)
        {
            let _ = fs::remove_file(path);
        }
        self.sync_status()
    }

    pub fn rclone_remotes(&self) -> Result<Vec<String>> {
        let output = storage::rclone(&["listremotes".as_ref()])?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.strip_suffix(':'))
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect())
    }

    pub fn sync_configured(&self, resolve_conflicts: bool) -> Result<SyncReport> {
        let _lock = self.lock_sync()?;
        let target = self
            .sync_status()?
            .target
            .ok_or_else(|| Error::Invalid("Choose a sync destination first.".into()))?;
        self.sync_inner(&target, resolve_conflicts, None)
    }

    pub fn sync_reviewed(&self, choices: BTreeMap<String, SyncSide>) -> Result<SyncReport> {
        let _lock = self.lock_sync()?;
        let target = self
            .sync_status()?
            .target
            .ok_or_else(|| Error::Invalid("Choose a sync destination first.".into()))?;
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let connection = self.connect()?;
        let save = |issue: Option<SyncIssue>| -> Result<()> {
            connection.execute(
                "INSERT INTO sync_health VALUES (1,?1,?2)
                 ON CONFLICT(singleton) DO UPDATE SET attempted_at=excluded.attempted_at,issue=excluded.issue",
                params![at, issue.map(|issue| serde_json::to_string(&issue)).transpose()?],
            )?;
            Ok(())
        };
        save(Some(SyncIssue::Interrupted))?;
        let mut review = SyncReview::new(choices);
        let result = self.sync_inner(&target, false, Some(&mut review));
        if let Err(error) = &result {
            let issue = if !review.fields.is_empty() && !review.complete() {
                SyncIssue::Conflicts {
                    fields: review.fields,
                }
            } else if matches!(error, Error::SyncConflict { .. }) {
                SyncIssue::RemoteHistory
            } else {
                SyncIssue::Retry
            };
            save(Some(issue))?;
        }
        result
    }

    pub fn sync(&self, target: &SyncTarget) -> Result<SyncReport> {
        let _lock = self.lock_sync()?;
        self.sync_inner(target, false, None)
    }

    fn lock_sync(&self) -> Result<File> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.directory.join("sync.lock"))?;
        lock.try_lock().map_err(|error| {
            Error::Invalid(format!(
                "Another sync may be running on this library: {error}"
            ))
        })?;
        Ok(lock)
    }

    fn sync_inner(
        &self,
        target: &SyncTarget,
        resolve_conflicts: bool,
        mut review: Option<&mut SyncReview>,
    ) -> Result<SyncReport> {
        let storage = Storage::new(target, &self.directory)?;
        storage.prepare()?;
        let destination = storage.label();
        let mut connection = self.connect()?;
        let read = connection.transaction()?;
        let local = Catalog::read(&read)?;
        let (checkpoint, membership_checkpoint): (Option<String>, Option<String>) = read
            .query_row(
                "SELECT sync_checkpoint.revision, sync_membership_checkpoint.revision
                 FROM sync_checkpoint LEFT JOIN sync_membership_checkpoint USING(destination)
                 WHERE destination=?1",
                [&destination],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .unwrap_or_default();
        read.commit()?;
        let graph = read_revisions(&storage, &self.directory)?;
        let heads = heads(&graph);
        let preferred = resolve_conflicts.then_some(&local);
        let remote = merge_heads(&graph, &heads, preferred, review.as_deref_mut())?;
        let empty = Catalog::default();
        // A reconnected account has a new credential file. Reuse an earlier
        // checkpoint only when this destination contains that exact revision.
        let prior_cloud_revision = if checkpoint.is_none()
            && matches!(target, SyncTarget::Cloud { .. })
        {
            let mut query = connection.prepare(
                "SELECT revision FROM sync_checkpoint WHERE destination LIKE 'cloud:%' ORDER BY synced_at DESC, rowid DESC",
            )?;
            let mut revisions = query.query([])?;
            let mut previous = None;
            while let Some(row) = revisions.next()? {
                let id: String = row.get(0)?;
                if graph.contains_key(&id) {
                    previous = Some(id);
                    break;
                }
            }
            previous
        } else {
            None
        };
        let base = match checkpoint.or(prior_cloud_revision) {
            Some(id) => &graph.get(&id).ok_or_else(|| Error::Invalid(
                "The last synced revision is missing remotely. Wait for the provider to finish syncing the folder.".into(),
            ))?.catalog,
            None => &empty,
        };
        let reviewed = review.is_some();
        let merged = Catalog::merge(&local, &remote, base, preferred, review.as_deref_mut(), None)?;
        if review.is_some_and(|review| !review.complete()) {
            return Err(Error::Invalid(
                "Review current sync conflicts before applying changes.".into(),
            ));
        }
        let (downloaded_pdfs, uploaded_pdfs) = copy_pdfs(&storage, &self.directory, &merged)?;
        let unchanged_remote = heads.len() == 1 && merged == remote;
        let (revision, publication) = if unchanged_remote {
            (heads[0].clone(), None)
        } else {
            let bytes = serde_json::to_vec(&Revision {
                schema: if merged.has_reference_removals() || heads.iter().any(|id| graph[id].schema == 3) {
                    3
                } else if merged.has_zotero_removals()
                    || heads.iter().any(|id| graph[id].schema == 2)
                {
                    2
                } else {
                    1
                },
                parents: heads,
                catalog: merged.clone(),
            })?;
            let id = format!("{:x}", Sha256::digest(&bytes));
            let name = format!("{id}.json");
            (id, Some((name, bytes)))
        };

        let updated_library = !merged.same_library(&local);
        let catalog_changed = merged != local;
        let reconciled_zotero_edits =
            if updated_library || membership_checkpoint.as_deref() != Some(revision.as_str()) {
                // The catalogs already record removals as missing membership rows. Replay
                // previously unseen history to preserve them even on a newly synced device.
                let seen = membership_checkpoint
                    .as_deref()
                    .filter(|id| graph.contains_key(*id))
                    .map(|id| ancestors(&graph, id))
                    .unwrap_or_default();
                let history = graph
                    .iter()
                    .filter(|(id, _)| !seen.contains(id.as_str()))
                    .map(|(_, revision)| &revision.catalog);
                let history = std::iter::once(&local).chain(history);
                Some((merged.removed_memberships(history.clone()), merged.removed_zotero_folders(history)))
            } else {
                None
            };

        // Hold the write lock only for the final consistency check, revision publication, and application.
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if Catalog::read(&tx)? != local {
            return Err(Error::Invalid(
                "The library changed during sync. Sync again to include the new changes.".into(),
            ));
        }
        if catalog_changed {
            merged.apply(&local, &tx)?;
        }
        if let Some((removed, folders)) = reconciled_zotero_edits {
            Catalog::reconcile_zotero_memberships(&tx, removed)?;
            tx.execute(
                "DELETE FROM deleted_zotero_collections WHERE collection_id IN (SELECT id FROM collections)",
                [],
            )?;
            for folder in folders {
                crate::record_deleted_zotero_folder(&tx, folder)?;
            }
        }
        if updated_library {
            crate::validate_folder_tree(&tx)?;
        }
        let violations = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get::<_, bool>(0),
        )?;
        if violations {
            return Err(Error::Invalid("The remote changes contain references to missing records. Both libraries were kept.".into()));
        }
        if let Some((name, bytes)) = publication {
            storage.publish_revision(&name, &bytes)?;
        }
        let last_sync = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        tx.execute(
            "INSERT INTO sync_checkpoint VALUES (?1,?2,?3)
             ON CONFLICT(destination) DO UPDATE SET revision=excluded.revision,synced_at=excluded.synced_at",
            params![destination, revision, last_sync],
        )?;
        if membership_checkpoint.as_deref() != Some(revision.as_str()) {
            tx.execute(
                "INSERT INTO sync_membership_checkpoint (destination,revision) VALUES (?1,?2)
                 ON CONFLICT(destination) DO UPDATE SET revision=excluded.revision",
                params![destination, revision],
            )?;
        }
        if reviewed {
            tx.execute("UPDATE sync_health SET issue=NULL WHERE singleton=1", [])?;
        }
        tx.commit()?;
        Ok(SyncReport {
            references: merged.references(),
            downloaded_pdfs,
            uploaded_pdfs,
            updated_library: updated_library || downloaded_pdfs > 0,
            last_sync,
        })
    }
}

fn read_revisions(storage: &Storage, library: &Path) -> Result<BTreeMap<String, Revision>> {
    let cache = library.join("sync-cache");
    fs::create_dir_all(&cache)?;
    let mut result = BTreeMap::new();
    for filename in storage.list("revisions")? {
        let Some(id) = filename.strip_suffix(".json").filter(|id| digest_name(id)) else {
            continue;
        };
        let cached = cache.join(&filename);
        let bytes = match fs::read(&cached) {
            Ok(bytes) if digest_matches(id, &bytes) => bytes,
            _ => {
                let bytes = storage.read_revision(&filename)?;
                if !digest_matches(id, &bytes) {
                    return Err(Error::Invalid("A remote revision checksum failed. Wait for the remote to finish syncing and try again.".into()));
                }
                fs::write(cached, &bytes)?;
                bytes
            }
        };
        let revision: Revision = serde_json::from_slice(&bytes)?;
        if !matches!(revision.schema, 1 | 2 | 3)
            || (revision.schema < 3 && revision.catalog.has_reference_removals())
            || (revision.schema == 1 && revision.catalog.has_zotero_removals())
            || revision.parents.iter().any(|parent| !digest_name(parent))
        {
            return Err(Error::Invalid(
                "This remote contains an unsupported Prometheia sync revision.".into(),
            ));
        }
        revision.catalog.validate()?;
        result.insert(id.into(), revision);
    }
    if result
        .values()
        .flat_map(|revision| &revision.parents)
        .any(|parent| !result.contains_key(parent))
    {
        return Err(Error::Invalid(
            "Remote history is incomplete. Wait for the provider to finish syncing and try again."
                .into(),
        ));
    }
    Ok(result)
}

fn heads(graph: &BTreeMap<String, Revision>) -> Vec<String> {
    let parents: BTreeSet<_> = graph
        .values()
        .flat_map(|revision| revision.parents.iter())
        .collect();
    graph
        .keys()
        .filter(|id| !parents.contains(id))
        .cloned()
        .collect()
}

fn ancestors<'a>(graph: &'a BTreeMap<String, Revision>, node: &'a str) -> BTreeSet<&'a str> {
    let mut ancestors = BTreeSet::new();
    let mut todo = vec![node];
    while let Some(node) = todo.pop() {
        if ancestors.insert(node) {
            todo.extend(graph[node].parents.iter().map(String::as_str));
        }
    }
    ancestors
}

fn merge_heads(
    graph: &BTreeMap<String, Revision>,
    heads: &[String],
    preferred: Option<&Catalog>,
    mut review: Option<&mut SyncReview>,
) -> Result<Catalog> {
    let mut heads = heads.iter();
    let Some(first) = heads.next() else {
        return Ok(Catalog::default());
    };
    let mut ancestors_in_common = ancestors(graph, first);
    for id in heads.clone() {
        let next = ancestors(graph, id);
        ancestors_in_common.retain(|candidate| next.contains(candidate));
    }
    let frontier: Vec<_> = ancestors_in_common
        .iter()
        .copied()
        .filter(|candidate| {
            !ancestors_in_common.iter().copied().any(|node| {
                node != *candidate && graph[node].parents.iter().any(|parent| parent == candidate)
            })
        })
        .collect();
    if frontier.len() > 1 {
        return Err(Error::Invalid(
            "Remote history contains multiple common revisions. All copies were kept.".into(),
        ));
    }
    let empty = Catalog::default();
    let base = frontier.first().map_or(&empty, |id| &graph[*id].catalog);
    let mut merged = graph[first].catalog.clone();
    for id in heads {
        merged = Catalog::merge(
            &merged,
            &graph[id].catalog,
            base,
            preferred,
            review.as_deref_mut(),
            Some(id),
        )?;
    }
    Ok(merged)
}

fn copy_pdfs(storage: &Storage, library: &Path, catalog: &Catalog) -> Result<(usize, usize)> {
    let remotely: BTreeSet<_> = storage.list("pdfs")?.into_iter().collect();
    let folder = library.join("pdfs").canonicalize()?;
    let mut counts = (0, 0);
    for digest in catalog.pdfs()? {
        let filename = format!("{digest}.pdf");
        let path = folder.join(&filename);
        if path.is_symlink() {
            return Err(Error::Invalid("The library contains a linked PDF object. Restore the regular local file before syncing.".into()));
        }
        if remotely.contains(&filename) {
            if !verified_local_pdf(&path, &digest)? {
                storage.download_pdf(&digest, &path)?;
                counts.0 += 1;
            }
        } else if path.is_file() {
            storage.upload_pdf(&digest, &path)?;
            counts.1 += 1;
        } else {
            return Err(Error::Invalid("A PDF is missing both locally and remotely. Sync was stopped before applying any library changes.".into()));
        }
    }
    Ok(counts)
}

pub(crate) fn digest_name(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn digest_matches(id: &str, data: &[u8]) -> bool {
    format!("{:x}", Sha256::digest(data)) == id
}

// A sync can run every five minutes. Rehash an existing object when its file
// changes, without reading the full PDF library on every sync.
pub(crate) fn verified_local_pdf(path: &Path, digest: &str) -> Result<bool> {
    #[derive(PartialEq, Eq, Clone, Copy)]
    struct Stamp {
        size: u64,
        modified: SystemTime,
        #[cfg(unix)]
        identity: (u64, u64, i64, i64),
    }
    static VERIFIED: OnceLock<Mutex<HashMap<PathBuf, Stamp>>> = OnceLock::new();
    let files = VERIFIED.get_or_init(|| Mutex::new(HashMap::new()));
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => metadata,
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let stamp = metadata.modified().ok().map(|modified| {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Stamp {
            size: metadata.len(),
            modified,
            #[cfg(unix)]
            identity: (metadata.dev(), metadata.ino(), metadata.ctime(), metadata.ctime_nsec()),
        }
    });
    if let Some(stamp) = stamp
        && files
            .lock()
            .ok()
            .is_some_and(|files| files.get(path) == Some(&stamp))
    {
        return Ok(true);
    }
    let matches = digest_file(path)? == digest;
    if let (Some(stamp), Ok(mut files)) = (stamp.filter(|_| matches), files.lock()) {
        files.insert(path.to_owned(), stamp);
    }
    Ok(matches)
}

pub(crate) fn digest_file(path: &Path) -> Result<String> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_symlink() {
        return Err(Error::Invalid("A PDF object cannot be a symbolic link.".into()));
    }
    if !metadata.is_file() {
        return Err(Error::Invalid("A PDF object must be a regular file.".into()));
    }
    let mut reader = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let size = reader.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        hasher.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}
