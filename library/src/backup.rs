use crate::{Error, Library, Result, sync::digest_name};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

const DATABASE: &str = "library.sqlite";
const MANIFEST: &str = "backup.json";
const DEVICE_TABLES: &[&str] = &[
    "agent_project_proposals",
    "agent_pdf_activity",
    "agent_pdf_permission",
    "agent_project_permission",
    "agent_note_permission",
    "agent_collections",
    "agent_config",
    "sync_membership_checkpoint",
    "sync_checkpoint",
    "sync_health",
    "sync_config",
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupReport {
    pub directory: PathBuf,
    pub references: usize,
    pub pdfs: usize,
    pub missing_pdfs: usize,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    database_sha256: String,
    present_pdfs: BTreeSet<String>,
    missing_pdfs: BTreeSet<String>,
}

impl Library {
    pub fn create_backup(&self, parent: &Path) -> Result<BackupReport> {
        let parent = parent.canonicalize()?;
        if parent.starts_with(self.directory.canonicalize()?) {
            return Err(Error::Invalid(
                "Choose a folder outside the active library.".into(),
            ));
        }
        let backup = tempfile::Builder::new()
            .prefix("Prometheia backup ")
            .tempdir_in(parent)?;
        let directory = backup.path().to_owned();
        let database = directory.join(DATABASE);
        let sqlite_path = database
            .to_str()
            .ok_or_else(|| Error::Invalid("Choose a backup folder with a readable path.".into()))?;

        self.connect()?
            .execute("VACUUM main INTO ?1", [sqlite_path])?;
        let db = Connection::open(&database)?;
        db.execute_batch("PRAGMA secure_delete=ON; BEGIN;")?;
        for table in DEVICE_TABLES {
            db.execute(&format!("DELETE FROM {table}"), [])?;
        }
        db.execute_batch("COMMIT;")?;
        let (references, digests, unresolved) = contents(&db)?;
        drop(db);
        OpenOptions::new().write(true).open(&database)?.sync_all()?;

        let pdfs = directory.join("pdfs");
        fs::create_dir(&pdfs)?;
        let mut present_pdfs = BTreeSet::new();
        let mut missing_pdfs = BTreeSet::new();
        for digest in digests {
            if let Some(input) = self.available_pdf(&digest) {
                let mut output = File::create_new(pdfs.join(format!("{digest}.pdf")))?;
                if digest_copy(File::open(input)?, &mut output)? != digest {
                    return Err(Error::Invalid(
                        "A library PDF failed its checksum. No backup was saved.".into(),
                    ));
                }
                output.sync_all()?;
                present_pdfs.insert(digest);
            } else {
                missing_pdfs.insert(digest);
            }
        }

        let manifest = Manifest {
            version: 1,
            database_sha256: digest_copy(File::open(database)?, io::sink())?,
            present_pdfs,
            missing_pdfs,
        };
        let mut file = File::create_new(directory.join(MANIFEST))?;
        serde_json::to_writer_pretty(&mut file, &manifest)?;
        file.sync_all()?;
        Ok(report(backup.keep(), references, unresolved, &manifest))
    }

    pub fn can_restore_backup(&self) -> Result<bool> {
        let db = self.connect()?;
        let tables = backup_tables_in(&db, "main")?;
        is_empty(&db, &tables)
    }

    pub fn restore_backup_as_new(&self, source: &Path, parent: &Path) -> Result<BackupReport> {
        let parent = parent.canonicalize()?;
        if parent.starts_with(self.directory.canonicalize()?)
            || parent.starts_with(source.canonicalize()?)
        {
            return Err(Error::Invalid(
                "Choose a folder outside the active library and the backup folder.".into(),
            ));
        }
        let destination = tempfile::Builder::new()
            .prefix("Prometheia library ")
            .tempdir_in(parent)?;
        let mut report = Library::open(destination.path())?.restore_backup(source)?;
        report.directory = destination.keep();
        Ok(report)
    }

    /// Restore a verified snapshot into an empty library. Publish content-addressed
    /// PDFs before committing their attachment records in one SQLite transaction.
    pub fn restore_backup(&self, source: &Path) -> Result<BackupReport> {
        let source = source.canonicalize()?;
        let connection = self.connect()?;
        let tables = backup_tables_in(&connection, "main")?;
        require_empty(&connection, &tables)?;

        let stage = tempfile::Builder::new()
            .prefix("restore-")
            .tempdir_in(&self.directory)?;
        let manifest = read_manifest(&source)?;
        let database = stage.path().join(DATABASE);
        let mut database_file = File::create_new(&database)?;
        if digest_copy(File::open(source.join(DATABASE))?, &mut database_file)?
            != manifest.database_sha256
        {
            return Err(Error::Invalid(
                "The backup database failed its checksum.".into(),
            ));
        }
        drop(database_file);
        let (references, unresolved) = verify_database(&database, &manifest)?;

        let mut pdfs = Vec::new();
        for digest in &manifest.present_pdfs {
            let from = pdf_path(&source, digest);
            let mut staged = tempfile::NamedTempFile::new_in(stage.path())?;
            verify_pdf(&from, digest, &mut staged)?;
            staged.as_file().sync_all()?;
            pdfs.push((digest, staged.into_temp_path()));
        }
        // Open the staged database normally so older backups receive the same
        // additive schema updates as an existing library at launch.
        Library::open(stage.path())?;
        let staged_database = database.to_str().ok_or_else(|| {
            Error::Invalid("Choose a library folder with a readable path.".into())
        })?;
        // Drop the attached connection before removing its staging directory.
        let mut connection = connection;
        connection.pragma_update(None, "trusted_schema", false)?;
        connection.execute("ATTACH DATABASE ?1 AS restored", [staged_database])?;
        if tables != backup_tables_in(&connection, "restored")? {
            return Err(restore_version_error());
        }
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_empty(&tx, &tables)?;
        tx.pragma_update(None, "defer_foreign_keys", true)?;
        for table in tables
            .iter()
            .filter(|table| !DEVICE_TABLES.contains(&table.as_str()))
        {
            let columns = columns_in(&tx, "main", table)?;
            if columns != columns_in(&tx, "restored", table)? {
                return Err(restore_version_error());
            }
            let columns = columns
                .iter()
                .map(|name| quote_identifier(name))
                .collect::<Vec<_>>()
                .join(",");
            let table = quote_identifier(table);
            tx.execute(
                &format!(
                    "INSERT INTO main.{table} ({columns}) SELECT {columns} FROM restored.{table}"
                ),
                [],
            )?;
        }
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check(NULL, 'main'))",
            [],
            |row| row.get::<_, bool>(0),
        )? {
            return Err(Error::Invalid(
                "The backup contains records linked to missing references.".into(),
            ));
        }
        for (digest, staged) in pdfs {
            let target = pdf_path(&self.directory, digest);
            match staged.persist_noclobber(&target) {
                Ok(()) => {}
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                    let existing = self.available_pdf(digest).ok_or_else(|| {
                        Error::Invalid("A file in the PDF store blocks this restore.".into())
                    })?;
                    if digest_copy(File::open(existing)?, io::sink())? != *digest {
                        return Err(Error::Invalid(
                            "An existing file in the PDF store failed its checksum.".into(),
                        ));
                    }
                }
                Err(error) => return Err(error.error.into()),
            }
        }
        #[cfg(unix)]
        File::open(self.directory.join("pdfs"))?.sync_all()?;
        tx.commit()?;
        Ok(report(source, references, unresolved, &manifest))
    }
}

