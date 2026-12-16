use crate::{Error, Library, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use tempfile::NamedTempFile;

pub fn export_bibtex(path: &Path, text: &str) -> Result<()> {
    export_bibliography(path, text, "bib")
}

pub fn export_csl_json(path: &Path, text: &str) -> Result<()> {
    export_bibliography(path, text, "json")
}

fn export_bibliography(path: &Path, text: &str, extension: &str) -> Result<()> {
    if path.extension().is_none_or(|value| value != extension) {
        return Err(Error::Invalid(format!(
            "Choose a .{extension} file for the export."
        )));
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    stage_bibliography(parent, text)?
        .persist(path)
        .map_err(|error| error.error)?;
    Ok(())
}

fn stage_bibliography(parent: &Path, text: &str) -> Result<NamedTempFile> {
    let mut staged = NamedTempFile::new_in(parent)?;
    staged.write_all(text.as_bytes())?;
    staged.as_file().sync_all()?;
    Ok(staged)
}

impl Library {
    pub fn update_linked_bibtex(
        &self,
        path: &Path,
        text: &str,
        previous: Option<&str>,
    ) -> Result<String> {
        let parent = path.parent().filter(|_| path.is_absolute());
        let Some(parent) = parent.filter(|_| path.extension().is_some_and(|ext| ext == "bib"))
        else {
            return Err(Error::Invalid("Choose an absolute .bib file path.".into()));
        };
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.directory.join("bibtex-export.lock"))?;
        lock.lock()?;

        let next = format!("{:x}", Sha256::digest(text.as_bytes()));
        if check_linked_bibtex(path, &next, previous)? {
            return Ok(next);
        }

        let staged = stage_bibliography(parent, text)?;
        if previous.is_some() {
            // Recheck after flushing the staged export to catch edits during the write.
            if !check_linked_bibtex(path, &next, previous)? {
                staged.persist(path).map_err(|error| error.error)?;
            }
        } else {
            staged
                .persist_noclobber(path)
                .map_err(|error| error.error)?;
        }
        Ok(next)
    }
}

fn check_linked_bibtex(path: &Path, next: &str, previous: Option<&str>) -> Result<bool> {
    match (fs::symlink_metadata(path), previous) {
        (Err(error), None) if error.kind() == ErrorKind::NotFound => {}
        (Ok(metadata), Some(previous)) if metadata.is_file() => {
            let mut digest = Sha256::new();
            io::copy(&mut fs::File::open(path)?, &mut digest)?;
            let current = format!("{:x}", digest.finalize());
            if current == next {
                return Ok(true);
            }
            if current != previous {
                return Err(Error::Invalid(
                    "This bibliography changed outside Prometheia. Choose a new file to continue automatic export.".into(),
                ));
            }
        }
        (Ok(_), None) => {
            return Err(Error::Invalid("Choose a new .bib filename to link.".into()));
        }
        (Err(error), Some(_)) if error.kind() == ErrorKind::NotFound => {
            return Err(Error::Invalid(
                "The linked .bib file is missing. Choose a new file to continue automatic export."
                    .into(),
            ));
        }
        (Err(error), _) => return Err(error.into()),
        (Ok(_), Some(_)) => {
            return Err(Error::Invalid(
                "The linked .bib path is no longer a regular file.".into(),
            ));
        }
    }
    Ok(false)
}
