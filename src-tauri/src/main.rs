#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod desktop_catalog;
mod doi;
#[cfg(target_os = "linux")]
mod linux_activation;
mod mcp;
mod openalex;
mod arxiv;
mod pdf_text;
mod reader;
mod research;
mod research_clipboard;
mod clip_image;

use prometheia_library::cloud::{CloudConnection, CloudSetup, CloudStep};
use desktop_catalog::DesktopCatalog;
use prometheia_library::{ImportReport, Library, NoteBody};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State, WebviewWindow};

#[derive(Clone)]
struct DataDirectory {
    path: PathBuf,
    library: Arc<Mutex<Option<Library>>>,
}

impl DataDirectory {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            library: Arc::new(Mutex::new(None)),
        }
    }

    fn open(&self) -> Result<Library, String> {
        let mut initialized = self.library.lock().map_err(|error| error.to_string())?;
        if let Some(library) = &*initialized {
            return Ok(library.clone());
        }
        // Initial requests may arrive concurrently, especially after restoring a SQLite copy.
        let library = Library::open(&self.path).map_err(|error| error.to_string())?;
        *initialized = Some(library.clone());
        Ok(library)
    }
}

async fn run<T: Send + 'static>(
    directory: State<'_, DataDirectory>,
    action: impl FnOnce(Library) -> prometheia_library::Result<T> + Send + 'static,
) -> Result<T, String> {
    let directory = directory.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let library = directory.open()?;
        action(library).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn library_snapshot(directory: State<'_, DataDirectory>) -> Result<DesktopCatalog, String> {
    run(directory, |library| library.catalog_snapshot().map(DesktopCatalog)).await
}

#[tauri::command]
async fn reference_note_bodies(
    directory: State<'_, DataDirectory>,
    reference: String,
) -> Result<Vec<NoteBody>, String> {
    run(directory, move |library| library.note_bodies(&reference)).await
}

#[tauri::command]
async fn reference_reading_items(
    directory: State<'_, DataDirectory>,
    reference: String,
) -> Result<Vec<prometheia_library::ReadingItems>, String> {
    run(directory, move |library| library.reading_items(&reference)).await
}

#[tauri::command]
async fn report_desktop_ready(window: WebviewWindow) -> Result<(), String> {
    if verify_visible_desktop(&window)? {
        println!("Prometheia desktop ready");
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if window.label() == "main" {
        static TRIM_STARTUP_HEAP: std::sync::Once = std::sync::Once::new();
        TRIM_STARTUP_HEAP.call_once(|| {
            tauri::async_runtime::spawn(async {
                // Let the catalog transfer and any restored reader tab finish first.
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                let _ = tauri::async_runtime::spawn_blocking(|| {
                    unsafe extern "C" {
                        fn malloc_trim(pad: usize) -> std::ffi::c_int;
                    }
                    // SAFETY: glibc's malloc_trim is thread-safe and releases only free pages.
                    unsafe { malloc_trim(0) };
                })
                .await;
            });
        });
    }
    Ok(())
}

#[tauri::command]
fn report_source_link_opened(
    window: WebviewWindow,
    attachment: String,
    page: u32,
) -> Result<(), String> {
    if verify_visible_desktop(&window)? {
        println!(
            "Prometheia source link {}",
            serde_json::json!({"attachment": attachment, "page": page})
        );
    }
    Ok(())
}

fn verify_visible_desktop(window: &WebviewWindow) -> Result<bool, String> {
    if std::env::var_os("PROMETHEIA_VERIFY_DESKTOP").is_none() || window.label() != "main" {
        return Ok(false);
    }
    window.is_visible().map_err(|error| error.to_string())
}

#[tauri::command]
async fn create_library_backup(
    directory: State<'_, DataDirectory>,
    parent: PathBuf,
) -> Result<prometheia_library::BackupReport, String> {
    run(directory, move |library| library.create_backup(&parent)).await
}

#[tauri::command]
async fn verify_library_backup(path: PathBuf) -> Result<prometheia_library::BackupReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        prometheia_library::verify_backup(&path).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn backup_restore_eligible(directory: State<'_, DataDirectory>) -> Result<bool, String> {
    run(directory, |library| library.can_restore_backup()).await
}

#[tauri::command]
async fn restore_library_as_new(
    directory: State<'_, DataDirectory>,
    path: PathBuf,
    parent: PathBuf,
) -> Result<prometheia_library::BackupReport, String> {
    run(directory, move |library| library.restore_backup_as_new(&path, &parent)).await
}

fn alternate_library(path: PathBuf) -> Result<PathBuf, String> {
    let path = path.canonicalize().map_err(|error| error.to_string())?;
    if !path.join("library.sqlite").is_file() || path.join("backup.json").exists() {
        return Err("Choose a Prometheia library folder. Restore backup folders first.".into());
    }
    Ok(path)
}

#[tauri::command]
fn open_library_folder(directory: State<'_, DataDirectory>, path: PathBuf) -> Result<(), String> {
    let path = alternate_library(path)?;
    if directory.path.canonicalize().is_ok_and(|active| active == path) {
        return Err("This library is already open in this window.".into());
    }
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut child = std::process::Command::new(executable)
        .arg("--open-library")
        .arg(path)
        .spawn()
        .map_err(|error| error.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[tauri::command]
async fn restore_library_backup(
    directory: State<'_, DataDirectory>,
    path: PathBuf,
) -> Result<prometheia_library::BackupReport, String> {
    run(directory, move |library| library.restore_backup(&path)).await
}

#[tauri::command]
async fn preview_zotero(
    directory: State<'_, DataDirectory>,
    source: PathBuf,
    linked_base: Option<PathBuf>,
    locations: Option<BTreeMap<String, PathBuf>>,
    previous_linked_base: Option<String>,
) -> Result<ImportReport, String> {
    run(directory, move |library| {
        library.preview_zotero_with_options(
            &source,
            &prometheia_library::ZoteroImportOptions {
                linked_base: linked_base.as_deref(),
                previous_linked_base: previous_linked_base.as_deref(),
                locations: locations.as_ref(),
            },
        )
    })
    .await
}

#[tauri::command]
async fn import_zotero(
    directory: State<'_, DataDirectory>,
    source: PathBuf,
    linked_base: Option<PathBuf>,
    locations: Option<BTreeMap<String, PathBuf>>,
    previous_linked_base: Option<String>,
) -> Result<ImportReport, String> {
    run(directory, move |library| {
        library.import_zotero_with_options(
            &source,
            &prometheia_library::ZoteroImportOptions {
                linked_base: linked_base.as_deref(),
                previous_linked_base: previous_linked_base.as_deref(),
                locations: locations.as_ref(),
            },
        )
    })
    .await
}

#[tauri::command]
async fn import_bibliography(
    directory: State<'_, DataDirectory>,
    references: Vec<prometheia_library::BibliographyReference>,
    collection: Option<String>,
    preview: bool,
) -> Result<prometheia_library::BibliographyImportReport, String> {
    run(directory, move |library| {
        library.import_bibliography(&references, collection.as_deref(), preview)
    })
    .await
}

#[tauri::command]
async fn locate_pdf(
    directory: State<'_, DataDirectory>,
    attachment: String,
    path: PathBuf,
) -> Result<(), String> {
    run(directory, move |library| {
        library.locate_pdf(&attachment, &path)
    })
    .await
}

#[tauri::command]
async fn attach_pdf(
    directory: State<'_, DataDirectory>,
    reference: String,
    path: PathBuf,
) -> Result<bool, String> {
    run(directory, move |library| {
        library.attach_pdf(&reference, &path)
    })
    .await
}

#[tauri::command]
async fn file_references(
    directory: State<'_, DataDirectory>,
    references: Vec<String>,
    collection: String,
) -> Result<usize, String> {
    run(directory, move |library| {
        library.file_references(&references, &collection)
    })
    .await
}

#[tauri::command]
async fn move_references_between_collections(
    directory: State<'_, DataDirectory>,
    references: Vec<String>,
    source: String,
    destination: String,
) -> Result<prometheia_library::FolderMove, String> {
    run(directory, move |library| {
        library.move_references_with_undo(&references, &source, &destination)
    }).await
}

#[tauri::command]
async fn undo_folder_move(
    directory: State<'_, DataDirectory>,
    receipt: prometheia_library::FolderMove,
) -> Result<(), String> {
    run(directory, move |library| library.undo_folder_move(receipt)).await
}

#[tauri::command]
async fn delete_references(directory: State<'_, DataDirectory>, references: Vec<String>) -> Result<usize, String> {
    run(directory, move |library| library.delete_references(&references)).await
}

#[tauri::command]
async fn remove_references_from_collection(
    directory: State<'_, DataDirectory>,
    references: Vec<String>,
    collection: String,
) -> Result<usize, String> {
    run(directory, move |library| {
        library.remove_references_from_collection(&references, &collection)
    })
    .await
}

#[tauri::command]
async fn add_local_pdfs(
    directory: State<'_, DataDirectory>,
    paths: Vec<PathBuf>,
    collection: Option<String>,
) -> Result<prometheia_library::LocalPdfImport, String> {
    run(directory, move |library| {
        library.add_local_pdfs(&paths, collection.as_deref())
    })
    .await
}

#[tauri::command]
async fn add_reference(
    directory: State<'_, DataDirectory>,
    fields: prometheia_library::ReferenceDraft,
) -> Result<prometheia_library::ReferenceSaved, String> {
    run(directory, move |library| library.save_reference(fields)).await
}

#[tauri::command]
async fn update_reference(
    directory: State<'_, DataDirectory>,
    id: String,
    fields: prometheia_library::ReferenceEdit,
) -> Result<prometheia_library::EditedReference, String> {
    run(directory, move |library| library.edit_reference_and_read(&id, fields)).await
}

#[tauri::command]
async fn create_collection(
    directory: State<'_, DataDirectory>,
    name: String,
    parent: Option<String>,
) -> Result<String, String> {
    run(directory, move |library| {
        library.create_collection(&name, parent.as_deref())
    })
    .await
}

#[tauri::command]
async fn rename_collection(
    directory: State<'_, DataDirectory>,
    folder: String,
    name: String,
) -> Result<(), String> {
    run(directory, move |library| library.rename_collection(&folder, &name)).await
}

#[tauri::command]
async fn move_collection(
    directory: State<'_, DataDirectory>,
    folder: String,
    parent: Option<String>,
) -> Result<(), String> {
    run(directory, move |library| library.move_collection(&folder, parent.as_deref())).await
}

#[tauri::command]
async fn delete_collection(
    directory: State<'_, DataDirectory>,
    folder: String,
) -> Result<Option<String>, String> {
    run(directory, move |library| library.delete_collection(&folder)).await
}

#[tauri::command]
async fn lookup_doi(
    directory: State<'_, DataDirectory>,
    input: String,
) -> Result<doi::Metadata, String> {
    let directory = directory.inner().clone();
    tauri::async_runtime::spawn_blocking(move || doi::lookup(&directory.open()?, &input))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn search_reference_dois(title: String) -> Result<Vec<doi::DoiCandidate>, String> {
    tauri::async_runtime::spawn_blocking(move || doi::search_title(&title))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn citation_metrics(
    directory: State<'_, DataDirectory>,
    input: String,
    refresh: bool,
) -> Result<Option<prometheia_library::CitationMetrics>, String> {
    let directory = directory.inner().clone();
    tauri::async_runtime::spawn_blocking(move || doi::metrics(&directory.open()?, &input, refresh))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn citation_batch_metrics(
    directory: State<'_, DataDirectory>,
    inputs: Vec<String>,
) -> Result<doi::BatchReport, String> {
    let directory = directory.inner().clone();
    tauri::async_runtime::spawn_blocking(move || doi::batch_metrics(&directory.open()?, &inputs))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn set_star(
    directory: State<'_, DataDirectory>,
    id: String,
    starred: bool,
) -> Result<prometheia_library::StarUpdate, String> {
    run(directory, move |library| library.star(&id, starred)).await
}

#[tauri::command]
async fn save_bibtex(path: PathBuf, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        prometheia_library::export_bibtex(&path, &text).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn save_csl_json(path: PathBuf, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        prometheia_library::export_csl_json(&path, &text).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn update_linked_bibtex(
    directory: State<'_, DataDirectory>,
    path: PathBuf,
    text: String,
    previous: Option<String>,
) -> Result<String, String> {
    run(directory, move |library| {
        library.update_linked_bibtex(&path, &text, previous.as_deref())
    })
    .await
}

#[tauri::command]
async fn create_highlight(
    directory: State<'_, DataDirectory>,
    attachment: String,
    page_label: String,
    placement: prometheia_library::HighlightPlacement,
    content: prometheia_library::HighlightText,
) -> Result<String, String> {
    run(directory, move |library| {
        library.create_highlight(&attachment, &page_label, placement, content)
    })
    .await
}

#[tauri::command]
async fn change_highlight(
    directory: State<'_, DataDirectory>,
    id: String,
    content: prometheia_library::HighlightText,
) -> Result<(), String> {
    run(directory, move |library| {
        library.change_highlight(&id, content)
    })
    .await
}

#[tauri::command]
async fn remove_highlight(directory: State<'_, DataDirectory>, id: String) -> Result<(), String> {
    run(directory, move |library| library.remove_highlight(&id)).await
}

#[tauri::command]
async fn restore_highlight(directory: State<'_, DataDirectory>, id: String) -> Result<(), String> {
    run(directory, move |library| library.restore_highlight(&id)).await
}

#[tauri::command]
async fn write_reader_note(
    directory: State<'_, DataDirectory>,
    id: Option<String>,
    reference: String,
    attachment: Option<String>,
    title: String,
    text: String,
    placement: Option<prometheia_library::HighlightPlacement>,
) -> Result<(), String> {
    run(directory, move |library| {
        if let Some(id) = id {
            library.change_reader_note(&id, &title, &text)
        } else {
            library.create_reader_note_at(
                &reference,
                attachment.as_deref(),
                &title,
                &text,
                placement,
            )
        }
    })
    .await
}

#[tauri::command]
async fn remove_reader_note(directory: State<'_, DataDirectory>, id: String) -> Result<(), String> {
    run(directory, move |library| library.remove_reader_note(&id)).await
}

#[tauri::command]
async fn restore_reader_note(directory: State<'_, DataDirectory>, id: String) -> Result<(), String> {
    run(directory, move |library| library.restore_reader_note(&id)).await
}

#[derive(serde::Serialize)]
struct AgentSetup {
    platform: &'static str,
    access: prometheia_library::AgentAccess,
    command: PathBuf,
    arguments: Vec<String>,
}

#[tauri::command]
async fn agent_setup(directory: State<'_, DataDirectory>) -> Result<AgentSetup, String> {
    let path = directory.path.clone();
    let access = run(directory, |library| library.agent_access()).await?;
    Ok(AgentSetup {
        platform: std::env::consts::OS,
        access,
        command: std::env::current_exe().map_err(|error| error.to_string())?,
        arguments: vec![
            "mcp".into(),
            "--library".into(),
            path.to_string_lossy().into_owned(),
        ],
    })
}

#[tauri::command]
async fn set_agent_access(
    directory: State<'_, DataDirectory>,
    enabled: bool,
    allow_note_creation: Option<bool>,
    allow_project_proposals: Option<bool>,
    allow_pdf_downloads: Option<bool>,
    collection_ids: Vec<String>,
) -> Result<prometheia_library::AgentAccess, String> {
    run(directory, move |library| {
        library.configure_agent_download_permissions(
            enabled,
            allow_note_creation.unwrap_or(false),
            allow_project_proposals.unwrap_or(false),
            allow_pdf_downloads.unwrap_or(false),
            &collection_ids,
        )
    })
    .await
}

#[tauri::command]
async fn latest_agent_note(directory: State<'_, DataDirectory>) -> Result<Option<String>, String> {
    let path = directory.path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        Library::latest_agent_note(path).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn latest_agent_pdf_download(directory: State<'_, DataDirectory>) -> Result<Option<String>, String> {
    let path = directory.path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        Library::latest_agent_pdf_download(path).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn sync_status(
    directory: State<'_, DataDirectory>,
) -> Result<prometheia_library::SyncStatus, String> {
    run(directory, |library| library.sync_status()).await
}

#[tauri::command]
async fn configure_sync(
    directory: State<'_, DataDirectory>,
    target: Option<prometheia_library::SyncTarget>,
    automatic: bool,
) -> Result<prometheia_library::SyncStatus, String> {
    run(directory, move |library| {
        library.configure_sync(target, automatic)
    })
    .await
}

#[tauri::command]
async fn sync_now(
    directory: State<'_, DataDirectory>,
    choices: Option<BTreeMap<String, prometheia_library::SyncSide>>,
) -> Result<prometheia_library::SyncReport, String> {
    run(directory, move |library| {
        library.sync_reviewed(choices.unwrap_or_default())
    })
    .await
}

#[tauri::command]
async fn rclone_remotes(directory: State<'_, DataDirectory>) -> Result<Vec<String>, String> {
    run(directory, |library| library.rclone_remotes()).await
}

#[tauri::command]
async fn connect_cloud(
    directory: State<'_, DataDirectory>,
    setup: State<'_, Arc<CloudSetup>>,
    details: CloudConnection,
) -> Result<CloudStep, String> {
    let setup = Arc::clone(&setup);
    run(directory, move |library| setup.start(&library, details)).await
}

#[tauri::command]
async fn answer_cloud(
    directory: State<'_, DataDirectory>,
    setup: State<'_, Arc<CloudSetup>>,
    answer: String,
) -> Result<CloudStep, String> {
    let setup = Arc::clone(&setup);
    run(directory, move |library| setup.answer(&library, &answer)).await
}

#[tauri::command]
fn has_google_client() -> bool {
    prometheia_library::cloud::has_google_client()
}

#[tauri::command]
async fn reference_github_repository(
    directory: State<'_, DataDirectory>,
    reference: String,
) -> Result<Option<String>, String> {
    run(directory, move |library| library.reference_github_repository(&reference)).await
}

#[tauri::command]
fn open_github_repository(url: String) -> Result<(), String> {
    if prometheia_library::github_repository(&url).as_deref() != Some(url.as_str()) {
        return Err("Invalid GitHub repository link.".into());
    }
    open_in_browser(&url)
}

#[tauri::command]
fn open_crossref_notice(input: String) -> Result<(), String> {
    open_in_browser(&doi::resolver_url(&input)?)
}

#[tauri::command]
fn open_google_setup() -> Result<(), String> {
    open_in_browser("https://rclone.org/drive/#making-your-own-client-id")
}

#[tauri::command]
fn open_google_privacy() -> Result<(), String> {
    open_in_browser("https://mattiko.com/prometheia/privacy/")
}

fn open_in_browser(url: &str) -> Result<(), String> {
    let mut command = desktop_browser();
    command
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|mut browser| {
            std::thread::spawn(move || {
                let _ = browser.wait();
            });
        })
        .map_err(|_| format!("Could not open your browser. Open {url} manually."))
}

fn desktop_browser() -> std::process::Command {
    #[cfg(target_os = "linux")]
    return std::process::Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    return std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    {
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    }
}

#[tauri::command]
fn cancel_cloud(setup: State<'_, Arc<CloudSetup>>) -> Result<(), String> {
    setup.cancel().map_err(|error| error.to_string())
}

#[tauri::command]
async fn related_papers(
    directory: State<'_, DataDirectory>,
    seed_id: String,
    connection: Option<String>,
) -> Result<prometheia_library::PaperGraph, String> {
    run(directory, move |library| match connection.as_deref() {
        Some("doi") => library.papers_mentioning_doi(&seed_id, 12),
        Some("references") => library.papers_referenced_by(&seed_id, 12),
        _ => library.related_papers(&seed_id, 12),
    })
    .await
}

#[tauri::command]
async fn citing_works(input: String) -> Result<Option<openalex::CitingWorks>, String> {
    tauri::async_runtime::spawn_blocking(move || openalex::citing_works(&input))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
fn open_openalex_work(id: String) -> Result<(), String> {
    open_in_browser(&openalex::work_url(&id)?)
}

#[tauri::command]
async fn citation_map(
    directory: State<'_, DataDirectory>,
    collection: Option<String>,
    enrich: Option<bool>,
) -> Result<openalex::EnrichedCitationMap, String> {
    let directory = directory.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let library = directory.open()?;
        let local = library.citation_map(collection.as_deref()).map_err(|error| error.to_string())?;
        Ok(openalex::enrich_citation_map(local, &directory.path, enrich.unwrap_or(false)))
    }).await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn research_groups(
    directory: State<'_, DataDirectory>,
    kind: String,
    query: Option<String>,
    collection: Option<String>,
    show_all: Option<bool>,
) -> Result<Vec<prometheia_library::ResearchGroup>, String> {
    run(directory, move |library| {
        if show_all.unwrap_or(false) {
            library.all_research_groups(&kind, query.as_deref(), collection.as_deref())
        } else {
            library.research_groups(&kind, query.as_deref(), collection.as_deref())
        }
    })
    .await
}

#[tauri::command]
async fn research_group_papers(
    directory: State<'_, DataDirectory>,
    kind: String,
    key: String,
    collection: Option<String>,
) -> Result<Vec<String>, String> {
    run(directory, move |library| {
        let group = prometheia_library::ResearchGroupRef {
            kind: &kind,
            key: &key,
        };
        library.research_group_papers(&group, collection.as_deref())
    })
    .await
}

#[tauri::command]
async fn research_action(
    directory: State<'_, DataDirectory>,
    action: research::ResearchAction,
) -> Result<serde_json::Value, String> {
    run(directory, move |library| research::execute(library, action)).await
}

#[derive(Clone)]
struct StartupIntent(Arc<Mutex<VecDeque<serde_json::Value>>>);

impl StartupIntent {
    fn push(&self, intent: serde_json::Value) {
        if let Ok(mut pending) = self.0.lock() {
            pending.push_back(intent);
        }
    }
}

#[tauri::command]
fn take_startup_intent(
    intent: State<'_, StartupIntent>,
    directory: State<'_, DataDirectory>,
) -> Option<serde_json::Value> {
    let pending = intent.0.lock().ok()?.pop_front()?;
    Some(research::for_active_library(pending, &directory.path))
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref().is_some_and(|arg| arg == "verify-backup") {
        let result = match (args.next(), args.next()) {
            (Some(path), None) => prometheia_library::verify_backup(&PathBuf::from(path))
                .map_err(|error| error.to_string()),
            _ => Err("Usage: prometheia verify-backup DIRECTORY".into()),
        };
        match result {
            Ok(report) => {
                let plural = |count| if count == 1 { "" } else { "s" };
                println!(
                    "Verified {} reference{} and {} PDF{}.",
                    report.references,
                    plural(report.references),
                    report.pdfs,
                    plural(report.pdfs)
                );
                if report.missing_pdfs > 0 {
                    println!("PDFs missing when saved: {}.", report.missing_pdfs);
                }
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if first.as_deref().is_some_and(|arg| arg == "mcp") {
        let library = match (args.next(), args.next(), args.next()) {
            (None, None, None) => default_library(),
            (Some(flag), Some(path), None) if flag == "--library" => Ok(PathBuf::from(path)),
            _ => Err("Usage: prometheia mcp [--library PATH]".to_string()),
        };
        let result = library.and_then(|path| mcp::serve(path).map_err(|error| error.to_string()));
        if let Err(error) = result {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none()
        && ["/dev/dri", "/dev/nvidiactl", "/dev/dxg"]
            .iter()
            .all(|device| std::fs::exists(device).is_ok_and(|exists| !exists))
        && let Ok(executable) = std::env::current_exe()
    {
        use std::os::unix::process::CommandExt;
        // Pick software painting before WebKit initializes its scrolling machinery.
        // Re-exec the current binary without mutating the process-wide environment.
        let _ = std::process::Command::new(executable)
            .arg0(std::env::args_os().next().unwrap_or_else(|| "prometheia".into()))
            .args(std::env::args_os().skip(1))
            .env("WEBKIT_DISABLE_COMPOSITING_MODE", "1")
            .exec();
    }
    let alternate = if first.as_deref().is_some_and(|argument| argument == "--open-library") {
        match args.next().filter(|_| args.next().is_none()).map(PathBuf::from).map(alternate_library) {
            Some(Ok(path)) => Some(path),
            result => {
                eprintln!("{}", result.and_then(Result::err).unwrap_or_else(|| "Usage: prometheia --open-library DIRECTORY".into()));
                std::process::exit(1);
            }
        }
    } else {
        None
    };
    let mut context = tauri::generate_context!();
    if let Some(path) = &alternate {
        let window = &mut context.config_mut().app.windows[0];
        window.title = format!("Prometheia · {}", path.file_name().unwrap_or(path.as_os_str()).to_string_lossy());
        window.create = false;
        #[cfg(target_os = "macos")]
        {
            // Older WebKit versions cannot isolate a persistent profile per library.
            window.incognito = true;
        }
    }
    let argument = first.as_deref().and_then(|arg| arg.to_str());
    let startup = StartupIntent(Arc::new(Mutex::new(
        argument.and_then(research::startup_intent).into_iter().collect(),
    )));
    #[cfg(target_os = "linux")]
    let activation = alternate.is_none().then(|| linux_activation::Activation::register(argument, startup.clone()));
    let builder = tauri::Builder::default();
    #[cfg(target_os = "windows")]
    let builder = if alternate.is_none() {
        builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            activate_desktop(
                app,
                args.get(1).and_then(|argument| research::startup_intent(argument)),
            );
        }))
    } else {
        builder
    };
    let app = builder
        .manage(startup)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_deep_link::init())
        .setup(move |app| {
            let isolated = alternate.is_some();
            let directory = match alternate {
                Some(path) => path,
                None => app.path().app_local_data_dir()?,
            };
            app.manage(DataDirectory::new(directory.clone()));
            app.manage(Arc::new(CloudSetup::default()));
            if isolated {
                let window = tauri::WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?;
                #[cfg(not(target_os = "macos"))]
                let window = window.data_directory(directory.join("webview"));
                window.build()?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library_snapshot,
            reference_github_repository,
            open_github_repository,
            reference_note_bodies,
            reference_reading_items,
            report_desktop_ready,
            report_source_link_opened,
            create_library_backup,
            verify_library_backup,
            restore_library_backup,
            backup_restore_eligible,
            restore_library_as_new,
            open_library_folder,
            research_action,
            related_papers,
            citing_works,
            open_openalex_work,
            citation_map,
            research_groups,
            research_group_papers,
            research_clipboard::copy_research_content,
            take_startup_intent,
            preview_zotero,
            import_zotero,
            import_bibliography,
            locate_pdf,
            attach_pdf,
            file_references,
            move_references_between_collections,
            undo_folder_move,
            remove_references_from_collection,
            delete_references,
            reader::open_reader_pdf,
            reader::read_reader_pdf_range,
            add_local_pdfs,
            add_reference,
            update_reference,
            set_star,
            create_collection,
            rename_collection,
            move_collection,
            delete_collection,
            lookup_doi,
            search_reference_dois,
            citation_metrics,
            open_crossref_notice,
            citation_batch_metrics,
            save_bibtex,
            save_csl_json,
            update_linked_bibtex,
            create_highlight,
            change_highlight,
            remove_highlight,
            restore_highlight,
            write_reader_note,
            remove_reader_note,
            restore_reader_note,
            agent_setup,
            set_agent_access,
            latest_agent_note,
            latest_agent_pdf_download,
            sync_status,
            configure_sync,
            sync_now,
            rclone_remotes,
            connect_cloud,
            has_google_client,
            open_google_setup,
            open_google_privacy,
            answer_cloud,
            cancel_cloud
        ])
        .build(context)
        .expect("Prometheia could not open the desktop window");
    #[cfg(target_os = "linux")]
    if let Some(activation) = &activation {
        activation.attach(app.handle());
    }
    app.run(handle_desktop_event);
}

fn queue_desktop_intent(app: &tauri::AppHandle, intent: serde_json::Value) {
    app.state::<StartupIntent>().push(intent);
    let _ = app.emit_to("main", "desktop-intent-ready", ());
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn activate_desktop(app: &tauri::AppHandle, intent: Option<serde_json::Value>) {
    if let Some(intent) = intent {
        queue_desktop_intent(app, intent);
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn handle_desktop_event(_app: &tauri::AppHandle, _event: tauri::RunEvent) {
    #[cfg(target_os = "macos")]
    if let tauri::RunEvent::Opened { urls } = _event {
        for intent in urls
            .iter()
            .filter_map(|url| research::startup_intent(url.as_str()))
        {
            queue_desktop_intent(_app, intent);
        }
    }
}

fn default_library() -> Result<PathBuf, String> {
    let root = dirs::data_local_dir()
        .ok_or_else(|| "No default data directory. Pass --library PATH.".to_string())?;
    Ok(root.join("com.mattiko.prometheia"))
}

#[cfg(test)]
mod tests {
    use super::{DataDirectory, Library};
    use std::sync::Barrier;

    #[test]
    fn simultaneous_startup_requests_open_a_restored_library() {
        let work = tempfile::tempdir().unwrap();
        let library = Library::open(work.path().join("live")).unwrap();
        library
            .add_reference("Saved paper", "Author", "2026")
            .unwrap();
        let backup = library.create_backup(work.path()).unwrap();
        let restored = DataDirectory::new(backup.directory);
        let barrier = Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    barrier.wait();
                    let snapshot = restored.open().unwrap().snapshot().unwrap();
                    assert_eq!(snapshot.references[0].title, "Saved paper");
                });
            }
        });
    }
}
