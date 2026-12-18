use prometheia_library::{AgentLibrary, Capture, Clip, Error, Evidence, Library, PdfMatchMode, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ResearchAction {
    Load,
    AgentProposals,
    AgentProposalCount,
    ApplyAgentProposal { id: String, review: prometheia_library::ProposalReview },
    DismissAgentProposal { id: String },
    InboxDone {
        reference: String,
    },
    SaveSearch {
        name: String,
        query: String,
        pdf: bool,
        collection: Option<String>,
        #[serde(default, rename = "matchMode")]
        match_mode: PdfMatchMode,
    },
    RemoveSearch {
        id: i64,
    },
    Merge {
        keeper: String,
        alias: String,
    },
    MergeBatch {
        pairs: Vec<(String, String)>,
    },
    NewProject {
        name: String,
    },
    SetProjectFolder {
        project: i64,
        folder: Option<String>,
    },
    RenameProject {
        project: i64,
        name: String,
    },
    DeleteProject {
        project: i64,
    },
    Project {
        project: i64,
    },
    ExportProject {
        parent: std::path::PathBuf,
        project: i64,
        title: String,
        markdown: String,
        bibliography: String,
        figures: Vec<i64>,
    },
    SaveClip {
        project: i64,
        clip: Clip,
    },
    RemoveClip {
        project: i64,
        id: i64,
    },
    WriteEvidence {
        project: i64,
        id: Option<i64>,
        row: Evidence,
    },
    RemoveEvidence {
        project: i64,
        id: i64,
    },
    Capture {
        source: Capture,
        download: Option<String>,
    },
    AttachCapturePdf {
        reference: String,
        pdf: Option<std::path::PathBuf>,
        download: Option<String>,
    },
    DownloadArxivPdf { reference: String },
    PendingIndex {
        #[serde(default)]
        retry: bool,
    },
    PdfIndexStatus {
        collection: Option<String>,
    },
    IndexPdfBatch {
        attachments: Vec<String>,
    },
    IndexPdf {
        attachment: String,
        ocr: bool,
    },
    SearchPdfPage {
        query: String,
        collection: Option<String>,
        #[serde(default, rename = "matchMode")]
        match_mode: PdfMatchMode,
        #[serde(default)]
        offset: usize,
    },
}

pub fn execute(library: Library, action: ResearchAction) -> Result<Value> {
    use ResearchAction::*;
    match action {
        AgentProposalCount => Ok(json!(library.project_proposal_count()?)),
        AgentProposals => Ok(serde_json::to_value(library.project_proposals()?)?),
        ApplyAgentProposal { id, review } => Ok(serde_json::to_value(library.apply_project_proposal(&id, review)?)?),
        DismissAgentProposal { id } => {
            library.dismiss_project_proposal(&id)?;
            Ok(Value::Null)
        }
        Load => Ok(serde_json::to_value(library.research()?)?),
        InboxDone { reference } => {
            library.finish_inbox(&reference)?;
            Ok(Value::Null)
        }
        SaveSearch {
            name,
            query,
            pdf,
            collection,
            match_mode,
        } => {
            library.save_search_with_mode(&name, &query, pdf, collection.as_deref(), match_mode)?;
            Ok(Value::Null)
        }
        RemoveSearch { id } => {
            library.remove_search(id)?;
            Ok(Value::Null)
        }
        Merge { keeper, alias } => {
            library.merge_refs(&keeper, &alias)?;
            Ok(Value::Null)
        }
        MergeBatch { pairs } => {
            library.merge_refs_batch(&pairs)?;
            Ok(Value::Null)
        }
        NewProject { name } => Ok(json!(library.create_project(&name)?)),
        SetProjectFolder { project, folder } => {
            library.set_project_folder(project, folder.as_deref())?;
            Ok(Value::Null)
        }
        RenameProject { project, name } => {
            library.rename_project(project, &name)?;
            Ok(Value::Null)
        }
        DeleteProject { project } => {
            library.delete_project(project)?;
            Ok(Value::Null)
        }
        Project { project } => Ok(serde_json::to_value(library.project(project)?)?),
        ExportProject {
            parent,
            project,
            title,
            markdown,
            bibliography,
            figures,
        } => export_project(
            &library,
            &parent,
            project,
            &title,
            &markdown,
            &bibliography,
            &figures,
        ),
        SaveClip { project, clip } => {
            library.add_clip(project, clip)?;
            Ok(Value::Null)
        }
        RemoveClip { project, id } => {
            library.remove_clip(project, id)?;
            Ok(Value::Null)
        }
        WriteEvidence { project, id, row } => {
            let (_, path) = library.pdf_source(&row.source.attachment)?;
            if row.source.page > pdf_page_count(&path)? {
                return Err(Error::Invalid(
                    "This page is beyond the end of the source PDF.".into(),
                ));
            }
            library.write_evidence(project, id, row)?;
            Ok(Value::Null)
        }
        RemoveEvidence { project, id } => {
            library.remove_evidence(project, id)?;
            Ok(Value::Null)
        }
        Capture {
            mut source,
            download,
        } => {
            let temporary = download.as_deref().map(download_pdf).transpose()?;
            if let Some(file) = &temporary {
                source.pdf = Some(file.path.clone());
            }
            Ok(json!(library.capture(source)?))
        }
        AttachCapturePdf {
            reference,
            pdf,
            download,
        } => {
            let added = if let Some(path) = pdf {
                library.attach_pdf(&reference, &path)?
            } else if let Some(url) = download {
                let file = download_pdf(&url)?;
                library.attach_pdf(&reference, &file.path)?
            } else {
                return Err(Error::Invalid("Choose a PDF to attach.".into()));
            };
            Ok(json!(added))
        }
        DownloadArxivPdf { reference } => {
            let fields = library.reference_fields(&reference)?;
            let file = download_arxiv_pdf(&fields)?;
            Ok(json!(library.attach_pdf(&reference, &file.path)?))
        }
        PendingIndex { retry } => Ok(json!(library.pdf_index_queue(retry)?)),
        PdfIndexStatus { collection } => Ok(json!(library.pdf_index_status(collection.as_deref())?)),
        IndexPdfBatch { attachments } => index_pdf_batch(&library, &attachments),
        IndexPdf { attachment, ocr } => index_pdf(&library, &attachment, ocr),
        SearchPdfPage { query, collection, match_mode, offset } => Ok(json!(
            library.search_pdf_page(&query, collection.as_deref(), match_mode, offset)?
        )),
    }
}

fn export_project(
    library: &Library,
    parent: &Path,
    project: i64,
    title: &str,
    markdown: &str,
    bibliography: &str,
    figures: &[i64],
) -> Result<Value> {
    let title: String = title
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-'))
        .take(40)
        .collect();
    let prefix = format!(
        "Prometheia {} ",
        if title.trim().is_empty() {
            "project"
        } else {
            title.trim()
        }
    );
    let folder = tempfile::Builder::new()
        .prefix(&prefix)
        .tempdir_in(parent.canonicalize()?)?;
    let directory = folder.path();
    if !figures.is_empty() {
        let images = directory.join("figures");
        fs::create_dir(&images)?;
        let clips: std::collections::BTreeMap<_, _> =
            library.project(project)?.clips.into_iter().collect();
        for id in figures {
            let clip = clips
                .get(id)
                .filter(|clip| !clip.image.is_empty())
                .ok_or_else(|| {
                    Error::Invalid(
                        "A saved figure changed. Reopen this project and export again.".into(),
                    )
                })?;
            let image =
                crate::research_clipboard::decode_image(&clip.image).map_err(Error::Invalid)?;
            if !image.starts_with(&[0xff, 0xd8, 0xff]) {
                return Err(Error::Invalid("A saved figure is not a JPEG image.".into()));
            }
            fs::write(images.join(format!("clip-{id}.jpg")), image)?;
        }
    }
    fs::write(directory.join("project.md"), markdown)?;
    fs::write(directory.join("references.bib"), bibliography)?;
    Ok(json!({ "directory": folder.keep(), "figures": figures.len() }))
}

pub(crate) struct DownloadedPdf {
    _directory: tempfile::TempDir,
    pub(crate) path: std::path::PathBuf,
}

const PDF_DOWNLOAD_RECOVERY: &str =
    "The linked PDF is unavailable to Prometheia. Download it in your browser and choose the local PDF.";

pub(crate) fn download_arxiv_pdf(fields: &std::collections::BTreeMap<String, String>) -> Result<DownloadedPdf> {
    let id = crate::arxiv::resolve(fields).map_err(Error::Invalid)?;
    let mut file = download_pdf(&format!("https://arxiv.org/pdf/{id}"))?;
    let path = file.path.with_file_name(format!("arXiv {}.pdf", id.replace('/', "-")));
    fs::rename(&file.path, &path)?;
    file.path = path;
    Ok(file)
}

fn download_pdf(url: &str) -> Result<DownloadedPdf> {
    let invalid = |message: &str| Error::Invalid(message.to_string());
    if !url.starts_with("https://") || url.len() > 4096 {
        return Err(invalid("Choose an HTTPS PDF link, or attach a local file."));
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .build()
        .new_agent();
    let mut response = agent.get(url).header("Accept", "application/pdf").call()
        .map_err(|_| invalid(PDF_DOWNLOAD_RECOVERY))?;
    if !response.status().is_success()
        || response.status() == ureq::http::StatusCode::PARTIAL_CONTENT
    {
        return Err(invalid(PDF_DOWNLOAD_RECOVERY));
    }
    let filename = url
        .parse::<ureq::http::Uri>()
        .ok()
        .and_then(|uri| {
            let tail = uri.path().rsplit('/').next()?;
            let name = percent_encoding::percent_decode_str(tail).decode_utf8().ok()?;
            (name.len() <= 100 && name.to_ascii_lowercase().ends_with(".pdf")
                && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_. ".contains(&byte))
                && name.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric))
                .then(|| format!("Publisher {name}"))
        })
        .unwrap_or_else(|| "Publisher PDF.pdf".into());
    stage_pdf_download(response.body_mut().as_reader(), &filename)
}

fn stage_pdf_download(source: impl Read, filename: &str) -> Result<DownloadedPdf> {
    const LIMIT: u64 = 128 * 1024 * 1024;
    let mut source = source.take(LIMIT + 1);
    let mut header = Vec::new();
    (&mut source)
        .take(1024)
        .read_to_end(&mut header)
        .map_err(|_| Error::Invalid(PDF_DOWNLOAD_RECOVERY.into()))?;
    if !header.windows(5).any(|window| window == b"%PDF-") {
        return Err(Error::Invalid(PDF_DOWNLOAD_RECOVERY.into()));
    }
    let directory = tempfile::tempdir()?;
    let path = directory.path().join(filename);
    let mut file = fs::File::create(&path)?;
    file.write_all(&header)?;
    let length = header.len() as u64 + io::copy(&mut source, &mut file)?;
    if length > LIMIT {
        return Err(Error::Invalid(
            "This PDF is larger than 128 MiB. Attach a local copy instead.".into(),
        ));
    }
    Ok(DownloadedPdf { _directory: directory, path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_pdf_downloads_offer_the_local_file_fallback() {
        let html = b"<!doctype html><title>Sign in to read</title>";
        let result = stage_pdf_download(html.as_slice(), "Paper.pdf");

        assert!(matches!(result, Err(Error::Invalid(message)) if message == PDF_DOWNLOAD_RECOVERY));
    }

    #[test]
    fn download_preserves_pdf_bytes_including_the_previewed_header() {
        let mut bytes = b"\r\n%PDF-1.7\n".to_vec();
        bytes.extend(std::iter::repeat_n(b' ', 2048));
        bytes.extend_from_slice(b"%%EOF");

        let download = stage_pdf_download(bytes.as_slice(), "Paper.pdf").unwrap();

        assert_eq!(fs::read(download.path).unwrap(), bytes);
    }

    #[test]
    fn indexes_other_pdfs_after_a_font_encoding_panic() {
        let directory = tempfile::tempdir().unwrap();
        let library = Library::open(directory.path().join("library")).unwrap();
        let mut attachments = Vec::new();
        for (title, broken_font) in [("Incomplete font", true), ("Searchable paper", false)] {
            let path = directory.path().join(format!("{title}.pdf"));
            fs::write(&path, pdf_with_font(broken_font)).unwrap();
            assert_eq!(pdf_page_count(&path).unwrap(), 1);
            let reference = library
                .capture(Capture {
                    title: title.into(),
                    pdf: Some(path),
                    ..Capture::default()
                })
                .unwrap();
            let snapshot = library.snapshot().unwrap();
            let paper = snapshot
                .references
                .iter()
                .find(|row| row.id == reference)
                .unwrap();
            attachments.push(paper.attachments[0].id.clone());
        }

        // A short time budget can split the work, just as it does in the desktop queue.
        let mut remaining = attachments.as_slice();
        let mut failures = Vec::new();
        while !remaining.is_empty() {
            let result = index_pdf_batch(&library, remaining).unwrap();
            let processed = result["processed"].as_u64().unwrap() as usize;
            assert!(processed > 0);
            failures.extend(result["failed"].as_array().unwrap().iter().cloned());
            remaining = &remaining[processed..];
        }
        assert_eq!(failures, vec![json!(attachments[0])]);
        let hits = library.search_pdf_index("landmarks").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].attachment, attachments[1]);
        assert_eq!(
            library.pending_pdf_index().unwrap(),
            vec![attachments[0].clone()]
        );
    }

    fn pdf_with_font(broken_font: bool) -> Vec<u8> {
        let (font, text) = if broken_font {
            // The font has a Unicode map for B only and no fallback encoding for A.
            (
                "/BaseFont /Fixture /FirstChar 65 /LastChar 65 /Widths [600] /ToUnicode 6 0 R",
                "A",
            )
        } else {
            ("/BaseFont /Helvetica", "Landmarks improve recall.")
        };
        let text_stream = format!("BT /F1 14 Tf 50 740 Td ({text}) Tj ET");
        let cmap = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
            /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
            /CMapName /FixtureMap def /CMapType 2 def\n\
            1 begincodespacerange <00> <FF> endcodespacerange\n\
            1 beginbfchar <42> <0042> endbfchar\n\
            endcmap CMapName currentdict /CMap defineresource pop end end\n";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".into(),
            format!("<< /Type /Font /Subtype /Type1 {font} >>"),
            format!("<< /Length {} >>\nstream\n{text_stream}\nendstream", text_stream.len()),
            format!("<< /Length {} >>\nstream\n{cmap}endstream", cmap.len()),
        ];
        let mut pdf = "%PDF-1.4\n".to_string();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
        }
        let table = pdf.len();
        pdf.push_str("xref\n0 7\n0000000000 65535 f \n");
        for offset in offsets {
            pdf.push_str(&format!("{offset:010} 00000 n \n"));
        }
        pdf.push_str(&format!(
            "trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n"
        ));
        pdf.into_bytes()
    }
}

