use crate::{
    icons::icon,
    input::TextInput,
    reader::{
        LinkTarget, PageImage, ReaderInfo, ReaderTab, Renderer, render_page, render_thumbnail,
    },
    research::{ResearchAction, execute},
    theme::{Appearance, Theme, button, heading, quiet_button, rule, text},
};
use gpui::{
    App, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, FontWeight, ImageSource,
    KeyDownEvent, ListOffset, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, PathPromptOptions, Pixels, Render, Rgba, ScrollEvent, ScrollStrategy,
    UniformListScrollHandle, Window, canvas, div, fill, img, list, point, prelude::*, px, rgb,
    size, uniform_list,
};
use prometheia_library::{
    Library, PdfHit, PdfMatchMode, Reference, ReferenceDraft, ReferenceEdit, Research,
    ResearchGroupRef, Snapshot, SyncTarget,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
};

const REFERENCE_FIELDS: [(&str, &str); 16] = [
    ("date", "Year"),
    ("DOI", "DOI"),
    ("publicationTitle", "Journal"),
    ("abstractNote", "Abstract"),
    ("url", "URL"),
    ("volume", "Volume"),
    ("issue", "Issue"),
    ("pages", "Pages"),
    ("publisher", "Publisher"),
    ("bookTitle", "Book title"),
    ("proceedingsTitle", "Proceedings"),
    ("ISBN", "ISBN"),
    ("ISSN", "ISSN"),
    ("language", "Language"),
    ("edition", "Edition"),
    ("citationKey", "Citation key"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Library,
    Inbox,
    Map,
    Projects,
    Statistics,
    Reader,
    Settings,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Starred,
    Recent,
    Missing,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    YearDescending,
    YearAscending,
    TitleAscending,
    TitleDescending,
    FileDescending,
    FileAscending,
}
#[derive(Clone)]
enum FormKind {
    Add,
    Capture,
    Edit(String),
    NewFolder(Option<String>),
    RenameFolder(String),
    File(Vec<String>, Option<String>),
    MoveFolder(String),
    DeleteFolder(String),
    DeletePapers(Vec<String>),
    RemovePapers(Vec<String>, String),
    Note(
        String,
        Option<String>,
        Option<String>,
        Option<(usize, Vec<[f64; 4]>)>,
    ),
    Project(Option<i64>),
    ProjectFolder(i64),
    ProjectClip(String, usize, Vec<[f64; 4]>, String),
    ProjectEvidence(String, usize, Option<(i64, i64)>),
    DeleteProjectItem(i64, i64, bool),
    Highlight(String),
    DeleteHighlight(String),
    DeleteNote(String),
    DeleteProject(i64),
    SavedSearch,
    StatsScope,
    JumpPage,
    Citation(Vec<String>),
    CitationKey(String),
    CitingWorks,
    DuplicateReview(Arc<crate::logic::DuplicateResolution>),
    MergePair(String, String),
    Import(Arc<ZoteroDraft>),
    Bibliography(
        Arc<Vec<prometheia_library::BibliographyReference>>,
        Option<String>,
    ),
    AgentAccess,
    Cloud,
    CloudQuestion,
    Backup,
    BackupReview(PathBuf, bool),
    SyncConflicts,
    DisconnectSync,
    Help,
    Proposal(String),
}
#[derive(Clone)]
enum UndoAction {
    FolderMove(Value),
    Highlight(String),
    Note(String),
}

struct ProposalSelection {
    draft: prometheia_library::AgentProjectDraft,
    papers: BTreeSet<String>,
    searches: BTreeSet<usize>,
    evidence: BTreeSet<usize>,
    removals: BTreeSet<String>,
    move_papers: bool,
    rename: bool,
    fields: Vec<Vec<Entity<TextInput>>>,
}

struct ZoteroDraft {
    source: PathBuf,
    linked_base: Option<PathBuf>,
    previous_linked_base: Option<String>,
    locations: BTreeMap<String, PathBuf>,
    report: prometheia_library::ImportReport,
}
impl ZoteroDraft {
    fn options(&self) -> prometheia_library::ZoteroImportOptions<'_> {
        prometheia_library::ZoteroImportOptions {
            linked_base: self.linked_base.as_deref(),
            previous_linked_base: self.previous_linked_base.as_deref(),
            locations: Some(&self.locations),
        }
    }
}

struct Form {
    kind: FormKind,
    title: String,
    fields: Vec<(String, Entity<TextInput>)>,
    message: String,
    choice: Option<String>,
    checked: bool,
}
struct Menu {
    x: f32,
    y: f32,
    kind: MenuKind,
}
#[derive(Clone)]
enum MenuKind {
    Paper,
    Folder(String),
    Library,
    Sort,
    Project(i64),
}
#[derive(Clone, Debug)]
struct MapNode {
    id: String,
    label: String,
    authors: String,
    count: usize,
    x: f32,
    y: f32,
}
#[derive(Clone, Debug)]
struct MapEdge {
    from: usize,
    to: usize,
    count: usize,
    source: Option<(String, usize)>,
    openalex: Option<String>,
    reason: String,
}
impl MapEdge {
    fn new(from: usize, to: usize) -> Self {
        Self {
            from,
            to,
            count: 1,
            source: None,
            openalex: None,
            reason: String::new(),
        }
    }
}
/// The graph retains world coordinates. A uniform grid bounds pointer hit
/// testing and zoomed rendering to the nodes near the viewport.
#[derive(Default)]
struct MapSpatial {
    cells: std::collections::HashMap<(i32, i32), Vec<usize>>,
}
impl MapSpatial {
    const CELLS: f32 = 32.;
    fn cell(x: f32, y: f32) -> (i32, i32) {
        (
            (x * Self::CELLS).floor() as i32,
            (y * Self::CELLS).floor() as i32,
        )
    }
    fn new(nodes: &[MapNode]) -> Self {
        let mut grid = Self::default();
        for (index, node) in nodes.iter().enumerate() {
            grid.cells
                .entry(Self::cell(node.x, node.y))
                .or_default()
                .push(index);
        }
        grid
    }
    fn query(&self, min: (f32, f32), max: (f32, f32)) -> Vec<usize> {
        let (left, top) = Self::cell(min.0, min.1);
        let (right, bottom) = Self::cell(max.0, max.1);
        let mut result = Vec::new();
        for x in left..=right {
            for y in top..=bottom {
                if let Some(nodes) = self.cells.get(&(x, y)) {
                    result.extend_from_slice(nodes);
                }
            }
        }
        result
    }
}
fn map_world(point: (f32, f32), bounds: Bounds<Pixels>, zoom: f32, pan: (f32, f32)) -> (f32, f32) {
    let (w, h) = (
        f32::from(bounds.size.width).max(1.),
        f32::from(bounds.size.height).max(1.),
    );
    (
        0.5 + (point.0 - f32::from(bounds.origin.x) - w * 0.5 - pan.0) / (w * zoom.max(1.)),
        0.5 + (point.1 - f32::from(bounds.origin.y) - h * 0.5 - pan.1) / (h * zoom.max(1.)),
    )
}
/// A bounded texture of the static graph nodes. The camera can transform this
/// without emitting thousands of GPU primitives. Edges and selected nodes
/// remain live, and close-up rendering uses the spatial index.
struct MapOverview {
    nodes: Arc<Vec<MapNode>>,
    visible: Arc<Vec<bool>>,
    size: (u32, u32),
    color: u32,
    image: Arc<gpui::RenderImage>,
}

impl MapOverview {
    fn build(
        nodes: Arc<Vec<MapNode>>,
        visible: Arc<Vec<bool>>,
        adjacency: &[Vec<usize>],
        bounds: Bounds<Pixels>,
        color: u32,
        dimensions: (u32, u32),
    ) -> Self {
        let (width, height) = dimensions;
        let sx = width as f32 / f32::from(bounds.size.width).max(1.);
        let sy = height as f32 / f32::from(bounds.size.height).max(1.);
        let mut pixels = image::RgbaImage::new(width, height);
        for (index, node) in nodes.iter().enumerate() {
            if visible.get(index) != Some(&true) {
                continue;
            }
            // Nodes explicitly moved beyond the graph's world bounds remain
            // live so they cannot disappear when the overview is used.
            if !(0.0..=1.0).contains(&node.x) || !(0.0..=1.0).contains(&node.y) {
                continue;
            }
            let linked = !adjacency[index].is_empty();
            if linked { continue; }
            let opacity = if node.count == 0 { 105. } else { 195. };
            let radius = map_radius(node, nodes.len(), bounds, 1.);
            let x = node.x * width as f32;
            let y = node.y * height as f32;
            let rx = radius * sx;
            let ry = radius * sy;
            for py in ((y - ry - 1.).floor() as i32).max(0)..((y + ry + 1.).ceil() as i32).min(height as i32) {
                for px in ((x - rx - 1.).floor() as i32).max(0)..((x + rx + 1.).ceil() as i32).min(width as i32) {
                    let distance = ((px as f32 + 0.5 - x) / rx).hypot((py as f32 + 0.5 - y) / ry);
                    let coverage = ((1. - distance) * rx.min(ry) + 0.5).clamp(0., 1.);
                    let alpha = (coverage * opacity) as u8;
                    if alpha > pixels.get_pixel(px as u32, py as u32).0[3] {
                        pixels.put_pixel(px as u32, py as u32, image::Rgba([
                            color as u8, (color >> 8) as u8, (color >> 16) as u8, alpha,
                        ]));
                    }
                }
            }
        }
        Self {
            nodes, visible, size: dimensions, color,
            image: Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])),
        }
    }
}

