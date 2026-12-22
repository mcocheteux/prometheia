//! Single-instance activation on Windows. The transport is a per-user
//! directory of atomically published messages; no listening network port.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_ARGUMENT: usize = 16_384;

pub enum Registration {
    Primary(Activation),
    Forwarded,
    Disabled,
}

pub struct Activation {
    inbox: PathBuf,
    _lock: File,
}

impl Activation {
    pub fn register(
        directory: &Path,
        argument: Option<&str>,
    ) -> Result<Registration, Box<dyn std::error::Error>> {
        fs::create_dir_all(directory)?;
        let id = prometheia_library::AgentLibrary::source_library_id(directory)?;
        let root = dirs::data_local_dir().ok_or("No local activation directory")?;
        let inbox = root.join(crate::APP_ID).join("activation").join(&id[..24]);
        fs::create_dir_all(&inbox)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(inbox.join("instance.lock"))?;
        if lock.try_lock().is_err() {
            let argument = argument.unwrap_or_default().as_bytes();
            if argument.len() > MAX_ARGUMENT {
                return Err("Activation argument is too large.".into());
            }
            let mut message = tempfile::Builder::new().prefix("message-").tempfile_in(&inbox)?;
            message.write_all(argument)?;
            message.flush()?;
            let destination = message.path().with_extension("ready");
            message.persist_noclobber(destination)?;
            return Ok(Registration::Forwarded);
        }
        Ok(Registration::Primary(Self { inbox, _lock: lock }))
    }

    pub fn receive(&self) -> Option<String> {
        let entry = fs::read_dir(&self.inbox).ok()?
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "ready"))
            .min_by_key(|entry| entry.metadata().and_then(|meta| meta.modified()).ok())?;
        let path = entry.path();
        let data = File::open(&path).ok().and_then(|file| {
            let mut data = Vec::new();
            file.take((MAX_ARGUMENT + 1) as u64).read_to_end(&mut data).ok()?;
            (data.len() <= MAX_ARGUMENT).then_some(data)
        });
        // Remove only after reading, and close the handle before deletion on Windows.
        fs::remove_file(path).ok()?;
        Some(data.and_then(|data| String::from_utf8(data).ok()).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_messages_to_the_locked_instance() {
        let directory = tempfile::tempdir().unwrap();
        let Registration::Primary(primary) = Activation::register(directory.path(), None).unwrap()
        else {
            panic!("Expected primary instance");
        };
        let link = "prometheia://capture?title=Windows%20test";
        assert!(matches!(Activation::register(directory.path(), Some(link)).unwrap(),
                         Registration::Forwarded));
        assert_eq!(primary.receive().as_deref(), Some(link));
        assert!(primary.receive().is_none());
        let inbox = primary.inbox.clone();
        drop(primary);
        fs::remove_dir_all(inbox).unwrap();
    }
}
