//! Experimental pure-Rust rasterizer. PDFium remains the document metadata,
//! link, and text-geometry provider so switching renderers preserves annotations.
use hayro::{
    PixmapSettings, RenderCache, RenderSettings, hayro_interpret::InterpreterSettings,
    hayro_syntax::Pdf, vello_cpu::color::palette::css::WHITE,
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

struct CachedDocument {
    path: PathBuf,
    length: u64,
    modified: Option<SystemTime>,
    bytes: Arc<Vec<u8>>,
}

// Retain at most one reasonably sized PDF across page/thumbnail jobs. The
// bytes are immutable while being interpreted, and the cache is invalidated
// if the source changes.
static DOCUMENT: Mutex<Option<CachedDocument>> = Mutex::new(None);
const MAX_CACHED_BYTES: u64 = 64 * 1024 * 1024;

fn bytes(path: &Path) -> Result<Arc<Vec<u8>>, String> {
    let metadata = path.metadata().map_err(|error| error.to_string())?;
    let modified = metadata.modified().ok();
    let mut cache = DOCUMENT.lock().map_err(|_| "PDF cache unavailable.")?;
    if let Some(current) = cache.as_ref() {
        if current.path == path && current.length == metadata.len() && current.modified == modified
        {
            return Ok(current.bytes.clone());
        }
    }
    let bytes = Arc::new(std::fs::read(path).map_err(|error| error.to_string())?);
    if metadata.len() <= MAX_CACHED_BYTES {
        *cache = Some(CachedDocument {
            path: path.to_owned(),
            length: metadata.len(),
            modified,
            bytes: bytes.clone(),
        });
    }
    Ok(bytes)
}

pub fn raster(path: &Path, page: usize, edge: u32) -> Result<image::RgbaImage, String> {
    let data = bytes(path)?;
    std::panic::catch_unwind(|| {
        let pdf =
            Pdf::new(data).map_err(|error| format!("Hayro could not open this PDF: {error:?}"))?;
        let page = pdf
            .pages()
            .get(page.checked_sub(1).ok_or("Pages start at one.")?)
            .ok_or("PDF page does not exist.")?;
        let (width, height) = page.render_dimensions();
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. || edge == 0 {
            return Err("Invalid PDF page dimensions.".into());
        }
        let scale = edge as f32 / width.max(height);
        let pixmap = hayro::render(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let mut pixels = pixmap.data_as_u8_slice().to_vec();
        // Both renderers use a white background; GPUI consumes BGRA.
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        image::RgbaImage::from_raw(
            u32::from(pixmap.width()),
            u32::from(pixmap.height()),
            pixels,
        )
        .ok_or("Hayro returned an invalid bitmap.".into())
    })
    .map_err(|_| "Hayro could not render this page.".to_owned())?
}
