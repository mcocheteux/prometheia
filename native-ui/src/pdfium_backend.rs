//! Native PDF rasterization. The pinned Chromium PDFium runtime is loaded from
//! the executable's directory or an explicit development path.
use crate::reader::{LinkTarget, OutlineEntry, PageImage, PageLink, Word, render_buffer};
use pdfium_render::prelude::*;
use std::{path::Path, sync::OnceLock};

static ENGINE: OnceLock<Option<Pdfium>> = OnceLock::new();

pub fn engine() -> Option<&'static Pdfium> {
    ENGINE
        .get_or_init(|| {
            let path = std::env::var_os("PROMETHEIA_PDFIUM_LIBRARY")
                .map(std::path::PathBuf::from)
                .or_else(|| {
                    std::env::current_exe()
                        .ok()
                        .map(|exe| exe.with_file_name(Pdfium::pdfium_platform_library_name()))
                })?;
            match Pdfium::bind_to_library(path) {
                Ok(bindings) => Some(Pdfium::new(bindings)),
                Err(error) => {
                    eprintln!("PDFium unavailable, using Poppler: {error}");
                    None
                }
            }
        })
        .as_ref()
}

pub fn open(path: &Path) -> Option<Result<PdfDocument<'static>, String>> {
    engine().map(|engine| {
        engine
            .load_pdf_from_file(path, None)
            .map_err(|error| error.to_string())
    })
}

pub fn render(
    document: &PdfDocument<'_>,
    page: usize,
    edge: u32,
    rotation: u16,
    text: bool,
) -> Result<PageImage, String> {
    render_with_raster(document, page, edge, rotation, text, None)
}

pub fn render_with_raster(
    document: &PdfDocument<'_>,
    page: usize,
    edge: u32,
    rotation: u16,
    text: bool,
    raster: Option<image::RgbaImage>,
) -> Result<PageImage, String> {
    let index = i32::try_from(page.checked_sub(1).ok_or("Pages start at one.")?)
        .map_err(|_| "Page number too large.")?;
    let page = document
        .pages()
        .get(index)
        .map_err(|error| error.to_string())?;
    let pdf_width = f64::from(page.width().value);
    let pdf_height = f64::from(page.height().value);
    if !pdf_width.is_finite() || !pdf_height.is_finite() || pdf_width <= 0. || pdf_height <= 0. {
        return Err("Invalid PDF page dimensions.".into());
    }
    let scale = f64::from(edge) / pdf_width.max(pdf_height);
    let width = (pdf_width * scale).round().max(1.) as i32;
    let height = (pdf_height * scale).round().max(1.) as i32;
    let buffer = if let Some(buffer) = raster {
        // PDFium describes the geometry of the displayed page. If the
        // experimental renderer disagrees materially with its crop/orientation,
        // render using PDFium so link and annotation coordinates remain valid.
        let ratio = buffer.width() as f64 / buffer.height().max(1) as f64;
        if (ratio / (pdf_width / pdf_height) - 1.).abs() > 0.02 {
            return Err("Hayro and PDFium disagree on the page geometry.".into());
        }
        buffer
    } else {
        let bitmap = page
            .render_with_config(
                &PdfRenderConfig::new()
                    .set_target_size(width, height)
                    .set_format(PdfBitmapFormat::BGRA)
                    .set_reverse_byte_order(false)
                    .set_clear_color(PdfColor::WHITE),
            )
            .map_err(|error| error.to_string())?;
        let width = bitmap.width() as u32;
        let height = bitmap.height() as u32;
        let pixels = bitmap.as_raw_bytes();
        image::RgbaImage::from_raw(width, height, pixels)
            .ok_or("PDFium returned an invalid bitmap.")?
    };
    let words = if text {
        words(&page, pdf_height)
    } else {
        Vec::new()
    };
    let links = if text {
        page.links()
            .iter()
            .filter_map(|link| {
                let rect = rectangle(link.rect().ok()?, pdf_height);
                let target = link
                    .destination()
                    .and_then(|dest| dest.page_index().ok())
                    .and_then(|page| usize::try_from(page).ok())
                    .map(|page| LinkTarget::Page(page + 1))
                    .or_else(|| link.action().and_then(|action| action_target(&action)))?;
                Some(PageLink { rect, target })
            })
            .collect()
    } else {
        Vec::new()
    };
    let label = page.label().map(str::to_owned);
    Ok(render_buffer(
        buffer, pdf_width, pdf_height, words, links, label, rotation,
    ))
}

fn rectangle(rect: PdfRect, height: f64) -> [f64; 4] {
    [
        f64::from(rect.left().value),
        height - f64::from(rect.top().value),
        f64::from(rect.right().value),
        height - f64::from(rect.bottom().value),
    ]
}

