use gpui::{Image, ImageFormat, ListAlignment, ListState, px};
use prometheia_library::Library;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, LazyLock},
};

#[derive(Clone)]
pub struct PageImage {
    pub image: Arc<Image>,
    pub width: f32,
    pub height: f32,
    pub words: Vec<Word>,
    pub pdf_width: f64,
    pub pdf_height: f64,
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
}
pub struct ReaderInfo {
    pub attachment: String,
    pub title: String,
    pub filename: String,
    pub paper: String,
    pub path: PathBuf,
    pub page: usize,
    pub count: usize,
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
            images: BTreeMap::new(),
            pending: BTreeSet::new(),
            errors: BTreeMap::new(),
            revision: 0,
        }
    }
}
pub fn render_page(path: &Path, page: usize, _rotation: u16) -> Result<PageImage, String> {
    render(path, page, "1400", true)
}
pub fn render_thumbnail(path: &Path, page: usize) -> Result<PageImage, String> {
    render(path, page, "300", false)
}
fn render(path: &Path, page: usize, scale: &str, text: bool) -> Result<PageImage, String> {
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
    let bytes = result.stdout;
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap()) as f32;
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap()) as f32;
    let (pdf_width, pdf_height, words) = if text {
        extracted
            .filter(|output| output.status.success())
            .map(|output| parse_words(&String::from_utf8_lossy(&output.stdout)))
            .unwrap_or((612., 792., vec![]))
    } else {
        (612., 792., vec![])
    };
    Ok(PageImage {
        image: Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
        width,
        height,
        words,
        pdf_width,
        pdf_height,
    })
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