fn extract_pages(path: &Path) -> Result<Vec<String>> {
    crate::pdf_text::decode(|| pdf_extract::extract_text_by_pages(path))
}

fn pdf_page_count(path: &Path) -> Result<u32> {
    std::panic::catch_unwind(|| {
        pdf_extract::Document::load(path).map(|pdf| pdf.page_iter().count())
    })
        .ok()
        .and_then(std::result::Result::ok)
        .and_then(|count| u32::try_from(count).ok())
        .filter(|count| *count > 0)
        .ok_or_else(|| Error::Invalid("This PDF’s page count could not be verified.".into()))
}

fn index_pdf_batch(library: &Library, attachments: &[String]) -> Result<Value> {
    if !(1..=12).contains(&attachments.len()) {
        return Err(Error::Invalid(
            "Choose between one and twelve PDFs to index.".into(),
        ));
    }
    let started = Instant::now();
    let mut documents = Vec::new();
    let mut failed = Vec::new();
    let mut failures = Vec::new();
    let mut processed = 0;
    for attachment in attachments {
        match library.pdf_source(attachment) {
            Ok((digest, path)) => match extract_pages(&path) {
                Ok(pages) => documents.push((
                    digest,
                    pages.into_iter().map(|page| normalize(&page)).collect(),
                )),
                Err(error) => {
                    failures.push((digest, error.to_string()));
                    failed.push(attachment);
                }
            },
            Err(_) => failed.push(attachment),
        }
        processed += 1;
        // Yield to the desktop between short batches. One large PDF can use the whole budget.
        if started.elapsed() >= Duration::from_millis(250) {
            break;
        }
    }
    library.record_pdf_index_failures(&failures)?;
    let added = if documents.is_empty() {
        Vec::new()
    } else {
        library.index_new_pdfs(&documents)?
    };
    let scanned = documents
        .iter()
        .zip(added)
        .filter(|((_, pages), indexed)| *indexed && pages.iter().all(String::is_empty))
        .count();
    Ok(json!({ "processed": processed, "failed": failed, "scanned": scanned }))
}