fn words(page: &PdfPage<'_>, height: f64) -> Vec<Word> {
    let Ok(text) = page.text() else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let mut current: Option<Word> = None;
    for character in text.chars().iter() {
        let Some(ch) = character.unicode_char() else {
            continue;
        };
        if ch.is_whitespace() || ch.is_control() {
            if let Some(word) = current.take() {
                result.push(word);
            }
            continue;
        }
        let Ok(bounds) = character.loose_bounds() else {
            continue;
        };
        let rect = rectangle(bounds, height);
        if !rect.iter().all(|value| value.is_finite()) {
            continue;
        }
        if let Some(word) = current.as_mut() {
            word.text.push(ch);
            word.rect = [
                word.rect[0].min(rect[0]),
                word.rect[1].min(rect[1]),
                word.rect[2].max(rect[2]),
                word.rect[3].max(rect[3]),
            ];
        } else {
            current = Some(Word {
                text: ch.to_string(),
                rect,
            });
        }
    }
    if let Some(word) = current {
        result.push(word);
    }
    result
}

fn action_target(action: &PdfAction<'_>) -> Option<LinkTarget> {
    if let Some(local) = action.as_local_destination_action() {
        return local
            .destination()
            .ok()?
            .page_index()
            .ok()
            .and_then(|page| usize::try_from(page).ok())
            .map(|page| LinkTarget::Page(page + 1));
    }
    let uri = action.as_uri_action()?.uri().ok()?;
    // Only ordinary web links are exposed by the preview.
    if uri.starts_with("https://") || uri.starts_with("http://") {
        Some(LinkTarget::Uri(uri))
    } else {
        None
    }
}

pub fn outline(document: &PdfDocument<'_>) -> Vec<OutlineEntry> {
    fn append(bookmark: PdfBookmark<'_>, depth: usize, rows: &mut Vec<OutlineEntry>) {
        if depth > 64 || rows.len() >= 5000 {
            return;
        }
        let target = bookmark
            .destination()
            .and_then(|destination| destination.page_index().ok())
            .and_then(|page| usize::try_from(page).ok())
            .map(|page| LinkTarget::Page(page + 1))
            .or_else(|| bookmark.action().and_then(|action| action_target(&action)));
        if let Some(title) = bookmark.title() {
            rows.push(OutlineEntry {
                title,
                depth,
                target,
            });
        }
        for child in bookmark.iter_direct_children() {
            append(child, depth + 1, rows);
        }
    }
    let mut rows = Vec::new();
    if let Some(root) = document.bookmarks().root() {
        append(root.clone(), 0, &mut rows);
        for bookmark in root.iter_siblings() {
            append(bookmark, 0, &mut rows);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_projection_matches_real_pdf_content() {
        let Some(engine) = engine() else { return };
        let mut objects=vec![
            "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R >>".to_owned(),
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".into(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
            String::new(),
            "<< /Type /Outlines /First 7 0 R /Last 7 0 R /Count 1 >>".into(),
            "<< /Title (Introduction) /Parent 6 0 R /Dest [3 0 R /Fit] >>".into(),
        ];
        let stream = "1 0 .7 rg 75 440 450 250 re f\n0 0 0 rg BT /F1 14 Tf 50 740 Td (A native PDF renderer) Tj ET\n";
        objects[4] = format!(
            "<< /Length {} >>\nstream\n{}endstream",
            stream.len(),
            stream
        );
        let mut bytes = "%PDF-1.4\n".to_string();
        let mut offsets = vec![];
        for (index, object) in objects.iter().enumerate() {
            offsets.push(bytes.len());
            bytes.push_str(&format!("{} 0 obj\n{}\nendobj\n", index + 1, object));
        }
        let xref = bytes.len();
        bytes.push_str(&format!(
            "xref\n0 {}\n0000000000 65535 f \n",
            offsets.len() + 1
        ));
        for offset in offsets {
            bytes.push_str(&format!("{offset:010} 00000 n \n"));
        }
        bytes.push_str(&format!(
            "trailer\n<< /Size 8 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        ));
        let doc = engine
            .load_pdf_from_byte_slice(bytes.as_bytes(), None)
            .unwrap();
        let page = render(&doc, 1, 1400, 0, true).unwrap();
        assert_eq!(
            page.words
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            "A native PDF renderer"
        );
        assert!(page.words[0].rect[1] < 100.);
        assert!(
            page.image
                .as_bytes(0)
                .unwrap()
                .chunks_exact(4)
                .any(|pixel| pixel[2] > 240 && pixel[1] < 20 && pixel[0] > 150)
        );
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), bytes.as_bytes()).unwrap();
        let raster = crate::hayro_backend::raster(file.path(), 1, 1400).unwrap();
        assert!((raster.width() as f32 - page.width).abs() <= 1.);
        assert!((raster.height() as f32 - page.height).abs() <= 1.);
        assert!(
            raster
                .pixels()
                .any(|pixel| pixel[2] > 240 && pixel[1] < 20 && pixel[0] > 150)
        );
        let rotated = render(&doc, 1, 1400, 90, true).unwrap();
        assert_eq!((page.width, page.height), (rotated.height, rotated.width));
        assert_eq!(outline(&doc)[0].title, "Introduction");
    }
}
