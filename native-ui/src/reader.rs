use gpui::{ListAlignment, ListState, RenderImage, px};
use prometheia_library::Library;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, LazyLock},
};

#[derive(Clone)]
pub struct PageImage {
    pub renderer: Renderer,
    pub image: Arc<RenderImage>,
    pub width: f32,
    pub height: f32,
    pub words: Vec<Word>,
    pub pdf_width: f64,
    pub pdf_height: f64,
    pub links: Vec<PageLink>,
    pub label: Option<String>,
    pub rotation: u16,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Renderer {
    #[default]
    Pdfium,
    Hayro,
    Poppler,
}
impl Renderer {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pdfium => "PDFium",
            Self::Hayro => "Hayro",
            Self::Poppler => "Poppler",
        }
    }
    pub fn selectable(value: &str) -> Self {
        if value.eq_ignore_ascii_case("hayro") {
            Self::Hayro
        } else {
            Self::Pdfium
        }
    }
}

#[derive(Clone, Debug)]
pub enum LinkTarget {
    Page(usize),
    Uri(String),
}
#[derive(Clone, Debug)]
pub struct PageLink {
    pub rect: [f64; 4],
    pub target: LinkTarget,
}
#[derive(Clone, Debug)]
pub struct OutlineEntry {
    pub title: String,
    pub depth: usize,
    pub target: Option<LinkTarget>,
}

impl PageImage {
    pub fn display_dimensions(&self) -> (f64, f64) {
        if self.rotation % 180 == 90 {
            (self.pdf_height, self.pdf_width)
        } else {
            (self.pdf_width, self.pdf_height)
        }
    }
    pub fn original_rect(&self, rect: [f64; 4]) -> [f64; 4] {
        let [x1, y1, x2, y2] = rect;
        match self.rotation % 360 {
            90 => [y1, self.pdf_height - x2, y2, self.pdf_height - x1],
            180 => [
                self.pdf_width - x2,
                self.pdf_height - y2,
                self.pdf_width - x1,
                self.pdf_height - y1,
            ],
            270 => [self.pdf_width - y2, x1, self.pdf_width - y1, x2],
            _ => rect,
        }
    }

    pub fn region_jpeg(&self, rect: [f64; 4]) -> Result<String, String> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let (width, height) = self.display_dimensions();
        let pixels = self.image.as_bytes(0).ok_or("Page pixels unavailable.")?;
        let pixel_width = self.width as u32;
        let pixel_height = self.height as u32;
        let x1 = (rect[0] / width * self.width as f64)
            .floor()
            .clamp(0., self.width as f64) as u32;
        let y1 = (rect[1] / height * self.height as f64)
            .floor()
            .clamp(0., self.height as f64) as u32;
        let x2 = (rect[2] / width * self.width as f64)
            .ceil()
            .clamp(0., self.width as f64) as u32;
        let y2 = (rect[3] / height * self.height as f64)
            .ceil()
            .clamp(0., self.height as f64) as u32;
        let (w, h) = (x2.saturating_sub(x1), y2.saturating_sub(y1));
        if w < 2 || h < 2 || pixels.len() != pixel_width as usize * pixel_height as usize * 4 {
            return Err("Select a larger region.".into());
        }
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        for y in y1..y2 {
            for x in x1..x2 {
                let offset = ((y * pixel_width + x) * 4) as usize;
                rgb.extend_from_slice(&[pixels[offset + 2], pixels[offset + 1], pixels[offset]]);
            }
        }
        let mut image = image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(w, h, rgb).ok_or("Invalid region.")?,
        );
        if w.max(h) > 1400 {
            image = image.resize(1400, 1400, image::imageops::FilterType::Lanczos3);
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 86)
            .encode_image(&image)
            .map_err(|error| error.to_string())?;
        Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)))
    }
    pub fn display_rect(&self, rect: [f64; 4]) -> [f64; 4] {
        let [x1, y1, x2, y2] = rect;
        match self.rotation % 360 {
            90 => [self.pdf_height - y2, x1, self.pdf_height - y1, x2],
            180 => [
                self.pdf_width - x2,
                self.pdf_height - y2,
                self.pdf_width - x1,
                self.pdf_height - y1,
            ],
            270 => [y1, self.pdf_width - x2, y2, self.pdf_width - x1],
            _ => rect,
        }
    }
}
pub fn render_buffer(
    mut buffer: image::RgbaImage,
    pdf_width: f64,
    pdf_height: f64,
    words: Vec<Word>,
    links: Vec<PageLink>,
    label: Option<String>,
    rotation: u16,
) -> PageImage {
    // GPUI expects BGRA in RenderImage. Both native and fallback callers normalize to BGRA.
    buffer = match rotation % 360 {
        90 => image::imageops::rotate90(&buffer),
        180 => image::imageops::rotate180(&buffer),
        270 => image::imageops::rotate270(&buffer),
        _ => buffer,
    };
    let width = buffer.width() as f32;
    let height = buffer.height() as f32;
    PageImage {
        renderer: Renderer::Pdfium,
        image: Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])),
        width,
        height,
        words,
        pdf_width,
        pdf_height,
        links,
        label,
        rotation,
    }
}