fn normalize(page: &str) -> String {
    page.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn index_pdf(library: &Library, attachment: &str, ocr: bool) -> Result<Value> {
    let (digest, path) = library.pdf_source(attachment)?;
    let mut pages = match extract_pages(&path) {
        Ok(pages) => pages,
        Err(_) if ocr => vec![String::new(); pdf_page_count(&path)? as usize],
        Err(error) => return Err(error),
    };
    let mut recognized = 0;
    for (number, page) in pages.iter_mut().enumerate() {
        if ocr && page.trim().is_empty() {
            *page = ocr_page(&path, number + 1)?;
            recognized += usize::from(!page.trim().is_empty());
        }
        *page = normalize(page);
    }
    let text_pages = pages.iter().filter(|page| !page.is_empty()).count();
    library.index_pdf(&digest, &pages, ocr)?;
    Ok(json!({"pages":pages.len(), "textPages":text_pages, "recognized":recognized}))
}

fn ocr_page(pdf: &Path, page: usize) -> Result<String> {
    let directory = tempfile::tempdir()?;
    let prefix = directory.path().join("page");
    let page = page.to_string();
    let rendered = Command::new("pdftoppm")
        .args([
            "-f",
            &page,
            "-l",
            &page,
            "-singlefile",
            "-scale-to",
            "2000",
            "-png",
        ])
        .arg(pdf)
        .arg(&prefix)
        .output()
        .map_err(|_| Error::Invalid("Install poppler-utils to render pages for OCR.".into()))?;
    if !rendered.status.success() {
        return Err(Error::Invalid(format!(
            "Could not render page {page} for OCR."
        )));
    }
    let result = Command::new("tesseract")
        .arg(prefix.with_extension("png"))
        .args(["stdout", "-l", "eng"])
        .output()
        .map_err(|_| {
            Error::Invalid("Install tesseract-ocr and the English language data to run OCR.".into())
        })?;
    if !result.status.success() {
        return Err(Error::Invalid(format!(
            "Could not recognize text on page {page}."
        )));
    }
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}

pub fn startup_intent(argument: &str) -> Option<Value> {
    if argument.len() > 16_384 {
        return None;
    }
    let (route, query) = argument.strip_prefix("prometheia://")?.split_once('?')?;
    let route = route.trim_end_matches('/');
    let mut fields = serde_json::Map::new();
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let value = percent_encoding::percent_decode_str(value)
            .decode_utf8()
            .ok()?;
        if key == "author" {
            let authors = fields.entry("authors").or_insert_with(|| json!([]));
            authors.as_array_mut()?.push(json!(value));
        } else if [
            "title",
            "titleFallback",
            "date",
            "journal",
            "abstractNote",
            "volume",
            "issue",
            "pages",
            "doi",
            "url",
            "pdfUrl",
            "attachment",
            "page",
            "rects",
        ]
        .contains(&key) || (route == "open" && key == "library")
        {
            fields.insert(key.into(), json!(value));
        }
    }
    match route {
        "capture" => Some(json!({"type":"capture","source":fields})),
        "open" => Some(json!({"type":"open","source":fields})),
        _ => None,
    }
}

