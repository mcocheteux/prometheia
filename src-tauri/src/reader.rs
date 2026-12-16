use crate::{DataDirectory, run};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::Mutex;
use tauri::{Manager, Resource, State, WebviewWindow, ipc::Response};

const INITIAL_BYTES: usize = 256 * 1024;
const PREVIEW_INITIAL_BYTES: usize = 64 * 1024;
const MAX_RANGE: u64 = 4 * 1024 * 1024;

struct ReaderFile {
    file: Mutex<File>,
    length: u64,
}

impl Resource for ReaderFile {}

impl ReaderFile {
    fn read(&self, begin: u64, end: u64) -> Result<Vec<u8>, String> {
        let size = end
            .checked_sub(begin)
            .filter(|&size| size > 0 && size <= MAX_RANGE && end <= self.length)
            .ok_or("Invalid PDF byte range.")?;
        let mut file = self.file.lock().map_err(|error| error.to_string())?;
        let mut bytes = vec![0; size as usize];
        file.seek(SeekFrom::Start(begin))
            .and_then(|_| file.read_exact(&mut bytes))
            .map_err(|error| error.to_string())?;
        Ok(bytes)
    }
}

#[tauri::command]
pub async fn open_reader_pdf(
    window: WebviewWindow,
    directory: State<'_, DataDirectory>,
    attachment: String,
    preview: Option<bool>,
) -> Result<Response, String> {
    let initial_limit = if preview.unwrap_or(false) {
        PREVIEW_INITIAL_BYTES
    } else {
        INITIAL_BYTES
    };
    let (source, mut initial) = run(directory, move |library| {
        let (_, path) = library.pdf_source(&attachment)?;
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let size = length.min(initial_limit as u64) as usize;
        let mut initial = vec![0; 12 + size];
        file.read_exact(&mut initial[12..])?;
        Ok((
            ReaderFile {
                file: Mutex::new(file),
                length,
            },
            initial,
        ))
    })
    .await?;
    // The header stores the file length and resource ID in little-endian order.
    initial[..8].copy_from_slice(&source.length.to_le_bytes());
    if source.length > initial_limit as u64 {
        let id = window.resources_table().add(source);
        initial[8..12].copy_from_slice(&id.to_le_bytes());
    }
    Ok(Response::new(initial))
}

#[tauri::command]
pub async fn read_reader_pdf_range(
    window: WebviewWindow,
    resource: u32,
    begin: u64,
    end: u64,
) -> Result<Response, String> {
    let source = window
        .resources_table()
        .get::<ReaderFile>(resource)
        .map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || source.read(begin, end))
        .await
        .map_err(|error| error.to_string())?
        .map(Response::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_disjoint_pdf_ranges_and_rejects_invalid_bounds() {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"abcdefgh").unwrap();
        let source = ReaderFile {
            file: Mutex::new(file),
            length: 8,
        };

        assert_eq!(source.read(4, 8).unwrap(), b"efgh");
        assert_eq!(source.read(0, 3).unwrap(), b"abc");
        for (begin, end) in [(0, 9), (3, 3), (3, 0), (0, u64::MAX)] {
            assert!(source.read(begin, end).is_err());
        }
    }
}