#[derive(Default)]
struct StatsSummary {
    total: usize,
    pdf: usize,
    unknown: usize,
    decades: BTreeMap<i32, usize>,
}
#[derive(Default)]
struct MapData {
    nodes: Arc<Vec<MapNode>>,
    edges: Arc<Vec<MapEdge>>,
    neighbors: Arc<Vec<Vec<usize>>>,
    visible: Arc<Vec<bool>>,
    spatial: Arc<MapSpatial>,
    ranked: Vec<usize>,
    visible_ranked: Arc<Vec<usize>>,
    visible_edges: usize,
    linked_nodes: usize,
    clusters: usize,
    selected: Option<usize>,
    hovered: Option<usize>,
    zoom: f32,
    pan: (f32, f32),
    kind: String,
    message: Option<String>,
    coverage: Option<String>,
}
#[derive(Clone, Copy)]
struct MapDrag {
    start: (f32, f32),
    last: (f32, f32),
    node: Option<usize>,
    moved: bool,
    position: Option<(f32, f32)>,
}
#[derive(Clone)]
struct Preferences {
    appearance: Appearance,
    recent: Vec<String>,
    positions: BTreeMap<String, usize>,
    citation_style: String,
    renderer: Renderer,
    automatic_index: bool,
    capture_metrics: bool,
}
impl Preferences {
    fn load(path: &std::path::Path) -> Self {
        let v = std::fs::read(path.join("gpui-ui.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .unwrap_or_default();
        Self {
            appearance: match v["appearance"].as_str() {
                Some("Dark") => Appearance::Dark,
                Some("Sepia") => Appearance::Sepia,
                _ => Appearance::Light,
            },
            recent: serde_json::from_value(v["recent"].clone()).unwrap_or_default(),
            positions: serde_json::from_value(v["positions"].clone()).unwrap_or_default(),
            renderer: Renderer::selectable(
                std::env::var("PROMETHEIA_PDF_RENDERER")
                    .ok()
                    .as_deref()
                    .or_else(|| v["pdfRenderer"].as_str())
                    .unwrap_or("PDFium"),
            ),
            automatic_index: v["automaticIndex"].as_bool().unwrap_or(false),
            capture_metrics: v["captureMetrics"].as_bool().unwrap_or(true),
            citation_style: v["citationStyle"]
                .as_str()
                .filter(|style| matches!(*style, "apa" | "harvard1" | "vancouver"))
                .unwrap_or("apa")
                .into(),
        }
    }
    fn save(&self, path: &std::path::Path) {
        if let Ok(bytes) = serde_json::to_vec(
            &json!({"appearance":self.appearance.name(),"recent":self.recent,"positions":self.positions,"citationStyle":self.citation_style,"pdfRenderer":self.renderer.name(),"automaticIndex":self.automatic_index,"captureMetrics":self.capture_metrics}),
        ) {
            let _ = std::fs::write(path.join("gpui-ui.json"), bytes);
        }
    }
}
pub struct Workspace {
    linked_bibtex: Arc<Mutex<crate::linked_bibliography::LinkedBibliography>>,
    linked_status: Vec<crate::linked_bibliography::Link>,
    library: Library,
    directory: PathBuf,
    catalog: Snapshot,
    research: Research,
    searchable: Vec<String>,
    sorted_references: Vec<usize>,
    indexed_sort: Option<Sort>,
    visible: Vec<usize>,
    search: Entity<TextInput>,
    query: String,
    selection: BTreeSet<String>,
    selected: Option<usize>,
    anchor: Option<usize>,
    view: View,
    filter: Filter,
    sort: Sort,
    folder: Option<String>,
    expanded: BTreeSet<String>,
    group: Option<BTreeSet<String>>,
    group_label: Option<String>,
    table_scroll: UniformListScrollHandle,
    focus: FocusHandle,
    preferences: Preferences,
    dialog: Option<Form>,
    menu: Option<Menu>,
    status: String,
    undo: Option<UndoAction>,
    busy: bool,
    pdf_hits: Vec<PdfHit>,
    pdf_has_more: bool,
    pdf_loading: bool,
    pdf_match_mode: PdfMatchMode,
    pdf_search_revision: u64,
    search_pdf: bool,
    reader_tabs: Vec<ReaderTab>,
    active_tab: Option<usize>,
    annotations_open: bool,
    contents_open: bool,
    selected_words: Option<(usize, Vec<usize>)>,
    selected_region: Option<(usize, [f64; 4])>,
    reader_find: Entity<TextInput>,
    reader_find_query: String,
    reader_find_hits: Vec<usize>,
    thumbnail: Option<(String, PageImage)>,
    thumbnail_pending: Option<String>,
    recent_thumbnail: Option<(String, usize, PageImage)>,
    recent_thumbnail_pending: Option<(String, usize)>,
    page_bounds: Rc<RefCell<BTreeMap<usize, Bounds<Pixels>>>>,
    pdf_drag: Option<(usize, f32, f32)>,
    map: MapData,
    map_revision: u64,
    map_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    map_overview: Rc<RefCell<Option<MapOverview>>>,
    map_drag: Option<MapDrag>,
    map_search: Entity<TextInput>,
    map_query: String,
    map_browse: bool,
    map_page: usize,
    map_connections: bool,
    map_loading: bool,
    map_all: bool,
    map_focus: Option<usize>,
    project: Option<i64>,
    proposal_selection: Option<ProposalSelection>,
    suspended_proposal: Option<Form>,
    source_highlight: Option<(String, usize, Vec<[f64; 4]>)>,
    clip_previews: RefCell<BTreeMap<i64, Arc<gpui::RenderImage>>>,
    related_seed: Option<String>,
    related_connection: String,
    cloud: Arc<prometheia_library::cloud::CloudSetup>,
    cloud_question: Value,
    settings_agent: Option<AgentDraft>,
    stats: Option<Value>,
    stats_summary: StatsSummary,
    stats_folder: Option<String>,
    settings_sync: Value,
    sync_choices: BTreeMap<String, prometheia_library::SyncSide>,
    restored_directory: Option<PathBuf>,
    doi_candidates: Vec<Value>,
    citations: Value,
    repository: Option<(String, Option<String>)>,
    pdf_index_status: Value,
    indexing: bool,
}
struct AgentDraft {
    enabled: bool,
    notes: bool,
    projects: bool,
    pdfs: bool,
    collections: BTreeSet<String>,
}

impl Workspace {
    pub fn new(
        library: Library,
        directory: PathBuf,
        catalog: Snapshot,
        research: Research,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prefs = Preferences::load(&directory);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let search = cx.new(|cx| TextInput::new(cx, "Search your library", ""));
        let reader_find = cx.new(|cx| TextInput::new(cx, "Find in PDF", ""));
        let map_search = cx.new(|cx| TextInput::new(cx, "Find in map", ""));
        cx.observe(&map_search, |this, _, cx| this.map_query_changed(cx))
            .detach();
        cx.observe(&search, |this, _, cx| this.query_changed(cx))
            .detach();
        cx.observe(&reader_find, |this, _, cx| this.reader_find_changed(cx))
            .detach();
        let linked_bibtex = Arc::new(Mutex::new(
            crate::linked_bibliography::LinkedBibliography::new(&directory),
        ));
        let linked_status = linked_bibtex
            .lock()
            .map(|state| state.links())
            .unwrap_or_default();
        let mut this = Self {
            linked_bibtex,
            linked_status,
            library,
            directory,
            catalog: merge_catalog(catalog, &research.merged),
            research,
            searchable: vec![],
            sorted_references: vec![],
            indexed_sort: None,
            visible: vec![],
            search,
            query: String::new(),
            selection: BTreeSet::new(),
            selected: None,
            anchor: None,
            view: View::Library,
            filter: Filter::All,
            sort: Sort::YearDescending,
            folder: None,
            expanded: BTreeSet::new(),
            group: None,
            group_label: None,
            table_scroll: UniformListScrollHandle::new(),
            focus,
            preferences: prefs,
            dialog: None,
            menu: None,
            status: String::new(),
            undo: None,
            busy: false,
            pdf_hits: vec![],
            pdf_has_more: false,
            pdf_loading: false,
            pdf_match_mode: PdfMatchMode::All,
            pdf_search_revision: 0,
            search_pdf: false,
            reader_tabs: vec![],
            active_tab: None,
            annotations_open: true,
            contents_open: false,
            selected_words: None,
            selected_region: None,
            reader_find,
            reader_find_query: String::new(),
            reader_find_hits: vec![],
            thumbnail: None,
            thumbnail_pending: None,
            recent_thumbnail: None,
            recent_thumbnail_pending: None,
            page_bounds: Rc::new(RefCell::new(BTreeMap::new())),
            pdf_drag: None,
            map: MapData {
                zoom: 1.,
                kind: "Papers".into(),
                ..Default::default()
            },
            map_revision: 0,
            map_bounds: Rc::new(RefCell::new(None)),
            map_overview: Rc::new(RefCell::new(None)),
            map_drag: None,
            map_search,
            map_query: String::new(),
            map_browse: false,
            map_page: 0,
            map_connections: false,
            map_loading: false,
            map_all: true,
            map_focus: None,
            project: None,
            proposal_selection: None,
            suspended_proposal: None,
            source_highlight: None,
            clip_previews: RefCell::new(BTreeMap::new()),
            related_seed: None,
            related_connection: "related".into(),
            cloud: Arc::new(prometheia_library::cloud::CloudSetup::default()),
            cloud_question: Value::Null,
            settings_agent: None,
            stats: None,
            stats_summary: StatsSummary::default(),
            stats_folder: None,
            settings_sync: Value::Null,
            sync_choices: BTreeMap::new(),
            restored_directory: None,
            doi_candidates: Vec::new(),
            citations: Value::Null,
            repository: None,
            pdf_index_status: Value::Null,
            indexing: false,
        };
        this.index();
        this.filter();
        this.apply_theme(cx);
        this.request_thumbnail(cx);
        this.request_recent_thumbnail(cx);
        this.refresh_linked_bibtex(None, cx);
        this.schedule_sync(cx);
        this.schedule_library_updates(cx);
        this
    }

    fn theme(&self) -> Theme {
        self.preferences.appearance.theme()
    }
    fn apply_theme(&self, cx: &mut Context<Self>) {
        let theme = self.theme();
        for input in [&self.search, &self.reader_find, &self.map_search] {
            input.update(cx, |field, cx| {
                field.foreground = theme.ink;
                field.background = theme.surface;
                field.muted = theme.muted;
                cx.notify();
            });
        }
    }
    fn paper(&self) -> Option<&Reference> {
        self.selected
            .and_then(|index| self.catalog.references.get(index))
    }
    fn selected_ids(&self) -> Vec<String> {
        if self.selection.is_empty() {
            self.paper().map(|p| vec![p.id.clone()]).unwrap_or_default()
        } else {
            self.selection.iter().cloned().collect()
        }
    }
    fn index(&mut self) {
        self.indexed_sort = None;
        self.searchable = self
            .catalog
            .references
            .iter()
            .map(|paper| {
                std::iter::once(paper.title.as_str())
                    .chain(paper.authors.iter().map(String::as_str))
                    .chain(paper.tags.iter().map(String::as_str))
                    .chain(paper.fields.values().map(String::as_str))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase()
            })
            .collect();
    }
    fn filter(&mut self) {
        let selected = self.paper().map(|p| p.id.clone());
        let term = self.query.to_lowercase();
        let words: Vec<_> = term.split_whitespace().collect();
        let inbox: BTreeSet<_> = self
            .research
            .inbox
            .iter()
            .map(|id| self.research.merged.get(id).unwrap_or(id))
            .collect();
        let folder_members: Option<BTreeSet<String>> = self.folder.as_ref().map(|id| {
            self.catalog
                .references
                .iter()
                .filter(|p| p.collections.contains(id))
                .map(|p| self.research.merged.get(&p.id).unwrap_or(&p.id).clone())
                .collect()
        });
        let papers = &self.catalog.references;
        if self.indexed_sort != Some(self.sort) {
            let titles: Vec<_> = papers
                .iter()
                .map(|paper| paper.title.to_lowercase())
                .collect();
            let dates: Vec<_> = papers.iter().map(year).collect();
            let files: Vec<_> = papers.iter().map(has_pdf).collect();
            self.sorted_references = (0..papers.len()).collect();
            self.sorted_references.sort_by(|&a, &b| {
                let title = || titles[a].cmp(&titles[b]);
                let primary = match self.sort {
                    Sort::TitleAscending => title(),
                    Sort::TitleDescending => title().reverse(),
                    Sort::YearDescending => dates[b].cmp(&dates[a]),
                    Sort::YearAscending => dates[a].cmp(&dates[b]),
                    Sort::FileDescending => files[b].cmp(&files[a]),
                    Sort::FileAscending => files[a].cmp(&files[b]),
                };
                primary.then_with(title)
            });
            self.indexed_sort = Some(self.sort);
        }
        self.visible = self
            .sorted_references
            .iter()
            .copied()
            .filter(|&index| {
                let p = &papers[index];
                !self.research.merged.contains_key(&p.id)
                    && folder_members
                        .as_ref()
                        .is_none_or(|members| members.contains(&p.id))
                    && self.group.as_ref().is_none_or(|ids| ids.contains(&p.id))
                    && (self.view != View::Inbox || inbox.contains(&p.id))
                    && match self.filter {
                        Filter::All => true,
                        Filter::Starred => p.starred,
                        Filter::Recent => self.preferences.recent.contains(&p.id),
                        Filter::Missing => {
                            p.attachments.iter().any(|a| a.missing_pdf_reason.is_some())
                        }
                    }
                    && words
                        .iter()
                        .all(|word| self.searchable[index].contains(word))
            })
            .collect();
        if self.filter == Filter::Recent {
            self.visible.sort_by_key(|i| {
                self.preferences
                    .recent
                    .iter()
                    .position(|id| id == &papers[*i].id)
                    .unwrap_or(usize::MAX)
            });
        }
        self.selected = selected
            .as_ref()
            .and_then(|id| self.visible.iter().find(|i| papers[**i].id == *id))
            .copied()
            .or_else(|| self.visible.first().copied());
        let valid: BTreeSet<_> = self.visible.iter().map(|i| &papers[*i].id).collect();
        self.selection.retain(|id| valid.contains(id));
        self.table_scroll.scroll_to_item(0, ScrollStrategy::Top);
    }
    fn reload(&mut self, cx: &mut Context<Self>) {
        let selected = self.paper().map(|p| p.id.clone());
        match (self.library.snapshot(), self.library.research()) {
            (Ok(catalog), Ok(research)) => {
                self.catalog = merge_catalog(catalog, &research.merged);
                self.research = research;
                self.selected =
                    selected.and_then(|id| self.catalog.references.iter().position(|p| p.id == id));
                self.index();
                self.filter();
                self.stats = None;
                if self.view == View::Statistics {
                    self.load_statistics(cx);
                }
                self.repository = None;
                self.clip_previews.borrow_mut().clear();
                self.request_thumbnail(cx);
                self.refresh_linked_bibtex(None, cx);
            }
            (Err(error), _) | (_, Err(error)) => self.status = error.to_string(),
        }
        cx.notify();
    }
    fn query_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_owned();
        if self.query == query {
            return;
        }
        self.query = query;
        self.selection.clear();
        self.anchor = None;
        self.filter();
        self.request_thumbnail(cx);
        self.search_pdf = false;
        self.refresh_pdf_hits(cx);
    }

    fn refresh_pdf_hits(&mut self, cx: &mut Context<Self>) {
        self.pdf_search_revision += 1;
        self.pdf_hits.clear();
        self.pdf_has_more = false;
        self.pdf_loading = false;
        if !self.query.trim().is_empty() {
            self.load_pdf_page(cx);
        }
        cx.notify();
    }

    fn load_pdf_page(&mut self, cx: &mut Context<Self>) {
        if self.pdf_loading || self.query.trim().is_empty() {
            return;
        }
        self.pdf_loading = true;
        let revision = self.pdf_search_revision;
        let offset = self.pdf_hits.len();
        let library = self.library.clone();
        let query = self.query.clone();
        let folder = self.folder.clone();
        let mode = self.pdf_match_mode;
        let work = cx.background_spawn(async move {
            library
                .search_pdf_page(&query, folder.as_deref(), mode, offset)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |entity, cx| {
            let result = work.await;
            let _ = entity.update(cx, |this, cx| {
                if revision != this.pdf_search_revision {
                    return;
                }
                this.pdf_loading = false;
                match result {
                    Ok(page) => {
                        this.pdf_hits.extend(page.hits);
                        this.pdf_has_more = page.has_more;
                        this.search_pdf = this.search_pdf
                            || (this.visible.is_empty() && !this.pdf_hits.is_empty());
                    }
                    Err(error) => this.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn request_thumbnail(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.paper().map(|paper| paper.id.clone()) {
            if !self.repository.as_ref().is_some_and(|(key, _)| key == &id) {
                self.repository = Some((id.clone(), None));
                let library = self.library.clone();
                let key = id.clone();
                let task = cx.background_spawn(async move {
                    library.reference_github_repository(&key).ok().flatten()
                });
                cx.spawn(async move |entity, cx| {
                    let result = task.await;
                    let _ = entity.update(cx, |this, cx| {
                        if this.repository.as_ref().is_some_and(|(key, _)| key == &id) {
                            this.repository = Some((id, result));
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        } else {
            self.repository = None;
        }

        let Some((id, path)) = self
            .paper()
            .and_then(|p| p.attachments.iter().find(|a| a.available))
            .and_then(|f| {
                self.library
                    .pdf_source(&f.id)
                    .ok()
                    .map(|(_, p)| (f.id.clone(), p))
            })
        else {
            self.thumbnail = None;
            self.thumbnail_pending = None;
            return;
        };
        if self.thumbnail.as_ref().is_some_and(|(key, _)| key == &id)
            || self.thumbnail_pending.as_ref() == Some(&id)
        {
            return;
        }
        self.thumbnail_pending = Some(id.clone());
        self.thumbnail = None;
        let renderer = self.preferences.renderer;
        let work = cx.background_spawn(async move { render_thumbnail(&path, 1, renderer) });
        cx.spawn(async move |weak, cx| {
            let result = work.await;
            let _ = weak.update(cx, |this, cx| {
                if this.thumbnail_pending.as_ref() == Some(&id)
                    && this.preferences.renderer == renderer
                {
                    this.thumbnail_pending = None;
                    if let Ok(image) = result {
                        this.thumbnail = Some((id, image));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn request_recent_thumbnail(&mut self, cx: &mut Context<Self>) {
        let Some((id, path)) = self
            .preferences
            .recent
            .first()
            .and_then(|id| self.catalog.references.iter().find(|p| &p.id == id))
            .and_then(|p| p.attachments.iter().find(|a| a.available))
            .and_then(|f| {
                self.library
                    .pdf_source(&f.id)
                    .ok()
                    .map(|(_, path)| (f.id.clone(), path))
            })
        else {
            return;
        };
        let page = self.preferences.positions.get(&id).copied().unwrap_or(1);
        let key = (id.clone(), page);
        if self
            .recent_thumbnail
            .as_ref()
            .is_some_and(|(id, p, _)| id == &key.0 && p == &key.1)
            || self.recent_thumbnail_pending.as_ref() == Some(&key)
        {
            return;
        }
        self.recent_thumbnail_pending = Some(key.clone());
        let renderer = self.preferences.renderer;
        let task = cx.background_spawn(async move { render_thumbnail(&path, page, renderer) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.recent_thumbnail_pending.as_ref() == Some(&key)
                    && this.preferences.renderer == renderer
                {
                    this.recent_thumbnail_pending = None;
                    if let Ok(image) = result {
                        this.recent_thumbnail = Some((key.0, key.1, image));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn select(&mut self, index: usize, shift: bool, command: bool, cx: &mut Context<Self>) {
        let position = self.visible.iter().position(|i| *i == index).unwrap_or(0);
        if shift {
            let anchor = self
                .anchor
                .or_else(|| {
                    self.selected
                        .and_then(|i| self.visible.iter().position(|x| *x == i))
                })
                .unwrap_or(position);
            if !command {
                self.selection.clear();
            }
            for i in &self.visible[anchor.min(position)..=anchor.max(position)] {
                self.selection
                    .insert(self.catalog.references[*i].id.clone());
            }
            self.anchor = Some(anchor);
        } else if command {
            if self.selection.is_empty() {
                if let Some(p) = self.paper() {
                    self.selection.insert(p.id.clone());
                }
            }
            let id = self.catalog.references[index].id.clone();
            if !self.selection.remove(&id) {
                self.selection.insert(id);
            }
            self.anchor = Some(position);
        } else {
            self.selection.clear();
            self.anchor = Some(position);
        }
        self.selected = Some(index);
        self.request_thumbnail(cx);
        cx.notify();
    }
    fn go(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.menu = None;
        self.dialog = None;
        if matches!(view, View::Library | View::Inbox) {
            self.folder = None;
            self.group = None;
            self.group_label = None;
            self.filter = Filter::All;
            self.search_pdf = false;
            self.selection.clear();
            self.filter();
            self.request_thumbnail(cx);
            self.request_recent_thumbnail(cx);
        }
        if view == View::Map {
            self.folder = None;
            self.map.kind = if self.map.kind == "Related" {
                "Papers".into()
            } else {
                self.map.kind.clone()
            };
            self.load_map(cx);
        }
        if view == View::Statistics {
            self.load_statistics(cx);
        }
        if view == View::Settings {
            self.refresh_settings(cx);
        }
        cx.notify();
    }
    fn open_folder(&mut self, id: String, cx: &mut Context<Self>) {
        self.view = View::Library;
        self.folder = Some(id.clone());
        self.expanded.insert(id);
        self.group = None;
        self.group_label = None;
        self.filter = Filter::All;
        self.selection.clear();
        self.filter();
        self.request_thumbnail(cx);
        cx.notify();
    }
    fn launch_task<F>(&mut self, label: &str, cx: &mut Context<Self>, work: F)
    where
        F: FnOnce(Library) -> Result<String, String> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = label.to_owned();
        cx.notify();
        let library = self.library.clone();
        let task = cx.background_spawn(async move { work(library) });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(message) => {
                        this.status = message;
                        this.dialog = None;
                        this.reload(cx);
                        if this.view == View::Settings {
                            this.refresh_settings(cx);
                        }
                    }
                    Err(message) => {
                        this.status = message.clone();
                        if let Some(form) = this.dialog.as_mut() {
                            form.message = message;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn undoable<F>(&mut self, label: &str, cx: &mut Context<Self>, work: F)
    where
        F: FnOnce(Library) -> Result<(String, UndoAction), String> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = label.into();
        cx.notify();
        let library = self.library.clone();
        let task = cx.background_spawn(async move { work(library) });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((message, undo)) => {
                        this.status = message;
                        this.undo = Some(undo);
                        this.dialog = None;
                        this.reload(cx);
                    }
                    Err(error) => this.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn undo_last(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(undo) = self.undo.clone() else {
            return;
        };
        self.undo = None;
        self.launch_task("Undoing change…", cx, move |library| {
            match undo {
                UndoAction::FolderMove(receipt) => library.undo_folder_move(
                    serde_json::from_value(receipt).map_err(|error| error.to_string())?,
                ),
                UndoAction::Highlight(id) => library.restore_highlight(&id),
                UndoAction::Note(id) => library.restore_reader_note(&id),
            }
            .map_err(|error| error.to_string())?;
            Ok("Change undone.".into())
        });
    }

    fn make_form(
        &mut self,
        kind: FormKind,
        title: &str,
        fields: Vec<(&str, String)>,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = self.theme();
        let fields = fields
            .into_iter()
            .map(|(label, value)| {
                (
                    label.to_owned(),
                    cx.new(|cx| {
                        let mut field = TextInput::new(cx, label, &value);
                        field.background = theme.surface;
                        field.foreground = theme.ink;
                        field.muted = theme.muted;
                        field.masked = matches!(label, "Password" | "Client secret");
                        field.multiline = matches!(
                            label,
                            "Note"
                                | "Abstract"
                                | "Comment"
                                | "Finding"
                                | "Limitation"
                                | "Method"
                                | "Sample"
                                | "Clip"
                        );
                        field
                    }),
                )
            })
            .collect::<Vec<_>>();
        if let Some((_, first)) = fields.first() {
            first.read(cx).focus_handle(cx).focus(window, cx);
        }
        self.menu = None;
        self.doi_candidates.clear();
        self.dialog = Some(Form {
            kind,
            title: title.to_owned(),
            fields,
            message,
            choice: None,
            checked: false,
        });
        cx.notify();
    }
    fn close_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.dialog.as_ref().map(|form| &form.kind),
            Some(FormKind::CloudQuestion | FormKind::Cloud)
        ) {
            let cloud = self.cloud.clone();
            cx.background_spawn(async move {
                let _ = cloud.cancel();
            })
            .detach();
        } else if self.busy {
            return;
        }
        self.dialog = None;
        self.menu = None;
        self.focus.focus(window, cx);
        cx.notify();
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub fn watch_activation(
        &mut self,
        activation: crate::activation::Activation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let mut pending = std::collections::VecDeque::new();
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                while let Some(argument) = activation.receive() {
                    pending.push_back(argument);
                }
                if !pending.is_empty()
                    && this
                        .update_in(cx, |this, window, cx| {
                            window.activate_window();
                            if !this.busy && this.dialog.is_none() {
                                if let Some(intent) = pending
                                    .pop_front()
                                    .and_then(|argument| crate::research::startup_intent(&argument))
                                {
                                    this.apply_intent(intent, window, cx);
                                }
                            }
                        })
                        .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
    pub fn apply_intent(&mut self, intent: Value, window: &mut Window, cx: &mut Context<Self>) {
        let intent = crate::research::for_active_library(intent, &self.directory);
        let source = &intent["source"];
        match intent["type"].as_str() {
            Some("wrong-library") => {
                self.status = "This link belongs to a different library.".into();
                cx.notify();
            }
            Some("open") => {
                if let Some(attachment) = source["attachment"].as_str() {
                    let page = source["page"]
                        .as_str()
                        .and_then(|value| value.parse().ok())
                        .unwrap_or(1);
                    let rects = source["rects"]
                        .as_str()
                        .and_then(|value| serde_json::from_str::<Vec<[f64; 4]>>(value).ok())
                        .unwrap_or_default()
                        .into_iter()
                        .take(16)
                        .filter(|rect| rect.iter().all(|coordinate| coordinate.is_finite()))
                        .collect::<Vec<_>>();
                    self.open_pdf(Some(attachment.into()), Some(page), cx);
                    if !rects.is_empty() {
                        self.source_highlight = Some((attachment.into(), page, rects));
                    }
                }
            }
            Some("capture") => {
                let value = |key: &str| source[key].as_str().unwrap_or("").to_owned();
                let authors = source["authors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("; ");
                self.make_form(
                    FormKind::Capture,
                    "Review browser capture",
                    vec![
                        ("Title", value("title")),
                        ("Authors", authors),
                        ("Year", value("date")),
                        ("DOI", value("doi")),
                        ("Journal", value("journal")),
                        ("Abstract", value("abstractNote")),
                        ("Volume", value("volume")),
                        ("Issue", value("issue")),
                        ("Pages", value("pages")),
                        ("URL", value("url")),
                        ("PDF URL", value("pdfUrl")),
                    ],
                    "Review the reference and linked PDF before saving.".into(),
                    window,
                    cx,
                );
                if let Some(form) = self.dialog.as_mut() {
                    form.checked = !value("pdfUrl").is_empty();
                }
            }
            _ => {}
        }
    }

    fn reference_form(&mut self, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let paper = if edit { self.paper() } else { None };
        if edit && paper.is_none() {
            return;
        }
        let kind = paper
            .map(|paper| FormKind::Edit(paper.id.clone()))
            .unwrap_or(FormKind::Add);
        let mut fields = vec![
            (
                "Title",
                paper.map(|paper| paper.title.clone()).unwrap_or_default(),
            ),
            (
                "Authors",
                paper
                    .map(|paper| paper.authors.join("; "))
                    .unwrap_or_default(),
            ),
            (
                "Type",
                paper
                    .map(|paper| paper.kind.clone())
                    .unwrap_or_else(|| "journalArticle".into()),
            ),
        ];
        for (key, label) in REFERENCE_FIELDS {
            fields.push((
                label,
                paper
                    .and_then(|paper| paper.fields.get(key))
                    .cloned()
                    .unwrap_or_default(),
            ));
        }
        fields.push((
            "Tags",
            paper.map(|paper| paper.tags.join("; ")).unwrap_or_default(),
        ));
        self.make_form(
            kind,
            if edit {
                "Edit reference"
            } else {
                "Add reference"
            },
            fields,
            String::new(),
            window,
            cx,
        );
    }
    fn search_form_title(&mut self, cx: &mut Context<Self>) {
        let title = self
            .form_values(cx)
            .get("Title")
            .cloned()
            .unwrap_or_default();
        let query = title.clone();
        let task = cx.background_spawn(async move {
            crate::doi::search_title(&query)
                .and_then(|rows| serde_json::to_value(rows).map_err(|error| error.to_string()))
        });
        self.doi_candidates.clear();
        self.status = "Searching Crossref…".into();
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                if this.form_values(cx).get("Title") != Some(&title) {
                    return;
                }
                match result {
                    Ok(rows) => {
                        this.doi_candidates = rows.as_array().cloned().unwrap_or_default();
                        this.status = if this.doi_candidates.is_empty() {
                            "No matching publications."
                        } else {
                            "Choose a matching publication."
                        }
                        .into();
                    }
                    Err(error) => this.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn lookup_form_doi(&mut self, cx: &mut Context<Self>) {
        let doi = self.form_values(cx).get("DOI").cloned().unwrap_or_default();
        let library = self.library.clone();
        let task = cx.background_spawn(async move {
            crate::doi::lookup(&library, &doi)
                .and_then(|result| serde_json::to_value(result).map_err(|error| error.to_string()))
        });
        self.status = "Looking up DOI…".into();
        cx.notify();
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                match result {
                    Ok(metadata) => {
                        if let Some(form) = this.dialog.as_mut().filter(|form| {
                            matches!(
                                form.kind,
                                FormKind::Add | FormKind::Edit(_) | FormKind::Capture
                            )
                        }) {
                            for (label, input) in &form.fields {
                                let field = match label.as_str() {
                                    "Title" => "title",
                                    "Authors" => "authors",
                                    "Year" => "date",
                                    "Journal" => "journal",
                                    "DOI" => "doi",
                                    "Abstract" => "abstractNote",
                                    "URL" => "url",
                                    "Volume" => "volume",
                                    "Issue" => "issue",
                                    "Pages" => "pages",
                                    "Publisher" => "publisher",
                                    _ => continue,
                                };
                                if input.read(cx).value().trim().is_empty() {
                                    if let Some(value) = metadata["fields"][field].as_str() {
                                        input.update(cx, |input, cx| input.set_value(value, cx));
                                    }
                                }
                            }
                        }
                        this.status = "DOI metadata loaded.".into();
                    }
                    Err(error) => this.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn form_values(&self, cx: &App) -> BTreeMap<String, String> {
        self.dialog
            .as_ref()
            .map(|form| {
                form.fields
                    .iter()
                    .map(|(key, input)| (key.clone(), input.read(cx).value().to_owned()))
                    .collect()
            })
            .unwrap_or_default()
    }
    fn submit_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(form) = self.dialog.as_ref() else {
            return;
        };
        let kind = form.kind.clone();
        let choice = form.choice.clone();
        let fields = self.form_values(cx);
        let get = |key: &str| fields.get(key).cloned().unwrap_or_default();
        match kind {
            FormKind::Capture => {
                let source = prometheia_library::Capture {
                    title: get("Title"),
                    authors: get("Authors")
                        .split(';')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                        .collect(),
                    date: get("Year"),
                    doi: get("DOI"),
                    journal: get("Journal"),
                    abstract_note: get("Abstract"),
                    volume: get("Volume"),
                    issue: get("Issue"),
                    pages: get("Pages"),
                    url: get("URL"),
                    collection: self.folder.clone(),
                    pdf: None,
                };
                let download = form
                    .checked
                    .then(|| get("PDF URL"))
                    .filter(|url| !url.trim().is_empty());
                let metrics = self.preferences.capture_metrics;
                self.launch_task("Saving browser capture…", cx, move |library| {
                    let doi = source.doi.clone();
                    execute(
                        library.clone(),
                        ResearchAction::Capture { source, download },
                    )
                    .map_err(|error| error.to_string())?;
                    if metrics && !doi.trim().is_empty() {
                        let _ = crate::doi::metrics(&library, &doi, true);
                    }
                    Ok("Paper saved.".into())
                });
            }
            FormKind::Add | FormKind::Edit(_) => {
                let title = get("Title");
                let authors = get("Authors");
                let mut values = BTreeMap::new();
                for (key, label) in REFERENCE_FIELDS {
                    values.insert(key.to_owned(), get(label));
                }
                let collection = self.folder.clone();
                let reference_type = get("Type");
                let tags = get("Tags");
                self.launch_task("Saving reference…", cx, move |library| {
                    if let FormKind::Edit(id) = kind {
                        library.edit_reference(
                            &id,
                            ReferenceEdit {
                                title: Some(title),
                                authors: Some(authors),
                                kind: Some(reference_type),
                                tags: Some(tags),
                                fields: values,
                                ..Default::default()
                            },
                        )
                    } else {
                        library
                            .save_reference(ReferenceDraft {
                                title,
                                kind: reference_type,
                                authors,
                                fields: values,
                                tags,
                                creators: vec![],
                                collection,
                            })
                            .map(|_| ())
                    }
                    .map_err(|e| e.to_string())?;
                    Ok("Reference saved.".into())
                });
            }
            FormKind::NewFolder(parent) => {
                let name = get("Name");
                self.launch_task("Creating folder…", cx, move |l| {
                    l.create_collection(&name, parent.as_deref())
                        .map_err(|e| e.to_string())?;
                    Ok("Folder created.".into())
                });
            }
            FormKind::RenameFolder(id) => {
                let name = get("Name");
                self.launch_task("Renaming folder…", cx, move |l| {
                    l.rename_collection(&id, &name).map_err(|e| e.to_string())?;
                    Ok("Folder renamed.".into())
                });
            }
            FormKind::MoveFolder(id) => {
                self.launch_task("Moving folder…", cx, move |l| {
                    l.move_collection(&id, choice.as_deref().filter(|s| !s.is_empty()))
                        .map_err(|e| e.to_string())?;
                    Ok("Folder moved.".into())
                });
            }
            FormKind::File(ids, from) => {
                let Some(to) = choice else {
                    return;
                };
                if let Some(from) = from {
                    self.undoable("Moving papers…", cx, move |library| {
                        let receipt = library
                            .move_references_with_undo(&ids, &from, &to)
                            .map_err(|error| error.to_string())?;
                        let message = format!("{} papers moved.", receipt.changed);
                        Ok((
                            message,
                            UndoAction::FolderMove(
                                serde_json::to_value(receipt).map_err(|error| error.to_string())?,
                            ),
                        ))
                    });
                } else {
                    self.launch_task("Filing papers…", cx, move |library| {
                        library
                            .file_references(&ids, &to)
                            .map_err(|error| error.to_string())?;
                        Ok("Papers filed.".into())
                    });
                }
            }
            FormKind::DeleteFolder(id) => {
                self.folder = None;
                self.launch_task("Deleting folder…", cx, move |l| {
                    l.delete_collection(&id).map_err(|e| e.to_string())?;
                    Ok("Folder removed. Papers remain in your library.".into())
                });
            }
            FormKind::DeletePapers(ids) => {
                self.launch_task("Deleting papers…", cx, move |l| {
                    let n = l.delete_references(&ids).map_err(|e| e.to_string())?;
                    Ok(format!("{n} papers deleted."))
                });
            }
            FormKind::RemovePapers(ids, folder) => {
                self.launch_task("Removing papers…", cx, move |l| {
                    let n = l
                        .remove_references_from_collection(&ids, &folder)
                        .map_err(|e| e.to_string())?;
                    Ok(format!("{n} papers removed from folder."))
                });
            }
            FormKind::Note(paper, attachment, existing, placement) => {
                let title = get("Title");
                let body = get("Note");
                self.launch_task("Saving note…", cx, move |l| {
                    if let Some(id) = existing {
                        l.change_reader_note(&id, &title, &body)
                            .map_err(|e| e.to_string())?;
                    } else {
                        let placement = placement.and_then(|(page, rects)| {
                            serde_json::from_value(json!({"pageIndex":page-1,"rects":rects})).ok()
                        });
                        l.create_reader_note_at(
                            &paper,
                            attachment.as_deref(),
                            &title,
                            &body,
                            placement,
                        )
                        .map_err(|e| e.to_string())?;
                    }
                    Ok("Note saved.".into())
                });
            }
            FormKind::Highlight(id) => {
                let content = prometheia_library::HighlightText {
                    text: get("Text"),
                    comment: get("Comment"),
                    color: get("Color"),
                };
                self.launch_task("Saving highlight…", cx, move |library| {
                    library
                        .change_highlight(&id, content)
                        .map_err(|error| error.to_string())?;
                    Ok("Highlight updated.".into())
                });
            }
            FormKind::DeleteHighlight(id) => {
                self.undoable("Removing highlight…", cx, move |library| {
                    library
                        .remove_highlight(&id)
                        .map_err(|error| error.to_string())?;
                    Ok(("Highlight removed.".into(), UndoAction::Highlight(id)))
                })
            }
            FormKind::DeleteNote(id) => self.undoable("Removing note…", cx, move |library| {
                library
                    .remove_reader_note(&id)
                    .map_err(|error| error.to_string())?;
                Ok(("Note removed.".into(), UndoAction::Note(id)))
            }),
            FormKind::ProjectFolder(project) => {
                let Some(folder) = choice else {
                    self.status = "Choose a folder or No folder.".into();
                    cx.notify();
                    return;
                };
                self.launch_task("Linking project folder…", cx, move |library| {
                    library
                        .set_project_folder(
                            project,
                            (!folder.is_empty()).then_some(folder.as_str()),
                        )
                        .map_err(|error| error.to_string())?;
                    Ok("Project folder updated.".into())
                });
            }
            FormKind::ProjectClip(attachment, page, rects, image) => {
                let Some(project) = choice.and_then(|id| id.parse::<i64>().ok()) else {
                    self.status = "Choose a project.".into();
                    cx.notify();
                    return;
                };
                let clip = prometheia_library::Clip {
                    source: prometheia_library::Source {
                        attachment,
                        page: page as u32,
                    },
                    rects,
                    text: get("Clip"),
                    image,
                };
                self.launch_task("Saving project clip…", cx, move |library| {
                    library
                        .add_clip(project, clip)
                        .map_err(|error| error.to_string())?;
                    Ok("Clip saved to project.".into())
                });
            }
            FormKind::ProjectEvidence(attachment, page, editing) => {
                let Some((project, id)) =
                    editing
                        .map(|(project, id)| (project, Some(id)))
                        .or_else(|| {
                            choice
                                .and_then(|id| id.parse::<i64>().ok())
                                .map(|project| (project, None))
                        })
                else {
                    self.status = "Choose a project.".into();
                    cx.notify();
                    return;
                };
                let row = prometheia_library::Evidence {
                    source: prometheia_library::Source {
                        attachment,
                        page: page as u32,
                    },
                    method: get("Method"),
                    sample: get("Sample"),
                    finding: get("Finding"),
                    limitation: get("Limitation"),
                };
                self.launch_task("Saving evidence…", cx, move |library| {
                    library
                        .write_evidence(project, id, row)
                        .map_err(|error| error.to_string())?;
                    Ok("Evidence saved.".into())
                });
            }
            FormKind::DeleteProjectItem(project, id, clip) => {
                self.launch_task("Removing project item…", cx, move |library| {
                    (if clip {
                        library.remove_clip(project, id)
                    } else {
                        library.remove_evidence(project, id)
                    })
                    .map_err(|error| error.to_string())?;
                    Ok("Project item removed.".into())
                })
            }
            FormKind::Project(id) => {
                let name = get("Name");
                self.launch_task("Saving project…", cx, move |l| {
                    if let Some(id) = id {
                        l.rename_project(id, &name).map_err(|e| e.to_string())?;
                    } else {
                        l.create_project(&name).map_err(|e| e.to_string())?;
                    }
                    Ok("Project saved.".into())
                });
            }
            FormKind::DeleteProject(id) => {
                self.project = None;
                self.launch_task("Deleting project…", cx, move |l| {
                    l.delete_project(id).map_err(|e| e.to_string())?;
                    Ok("Project deleted.".into())
                });
            }
            FormKind::StatsScope => {
                self.stats_folder = choice.filter(|id| !id.is_empty());
                self.close_form(window, cx);
                self.load_statistics(cx);
            }
            FormKind::SavedSearch => {
                let name = get("Name");
                let query = self.query.clone();
                let pdf = self.search_pdf;
                let folder = self.folder.clone();
                let mode = self.pdf_match_mode;
                self.launch_task("Saving search…", cx, move |l| {
                    l.save_search_with_mode(&name, &query, pdf, folder.as_deref(), mode)
                        .map_err(|e| e.to_string())?;
                    Ok("Search saved.".into())
                });
            }
            FormKind::Import(draft) => {
                let previous_root = get("Previous linked folder");
                self.launch_task("Importing Zotero library…", cx, move |l| {
                    let mut options = draft.options();
                    if !previous_root.trim().is_empty() {
                        options.previous_linked_base = Some(previous_root.trim());
                    }
                    let report = l
                        .import_zotero_with_options(&draft.source, &options)
                        .map_err(|e| e.to_string())?;
                    Ok(format!(
                        "Imported {} references and {} PDFs. {} PDFs missing.",
                        report.references,
                        report.pdfs,
                        report.missing_pdfs.len()
                    ))
                });
            }
            FormKind::Bibliography(references, folder) => {
                self.launch_task("Importing bibliography…", cx, move |library| {
                    let report = library
                        .import_bibliography(&references, folder.as_deref(), false)
                        .map_err(|error| error.to_string())?;
                    Ok(format!(
                        "{} added · {} existing · {} conflicts",
                        report.added, report.existing, report.conflicts
                    ))
                });
            }
            FormKind::JumpPage => match get("Page").parse::<usize>() {
                Ok(page)
                    if page > 0
                        && self
                            .active_tab
                            .and_then(|index| self.reader_tabs.get(index))
                            .is_some_and(|tab| page <= tab.count) =>
                {
                    self.close_form(window, cx);
                    self.jump_page(page, cx);
                }
                _ => {
                    if let Some(dialog) = self.dialog.as_mut() {
                        dialog.message = "Enter a valid page number.".into();
                    }
                    cx.notify();
                }
            },
            FormKind::DuplicateReview(plan) => {
                if plan.groups.is_empty() {
                    self.close_form(window, cx);
                    return;
                }
                self.launch_task("Combining duplicate records…", cx, move |library| {
                    let current = crate::logic::duplicates(&library)?;
                    if current != *plan {
                        return Err("The library changed. Refresh the duplicate preview.".into());
                    }
                    let pairs: Vec<_> = current
                        .groups
                        .into_iter()
                        .flat_map(|group| {
                            group
                                .copies
                                .into_iter()
                                .map(move |copy| (group.keeper.clone(), copy))
                        })
                        .collect();
                    library
                        .merge_refs_batch(&pairs)
                        .map_err(|error| error.to_string())?;
                    Ok(format!("Combined {} duplicate records.", pairs.len()))
                });
            }
            FormKind::MergePair(left, right) => {
                let Some(keeper) = choice else {
                    self.status = "Choose the record to keep.".into();
                    cx.notify();
                    return;
                };
                let alias = if keeper == left { right } else { left };
                self.launch_task("Combining references…", cx, move |library| {
                    library
                        .merge_refs(&keeper, &alias)
                        .map_err(|error| error.to_string())?;
                    Ok("References combined.".into())
                });
            }
            FormKind::SyncConflicts => {
                let conflicts = self.settings_sync["issue"]["fields"]
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or_default();
                if self.sync_choices.len() != conflicts {
                    self.status = "Choose a version for every conflict.".into();
                    cx.notify();
                    return;
                }
                self.begin_sync(self.sync_choices.clone(), true, cx);
            }
            FormKind::DisconnectSync => {
                self.launch_task("Disconnecting storage…", cx, move |library| {
                    library
                        .configure_sync(None, false)
                        .map_err(|error| error.to_string())?;
                    Ok("Storage disconnected.".into())
                });
            }
            FormKind::BackupReview(path, _) => self.restore_backup_new(path, cx),
            FormKind::AgentAccess => self.save_agent(cx),
            FormKind::Cloud => self.start_cloud(fields, cx),
            FormKind::CloudQuestion => self.answer_cloud(get("Answer"), cx),
            FormKind::Proposal(id) => {
                let Some(selection) = self.proposal_selection.as_ref() else {
                    return;
                };
                let selected = selection
                    .evidence
                    .iter()
                    .filter_map(|index| {
                        let fields = selection.fields.get(*index)?;
                        Some(prometheia_library::ReviewedEvidence {
                            index: *index,
                            method: fields[0].read(cx).value().into(),
                            sample: fields[1].read(cx).value().into(),
                            finding: fields[2].read(cx).value().into(),
                            limitation: fields[3].read(cx).value().into(),
                        })
                    })
                    .collect();
                let review = prometheia_library::ProposalReview {
                    name: get("Name"),
                    paper_ids: selection.papers.iter().cloned().collect(),
                    searches: selection.searches.iter().copied().collect(),
                    evidence: selected,
                    rename_to: selection.rename.then(|| get("Rename to")),
                    move_papers: selection.move_papers,
                    remove_paper_ids: selection.removals.iter().cloned().collect(),
                };
                self.launch_task("Applying reviewed proposal…", cx, move |library| {
                    library
                        .apply_project_proposal(&id, review)
                        .map_err(|error| error.to_string())?;
                    Ok("Proposal applied.".into())
                });
            }
            FormKind::CitationKey(id) => {
                let key = get("Citation key");
                self.close_form(window, cx);
                self.linked_task(
                    move |state, library| {
                        state.rename_key(library, &id, &key)?;
                        Ok("Citation key updated.".into())
                    },
                    cx,
                );
            }
            FormKind::Citation(_) | FormKind::CitingWorks | FormKind::Backup | FormKind::Help => {
                self.close_form(window, cx)
            }
        }
    }

    fn choose_files(&mut self, mode: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: mode != "sync" && mode != "backup",
            directories: mode == "sync" || mode == "backup",
            multiple: mode == "pdfs",
            prompt: Some(
                match mode {
                    "import" => "Choose Zotero, BibTeX or RIS",
                    "pdfs" => "Add PDF files",
                    "sync" => "Choose sync folder",
                    "backup" => "Choose backup destination",
                    _ => "Choose PDF file",
                }
                .into(),
            ),
        };
        let chooser = cx.prompt_for_paths(options);
        let selected = self.paper().map(|p| p.id.clone());
        let folder = self.folder.clone();
        let _ = window;
        cx.spawn(async move |entity, cx| {
            let selected_paths = chooser.await;
            let _ = entity.update(cx, |this, cx| match selected_paths {
                Ok(Ok(Some(paths))) if !paths.is_empty() => {
                    let path = paths[0].clone();
                    match mode {
                        "import" => {
                            if path
                                .extension()
                                .and_then(|ext| ext.to_str())
                                .is_some_and(|ext| {
                                    matches!(
                                        ext.to_ascii_lowercase().as_str(),
                                        "bib" | "bibtex" | "ris"
                                    )
                                })
                            {
                                this.preview_bibliography(path, folder, cx);
                                return;
                            }
                            this.preview_zotero(path, None, None, BTreeMap::new(), cx);
                        }
                        "pdfs" => this.launch_task("Importing PDFs…", cx, move |l| {
                            let report = l
                                .add_local_pdfs(&paths, folder.as_deref())
                                .map_err(|e| e.to_string())?;
                            Ok(format!(
                                "{} PDFs added · {} already present",
                                report.added, report.existing
                            ))
                        }),
                        "attach" => {
                            if let Some(id) = selected {
                                this.launch_task("Attaching PDF…", cx, move |l| {
                                    l.attach_pdf(&id, &path).map_err(|e| e.to_string())?;
                                    Ok("PDF attached.".into())
                                });
                            }
                        }
                        "sync" => this.launch_task("Saving sync destination…", cx, move |l| {
                            l.configure_sync(
                                Some(SyncTarget::Folder {
                                    path: path.to_string_lossy().to_string(),
                                }),
                                false,
                            )
                            .map_err(|e| e.to_string())?;
                            Ok("Sync folder connected.".into())
                        }),
                        "backup" => this.launch_task("Creating backup…", cx, move |l| {
                            let report = l.create_backup(&path).map_err(|e| e.to_string())?;
                            Ok(format!("Backup saved to {}", report.directory.display()))
                        }),
                        _ => {}
                    }
                }
                Ok(Ok(None)) => {}
                _ => {
                    this.status = "File selection was unavailable.".into();
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn preview_zotero(
        &mut self,
        source: PathBuf,
        linked_base: Option<PathBuf>,
        previous_linked_base: Option<String>,
        locations: BTreeMap<String, PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.clone();
        self.status = "Inspecting Zotero library…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let options = prometheia_library::ZoteroImportOptions {
                linked_base: linked_base.as_deref(),
                previous_linked_base: previous_linked_base.as_deref(),
                locations: Some(&locations),
            };
            let report = library
                .preview_zotero_with_options(&source, &options)
                .map_err(|error| error.to_string())?;
            Ok::<_, String>(ZoteroDraft {
                source,
                linked_base,
                previous_linked_base,
                locations,
                report,
            })
        });
        cx.spawn(async move|entity,cx|{
            let result=task.await;
            let _=entity.update(cx,|this,cx|{
                match result {
                    Ok(draft)=>{
                        this.status.clear();
                        let report=&draft.report;
                        let message=format!("{} references · {} folders · {} PDFs · {} PDFs missing · {} existing references · {} PDFs restored",report.references,report.collections,report.pdfs,report.missing_pdfs.len(),report.existing_references,report.restored_pdfs);
                        let previous=draft.previous_linked_base.clone().unwrap_or_default();
                        let theme=this.theme();
                        let field=cx.new(|cx|{let mut field=TextInput::new(cx,"Previous linked folder",&previous);field.background=theme.surface;field.foreground=theme.ink;field.muted=theme.muted;field});
                        this.dialog=Some(Form{kind:FormKind::Import(Arc::new(draft)),title:"Import from Zotero".into(),fields:vec![("Previous linked folder".into(),field)],message,choice:None,checked:false});
                    }
                    Err(error)=>this.status=error,
                }
                cx.notify();
            });
        }).detach();
    }

    fn repair_zotero(&mut self, missing: Option<String>, cx: &mut Context<Self>) {
        let Some(form) = self.dialog.as_ref() else {
            return;
        };
        let FormKind::Import(draft) = &form.kind else {
            return;
        };
        let draft = draft.clone();
        let previous = self
            .form_values(cx)
            .get("Previous linked folder")
            .filter(|value| !value.trim().is_empty())
            .cloned();
        let chooser = cx.prompt_for_paths(PathPromptOptions {
            files: missing.is_some(),
            directories: missing.is_none(),
            multiple: false,
            prompt: Some(
                if missing.is_some() {
                    "Locate missing PDF"
                } else {
                    "Choose linked attachment folder"
                }
                .into(),
            ),
        });
        cx.spawn(async move |entity, cx| {
            let Ok(Ok(Some(paths))) = chooser.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = entity.update(cx, |this, cx| {
                let mut locations = draft.locations.clone();
                let mut linked_base = draft.linked_base.clone();
                if let Some(id) = missing {
                    locations.insert(id, path);
                } else {
                    linked_base = Some(path);
                }
                this.preview_zotero(draft.source.clone(), linked_base, previous, locations, cx);
            });
        })
        .detach();
    }

    fn migration_preview(&self, draft: &ZoteroDraft, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(text(
                draft
                    .linked_base
                    .as_ref()
                    .map(|path| format!("Linked attachments: {}", path.display()))
                    .unwrap_or_else(|| {
                        "Choose the folder containing linked Zotero PDFs if any are missing.".into()
                    }),
                12.,
                t.muted,
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        button(
                            "zotero-linked-base",
                            "Choose linked folder",
                            Some("folder"),
                            t,
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.repair_zotero(None, cx))),
                    )
                    .child(
                        button(
                            "zotero-refresh-preview",
                            "Refresh preview",
                            Some("rotate"),
                            t,
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(Form {
                                kind: FormKind::Import(draft),
                                ..
                            }) = this.dialog.as_ref()
                            {
                                let draft = draft.clone();
                                let previous = this
                                    .form_values(cx)
                                    .get("Previous linked folder")
                                    .filter(|value| !value.trim().is_empty())
                                    .cloned();
                                this.preview_zotero(
                                    draft.source.clone(),
                                    draft.linked_base.clone(),
                                    previous,
                                    draft.locations.clone(),
                                    cx,
                                );
                            }
                        })),
                    ),
            )
            .children(
                draft
                    .report
                    .missing_pdfs
                    .iter()
                    .enumerate()
                    .map(|(index, missing)| {
                        let id = missing.id.clone();
                        div()
                            .border_b_1()
                            .border_color(rgb(t.line))
                            .py_2()
                            .child(heading(missing.title.clone(), 13., t))
                            .child(text(
                                format!("{} · {}", missing.filename, missing.reason),
                                12.,
                                t.muted,
                            ))
                            .child(
                                quiet_button(
                                    ("missing-zotero", index),
                                    "Locate PDF",
                                    Some("folder"),
                                    t,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| this.repair_zotero(Some(id.clone()), cx),
                                )),
                            )
                    }),
            )
    }

    fn preview_bibliography(
        &mut self,
        path: PathBuf,
        folder: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.clone();
        let destination = folder.clone();
        self.status = "Inspecting bibliography…".into();
        cx.notify();
        let task = cx.background_spawn(async move {
            let (references, skipped) = crate::bibliography::read(&path)?;
            let report = library
                .import_bibliography(&references, destination.as_deref(), true)
                .map_err(|error| error.to_string())?;
            Ok::<_, String>((references, skipped, report))
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                match result {
                    Ok((references, skipped, report)) => {
                        this.status.clear();
                        this.dialog = Some(Form {
                            kind: FormKind::Bibliography(Arc::new(references), folder),
                            title: "Import bibliography".into(),
                            fields: vec![],
                            message: format!("{} new · {} existing · {} conflicts · {} untitled or unsupported entries skipped", report.added, report.existing, report.conflicts, skipped),
                            choice: None,
                            checked: false,
                        });
                    }
                    Err(error) => this.status = error,
                }
                cx.notify();
            });
        }).detach();
    }

    fn download_arxiv(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        self.launch_task("Finding and downloading arXiv PDFs…", cx, move |library| {
            let mut attached = 0;
            let mut skipped = 0;
            let mut errors = 0;
            let catalog = library.catalog_snapshot().map_err(|e| e.to_string())?;
            for id in ids {
                if let Some(p) = catalog.references.iter().find(|p| p.id == id) {
                    if has_pdf(p) {
                        skipped += 1;
                        continue;
                    }
                }
                match execute(
                    library.clone(),
                    ResearchAction::DownloadArxivPdf { reference: id },
                ) {
                    Ok(v) if v.as_bool() == Some(true) => attached += 1,
                    Ok(_) => skipped += 1,
                    Err(_) => errors += 1,
                }
            }
            Ok(format!(
                "{attached} PDFs attached · {skipped} skipped · {errors} unavailable"
            ))
        });
    }
    fn mark_star(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.paper() else { return };
        let id = p.id.clone();
        let starred = !p.starred;
        self.launch_task("Updating reference…", cx, move |l| {
            l.star(&id, starred).map_err(|e| e.to_string())?;
            Ok(if starred {
                "Paper starred."
            } else {
                "Star removed."
            }
            .into())
        });
    }
    fn linked_task<F>(&mut self, work: F, cx: &mut Context<Self>)
    where
        F: FnOnce(
                &mut crate::linked_bibliography::LinkedBibliography,
                &Library,
            ) -> Result<String, String>
            + Send
            + 'static,
    {
        let linked = self.linked_bibtex.clone();
        let library = self.library.clone();
        let task = cx.background_spawn(async move {
            let mut state = linked
                .lock()
                .map_err(|_| "Linked bibliography unavailable.".to_owned())?;
            let result = work(&mut state, &library);
            Ok::<_, String>((state.links(), result))
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                match result {
                    Ok((links, result)) => {
                        this.linked_status = links;
                        match result {
                            Ok(message) if !message.is_empty() => this.status = message,
                            Err(error) => this.status = error,
                            _ => {}
                        }
                    }
                    Err(error) => this.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_linked_bibtex(&mut self, retry: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.linked_status.is_empty() {
            return;
        }
        self.linked_task(
            move |state, library| {
                state.refresh(library, retry.as_deref())?;
                Ok(String::new())
            },
            cx,
        );
    }

    fn link_bibtex(&mut self, cx: &mut Context<Self>) {
        let collection = self.folder.clone();
        let prompt = cx.prompt_for_new_path(&self.directory, Some("references.bib"));
        cx.spawn(async move |entity, cx| {
            let Ok(Ok(Some(path))) = prompt.await else {
                return;
            };
            let _ = entity.update(cx, |this, cx| {
                this.linked_task(
                    move |state, library| {
                        state.link(library, path, collection)?;
                        Ok("Bibliography linked.".into())
                    },
                    cx,
                )
            });
        })
        .detach();
    }

    fn copy_writing_key(&mut self, latex: bool, cx: &mut Context<Self>) {
        let Some(id) = self.citation_ids().first().cloned() else {
            return;
        };
        let library = self.library.clone();
        let linked = self.linked_bibtex.clone();
        let task = cx.background_spawn(async move {
            linked
                .lock()
                .map_err(|_| "Linked bibliography unavailable.".to_owned())?
                .key(&library, &id)
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                match result {
                    Ok(key) => {
                        let formatted = if latex {
                            format!("\\cite{{{key}}}")
                        } else {
                            format!("[@{key}]")
                        };
                        cx.write_to_clipboard(ClipboardItem::new_string(formatted));
                        this.status = "Citation key copied.".into();
                    }
                    Err(error) => this.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn linked_settings(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("Linked BibTeX", 16., t))
            .child(text(
                "Automatically update a bibliography for your library or selected folder.",
                13.,
                t.muted,
            ))
            .child(
                button(
                    "link-bibtex",
                    "Link new BibTeX file",
                    Some("link"),
                    t,
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| this.link_bibtex(cx))),
            )
            .children(self.linked_status.iter().enumerate().map(|(index, link)| {
                let retry = link.path.clone();
                let unlink = link.path.clone();
                div()
                    .border_b_1()
                    .border_color(rgb(t.line))
                    .pb_2()
                    .child(text(link.path.display().to_string(), 13., t.ink))
                    .child(text(
                        link.collection
                            .as_ref()
                            .and_then(|id| {
                                self.catalog
                                    .collections
                                    .iter()
                                    .find(|folder| &folder.id == id)
                            })
                            .map(|folder| folder.name.clone())
                            .unwrap_or_else(|| "Entire library".into()),
                        12.,
                        t.muted,
                    ))
                    .when(link.error.is_some(), |node| {
                        node.child(text(link.error.clone().unwrap_or_default(), 12., t.danger))
                    })
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                quiet_button(("bibtex-retry", index), "Refresh", Some("rotate"), t)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.refresh_linked_bibtex(Some(retry.clone()), cx)
                                    })),
                            )
                            .child(
                                quiet_button(("bibtex-unlink", index), "Unlink", Some("close"), t)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let path = unlink.clone();
                                        this.linked_task(
                                            move |state, _| {
                                                state.unlink(&path)?;
                                                Ok("Bibliography unlinked; file preserved.".into())
                                            },
                                            cx,
                                        );
                                    })),
                            ),
                    )
            }))
    }

    fn citation_ids(&self) -> Vec<String> {
        match self.dialog.as_ref().map(|form| &form.kind) {
            Some(FormKind::Citation(ids)) => ids.clone(),
            _ => self.selected_ids(),
        }
    }

    fn citation_text(&self, inline: bool) -> Result<String, String> {
        let ids = self.citation_ids();
        self.catalog
            .references
            .iter()
            .filter(|paper| ids.contains(&paper.id))
            .map(|paper| {
                crate::logic::citation(paper, &self.preferences.citation_style).map(|citation| {
                    if inline {
                        citation.inline
                    } else {
                        citation.plain
                    }
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|rows| rows.join("\n\n"))
    }

    fn bibliography_text(&self, operation: &str) -> Result<String, String> {
        let ids = self.citation_ids();
        let items: Vec<_> = self
            .catalog
            .references
            .iter()
            .filter(|paper| ids.contains(&paper.id))
            .collect();
        crate::logic::call(operation, json!({"items":items}))
    }

    fn copy_citation(&mut self, bibtex: bool, cx: &mut Context<Self>) {
        let result = if bibtex {
            self.bibliography_text("bibliography")
        } else {
            self.citation_text(false)
        };
        match result {
            Ok(content) if !content.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(content));
                self.status = if bibtex {
                    "BibTeX copied."
                } else {
                    "Citation copied."
                }
                .into();
            }
            Ok(_) => self.status = "Choose a reference.".into(),
            Err(error) => self.status = error,
        }
        cx.notify();
    }

    fn export_bibtex(&mut self, cx: &mut Context<Self>) {
        self.export_bibliography(false, cx);
    }

    fn export_bibliography(&mut self, csl: bool, cx: &mut Context<Self>) {
        let bibliography = match self.bibliography_text(if csl { "csl" } else { "bibliography" }) {
            Ok(value) => value,
            Err(error) => {
                self.status = error;
                cx.notify();
                return;
            }
        };
        let prompt = cx.prompt_for_new_path(
            &self.directory,
            Some(if csl {
                "references.json"
            } else {
                "references.bib"
            }),
        );
        cx.spawn(async move |weak, cx| {
            let result = prompt.await;
            let _ = weak.update(cx, |this, cx| {
                if let Ok(Ok(Some(path))) = result {
                    let result = if csl {
                        prometheia_library::export_csl_json(&path, &bibliography)
                    } else {
                        prometheia_library::export_bibtex(&path, &bibliography)
                    };
                    this.status = match result {
                        Ok(_) => "Bibliography exported.".into(),
                        Err(error) => error.to_string(),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn open_duplicates(&mut self, cx: &mut Context<Self>) {
        self.status = "Checking duplicate references…".into();
        cx.notify();
        let library = self.library.clone();
        let task = cx.background_spawn(async move { crate::logic::duplicates(&library) });
        cx.spawn(async move|entity,cx|{
            let result=task.await;
            let _=entity.update(cx,|this,cx|{
                match result{
                    Ok(resolution)=>{
                        let message=format!("{} automatically resolvable groups · {} ambiguous groups for manual review",resolution.groups.len(),resolution.review);
                        this.dialog=Some(Form{kind:FormKind::DuplicateReview(Arc::new(resolution)),title:"Resolve duplicates".into(),fields:vec![],message,choice:None,checked:false});this.status.clear();
                    }
                    Err(error)=>this.status=error,
                }
                cx.notify();
            });
        }).detach();
    }

    fn duplicate_view(
        &self,
        plan: &crate::logic::DuplicateResolution,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(plan.groups.iter().map(|group| {
                div()
                    .border_b_1()
                    .border_color(rgb(t.line))
                    .pb_2()
                    .child(heading(group.title.clone(), 14., t))
                    .child(text(
                        format!("{} · combine {} copies", group.reason, group.copies.len()),
                        12.,
                        t.muted,
                    ))
            }))
            .when(!plan.pairs.is_empty(), |node| {
                node.child(heading("Review individually", 14., t))
            })
            .children(plan.pairs.iter().enumerate().filter_map(|(index, pair)| {
                let left = self
                    .catalog
                    .references
                    .iter()
                    .find(|reference| reference.id == pair.left)?;
                let right = self
                    .catalog
                    .references
                    .iter()
                    .find(|reference| reference.id == pair.right)?;
                let (left_id, right_id) = (left.id.clone(), right.id.clone());
                let message = format!(
                    "{}\n{}\nChoose which record to keep.",
                    left.title, right.title
                );
                Some(
                    div()
                        .border_b_1()
                        .border_color(rgb(t.line))
                        .pb_2()
                        .child(text(pair.reason.clone(), 12., t.muted))
                        .child(text(left.title.clone(), 13., t.ink))
                        .child(text(right.title.clone(), 13., t.ink))
                        .child(
                            quiet_button(("review-pair", index), "Review merge", Some("check"), t)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.make_form(
                                        FormKind::MergePair(left_id.clone(), right_id.clone()),
                                        "Review merge",
                                        vec![],
                                        message.clone(),
                                        window,
                                        cx,
                                    )
                                })),
                        ),
                )
            }))
    }

    fn open_pdf(
        &mut self,
        attachment: Option<String>,
        page: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.source_highlight = None;
        let Some((id, paper, title, filename)) = self.catalog.references.iter().find_map(|p| {
            if attachment.is_none() && self.paper().is_none_or(|selected| selected.id != p.id) {
                return None;
            }
            p.attachments
                .iter()
                .find(|f| f.available && attachment.as_ref().is_none_or(|id| id == &f.id))
                .map(|f| {
                    (
                        f.id.clone(),
                        p.id.clone(),
                        p.title.clone(),
                        f.filename.clone(),
                    )
                })
        }) else {
            self.status = "No PDF available for this paper.".into();
            cx.notify();
            return;
        };
        let page =
            page.unwrap_or_else(|| self.preferences.positions.get(&id).copied().unwrap_or(1));
        if let Some(i) = self.reader_tabs.iter().position(|tab| tab.attachment == id) {
            self.active_tab = Some(i);
            self.view = View::Reader;
            self.jump_page(page, cx);
            return;
        }
        let library = self.library.clone();
        self.status = "Opening PDF…".into();
        cx.notify();
        let renderer = self.preferences.renderer;
        let task = cx.background_spawn(async move {
            ReaderInfo::new(&library, &id, &paper, &title, &filename, page, renderer)
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| match result {
                Ok(tab) => {
                    if let Some(i) = this
                        .reader_tabs
                        .iter()
                        .position(|t| t.attachment == tab.attachment)
                    {
                        this.active_tab = Some(i);
                    } else {
                        this.reader_tabs.push(tab.into_tab());
                        this.active_tab = Some(this.reader_tabs.len() - 1);
                    }
                    this.view = View::Reader;
                    this.status = String::new();
                    this.record_reading();
                    this.jump_page(page, cx);
                }
                Err(e) => {
                    this.status = e;
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn record_reading(&mut self) {
        if let Some(tab) = self.active_tab.and_then(|i| self.reader_tabs.get(i)) {
            self.preferences.recent.retain(|id| id != &tab.paper);
            self.preferences.recent.insert(0, tab.paper.clone());
            self.preferences.recent.truncate(50);
            self.preferences
                .positions
                .insert(tab.attachment.clone(), tab.page);
            self.preferences.save(&self.directory);
        }
    }
    fn jump_page(&mut self, page: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab.and_then(|i| self.reader_tabs.get_mut(i)) {
            tab.page = page.clamp(1, tab.count);
            tab.scroll.scroll_to(ListOffset {
                item_ix: tab.page - 1,
                offset_in_item: px(0.),
            });
        }
        self.selected_words = None;
        self.selected_region = None;
        self.record_reading();
        cx.notify();
    }
    fn request_reader_pages(&mut self, range: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let Some(i) = self.active_tab else { return };
        let Some(tab) = self.reader_tabs.get_mut(i) else {
            return;
        };
        let first = range.start.saturating_sub(1) + 1;
        let last = (range.end + 1).min(tab.count);
        let mut jobs = vec![];
        let mut pages: Vec<_> = (first..=last).collect();
        pages.sort_by_key(|page| page.abs_diff(tab.page));
        for page in pages {
            if tab.pending.len() >= 3 {
                break;
            }
            if !tab.images.contains_key(&page)
                && !tab.errors.contains_key(&page)
                && tab.pending.insert(page)
            {
                jobs.push((
                    page,
                    tab.path.clone(),
                    tab.attachment.clone(),
                    tab.revision,
                    tab.rotation,
                ));
            }
        }
        tab.images
            .retain(|page, _| *page + 4 >= first && *page <= last + 4);
        for (page, path, id, revision, rotation) in jobs {
            let renderer = self.preferences.renderer;
            let task =
                cx.background_spawn(async move { render_page(&path, page, rotation, renderer) });
            cx.spawn(async move |entity, cx| {
                let result = task.await;
                let _ = entity.update(cx, |this, cx| {
                    if let Some(tab) = this
                        .reader_tabs
                        .iter_mut()
                        .find(|t| t.attachment == id && t.revision == revision)
                    {
                        tab.pending.remove(&page);
                        match result {
                            Ok(image) => {
                                tab.images.insert(page, image);
                                tab.scroll.remeasure_items(page - 1..page);
                            }
                            Err(e) => {
                                tab.errors.insert(page, e);
                            }
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
    fn clear_reader_search(&mut self, cx: &mut Context<Self>) {
        self.reader_find_query.clear();
        self.reader_find_hits.clear();
        self.reader_find
            .update(cx, |input, cx| input.set_value("", cx));
        self.selected_words = None;
        self.selected_region = None;
    }

    fn reader_find_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.reader_find.read(cx).value().to_owned();
        if text == self.reader_find_query {
            return;
        }
        self.reader_find_query = text;
        self.reader_find_hits.clear();
        let Some(tab) = self.active_tab.and_then(|i| self.reader_tabs.get(i)) else {
            return;
        };
        if self.reader_find_query.trim().is_empty() {
            cx.notify();
            return;
        }
        let path = tab.path.clone();
        let query = self
            .reader_find_query
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let requested_query = self.reader_find_query.clone();
        let id = tab.attachment.clone();
        let task = cx.background_spawn(async move {
            if let Some(Ok(document)) = crate::pdfium_backend::open(&path) {
                let hits = document
                    .pages()
                    .iter()
                    .enumerate()
                    .filter(|(_, page)| {
                        page.text().ok().is_some_and(|text| {
                            text.all()
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ")
                                .to_lowercase()
                                .contains(&query)
                        })
                    })
                    .map(|(index, _)| index + 1)
                    .collect();
                return Some(hits);
            }
            let output = std::process::Command::new("pdftotext")
                .arg(path)
                .arg("-")
                .output()
                .ok()?;
            Some(
                String::from_utf8_lossy(&output.stdout)
                    .split('\x0c')
                    .enumerate()
                    .filter(|(_, page)| page.to_lowercase().contains(&query))
                    .map(|(i, _)| i + 1)
                    .collect::<Vec<_>>(),
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.reader_find_query == requested_query
                    && this
                        .active_tab
                        .and_then(|i| this.reader_tabs.get(i))
                        .is_some_and(|t| t.attachment == id)
                {
                    this.reader_find_hits = result.unwrap_or_default();
                    if let Some(page) = this.reader_find_hits.first().copied() {
                        this.jump_page(page, cx);
                    } else {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
    fn add_note(&mut self, existing: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (paper, attachment) = if let Some(tab) = self
            .active_tab
            .and_then(|i| self.reader_tabs.get(i))
            .filter(|_| self.view == View::Reader)
        {
            (tab.paper.clone(), Some(tab.attachment.clone()))
        } else if let Some(p) = self.paper() {
            (p.id.clone(), None)
        } else {
            return;
        };
        let note = existing.as_ref().and_then(|id| {
            self.catalog
                .references
                .iter()
                .find(|p| p.id == paper)?
                .notes
                .iter()
                .find(|n| &n.id == id)
        });
        let title = note.map(|n| n.title.clone()).unwrap_or_default();
        let body = note
            .map(|n| {
                n.plain_text
                    .clone()
                    .unwrap_or_else(|| imported_note_text(&n.html))
            })
            .unwrap_or_default();
        self.make_form(
            FormKind::Note(
                paper,
                attachment,
                existing,
                self.selected_pdf_text()
                    .map(|(page, _, rects)| (page, rects)),
            ),
            "Note",
            vec![("Title", title), ("Note", body)],
            String::new(),
            window,
            cx,
        );
    }
    fn schedule_library_updates(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(10))
                    .await;
                let Ok(Some((library, directory, automatic, settings))) =
                    entity.update(cx, |this, _| {
                        (!this.busy && !this.indexing && this.dialog.is_none()).then(|| {
                            (
                                this.library.clone(),
                                this.directory.clone(),
                                this.preferences.automatic_index,
                                this.view == View::Settings,
                            )
                        })
                    })
                else {
                    if entity.update(cx, |_, _| {}).is_err() {
                        break;
                    }
                    continue;
                };
                let snapshot = cx
                    .background_executor()
                    .spawn(async move {
                        let notes = Library::latest_agent_note(&directory).ok();
                        let downloads = Library::latest_agent_pdf_download(&directory).ok();
                        let proposals = library.project_proposal_count().ok();
                        let pending = if automatic {
                            library
                                .pdf_index_queue(false)
                                .unwrap_or_default()
                                .into_iter()
                                .take(6)
                                .collect::<Vec<_>>()
                        } else {
                            Vec::new()
                        };
                        let status = if settings {
                            library
                                .pdf_index_status(None)
                                .ok()
                                .and_then(|value| serde_json::to_value(value).ok())
                        } else {
                            None
                        };
                        (notes, downloads, proposals, pending, status)
                    })
                    .await;
                if entity
                    .update(cx, |this, cx| {
                        let (notes, downloads, proposals, pending, status) = snapshot;
                        if !this.busy
                            && this.dialog.is_none()
                            && (notes.is_some_and(|id| id != this.catalog.latest_agent_note)
                                || downloads
                                    .is_some_and(|id| id != this.catalog.latest_agent_pdf_download)
                                || proposals
                                    .is_some_and(|count| count != this.research.proposal_count))
                        {
                            this.reload(cx);
                        }
                        if let Some(status) = status {
                            this.pdf_index_status = status;
                            cx.notify();
                        }
                        if !pending.is_empty()
                            && this.preferences.automatic_index
                            && !this.indexing
                            && !this.busy
                            && this.dialog.is_none()
                        {
                            this.indexing = true;
                            let library = this.library.clone();
                            let task = cx.background_spawn(async move {
                                execute(
                                    library,
                                    ResearchAction::IndexPdfBatch {
                                        attachments: pending,
                                    },
                                )
                            });
                            cx.spawn(async move |entity, cx| {
                                let result = task.await;
                                let _ = entity.update(cx, |this, cx| {
                                    this.indexing = false;
                                    if let Err(error) = result {
                                        this.status = error.to_string();
                                    }
                                    if !this.query.is_empty() {
                                        this.refresh_pdf_hits(cx);
                                    }
                                    cx.notify();
                                });
                            })
                            .detach();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn schedule_sync(&mut self, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let status = cx.background_spawn(async move {
            library
                .sync_status()
                .ok()
                .and_then(|status| serde_json::to_value(status).ok())
                .unwrap_or_default()
        });
        cx.spawn(async move |entity, cx| {
            let initial = status.await;
            if entity
                .update(cx, |this, cx| {
                    this.settings_sync = initial;
                    if this.settings_sync["automatic"].as_bool() == Some(true)
                        && !this.settings_sync["target"].is_null()
                        && this.settings_sync["issue"].is_null()
                    {
                        this.begin_sync(BTreeMap::new(), false, cx);
                    }
                    cx.notify();
                })
                .is_err()
            {
                return;
            }
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(300))
                    .await;
                if entity
                    .update(cx, |this, cx| {
                        if this.settings_sync["automatic"].as_bool() == Some(true)
                            && !this.settings_sync["target"].is_null()
                            && this.settings_sync["issue"]["type"] != "conflicts"
                            && this.dialog.is_none()
                        {
                            this.begin_sync(BTreeMap::new(), false, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn begin_sync(
        &mut self,
        choices: BTreeMap<String, prometheia_library::SyncSide>,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        if self.busy || (!manual && self.dialog.is_some()) {
            return;
        }
        self.busy = true;
        self.status = "Syncing library…".into();
        cx.notify();
        let library = self.library.clone();
        let task = cx.background_spawn(async move {
            let result = library
                .sync_reviewed(choices)
                .map_err(|error| error.to_string());
            let status = library
                .sync_status()
                .ok()
                .and_then(|status| serde_json::to_value(status).ok())
                .unwrap_or_default();
            (result, status)
        });
        cx.spawn(async move |entity, cx| {
            let (result, status) = task.await;
            let _ = entity.update(cx, |this, cx| {
                this.busy = false;
                this.settings_sync = status;
                match result {
                    Ok(report) => {
                        this.status = format!(
                            "Library synced · {} PDFs downloaded · {} uploaded",
                            report.downloaded_pdfs, report.uploaded_pdfs
                        );
                        if matches!(
                            this.dialog.as_ref().map(|form| &form.kind),
                            Some(FormKind::SyncConflicts)
                        ) {
                            this.dialog = None;
                        }
                        this.reload(cx);
                    }
                    Err(error) => {
                        this.status = error;
                        if manual && this.settings_sync["issue"]["type"] == "conflicts" {
                            this.review_sync(cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn review_sync(&mut self, cx: &mut Context<Self>) {
        self.sync_choices.clear();
        self.dialog = Some(Form {
            kind: FormKind::SyncConflicts,
            title: "Review sync conflicts".into(),
            fields: vec![],
            message:
                "Choose which version of each field to keep. Changes are applied only after review."
                    .into(),
            choice: None,
            checked: false,
        });
        cx.notify();
    }

    fn sync_conflict_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        let fields = self.settings_sync["issue"]["fields"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div().flex().gap_2().children(
                    [
                        ("Keep all local", prometheia_library::SyncSide::Local),
                        ("Keep all remote", prometheia_library::SyncSide::Remote),
                    ]
                    .into_iter()
                    .map(|(label, side)| {
                        quiet_button(label, label, None, t).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.sync_choices = this.settings_sync["issue"]["fields"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|field| {
                                        field["id"].as_str().map(|id| (id.to_owned(), side))
                                    })
                                    .collect();
                                cx.notify();
                            },
                        ))
                    }),
                ),
            )
            .children(fields.into_iter().enumerate().map(|(index, field)| {
                let id = field["id"].as_str().unwrap_or("").to_owned();
                let caption = format!(
                    "{} · {}",
                    field["record"].as_str().unwrap_or("Reference"),
                    field["field"].as_str().unwrap_or("Field")
                );
                let choice = self
                    .sync_choices
                    .get(&id)
                    .map(|side| matches!(side, prometheia_library::SyncSide::Local));
                let local_id = id.clone();
                let remote_id = id.clone();
                let display = |name: &str, value: &Value| {
                    format!(
                        "{name}: {}",
                        if value.is_null() {
                            "Removed".into()
                        } else if let Some(text) = value.as_str() {
                            text.chars().take(500).collect::<String>()
                        } else {
                            value.to_string().chars().take(500).collect()
                        }
                    )
                };
                div()
                    .border_b_1()
                    .border_color(rgb(t.line))
                    .pb_3()
                    .child(heading(caption, 13., t))
                    .child(
                        button(
                            ("conflict-local", index),
                            display("Local", &field["local"]),
                            None,
                            t,
                            choice == Some(true),
                        )
                        .w_full()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sync_choices
                                .insert(local_id.clone(), prometheia_library::SyncSide::Local);
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            ("conflict-remote", index),
                            display("Remote", &field["remote"]),
                            None,
                            t,
                            choice == Some(false),
                        )
                        .w_full()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sync_choices
                                .insert(remote_id.clone(), prometheia_library::SyncSide::Remote);
                            cx.notify();
                        })),
                    )
            }))
    }

    fn select_backup(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose Prometheia backup".into()),
        });
        cx.spawn(async move |entity, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = entity.update(cx, |this, cx| {
                let library = this.library.clone();
                let source = path.clone();
                this.status = "Verifying backup…".into();
                cx.notify();
                let task = cx.background_spawn(async move {
                    let report = prometheia_library::verify_backup(&source)
                        .map_err(|error| error.to_string())?;
                    let eligible = library.can_restore_backup().unwrap_or(false);
                    Ok::<_, String>((report, eligible))
                });
                cx.spawn(async move |entity, cx| {
                    let result = task.await;
                    let _ = entity.update(cx, |this, cx| {
                        match result {
                            Ok((report, eligible)) => {
                                this.status = "Backup verified.".into();
                                this.dialog = Some(Form {
                                    kind: FormKind::BackupReview(path, eligible),
                                    title: "Verified backup".into(),
                                    fields: vec![],
                                    message: format!(
                                        "{} references · {} verified PDFs · {} missing PDFs",
                                        report.references, report.pdfs, report.missing_pdfs
                                    ),
                                    choice: None,
                                    checked: false,
                                });
                            }
                            Err(error) => this.status = error,
                        }
                        cx.notify();
                    });
                })
                .detach();
            });
        })
        .detach();
    }

    fn restore_backup_new(&mut self, source: PathBuf, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose parent for restored library".into()),
        });
        cx.spawn(async move |entity, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(parent) = paths.into_iter().next() else {
                return;
            };
            let _ = entity.update(cx, |this, cx| {
                if this.busy {
                    return;
                }
                this.busy = true;
                this.status = "Restoring library as new…".into();
                cx.notify();
                let library = this.library.clone();
                let task = cx.background_spawn(async move {
                    library
                        .restore_backup_as_new(&source, &parent)
                        .map_err(|error| error.to_string())
                });
                cx.spawn(async move |entity, cx| {
                    let result = task.await;
                    let _ = entity.update(cx, |this, cx| {
                        this.busy = false;
                        match result {
                            Ok(report) => {
                                this.status = format!(
                                    "Restored {} references to {}",
                                    report.references,
                                    report.directory.display()
                                );
                                this.restored_directory = Some(report.directory);
                                this.dialog = None;
                            }
                            Err(error) => this.status = error,
                        }
                        cx.notify();
                    });
                })
                .detach();
            });
        })
        .detach();
    }

    fn open_library_directory(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let result = path
            .canonicalize()
            .map_err(|error| error.to_string())
            .and_then(|path| {
                if !path.join("library.sqlite").is_file() || path.join("backup.json").exists() {
                    return Err(
                        "Choose a Prometheia library folder. Restore backup folders first.".into(),
                    );
                }
                if self
                    .directory
                    .canonicalize()
                    .is_ok_and(|active| active == path)
                {
                    return Err("This library is already open.".into());
                }
                let executable = std::env::current_exe().map_err(|error| error.to_string())?;
                std::process::Command::new(executable)
                    .arg("--library")
                    .arg(path)
                    .spawn()
                    .map_err(|error| error.to_string())?;
                Ok(())
            });
        self.status = result
            .map(|_| "Library opened.".into())
            .unwrap_or_else(|error| error);
        cx.notify();
    }

    fn choose_library_directory(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose a Prometheia library".into()),
        });
        cx.spawn(async move |entity, cx| {
            if let Ok(Ok(Some(paths))) = prompt.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = entity.update(cx, |this, cx| this.open_library_directory(path, cx));
                }
            }
        })
        .detach();
    }

    fn configure_automatic_sync(&mut self, cx: &mut Context<Self>) {
        let target = serde_json::from_value::<SyncTarget>(self.settings_sync["target"].clone());
        let Ok(target) = target else {
            return;
        };
        let automatic = !self.settings_sync["automatic"].as_bool().unwrap_or(false);
        self.launch_task("Saving sync settings…", cx, move |library| {
            library
                .configure_sync(Some(target), automatic)
                .map_err(|error| error.to_string())?;
            Ok("Sync settings saved.".into())
        });
    }

    fn refresh_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_sync = self
            .library
            .sync_status()
            .ok()
            .and_then(|v| serde_json::to_value(v).ok())
            .unwrap_or_default();
        if let Ok(access) = self.library.agent_access() {
            self.settings_agent = Some(AgentDraft {
                enabled: access.enabled,
                notes: access.allow_note_creation,
                projects: access.allow_project_proposals,
                pdfs: access.allow_pdf_downloads,
                collections: if access.configured {
                    access.collection_ids.into_iter().collect()
                } else {
                    self.catalog
                        .collections
                        .iter()
                        .map(|c| c.id.clone())
                        .collect()
                },
            });
        }
        cx.notify();
    }
    fn save_agent(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &self.settings_agent else {
            return;
        };
        match self.library.configure_agent_download_permissions(
            draft.enabled,
            draft.notes,
            draft.projects,
            draft.pdfs,
            &draft.collections.iter().cloned().collect::<Vec<_>>(),
        ) {
            Ok(_) => {
                self.status = "Agent access saved.".into();
                self.dialog = None;
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify();
    }
    fn start_cloud(&mut self, fields: BTreeMap<String, String>, cx: &mut Context<Self>) {
        let provider = fields
            .get("Provider")
            .cloned()
            .unwrap_or_else(|| "drive".into());
        let directory = fields
            .get("Remote folder")
            .cloned()
            .unwrap_or_else(|| "Prometheia".into());
        let managed = provider == "drive" && prometheia_library::cloud::has_google_client();
        let mut details = json!({"provider":provider,"directory":if managed{String::new()}else{directory},"automatic":false});
        if provider == "webdav" {
            details["webdav"] = json!({"url":fields.get("URL"),"username":fields.get("Username"),"password":fields.get("Password"),"vendor":fields.get("Vendor").map(String::as_str).unwrap_or("other")});
        }
        if provider == "drive" && !managed {
            details["google"] = json!({"clientId":fields.get("Client ID"),"clientSecret":fields.get("Client secret")});
        }
        let Ok(connection) = serde_json::from_value(details) else {
            self.status = "Invalid cloud configuration.".into();
            cx.notify();
            return;
        };
        let cloud = self.cloud.clone();
        let library = self.library.clone();
        self.busy = true;
        cx.notify();
        let task = cx.background_spawn(async move {
            cloud
                .start(&library, connection)
                .and_then(|step| Ok(serde_json::to_value(step)?))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| this.cloud_step(result, cx));
        })
        .detach();
    }
    fn answer_cloud(&mut self, answer: String, cx: &mut Context<Self>) {
        let cloud = self.cloud.clone();
        let library = self.library.clone();
        self.busy = true;
        cx.notify();
        let task = cx.background_spawn(async move {
            cloud
                .answer(&library, &answer)
                .and_then(|step| Ok(serde_json::to_value(step)?))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| this.cloud_step(result, cx));
        })
        .detach();
    }
    fn cloud_step(&mut self, result: prometheia_library::Result<Value>, cx: &mut Context<Self>) {
        self.busy = false;
        match result {
            Ok(step) if step["step"] == "question" => {
                let question = step["question"].clone();
                let message = question["help"]
                    .as_str()
                    .unwrap_or("Complete provider setup.")
                    .to_owned();
                let value = question["default"].as_str().unwrap_or("").to_owned();
                self.cloud_question = question.clone();
                self.dialog = Some(Form {
                    kind: FormKind::CloudQuestion,
                    title: "Connect storage".into(),
                    fields: vec![(
                        "Answer".into(),
                        cx.new(|cx| {
                            let mut input = TextInput::new(cx, "Answer", &value);
                            input.masked = question["password"].as_bool().unwrap_or(false);
                            input
                        }),
                    )],
                    message,
                    choice: None,
                    checked: false,
                });
            }
            Ok(step) => {
                self.dialog = None;
                self.status = if step["step"] == "cancelled" {
                    "Connection cancelled.".into()
                } else {
                    "Storage connected.".into()
                };
                self.refresh_settings(cx);
            }
            Err(e) => {
                self.status = e.to_string();
                if let Some(dialog) = self.dialog.as_mut() {
                    dialog.message = e.to_string();
                }
            }
        }
        cx.notify();
    }

    fn load_map(&mut self, cx: &mut Context<Self>) {
        self.load_map_with_enrichment(false, cx);
    }

    fn load_related_map(&mut self, cx: &mut Context<Self>) {
        self.load_map_with_enrichment(false, cx);
    }

    fn load_map_with_enrichment(&mut self, enrich: bool, cx: &mut Context<Self>) {
        self.map_revision += 1;
        let revision = self.map_revision;
        let library = self.library.clone();
        let kind = self.map.kind.clone();
        let folder = self.folder.clone();
        let directory = self.directory.clone();
        let seed = self.related_seed.clone();
        let connection = self.related_connection.clone();
        let old_selected = self
            .map
            .selected
            .and_then(|i| self.map.nodes.get(i))
            .map(|n| n.id.clone());
        self.map_loading = true;
        self.map.hovered = None;
        self.map_drag = None;
        self.status = if enrich {
            "Checking OpenAlex citation links…"
        } else {
            "Building research map…"
        }
        .into();
        cx.notify();
        let kind_for_task = kind.clone();
        let task = cx.background_spawn(async move {
            let mut data = MapData {
                zoom: 1.,
                kind: kind_for_task.clone(),
                ..Default::default()
            };
            if kind_for_task == "Related" {
                let seed = seed.ok_or("No starting paper selected.")?;
                let result = match connection.as_str() {
                    "doi" => library.papers_mentioning_doi(&seed, 25),
                    "references" => library.papers_referenced_by(&seed, 25),
                    _ => library.related_papers(&seed, 25),
                }
                .map_err(|error| error.to_string())?;
                let graph = serde_json::to_value(result).map_err(|error| error.to_string())?;
                let nodes = graph["papers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|paper| {
                        Some(MapNode {
                            id: paper["id"].as_str()?.into(),
                            label: paper["title"].as_str()?.into(),
                            authors: map_strings(&paper["authors"]),
                            count: 0,
                            x: 0.,
                            y: 0.,
                        })
                    })
                    .collect::<Vec<_>>();
                let ids: BTreeMap<_, _> = nodes
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.id.as_str(), i))
                    .collect();
                data.selected = ids.get(seed.as_str()).copied();
                data.edges = Arc::new(
                    graph["edges"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|value| {
                            let mut edge = MapEdge::new(
                                *ids.get(value["from"].as_str()?)?,
                                *ids.get(value["to"].as_str()?)?,
                            );
                            let mention = &value["doi_mention"];
                            edge.source = mention["attachment_id"]
                                .as_str()
                                .zip(mention["page"].as_u64())
                                .map(|(id, page)| (id.into(), page as usize));
                            edge.reason = if let Some(excerpt) = mention["excerpt"].as_str() {
                                excerpt.into()
                            } else {
                                [
                                    ("Authors", "shared_authors"),
                                    ("Tags", "shared_tags"),
                                    ("Topics", "shared_topics"),
                                    ("Terms", "shared_terms"),
                                ]
                                .into_iter()
                                .filter_map(|(label, key)| {
                                    let text = map_strings(&value[key]);
                                    (!text.is_empty()).then(|| format!("{label}: {text}"))
                                })
                                .collect::<Vec<_>>()
                                .join(" · ")
                            };
                            Some(edge)
                        })
                        .collect(),
                );
                data.nodes = Arc::new(nodes);
                data.coverage = Some(
                    match connection.as_str() {
                        "doi" => "Papers mentioning the starting paper's DOI.",
                        "references" => "References found in the starting paper's indexed PDF.",
                        _ => "Papers connected by authors, topics and tags.",
                    }
                    .into(),
                );
                if graph["source_pdf_indexed"].as_bool() == Some(false) {
                    data.message = Some(
                        "The starting paper has no indexed PDF. Index it to discover references."
                            .into(),
                    );
                }
            } else if kind_for_task == "Papers" {
                let map = library
                    .citation_map(folder.as_deref())
                    .map_err(|e| e.to_string())?;
                let value = serde_json::to_value(crate::openalex::enrich_citation_map(
                    map, &directory, enrich,
                ))
                .map_err(|e| e.to_string())?;
                let nodes = value["papers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|paper| {
                        Some(MapNode {
                            id: paper["id"].as_str()?.into(),
                            label: paper["title"].as_str()?.into(),
                            authors: map_strings(&paper["authors"]),
                            count: 0,
                            x: 0.,
                            y: 0.,
                        })
                    })
                    .collect::<Vec<_>>();
                let ids: BTreeMap<_, _> = nodes
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.id.as_str(), i))
                    .collect();
                let mut edges = BTreeMap::new();
                for item in value["edges"].as_array().into_iter().flatten() {
                    if let Some((from, to)) = item["from"]
                        .as_str()
                        .and_then(|id| ids.get(id))
                        .zip(item["to"].as_str().and_then(|id| ids.get(id)))
                    {
                        let edge = edges
                            .entry((*from, *to))
                            .or_insert_with(|| MapEdge::new(*from, *to));
                        edge.source = item["attachment_id"]
                            .as_str()
                            .zip(item["page"].as_u64())
                            .map(|(id, page)| (id.into(), page as usize));
                    }
                }
                for item in value["openalex_edges"].as_array().into_iter().flatten() {
                    if let Some((from, to)) = item["from"]
                        .as_str()
                        .and_then(|id| ids.get(id))
                        .zip(item["to"].as_str().and_then(|id| ids.get(id)))
                    {
                        let edge = edges
                            .entry((*from, *to))
                            .or_insert_with(|| MapEdge::new(*from, *to));
                        edge.openalex = item["work_id"].as_str().map(str::to_owned);
                    }
                }
                data.coverage = Some(format!(
                    "{} of {} papers indexed · {} of {} identifiers checked in OpenAlex",
                    value["indexed_papers"].as_u64().unwrap_or(0),
                    nodes.len(),
                    value["openalex_checked"].as_u64().unwrap_or(0),
                    value["openalex_eligible"].as_u64().unwrap_or(0)
                ));
                data.message = value["openalex_message"].as_str().map(str::to_owned);
                data.selected = old_selected.as_deref().and_then(|id| ids.get(id)).copied();
                data.nodes = Arc::new(nodes);
                data.edges = Arc::new(edges.into_values().collect());
            } else {
                let group_kind = match kind_for_task.as_str() {
                    "Authors" => "author",
                    "Tags" => "tag",
                    _ => "topic",
                };
                let groups = library
                    .all_research_groups(group_kind, None, folder.as_deref())
                    .map_err(|e| e.to_string())?;
                let mut nodes = Vec::with_capacity(groups.len());
                for group in groups {
                    let value = serde_json::to_value(group).map_err(|e| e.to_string())?;
                    nodes.push(MapNode {
                        id: value["key"].as_str().unwrap_or("").into(),
                        label: value["label"].as_str().unwrap_or("").into(),
                        authors: String::new(),
                        count: value["paper_count"].as_u64().unwrap_or(0) as usize,
                        x: 0.,
                        y: 0.,
                    });
                }
                let keys = nodes.iter().map(|node| node.id.clone()).collect::<Vec<_>>();
                let edges = library
                    .research_group_map_links(group_kind, &keys, folder.as_deref())
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .map(|(from, to, count)| {
                        let mut edge = MapEdge::new(from, to);
                        edge.count = count;
                        edge
                    })
                    .collect::<Vec<_>>();
                data.selected = old_selected
                    .as_deref()
                    .and_then(|id| nodes.iter().position(|node| node.id == id));
                data.nodes = Arc::new(nodes);
                data.edges = Arc::new(edges);
            }
            prepare_map(&mut data);
            Ok::<_, String>(data)
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.map_revision != revision || this.map.kind != kind || this.view != View::Map
                {
                    return;
                }
                this.map_loading = false;
                match result {
                    Ok(data) => {
                        this.status = data.message.clone().unwrap_or_default();
                        this.map = data;
                        this.map_focus = None;
                        this.update_map_visibility();
                    }
                    Err(error) => {
                        this.status = error;
                        this.map = MapData {
                            kind,
                            zoom: 1.,
                            ..Default::default()
                        };
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn map_query_changed(&mut self, cx: &mut Context<Self>) {
        self.map_query = self.map_search.read(cx).value().trim().to_lowercase();
        self.map_focus = None;
        self.map_page = 0;
        self.update_map_visibility();
        cx.notify();
    }
    fn update_map_visibility(&mut self) {
        let paper = matches!(self.map.kind.as_str(), "Papers" | "Related");
        let mut visible = self
            .map
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let connected = if paper {
                    !self.map.neighbors.get(i).is_none_or(Vec::is_empty)
                } else {
                    node.count > 1
                };
                (self.map_all || connected || self.map.kind == "Related")
                    && (self.map_query.is_empty()
                        || format!("{} {}", node.label, node.authors)
                            .to_lowercase()
                            .contains(&self.map_query))
            })
            .collect::<Vec<_>>();
        if paper && !self.map_query.is_empty() {
            let matched = visible.clone();
            for edge in self.map.edges.iter() {
                if matched[edge.from] || matched[edge.to] {
                    visible[edge.from] = true;
                    visible[edge.to] = true;
                }
            }
        }
        if let Some(focus) = self.map_focus.filter(|&index| index < visible.len()) {
            visible.fill(false);
            visible[focus] = true;
            for &edge_index in &self.map.neighbors[focus] {
                let edge = &self.map.edges[edge_index];
                visible[edge.from] = true;
                visible[edge.to] = true;
            }
        }
        if self
            .map
            .selected
            .is_some_and(|i| !visible.get(i).copied().unwrap_or(false))
        {
            self.map.selected = None;
        }
        self.map.visible_ranked = Arc::new(
            self.map
                .ranked
                .iter()
                .copied()
                .filter(|&i| visible[i])
                .collect(),
        );
        self.map.visible_edges = self
            .map
            .edges
            .iter()
            .filter(|edge| visible[edge.from] && visible[edge.to])
            .count();
        self.map.visible = Arc::new(visible);
        self.fit_map_visible();
    }
    fn fit_map_visible(&mut self) {
        let Some(bounds) = *self.map_bounds.borrow() else {
            return;
        };
        let mut min = (1f32, 1f32);
        let mut max = (0f32, 0f32);
        let mut count = 0;
        for (index, node) in self.map.nodes.iter().enumerate() {
            if self.map.visible.get(index) != Some(&true) {
                continue;
            }
            count += 1;
            min.0 = min.0.min(node.x);
            min.1 = min.1.min(node.y);
            max.0 = max.0.max(node.x);
            max.1 = max.1.max(node.y);
        }
        if count == 0 || count == self.map.nodes.len() {
            self.map.zoom = 1.;
            self.map.pan = (0., 0.);
            return;
        }
        let limit = (self.map.nodes.len() as f32).sqrt().ceil().clamp(4., 128.);
        let zoom = if count == 1 {
            4.
        } else {
            (0.75 / (max.0 - min.0).max(max.1 - min.1).max(0.005)).clamp(1., limit)
        };
        self.map.zoom = zoom;
        self.map.pan = (
            (0.5 - (min.0 + max.0) / 2.) * f32::from(bounds.size.width) * zoom,
            (0.5 - (min.1 + max.1) / 2.) * f32::from(bounds.size.height) * zoom,
        );
    }
    fn change_map_kind(&mut self, kind: &str, cx: &mut Context<Self>) {
        if self.map.kind == kind {
            return;
        }
        self.map = MapData {
            kind: kind.into(),
            zoom: 1.,
            ..Default::default()
        };
        self.map_page = 0;
        self.map_focus = None;
        self.map_connections = false;
        self.map_query.clear();
        self.map_search
            .update(cx, |input, cx| input.set_value("", cx));
        self.load_map(cx);
    }
    fn map_hit(&self, point: (f32, f32)) -> Option<usize> {
        let bounds = (*self.map_bounds.borrow())?;
        let min = map_world(
            (point.0 - 17., point.1 - 17.),
            bounds,
            self.map.zoom,
            self.map.pan,
        );
        let max = map_world(
            (point.0 + 17., point.1 + 17.),
            bounds,
            self.map.zoom,
            self.map.pan,
        );
        self.map
            .spatial
            .query(min, max)
            .into_iter()
            .filter(|&i| self.map.visible.get(i) == Some(&true))
            .filter_map(|i| {
                let node = &self.map.nodes[i];
                let (x, y) = node_position(node, bounds, self.map.zoom, self.map.pan);
                let distance = (x - point.0).powi(2) + (y - point.1).powi(2);
                (distance
                    < (map_radius(node, self.map.nodes.len(), bounds, self.map.zoom) + 4.).powi(2))
                .then_some((i, distance))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
    fn map_click(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.map_loading {
            return;
        }
        let point = (f32::from(event.position.x), f32::from(event.position.y));
        self.map_drag = Some(MapDrag {
            start: point,
            last: point,
            node: self.map_hit(point),
            moved: false,
            position: None,
        });
        cx.notify();
    }
    fn map_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let point = (f32::from(event.position.x), f32::from(event.position.y));
        if let Some(mut drag) = self.map_drag {
            if !drag.moved && (point.0 - drag.start.0).hypot(point.1 - drag.start.1) < 4. {
                return;
            }
            drag.moved = true;
            let delta = (point.0 - drag.last.0, point.1 - drag.last.1);
            if let Some(i) = drag.node {
                if let Some(bounds) = *self.map_bounds.borrow() {
                    let node = &self.map.nodes[i];
                    let (x, y) = drag.position.unwrap_or((node.x, node.y));
                    drag.position = Some((
                        x + delta.0 / (f32::from(bounds.size.width).max(1.) * self.map.zoom),
                        y + delta.1 / (f32::from(bounds.size.height).max(1.) * self.map.zoom),
                    ));
                    self.map.selected = Some(i);
                }
            } else {
                self.map.pan.0 += delta.0;
                self.map.pan.1 += delta.1;
            }
            drag.last = point;
            self.map_drag = Some(drag);
            cx.notify();
        } else {
            let hover = self.map_hit(point);
            if hover != self.map.hovered {
                self.map.hovered = hover;
                cx.notify();
            }
        }
    }
    fn map_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.map_drag.take() {
            if let Some((index, (x, y))) = drag.node.zip(drag.position) {
                let node = &mut Arc::make_mut(&mut self.map.nodes)[index];
                node.x = x;
                node.y = y;
                self.map.spatial = Arc::new(MapSpatial::new(&self.map.nodes));
            }
            if !drag.moved {
                self.map.selected = drag.node;
                if drag.node.is_none() && self.map_focus.take().is_some() {
                    self.update_map_visibility();
                }
                self.map_connections = false;
            }
            cx.notify();
        }
    }
    fn map_zoom_at(&mut self, next: f32, anchor: Option<(f32, f32)>, cx: &mut Context<Self>) {
        let maximum = (self.map.nodes.len() as f32).sqrt().ceil().clamp(4., 128.);
        let next = next.clamp(1., maximum);
        if let Some(bounds) = *self.map_bounds.borrow() {
            let center = (
                f32::from(bounds.origin.x + bounds.size.width / 2.),
                f32::from(bounds.origin.y + bounds.size.height / 2.),
            );
            let anchor = anchor.unwrap_or(center);
            let ratio = next / self.map.zoom.max(1.);
            self.map.pan = (
                anchor.0 - center.0 - (anchor.0 - center.0 - self.map.pan.0) * ratio,
                anchor.1 - center.1 - (anchor.1 - center.1 - self.map.pan.1) * ratio,
            );
        }
        self.map.zoom = next;
        cx.notify();
    }
    fn map_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let delta = f32::from(event.delta.pixel_delta(px(30.)).y);
        self.map_zoom_at(
            self.map.zoom * (1. + delta / 550.).clamp(0.65, 1.35),
            Some((f32::from(event.position.x), f32::from(event.position.y))),
            cx,
        );
    }
    fn map_select(&mut self, index: usize, center: bool, cx: &mut Context<Self>) {
        if self.map.visible.get(index) != Some(&true) {
            self.map_query.clear();
            self.map_search
                .update(cx, |input, cx| input.set_value("", cx));
            self.map_all = true;
            self.map_focus = None;
            self.update_map_visibility();
        }
        self.map.selected = Some(index);
        self.map_connections = false;
        if center {
            if let Some(bounds) = *self.map_bounds.borrow() {
                let node = &self.map.nodes[index];
                self.map.zoom = self.map.zoom.max(2.);
                self.map.pan = (
                    -(node.x - 0.5) * f32::from(bounds.size.width) * self.map.zoom,
                    -(node.y - 0.5) * f32::from(bounds.size.height) * self.map.zoom,
                );
            }
        }
        cx.notify();
    }
    fn map_open(&mut self, cx: &mut Context<Self>) {
        let Some(node) = self
            .map
            .selected
            .and_then(|i| self.map.nodes.get(i))
            .cloned()
        else {
            return;
        };
        let ids = if matches!(self.map.kind.as_str(), "Papers" | "Related") {
            vec![node.id]
        } else {
            let kind = match self.map.kind.as_str() {
                "Authors" => "author",
                "Tags" => "tag",
                _ => "topic",
            };
            match self.library.research_group_papers(
                &ResearchGroupRef {
                    kind,
                    key: &node.id,
                },
                self.folder.as_deref(),
            ) {
                Ok(ids) => ids,
                Err(e) => {
                    self.status = e.to_string();
                    return;
                }
            }
        };
        self.view = View::Library;
        if matches!(self.map.kind.as_str(), "Papers" | "Related") {
            self.folder = None;
        }
        self.selection.clear();
        self.anchor = None;
        self.search_pdf = false;
        self.group = Some(ids.into_iter().collect());
        self.group_label = Some(node.label);
        self.filter = Filter::All;
        self.query.clear();
        self.search.update(cx, |input, cx| input.set_value("", cx));
        self.filter();
        self.request_thumbnail(cx);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let command = key.modifiers.control || key.modifiers.platform;
        if key.key == "escape" {
            if self.dialog.is_some() {
                self.close_form(window, cx);
            } else if self.menu.take().is_some() {
                cx.notify();
            } else if self.view == View::Reader {
                self.go(View::Library, cx);
            } else if !self.selection.is_empty() {
                self.selection.clear();
                cx.notify();
            }
            return;
        }
        if self.dialog.is_some() {
            if key.key == "enter" {
                self.submit_form(window, cx);
            }
            return;
        }
        if command && key.key == "k" {
            self.go(View::Library, cx);
            self.search.read(cx).focus_handle(cx).focus(window, cx);
            return;
        }
        if self.view == View::Reader {
            let page = self
                .active_tab
                .and_then(|i| self.reader_tabs.get(i))
                .map(|t| t.page)
                .unwrap_or(1);
            match key.key.as_str() {
                "left" => self.jump_page(page.saturating_sub(1), cx),
                "right" => self.jump_page(page + 1, cx),
                "home" => self.jump_page(1, cx),
                "end" => self.jump_page(
                    self.active_tab
                        .and_then(|i| self.reader_tabs.get(i))
                        .map(|t| t.count)
                        .unwrap_or(1),
                    cx,
                ),
                "f" if command => self.reader_find.read(cx).focus_handle(cx).focus(window, cx),
                "=" | "+" if command => self.zoom(0.25, cx),
                "-" if command => self.zoom(-0.25, cx),
                _ => {}
            }
        } else if matches!(self.view, View::Library | View::Inbox)
            && !self.search.read(cx).focus_handle(cx).is_focused(window)
        {
            if command && key.key == "a" {
                self.selection = self
                    .visible
                    .iter()
                    .map(|i| self.catalog.references[*i].id.clone())
                    .collect();
                cx.notify();
            } else if key.key == "enter" {
                self.open_pdf(None, None, cx);
            } else if key.key == "up" || key.key == "down" {
                if let Some(position) = self
                    .selected
                    .and_then(|i| self.visible.iter().position(|v| *v == i))
                {
                    let next = if key.key == "up" {
                        position.saturating_sub(1)
                    } else {
                        (position + 1).min(self.visible.len().saturating_sub(1))
                    };
                    if let Some(i) = self.visible.get(next).copied() {
                        self.select(i, key.modifiers.shift, false, cx);
                        self.table_scroll
                            .scroll_to_item(next, ScrollStrategy::Nearest);
                    }
                }
            }
        }
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        let nav = [
            (View::Library, "Library", "library"),
            (View::Inbox, "Inbox", "inbox"),
            (View::Map, "Map", "graph"),
            (View::Projects, "Projects", "folder"),
            (View::Statistics, "Statistics", "stats"),
        ];
        div()
            .w(px(215.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgb(t.sidebar))
            .border_r_1()
            .border_color(rgb(t.line))
            .px_3()
            .py_4()
            .children(
                nav.into_iter()
                    .enumerate()
                    .map(|(i, (view, label, glyph))| {
                        let active = self.view == view && self.folder.is_none();
                        div()
                            .id(("nav", i))
                            .w_full()
                            .h(px(37.))
                            .rounded(px(8.))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_3()
                            .text_size(px(14.))
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(rgb(if active { t.strong } else { t.muted }))
                            .cursor_pointer()
                            .when(active, |node| node.bg(rgb(t.tint)))
                            .hover(move |node| node.bg(rgb(t.hover)))
                            .child(icon(glyph, if active { t.strong } else { t.muted }))
                            .child(label)
                            .when(
                                view == View::Inbox && !self.research.inbox.is_empty(),
                                |node| {
                                    node.child(
                                        div()
                                            .ml_auto()
                                            .rounded_full()
                                            .px_2()
                                            .py_0p5()
                                            .bg(rgb(t.accent))
                                            .text_color(rgb(0xffffff))
                                            .text_xs()
                                            .child(self.research.inbox.len().to_string()),
                                    )
                                },
                            )
                            .on_click(cx.listener(move |this, _, _, cx| this.go(view, cx)))
                    }),
            )
            .child(
                div()
                    .mt_5()
                    .mb_2()
                    .px_2()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(text("Folders", 12., t.muted).font_weight(FontWeight::MEDIUM))
                    .child(
                        quiet_button("new-folder", "", Some("plus"), t).on_click(cx.listener(
                            |this, _, window, cx| {
                                this.make_form(
                                    FormKind::NewFolder(None),
                                    "New folder",
                                    vec![("Name", String::new())],
                                    String::new(),
                                    window,
                                    cx,
                                )
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .id("folders-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(self.folder_rows(None, 0, cx))
                    .when(!self.research.searches.is_empty(), |node| {
                        node.child(
                            div()
                                .mt_4()
                                .px_2()
                                .child(text("Saved searches", 12., t.muted)),
                        )
                        .children(
                            self.research
                                .searches
                                .iter()
                                .enumerate()
                                .filter_map(|(i, search)| {
                                    let data = serde_json::to_value(search).ok()?;
                                    let title = data["name"].as_str()?.to_owned();
                                    let query = data["query"].as_str()?.to_owned();
                                    let pdf = data["pdf"].as_bool().unwrap_or(false);
                                    let folder = data["collection"].as_str().map(str::to_owned);
                                    let mode: PdfMatchMode =
                                        serde_json::from_value(data["matchMode"].clone())
                                            .unwrap_or_default();

                                    Some(
                                        quiet_button(("saved", i), title, Some("search"), t)
                                            .w_full()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.view = View::Library;
                                                this.folder = folder.clone();
                                                this.pdf_match_mode = mode;
                                                this.search.update(cx, |input, cx| {
                                                    input.set_value(&query, cx)
                                                });
                                                this.search_pdf = pdf;
                                                this.filter();
                                                this.refresh_pdf_hits(cx);
                                                cx.notify();
                                            })),
                                    )
                                }),
                        )
                    }),
            )
            .child(rule(t))
            .child(
                div()
                    .mt_2()
                    .flex()
                    .items_center()
                    .child(
                        quiet_button("settings", "Settings", Some("settings"), t)
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, cx| this.go(View::Settings, cx))),
                    )
                    .child(quiet_button("shortcuts", "", Some("keyboard"), t).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.make_form(
                                FormKind::Help,
                                "Keyboard shortcuts",
                                vec![],
                                String::new(),
                                window,
                                cx,
                            )
                        }),
                    )),
            )
    }
    fn folder_rows(
        &self,
        parent: Option<&str>,
        depth: usize,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Stateful<gpui::Div>> {
        let t = self.theme();
        let mut result = Vec::new();
        let mut children: Vec<_> = self
            .catalog
            .collections
            .iter()
            .filter(|c| c.parent.as_deref() == parent)
            .collect();
        children.sort_by_key(|c| c.name.to_lowercase());
        for folder in children {
            if depth > 20 {
                break;
            }
            let id = folder.id.clone();
            let has_children = self
                .catalog
                .collections
                .iter()
                .any(|c| c.parent.as_deref() == Some(&id));
            let expanded = self.expanded.contains(&id);
            let chosen = self.folder.as_ref() == Some(&id);
            let arrow_id = id.clone();
            let click_id = id.clone();
            let context_id = id.clone();
            let row = div()
                .id(format!("folder-{}", id))
                .h(px(35.))
                .pl(px(4. + depth as f32 * 14.))
                .pr_2()
                .flex()
                .items_center()
                .gap_1()
                .rounded(px(7.))
                .text_size(px(13.))
                .text_color(rgb(if chosen { t.strong } else { t.muted }))
                .when(chosen, |s| s.bg(rgb(t.tint)))
                .hover(move |s| s.bg(rgb(t.hover)))
                .cursor_pointer()
                .child(
                    div()
                        .id(format!("expand-{id}"))
                        .w(px(13.))
                        .flex_none()
                        .when(has_children, |s| {
                            s.child(text(if expanded { "⌄" } else { "›" }, 12., t.muted))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.expanded.remove(&arrow_id) {
                                this.expanded.insert(arrow_id.clone());
                            }
                            cx.stop_propagation();
                            cx.notify();
                        })),
                )
                .child(icon("folder", t.muted))
                .child(div().min_w_0().truncate().child(folder.name.clone()))
                .on_click(cx.listener(move |this, _, _, cx| this.open_folder(click_id.clone(), cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.menu = Some(Menu {
                            x: f32::from(event.position.x),
                            y: f32::from(event.position.y),
                            kind: MenuKind::Folder(context_id.clone()),
                        });
                        cx.notify();
                    }),
                );
            result.push(row);
            if expanded {
                result.extend(self.folder_rows(Some(&id), depth + 1, cx));
            }
        }
        result
    }

    fn library_view(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        let selected_count = self.selection.len();
        let sort = self.sort;
        let search_box = div()
            .h(px(39.))
            .max_w(px(400.))
            .flex_1()
            .border_1()
            .border_color(rgb(t.line))
            .rounded(px(9.))
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .child(icon("search", t.muted))
            .child(self.search.clone())
            .child(text("/", 11., t.muted).flex_none());
        let bar = div()
            .h(px(66.))
            .flex_none()
            .px_6()
            .border_b_1()
            .border_color(rgb(t.line))
            .flex()
            .items_center()
            .gap_2()
            .child(search_box)
            .child(div().flex_1())
            .child(
                button("import", "Import", Some("import"), t, false).on_click(
                    cx.listener(|this, _, window, cx| this.choose_files("import", window, cx)),
                ),
            )
            .child(button("add", "Add", Some("plus"), t, true).on_click(
                cx.listener(|this, _, window, cx| this.reference_form(false, window, cx)),
            ));
        let recent = self
            .preferences
            .recent
            .first()
            .and_then(|id| self.catalog.references.iter().find(|p| &p.id == id))
            .filter(|p| has_pdf(p));
        let banner = recent.map(|p| {
            let title = p.title.clone();
            let authors = p.authors.join("; ");
            let file = p
                .attachments
                .iter()
                .find(|a| a.available)
                .map(|a| a.id.clone());
            let preview = self
                .recent_thumbnail
                .as_ref()
                .filter(|(id, _, _)| file.as_ref() == Some(id))
                .map(|(_, _, image)| image.image.clone());
            div()
                .id("continue-reading")
                .relative()
                .h(px(118.))
                .w_full()
                .overflow_hidden()
                .rounded(px(12.))
                .bg(rgb(t.tint))
                .border_1()
                .border_color(rgb(t.line))
                .p_4()
                .flex()
                .items_center()
                .gap_3()
                .cursor_pointer()
                .child(sunburst(t))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .child(
                            text("Continue reading", 12., t.strong)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            div()
                                .font_family("DM Serif Text")
                                .text_size(px(20.))
                                .line_height(px(25.))
                                .max_h(px(52.))
                                .overflow_hidden()
                                .child(title),
                        )
                        .child(text(authors, 12., t.muted).truncate()),
                )
                .child(
                    div()
                        .relative()
                        .w(px(86.))
                        .h(px(112.))
                        .flex_none()
                        .rounded(px(5.))
                        .bg(rgb(t.surface))
                        .border_1()
                        .border_color(rgb(t.line))
                        .overflow_hidden()
                        .children(preview.map(|image| {
                            img(ImageSource::Render(image))
                                .size_full()
                                .object_fit(gpui::ObjectFit::Cover)
                        }))
                        .when(self.recent_thumbnail.is_none(), |n| {
                            n.child(div().p_3().child(icon("paper", t.muted)))
                        }),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.open_pdf(file.clone(), None, cx)))
        });
        let filters = div().flex().items_center().gap_1().children(
            [
                (Filter::All, "All references", None),
                (Filter::Starred, "Starred", Some("star")),
                (Filter::Recent, "Recently opened", Some("clock")),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (f, label, glyph))| {
                quiet_button(("filter", i), label, glyph, t)
                    .when(self.filter == f, |el| {
                        el.bg(rgb(t.tint))
                            .text_color(rgb(t.strong))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.filter = f;
                        this.selection.clear();
                        this.filter();
                        this.request_thumbnail(cx);
                        cx.notify();
                    }))
            }),
        );
        let list_header = div()
            .h(px(33.))
            .flex_none()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(rgb(t.line))
            .px_2()
            .child(
                quiet_button(
                    "sort-title",
                    format!("Title{}", sort_indicator(sort, 0)),
                    None,
                    t,
                )
                .flex_1()
                .justify_start()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sort = if this.sort == Sort::TitleAscending {
                        Sort::TitleDescending
                    } else {
                        Sort::TitleAscending
                    };
                    this.filter();
                    cx.notify();
                })),
            )
            .child(
                quiet_button(
                    "sort-year",
                    format!("Year{}", sort_indicator(sort, 1)),
                    None,
                    t,
                )
                .w(px(66.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sort = if this.sort == Sort::YearDescending {
                        Sort::YearAscending
                    } else {
                        Sort::YearDescending
                    };
                    this.filter();
                    cx.notify();
                })),
            )
            .child(
                quiet_button(
                    "sort-file",
                    format!("File{}", sort_indicator(sort, 2)),
                    None,
                    t,
                )
                .w(px(77.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sort = if this.sort == Sort::FileDescending {
                        Sort::FileAscending
                    } else {
                        Sort::FileDescending
                    };
                    this.filter();
                    cx.notify();
                })),
            );
        let results = div()
            .id("native-library-drop")
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                let paths: Vec<_> = paths
                    .paths()
                    .iter()
                    .filter(|path| {
                        path.extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
                    })
                    .cloned()
                    .collect();
                if paths.is_empty() {
                    return;
                }
                let folder = this.folder.clone();
                this.launch_task("Importing dropped PDFs…", cx, move |library| {
                    let report = library
                        .add_local_pdfs(&paths, folder.as_deref())
                        .map_err(|error| error.to_string())?;
                    Ok(format!(
                        "{} PDFs added · {} already present",
                        report.added, report.existing
                    ))
                });
            }))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(
                div()
                    .px_6()
                    .pt_4()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(filters)
                            .child(div().flex_1())
                            .when(selected_count > 0, |node| {
                                node.child(
                                    text(format!("{selected_count} selected"), 12., t.strong)
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                            })
                            .child(
                                quiet_button("actions", "Actions", Some("more"), t).on_click(
                                    cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                                        let pos = event.position();
                                        this.menu = Some(Menu {
                                            x: f32::from(pos.x),
                                            y: f32::from(pos.y),
                                            kind: if this.selection.is_empty() {
                                                MenuKind::Library
                                            } else {
                                                MenuKind::Paper
                                            },
                                        });
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                    .when(
                        self.folder.is_some()
                            || self.group_label.is_some()
                            || self.view == View::Inbox,
                        |node| {
                            node.child(heading(
                                self.group_label
                                    .clone()
                                    .or_else(|| {
                                        self.folder.as_ref().and_then(|id| {
                                            self.catalog
                                                .collections
                                                .iter()
                                                .find(|f| &f.id == id)
                                                .map(|f| f.name.clone())
                                        })
                                    })
                                    .unwrap_or_else(|| "Inbox".into()),
                                20.,
                                t,
                            ))
                        },
                    )
                    .when(
                        self.query.is_empty()
                            && self.folder.is_none()
                            && self.filter == Filter::All
                            && self.view == View::Library,
                        |node| node.children(banner),
                    )
                    .when(!self.query.is_empty(), |node| {
                        node.child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    quiet_button(
                                        "metadata-results",
                                        format!("References ({})", self.visible.len()),
                                        None,
                                        t,
                                    )
                                    .when(!self.search_pdf, |n| n.bg(rgb(t.tint)))
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.search_pdf = false;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    quiet_button(
                                        "pdf-results",
                                        format!("PDF passages ({})", self.pdf_hits.len()),
                                        Some("search"),
                                        t,
                                    )
                                    .when(self.search_pdf, |n| n.bg(rgb(t.tint)))
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.search_pdf = true;
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(text(
                                format!(
                                    "{} {}",
                                    if self.search_pdf {
                                        self.pdf_hits.len()
                                    } else {
                                        self.visible.len()
                                    },
                                    if self.search_pdf {
                                        "matching passages"
                                    } else {
                                        "references"
                                    }
                                ),
                                12.,
                                t.muted,
                            ))
                            .when(self.view == View::Inbox, |node| {
                                node.child(
                                    quiet_button("review", "Mark as reviewed", Some("check"), t)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(p) = this.paper() {
                                                let id = p.id.clone();
                                                this.launch_task(
                                                    "Marking reviewed…",
                                                    cx,
                                                    move |l| {
                                                        l.finish_inbox(&id)
                                                            .map_err(|e| e.to_string())?;
                                                        Ok("Marked reviewed.".into())
                                                    },
                                                );
                                            }
                                        })),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .px_6()
                    .min_h_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .when(!self.search_pdf, |node| node.child(list_header))
                    .child(if self.search_pdf {
                        self.pdf_results(cx).into_any_element()
                    } else if self.visible.is_empty() {
                        div()
                            .size_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .child(icon("library", t.muted))
                            .child(heading(
                                if self.query.is_empty() {
                                    "No papers here yet"
                                } else {
                                    "No matching references"
                                },
                                18.,
                                t,
                            ))
                            .child(text(
                                "Search another term or add a reference.",
                                13.,
                                t.muted,
                            ))
                            .into_any_element()
                    } else {
                        uniform_list(
                            "references",
                            self.visible.len(),
                            cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                                range
                                    .map(|pos| this.reference_row(pos, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.table_scroll)
                        .flex_1()
                        .min_h_0()
                        .into_any_element()
                    }),
            );
        div()
            .size_full()
            .flex()
            .child(results)
            .when(self.paper().is_some(), |node| {
                node.child(self.inspector(cx))
            })
    }
    fn reference_row(&self, position: usize, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.theme();
        let index = self.visible[position];
        let p = &self.catalog.references[index];
        let active = if self.selection.is_empty() {
            self.selected == Some(index)
        } else {
            self.selection.contains(&p.id)
        };
        let byline = vec![
            p.authors.join("; "),
            p.fields
                .get("publicationTitle")
                .cloned()
                .unwrap_or_default(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let format = if has_pdf(p) {
            "PDF"
        } else if p.attachments.iter().any(|f| f.missing_pdf_reason.is_some()) {
            "Missing"
        } else {
            "—"
        };
        let row = div()
            .id(("ref", index))
            .h(px(58.))
            .w_full()
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .cursor_pointer()
            .when(active, |s| s.rounded(px(9.)).bg(rgb(t.tint)))
            .when(!active, |s| s.border_b_1().border_color(rgb(t.line)))
            .hover(move |s| s.bg(rgb(t.hover)))
            .child(icon("paper", if active { t.strong } else { t.muted }))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(heading(p.title.clone(), 14., t).truncate())
                    .child(text(byline, 12., t.muted).truncate()),
            )
            .child(
                text(
                    year(p).to_string().trim_start_matches('0').to_owned(),
                    12.,
                    t.muted,
                )
                .w(px(54.))
                .flex_none(),
            )
            .child(text(format, 12., t.muted).w(px(65.)).flex_none())
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    this.focus.focus(window, cx);
                    let modifiers = event.modifiers();
                    this.select(
                        index,
                        modifiers.shift,
                        modifiers.control || modifiers.platform,
                        cx,
                    );
                    if event.click_count() == 2 {
                        this.open_pdf(None, None, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if !this.selection.contains(&this.catalog.references[index].id) {
                        this.select(index, false, false, cx);
                    }
                    this.menu = Some(Menu {
                        x: f32::from(event.position.x),
                        y: f32::from(event.position.y),
                        kind: MenuKind::Paper,
                    });
                    cx.notify();
                }),
            );
        row
    }
    fn pdf_results(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.theme();
        div()
            .id("pdf-results-list")
            .flex_1()
            .overflow_y_scroll()
            .child(div().flex().gap_1().px_2().py_2().children([("All words",PdfMatchMode::All),("Nearby",PdfMatchMode::Near),("Exact phrase",PdfMatchMode::Phrase),("Any word",PdfMatchMode::Any)].into_iter().map(|(label,mode)|quiet_button(label,label,None,t).when(self.pdf_match_mode==mode,|node|node.bg(rgb(t.tint))).on_click(cx.listener(move|this,_,_,cx|{this.pdf_match_mode=mode;this.refresh_pdf_hits(cx);})))) )
            .children(self.pdf_hits.iter().enumerate().map(|(i, hit)| {
                let id = hit.attachment.clone();
                let page = hit.page as usize;
                let passage = hit.excerpt.clone();
                let source_id=id.clone();
                let quote=hit.excerpt.clone();
                let title=hit.title.clone();
                div()
                    .id(("hit", i))
                    .w_full()
                    .px_3()
                    .py_3()
                    .border_b_1()
                    .border_color(rgb(t.line))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(rgb(t.hover)))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_3()
                            .child(heading(hit.title.clone(), 14., t).flex_1().truncate())
                            .child(text(format!("Page {page}"), 12., t.muted)),
                    )
                    .child(text(passage, 13., t.muted).mt_1().line_height(px(20.)))
                    .child(quiet_button(("copy-passage",i),"Copy with citation",Some("copy"),t).on_click(cx.listener(move|this,_,_,cx|{
                        cx.stop_propagation();
                        let library=prometheia_library::AgentLibrary::source_library_id(&this.directory).unwrap_or_default();
                        let attachment=percent_encoding::utf8_percent_encode(&source_id,percent_encoding::NON_ALPHANUMERIC).to_string();
                        cx.write_to_clipboard(ClipboardItem::new_string(format!("{}\n\n{} · PDF p. {}\nprometheia://open?attachment={}&page={}&library={}",quote,title,page,attachment,page,library)));
                        this.status="Passage and source link copied.".into();
                        cx.notify();
                    })))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_pdf(Some(id.clone()), Some(page), cx)
                    }))
            }))
            .when(self.pdf_has_more,|node|node.child(button("more-results",if self.pdf_loading{"Loading…"}else{"More passages"},Some("plus"),t,false).on_click(cx.listener(|this,_,_,cx|this.load_pdf_page(cx)))))
    }
    fn find_citing_works(&mut self, doi: String, window: &mut Window, cx: &mut Context<Self>) {
        self.citations = Value::Null;
        self.make_form(
            FormKind::CitingWorks,
            "Citing papers",
            vec![],
            "Searching OpenAlex…".into(),
            window,
            cx,
        );
        let task = cx.background_spawn(async move {
            crate::openalex::citing_works(&doi)
                .and_then(|result| serde_json::to_value(result).map_err(|error| error.to_string()))
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                if let Some(form) = this
                    .dialog
                    .as_mut()
                    .filter(|form| matches!(form.kind, FormKind::CitingWorks))
                {
                    match result {
                        Ok(value) => {
                            form.message = if value.is_null() {
                                "No matching OpenAlex record.".into()
                            } else {
                                format!("{} citing works in OpenAlex", value["total"])
                            };
                            this.citations = value;
                        }
                        Err(error) => form.message = error,
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn inspector(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.theme();
        let p = self.paper().unwrap();
        let id = p.id.clone();
        let file = p.attachments.iter().find(|f| f.available);
        let header = div()
            .flex()
            .gap_2()
            .items_start()
            .child(
                heading(p.title.clone(), 21., t)
                    .line_height(px(25.))
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                quiet_button("star-paper", "", Some("star"), t)
                    .when(p.starred, |node| node.bg(rgb(t.tint)))
                    .on_click(cx.listener(|this, _, _, cx| this.mark_star(cx))),
            );
        let preview = if let Some(file) = file {
            let file_id = file.id.clone();
            Some(
                div()
                    .id("read-paper")
                    .h(px(113.))
                    .w_full()
                    .border_1()
                    .border_color(rgb(t.line))
                    .rounded(px(11.))
                    .flex()
                    .items_center()
                    .p_3()
                    .gap_3()
                    .cursor_pointer()
                    .hover(move |node| node.bg(rgb(t.hover)))
                    .child(
                        div()
                            .w(px(65.))
                            .h(px(86.))
                            .flex_none()
                            .overflow_hidden()
                            .rounded(px(5.))
                            .bg(rgb(0xffffff))
                            .children(
                                self.thumbnail
                                    .as_ref()
                                    .filter(|(id, _)| id == &file.id)
                                    .map(|(_, image)| {
                                        img(ImageSource::Render(image.image.clone()))
                                            .size_full()
                                            .object_fit(gpui::ObjectFit::Contain)
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(heading("Read paper", 14., t))
                            .child(text("Open PDF", 12., t.muted).mt_1()),
                    )
                    .child(icon("arrow", t.muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_pdf(Some(file_id.clone()), None, cx)
                    })),
            )
        } else {
            None
        };
        let metadata = [
            (
                "Journal",
                p.fields
                    .get("publicationTitle")
                    .cloned()
                    .unwrap_or_default(),
            ),
            ("Date", p.fields.get("date").cloned().unwrap_or_default()),
            ("DOI", p.fields.get("DOI").cloned().unwrap_or_default()),
            (
                "PDFs",
                format!(
                    "{} of {} available",
                    p.attachments.iter().filter(|a| a.available).count(),
                    p.attachments.len()
                ),
            ),
        ];
        let count = p
            .fields
            .get("DOI")
            .and_then(|doi| self.library.citation_metrics(doi).ok().flatten())
            .and_then(|v| serde_json::to_value(v).ok());
        let doi = p.fields.get("DOI").cloned().unwrap_or_default();
        let doi_for_refresh = doi.clone();
        let citing_doi = doi.clone();
        let github = self
            .repository
            .as_ref()
            .filter(|(key, _)| key == &id)
            .and_then(|(_, url)| url.clone());
        let related_id = id.clone();
        div()
            .id("reference-details")
            .w(px(321.))
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(rgb(t.line))
            .bg(rgb(t.surface))
            .p_5()
            .overflow_y_scroll()
            .child(header)
            .child(
                text(p.authors.join("; "), 13., t.muted)
                    .mt_3()
                    .line_height(px(19.)),
            )
            .child(
                div()
                    .mt_4()
                    .children(preview)
                    .when(file.is_none() && !doi.is_empty(), |node| {
                        node.child(
                            button("arxiv-download", "Find arXiv PDF", Some("import"), t, true)
                                .w_full()
                                .on_click(cx.listener(|this, _, _, cx| this.download_arxiv(cx))),
                        )
                    }),
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        quiet_button("cite", "Cite", Some("cite"), t).on_click(cx.listener(
                            |this, _, window, cx| {
                                let ids = this.selected_ids();
                                this.make_form(
                                    FormKind::Citation(ids),
                                    "Cite reference",
                                    vec![],
                                    String::new(),
                                    window,
                                    cx,
                                );
                            },
                        )),
                    )
                    .child(quiet_button("edit", "Edit", Some("edit"), t).on_click(
                        cx.listener(|this, _, window, cx| this.reference_form(true, window, cx)),
                    ))
                    .child(
                        quiet_button("related", "Related", Some("graph"), t).on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.related_seed = Some(related_id.clone());
                                this.related_connection = "related".into();
                                this.map_browse = false;
                                this.map_connections = false;
                                this.view = View::Map;
                                this.map = MapData {
                                    kind: "Related".into(),
                                    zoom: 1.,
                                    ..Default::default()
                                };
                                this.map_query.clear();
                                this.map_search
                                    .update(cx, |input, cx| input.set_value("", cx));
                                this.load_related_map(cx);
                            },
                        )),
                    )
                    .child(
                        quiet_button("details-actions", "", Some("more"), t)
                            .ml_auto()
                            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                                let pos = event.position();
                                this.menu = Some(Menu {
                                    x: f32::from(pos.x),
                                    y: f32::from(pos.y),
                                    kind: MenuKind::Paper,
                                });
                                cx.notify();
                            })),
                    ),
            )
            .child(div().my_4().child(rule(t)))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(heading("Publication", 14., t))
                    .children(github.map(|url| {
                        quiet_button("repository-link", "GitHub", Some("link"), t)
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
                    })),
            )
            .children(
                metadata
                    .into_iter()
                    .filter(|(_, value)| !value.is_empty())
                    .map(|(label, value)| {
                        div()
                            .mt_2()
                            .flex()
                            .gap_2()
                            .child(text(label, 12., t.muted).w(px(52.)).flex_none())
                            .child(text(value, 12., t.ink).flex_1().min_w_0())
                    }),
            )
            .when(!doi.is_empty(), |node| {
                node.child(div().my_4().child(rule(t)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(heading("Citation count", 14., t))
                            .child(
                                quiet_button("refresh-citations", "Refresh", None, t).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        let doi = doi_for_refresh.clone();
                                        this.launch_task(
                                            "Checking citation count…",
                                            cx,
                                            move |library| {
                                                crate::doi::metrics(&library, &doi, true)?;
                                                Ok("Citation count refreshed.".into())
                                            },
                                        );
                                    }),
                                ),
                            ),
                    )
                    .child(
                        quiet_button("find-citing-works", "Find citing papers", Some("graph"), t)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.find_citing_works(citing_doi.clone(), window, cx)
                            })),
                    )
                    .child(
                        text(
                            count
                                .as_ref()
                                .and_then(|v| v["citationCount"].as_u64())
                                .map(|n| format!("{n} citations"))
                                .unwrap_or_else(|| "Citation count unavailable".into()),
                            13.,
                            t.muted,
                        )
                        .mt_2(),
                    )
            })
            .when(
                p.fields
                    .get("abstractNote")
                    .is_some_and(|s| !s.trim().is_empty()),
                |node| {
                    node.child(div().my_4().child(rule(t)))
                        .child(heading("Abstract", 14., t))
                        .child(
                            text(p.fields["abstractNote"].clone(), 13., t.muted)
                                .line_height(px(20.))
                                .mt_2(),
                        )
                },
            )
            .child(div().my_4().child(rule(t)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Folders", 14., t))
                    .child(
                        quiet_button("file-paper", "File paper", Some("folder"), t).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.make_form(
                                    FormKind::File(this.selected_ids(), None),
                                    "File paper",
                                    vec![],
                                    String::new(),
                                    window,
                                    cx,
                                )
                            }),
                        ),
                    ),
            )
            .children(
                p.collections
                    .iter()
                    .filter_map(|id| self.catalog.collections.iter().find(|f| &f.id == id))
                    .map(|folder| text(folder.name.clone(), 13., t.muted).mt_2()),
            )
            .child(div().my_4().child(rule(t)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Files", 14., t))
                    .child(
                        quiet_button("attach-pdf", "Attach PDF", Some("plus"), t).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.choose_files("attach", window, cx)
                            }),
                        ),
                    ),
            )
            .children(p.attachments.iter().enumerate().map(|(i, f)| {
                let attachment = f.id.clone();
                let available = f.available;
                quiet_button(
                    ("attachment", i),
                    if available {
                        f.filename.clone()
                    } else {
                        format!("{} · Missing", f.filename)
                    },
                    Some("paper"),
                    t,
                )
                .w_full()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if available {
                        this.open_pdf(Some(attachment.clone()), None, cx)
                    } else {
                        let attachment = attachment.clone();
                        let chooser = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some("Locate the missing PDF".into()),
                        });
                        cx.spawn(async move |entity, cx| {
                            if let Ok(Ok(Some(paths))) = chooser.await {
                                if let Some(path) = paths.into_iter().next() {
                                    let _ = entity.update(cx, |this, cx| {
                                        this.launch_task("Locating PDF…", cx, move |library| {
                                            library
                                                .locate_pdf(&attachment, &path)
                                                .map_err(|e| e.to_string())?;
                                            Ok("PDF located.".into())
                                        });
                                    });
                                }
                            }
                        })
                        .detach();
                    }
                }))
            }))
            .child(div().my_4().child(rule(t)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Notes", 14., t))
                    .child(quiet_button("add-note", "", Some("plus"), t).on_click(
                        cx.listener(|this, _, window, cx| this.add_note(None, window, cx)),
                    )),
            )
            .children(p.notes.iter().enumerate().map(|(i, n)| {
                let id = n.id.clone();
                quiet_button(("paper-note", i), n.title.clone(), Some("edit"), t).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.add_note(Some(id.clone()), window, cx)
                    }),
                )
            }))
    }

    fn zoom(&mut self, delta: f32, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab.and_then(|i| self.reader_tabs.get_mut(i)) {
            tab.zoom = (tab.zoom + delta).clamp(0.65, 2.25);
            tab.scroll.remeasure();
            tab.scroll.scroll_to(ListOffset {
                item_ix: tab.page - 1,
                offset_in_item: px(0.),
            });
        }
        cx.notify();
    }
    fn rotate_pdf(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab.and_then(|i| self.reader_tabs.get_mut(i)) {
            tab.rotation = (tab.rotation + 90) % 360;
            tab.revision += 1;
            tab.images.clear();
            tab.pending.clear();
            tab.errors.clear();
            tab.scroll.remeasure();
            tab.scroll.scroll_to(ListOffset {
                item_ix: tab.page - 1,
                offset_in_item: px(0.),
            });
        }
        self.selected_words = None;
        cx.notify();
    }

    fn follow_pdf_link(&mut self, target: &LinkTarget, cx: &mut Context<Self>) {
        match target {
            LinkTarget::Page(page) => self.jump_page(*page, cx),
            LinkTarget::Uri(uri) => cx.open_url(uri),
        }
    }

    fn reader_contents(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.theme();
        let tab = &self.reader_tabs[self.active_tab.unwrap()];
        div()
            .id("pdf-contents")
            .w(px(240.))
            .h_full()
            .flex_none()
            .overflow_y_scroll()
            .bg(rgb(t.surface))
            .border_r_1()
            .border_color(rgb(t.line))
            .p_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Contents", 16., t))
                    .child(
                        quiet_button("contents-close", "", Some("close"), t).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.contents_open = false;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .when(tab.outline.is_empty(), |node| {
                node.child(text("This PDF has no bookmarks.", 13., t.muted).mt_3())
            })
            .children(tab.outline.iter().enumerate().map(|(i, entry)| {
                let target = entry.target.clone();
                div()
                    .id(("outline-entry", i))
                    .pl(px(8. + entry.depth.min(8) as f32 * 10.))
                    .py_2()
                    .rounded(px(6.))
                    .when(target.is_some(), |node| {
                        node.cursor_pointer()
                            .hover(move |node| node.bg(rgb(t.hover)))
                    })
                    .child(text(
                        entry.title.clone(),
                        13.,
                        if target.is_some() { t.ink } else { t.muted },
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(target) = &target {
                            this.follow_pdf_link(target, cx);
                        }
                    }))
            }))
    }

    fn reader_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        let Some(i) = self.active_tab else {
            return div();
        };
        let Some(tab) = self.reader_tabs.get(i) else {
            return div();
        };
        let title = tab.title.clone();
        let page = tab.page;
        let count = tab.count;
        let zoom = tab.zoom;
        let notes_open = self.annotations_open;
        let width = (f32::from(window.viewport_size().width)
            - if notes_open { 326. } else { 0. }
            - if self.contents_open { 246. } else { 0. }
            - 52.)
            .clamp(240., 780.)
            * zoom;
        let height = width * 1.294 + 24.;
        let tabs = div()
            .h(px(40.))
            .flex_none()
            .bg(rgb(t.sidebar))
            .border_b_1()
            .border_color(rgb(t.line))
            .flex()
            .items_center()
            .px_3()
            .gap_1()
            .children(self.reader_tabs.iter().enumerate().map(|(n, tab)| {
                div()
                    .id(("tab", n))
                    .h(px(31.))
                    .max_w(px(235.))
                    .rounded(px(7.))
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .when(i == n, |node| {
                        node.bg(rgb(t.tint)).text_color(rgb(t.strong))
                    })
                    .hover(move |node| node.bg(rgb(t.hover)))
                    .child(icon("paper", t.muted))
                    .child(text(tab.filename.clone(), 12., t.ink).min_w_0().truncate())
                    .child(
                        quiet_button(("close-tab", n), "", Some("close"), t).on_click(cx.listener(
                            move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.reader_tabs.remove(n);
                                if this.reader_tabs.is_empty() {
                                    this.active_tab = None;
                                    this.view = View::Library;
                                } else {
                                    this.active_tab = Some(
                                        this.active_tab
                                            .unwrap_or(0)
                                            .min(this.reader_tabs.len() - 1),
                                    );
                                }
                                cx.notify();
                            },
                        )),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.active_tab = Some(n);
                        this.clear_reader_search(cx);
                        this.record_reading();
                        cx.notify();
                    }))
            }));
        let toolbar = div()
            .h(px(63.))
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .border_b_1()
            .border_color(rgb(t.line))
            .child(
                quiet_button("back-library", "Library", Some("back"), t)
                    .on_click(cx.listener(|this, _, _, cx| this.go(View::Library, cx))),
            )
            .child(
                quiet_button("toggle-contents", "", Some("contents"), t)
                    .when(self.contents_open, |node| node.bg(rgb(t.tint)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.contents_open = !this.contents_open;
                        cx.notify();
                    })),
            )
            .child(heading(title, 15., t).flex_1().min_w_0().truncate())
            .child(
                quiet_button("pdf-prev", "", Some("back"), t).on_click(cx.listener(
                    |this, _, _, cx| {
                        let p = this.reader_tabs[this.active_tab.unwrap()].page;
                        this.jump_page(p.saturating_sub(1), cx);
                    },
                )),
            )
            .child(
                quiet_button("page-jump", format!("Page {page} of {count}"), None, t).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.make_form(
                            FormKind::JumpPage,
                            "Go to page",
                            vec![("Page", page.to_string())],
                            format!("Choose a page from 1 to {count}."),
                            window,
                            cx,
                        );
                    }),
                ),
            )
            .child(
                quiet_button("pdf-next", "", Some("arrow"), t).on_click(cx.listener(
                    |this, _, _, cx| {
                        let p = this.reader_tabs[this.active_tab.unwrap()].page;
                        this.jump_page(p + 1, cx);
                    },
                )),
            )
            .child(div().w(px(1.)).h(px(25.)).bg(rgb(t.line)))
            .child(
                quiet_button("zoom-out", "", Some("minus"), t)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(-0.25, cx))),
            )
            .child(
                quiet_button(
                    "reset-zoom",
                    format!("{}%", (zoom * 100.).round() as u32),
                    None,
                    t,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.zoom(1. - zoom, cx))),
            )
            .child(
                quiet_button("zoom-in", "", Some("plus"), t)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom(0.25, cx))),
            )
            .child(
                quiet_button("rotate-pdf", "", Some("rotate"), t)
                    .on_click(cx.listener(|this, _, _, cx| this.rotate_pdf(cx))),
            )
            .when(self.suspended_proposal.is_some(), |toolbar| {
                toolbar.child(
                    quiet_button("return-review", "Return to proposal", Some("back"), t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.view = View::Projects;
                            this.dialog = this.suspended_proposal.take();
                            cx.notify();
                        }),
                    ),
                )
            })
            .child(
                quiet_button("toggle-notes", "Annotations", Some("panel"), t)
                    .when(notes_open, |s| s.bg(rgb(t.tint)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.annotations_open = !this.annotations_open;
                        cx.notify();
                    })),
            );
        let find =
            div()
                .h(px(40.))
                .px_4()
                .flex()
                .items_center()
                .gap_2()
                .bg(rgb(t.surface))
                .border_b_1()
                .border_color(rgb(t.line))
                .child(
                    div()
                        .w(px(300.))
                        .h(px(34.))
                        .flex()
                        .items_center()
                        .border_1()
                        .border_color(rgb(t.line))
                        .rounded(px(8.))
                        .px_2()
                        .gap_2()
                        .child(icon("search", t.muted))
                        .child(self.reader_find.clone()),
                )
                .when(!self.reader_find_query.is_empty(), |node| {
                    node.child(text(
                        format!("{} matching pages", self.reader_find_hits.len()),
                        12.,
                        t.muted,
                    ))
                    .child(quiet_button("previous-find", "Previous", None, t).on_click(
                        cx.listener(|this, _, _, cx| {
                            let current = this.reader_tabs[this.active_tab.unwrap()].page;
                            if let Some(previous) = this
                                .reader_find_hits
                                .iter()
                                .rev()
                                .find(|page| **page < current)
                                .or_else(|| this.reader_find_hits.last())
                                .copied()
                            {
                                this.jump_page(previous, cx);
                            }
                        }),
                    ))
                    .child(
                        quiet_button("next-find", "Next", Some("arrow"), t).on_click(cx.listener(
                            |this, _, _, cx| {
                                let current = this.reader_tabs[this.active_tab.unwrap()].page;
                                if let Some(next) = this
                                    .reader_find_hits
                                    .iter()
                                    .find(|p| **p > current)
                                    .or_else(|| this.reader_find_hits.first())
                                    .copied()
                                {
                                    this.jump_page(next, cx);
                                }
                            },
                        )),
                    )
                });
        let adjacent_images = [page.checked_sub(1), page.checked_add(1)]
            .into_iter().flatten()
            .filter_map(|page| tab.images.get(&page).map(|image| image.image.clone()))
            .collect::<Vec<_>>();
        let warm_pages = canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let offscreen = Bounds::new(point(px(-2.), px(-2.)), size(px(1.), px(1.)));
                for image in adjacent_images {
                    let _ = window.paint_image(offscreen, offscreen, gpui::Corners::default(), image, 0, false);
                }
            },
        ).absolute().size(px(1.));
        let scroll = tab.scroll.clone();
        let weak = cx.entity().downgrade();
        scroll.set_scroll_handler(move |event, _, cx| {
            let page = event.visible_range.start + 1;
            let _ = weak.update(cx, |this, cx| {
                if let Some(tab) = this.active_tab.and_then(|i| this.reader_tabs.get_mut(i)) {
                    let page = page.clamp(1, tab.count);
                    if tab.page != page {
                        tab.page = page;
                        this.record_reading();
                    }
                }
                cx.notify();
            });
        });
        self.request_reader_pages(page.saturating_sub(2)..page + 2, cx);
        let document = list(
            scroll,
            cx.processor(move |this, index: usize, _, cx| {
                this.pdf_page(index + 1, width, height, cx)
                    .into_any_element()
            }),
        )
        .h_full()
        .w_full();
        let contents = self.contents_open.then(|| self.reader_contents(cx));
        let notes = if notes_open {
            Some(self.reader_notes(cx))
        } else {
            None
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(tabs)
            .child(toolbar)
            .child(find)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .children(contents)
                    .child(
                        div()
                            .id("reader-stage")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(rgb(t.stage))
                            .overflow_x_scroll()
                            .child(document)
                            .child(warm_pages),
                    )
                    .children(notes),
            )
    }
    fn pdf_selection_start(&mut self, page: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.pdf_drag = Some((
            page,
            f32::from(event.position.x),
            f32::from(event.position.y),
        ));
        self.selected_words = None;
        self.selected_region = None;
        cx.notify();
    }
    fn pdf_selection_end(&mut self, page: usize, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some((origin_page, x, y)) = self.pdf_drag.take() else {
            return;
        };
        if page != origin_page {
            return;
        }
        let Some(bounds) = self.page_bounds.borrow().get(&page).copied() else {
            return;
        };
        let Some(image) = self
            .active_tab
            .and_then(|i| self.reader_tabs.get(i))
            .and_then(|t| t.images.get(&page))
        else {
            return;
        };
        let (end_x, end_y) = (f32::from(event.position.x), f32::from(event.position.y));
        let (display_width, display_height) = image.display_dimensions();
        let convert = |x: f32, y: f32| {
            (
                (x - f32::from(bounds.origin.x)) as f64 * display_width
                    / f64::from(bounds.size.width),
                (y - f32::from(bounds.origin.y)) as f64 * display_height
                    / f64::from(bounds.size.height),
            )
        };
        let (a, b) = (convert(x, y), convert(end_x, end_y));
        let rect = [
            a.0.min(b.0).clamp(0., display_width),
            a.1.min(b.1).clamp(0., display_height),
            a.0.max(b.0).clamp(0., display_width),
            a.1.max(b.1).clamp(0., display_height),
        ];
        self.selected_region =
            ((rect[2] - rect[0]) > 2. && (rect[3] - rect[1]) > 2.).then_some((page, rect));
        let words = image
            .words
            .iter()
            .enumerate()
            .filter(|(_, w)| {
                let word = image.display_rect(w.rect);
                word[0] <= rect[2] && word[2] >= rect[0] && word[1] <= rect[3] && word[3] >= rect[1]
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        self.selected_words = (!words.is_empty()).then_some((page, words));
        cx.notify();
    }
    fn selected_pdf_text(&self) -> Option<(usize, String, Vec<[f64; 4]>)> {
        let (page, indices) = self.selected_words.as_ref()?;
        let image = self
            .active_tab
            .and_then(|i| self.reader_tabs.get(i))?
            .images
            .get(page)?;
        let words = indices
            .iter()
            .filter_map(|i| image.words.get(*i))
            .collect::<Vec<_>>();
        let text = words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let rects = words
            .iter()
            .map(|w| {
                [
                    w.rect[0],
                    image.pdf_height - w.rect[3],
                    w.rect[2],
                    image.pdf_height - w.rect[1],
                ]
            })
            .collect();
        Some((*page, text, rects))
    }
    fn create_highlight(&mut self, cx: &mut Context<Self>) {
        let Some((page, text, rects)) = self.selected_pdf_text() else {
            self.status = "Drag across PDF text to select it.".into();
            cx.notify();
            return;
        };
        let Some(tab) = self.active_tab.and_then(|i| self.reader_tabs.get(i)) else {
            return;
        };
        let attachment = tab.attachment.clone();
        self.selected_words = None;
        self.launch_task("Saving highlight…", cx, move |library| {
            let placement = serde_json::from_value(json!({"pageIndex":page-1,"rects":rects}))
                .map_err(|e| e.to_string())?;
            library
                .create_highlight(
                    &attachment,
                    &page.to_string(),
                    placement,
                    prometheia_library::HighlightText {
                        text,
                        comment: String::new(),
                        color: "#ffcc66".into(),
                    },
                )
                .map_err(|e| e.to_string())?;
            Ok("Highlight saved.".into())
        });
    }
    fn pdf_page(&self, page: usize, width: f32, height: f32, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        let tab = &self.reader_tabs[self.active_tab.unwrap()];
        let page_image = tab.images.get(&page);
        let error = tab.errors.get(&page);
        let display_height = page_image
            .map(|image| width * image.height / image.width)
            .unwrap_or(height - 24.);
        let content = if let Some(image) = page_image {
            let (pdf_width, pdf_height) = image.display_dimensions();
            let sx = width / pdf_width as f32;
            let sy = display_height / pdf_height as f32;
            let source = self.catalog.references.iter().find(|p| p.id == tab.paper);
            let marks = source
                .into_iter()
                .flat_map(|p| p.annotations.iter())
                .filter(|a| {
                    a.attachment == tab.attachment
                        && a.position["pageIndex"].as_u64() == Some((page - 1) as u64)
                });
            let holder = self.page_bounds.clone();
            let selected = self
                .selected_words
                .as_ref()
                .filter(|(p, _)| *p == page)
                .map(|(_, ids)| ids.as_slice())
                .unwrap_or_default();
            let query = self
                .reader_find_query
                .split_whitespace()
                .map(str::to_lowercase)
                .collect::<Vec<_>>();
            let matching: BTreeSet<usize> = if query.is_empty() {
                BTreeSet::new()
            } else {
                image
                    .words
                    .windows(query.len())
                    .enumerate()
                    .filter(|(_, words)| {
                        words
                            .iter()
                            .zip(&query)
                            .all(|(word, term)| word.text.to_lowercase().contains(term))
                    })
                    .flat_map(|(index, _)| index..index + query.len())
                    .collect()
            };
            div()
                .id(("pdf-page", page))
                .relative()
                .w(px(width))
                .h(px(display_height))
                .bg(rgb(0xffffff))
                .overflow_hidden()
                .cursor(gpui::CursorStyle::IBeam)
                .child(
                    img(ImageSource::Render(image.image.clone()))
                        .size_full()
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .child(
                    canvas(
                        move |bounds, _, _| {
                            holder.borrow_mut().insert(page, bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .children(marks.flat_map(|a| {
                    let color = u32::from_str_radix(a.color.trim_start_matches('#'), 16)
                        .unwrap_or(0xffcc66);
                    a.position["rects"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(move |r| {
                            let (x1, y1, x2, y2) = (
                                r[0].as_f64()?,
                                r[1].as_f64()?,
                                r[2].as_f64()?,
                                r[3].as_f64()?,
                            );
                            let [x1, y1, x2, y2] = image.display_rect([
                                x1,
                                image.pdf_height - y2,
                                x2,
                                image.pdf_height - y1,
                            ]);
                            Some(
                                div()
                                    .absolute()
                                    .left(px(x1 as f32 * sx))
                                    .top(px(y1 as f32 * sy))
                                    .w(px((x2 - x1).abs() as f32 * sx))
                                    .h(px((y2 - y1).abs() as f32 * sy))
                                    .bg(gpui::rgba((color << 8) | 0x73)),
                            )
                        })
                }))
                .children(
                    matching
                        .into_iter()
                        .filter_map(|index| image.words.get(index))
                        .map(|word| {
                            let [x1, y1, x2, y2] = image.display_rect(word.rect);
                            div()
                                .absolute()
                                .left(px(x1 as f32 * sx))
                                .top(px(y1 as f32 * sy))
                                .w(px((x2 - x1).abs() as f32 * sx))
                                .h(px((y2 - y1).abs() as f32 * sy))
                                .bg(gpui::rgba(0xffcf005b))
                        }),
                )
                .children(
                    self.source_highlight
                        .as_ref()
                        .filter(|(attachment, source_page, _)| {
                            attachment == &tab.attachment && *source_page == page
                        })
                        .into_iter()
                        .flat_map(|(_, _, rects)| rects.iter())
                        .map(|r| {
                            let [x1, y1, x2, y2] = image.display_rect([
                                r[0],
                                image.pdf_height - r[3],
                                r[2],
                                image.pdf_height - r[1],
                            ]);
                            div()
                                .absolute()
                                .left(px(x1 as f32 * sx))
                                .top(px(y1 as f32 * sy))
                                .w(px((x2 - x1).abs() as f32 * sx))
                                .h(px((y2 - y1).abs() as f32 * sy))
                                .bg(gpui::rgba(0x2448df45))
                        }),
                )
                .children(
                    self.selected_region
                        .filter(|(selected_page, _)| *selected_page == page && selected.is_empty())
                        .map(|(_, rect)| {
                            div()
                                .absolute()
                                .left(px(rect[0] as f32 * sx))
                                .top(px(rect[1] as f32 * sy))
                                .w(px((rect[2] - rect[0]) as f32 * sx))
                                .h(px((rect[3] - rect[1]) as f32 * sy))
                                .border_1()
                                .border_color(rgb(t.accent))
                                .bg(gpui::rgba(0x2448df25))
                        }),
                )
                .children(
                    selected
                        .iter()
                        .filter_map(|i| image.words.get(*i))
                        .map(|w| {
                            let [x1, y1, x2, y2] = image.display_rect(w.rect);
                            div()
                                .absolute()
                                .left(px(x1 as f32 * sx))
                                .top(px(y1 as f32 * sy))
                                .w(px((x2 - x1) as f32 * sx))
                                .h(px((y2 - y1) as f32 * sy))
                                .bg(gpui::rgba(0x2448df45))
                        }),
                )
                .children(image.links.iter().enumerate().map(|(index, link)| {
                    let [x1, y1, x2, y2] = image.display_rect(link.rect);
                    let target = link.target.clone();
                    div()
                        .id(("pdf-link", page * 1000 + index))
                        .absolute()
                        .left(px(x1 as f32 * sx))
                        .top(px(y1 as f32 * sy))
                        .w(px((x2 - x1).abs() as f32 * sx))
                        .h(px((y2 - y1).abs() as f32 * sy))
                        .cursor_pointer()
                        .hover(move |node| node.bg(gpui::rgba(0x2448df25)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.follow_pdf_link(&target, cx);
                        }))
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event, _, cx| {
                        this.pdf_selection_start(page, event, cx)
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, event, _, cx| this.pdf_selection_end(page, event, cx)),
                )
                .into_any_element()
        } else {
            div()
                .w(px(width))
                .h(px(display_height))
                .bg(rgb(0xffffff))
                .flex()
                .items_center()
                .justify_center()
                .child(text(
                    error.cloned().unwrap_or_else(|| "Rendering page…".into()),
                    13.,
                    0x555d70,
                ))
                .into_any_element()
        };
        div()
            .h(px(display_height + 24.))
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .pt_2()
            .child(content)
            .child(
                text(
                    page_image
                        .and_then(|image| image.label.clone())
                        .unwrap_or_else(|| page.to_string()),
                    11.,
                    t.muted,
                )
                .mt_1(),
            )
    }
    fn image_clip_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((page, rect)) = self.selected_region else {
            self.status = "Drag to select a region of the page.".into();
            cx.notify();
            return;
        };
        let Some(tab) = self
            .active_tab
            .and_then(|index| self.reader_tabs.get(index))
        else {
            return;
        };
        let Some(image) = tab.images.get(&page) else {
            return;
        };
        let jpeg = match image.region_jpeg(rect) {
            Ok(jpeg) => jpeg,
            Err(error) => {
                self.status = error;
                cx.notify();
                return;
            }
        };
        let [x1, y1, x2, y2] = image.original_rect(rect);
        let placement = vec![[x1, image.pdf_height - y2, x2, image.pdf_height - y1]];
        self.make_form(
            FormKind::ProjectClip(tab.attachment.clone(), page, placement, jpeg),
            "Clip image to project",
            vec![("Clip", String::new())],
            format!("PDF page {page} · selected image"),
            window,
            cx,
        );
    }

    fn project_clip_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((page, passage, rects)) = self.selected_pdf_text() else {
            self.status = "Select some PDF text first.".into();
            cx.notify();
            return;
        };
        let Some(tab) = self
            .active_tab
            .and_then(|index| self.reader_tabs.get(index))
        else {
            return;
        };
        self.make_form(
            FormKind::ProjectClip(tab.attachment.clone(), page, rects, String::new()),
            "Clip to project",
            vec![("Clip", passage)],
            String::new(),
            window,
            cx,
        );
    }

    fn project_evidence_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self
            .active_tab
            .and_then(|index| self.reader_tabs.get(index))
        else {
            return;
        };
        let finding = self
            .selected_pdf_text()
            .map(|(_, text, _)| text)
            .unwrap_or_default();
        self.make_form(
            FormKind::ProjectEvidence(tab.attachment.clone(), tab.page, None),
            "Add evidence",
            vec![
                ("Method", String::new()),
                ("Sample", String::new()),
                ("Finding", finding),
                ("Limitation", String::new()),
            ],
            format!("PDF page {}", tab.page),
            window,
            cx,
        );
    }

    fn reader_notes(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.theme();
        let tab = &self.reader_tabs[self.active_tab.unwrap()];
        let paper = self.catalog.references.iter().find(|p| p.id == tab.paper);
        div()
            .id("reader-notes")
            .w(px(320.))
            .h_full()
            .flex_none()
            .border_l_1()
            .border_color(rgb(t.line))
            .bg(rgb(t.surface))
            .p_4()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Annotations", 18., t))
                    .child(
                        quiet_button("close-annotations", "", Some("close"), t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.annotations_open = false;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .gap_2()
                    .child(
                        button(
                            "reader-highlight",
                            "Highlight",
                            Some("highlight"),
                            t,
                            self.selected_words.is_some(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.create_highlight(cx))),
                    )
                    .child(
                        button("reader-copy", "Copy", Some("copy"), t, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some((_, text, _)) = this.selected_pdf_text() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                                    this.status = "Passage copied.".into();
                                    cx.notify();
                                }
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .gap_1()
                    .child(
                        quiet_button("clip-passage", "Clip to project", Some("copy"), t).on_click(
                            cx.listener(|this, _, window, cx| this.project_clip_form(window, cx)),
                        ),
                    )
                    .child(
                        quiet_button("create-evidence", "Add evidence", Some("plus"), t).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.project_evidence_form(window, cx)
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .gap_1()
                    .child(
                        quiet_button("clip-image", "Clip region", Some("copy"), t).on_click(
                            cx.listener(|this, _, window, cx| this.image_clip_form(window, cx)),
                        ),
                    )
                    .child(
                        quiet_button("ocr-current", "OCR PDF", Some("search"), t).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(tab) = this
                                    .active_tab
                                    .and_then(|index| this.reader_tabs.get(index))
                                {
                                    let attachment = tab.attachment.clone();
                                    this.launch_task(
                                        "Recognizing PDF text…",
                                        cx,
                                        move |library| {
                                            execute(
                                                library,
                                                ResearchAction::IndexPdf {
                                                    attachment,
                                                    ocr: true,
                                                },
                                            )
                                            .map_err(|error| error.to_string())?;
                                            Ok("OCR indexing complete.".into())
                                        },
                                    );
                                }
                            }),
                        ),
                    ),
            )
            .child(
                button("reader-new-note", "Add note", Some("plus"), t, true)
                    .w_full()
                    .mt_3()
                    .on_click(cx.listener(|this, _, window, cx| this.add_note(None, window, cx))),
            )
            .children(
                paper
                    .into_iter()
                    .flat_map(|p| &p.annotations)
                    .filter(|a| a.attachment == tab.attachment)
                    .enumerate()
                    .map(|(i, a)| {
                        let page = a.position["pageIndex"].as_u64().unwrap_or(0) as usize + 1;
                        let id = a.id.clone();
                        let remove = a.id.clone();
                        let editable = matches!(a.kind, 1 | 5);
                        let fields = vec![
                            ("Text", a.text.clone()),
                            ("Comment", a.comment.clone()),
                            ("Color", a.color.clone()),
                        ];
                        div()
                            .id(("annotation", i))
                            .mt_3()
                            .bg(rgb(t.warm))
                            .rounded(px(8.))
                            .p_3()
                            .cursor_pointer()
                            .child(
                                text(format!("Page {page}"), 11., t.warm_ink)
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .child(text(a.text.clone(), 13., t.ink).line_height(px(19.)).mt_1())
                            .child(text(a.comment.clone(), 12., t.muted))
                            .when(editable, |node| {
                                node.child(
                                    div()
                                        .flex()
                                        .gap_1()
                                        .child(
                                            quiet_button(
                                                ("edit-highlight", i),
                                                "Edit",
                                                Some("edit"),
                                                t,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.make_form(
                                                        FormKind::Highlight(id.clone()),
                                                        "Edit highlight",
                                                        fields.clone(),
                                                        String::new(),
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        )
                                        .child(
                                            quiet_button(
                                                ("delete-highlight", i),
                                                "Delete",
                                                Some("trash"),
                                                t,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.make_form(
                                                        FormKind::DeleteHighlight(remove.clone()),
                                                        "Remove highlight",
                                                        vec![],
                                                        "Remove this highlight?".into(),
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        ),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.jump_page(page, cx)))
                    }),
            )
            .children(
                paper
                    .into_iter()
                    .flat_map(|p| &p.notes)
                    .filter(|n| n.attachment.as_ref().is_none_or(|id| id == &tab.attachment))
                    .enumerate()
                    .map(|(i, n)| {
                        let id = n.id.clone();
                        let remove = n.id.clone();
                        div()
                            .id(("reader-note", i))
                            .border_1()
                            .border_color(rgb(t.line))
                            .rounded(px(8.))
                            .p_3()
                            .mt_3()
                            .cursor_pointer()
                            .child(heading(n.title.clone(), 13., t))
                            .child(
                                text(
                                    n.plain_text
                                        .clone()
                                        .unwrap_or_else(|| imported_note_text(&n.html)),
                                    12.,
                                    t.muted,
                                )
                                .mt_1(),
                            )
                            .child(
                                quiet_button(("delete-note", i), "Delete note", Some("trash"), t)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.make_form(
                                            FormKind::DeleteNote(remove.clone()),
                                            "Remove note",
                                            vec![],
                                            "Remove this note?".into(),
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.add_note(Some(id.clone()), window, cx)
                            }))
                    }),
            )
    }
    fn map_view(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        let nodes = self.map.nodes.clone();
        let edges = self.map.edges.clone();
        let visible = self.map.visible.clone();
        let spatial = self.map.spatial.clone();
        let adjacency = self.map.neighbors.clone();
        let visible_count = self.map.visible_ranked.len();
        let isolated_count = nodes.len().saturating_sub(self.map.linked_nodes);
        let drag_override = self.map_drag.and_then(|drag| drag.node.zip(drag.position));
        let zoom = self.map.zoom;
        let pan = self.map.pan;
        let selected = self.map.selected;
        let hovered = self.map.hovered;
        let directed = self.map.kind == "Papers"
            || self.map.kind == "Related" && self.related_connection != "related";
        let bounds_holder = self.map_bounds.clone();
        let overview = self.map_overview.clone();
        let graph = canvas(
            move |bounds, _, _| {
                *bounds_holder.borrow_mut() = Some(bounds);
                bounds
            },
            move |bounds, _, window, cx| {
                let left = f32::from(bounds.left());
                let right = f32::from(bounds.right());
                let top = f32::from(bounds.top());
                let bottom = f32::from(bounds.bottom());
                let min = map_world((left - 18., top - 18.), bounds, zoom, pan);
                let max = map_world((right + 18., bottom + 18.), bounds, zoom, pan);
                let mut candidates = spatial.query(min, max);
                if let Some((index, _)) = drag_override {
                    if !candidates.contains(&index) {
                        candidates.push(index);
                    }
                }
                candidates.retain(|&i| visible.get(i) == Some(&true));
                let position = |index: usize| {
                    if let Some((i, (x, y))) = drag_override {
                        if i == index {
                            return map_screen(x, y, bounds, zoom, pan);
                        }
                    }
                    node_position(&nodes[index], bounds, zoom, pan)
                };
                let active = selected.or(hovered);
                let mut standard = PathBuilder::stroke(px(0.65));
                let mut emphasized = PathBuilder::stroke(px(1.6));
                let mut standard_count = 0;
                let mut emphasized_count = 0;
                let mut neighbors = BTreeSet::new();
                for edge in edges.iter() {
                    let a = edge.from;
                    let b = edge.to;
                    if visible.get(a) != Some(&true) || visible.get(b) != Some(&true) {
                        continue;
                    }
                    let (x1, y1) = position(a);
                    let (x2, y2) = position(b);
                    if (x1 < left && x2 < left)
                        || (x1 > right && x2 > right)
                        || (y1 < top && y2 < top)
                        || (y1 > bottom && y2 > bottom)
                    {
                        continue;
                    }
                    let active_edge = active == Some(a) || active == Some(b);
                    let path = if active_edge {
                        emphasized_count += 1;
                        neighbors.insert(a);
                        neighbors.insert(b);
                        &mut emphasized
                    } else {
                        standard_count += 1;
                        &mut standard
                    };
                    path.move_to(point(px(x1), px(y1)));
                    path.line_to(point(px(x2), px(y2)));
                    if directed && active_edge {
                        let dx = x2 - x1;
                        let dy = y2 - y1;
                        let length = dx.hypot(dy);
                        if length > 15. {
                            let r = map_radius(&nodes[b], nodes.len(), bounds, zoom) + 3.;
                            let ux = dx / length;
                            let uy = dy / length;
                            let end = (x2 - ux * r, y2 - uy * r);
                            path.move_to(point(
                                px(end.0 - ux * 7. + uy * 3.5),
                                px(end.1 - uy * 7. - ux * 3.5),
                            ));
                            path.line_to(point(px(end.0), px(end.1)));
                            path.line_to(point(
                                px(end.0 - ux * 7. - uy * 3.5),
                                px(end.1 - uy * 7. + ux * 3.5),
                            ));
                        }
                    }
                }
                if standard_count > 0 {
                    if let Ok(path) = standard.build() {
                        window.paint_path(
                            path,
                            gpui::rgba((t.muted << 8) | if active.is_some() { 0x18 } else { 0x42 }),
                        );
                    }
                }
                if emphasized_count > 0 {
                    if let Ok(path) = emphasized.build() {
                        window.paint_path(path, gpui::rgba((t.accent << 8) | 0xb0));
                    }
                }
                let mut cached = visible_count >= 1000 && isolated_count >= 1000
                    && zoom <= 2.5 && drag_override.is_none()
                    && bounds.size.width > px(1.) && bounds.size.height > px(1.);
                if cached {
                    let dimensions = (
                        (f32::from(bounds.size.width) * 2.).clamp(1., 2048.) as u32,
                        (f32::from(bounds.size.height) * 2.).clamp(1., 2048.) as u32,
                    );
                    let color = t.muted;
                    let mut cache = overview.borrow_mut();
                    if cache.as_ref().is_none_or(|entry| {
                        !Arc::ptr_eq(&entry.nodes, &nodes)
                            || !Arc::ptr_eq(&entry.visible, &visible)
                            || entry.size != dimensions || entry.color != color
                    }) {
                        if let Some(old) = cache.take() {
                            let _ = window.drop_image(old.image);
                        }
                        *cache = Some(MapOverview::build(
                            nodes.clone(), visible.clone(), &adjacency, bounds, color, dimensions,
                        ));
                    }
                    if let Some(entry) = cache.as_ref() {
                        let (x, y) = map_screen(0., 0., bounds, zoom, pan);
                        let image_bounds = Bounds::new(
                            point(px(x), px(y)), size(bounds.size.width * zoom, bounds.size.height * zoom),
                        );
                        cached = window.paint_image(
                            bounds, image_bounds, gpui::Corners::default(), entry.image.clone(), 0, false,
                        ).is_ok();
                    }
                }
                for &i in &candidates {
                    let node = &nodes[i];
                    let (x, y) = position(i);
                    let active_node = active == Some(i);
                    if cached && adjacency[i].is_empty() && !active_node && !neighbors.contains(&i)
                        && (0.0..=1.0).contains(&node.x) && (0.0..=1.0).contains(&node.y) {
                        continue;
                    }
                    let radius = if active_node {
                        map_radius(node, nodes.len(), bounds, zoom).max(6.)
                    } else if !adjacency[i].is_empty() {
                        map_radius(node, nodes.len(), bounds, zoom).max(2.)
                    } else {
                        map_radius(node, nodes.len(), bounds, zoom)
                    };
                    if x < left - radius
                        || x > right + radius
                        || y < top - radius
                        || y > bottom + radius
                    {
                        continue;
                    }
                    let alpha = if active_node || neighbors.contains(&i) {
                        255
                    } else if active.is_some() {
                        70
                    } else if node.count == 0 {
                        105
                    } else {
                        195
                    };
                    let color = if active_node {
                        t.strong
                    } else if adjacency[i].is_empty() {
                        t.muted
                    } else {
                        t.accent
                    };
                    window.paint_quad(gpui::quad(
                        Bounds::new(
                            point(px(x - radius), px(y - radius)),
                            size(px(radius * 2.), px(radius * 2.)),
                        ),
                        px(radius),
                        gpui::rgba((color << 8) | alpha),
                        px(0.),
                        gpui::transparent_black(),
                        gpui::BorderStyle::Solid,
                    ));
                }
                // Labels are shaped only where sufficient screen space is available.
                // Small graphs include labels by default; dense maps reveal them on zoom.
                let show_labels = visible_count <= 40 || zoom >= (nodes.len() as f32).sqrt() / 4.;
                let mut labels = Vec::new();
                for i in candidates.iter().copied().filter(|&i| show_labels || active == Some(i)) {
                    let node = &nodes[i];
                    let (x, y) = position(i);
                    if x < left + 4. || x > right - 55. || y < top + 4. || y > bottom - 18. {
                        continue;
                    }
                    if active == Some(i) || show_labels {
                        labels.push((i, node, x, y));
                    }
                }
                labels.sort_by_key(|(i, node, _, _)| {
                    (active != Some(*i), std::cmp::Reverse(node.count))
                });
                let mut occupied: Vec<(f32, f32)> = Vec::new();
                for (i, node, x, y) in labels.into_iter().take(80) {
                    if active != Some(i)
                        && occupied
                            .iter()
                            .any(|&(lx, ly)| (lx - x).abs() < 110. && (ly - y).abs() < 18.)
                    {
                        continue;
                    }
                    occupied.push((x, y));
                    let mut label = node.label.chars().take(28).collect::<String>();
                    if node.label.chars().count() > 28 {
                        label.push('…');
                    }
                    let run = gpui::TextRun {
                        len: label.len(),
                        font: window.text_style().font(),
                        color: rgb(if active == Some(i) { t.strong } else { t.muted }).into(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = window
                        .text_system()
                        .shape_line(label.into(), px(11.), &[run], None);
                    let offset = map_radius(node, nodes.len(), bounds, zoom) + 5.;
                    let _ = line.paint(
                        point(px(x + offset), px(y - 7.)),
                        px(15.),
                        gpui::TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            },
        )
        .size_full();
        let paper_mode = matches!(self.map.kind.as_str(), "Papers" | "Related");
        let current = self
            .map
            .selected
            .and_then(|i| self.map.nodes.get(i).map(|node| (i, node)));
        let filtered = self.map.visible_ranked.len();
        let pages = filtered.div_ceil(50).max(1);
        let page = self.map_page.min(pages - 1);
        let browser = if self.map_browse {
            self.map
                .visible_ranked
                .iter()
                .skip(page * 50)
                .take(50)
                .map(|&i| (i, &self.map.nodes[i]))
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        div()
            .size_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div().flex().items_center().gap_1().children(
                            ["Papers", "Topics", "Authors", "Tags"]
                                .into_iter()
                                .map(|kind| {
                                    quiet_button(kind, kind, None, t)
                                        .when(self.map.kind == kind, |node| node.bg(rgb(t.tint)))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.change_map_kind(kind, cx)
                                        }))
                                }),
                        ),
                    )
                    .child(
                        div()
                            .w(px(235.))
                            .h(px(34.))
                            .flex()
                            .items_center()
                            .px_2()
                            .gap_2()
                            .border_1()
                            .border_color(rgb(t.line))
                            .rounded(px(8.))
                            .child(icon("search", t.muted))
                            .child(self.map_search.clone()),
                    )
                    .child(
                        quiet_button(
                            "all-map",
                            if self.map_all {
                                if paper_mode {
                                    "All papers"
                                } else {
                                    "All groups"
                                }
                            } else {
                                "Connected only"
                            },
                            None,
                            t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.map_all = !this.map_all;
                            this.map_focus = None;
                            this.map_page = 0;
                            this.update_map_visibility();
                            cx.notify();
                        })),
                    ),
            )
            .when(self.map.kind == "Related", |node| {
                node.child(
                    div().flex().gap_2().children(
                        [
                            ("related", "Related"),
                            ("doi", "Mentioned by"),
                            ("references", "References"),
                        ]
                        .into_iter()
                        .map(|(key, label)| {
                            quiet_button(key, label, None, t)
                                .when(self.related_connection == key, |node| node.bg(rgb(t.tint)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.related_connection = key.into();
                                    this.load_related_map(cx);
                                }))
                        }),
                    ),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        text(
                            self.map.coverage.clone().unwrap_or_else(|| {
                                match self.map.kind.as_str() {
                                    "Topics" => "Recurring phrases in titles and abstracts.".into(),
                                    "Authors" => "Papers grouped by author.".into(),
                                    "Tags" => "Papers grouped by library tag.".into(),
                                    _ => "Citation links from indexed PDFs and OpenAlex.".into(),
                                }
                            }),
                            12.,
                            t.muted,
                        )
                        .flex_1(),
                    )
                    .when(self.map.kind == "Papers", |node| {
                        node.child(
                            quiet_button(
                                "map-enrich",
                                if self.map_loading {
                                    "Loading…"
                                } else {
                                    "Enrich with OpenAlex"
                                },
                                Some("rotate"),
                                t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.map_loading {
                                    this.load_map_with_enrichment(true, cx);
                                }
                            })),
                        )
                    }),
            )
            .when(!self.map.nodes.is_empty() && self.map.kind != "Related", |node| {
                node.child(text(
                    format!("{} linked · {} connected {} · {} unlinked",
                        grouped_count(self.map.linked_nodes), grouped_count(self.map.clusters),
                        if self.map.clusters == 1 { "cluster" } else { "clusters" },
                        grouped_count(self.map.nodes.len().saturating_sub(self.map.linked_nodes))),
                    12., t.muted,
                ))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(t.canvas))
                    .border_1()
                    .border_color(rgb(t.line))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .child(
                        div()
                            .id("map-canvas")
                            .size_full()
                            .cursor_move()
                            .child(graph)
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::map_click))
                            .on_mouse_move(cx.listener(Self::map_move))
                            .on_mouse_up(MouseButton::Left, cx.listener(Self::map_up))
                            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::map_up))
                            .on_scroll(cx.listener(Self::map_wheel)),
                    )
                    .when(self.map_loading || filtered == 0, |node| {
                        node.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(text(
                                    if self.map_loading {
                                        "Building research map…"
                                    } else {
                                        "No matching nodes"
                                    },
                                    14.,
                                    t.muted,
                                )),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .occlude()
                            .bottom(px(13.))
                            .right(px(13.))
                            .flex()
                            .items_center()
                            .gap_1()
                            .rounded(px(9.))
                            .bg(rgb(t.surface))
                            .border_1()
                            .border_color(rgb(t.line))
                            .p_1()
                            .child(quiet_button("map-out", "", Some("minus"), t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.map_zoom_at(this.map.zoom / 1.3, None, cx)
                                }),
                            ))
                            .child(text(format!("{}%", (zoom * 100.) as u32), 12., t.muted))
                            .child(quiet_button("map-in", "", Some("plus"), t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.map_zoom_at(this.map.zoom * 1.3, None, cx)
                                }),
                            ))
                            .child(
                                quiet_button("map-fit", "Fit", None, t).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fit_map_visible();
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .occlude()
                            .top(px(12.))
                            .right(px(12.))
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap_2()
                            .child(
                                button(
                                    "map-browse",
                                    if self.map_browse {
                                        "Close list"
                                    } else if paper_mode {
                                        "Browse papers"
                                    } else {
                                        "Browse groups"
                                    },
                                    Some("contents"),
                                    t,
                                    false,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.map_browse = !this.map_browse;
                                        cx.notify();
                                    },
                                )),
                            )
                            .when(self.map_browse, |node| {
                                node.child(
                                    div()
                                        .w(px(290.))
                                        .max_h(px(445.))
                                        .bg(rgb(t.surface))
                                        .border_1()
                                        .border_color(rgb(t.line))
                                        .rounded(px(10.))
                                        .p_2()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(text(format!("{} results", filtered), 12., t.muted))
                                        .child(
                                            div()
                                                .id("map-browser-scroll")
                                                .min_h_0()
                                                .flex_1()
                                                .overflow_y_scroll()
                                                .children(browser.into_iter().map(|(i, node)| {
                                                    quiet_button(
                                                        ("map-row", i),
                                                        node.label.clone(),
                                                        None,
                                                        t,
                                                    )
                                                    .w_full()
                                                    .when(self.map.selected == Some(i), |node| {
                                                        node.bg(rgb(t.tint))
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.map_select(i, true, cx)
                                                    }))
                                                })),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .justify_between()
                                                .items_center()
                                                .child(
                                                    quiet_button("map-prev", "Previous", None, t)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.map_page =
                                                                this.map_page.saturating_sub(1);
                                                            cx.notify();
                                                        })),
                                                )
                                                .child(text(
                                                    format!("{} / {}", page + 1, pages),
                                                    12.,
                                                    t.muted,
                                                ))
                                                .child(
                                                    quiet_button("map-next", "Next", None, t)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.map_page = (this.map_page + 1)
                                                                    .min(pages - 1);
                                                                cx.notify();
                                                            },
                                                        )),
                                                ),
                                        ),
                                )
                            }),
                    )
                    .children(current.map(|(i, node)| {
                        let id = node.id.clone();
                        let id_for_explore = id.clone();
                        let neighbors = self.map.neighbors.get(i).cloned().unwrap_or_default();
                        let count = if self.map.kind == "Papers" {
                            let incoming = neighbors.iter().filter(|&&e| self.map.edges[e].to == i).count();
                            format!("{incoming} cited by · {} references", neighbors.len() - incoming)
                        } else if paper_mode {
                            format!("{} connections", node.count)
                        } else {
                            format!("{} papers · {} connected groups", node.count, neighbors.len())
                        };
                        div()
                            .absolute()
                            .occlude()
                            .top(px(12.))
                            .left(px(12.))
                            .w(px(305.))
                            .max_h(px(440.))
                            .bg(rgb(t.surface))
                            .border_1()
                            .border_color(rgb(t.line))
                            .rounded(px(10.))
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_start()
                                    .justify_between()
                                    .gap_2()
                                    .child(heading(node.label.clone(), 14., t).flex_1())
                                    .child(
                                        quiet_button("map-clear", "", Some("close"), t).on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.map.selected = None;
                                                if this.map_focus.take().is_some() {
                                                    this.update_map_visibility();
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                            .when(!node.authors.is_empty(), |card| {
                                card.child(text(node.authors.clone(), 12., t.muted))
                            })
                            .child(text(count, 12., t.muted))
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        button(
                                            "map-open",
                                            if paper_mode {
                                                "View paper"
                                            } else {
                                                "View papers"
                                            },
                                            Some("arrow"),
                                            t,
                                            true,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| this.map_open(cx))),
                                    )
                                    .when(paper_mode, |row| {
                                        row.child(
                                            quiet_button(
                                                "map-explore",
                                                "Explore",
                                                Some("graph"),
                                                t,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.related_seed =
                                                        Some(id_for_explore.clone());
                                                    this.related_connection = "related".into();
                                                    this.map_browse = false;
                                                    this.map_connections = false;
                                                    this.map = MapData {
                                                        kind: "Related".into(),
                                                        zoom: 1.,
                                                        ..Default::default()
                                                    };
                                                    this.map_query.clear();
                                                    this.map_search.update(cx, |input, cx| {
                                                        input.set_value("", cx)
                                                    });
                                                    this.load_related_map(cx);
                                                }),
                                            ),
                                        )
                                    }),
                            )
                            .when(!neighbors.is_empty(), |card| {
                                card.child(
                                    quiet_button(
                                        "map-focus",
                                        if self.map_focus.is_some() {
                                            "Show full map"
                                        } else {
                                            "Focus connections"
                                        },
                                        Some("graph"),
                                        t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.map_focus = if this.map_focus.is_some() {
                                                None
                                            } else {
                                                Some(i)
                                            };
                                            this.map_page = 0;
                                            this.update_map_visibility();
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    quiet_button(
                                        "map-connections",
                                        if self.map_connections {
                                            "Hide connections"
                                        } else {
                                            "Connections"
                                        },
                                        Some("contents"),
                                        t,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.map_connections = !this.map_connections;
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                            .when(self.map_connections, |card| {
                                card.child(
                                    div()
                                        .id("map-connections-scroll")
                                        .min_h_0()
                                        .flex_1()
                                        .overflow_y_scroll()
                                        .children(neighbors.into_iter().map(|edge_index| {
                                            let edge = &self.map.edges[edge_index];
                                            let outgoing = edge.from == i;
                                            let peer = if outgoing { edge.to } else { edge.from };
                                            let label = self.map.nodes[peer].label.clone();
                                            let detail = if !paper_mode {
                                                format!("{} shared papers", edge.count)
                                            } else if edge.openalex.is_some() {
                                                if outgoing {
                                                    "Cites · OpenAlex".into()
                                                } else {
                                                    "Cited by · OpenAlex".into()
                                                }
                                            } else if edge.source.is_some() {
                                                if outgoing {
                                                    "Mentions · PDF".into()
                                                } else {
                                                    "Mentioned by · PDF".into()
                                                }
                                            } else {
                                                edge.reason.clone()
                                            };
                                            div()
                                                .border_b_1()
                                                .border_color(rgb(t.line))
                                                .pb_2()
                                                .child(
                                                    quiet_button(
                                                        ("map-peer", edge_index),
                                                        label,
                                                        None,
                                                        t,
                                                    )
                                                    .w_full()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.map_select(peer, true, cx)
                                                    })),
                                                )
                                                .child(text(detail, 12., t.muted))
                                                .children(edge.source.clone().map(
                                                    |(attachment, page)| {
                                                        quiet_button(
                                                            ("map-source", edge_index),
                                                            format!("Open PDF page {page}"),
                                                            Some("paper"),
                                                            t,
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.open_pdf(
                                                                    Some(attachment.clone()),
                                                                    Some(page),
                                                                    cx,
                                                                )
                                                            },
                                                        ))
                                                    },
                                                ))
                                                .children(
                                                    edge.openalex
                                                        .clone()
                                                        .and_then(|id| {
                                                            crate::openalex::work_url(&id).ok()
                                                        })
                                                        .map(|url| {
                                                            quiet_button(
                                                                ("map-openalex", edge_index),
                                                                "Open source in OpenAlex",
                                                                Some("link"),
                                                                t,
                                                            )
                                                            .on_click(cx.listener(
                                                                move |_, _, _, cx| {
                                                                    cx.open_url(&url)
                                                                },
                                                            ))
                                                        }),
                                                )
                                        })),
                                )
                            })
                    }))
                    .children(
                        self.map
                            .hovered
                            .filter(|index| self.map.selected != Some(*index) && !self.map_browse)
                            .and_then(|index| self.map.nodes.get(index))
                            .map(|node| {
                                div()
                                    .absolute()
                                    .bottom(px(14.))
                                    .left(px(14.))
                                    .max_w(px(400.))
                                    .rounded(px(7.))
                                    .bg(rgb(t.surface))
                                    .border_1()
                                    .border_color(rgb(t.line))
                                    .px_3()
                                    .py_2()
                                    .child(text(node.label.clone(), 13., t.ink))
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(text(
                        format!(
                            "{filtered} of {} {} · {} connections",
                            self.map.nodes.len(),
                            if paper_mode { "papers" } else { "groups" },
                            self.map.visible_edges
                        ),
                        12.,
                        t.muted,
                    ))
                    .child(text(
                        "Scroll to zoom · Drag to pan or move nodes",
                        12.,
                        t.muted,
                    )),
            )
    }
    fn load_statistics(&mut self, cx: &mut Context<Self>) {
        self.stats = None;
        let mut summary = StatsSummary::default();
        for paper in &self.catalog.references {
            if matches!(paper.kind.as_str(), "note" | "attachment")
                || self
                    .stats_folder
                    .as_ref()
                    .is_some_and(|id| !paper.collections.contains(id))
            {
                continue;
            }
            summary.total += 1;
            summary.pdf += usize::from(has_pdf(paper));
            let published = year(paper);
            if published > 0 {
                *summary.decades.entry(published / 10 * 10).or_default() += 1;
            } else {
                summary.unknown += 1;
            }
        }
        self.stats_summary = summary;
        let library = self.library.clone();
        let scope = self.stats_folder.clone();
        let expected = scope.clone();
        let task = cx.background_spawn(async move {
            let authors = library
                .all_research_groups("author", None, scope.as_deref())
                .map_err(|error| error.to_string())?;
            let topics = library
                .research_groups("topic", None, scope.as_deref())
                .map_err(|error| error.to_string())?;
            Ok::<_, String>(json!({"authors":authors,"topics":topics}))
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                if this.stats_folder == expected {
                    this.stats = Some(match result {
                        Ok(value) => value,
                        Err(error) => json!({"error":error}),
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn stats_open_group(&mut self, kind: &str, key: String, label: String, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let scope = self.stats_folder.clone();
        let kind = kind.to_owned();
        let task = cx.background_spawn(async move {
            library
                .research_group_papers(
                    &ResearchGroupRef {
                        kind: &kind,
                        key: &key,
                    },
                    scope.as_deref(),
                )
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |entity, cx| {
            let result = task.await;
            let _ = entity.update(cx, |this, cx| {
                if this.view != View::Statistics {
                    return;
                }
                match result {
                    Ok(ids) => {
                        this.view = View::Library;
                        this.folder = this.stats_folder.clone();
                        this.group = Some(ids.into_iter().collect());
                        this.group_label = Some(label);
                        this.filter = Filter::All;
                        this.selection.clear();
                        this.anchor = None;
                        this.query.clear();
                        this.search_pdf = false;
                        this.search.update(cx, |input, cx| input.set_value("", cx));
                        this.filter();
                        this.request_thumbnail(cx);
                    }
                    Err(error) => this.status = error,
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn stats_ranking(
        &self,
        title: &str,
        kind: &'static str,
        rows: &[Value],
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme();
        let max = rows
            .first()
            .and_then(|row| row["paper_count"].as_u64())
            .unwrap_or(1)
            .max(1) as f32;
        div()
            .flex_1()
            .min_w_0()
            .child(heading(title.to_owned(), 17., t))
            .children(rows.iter().take(6).enumerate().filter_map(|(i, row)| {
                let label = row["label"].as_str()?.to_owned();
                let key = row["key"].as_str()?.to_owned();
                let count = row["paper_count"].as_u64()?;
                let open_label = label.clone();
                Some(
                    div()
                        .id((kind, i))
                        .mt_1()
                        .p_2()
                        .rounded(px(7.))
                        .cursor_pointer()
                        .hover(move |node| node.bg(rgb(t.hover)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .child(text(label, 13., t.ink).min_w_0().truncate())
                                .child(text(grouped_count(count as usize), 12., t.muted)),
                        )
                        .child(
                            div()
                                .mt_2()
                                .h(px(6.))
                                .w_full()
                                .bg(rgb(t.inset))
                                .rounded_full()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(count as f32 / max))
                                        .bg(rgb(t.accent))
                                        .rounded_full(),
                                ),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.stats_open_group(kind, key.clone(), open_label.clone(), cx)
                        })),
                )
            }))
            .when(rows.is_empty(), |node| {
                node.child(text("No matching groups.", 13., t.muted).mt_3())
            })
    }
    fn statistics(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.theme();
        let StatsSummary { total, pdf, unknown, ref decades } = self.stats_summary;
        let max = decades.values().copied().max().unwrap_or(1) as f32;
        let authors = self
            .stats
            .as_ref()
            .and_then(|value| value["authors"].as_array())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let topics = self
            .stats
            .as_ref()
            .and_then(|value| value["topics"].as_array())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let scope = self
            .stats_folder
            .as_ref()
            .and_then(|id| {
                self.catalog
                    .collections
                    .iter()
                    .find(|folder| &folder.id == id)
            })
            .map(|folder| folder.name.clone())
            .unwrap_or_else(|| "Entire library".into());
        div()
            .id("statistics")
            .size_full()
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .gap_6()
            .child(div().flex().justify_end().child(
                button("stats-scope", scope, Some("folder"), t, false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.make_form(
                            FormKind::StatsScope,
                            "Statistics scope",
                            vec![],
                            "Choose a folder or the entire library.".into(),
                            window,
                            cx,
                        )
                    },
                )),
            ))
            .child(
                div().flex().gap_5().children(
                    [
                        ("References", grouped_count(total), "In selected scope".to_owned()),
                        (
                            "Authors",
                            if self.stats.is_none() { "…".into() } else { grouped_count(authors.len()) },
                            "Distinct author names".into(),
                        ),
                        ("PDF coverage",
                            if total == 0 { "—".into() } else { format!("{:.1}%", pdf as f32 / total as f32 * 100.) },
                            format!("{} available · {} missing", grouped_count(pdf), grouped_count(total.saturating_sub(pdf)))),
                    ]
                    .into_iter()
                    .map(|(label, count, detail)| {
                        div()
                            .flex_1().min_w_0()
                            .border_b_1().border_color(rgb(t.line)).pb_4()
                            .child(text(label, 13., t.muted))
                            .child(heading(count, 32., t).mt_2())
                            .child(text(detail, 12., t.muted).mt_1())
                            .when(label == "PDF coverage" && total > 0, |node| {
                                node.child(div().mt_3().w_full().h(px(5.)).rounded_full().bg(rgb(t.inset))
                                    .child(div().h_full().w(gpui::relative(pdf as f32 / total as f32))
                                        .rounded_full().bg(rgb(t.accent))))
                            })
                    }),
                ),
            )
            .child(
                div()
                    .child(heading("Publications by decade", 17., t))
                    .child(text(format!("{} dated · {} without a publication year", grouped_count(total.saturating_sub(unknown)), grouped_count(unknown)), 12., t.muted).mt_1())
                    .when(decades.is_empty(), |node| {
                        node.child(text("No publication years recorded.", 13., t.muted).mt_3())
                    })
                    .child(div().mt_3().flex().flex_col().gap_2().children(
                        decades.iter().map(|(&decade, &n)| {
                            div().flex().items_center().gap_3()
                                .child(text(format!("{decade}s"), 13., t.muted).w(px(52.)))
                                .child(div().flex_1().h(px(12.)).rounded(px(3.)).bg(rgb(t.inset))
                                    .child(div().h_full().w(gpui::relative(n as f32 / max)).rounded(px(3.)).bg(rgb(t.accent))))
                                .child(text(grouped_count(n), 13., t.ink).w(px(58.)).text_right())
                        })
                    )),
            )
            .when(self.stats.is_none(), |node| {
                node.child(text("Finding authors and topics…", 13., t.muted))
            })
            .when(
                self.stats
                    .as_ref()
                    .is_some_and(|value| value["error"].is_string()),
                |node| {
                    node.child(text(
                        self.stats.as_ref().unwrap()["error"]
                            .as_str()
                            .unwrap_or("Statistics unavailable."),
                        13.,
                        t.danger,
                    ))
                    .child(
                        button("stats-retry", "Retry", Some("rotate"), t, false)
                            .on_click(cx.listener(|this, _, _, cx| this.load_statistics(cx))),
                    )
                },
            )
            .when(
                self.stats
                    .as_ref()
                    .is_some_and(|value| value["authors"].is_array()),
                |node| {
                    node.child(
                        div()
                            .flex()
                            .gap_6()
                            .child(self.stats_ranking(
                                "Most represented authors",
                                "author",
                                authors,
                                cx,
                            ))
                            .child(self.stats_ranking("Recurring topics", "topic", topics, cx)),
                    )
                },
            )
    }
    fn export_project(&mut self, id: i64, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose project export folder".into()),
        });
        let directory = self.directory.clone();
        let linked = self.linked_bibtex.clone();
        cx.spawn(async move|entity,cx|{
            let Ok(Ok(Some(paths)))=prompt.await else{return;};
            let Some(parent)=paths.into_iter().next() else{return;};
            let _=entity.update(cx,|this,cx|this.launch_task("Exporting research project…",cx,move|library|{
                let research=library.research().map_err(|error|error.to_string())?;
                let catalog=merge_catalog(library.snapshot().map_err(|error|error.to_string())?,&research.merged);
                let project=research.projects.iter().filter_map(|project|serde_json::to_value(project).ok()).find(|project|project["id"].as_i64()==Some(id)).ok_or("Project unavailable.")?;
                let title=project["name"].as_str().unwrap_or("Research project").to_owned();
                let folder=project["folder"].as_str();
                let content=library.project(id).map_err(|error|error.to_string())?;
                let folder_sources=catalog.references.iter().filter(|paper|folder.is_some_and(|folder|paper.collections.iter().any(|id|id==folder))).collect::<Vec<_>>();
                let publication_urls=catalog.references.iter().filter_map(|paper|{
                    let url=url::Url::parse(paper.fields.get("url")?).ok()?;
                    (matches!(url.scheme(),"http"|"https")&&url.username().is_empty()&&url.password().is_none()).then(||(paper.id.clone(),url.to_string()))
                }).collect::<BTreeMap<_,_>>();
                let library_id=prometheia_library::AgentLibrary::source_library_id(&directory).map_err(|error|error.to_string())?;
                let keys=linked.lock().map_err(|_|"Linked bibliography unavailable.".to_owned())?.keys(&library)?;
                let report:Value=crate::logic::call("project-export",json!({"title":title,"content":content,"references":catalog.references,"folderSources":folder_sources,"aliases":research.merged,"keys":keys,"libraryId":library_id,"publicationUrls":publication_urls}))?;
                let markdown=report["markdown"].as_str().ok_or("Project export has no Markdown.")?.to_owned();
                let bibliography=report["bibliography"].as_str().ok_or("Project export has no bibliography.")?.to_owned();
                let figures=serde_json::from_value(report["figures"].clone()).map_err(|error|error.to_string())?;
                execute(library,ResearchAction::ExportProject{parent,project:id,title,markdown,bibliography,figures}).map_err(|error|error.to_string())?;
                Ok("Research project exported.".into())
            }));
        }).detach();
    }

    fn open_proposal(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(proposal) = self
            .library
            .project_proposals()
            .ok()
            .and_then(|proposals| proposals.into_iter().find(|proposal| proposal.id == id))
        else {
            self.status = "Proposal no longer exists.".into();
            cx.notify();
            return;
        };
        let draft = proposal.draft;
        let mut fields = vec![("Name", draft.name.clone())];
        if let Some(rename) = draft.rename_to.as_ref() {
            fields.push(("Rename to", rename.clone()));
        }
        let theme = self.theme();
        let evidence_fields = draft
            .evidence
            .iter()
            .map(|row| {
                [&row.method, &row.sample, &row.finding, &row.limitation]
                    .into_iter()
                    .map(|text| {
                        cx.new(|cx| {
                            let mut input = TextInput::new(cx, "", text);
                            input.background = theme.surface;
                            input.foreground = theme.ink;
                            input.muted = theme.muted;
                            input
                        })
                    })
                    .collect()
            })
            .collect();
        self.proposal_selection = Some(ProposalSelection {
            papers: draft.paper_ids.iter().cloned().collect(),
            searches: (0..draft.searches.len()).collect(),
            evidence: (0..draft.evidence.len()).collect(),
            removals: BTreeSet::new(),
            rename: false,
            move_papers: false,
            fields: evidence_fields,
            draft,
        });
        self.make_form(
            FormKind::Proposal(id),
            "Review agent proposal",
            fields,
            "Review the selected changes and edit evidence before applying.".into(),
            window,
            cx,
        );
    }

    fn proposal_review(
        &self,
        id: &str,
        selection: &ProposalSelection,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme();
        let id = id.to_owned();
        let draft = &selection.draft;
        let paper_title = |id: &str| {
            self.catalog
                .references
                .iter()
                .find(|paper| paper.id == id)
                .map(|paper| paper.title.clone())
                .unwrap_or_else(|| id.to_owned())
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(draft.rename_to.is_some(), |node| {
                node.child(
                    div()
                        .id("proposal-rename")
                        .flex()
                        .items_center()
                        .gap_3()
                        .cursor_pointer()
                        .child(toggle(selection.rename, t))
                        .child(text("Apply proposed rename", 13., t.ink))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(selection) = this.proposal_selection.as_mut() {
                                selection.rename = !selection.rename;
                            }
                            cx.notify();
                        })),
                )
            })
            .when(draft.move_from.is_some(), |node| {
                node.child(
                    div()
                        .id("proposal-move")
                        .flex()
                        .items_center()
                        .gap_3()
                        .cursor_pointer()
                        .child(toggle(selection.move_papers, t))
                        .child(text(
                            "Move selected papers from their source folder",
                            13.,
                            t.ink,
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(selection) = this.proposal_selection.as_mut() {
                                selection.move_papers = !selection.move_papers;
                            }
                            cx.notify();
                        })),
                )
            })
            .when(!draft.paper_ids.is_empty(), |node| {
                node.child(heading("Papers", 14., t))
            })
            .children(draft.paper_ids.iter().enumerate().map(|(index, paper)| {
                let paper = paper.clone();
                div()
                    .id(("proposal-paper", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .child(toggle(selection.papers.contains(&paper), t))
                    .child(text(paper_title(&paper), 13., t.ink))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(selection) = this.proposal_selection.as_mut() {
                            if !selection.papers.remove(&paper) {
                                selection.papers.insert(paper.clone());
                            }
                        }
                        cx.notify();
                    }))
            }))
            .when(!draft.remove_paper_ids.is_empty(), |node| {
                node.child(heading("Remove folder memberships", 14., t))
            })
            .children(
                draft
                    .remove_paper_ids
                    .iter()
                    .enumerate()
                    .map(|(index, paper)| {
                        let paper = paper.clone();
                        div()
                            .id(("proposal-remove", index))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .child(toggle(selection.removals.contains(&paper), t))
                            .child(text(paper_title(&paper), 13., t.ink))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(selection) = this.proposal_selection.as_mut() {
                                    if !selection.removals.remove(&paper) {
                                        selection.removals.insert(paper.clone());
                                    }
                                }
                                cx.notify();
                            }))
                    }),
            )
            .when(!draft.searches.is_empty(), |node| {
                node.child(heading("Saved searches", 14., t))
            })
            .children(draft.searches.iter().enumerate().map(|(index, search)| {
                div()
                    .id(("proposal-search", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .child(toggle(selection.searches.contains(&index), t))
                    .child(text(
                        format!("{} · {}", search.name, search.query),
                        13.,
                        t.ink,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(selection) = this.proposal_selection.as_mut() {
                            if !selection.searches.remove(&index) {
                                selection.searches.insert(index);
                            }
                        }
                        cx.notify();
                    }))
            }))
            .when(!draft.evidence.is_empty(), |node| {
                node.child(heading("Evidence", 14., t))
            })
            .children(draft.evidence.iter().enumerate().map(|(index, row)| {
                let attachment = row.attachment.clone();
                let page = row.page as usize;
                div()
                    .border_1()
                    .border_color(rgb(t.line))
                    .rounded(px(8.))
                    .p_3()
                    .child(
                        div()
                            .id(("proposal-evidence", index))
                            .flex()
                            .gap_2()
                            .items_center()
                            .cursor_pointer()
                            .child(toggle(selection.evidence.contains(&index), t))
                            .child(text(
                                format!("Include evidence · PDF p. {page}"),
                                13.,
                                t.ink,
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(selection) = this.proposal_selection.as_mut() {
                                    if !selection.evidence.remove(&index) {
                                        selection.evidence.insert(index);
                                    }
                                }
                                cx.notify();
                            })),
                    )
                    .child(text(row.quote.clone(), 13., t.muted).mt_2())
                    .child(
                        quiet_button(
                            ("proposal-evidence-open", index),
                            "Open source",
                            Some("paper"),
                            t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.suspended_proposal = this.dialog.take();
                            this.open_pdf(Some(attachment.clone()), Some(page), cx);
                        })),
                    )
                    .children(
                        ["Method", "Sample", "Finding", "Limitation"]
                            .into_iter()
                            .zip(&selection.fields[index])
                            .map(|(label, input)| {
                                div().mt_2().child(text(label, 12., t.muted)).child(
                                    div()
                                        .border_1()
                                        .border_color(rgb(t.line))
                                        .rounded(px(6.))
                                        .h(px(36.))
                                        .px_2()
                                        .flex()
                                        .items_center()
                                        .child(input.clone()),
                                )
                            }),
                    )
            }))
            .child(
                button("dismiss-proposal", "Dismiss proposal", None, t, false).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let id = id.clone();
                        this.launch_task("Dismissing proposal…", cx, move |library| {
                            library
                                .dismiss_project_proposal(&id)
                                .map_err(|error| error.to_string())?;
                            Ok("Proposal dismissed.".into())
                        });
                    }),
                ),
            )
    }

    fn clip_preview(&self, id: i64, encoded: &str) -> Option<Arc<gpui::RenderImage>> {
        if encoded.is_empty() {
            return None;
        }
        if let Some(image) = self.clip_previews.borrow().get(&id) {
            return Some(image.clone());
        }
        let bytes = crate::clip_image::decode_image(encoded).ok()?;
        let mut reader =
            image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let mut buffer = reader.decode().ok()?.thumbnail(600, 300).into_rgba8();
        for pixel in buffer.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        let image = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(buffer)]));
        let mut cache = self.clip_previews.borrow_mut();
        if cache.len() >= 32 {
            cache.clear();
        }
        cache.insert(id, image.clone());
        Some(image)
    }

    fn projects(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        let project_rows = self
            .research
            .projects
            .iter()
            .filter_map(|p| serde_json::to_value(p).ok())
            .collect::<Vec<_>>();
        let current = self
            .project
            .and_then(|id| project_rows.iter().find(|p| p["id"].as_i64() == Some(id)));
        let proposals = self.library.project_proposals().unwrap_or_default();
        div()
            .size_full()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("Research projects", 24., t))
                    .child(
                        button("project-new", "New project", Some("plus"), t, true).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.make_form(
                                    FormKind::Project(None),
                                    "New project",
                                    vec![("Name", String::new())],
                                    String::new(),
                                    window,
                                    cx,
                                )
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_5()
                    .child(
                        div()
                            .id("project-list")
                            .w(px(265.))
                            .flex_none()
                            .overflow_y_scroll()
                            .children(project_rows.iter().enumerate().filter_map(|(i, p)| {
                                let id = p["id"].as_i64()?;
                                let name = p["name"].as_str()?.to_owned();
                                Some(
                                    div()
                                        .id(("project", i))
                                        .w_full()
                                        .h(px(45.))
                                        .px_3()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .rounded(px(8.))
                                        .cursor_pointer()
                                        .when(self.project == Some(id), |n| n.bg(rgb(t.tint)))
                                        .hover(move |n| n.bg(rgb(t.hover)))
                                        .child(icon("folder", t.muted))
                                        .child(div().truncate().child(name))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.project = Some(id);
                                            cx.notify();
                                        }))
                                        .on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(
                                                move |this, event: &MouseDownEvent, _, cx| {
                                                    this.menu = Some(Menu {
                                                        x: f32::from(event.position.x),
                                                        y: f32::from(event.position.y),
                                                        kind: MenuKind::Project(id),
                                                    });
                                                    cx.notify();
                                                },
                                            ),
                                        ),
                                )
                            }))
                            .when(!proposals.is_empty(), |node| {
                                node.child(div().mt_5().child(heading("Agent proposals", 14., t)))
                                    .children(proposals.into_iter().enumerate().map(|(i, p)| {
                                        let id = p.id.clone();
                                        let name = p.draft.name.clone();
                                        quiet_button(("proposal", i), name, Some("check"), t)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.open_proposal(id.clone(),window,cx)
                                            }))
                                    }))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .border_l_1()
                            .border_color(rgb(t.line))
                            .pl_6()
                            .children(current.map(|project| {
                                let id = project["id"].as_i64().unwrap_or_default();
                                let name = project["name"].as_str().unwrap_or("Project").to_owned();
                                let folder = project["folder"].as_str().map(str::to_owned);
                                let content = self.library.project(id).ok();
                                div()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(heading(name.clone(), 23., t))
                                            .child(
                                                quiet_button(
                                                    "project-rename",
                                                    "Rename",
                                                    Some("edit"),
                                                    t,
                                                )
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.make_form(
                                                            FormKind::Project(Some(id)),
                                                            "Rename project",
                                                            vec![("Name", name.clone())],
                                                            String::new(),
                                                            window,
                                                            cx,
                                                        )
                                                    },
                                                )),
                                            ),
                                    )
                                    .child(
                                        text(
                                            folder
                                                .as_ref()
                                                .and_then(|id| {
                                                    self.catalog
                                                        .collections
                                                        .iter()
                                                        .find(|f| &f.id == id)
                                                        .map(|f| f.name.clone())
                                                })
                                                .unwrap_or_else(|| "No linked folder".into()),
                                            13.,
                                            t.muted,
                                        )
                                        .mt_3(),
                                    )
                                    .child(div().flex().gap_2().mt_3()
                                        .child(button("project-folder","Link folder",Some("folder"),t,false).on_click(cx.listener(move|this,_,window,cx|this.make_form(FormKind::ProjectFolder(id),"Link project folder",vec![],"Choose a folder containing the project's source papers.".into(),window,cx))))
                                        .child(button("project-export","Export project",Some("import"),t,false).on_click(cx.listener(move|this,_,_,cx|this.export_project(id,cx)))))
                                    .child(heading("Evidence", 17., t).mt_6())
                                    .children(
                                        content.as_ref().into_iter().flat_map(|p| &p.evidence).map(
                                            |(row_id, e)| {
                                                let row_id=*row_id;
                                                let attachment=e.source.attachment.clone();
                                                let edit_attachment=attachment.clone();
                                                let page=e.source.page as usize;
                                                let fields=vec![("Method",e.method.clone()),("Sample",e.sample.clone()),("Finding",e.finding.clone()),("Limitation",e.limitation.clone())];
                                                div()
                                                    .mt_3()
                                                    .border_b_1()
                                                    .border_color(rgb(t.line))
                                                    .pb_3()
                                                    .child(heading(e.finding.clone(), 14., t))
                                                    .child(text(
                                                        format!(
                                                            "Page {} · {}",
                                                            e.source.page, e.method
                                                        ),
                                                        12.,
                                                        t.muted,
                                                    ))
                                                    .child(div().flex().gap_1()
                                                        .child(quiet_button(("evidence-open",row_id as u64),"Open source",Some("paper"),t).on_click(cx.listener(move|this,_,_,cx|this.open_pdf(Some(attachment.clone()),Some(page),cx))))
                                                        .child(quiet_button(("evidence-edit",row_id as u64),"Edit",Some("edit"),t).on_click(cx.listener(move|this,_,window,cx|this.make_form(FormKind::ProjectEvidence(edit_attachment.clone(),page,Some((id,row_id))),"Edit evidence",fields.clone(),String::new(),window,cx))))
                                                        .child(quiet_button(("evidence-remove",row_id as u64),"Remove",Some("trash"),t).on_click(cx.listener(move|this,_,window,cx|this.make_form(FormKind::DeleteProjectItem(id,row_id,false),"Remove evidence",vec![],"Remove this evidence row?".into(),window,cx)))))
                                            },
                                        ),
                                    )
                                    .child(heading("Clips", 17., t).mt_6())
                                    .children(content.into_iter().flat_map(|p| p.clips).map(
                                        |(clip_id, clip)| {
                                            let attachment=clip.source.attachment.clone();
                                            let page=clip.source.page as usize;
                                            let rects=clip.rects.clone();
                                            let preview=self.clip_preview(clip_id,&clip.image);
                                            div()
                                                .mt_3()
                                                .bg(rgb(t.warm))
                                                .rounded(px(8.))
                                                .p_3()
                                                .children(preview.map(|image|img(ImageSource::Render(image)).w_full().h(px(175.)).object_fit(gpui::ObjectFit::Contain)))
                                                .child(text(clip.text, 13., t.ink))
                                                .child(div().flex().gap_1()
                                                    .child(quiet_button(("clip-open",clip_id as u64),"Open source",Some("paper"),t).on_click(cx.listener(move|this,_,_,cx|{this.open_pdf(Some(attachment.clone()),Some(page),cx);this.source_highlight=Some((attachment.clone(),page,rects.clone()));})))
                                                    .child(quiet_button(("clip-remove",clip_id as u64),"Remove",Some("trash"),t).on_click(cx.listener(move|this,_,window,cx|this.make_form(FormKind::DeleteProjectItem(id,clip_id,true),"Remove clip",vec![],"Remove this clip?".into(),window,cx)))))
                                        },
                                    ))
                            }))
                            .when(current.is_none(), |node| {
                                node.child(
                                    div()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(text(
                                            "Choose or create a research project.",
                                            14.,
                                            t.muted,
                                        )),
                                )
                            }),
                    ),
            )
    }

    fn set_renderer(&mut self, renderer: Renderer, cx: &mut Context<Self>) {
        if self.preferences.renderer == renderer {
            return;
        }
        self.preferences.renderer = renderer;
        self.preferences.save(&self.directory);
        self.thumbnail = None;
        self.thumbnail_pending = None;
        self.recent_thumbnail = None;
        self.recent_thumbnail_pending = None;
        for tab in &mut self.reader_tabs {
            tab.revision += 1;
            tab.images.clear();
            tab.errors.clear();
            tab.pending.clear();
        }
        self.selected_words = None;
        self.selected_region = None;
        self.request_thumbnail(cx);
        self.request_recent_thumbnail(cx);
        cx.notify();
    }

    fn settings(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = self.theme();
        div()
            .id("settings-page")
            .size_full()
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .gap_5()
            .child(heading("Settings", 24., t))
            .child(
                div()
                    .max_w(px(720.))
                    .child(heading("Appearance", 16., t))
                    .child(
                        div().mt_3().flex().gap_3().children(
                            [Appearance::Light, Appearance::Dark, Appearance::Sepia]
                                .into_iter()
                                .map(|appearance| {
                                    let palette = appearance.theme();
                                    div()
                                        .id(appearance.name())
                                        .flex_1()
                                        .rounded(px(10.))
                                        .border_1()
                                        .border_color(rgb(
                                            if self.preferences.appearance == appearance {
                                                t.accent
                                            } else {
                                                t.line
                                            },
                                        ))
                                        .p_3()
                                        .cursor_pointer()
                                        .child(
                                            div()
                                                .h(px(70.))
                                                .rounded(px(7.))
                                                .bg(rgb(palette.surface))
                                                .flex()
                                                .overflow_hidden()
                                                .child(div().w(px(35.)).bg(rgb(palette.sidebar)))
                                                .child(
                                                    div()
                                                        .p_2()
                                                        .flex_1()
                                                        .child(
                                                            div()
                                                                .h(px(7.))
                                                                .w(px(43.))
                                                                .rounded(px(3.))
                                                                .bg(rgb(palette.tint)),
                                                        )
                                                        .child(
                                                            div()
                                                                .mt_2()
                                                                .h(px(6.))
                                                                .w_full()
                                                                .bg(rgb(palette.line)),
                                                        )
                                                        .child(
                                                            div()
                                                                .mt_1()
                                                                .h(px(6.))
                                                                .w_full()
                                                                .bg(rgb(palette.line)),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            text(appearance.name(), 13., t.ink)
                                                .mt_3()
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.preferences.appearance = appearance;
                                            this.preferences.save(&this.directory);
                                            this.apply_theme(cx);
                                            cx.notify();
                                        }))
                                }),
                        ),
                    ),
            )
            .child(rule(t))
            .child(heading("PDF renderer",17.,t))
            .child(div().flex().gap_2().children([Renderer::Pdfium,Renderer::Hayro].into_iter().map(|renderer|{
                button(renderer.name(),renderer.name(),None,t,self.preferences.renderer==renderer).on_click(cx.listener(move|this,_,_,cx|this.set_renderer(renderer,cx)))
            })))
            .child(text("Hayro is an experimental Rust rasterizer. PDFium supplies text geometry and links and is used as a fallback for unsupported pages.",12.,t.muted))
            .child(rule(t))
            .child(
                div()
                    .max_w(px(720.))
                    .child(heading("Agent access", 16., t))
                    .child(
                        text(
                            "Connect Codex or Claude to selected collections through local MCP.",
                            13.,
                            t.muted,
                        )
                        .mt_2(),
                    )
                    .child(
                        button(
                            "agent-settings",
                            "Manage agent access",
                            Some("link"),
                            t,
                            false,
                        )
                        .mt_3()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.refresh_settings(cx);
                            this.make_form(
                                FormKind::AgentAccess,
                                "Agent access",
                                vec![],
                                String::new(),
                                window,
                                cx,
                            );
                        })),
                    ),
            )
            .child(rule(t))
            .child(
                div()
                    .max_w(px(720.))
                    .child(heading("Sync & backup", 16., t))
                    .child(
                        text(
                            if self.settings_sync["target"].is_null() {
                                "Connect your own storage."
                            } else {
                                "Storage connected."
                            },
                            13.,
                            t.muted,
                        )
                        .mt_2(),
                    )
                    .child(
                        div()
                            .mt_3()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                button("sync-folder", "Local folder", Some("folder"), t, false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.choose_files("sync", window, cx)
                                    })),
                            )
                            .children(
                                [
                                    ("drive", "Google Drive"),
                                    ("dropbox", "Dropbox"),
                                    ("onedrive", "OneDrive"),
                                    ("webdav", "WebDAV"),
                                ]
                                .into_iter()
                                .map(|(provider, label)| {
                                    button(provider, label, Some("cloud"), t, false).on_click(
                                        cx.listener(move |this, _, window, cx| {
                                            let mut fields = vec![
                                                ("Provider", provider.into()),
                                                ("Remote folder", "Prometheia".into()),
                                            ];
                                            if provider == "webdav" {
                                                fields.extend([
                                                    ("URL", String::new()),
                                                    ("Username", String::new()),
                                                    ("Password", String::new()),
                                                    ("Vendor", "other".into()),
                                                ]);
                                            } else if provider=="drive"&&!prometheia_library::cloud::has_google_client(){
                                                fields.extend([("Client ID",String::new()),("Client secret",String::new())]);
                                            } else if provider=="drive" {
                                                fields.retain(|(label,_)|*label!="Remote folder");
                                            }
                                            this.make_form(
                                                FormKind::Cloud,
                                                "Connect storage",
                                                fields,
                                                "Use your existing storage provider.".into(),
                                                window,
                                                cx,
                                            );
                                        }),
                                    )
                                }),
                            )
                            .child(
                                button("sync-now", "Sync now", Some("rotate"), t, true).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.begin_sync(BTreeMap::new(),true,cx)
                                    }),
                                ),
                            )
                            .child(
                                button("create-backup", "Create backup", Some("folder"), t, false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.choose_files("backup", window, cx)
                                    })),
                            ),
                    ),
            )
            .child(rule(t))
            .when(!self.settings_sync["target"].is_null(),|node|node.child(div().flex().gap_2().flex_wrap()
                .child(button("automatic-sync",if self.settings_sync["automatic"].as_bool()==Some(true){"Automatic sync on"}else{"Automatic sync off"},None,t,false).on_click(cx.listener(|this,_,_,cx|this.configure_automatic_sync(cx))))
                .child(button("disconnect-sync","Disconnect",Some("close"),t,false).on_click(cx.listener(|this,_,window,cx|this.make_form(FormKind::DisconnectSync,"Disconnect storage",vec![],"Local papers and remote sync data will remain available.".into(),window,cx))))
                .when(self.settings_sync["issue"]["type"]=="conflicts",|node|node.child(button("review-sync","Review conflicts",None,t,true).on_click(cx.listener(|this,_,_,cx|this.review_sync(cx)))))
                .child(text(self.settings_sync["issue"]["type"].as_str().unwrap_or(""),12.,t.muted))))
            .child(div().flex().gap_2().flex_wrap()
                .child(button("verify-backup","Verify or restore backup",Some("folder"),t,false).on_click(cx.listener(|this,_,_,cx|this.select_backup(cx))))
                .child(button("open-library-folder","Open another library",Some("folder"),t,false).on_click(cx.listener(|this,_,_,cx|this.choose_library_directory(cx))))
                .when(self.restored_directory.is_some(),|node|node.child(button("open-restored-library","Open restored library",Some("folder"),t,true).on_click(cx.listener(|this,_,_,cx|{if let Some(path)=this.restored_directory.clone(){this.open_library_directory(path,cx);}})))))
            .child(self.linked_settings(cx))
            .child(rule(t))
            .child(heading("Library maintenance", 16., t))
            .child(div().flex().gap_2().flex_wrap()
                .child(button("automatic-index",if self.preferences.automatic_index {"Automatic indexing on"}else{"Automatic indexing off"},None,t,false).on_click(cx.listener(|this,_,_,cx|{this.preferences.automatic_index=!this.preferences.automatic_index;this.preferences.save(&this.directory);cx.notify();})))
                .child(button("capture-metrics",if self.preferences.capture_metrics {"Citation counts on capture"}else{"Citation counts on capture off"},None,t,false).on_click(cx.listener(|this,_,_,cx|{this.preferences.capture_metrics=!this.preferences.capture_metrics;this.preferences.save(&this.directory);cx.notify();}))))
            .when(!self.pdf_index_status.is_null(),|node|node.child(text(format!("{} of {} available PDFs indexed · {} pending · {} without text",self.pdf_index_status["indexed"],self.pdf_index_status["available"],self.pdf_index_status["pending"],self.pdf_index_status["withoutText"]),12.,t.muted)).children(self.pdf_index_status["failures"].as_array().into_iter().flatten().map(|failure|text(format!("{} · {}",failure["filename"].as_str().unwrap_or("PDF"),failure["reason"].as_str().unwrap_or("Indexing failed")),12.,t.danger))))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        button("index-pdfs", "Index PDFs", Some("search"), t, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.launch_task("Indexing library PDFs…", cx, move |l| {
                                    let pending =
                                        l.pending_pdf_index().map_err(|e| e.to_string())?;
                                    let mut total = 0;
                                    for batch in pending.chunks(12) {
                                        let result = execute(
                                            l.clone(),
                                            ResearchAction::IndexPdfBatch {
                                                attachments: batch.to_vec(),
                                            },
                                        )
                                        .map_err(|e| e.to_string())?;
                                        total += result["processed"].as_u64().unwrap_or(0);
                                    }
                                    Ok(format!("{total} PDFs processed."))
                                })
                            }),
                        ),
                    )
                    .child(
                        button("duplicates", "Find duplicates", Some("paper"), t, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.open_duplicates(cx);
                            }),
                        ),
                    )
                    .child(
                        button("missing-pdfs", "Missing PDFs", Some("paper"), t, false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.go(View::Library, cx);
                                this.filter = Filter::Missing;
                                this.filter();
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(rule(t))
            .child(text(
                format!("Native GPUI preview · {}", env!("CARGO_PKG_VERSION")),
                12.,
                t.muted,
            ))
    }
    fn modal(&self, window: &Window, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let form = self.dialog.as_ref()?;
        let t = self.theme();
        let body=div().id("dialog-scroll").flex().flex_col().gap_3().min_h_0().max_h(px((f32::from(window.viewport_size().height)-180.).max(200.))).overflow_y_scroll()
            .when(!form.message.is_empty(),|node|node.child(text(form.message.clone(),13.,t.muted).line_height(px(20.))))
            .children(form.fields.iter().map(|(label,input)|div().child(text(label.clone(),12.,t.muted).font_weight(FontWeight::MEDIUM))
                .child(div().mt_1().h(px(if input.read(cx).multiline{146.}else{38.})).border_1().border_color(rgb(t.line)).rounded(px(8.)).flex().items_center().px_2().child(input.clone()))))
            .when(matches!(form.kind,FormKind::Add|FormKind::Edit(_)|FormKind::Capture),|node|node.child(button("lookup-doi","Look up DOI",Some("search"),t,false).on_click(cx.listener(|this,_,_,cx|this.lookup_form_doi(cx))))
                .child(button("search-title","Find publication by title",Some("search"),t,false).on_click(cx.listener(|this,_,_,cx|this.search_form_title(cx))))
                .children(self.doi_candidates.iter().enumerate().filter_map(|(index,candidate)|{
                    let doi=candidate["doi"].as_str()?.to_owned();
                    let label=format!("{} · {} · {}",candidate["title"].as_str().unwrap_or(""),candidate["authors"].as_str().unwrap_or(""),candidate["year"].as_str().unwrap_or(""));
                    Some(quiet_button(("doi-candidate",index),label,Some("paper"),t).on_click(cx.listener(move|this,_,_,cx|{
                        if let Some((_,input))=this.dialog.as_ref().and_then(|form|form.fields.iter().find(|(label,_)|label=="DOI")) { input.update(cx,|field,cx| field.set_value(&doi,cx)); }
                        this.doi_candidates.clear(); this.lookup_form_doi(cx);
                    })))
                })))
            .when(matches!(form.kind,FormKind::File(_,_)|FormKind::MoveFolder(_)|FormKind::ProjectFolder(_)|FormKind::StatsScope),|node|node.child(div().flex().flex_col().gap_1()
                .children(self.catalog.collections.iter().enumerate().map(|(i,f)|{let id=f.id.clone();let picked=form.choice.as_ref()==Some(&id);
                    quiet_button(("destination",i),f.name.clone(),Some("folder"),t).w_full().when(picked,|node|node.bg(rgb(t.tint))).on_click(cx.listener(move|this,_,_,cx|{if let Some(form)=this.dialog.as_mut(){form.choice=Some(id.clone());}cx.notify();}))
                }))))
            .when(matches!(form.kind,FormKind::Import(_)),|node|match &form.kind { FormKind::Import(draft)=>node.child(self.migration_preview(draft,cx)), _=>node })
            .when(matches!(form.kind,FormKind::MoveFolder(_)|FormKind::ProjectFolder(_)|FormKind::StatsScope),|node|node.child(quiet_button("root-folder",if matches!(form.kind,FormKind::StatsScope){"Entire library"}else if matches!(form.kind,FormKind::ProjectFolder(_)){"No linked folder"}else{"Library root"},Some("folder"),t).when(form.choice.as_deref()==Some(""),|node|node.bg(rgb(t.tint))).on_click(cx.listener(|this,_,_,cx|{if let Some(form)=this.dialog.as_mut(){form.choice=Some(String::new());}cx.notify();}))))
            .when(matches!(form.kind,FormKind::ProjectClip(_,_,_,_)|FormKind::ProjectEvidence(_,_,None)),|node|node.child(heading("Project",14.,t)).children(self.research.projects.iter().enumerate().filter_map(|(index,project)|{
                let value=serde_json::to_value(project).ok()?;
                let id=value["id"].as_i64()?.to_string();
                let name=value["name"].as_str()?.to_owned();
                Some(quiet_button(("project-picker",index),name,Some("folder"),t).when(form.choice.as_ref()==Some(&id),|node|node.bg(rgb(t.tint))).on_click(cx.listener(move|this,_,_,cx|{if let Some(form)=this.dialog.as_mut(){form.choice=Some(id.clone());}cx.notify();})))
            })))
            .when(matches!(form.kind,FormKind::Capture),|node|node.child(div().id("capture-download").flex().items_center().gap_3().cursor_pointer().child(toggle(form.checked,t)).child(text("Download linked PDF",13.,t.ink)).on_click(cx.listener(|this,_,_,cx|{if let Some(form)=this.dialog.as_mut(){form.checked=!form.checked;}cx.notify();}))))
            .when(matches!(form.kind,FormKind::SyncConflicts),|node|node.child(self.sync_conflict_view(cx)))
            .when(matches!(form.kind,FormKind::CloudQuestion),|node|node.children(self.cloud_question["examples"].as_array().into_iter().flatten().enumerate().filter_map(|(index,choice)|{
                let value=choice["value"].as_str()?.to_owned();
                let label=format!("{} · {}",value,choice["help"].as_str().unwrap_or(""));
                Some(quiet_button(("cloud-choice",index),label,None,t).on_click(cx.listener(move|this,_,_,cx|{if let Some(form)=this.dialog.as_ref(){if let Some((_,input))=form.fields.first(){input.update(cx,|input,cx|input.set_value(&value,cx));}}cx.notify();})))
            })))
            .when(matches!(form.kind,FormKind::BackupReview(_,true)),|node|if let FormKind::BackupReview(path,_)=&form.kind{
                let path=path.clone();node.child(button("restore-empty","Restore into current empty library",None,t,false).on_click(cx.listener(move|this,_,_,cx|{
                    let path=path.clone();this.launch_task("Restoring backup…",cx,move|library|{let report=library.restore_backup(&path).map_err(|error|error.to_string())?;Ok(format!("Restored {} references.",report.references))});
                })))
            }else{node})
            .when(matches!(form.kind,FormKind::AgentAccess),|node|node.child(self.agent_form(cx)))
            .when(matches!(form.kind,FormKind::Citation(_)),|node|node
                .child(div().flex().gap_2().children([("apa","APA"),("harvard1","Harvard"),("vancouver","Vancouver")].into_iter().map(|(style,label)|quiet_button(style,label,None,t).when(self.preferences.citation_style==style,|node|node.bg(rgb(t.tint))).on_click(cx.listener(move|this,_,_,cx|{this.preferences.citation_style=style.into();this.preferences.save(&this.directory);cx.notify();})))))
                .child(div().bg(rgb(t.canvas)).rounded(px(8.)).p_3().child(text(self.citation_text(false).unwrap_or_else(|error|error),14.,t.ink).line_height(px(21.))))
                .child(div().flex().gap_2().flex_wrap()
                    .child(button("copy-formatted","Copy citation",Some("copy"),t,true).on_click(cx.listener(|this,_,_,cx|this.copy_citation(false,cx))))
                    .child(button("copy-inline","Copy in-text",Some("copy"),t,false).on_click(cx.listener(|this,_,_,cx|{match this.citation_text(true){Ok(text)=>{cx.write_to_clipboard(ClipboardItem::new_string(text));this.status="In-text citation copied.".into();},Err(error)=>this.status=error}cx.notify();})))
                    .child(button("copy-latex","Copy LaTeX",Some("copy"),t,false).on_click(cx.listener(|this,_,_,cx|this.copy_writing_key(true,cx))))
                    .child(button("copy-pandoc","Copy Pandoc",Some("copy"),t,false).on_click(cx.listener(|this,_,_,cx|this.copy_writing_key(false,cx))))
                    .when(self.citation_ids().len()==1,|node|node.child(button("edit-citation-key","Edit citation key",Some("edit"),t,false).on_click(cx.listener(|this,_,window,cx|{if let Some(id)=this.citation_ids().first().cloned(){this.make_form(FormKind::CitationKey(id),"Edit citation key",vec![("Citation key",String::new())],"This key is used by linked BibTeX, LaTeX and Pandoc citations.".into(),window,cx);}}))))
                    .child(button("copy-bibtex","Copy BibTeX",Some("copy"),t,false).on_click(cx.listener(|this,_,_,cx|this.copy_citation(true,cx))))
                    .child(button("export-bibtex","Export BibTeX",Some("import"),t,false).on_click(cx.listener(|this,_,_,cx|this.export_bibtex(cx))))
                    .child(button("export-csl","Export CSL JSON",Some("import"),t,false).on_click(cx.listener(|this,_,_,cx|this.export_bibliography(true,cx))))))
            .when(matches!(form.kind,FormKind::DuplicateReview(_)),|node|if let FormKind::DuplicateReview(plan)=&form.kind{node.child(self.duplicate_view(plan,cx))}else{node})
            .when(matches!(form.kind,FormKind::MergePair(_, _)),|node|if let FormKind::MergePair(left,right)=&form.kind{
                node.children([left,right].into_iter().enumerate().filter_map(|(index,id)|{
                    let paper=self.catalog.references.iter().find(|p|&p.id==id)?;
                    let id=id.clone();
                    Some(quiet_button(("merge-keeper",index),format!("{} · {} PDFs · {} notes",paper.title,paper.attachments.len(),paper.notes.len()),Some("check"),t).when(form.choice.as_ref()==Some(&id),|node|node.bg(rgb(t.tint))).on_click(cx.listener(move|this,_,_,cx|{if let Some(form)=this.dialog.as_mut(){form.choice=Some(id.clone());}cx.notify();})))
                }))
            }else{node})
            .when(matches!(form.kind,FormKind::DeleteFolder(_)),|node|node.child(text("Papers stay in the overall library. Subfolders move up one level.",13.,t.muted)))
            .when(matches!(form.kind,FormKind::DeletePapers(_)),|node|node.child(text("Delete selected references and their attachments, notes and highlights from the library?",14.,t.ink)))
            .when(matches!(form.kind,FormKind::RemovePapers(_, _)),|node|node.child(text("Remove the papers from this folder? They remain in the library.",14.,t.ink)))
            .when(matches!(form.kind,FormKind::CitingWorks),|node|node.children(self.citations["results"].as_array().into_iter().flatten().enumerate().filter_map(|(index,work)| {
                let url=crate::openalex::work_url(work["id"].as_str()?).ok()?;
                Some(div().border_b_1().border_color(rgb(t.line)).pb_2().child(heading(work["title"].as_str().unwrap_or("Untitled"),14.,t)).child(text(format!("{} · {}",work["year"].as_u64().map(|year|year.to_string()).unwrap_or_default(),work["publication"].as_str().unwrap_or("")),12.,t.muted)).child(quiet_button(("citing-work",index),"Open publication",Some("link"),t).on_click(cx.listener(move|_,_,_,cx|cx.open_url(&url)))))
            })))
            .when(matches!(form.kind,FormKind::Help),|node|node.children([("Ctrl / Cmd + K","Search library"),("Ctrl / Cmd + click","Select several papers"),("Shift + click","Select a range"),("Enter","Open PDF"),("← / →","Previous / next PDF page"),("Home / End","First / last page"),("Ctrl + / −","Zoom PDF"),("Esc","Close dialog or return to library")].into_iter().map(|(key,label)|div().flex().justify_between().gap_4().child(text(label,13.,t.ink)).child(text(key,12.,t.muted)))))
            .when(matches!(form.kind,FormKind::Proposal(_)),|node|match (&form.kind,&self.proposal_selection){(FormKind::Proposal(id),Some(selection))=>node.child(self.proposal_review(id,selection,cx)),_=>node.child(text("Proposal unavailable.",13.,t.muted))});
        let action = match &form.kind {
            FormKind::Import(_) => "Import library",
            FormKind::Bibliography(_, _) => "Import references",
            FormKind::JumpPage => "Go to page",
            FormKind::Capture => "Save paper",
            FormKind::DuplicateReview(plan) => {
                if plan.groups.is_empty() {
                    "Done"
                } else {
                    "Resolve all"
                }
            }
            FormKind::MergePair(_, _) => "Merge",
            FormKind::AgentAccess => "Save access",
            FormKind::Cloud => "Connect",
            FormKind::SyncConflicts => "Apply selected versions",
            FormKind::DisconnectSync => "Disconnect",
            FormKind::BackupReview(_, _) => "Restore as new library",
            FormKind::CloudQuestion => "Continue",
            FormKind::DeletePapers(_)
            | FormKind::DeleteFolder(_)
            | FormKind::DeleteProject(_)
            | FormKind::DeleteProjectItem(_, _, _)
            | FormKind::DeleteHighlight(_)
            | FormKind::DeleteNote(_) => "Delete",
            FormKind::RemovePapers(_, _) => "Remove",
            FormKind::File(_, _) => "File papers",
            FormKind::MoveFolder(_) => "Move folder",
            FormKind::Proposal(_) => "Apply selected changes",
            FormKind::Citation(_) | FormKind::CitingWorks | FormKind::Help => "Done",
            _ => "Save",
        };
        Some(
            div()
                .absolute()
                .occlude()
                .inset_0()
                .bg(gpui::rgba(0x171b3650))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(570.))
                        .max_w_full()
                        .bg(rgb(t.surface))
                        .rounded(px(20.))
                        .p_6()
                        .border_1()
                        .border_color(rgb(t.line))
                        .flex()
                        .flex_col()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(heading(form.title.clone(), 22., t))
                                .child(
                                    quiet_button("dialog-close", "", Some("close"), t).on_click(
                                        cx.listener(|this, _, window, cx| {
                                            this.close_form(window, cx)
                                        }),
                                    ),
                                ),
                        )
                        .child(body)
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(button("cancel", "Close", None, t, false).on_click(
                                    cx.listener(|this, _, window, cx| this.close_form(window, cx)),
                                ))
                                .child(
                                    button(
                                        "save-form",
                                        if self.busy { "Working…" } else { action },
                                        None,
                                        t,
                                        true,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.submit_form(window, cx),
                                    )),
                                ),
                        ),
                ),
        )
    }
    fn agent_form(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme();
        let Some(draft) = self.settings_agent.as_ref() else {
            return div();
        };
        div().flex().flex_col().gap_3()
            .children([(0,"Allow agent access","Read selected collections",draft.enabled),(1,"Allow note creation","Add notes to shared papers",draft.notes),(2,"Allow project proposals","Review proposals in Projects",draft.projects),(3,"Allow arXiv PDF downloads","Attach public arXiv copies to shared papers",draft.pdfs)].into_iter().map(|(index,label,desc,on)|{
                div().id(("agent-switch",index as usize)).flex().items_center().justify_between().gap_3().cursor_pointer()
                    .child(div().flex_1().child(heading(label,14.,t)).child(text(desc,12.,t.muted)))
                    .child(toggle(on,t))
                    .on_click(cx.listener(move|this,_,_,cx|{if let Some(draft)=this.settings_agent.as_mut(){match index{0=>{draft.enabled=!draft.enabled;if !draft.enabled{draft.notes=false;draft.projects=false;draft.pdfs=false;}},1 if draft.enabled=>draft.notes=!draft.notes,2 if draft.enabled=>draft.projects=!draft.projects,3 if draft.enabled=>draft.pdfs=!draft.pdfs,_=>{}}}cx.notify();}))
            }))
            .child(rule(t)).child(div().flex().items_center().justify_between().child(heading("Shared folders",14.,t))
                .child(div().flex().gap_1().child(quiet_button("share-all","Select all",None,t).on_click(cx.listener(|this,_,_,cx|{if let Some(draft)=this.settings_agent.as_mut(){draft.collections=this.catalog.collections.iter().map(|c|c.id.clone()).collect();}cx.notify();})))
                    .child(quiet_button("share-none","Unselect all",None,t).on_click(cx.listener(|this,_,_,cx|{if let Some(draft)=this.settings_agent.as_mut(){draft.collections.clear();}cx.notify();})))))
            .child(div().id("share-collections").max_h(px(180.)).overflow_y_scroll().children(self.catalog.collections.iter().enumerate().map(|(i,f)|{let id=f.id.clone();let on=draft.collections.contains(&id);div().id(("share-folder",i)).h(px(31.)).flex().items_center().gap_2().cursor_pointer()
                .child(div().size(px(16.)).rounded(px(4.)).border_1().border_color(rgb(t.line)).when(on,|n|n.bg(rgb(t.accent)).child(icon("check",0xffffff))))
                .child(text(f.name.clone(),13.,t.ink)).on_click(cx.listener(move|this,_,_,cx|{if let Some(draft)=this.settings_agent.as_mut(){if !draft.collections.remove(&id){draft.collections.insert(id.clone());}}cx.notify();}))})))
            .child(rule(t)).child(heading("MCP configuration",14.,t))
            .child(text("Connect a client to this library.",12.,t.muted))
            .child(div().flex().gap_2().children([("codex","Codex"),("claude","Claude Code")].into_iter().map(|(client,label)|button(client,label,Some("copy"),t,false).on_click(cx.listener(move|this,_,_,cx|{
                let binary=std::env::current_exe().unwrap_or_else(|_|PathBuf::from("prometheia"));
                let quote=|path:&std::path::Path| {
                    let escape = if cfg!(windows) { "''" } else { "'\"'\"'" };
                    format!("'{}'", path.to_string_lossy().replace('\'', escape))
                };
                let server = if cfg!(feature = "release-app") { "prometheia" } else { "prometheia-gpui" };
                let cmd=if client=="codex"{format!("codex mcp add {server} -- {} mcp --library {}",quote(&binary),quote(&this.directory))}else{format!("claude mcp add --transport stdio --scope user {server} -- {} mcp --library {}",quote(&binary),quote(&this.directory))};
                cx.write_to_clipboard(ClipboardItem::new_string(cmd));this.status="MCP configuration copied.".into();cx.notify();
            })))))
    }

    fn menu_actions(&self, kind: &MenuKind) -> Vec<(&'static str, &'static str)> {
        match kind {
            MenuKind::Paper => vec![
                ("Read paper", "paper"),
                ("Download arXiv PDFs", "import"),
                ("Cite", "cite"),
                ("Edit reference", "edit"),
                ("Star paper", "star"),
                ("File papers", "folder"),
                ("Move papers", "folder"),
                ("Remove from folder", "folder"),
                ("Add note", "edit"),
                ("Attach PDF", "paper"),
                ("Export BibTeX", "import"),
                ("Link BibTeX", "link"),
                ("Check citations", "cite"),
                ("Select all results", "check"),
                ("Clear selection", "close"),
                ("Delete from library", "trash"),
            ],
            MenuKind::Folder(_) => vec![
                ("New subfolder", "plus"),
                ("Rename folder", "edit"),
                ("Move folder", "folder"),
                ("Delete folder", "trash"),
            ],
            MenuKind::Project(_) => vec![("Rename project", "edit"), ("Delete project", "trash")],
            _ => vec![
                ("Add PDFs", "plus"),
                ("Export BibTeX", "import"),
                ("Link BibTeX", "link"),
                ("Select all results", "check"),
                ("Save search", "search"),
                ("Find duplicates", "paper"),
                ("Missing PDFs", "paper"),
                ("Index PDFs", "search"),
            ],
        }
    }
    fn menu_action(
        &mut self,
        action: &str,
        kind: &MenuKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        match action {
            "Read paper" => self.open_pdf(None, None, cx),
            "Download arXiv PDFs" => self.download_arxiv(cx),
            "Cite" => self.make_form(
                FormKind::Citation(self.selected_ids()),
                "Cite reference",
                vec![],
                String::new(),
                window,
                cx,
            ),
            "Edit reference" => self.reference_form(true, window, cx),
            "Star paper" => self.mark_star(cx),
            "File papers" => self.make_form(
                FormKind::File(self.selected_ids(), None),
                "File papers",
                vec![],
                "Choose a destination. Current memberships are kept.".into(),
                window,
                cx,
            ),
            "Move papers" => {
                if let Some(folder) = self.folder.clone() {
                    self.make_form(
                        FormKind::File(self.selected_ids(), Some(folder)),
                        "Move papers",
                        vec![],
                        "Choose the destination folder.".into(),
                        window,
                        cx,
                    )
                } else {
                    self.status = "Choose a source folder first.".into();
                }
            }
            "Remove from folder" => {
                if let Some(folder) = self.folder.clone() {
                    self.make_form(
                        FormKind::RemovePapers(self.selected_ids(), folder),
                        "Remove from folder",
                        vec![],
                        String::new(),
                        window,
                        cx,
                    );
                }
            }
            "Delete from library" => self.make_form(
                FormKind::DeletePapers(self.selected_ids()),
                "Delete from library",
                vec![],
                String::new(),
                window,
                cx,
            ),
            "Add note" => self.add_note(None, window, cx),
            "Attach PDF" => self.choose_files("attach", window, cx),
            "Add PDFs" => self.choose_files("pdfs", window, cx),
            "Export BibTeX" => self.export_bibtex(cx),
            "Link BibTeX" => self.link_bibtex(cx),
            "Check citations" => {
                let ids = self.selected_ids();
                let dois = self
                    .catalog
                    .references
                    .iter()
                    .filter(|p| ids.contains(&p.id))
                    .filter_map(|p| p.fields.get("DOI").cloned())
                    .collect::<Vec<_>>();
                self.launch_task("Checking citations…", cx, move |l| {
                    crate::doi::batch_metrics(&l, &dois)?;
                    Ok("Citation counts updated.".into())
                });
            }
            "Select all results" => {
                self.selection = self
                    .visible
                    .iter()
                    .map(|i| self.catalog.references[*i].id.clone())
                    .collect()
            }
            "Clear selection" => self.selection.clear(),
            "Save search" => self.make_form(
                FormKind::SavedSearch,
                "Save search",
                vec![("Name", self.query.clone())],
                String::new(),
                window,
                cx,
            ),
            "Find duplicates" => self.open_duplicates(cx),
            "Missing PDFs" => {
                self.filter = Filter::Missing;
                self.filter();
            }
            "Index PDFs" => self.launch_task("Indexing PDFs…", cx, move |l| {
                let pending = l.pending_pdf_index().map_err(|e| e.to_string())?;
                for id in pending {
                    let _ = execute(
                        l.clone(),
                        ResearchAction::IndexPdfBatch {
                            attachments: vec![id],
                        },
                    );
                }
                Ok("PDF indexing completed.".into())
            }),
            "New subfolder" => {
                if let MenuKind::Folder(id) = kind {
                    self.make_form(
                        FormKind::NewFolder(Some(id.clone())),
                        "New subfolder",
                        vec![("Name", String::new())],
                        String::new(),
                        window,
                        cx,
                    );
                }
            }
            "Rename folder" => {
                if let MenuKind::Folder(id) = kind {
                    let name = self
                        .catalog
                        .collections
                        .iter()
                        .find(|f| &f.id == id)
                        .map(|f| f.name.clone())
                        .unwrap_or_default();
                    self.make_form(
                        FormKind::RenameFolder(id.clone()),
                        "Rename folder",
                        vec![("Name", name)],
                        String::new(),
                        window,
                        cx,
                    );
                }
            }
            "Move folder" => {
                if let MenuKind::Folder(id) = kind {
                    self.make_form(
                        FormKind::MoveFolder(id.clone()),
                        "Move folder",
                        vec![],
                        "Choose the parent folder.".into(),
                        window,
                        cx,
                    );
                }
            }
            "Delete folder" => {
                if let MenuKind::Folder(id) = kind {
                    self.make_form(
                        FormKind::DeleteFolder(id.clone()),
                        "Delete folder",
                        vec![],
                        String::new(),
                        window,
                        cx,
                    );
                }
            }
            "Rename project" => {
                if let MenuKind::Project(id) = kind {
                    self.make_form(
                        FormKind::Project(Some(*id)),
                        "Rename project",
                        vec![("Name", String::new())],
                        String::new(),
                        window,
                        cx,
                    );
                }
            }
            "Delete project" => {
                if let MenuKind::Project(id) = kind {
                    self.make_form(
                        FormKind::DeleteProject(*id),
                        "Delete project",
                        vec![],
                        "The papers remain in your library.".into(),
                        window,
                        cx,
                    );
                }
            }
            _ => {}
        }
        cx.notify();
    }
    fn context_menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let menu = self.menu.as_ref()?;
        let t = self.theme();
        let entries = self.menu_actions(&menu.kind);
        let width = 224.;
        let height = entries.len() as f32 * 32. + 12.;
        let x = menu
            .x
            .min(f32::from(window.viewport_size().width) - width - 8.)
            .max(8.);
        let y = menu
            .y
            .min(f32::from(window.viewport_size().height) - height - 8.)
            .max(8.);
        Some(
            div()
                .absolute()
                .occlude()
                .inset_0()
                .child(
                    div()
                        .id("menu-dismiss")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.menu = None;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(width))
                        .bg(rgb(t.surface))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(rgb(t.line))
                        .shadow_lg()
                        .p_1p5()
                        .children(entries.into_iter().enumerate().map(|(i, (label, glyph))| {
                            let kind = menu.kind.clone();
                            quiet_button(("menu", i), label, Some(glyph), t)
                                .w_full()
                                .h(px(32.))
                                .when(label.starts_with("Delete"), |node| {
                                    node.text_color(rgb(t.danger))
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.menu_action(label, &kind, window, cx)
                                }))
                        })),
                ),
        )
    }
}
impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.view != View::Map {
            if let Some(old) = self.map_overview.borrow_mut().take() {
                let _ = window.drop_image(old.image);
            }
        }
        let t = self.theme();
        let content = match self.view {
            View::Library | View::Inbox => self.library_view(window, cx).into_any_element(),
            View::Reader => self.reader_view(window, cx).into_any_element(),
            View::Map => self.map_view(cx).into_any_element(),
            View::Statistics => self.statistics(cx).into_any_element(),
            View::Projects => self.projects(cx).into_any_element(),
            View::Settings => self.settings(cx).into_any_element(),
        };
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family("DM Sans 9pt")
            .text_size(px(14.))
            .text_color(rgb(t.ink))
            .bg(rgb(t.surface))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .flex()
                    .when(self.view != View::Reader, |node| {
                        node.child(self.sidebar(cx))
                    })
                    .child(div().flex_1().min_w_0().h_full().child(content)),
            )
            .when(!self.status.is_empty(), |node| {
                node.child(
                    div()
                        .h(px(30.))
                        .flex_none()
                        .px_4()
                        .bg(rgb(t.canvas))
                        .border_t_1()
                        .border_color(rgb(t.line))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(text(self.status.clone(), 12., t.muted))
                        .when(self.undo.is_some(), |node| {
                            node.child(
                                quiet_button("undo-action", "Undo", Some("back"), t)
                                    .on_click(cx.listener(|this, _, _, cx| this.undo_last(cx))),
                            )
                        })
                        .child(
                            quiet_button("dismiss-status", "", Some("close"), t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.status.clear();
                                    cx.notify();
                                }),
                            ),
                        ),
                )
            })
            .children(self.context_menu(window, cx))
            .children(self.modal(window, cx))
    }
}
fn year(p: &Reference) -> i32 {
    p.fields
        .get("date")
        .and_then(|d| {
            d.split(|ch: char| !ch.is_ascii_digit())
                .find(|s| s.len() == 4)?
                .parse()
                .ok()
        })
        .unwrap_or(0)
}
pub(crate) fn merge_catalog(mut catalog: Snapshot, aliases: &BTreeMap<String, String>) -> Snapshot {
    if aliases.is_empty() {
        return catalog;
    }
    let (mut keepers, copies): (Vec<_>, Vec<_>) = std::mem::take(&mut catalog.references)
        .into_iter()
        .partition(|paper| !aliases.contains_key(&paper.id));
    let indices: BTreeMap<_, _> = keepers
        .iter()
        .enumerate()
        .map(|(index, paper)| (paper.id.clone(), index))
        .collect();
    for mut alias in copies {
        let Some(index) = aliases
            .get(&alias.id)
            .and_then(|keeper| indices.get(keeper))
        else {
            continue;
        };
        let keeper = &mut keepers[*index];
        keeper.attachments.append(&mut alias.attachments);
        keeper.notes.append(&mut alias.notes);
        keeper.annotations.append(&mut alias.annotations);
        for collection in alias.collections {
            if !keeper.collections.contains(&collection) {
                keeper.collections.push(collection);
            }
        }
        for tag in alias.tags {
            if !keeper.tags.contains(&tag) {
                keeper.tags.push(tag);
            }
        }
        for (key, value) in alias.fields {
            keeper.fields.entry(key).or_insert(value);
        }
        if keeper.authors.is_empty() {
            keeper.authors = alias.authors;
        }
        if keeper.creators.is_empty() {
            keeper.creators = alias.creators;
        }
        keeper.starred |= alias.starred;
    }
    catalog.references = keepers;
    catalog
}
fn has_pdf(p: &Reference) -> bool {
    p.attachments.iter().any(|a| a.available)
}
fn sort_indicator(sort: Sort, column: u8) -> &'static str {
    match (column, sort) {
        (0, Sort::TitleAscending) | (1, Sort::YearAscending) | (2, Sort::FileAscending) => " ↑",
        (0, Sort::TitleDescending) | (1, Sort::YearDescending) | (2, Sort::FileDescending) => " ↓",
        _ => "",
    }
}
fn map_strings(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

fn prepare_map(map: &mut MapData) {
    let n = map.nodes.len();
    let mut adjacency = vec![Vec::new(); n];
    for (index, edge) in map.edges.iter().enumerate() {
        adjacency[edge.from].push(index);
        adjacency[edge.to].push(index);
    }
    if matches!(map.kind.as_str(), "Papers" | "Related") {
        for (i, node) in Arc::make_mut(&mut map.nodes).iter_mut().enumerate() {
            node.count = adjacency[i].len();
        }
    }
    let mut seen = vec![false; n];
    let mut components = Vec::new();
    for start in 0..n {
        if seen[start] {
            continue;
        }
        let mut component = vec![start];
        seen[start] = true;
        let mut index = 0;
        while index < component.len() {
            let node = component[index];
            index += 1;
            for &edge in &adjacency[node] {
                let edge = &map.edges[edge];
                let next = if edge.from == node {
                    edge.to
                } else {
                    edge.from
                };
                if !seen[next] {
                    seen[next] = true;
                    component.push(next);
                }
            }
        }
        component.sort_by_key(|i| (std::cmp::Reverse(adjacency[*i].len()), *i));
        components.push(component);
    }
    components.sort_by_key(|c| (std::cmp::Reverse(c.len()), c[0]));
    let nodes = Arc::make_mut(&mut map.nodes);
    fn place(nodes: &mut [MapNode], components: &[Vec<usize>], area: [f32; 4], total: usize) {
        if components.is_empty() {
            return;
        }
        let [x, y, w, h] = area;
        if components.len() == 1 {
            let members = &components[0];
            for (rank, &index) in members.iter().enumerate() {
                let angle = rank as f32 * 2.399963 - std::f32::consts::FRAC_PI_2;
                let radius = if members.len() == 1 {
                    0.
                } else {
                    ((rank as f32 + 0.5) / members.len() as f32).sqrt()
                };
                nodes[index].x = x + w * (0.5 + 0.43 * radius * angle.cos());
                nodes[index].y = y + h * (0.5 + 0.43 * radius * angle.sin());
            }
            return;
        }
        let mut split = 1;
        let mut size = components[0].len();
        while split < components.len() - 1 && size + components[split].len() / 2 < total / 2 {
            size += components[split].len();
            split += 1;
        }
        let ratio = size as f32 / total as f32;
        if w >= h {
            place(nodes, &components[..split], [x, y, w * ratio, h], size);
            place(
                nodes,
                &components[split..],
                [x + w * ratio, y, w * (1. - ratio), h],
                total - size,
            );
        } else {
            place(nodes, &components[..split], [x, y, w, h * ratio], size);
            place(
                nodes,
                &components[split..],
                [x, y + h * ratio, w, h * (1. - ratio)],
                total - size,
            );
        }
    }
    let split = components
        .iter()
        .position(|component| component.len() == 1)
        .unwrap_or(components.len());
    let connected = components[..split].iter().map(Vec::len).sum::<usize>();
    let isolated = n - connected;
    if isolated > 0 {
        let inner = if connected == 0 {
            0.
        } else {
            (connected as f32 / n.max(1) as f32)
                .sqrt()
                .clamp(0.28, 0.82)
        };
        if connected > 0 {
            place(
                nodes,
                &components[..split],
                [0.5 - inner / 2., 0.5 - inner / 2., inner, inner],
                connected,
            );
        }
        for (rank, component) in components[split..].iter().enumerate() {
            let angle = rank as f32 * 2.399963;
            let radius = (inner * inner
                + (0.88 * 0.88 - inner * inner) * (rank as f32 + 0.5) / isolated as f32)
                .sqrt()
                * 0.5;
            let index = component[0];
            nodes[index].x = 0.5 + radius * angle.cos();
            nodes[index].y = 0.5 + radius * angle.sin();
        }
    } else {
        place(nodes, &components, [0.07, 0.07, 0.86, 0.86], n);
    }

    // Pack disconnected components separately. Sparse attraction and local repulsion
    // within each connected component keep edges readable without quadratic work.
    let mut offsets = vec![(0f32, 0f32); n];
    for component in &components {
        if component.len() < 2 {
            continue;
        }
        let anchors = component
            .iter()
            .map(|&i| (nodes[i].x, nodes[i].y))
            .collect::<Vec<_>>();
        let spacing = (0.45 / (n.max(16) as f32).sqrt()).max(0.002);
        for _ in 0..12 {
            let mut cells = std::collections::HashMap::<(i32, i32), Vec<usize>>::new();
            for &i in component {
                offsets[i] = (0., 0.);
                cells
                    .entry((
                        (nodes[i].x / spacing).floor() as i32,
                        (nodes[i].y / spacing).floor() as i32,
                    ))
                    .or_default()
                    .push(i);
            }
            for &i in component {
                let node = &nodes[i];
                let cell = (
                    (node.x / spacing).floor() as i32,
                    (node.y / spacing).floor() as i32,
                );
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        if let Some(peers) = cells.get(&(cell.0 + dx, cell.1 + dy)) {
                            for &j in peers.iter().take(24) {
                                if i == j {
                                    continue;
                                }
                                let x = node.x - nodes[j].x;
                                let y = node.y - nodes[j].y;
                                let d = x.hypot(y);
                                if d > 0.00001 && d < spacing {
                                    let push = (spacing - d) * 0.13 / d;
                                    offsets[i].0 += x * push;
                                    offsets[i].1 += y * push;
                                }
                            }
                        }
                    }
                }
                for &e in adjacency[i].iter().take(24) {
                    let edge = &map.edges[e];
                    let j = if edge.from == i { edge.to } else { edge.from };
                    let dx = nodes[j].x - node.x;
                    let dy = nodes[j].y - node.y;
                    offsets[i].0 += dx * 0.012;
                    offsets[i].1 += dy * 0.012;
                }
            }
            for (rank, &i) in component.iter().enumerate() {
                let node = &mut nodes[i];
                let (ax, ay) = anchors[rank];
                node.x = (node.x + offsets[i].0.clamp(-spacing, spacing) + (ax - node.x) * 0.06)
                    .clamp(0.03, 0.97);
                node.y = (node.y + offsets[i].1.clamp(-spacing, spacing) + (ay - node.y) * 0.06)
                    .clamp(0.03, 0.97);
            }
        }
    }
    // Related graphs are radial around the seed, which makes the starting paper obvious.
    if map.kind == "Related" {
        if let Some(seed) = map.selected {
            nodes[seed].x = 0.5;
            nodes[seed].y = 0.5;
            let count = n.saturating_sub(1).max(1);
            for (rank, node) in nodes
                .iter_mut()
                .enumerate()
                .filter(|(i, _)| *i != seed)
                .map(|(_, node)| node)
                .enumerate()
            {
                let angle = rank as f32 / count as f32 * std::f32::consts::TAU;
                let radius = 0.31 + 0.07 * (rank as f32 * 2.4).cos();
                node.x = 0.5 + radius * angle.cos();
                node.y = 0.5 + radius * angle.sin();
            }
        }
    }
    map.linked_nodes = connected;
    map.clusters = split;
    map.spatial = Arc::new(MapSpatial::new(&map.nodes));
    map.ranked = (0..n).collect();
    map.ranked
        .sort_by_key(|&index| (std::cmp::Reverse(map.nodes[index].count), index));
    map.visible_ranked = Arc::new(map.ranked.clone());
    map.visible_edges = map.edges.len();
    map.neighbors = Arc::new(adjacency);
    map.visible = Arc::new(vec![true; n]);
}
fn grouped_count(count: usize) -> String {
    let digits = count.to_string();
    let mut formatted = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}