#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub rect: [f64; 4],
}

pub struct ReaderTab {
    pub attachment: String,
    pub title: String,
    pub filename: String,
    pub paper: String,
    pub path: PathBuf,
    pub page: usize,
    pub count: usize,
    pub zoom: f32,
    pub rotation: u16,
    pub scroll: ListState,
    pub images: BTreeMap<usize, PageImage>,
    pub pending: BTreeSet<usize>,
    pub errors: BTreeMap<usize, String>,
    pub revision: u64,
    pub outline: Vec<OutlineEntry>,
}
pub struct ReaderInfo {
    pub attachment: String,
    pub title: String,
    pub filename: String,
    pub paper: String,
    pub path: PathBuf,
    pub page: usize,
    pub count: usize,
    first_image: Option<PageImage>,
    outline: Vec<OutlineEntry>,
}
impl ReaderInfo {
    pub fn new(
        library: &Library,
        attachment: &str,
        paper: &str,
        title: &str,
        filename: &str,
        page: usize,
        renderer: Renderer,
    ) -> Result<Self, String> {
        let (_, path) = library.pdf_source(attachment).map_err(|e| e.to_string())?;
        if let Some(Ok(document)) = crate::pdfium_backend::open(&path) {
            let count = usize::try_from(document.pages().len()).unwrap_or_default();
            if count == 0 {
                return Err("PDF has no pages.".into());
            }
            let page = page.clamp(1, count);
            let first_image = render_document(&document, &path, page, 1400, 0, true, renderer).ok();
            let outline = crate::pdfium_backend::outline(&document);
            return Ok(Self {
                attachment: attachment.into(),
                title: title.into(),
                filename: filename.into(),
                paper: paper.into(),
                path,
                page,
                count,
                first_image,
                outline,
            });
        }
        let info = Command::new("pdfinfo")
            .env("LC_ALL", "C")
            .arg(&path)
            .output()
            .map_err(|e| e.to_string())?;
        let count = String::from_utf8_lossy(&info.stdout)
            .lines()
            .find_map(|line| line.strip_prefix("Pages:")?.trim().parse::<usize>().ok())
            .filter(|n| *n > 0)
            .ok_or("Could not read the PDF page count.")?;
        Ok(Self {
            attachment: attachment.into(),
            title: title.into(),
            filename: filename.into(),
            paper: paper.into(),
            path,
            page: page.clamp(1, count),
            count,
            first_image: None,
            outline: Vec::new(),
        })
    }