pub fn for_active_library(intent: Value, directory: &Path) -> Value {
    if let Some(expected) = intent["source"]["library"].as_str()
        && !AgentLibrary::source_library_id(directory).is_ok_and(|id| id == expected)
    {
        return json!({"type":"wrong-library"});
    }
    intent
}

#[cfg(test)]
mod source_link_tests {
    use super::*;

    #[test]
    fn scoped_links_reject_another_library_and_legacy_links_still_open() {
        let origin = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let library = AgentLibrary::source_library_id(origin.path()).unwrap();
        let link = format!("prometheia://open?attachment=shared-id&library={library}&page=2");
        let intent = startup_intent(&link).unwrap();
        assert_eq!(for_active_library(intent.clone(), origin.path()), intent);
        assert_eq!(for_active_library(intent.clone(), &origin.path().join(".")), intent);
        assert_eq!(for_active_library(intent, other.path()), json!({"type":"wrong-library"}));

        let legacy = startup_intent("prometheia://open?attachment=shared-id&page=2").unwrap();
        assert_eq!(for_active_library(legacy.clone(), other.path()), legacy);
        let capture = startup_intent("prometheia://capture?title=A%20paper&library=unused").unwrap();
        assert_eq!(for_active_library(capture.clone(), other.path()), capture);
    }
}
