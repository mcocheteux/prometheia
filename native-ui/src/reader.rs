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
    ) -> Result<Self, String> {
        let (_, path) = library.pdf_source(attachment).map_err(|e| e.to_string())?;
        if let Some(Ok(document)) = crate::pdfium_backend::open(&path) {
            let count = usize::try_from(document.pages().len()).unwrap_or_default();
            if count == 0 {
                return Err("PDF has no pages.".into());
            }
            let page = page.clamp(1, count);
            let first_image = crate::pdfium_backend::render(&document, page, 1400, 0, true).ok();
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
pub fn render_page(path: &Path, page: usize, rotation: u16) -> Result<PageImage, String> {
    if let Some(Ok(document)) = crate::pdfium_backend::open(path) {
        if let Ok(image) = crate::pdfium_backend::render(&document, page, 1400, rotation, true) {
            return Ok(image);
        }
    }
    render(path, page, "1400", true, rotation)
}
pub fn render_thumbnail(path: &Path, page: usize) -> Result<PageImage, String> {
    if let Some(Ok(document)) = crate::pdfium_backend::open(path) {
        if let Ok(image) = crate::pdfium_backend::render(&document, page, 300, 0, false) {
            return Ok(image);
        }
    }
    render(path, page, "300", false, 0)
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
    Ok(render_buffer(
        buffer,
        pdf_width,
        pdf_height,
        words,
        Vec::new(),
        None,
        rotation,
    ))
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