    pub fn into_tab(self) -> ReaderTab {
        ReaderTab {
            attachment: self.attachment,
            title: self.title,
            filename: self.filename,
            paper: self.paper,
            path: self.path,
            page: self.page,
            count: self.count,
            zoom: 1.,
            rotation: 0,
            scroll: ListState::new(self.count, ListAlignment::Top, px(350.))
                .with_uniform_item_height(px(850.)),
            images: self
                .first_image
                .map(|image| BTreeMap::from([(self.page, image)]))
                .unwrap_or_default(),
            pending: BTreeSet::new(),
            errors: BTreeMap::new(),
            revision: 0,
            outline: self.outline,
        }
    }
}
pub fn render_page(
    path: &Path,
    page: usize,
    rotation: u16,
    renderer: Renderer,
) -> Result<PageImage, String> {
    if let Some(Ok(document)) = crate::pdfium_backend::open(path) {
        if let Ok(image) = render_document(&document, path, page, 1400, rotation, true, renderer) {
            return Ok(image);
        }
    }
    render(path, page, "1400", true, rotation)
}
pub fn render_thumbnail(path: &Path, page: usize, renderer: Renderer) -> Result<PageImage, String> {
    if let Some(Ok(document)) = crate::pdfium_backend::open(path) {
        if let Ok(image) = render_document(&document, path, page, 300, 0, false, renderer) {
            return Ok(image);
        }
    }
    render(path, page, "300", false, 0)
}
fn render_document(
    document: &pdfium_render::prelude::PdfDocument<'_>,
    path: &Path,
    page: usize,
    edge: u32,
    rotation: u16,
    text: bool,
    renderer: Renderer,
) -> Result<PageImage, String> {
    if renderer == Renderer::Hayro {
        match crate::hayro_backend::raster(path, page, edge).and_then(|raster| {
            crate::pdfium_backend::render_with_raster(
                document,
                page,
                edge,
                rotation,
                text,
                Some(raster),
            )
        }) {
            Ok(mut image) => {
                image.renderer = Renderer::Hayro;
                trace_renderer(&image, page, text);
                return Ok(image);
            }
            Err(error) => log::warn!("Hayro page {page}: {error}; falling back to PDFium"),
        }
    }
    let image = crate::pdfium_backend::render(document, page, edge, rotation, text)?;
    trace_renderer(&image, page, text);
    Ok(image)
}
fn trace_renderer(image: &PageImage, page: usize, full: bool) {
    if std::env::var_os("PROMETHEIA_RASTER_TRACE").is_some() {
        eprintln!(
            "raster backend={} page={} full={}",
            image.renderer.name(),
            page,
            full
        );
    }
}
fn render(
    path: &Path,
    page: usize,
    scale: &str,
    text: bool,
    rotation: u16,
) -> Result<PageImage, String> {
    let page_string = page.to_string();
    let extract = text
        .then(|| {
            Command::new("pdftotext")
                .args(["-bbox", "-f", &page_string, "-l", &page_string])
                .arg(path)
                .arg("-")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        })
        .flatten();
    let result = Command::new("pdftocairo")
        .args([
            "-png",
            "-singlefile",
            "-scale-to",
            scale,
            "-f",
            &page_string,
            "-l",
            &page_string,
        ])
        .arg(path)
        .arg("-")
        .output();
    let extracted = extract.and_then(|child| child.wait_with_output().ok());
    let result = result.map_err(|e| e.to_string())?;
    if !result.status.success() || result.stdout.len() < 24 {
        return Err("This PDF page could not be rendered.".into());
    }
    let mut buffer = image::load_from_memory_with_format(&result.stdout, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    for pixel in buffer.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let (pdf_width, pdf_height, words) = if text {
        extracted
            .filter(|output| output.status.success())
            .map(|output| parse_words(&String::from_utf8_lossy(&output.stdout)))
            .unwrap_or((612., 792., vec![]))
    } else {
        (612., 792., vec![])
    };
    let mut image = render_buffer(
        buffer,
        pdf_width,
        pdf_height,
        words,
        Vec::new(),
        None,
        rotation,
    );
    image.renderer = Renderer::Poppler;
    trace_renderer(&image, page, text);
    Ok(image)
}
fn parse_words(document: &str) -> (f64, f64, Vec<Word>) {
    static PAGE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"<page width="([0-9.]+)" height="([0-9.]+)""#).unwrap()
    });
    let Some(bounds) = PAGE.captures(document) else {
        return (612., 792., vec![]);
    };
    let width = bounds[1].parse::<f64>().unwrap_or(612.);
    let height = bounds[2].parse::<f64>().unwrap_or(792.);
    static WORD: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
        r#"<word xMin="([0-9.]+)" yMin="([0-9.]+)" xMax="([0-9.]+)" yMax="([0-9.]+)">(.*?)</word>"#,
    ).unwrap()
    });
    let words = WORD
        .captures_iter(document)
        .filter_map(|m| {
            let rect = [
                m[1].parse().ok()?,
                m[2].parse().ok()?,
                m[3].parse().ok()?,
                m[4].parse().ok()?,
            ];
            let text = m[5]
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", &char::from(34).to_string())
                .replace("&apos;", "'");
            Some(Word { text, rect })
        })
        .collect();
    (width, height, words)
}