fn map_radius(node: &MapNode, count: usize, bounds: Bounds<Pixels>, zoom: f32) -> f32 {
    let density = (f32::from(bounds.size.width) * f32::from(bounds.size.height) * 0.60
        / count.max(1) as f32)
        .sqrt()
        * zoom
        / 34.;
    ((3. + (node.count as f32).sqrt() * 1.25).min(12.) * density.min(1.)).max(1.)
}
fn node_position(node: &MapNode, bounds: Bounds<Pixels>, zoom: f32, pan: (f32, f32)) -> (f32, f32) {
    map_screen(node.x, node.y, bounds, zoom, pan)
}
fn map_screen(x: f32, y: f32, bounds: Bounds<Pixels>, zoom: f32, pan: (f32, f32)) -> (f32, f32) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    (
        f32::from(bounds.origin.x) + w * 0.5 + (x - 0.5) * w * zoom + pan.0,
        f32::from(bounds.origin.y) + h * 0.5 + (y - 0.5) * h * zoom + pan.1,
    )
}
fn sunburst(t: Theme) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let origin = point(bounds.right() - px(50.), bounds.bottom() + px(15.));
            for n in 0..10 {
                let end = point(
                    bounds.left() + bounds.size.width * (n as f32 / 9.),
                    bounds.top() - px(15.),
                );
                let mut ray = PathBuilder::stroke(px(2.));
                ray.move_to(origin);
                ray.line_to(end);
                if let Ok(path) = ray.build() {
                    window.paint_path(path, gpui::rgba((t.accent << 8) | 0x15));
                }
            }
        },
    )
    .absolute()
    .inset_0()
}
fn toggle(on: bool, t: Theme) -> gpui::Div {
    div()
        .w(px(40.))
        .h(px(23.))
        .rounded_full()
        .p(px(2.))
        .bg(rgb(if on { t.accent } else { t.inset }))
        .flex()
        .items_center()
        .when(on, |node| node.justify_end())
        .child(
            div()
                .size(px(19.))
                .rounded_full()
                .bg(rgb(0xffffff))
                .border_1()
                .border_color(rgb(t.line)),
        )
}