fn restore_version_error() -> Error {
    Error::Invalid("This backup uses a different library schema. Try restoring with a newer version of Prometheia.".into())
}

fn backup_tables_in(db: &Connection, schema: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare(
            "SELECT name FROM pragma_table_list WHERE schema=?1 AND type IN ('table', 'virtual')
         AND name NOT GLOB 'sqlite_*' ORDER BY name",
        )?
        .query_map([schema], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

fn columns_in(db: &Connection, schema: &str, table: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare("SELECT name FROM pragma_table_info(?1, ?2) ORDER BY name")?
        .query_map([table, schema], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

fn require_empty(db: &Connection, tables: &[String]) -> Result<()> {
    if is_empty(db, tables)? {
        return Ok(());
    }
    Err(Error::Invalid(
        "Restore needs an empty library. This library already contains data or device settings."
            .into(),
    ))
}

fn is_empty(db: &Connection, tables: &[String]) -> Result<bool> {
    for name in tables {
        let table = quote_identifier(name);
        if db.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM main.{table})"),
            [],
            |row| row.get::<_, bool>(0),
        )? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn quote_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn read_manifest(directory: &Path) -> Result<Manifest> {
    let manifest: Manifest = serde_json::from_slice(&fs::read(directory.join(MANIFEST))?)?;
    if manifest.version != 1 {
        return Err(Error::Invalid(
            "This backup format version is unsupported.".into(),
        ));
    }
    Ok(manifest)
}

fn pdf_path(directory: &Path, digest: &str) -> PathBuf {
    directory.join("pdfs").join(format!("{digest}.pdf"))
}

fn verify_pdf(path: &Path, digest: &str, target: impl Write) -> Result<()> {
    if digest_copy(File::open(path)?, target)? != digest {
        return Err(Error::Invalid(format!(
            "A PDF in this backup failed its checksum ({digest})."
        )));
    }
    Ok(())
}

pub fn verify_backup(directory: &Path) -> Result<BackupReport> {
    let directory = directory.canonicalize()?;
    let manifest = read_manifest(&directory)?;
    let database = directory.join(DATABASE);
    if digest_copy(File::open(&database)?, io::sink())? != manifest.database_sha256 {
        return Err(Error::Invalid(
            "The backup database failed its checksum.".into(),
        ));
    }
    let (references, unresolved) = verify_database(&database, &manifest)?;
    for digest in &manifest.present_pdfs {
        verify_pdf(&pdf_path(&directory, digest), digest, io::sink())?;
    }
    Ok(report(directory, references, unresolved, &manifest))
}

fn verify_database(database: &Path, manifest: &Manifest) -> Result<(usize, usize)> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let check: String = db.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(Error::Invalid(
            "The backup database failed its integrity check.".into(),
        ));
    }
    let (references, digests, unresolved) = contents(&db)?;
    if !manifest.present_pdfs.is_disjoint(&manifest.missing_pdfs)
        || !manifest
            .present_pdfs
            .union(&manifest.missing_pdfs)
            .eq(digests.iter())
    {
        return Err(Error::Invalid(
            "The backup manifest does not match the library PDFs.".into(),
        ));
    }
    Ok((references, unresolved))
}

fn contents(db: &Connection) -> Result<(usize, BTreeSet<String>, usize)> {
    let references = db.query_row("SELECT count(*) FROM refs", [], |row| row.get(0))?;
    let mut statement =
        db.prepare("SELECT DISTINCT digest FROM attachments WHERE digest IS NOT NULL")?;
    let digests = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<BTreeSet<_>>>()?;
    if digests.iter().any(|digest| !digest_name(digest)) {
        return Err(Error::Invalid(
            "The library contains an invalid PDF checksum.".into(),
        ));
    }
    let unresolved = db.query_row(
        "SELECT count(*) FROM attachments a LEFT JOIN zotero_pdf_status z ON z.attachment_id=a.id
         WHERE a.digest IS NULL AND (z.attachment_id IS NOT NULL OR lower(a.filename) LIKE '%.pdf')",
        [], |row| row.get(0),
    )?;
    Ok((references, digests, unresolved))
}

fn report(
    directory: PathBuf,
    references: usize,
    unresolved: usize,
    manifest: &Manifest,
) -> BackupReport {
    BackupReport {
        directory,
        references,
        pdfs: manifest.present_pdfs.len(),
        missing_pdfs: manifest.missing_pdfs.len() + unresolved,
    }
}

fn digest_copy(mut source: impl Read, mut target: impl Write) -> io::Result<String> {
    let mut buffer = [0; 64 * 1024];
    let mut hash = Sha256::new();
    loop {
        let size = source.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        target.write_all(&buffer[..size])?;
        hash.update(&buffer[..size]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