#[cfg(test)]
mod map_tests {
    use super::*;

    #[test]
    fn spatial_queries_match_linear_scan_at_multiple_zoom_levels() {
        let nodes = (0..100_000).map(|i| MapNode {
            x: ((i * 37) % 1009) as f32 / 1009.,
            y: ((i * 71 + i / 1009) % 1013) as f32 / 1013.,
            id: String::new(), label: String::new(), authors: String::new(), count: 0,
        }).collect::<Vec<_>>();
        let spatial = MapSpatial::new(&nodes);
        let queries = (0..300).map(|i| {
            let x = ((i * 17) % 100) as f32 / 100.;
            let y = ((i * 31) % 100) as f32 / 100.;
            let radius = [0.002, 0.01, 0.04][i % 3];
            ((x-radius,y-radius),(x+radius,y+radius))
        }).collect::<Vec<_>>();
        let contains = |node: &MapNode, min: (f32,f32), max: (f32,f32)| {
            node.x >= min.0 && node.x <= max.0 && node.y >= min.1 && node.y <= max.1
        };
        let start = std::time::Instant::now();
        let linear = queries.iter().map(|&(min,max)| nodes.iter().enumerate()
            .filter_map(|(i,node)| contains(node,min,max).then_some(i)).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let linear_time = start.elapsed();
        let start = std::time::Instant::now();
        let indexed = queries.iter().map(|&(min,max)| {
            let mut candidates = spatial.query(min,max);
            candidates.retain(|&i| contains(&nodes[i],min,max));
            candidates.sort_unstable();
            candidates
        }).collect::<Vec<_>>();
        let indexed_time = start.elapsed();
        assert_eq!(linear,indexed);
        eprintln!("100k nodes, 300 queries: linear={linear_time:?}, indexed={indexed_time:?}");
    }

    #[test]
    fn overview_only_caches_visible_isolated_nodes() {
        let nodes = Arc::new([0.25, 0.5, 0.75].into_iter().map(|x| MapNode {
            id: String::new(), label: String::new(), authors: String::new(),
            count: 0, x, y: 0.5,
        }).collect::<Vec<_>>());
        let visible = Arc::new(vec![true, false, true]);
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(100.)));
        let overview = MapOverview::build(nodes, visible, &[vec![], vec![], vec![0]], bounds, 0x123456, (100, 100));
        let pixels = overview.image.as_bytes(0).unwrap();
        let alpha = |x: usize| pixels[(50 * 100 + x) * 4 + 3];
        assert!(alpha(25) > 0);
        assert_eq!(alpha(50), 0);
        assert_eq!(alpha(75), 0);
    }

    #[test]
    fn full_graph_keeps_all_nodes_in_bounds_and_preserves_citation_edges() {
        let nodes = (0..10_000)
            .map(|i| MapNode {
                id: i.to_string(),
                label: format!("Paper {i}"),
                authors: String::new(),
                count: 0,
                x: 0.,
                y: 0.,
            })
            .collect::<Vec<_>>();
        let mut map = MapData {
            kind: "Papers".into(),
            nodes: Arc::new(nodes),
            edges: Arc::new((0..19).map(|i| MapEdge::new(i, i + 1)).collect()),
            zoom: 1.,
            ..Default::default()
        };
        prepare_map(&mut map);
        assert_eq!(map.nodes.len(), 10_000);
        assert_eq!(map.visible.iter().filter(|&&show| show).count(), 10_000);
        assert_eq!(map.nodes[5].count, 2);
        assert_eq!(map.nodes[9999].count, 0);
        assert_eq!(map.edges.len(), 19);
        assert!(map.nodes.iter().all(|node| node.x.is_finite()
            && node.y.is_finite()
            && (0.0..=1.0).contains(&node.x)
            && (0.0..=1.0).contains(&node.y)));
        let positions = map
            .nodes
            .iter()
            .map(|node| (node.x.to_bits(), node.y.to_bits()))
            .collect::<BTreeSet<_>>();
        assert_eq!(positions.len(), map.nodes.len());
    }
}

fn imported_note_text(html: &str) -> String {
    html2text::config::plain_no_decorate()
        .string_from_read(html.as_bytes(), 1000)
        .unwrap_or_default()
        .trim()
        .to_owned()
}
