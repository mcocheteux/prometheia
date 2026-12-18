use crate::{
    icons::icon,
    input::TextInput,
    reader::{PageImage, ReaderInfo, ReaderTab, render_page, render_thumbnail},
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
    sync::Arc,
};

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
    Duplicates,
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
    DeleteProject(i64),
    SavedSearch,
    JumpPage,
    Citation(Vec<String>),
    Import(PathBuf),
    Bibliography(
        Arc<Vec<prometheia_library::BibliographyReference>>,
        Option<String>,
    ),
    AgentAccess,
    Cloud,
    CloudQuestion,
    Backup,
    Help,
    Proposal(String),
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
#[derive(Clone)]
struct MapNode {
    id: String,
    label: String,
    count: usize,
    x: f32,
    y: f32,
}
#[derive(Default)]
struct MapData {
    nodes: Arc<Vec<MapNode>>,
    edges: Arc<Vec<(usize, usize)>>,
    selected: Option<usize>,
    zoom: f32,
    pan: (f32, f32),
    kind: String,
    message: Option<String>,
}
#[derive(Clone)]
struct Preferences {
    appearance: Appearance,
    recent: Vec<String>,
    positions: BTreeMap<String, usize>,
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
        }
    }
    fn save(&self, path: &std::path::Path) {
        if let Ok(bytes) = serde_json::to_vec(
            &json!({"appearance":self.appearance.name(),"recent":self.recent,"positions":self.positions}),
        ) {
            let _ = std::fs::write(path.join("gpui-ui.json"), bytes);
        }
    }
}
pub struct Workspace {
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
    busy: bool,
    pdf_hits: Vec<PdfHit>,
    pdf_search_revision: u64,
    search_pdf: bool,
    reader_tabs: Vec<ReaderTab>,
    active_tab: Option<usize>,
    annotations_open: bool,
    selected_words: Option<(usize, Vec<usize>)>,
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
    map_drag: Option<(f32, f32)>,
    project: Option<i64>,
    cloud: Arc<prometheia_library::cloud::CloudSetup>,
    cloud_question: Value,
    settings_agent: Option<AgentDraft>,
    stats: Option<Value>,
    settings_sync: Value,
    inspect_citation: Option<(String, Value)>,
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
        cx.observe(&search, |this, _, cx| this.query_changed(cx))
            .detach();
        cx.observe(&reader_find, |this, _, cx| this.reader_find_changed(cx))
            .detach();
        let mut this = Self {
            library,
            directory,
            catalog,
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
            busy: false,
            pdf_hits: vec![],
            pdf_search_revision: 0,
            search_pdf: false,
            reader_tabs: vec![],
            active_tab: None,
            annotations_open: true,
            selected_words: None,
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
            map_drag: None,
            project: None,
            cloud: Arc::new(prometheia_library::cloud::CloudSetup::default()),
            cloud_question: Value::Null,
            settings_agent: None,
            stats: None,
            settings_sync: Value::Null,
            inspect_citation: None,
        };
        this.index();
        this.filter();
        this.apply_theme(cx);
        this.request_thumbnail(cx);
        this.request_recent_thumbnail(cx);
        this
    }

    fn theme(&self) -> Theme {
        self.preferences.appearance.theme()
    }
    fn apply_theme(&self, cx: &mut Context<Self>) {
        let theme = self.theme();
        for input in [&self.search, &self.reader_find] {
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
        let mut duplicates = BTreeMap::new();
        if self.filter == Filter::Duplicates {
            for p in &self.catalog.references {
                if let Some(doi) = p.fields.get("DOI").filter(|doi| !doi.trim().is_empty()) {
                    *duplicates.entry(doi.to_lowercase()).or_insert(0usize) += 1;
                }
            }
        }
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
                        Filter::Duplicates => p.fields.get("DOI").is_some_and(|d| {
                            duplicates.get(&d.to_lowercase()).copied().unwrap_or(0) > 1
                        }),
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
                self.catalog = catalog;
                self.research = research;
                self.selected =
                    selected.and_then(|id| self.catalog.references.iter().position(|p| p.id == id));
                self.index();
                self.filter();
                self.stats = None;
                self.request_thumbnail(cx);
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
        self.pdf_search_revision += 1;
        self.filter();
        self.request_thumbnail(cx);
        self.search_pdf = false;
        self.pdf_hits.clear();
        if !self.query.trim().is_empty() {
            let revision = self.pdf_search_revision;
            let library = self.library.clone();
            let query = self.query.clone();
            let folder = self.folder.clone();
            let work = cx.background_spawn(async move {
                library
                    .search_pdf_index_in(&query, folder.as_deref())
                    .map_err(|e| e.to_string())
            });
            cx.spawn(async move |entity, cx| {
                let result = work.await;
                let _ = entity.update(cx, |this, cx| {
                    if revision == this.pdf_search_revision {
                        if let Ok(hits) = result {
                            this.pdf_hits = hits;
                            this.search_pdf = this.visible.is_empty() && !this.pdf_hits.is_empty();
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }
    fn request_thumbnail(&mut self, cx: &mut Context<Self>) {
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
        let work = cx.background_spawn(async move { render_thumbnail(&path, 1) });
        cx.spawn(async move |weak, cx| {
            let result = work.await;
            let _ = weak.update(cx, |this, cx| {
                if this.thumbnail_pending.as_ref() == Some(&id) {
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
        let task = cx.background_spawn(async move { render_thumbnail(&path, page) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.recent_thumbnail_pending.as_ref() == Some(&key) {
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
            self.load_map(cx);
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
                        field.masked = label == "Password";
                        field
                    }),
                )
            })
            .collect::<Vec<_>>();
        if let Some((_, first)) = fields.first() {
            first.read(cx).focus_handle(cx).focus(window, cx);
        }
        self.menu = None;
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
        if self.busy {
            return;
        }
        self.dialog = None;
        self.menu = None;
        self.focus.focus(window, cx);
        cx.notify();
    }
    fn reference_form(&mut self, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (kind, fields) = if edit {
            let Some(p) = self.paper() else { return };
            (
                FormKind::Edit(p.id.clone()),
                vec![
                    ("Title", p.title.clone()),
                    ("Authors", p.authors.join("; ")),
                    ("Year", p.fields.get("date").cloned().unwrap_or_default()),
                    ("DOI", p.fields.get("DOI").cloned().unwrap_or_default()),
                    (
                        "Journal",
                        p.fields
                            .get("publicationTitle")
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    (
                        "Abstract",
                        p.fields.get("abstractNote").cloned().unwrap_or_default(),
                    ),
                ],
            )
        } else {
            (
                FormKind::Add,
                vec![
                    ("Title", String::new()),
                    ("Authors", String::new()),
                    ("Year", String::new()),
                    ("DOI", String::new()),
                    ("Journal", String::new()),
                    ("Abstract", String::new()),
                ],
            )
        };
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
            FormKind::Add | FormKind::Edit(_) => {
                let title = get("Title");
                let authors = get("Authors");
                let mut values = BTreeMap::new();
                for (key, label) in [
                    ("date", "Year"),
                    ("DOI", "DOI"),
                    ("publicationTitle", "Journal"),
                    ("abstractNote", "Abstract"),
                ] {
                    values.insert(key.to_owned(), get(label));
                }
                let collection = self.folder.clone();
                self.launch_task("Saving reference…", cx, move |library| {
                    if let FormKind::Edit(id) = kind {
                        library.edit_reference(
                            &id,
                            ReferenceEdit {
                                title: Some(title),
                                authors: Some(authors),
                                fields: values,
                                ..Default::default()
                            },
                        )
                    } else {
                        library
                            .save_reference(ReferenceDraft {
                                title,
                                kind: "journalArticle".into(),
                                authors,
                                fields: values,
                                tags: String::new(),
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
                let Some(to) = choice else { return };
                self.launch_task("Filing papers…", cx, move |l| {
                    if let Some(from) = from {
                        l.move_references_between_collections(&ids, &from, &to)
                            .map_err(|e| e.to_string())?;
                    } else {
                        l.file_references(&ids, &to).map_err(|e| e.to_string())?;
                    }
                    Ok("Papers filed.".into())
                });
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
            FormKind::SavedSearch => {
                let name = get("Name");
                let query = self.query.clone();
                let pdf = self.search_pdf;
                let folder = self.folder.clone();
                self.launch_task("Saving search…", cx, move |l| {
                    l.save_search_in(&name, &query, pdf, folder.as_deref())
                        .map_err(|e| e.to_string())?;
                    Ok("Search saved.".into())
                });
            }
            FormKind::Import(path) => {
                self.launch_task("Importing Zotero library…", cx, move |l| {
                    let report = l.import_zotero(&path, None).map_err(|e| e.to_string())?;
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
            FormKind::AgentAccess => self.save_agent(cx),
            FormKind::Cloud => self.start_cloud(fields, cx),
            FormKind::CloudQuestion => self.answer_cloud(get("Answer"), cx),
            FormKind::Citation(_) | FormKind::Backup | FormKind::Help | FormKind::Proposal(_) => {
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
        cx.spawn(async move|entity,cx|{
            let selected_paths=chooser.await;
            let _=entity.update(cx,|this,cx|{
                match selected_paths {
                    Ok(Ok(Some(paths))) if !paths.is_empty()=>{
                        let path=paths[0].clone();
                        match mode {
                            "import"=>{
                                if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "bib" | "bibtex" | "ris")) {
                                    this.preview_bibliography(path, folder, cx);
                                    return;
                                }
                                let l=this.library.clone();let p=path.clone();
                                let task=cx.background_spawn(async move{l.preview_zotero(&p,None)});
                                this.status="Inspecting Zotero library…".into();cx.notify();
                                cx.spawn(async move|entity,cx|{let result=task.await;let _=entity.update(cx,|this,cx|{match result{
                                    Ok(report)=>{this.status=String::new();this.dialog=Some(Form{kind:FormKind::Import(path),title:"Import from Zotero".into(),fields:vec![],message:format!("{} references · {} folders · {} PDFs · {} missing PDFs",report.references,report.collections,report.pdfs,report.missing_pdfs.len()),choice:None,checked:false});}
                                    Err(e)=>this.status=e.to_string()}cx.notify();});}).detach();
                            }
                            "pdfs"=>this.launch_task("Importing PDFs…",cx,move|l|{let report=l.add_local_pdfs(&paths,folder.as_deref()).map_err(|e|e.to_string())?;Ok(format!("{} PDFs added · {} already present",report.added,report.existing))}),
                            "attach"=>{if let Some(id)=selected{this.launch_task("Attaching PDF…",cx,move|l|{l.attach_pdf(&id,&path).map_err(|e|e.to_string())?;Ok("PDF attached.".into())});}}
                            "sync"=>this.launch_task("Saving sync destination…",cx,move|l|{l.configure_sync(Some(SyncTarget::Folder{path:path.to_string_lossy().to_string()}),false).map_err(|e|e.to_string())?;Ok("Sync folder connected.".into())}),
                            "backup"=>this.launch_task("Creating backup…",cx,move|l|{let report=l.create_backup(&path).map_err(|e|e.to_string())?;Ok(format!("Backup saved to {}",report.directory.display()))}),
                            _=>{}
                        }
                    }
                    Ok(Ok(None))=>{}
                    _=>{this.status="File selection was unavailable.".into();cx.notify();}
                }
            });
        }).detach();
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
    fn copy_citation(&mut self, bibtex: bool, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        let papers = self
            .catalog
            .references
            .iter()
            .filter(|p| ids.contains(&p.id));
        let content = papers
            .map(|p| {
                if bibtex {
                    bibtex_entry(p)
                } else {
                    formatted_citation(p)
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        if !content.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(content));
            self.status = if bibtex {
                "BibTeX copied."
            } else {
                "Citation copied."
            }
            .into();
            cx.notify();
        }
    }
    fn export_bibtex(&mut self, cx: &mut Context<Self>) {
        let ids = self.selected_ids();
        let bibliography = self
            .catalog
            .references
            .iter()
            .filter(|p| ids.contains(&p.id))
            .map(bibtex_entry)
            .collect::<Vec<_>>()
            .join("\n\n");
        let prompt = cx.prompt_for_new_path(&self.directory, Some("references.bib"));
        cx.spawn(async move |weak, cx| {
            let result = prompt.await;
            let _ = weak.update(cx, |this, cx| {
                if let Ok(Ok(Some(path))) = result {
                    this.status = match prometheia_library::export_bibtex(&path, &bibliography) {
                        Ok(_) => "BibTeX exported.".into(),
                        Err(e) => e.to_string(),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn open_pdf(
        &mut self,
        attachment: Option<String>,
        page: Option<usize>,
        cx: &mut Context<Self>,
    ) {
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
        let task = cx.background_spawn(async move {
            ReaderInfo::new(&library, &id, &paper, &title, &filename, page)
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
            let task = cx.background_spawn(async move { render_page(&path, page, rotation) });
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
        let query = self.reader_find_query.to_lowercase();
        let id = tab.attachment.clone();
        let task = cx.background_spawn(async move {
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
                if this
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
            .map(|n| n.plain_text.clone().unwrap_or_else(|| n.html.clone()))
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
        let details = if provider == "webdav" {
            json!({"provider":provider,"directory":directory,"automatic":false,"webdav":{"url":fields.get("URL"),"username":fields.get("Username"),"password":fields.get("Password"),"vendor":"other"}})
        } else {
            json!({"provider":provider,"directory":directory,"automatic":false})
        };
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
                self.cloud_question = question;
                self.dialog = Some(Form {
                    kind: FormKind::CloudQuestion,
                    title: "Connect storage".into(),
                    fields: vec![(
                        "Answer".into(),
                        cx.new(|cx| TextInput::new(cx, "Answer", &value)),
                    )],
                    message,
                    choice: None,
                    checked: false,
                });
            }
            Ok(_) => {
                self.dialog = None;
                self.status = "Storage connected.".into();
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

    fn load_map_with_enrichment(&mut self, enrich: bool, cx: &mut Context<Self>) {
        self.map_revision += 1;
        let revision = self.map_revision;
        let library = self.library.clone();
        let kind = self.map.kind.clone();
        let folder = self.folder.clone();
        let directory = self.directory.clone();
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
            if kind_for_task == "Papers" {
                let map = library
                    .citation_map(folder.as_deref())
                    .map_err(|e| e.to_string())?;
                let (map, openalex_edges, message) =
                    crate::openalex::enrich_citation_map(map, &directory, enrich)
                        .into_graph_parts();
                data.message = message;
                let ids: BTreeMap<_, _> = map
                    .papers
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (p.id.clone(), i))
                    .collect();
                data.nodes = Arc::new(
                    map.papers
                        .into_iter()
                        .map(|p| MapNode {
                            id: p.id,
                            label: p.title,
                            count: 1,
                            x: 0.,
                            y: 0.,
                        })
                        .collect(),
                );
                let edges: BTreeSet<_> = map
                    .edges
                    .into_iter()
                    .map(|edge| (edge.from, edge.to))
                    .chain(openalex_edges)
                    .filter_map(|(from, to)| Some((*ids.get(&from)?, *ids.get(&to)?)))
                    .collect();
                data.edges = Arc::new(edges.into_iter().collect());
            } else {
                let kind = match kind_for_task.as_str() {
                    "Authors" => "author",
                    "Tags" => "tag",
                    _ => "topic",
                };
                let groups = library
                    .all_research_groups(kind, None, folder.as_deref())
                    .map_err(|e| e.to_string())?;
                let mut by_paper = BTreeMap::<String, Vec<usize>>::new();
                for group in groups {
                    let value = serde_json::to_value(group).map_err(|e| e.to_string())?;
                    let i = data.nodes.len();
                    Arc::make_mut(&mut data.nodes).push(MapNode {
                        id: value["key"].as_str().unwrap_or("").into(),
                        label: value["label"].as_str().unwrap_or("").into(),
                        count: value["paper_count"].as_u64().unwrap_or(1) as usize,
                        x: 0.,
                        y: 0.,
                    });
                    for id in value["example_paper_ids"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                    {
                        by_paper.entry(id.to_owned()).or_default().push(i);
                    }
                }
                let mut edges = BTreeSet::new();
                for members in by_paper.values() {
                    for (i, a) in members.iter().enumerate() {
                        for b in members.iter().skip(i + 1).take(16) {
                            edges.insert((*a, *b));
                        }
                    }
                }
                data.edges = Arc::new(edges.into_iter().collect());
            }
            layout_map(&mut data);
            Ok::<_, String>(data)
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.map_revision == revision && this.map.kind == kind && this.view == View::Map
                {
                    match result {
                        Ok(data) => {
                            this.status = data.message.clone().unwrap_or_default();
                            this.map = data;
                        }
                        Err(error) => this.status = error,
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn map_click(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let px = f32::from(event.position.x);
        let py = f32::from(event.position.y);
        self.map_drag = Some((px, py));
        let bounds = *self.map_bounds.borrow();
        let Some(bounds) = bounds else { return };
        let nearest = self
            .map
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| {
                let (x, y) = node_position(node, bounds, self.map.zoom, self.map.pan);
                let d = (x - px).powi(2) + (y - py).powi(2);
                (d < 150.).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        self.map.selected = nearest.map(|(i, _)| i);
        cx.notify();
    }
    fn map_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((x, y)) = self.map_drag {
            let now = (f32::from(event.position.x), f32::from(event.position.y));
            self.map.pan.0 += now.0 - x;
            self.map.pan.1 += now.1 - y;
            self.map_drag = Some(now);
            cx.notify();
        }
    }
    fn map_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.map_drag = None;
    }
    fn map_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let delta = f32::from(event.delta.pixel_delta(px(30.)).y);
        self.map.zoom = (self.map.zoom * (1. + delta / 550.).clamp(0.65, 1.35)).clamp(0.5, 8.);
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
        let ids = if self.map.kind == "Papers" {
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
        self.group = Some(ids.into_iter().collect());
        self.group_label = Some(node.label);
        self.filter = Filter::All;
        self.query.clear();
        self.search.update(cx, |input, cx| input.set_value("", cx));
        self.filter();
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
                                    Some(
                                        quiet_button(("saved", i), title, Some("search"), t)
                                            .w_full()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.view = View::Library;
                                                this.search.update(cx, |input, cx| {
                                                    input.set_value(&query, cx)
                                                });
                                                this.search_pdf = pdf;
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
                            img(ImageSource::Image(image))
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
            .children(self.pdf_hits.iter().enumerate().map(|(i, hit)| {
                let id = hit.attachment.clone();
                let page = hit.page as usize;
                let passage = hit.excerpt.clone();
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
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_pdf(Some(id.clone()), Some(page), cx)
                    }))
            }))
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
                                        img(ImageSource::Image(image.image.clone()))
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
                                let graph = this
                                    .library
                                    .related_papers(&related_id, 25)
                                    .ok()
                                    .and_then(|g| serde_json::to_value(g).ok())
                                    .unwrap_or_default();
                                let ids = graph["papers"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|p| p["id"].as_str().map(str::to_owned))
                                    .collect();
                                this.group = Some(ids);
                                this.group_label = Some("Related papers".into());
                                this.filter();
                                cx.notify();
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
            .child(heading("Publication", 14., t))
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
        let width =
            (f32::from(window.viewport_size().width) - if notes_open { 326. } else { 0. } - 52.)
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
                quiet_button("toggle-notes", "Annotations", Some("panel"), t)
                    .when(notes_open, |s| s.bg(rgb(t.tint)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.annotations_open = !this.annotations_open;
                        cx.notify();
                    })),
            );
        let find = div()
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
                    .child(
                        div()
                            .id("reader-stage")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(rgb(t.stage))
                            .overflow_x_scroll()
                            .child(document),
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
        let convert = |x: f32, y: f32| {
            (
                (x - f32::from(bounds.origin.x)) as f64 * image.pdf_width
                    / f64::from(bounds.size.width),
                (y - f32::from(bounds.origin.y)) as f64 * image.pdf_height
                    / f64::from(bounds.size.height),
            )
        };
        let (a, b) = (convert(x, y), convert(end_x, end_y));
        let rect = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
        let words = image
            .words
            .iter()
            .enumerate()
            .filter(|(_, w)| {
                w.rect[0] <= rect[2]
                    && w.rect[2] >= rect[0]
                    && w.rect[1] <= rect[3]
                    && w.rect[3] >= rect[1]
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
            let sx = width / image.pdf_width as f32;
            let sy = display_height / image.pdf_height as f32;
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
            div()
                .id(("pdf-page", page))
                .relative()
                .w(px(width))
                .h(px(display_height))
                .bg(rgb(0xffffff))
                .overflow_hidden()
                .cursor(gpui::CursorStyle::IBeam)
                .child(
                    img(ImageSource::Image(image.image.clone()))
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
                            Some(
                                div()
                                    .absolute()
                                    .left(px(x1 as f32 * sx))
                                    .top(px(display_height - y2 as f32 * sy))
                                    .w(px((x2 - x1).abs() as f32 * sx))
                                    .h(px((y2 - y1).abs() as f32 * sy))
                                    .bg(gpui::rgba((color << 8) | 0x73)),
                            )
                        })
                }))
                .children(
                    selected
                        .iter()
                        .filter_map(|i| image.words.get(*i))
                        .map(|w| {
                            div()
                                .absolute()
                                .left(px(w.rect[0] as f32 * sx))
                                .top(px(w.rect[1] as f32 * sy))
                                .w(px((w.rect[2] - w.rect[0]) as f32 * sx))
                                .h(px((w.rect[3] - w.rect[1]) as f32 * sy))
                                .bg(gpui::rgba(0x2448df45))
                        }),
                )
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
            .child(text(format!("{page}"), 11., t.muted).mt_1())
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
                                    n.plain_text.clone().unwrap_or_else(|| n.html.clone()),
                                    12.,
                                    t.muted,
                                )
                                .mt_1(),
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
        let zoom = self.map.zoom;
        let pan = self.map.pan;
        let selected = self.map.selected;
        let bounds_holder = self.map_bounds.clone();
        let graph = canvas(
            move |bounds, _, _| {
                *bounds_holder.borrow_mut() = Some(bounds);
                bounds
            },
            move |bounds, _, window, _| {
                for &(a, b) in edges.iter() {
                    let Some(first) = nodes.get(a) else { continue };
                    let Some(second) = nodes.get(b) else { continue };
                    let (x1, y1) = node_position(first, bounds, zoom, pan);
                    let (x2, y2) = node_position(second, bounds, zoom, pan);
                    let mut path =
                        PathBuilder::stroke(px(if selected == Some(a) || selected == Some(b) {
                            1.5
                        } else {
                            0.65
                        }));
                    path.move_to(point(px(x1), px(y1)));
                    path.line_to(point(px(x2), px(y2)));
                    if let Ok(path) = path.build() {
                        window.paint_path(
                            path,
                            gpui::rgba(if selected == Some(a) || selected == Some(b) {
                                (t.accent << 8) | 0xa0
                            } else {
                                (t.muted << 8) | 0x28
                            }),
                        );
                    }
                }
                for (i, node) in nodes.iter().enumerate() {
                    let (x, y) = node_position(node, bounds, zoom, pan);
                    let radius = if selected == Some(i) {
                        7.
                    } else {
                        (1.6 + (node.count as f32).sqrt() * 0.8).min(7.)
                    };
                    if x < f32::from(bounds.left()) - radius
                        || x > f32::from(bounds.right()) + radius
                        || y < f32::from(bounds.top()) - radius
                        || y > f32::from(bounds.bottom()) + radius
                    {
                        continue;
                    }
                    let color = if selected == Some(i) {
                        t.strong
                    } else {
                        t.accent
                    };
                    window.paint_quad(gpui::quad(
                        Bounds::new(
                            point(px(x - radius), px(y - radius)),
                            size(px(radius * 2.), px(radius * 2.)),
                        ),
                        px(radius),
                        gpui::rgba((color << 8) | if selected == Some(i) { 255 } else { 160 }),
                        px(0.),
                        gpui::transparent_black(),
                        gpui::BorderStyle::Solid,
                    ));
                }
            },
        )
        .size_full();
        let current = self.map.selected.and_then(|i| self.map.nodes.get(i));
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
                    .child(heading("Research map", 24., t))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .items_center()
                            .when(self.map.kind == "Papers", |node| {
                                node.child(
                                    quiet_button(
                                        "map-enrich",
                                        "Find citation links",
                                        Some("rotate"),
                                        t,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| this.load_map_with_enrichment(true, cx),
                                    )),
                                )
                            })
                            .child(text(
                                format!(
                                    "{} nodes · {} connections",
                                    self.map.nodes.len(),
                                    self.map.edges.len()
                                ),
                                12.,
                                t.muted,
                            )),
                    ),
            )
            .child(
                div().flex().gap_2().children(
                    ["Papers", "Topics", "Authors", "Tags"]
                        .into_iter()
                        .map(|kind| {
                            quiet_button(kind, kind, None, t)
                                .when(self.map.kind == kind, |node| {
                                    node.bg(rgb(t.tint)).text_color(rgb(t.strong))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.map.kind = kind.into();
                                    this.load_map(cx);
                                }))
                        }),
                ),
            )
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
                    .child(
                        div()
                            .absolute()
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
                                    this.map.zoom = (this.map.zoom / 1.2).max(0.5);
                                    cx.notify();
                                }),
                            ))
                            .child(text(format!("{}%", (zoom * 100.) as u32), 12., t.muted))
                            .child(quiet_button("map-in", "", Some("plus"), t).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.map.zoom = (this.map.zoom * 1.2).min(8.);
                                    cx.notify();
                                }),
                            ))
                            .child(
                                quiet_button("map-fit", "Fit", None, t).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.map.zoom = 1.;
                                        this.map.pan = (0., 0.);
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .children(current.map(|node| {
                        div()
                            .absolute()
                            .top(px(13.))
                            .left(px(13.))
                            .max_w(px(330.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(rgb(t.line))
                            .bg(rgb(t.surface))
                            .p_3()
                            .child(heading(node.label.clone(), 14., t))
                            .child(text(format!("{} papers", node.count), 12., t.muted).mt_1())
                            .child(
                                button("map-open", "View papers", Some("arrow"), t, true)
                                    .mt_2()
                                    .on_click(cx.listener(|this, _, _, cx| this.map_open(cx))),
                            )
                    })),
            )
    }
    fn statistics(&self) -> gpui::Stateful<gpui::Div> {
        let t = self.theme();
        let mut years = BTreeMap::<i32, usize>::new();
        let mut authors = BTreeMap::<String, usize>::new();
        let mut topics = BTreeMap::<String, usize>::new();
        let mut pdf = 0;
        for p in &self.catalog.references {
            if self.research.merged.contains_key(&p.id) {
                continue;
            }
            if has_pdf(p) {
                pdf += 1
            }
            if year(p) > 0 {
                *years.entry(year(p)).or_default() += 1
            }
            for author in &p.authors {
                *authors.entry(author.clone()).or_default() += 1;
            }
            for tag in &p.tags {
                *topics.entry(tag.clone()).or_default() += 1;
            }
        }
        let max = years.values().copied().max().unwrap_or(1) as f32;
        let count = self
            .catalog
            .references
            .len()
            .saturating_sub(self.research.merged.len());
        let mut top_authors = authors.into_iter().collect::<Vec<_>>();
        top_authors.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut top_topics = topics.into_iter().collect::<Vec<_>>();
        top_topics.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        div()
            .id("statistics")
            .size_full()
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .gap_6()
            .child(heading("Library statistics", 24., t))
            .child(
                div().flex().gap_6().children(
                    [
                        ("References", count),
                        ("Authors", top_authors.len()),
                        ("Papers with PDFs", pdf),
                        ("Folders", self.catalog.collections.len()),
                    ]
                    .into_iter()
                    .map(|(label, n)| {
                        div()
                            .flex_1()
                            .border_b_1()
                            .border_color(rgb(t.line))
                            .pb_4()
                            .child(text(label, 13., t.muted))
                            .child(heading(n.to_string(), 28., t).mt_2())
                    }),
                ),
            )
            .child(
                div().child(heading("Publications by year", 17., t)).child(
                    div()
                        .h(px(208.))
                        .mt_4()
                        .flex()
                        .items_end()
                        .gap_2()
                        .children(years.into_iter().rev().take(24).rev().map(|(year, n)| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(text(n.to_string(), 11., t.muted))
                                .child(
                                    div()
                                        .w_full()
                                        .h(px((n as f32 / max * 165.).max(3.)))
                                        .rounded_t(px(4.))
                                        .bg(rgb(t.accent)),
                                )
                                .child(text(year.to_string(), 10., t.muted).mt_1())
                        })),
                ),
            )
            .child(
                div()
                    .flex()
                    .gap_6()
                    .child(stats_ranking("Most represented authors", top_authors, t))
                    .child(stats_ranking("Top tags", top_topics, t)),
            )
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
                                                this.make_form(
                                                    FormKind::Proposal(id.clone()),
                                                    "Review proposal",
                                                    vec![],
                                                    String::new(),
                                                    window,
                                                    cx,
                                                )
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
                                    .child(heading("Evidence", 17., t).mt_6())
                                    .children(
                                        content.as_ref().into_iter().flat_map(|p| &p.evidence).map(
                                            |(_, e)| {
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
                                            },
                                        ),
                                    )
                                    .child(heading("Clips", 17., t).mt_6())
                                    .children(content.into_iter().flat_map(|p| p.clips).map(
                                        |(_, clip)| {
                                            div()
                                                .mt_3()
                                                .bg(rgb(t.warm))
                                                .rounded(px(8.))
                                                .p_3()
                                                .child(text(clip.text, 13., t.ink))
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
                                                ]);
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
                                        this.launch_task("Syncing library…", cx, move |l| {
                                            l.sync_configured(false).map_err(|e| e.to_string())?;
                                            Ok("Library synced.".into())
                                        })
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
            .child(heading("Library maintenance", 16., t))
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
                                this.go(View::Library, cx);
                                this.filter = Filter::Duplicates;
                                this.filter();
                                cx.notify();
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
                .child(div().mt_1().h(px(38.)).border_1().border_color(rgb(t.line)).rounded(px(8.)).flex().items_center().px_2().child(input.clone()))))
            .when(matches!(form.kind,FormKind::File(_,_)|FormKind::MoveFolder(_)),|node|node.child(div().flex().flex_col().gap_1()
                .children(self.catalog.collections.iter().enumerate().map(|(i,f)|{let id=f.id.clone();let picked=form.choice.as_ref()==Some(&id);
                    quiet_button(("destination",i),f.name.clone(),Some("folder"),t).w_full().when(picked,|node|node.bg(rgb(t.tint))).on_click(cx.listener(move|this,_,_,cx|{if let Some(form)=this.dialog.as_mut(){form.choice=Some(id.clone());}cx.notify();}))
                }))))
            .when(matches!(form.kind,FormKind::AgentAccess),|node|node.child(self.agent_form(cx)))
            .when(matches!(form.kind,FormKind::Citation(_)),|node|node.child(div().bg(rgb(t.canvas)).rounded(px(8.)).p_3().child(text(self.catalog.references.iter().filter(|p|self.selected_ids().contains(&p.id)).map(formatted_citation).collect::<Vec<_>>().join("\n\n"),14.,t.ink).line_height(px(21.))))
                .child(div().flex().gap_2().flex_wrap()
                    .child(button("copy-formatted","Copy citation",Some("copy"),t,true).on_click(cx.listener(|this,_,_,cx|this.copy_citation(false,cx))))
                    .child(button("copy-bibtex","Copy BibTeX",Some("copy"),t,false).on_click(cx.listener(|this,_,_,cx|this.copy_citation(true,cx))))
                    .child(button("export-bibtex","Export BibTeX",Some("import"),t,false).on_click(cx.listener(|this,_,_,cx|this.export_bibtex(cx))))))
            .when(matches!(form.kind,FormKind::DeleteFolder(_)),|node|node.child(text("Papers stay in the overall library. Subfolders move up one level.",13.,t.muted)))
            .when(matches!(form.kind,FormKind::DeletePapers(_)),|node|node.child(text("Delete selected references and their attachments, notes and highlights from the library?",14.,t.ink)))
            .when(matches!(form.kind,FormKind::RemovePapers(_, _)),|node|node.child(text("Remove the papers from this folder? They remain in the library.",14.,t.ink)))
            .when(matches!(form.kind,FormKind::Help),|node|node.children([("Ctrl / Cmd + K","Search library"),("Ctrl / Cmd + click","Select several papers"),("Shift + click","Select a range"),("Enter","Open PDF"),("← / →","Previous / next PDF page"),("Home / End","First / last page"),("Ctrl + / −","Zoom PDF"),("Esc","Close dialog or return to library")].into_iter().map(|(key,label)|div().flex().justify_between().gap_4().child(text(label,13.,t.ink)).child(text(key,12.,t.muted)))))
            .when(matches!(form.kind,FormKind::Proposal(_)),|node|if let FormKind::Proposal(id)=&form.kind{
                let proposal=self.library.project_proposals().ok().and_then(|ps|ps.into_iter().find(|p|&p.id==id));
                if let Some(proposal)=proposal{let draft=proposal.draft;let request_id=id.clone();let apply_id=id.clone();
                    node.child(heading(draft.name.clone(),17.,t))
                        .child(text(format!("{} papers · {} saved searches · {} evidence rows",draft.paper_ids.len(),draft.searches.len(),draft.evidence.len()),13.,t.muted))
                        .children(draft.evidence.iter().map(|e|div().p_3().bg(rgb(t.warm)).rounded(px(8.)).child(text(e.quote.clone(),13.,t.ink)).child(text(e.finding.clone(),12.,t.muted).mt_2())))
                        .child(button("dismiss-proposal","Dismiss proposal",None,t,false).on_click(cx.listener(move|this,_,_,cx|{let id=request_id.clone();this.launch_task("Dismissing proposal…",cx,move|l|{l.dismiss_project_proposal(&id).map_err(|e|e.to_string())?;Ok("Proposal dismissed.".into())});})))
                        .child(button("apply-proposal","Approve papers and evidence",Some("check"),t,true).on_click(cx.listener(move|this,_,_,cx|{let id=apply_id.clone();this.launch_task("Applying reviewed proposal…",cx,move|l|{
                            let proposal=l.project_proposals().map_err(|e|e.to_string())?.into_iter().find(|p|p.id==id).ok_or("Proposal no longer exists.")?;
                            let draft=proposal.draft;
                            let review=prometheia_library::ProposalReview{name:draft.name,paper_ids:draft.paper_ids,searches:(0..draft.searches.len()).collect(),evidence:draft.evidence.into_iter().enumerate().map(|(index,e)|prometheia_library::ReviewedEvidence{index,method:e.method,sample:e.sample,finding:e.finding,limitation:e.limitation}).collect(),rename_to:None,move_papers:false,remove_paper_ids:vec![]};
                            l.apply_project_proposal(&id,review).map_err(|e|e.to_string())?;Ok("Proposal applied.".into())
                        });})))
                }else{node.child(text("Proposal unavailable.",13.,t.muted))}
            }else{node});
        let action = match form.kind {
            FormKind::Import(_) => "Import library",
            FormKind::Bibliography(_, _) => "Import references",
            FormKind::JumpPage => "Go to page",
            FormKind::AgentAccess => "Save access",
            FormKind::Cloud => "Connect",
            FormKind::CloudQuestion => "Continue",
            FormKind::DeletePapers(_) | FormKind::DeleteFolder(_) | FormKind::DeleteProject(_) => {
                "Delete"
            }
            FormKind::RemovePapers(_, _) => "Remove",
            FormKind::File(_, _) => "File papers",
            FormKind::MoveFolder(_) => "Move folder",
            FormKind::Citation(_) | FormKind::Help | FormKind::Proposal(_) => "Done",
            _ => "Save",
        };
        Some(
            div()
                .absolute()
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
            .child(text("Connect a client to this separate native preview library.",12.,t.muted))
            .child(div().flex().gap_2().children([("codex","Codex"),("claude","Claude Code")].into_iter().map(|(client,label)|button(client,label,Some("copy"),t,false).on_click(cx.listener(move|this,_,_,cx|{
                let binary=std::env::current_exe().unwrap_or_else(|_|PathBuf::from("prometheia-gpui"));let quote=|s:&std::path::Path|format!("'{}'",s.to_string_lossy().replace('\'',"'\"'\"'"));
                let cmd=if client=="codex"{format!("codex mcp add prometheia-gpui -- {} mcp --library {}",quote(&binary),quote(&this.directory))}else{format!("claude mcp add --transport stdio --scope user prometheia-gpui -- {} mcp --library {}",quote(&binary),quote(&this.directory))};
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
            "Find duplicates" => {
                self.filter = Filter::Duplicates;
                self.filter();
            }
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
        let t = self.theme();
        let content = match self.view {
            View::Library | View::Inbox => self.library_view(window, cx).into_any_element(),
            View::Reader => self.reader_view(window, cx).into_any_element(),
            View::Map => self.map_view(cx).into_any_element(),
            View::Statistics => self.statistics().into_any_element(),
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
fn formatted_citation(p: &Reference) -> String {
    let authors = if p.authors.is_empty() {
        "Unknown author".into()
    } else {
        p.authors.join(", ")
    };
    let date = if year(p) == 0 {
        "n.d.".into()
    } else {
        year(p).to_string()
    };
    let journal = p
        .fields
        .get("publicationTitle")
        .cloned()
        .unwrap_or_default();
    let doi = p
        .fields
        .get("DOI")
        .map(|d| format!(" https://doi.org/{d}"))
        .unwrap_or_default();
    format!("{authors} ({date}). {}. {journal}.{doi}", p.title)
}
fn bibtex_entry(p: &Reference) -> String {
    let key = format!(
        "{}{}{}",
        p.authors
            .first()
            .and_then(|a| a.split_whitespace().last())
            .unwrap_or("paper")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>(),
        year(p),
        p.title
            .split_whitespace()
            .next()
            .unwrap_or("ref")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    );
    let escape = |s: &str| {
        s.replace('\\', "\\textbackslash{}")
            .replace('{', "\\{")
            .replace('}', "\\}")
    };
    let mut fields = vec![
        ("title", p.title.clone()),
        ("author", p.authors.join(" and ")),
        ("year", year(p).to_string()),
    ];
    for (key, field) in [
        ("journal", "publicationTitle"),
        ("doi", "DOI"),
        ("url", "url"),
        ("volume", "volume"),
        ("number", "issue"),
        ("pages", "pages"),
    ] {
        if let Some(value) = p.fields.get(field) {
            fields.push((key, value.clone()));
        }
    }
    format!(
        "@article{{{key},\n{}\n}}",
        fields
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| format!("  {k} = {{{}}}", escape(&v)))
            .collect::<Vec<_>>()
            .join(",\n")
    )
}
fn stats_ranking(title: &str, rows: Vec<(String, usize)>, t: Theme) -> gpui::Div {
    let max = rows.first().map(|r| r.1).unwrap_or(1) as f32;
    div()
        .flex_1()
        .min_w_0()
        .child(heading(title.to_owned(), 17., t))
        .children(rows.into_iter().take(10).map(|(label, n)| {
            div()
                .mt_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(text(label, 13., t.ink).min_w_0().truncate())
                        .child(text(n.to_string(), 12., t.muted)),
                )
                .child(
                    div()
                        .mt_1()
                        .h(px(5.))
                        .w_full()
                        .bg(rgb(t.inset))
                        .rounded_full()
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(n as f32 / max))
                                .bg(rgb(t.accent))
                                .rounded_full(),
                        ),
                )
        }))
}
fn layout_map(map: &mut MapData) {
    let n = map.nodes.len();
    if n == 0 {
        return;
    }
    let mut links = vec![Vec::<usize>::new(); n];
    for &(a, b) in map.edges.iter() {
        if a < n && b < n {
            links[a].push(b);
            links[b].push(a);
        }
    }
    let mut visited = vec![false; n];
    let mut order = vec![];
    let mut starts = (0..n).collect::<Vec<_>>();
    starts.sort_by_key(|i| std::cmp::Reverse(links[*i].len()));
    for start in starts {
        if visited[start] {
            continue;
        }
        let mut queue = std::collections::VecDeque::from([start]);
        visited[start] = true;
        while let Some(i) = queue.pop_front() {
            order.push(i);
            for &next in &links[i] {
                if !visited[next] {
                    visited[next] = true;
                    queue.push_back(next);
                }
            }
        }
    }
    let nodes = Arc::make_mut(&mut map.nodes);
    for (rank, index) in order.into_iter().enumerate() {
        let radius = ((rank as f32 + 0.5) / n as f32).sqrt() * 0.46;
        let angle = rank as f32 * 2.399963;
        nodes[index].x = 0.5 + radius * angle.cos();
        nodes[index].y = 0.5 + radius * angle.sin();
    }
    // A few sparse link relaxation passes keep real connections close without forming an all-pairs graph.
    for _ in 0..15 {
        let mut offsets = vec![(0f32, 0f32); n];
        for &(a, b) in map.edges.iter() {
            if a >= n || b >= n {
                continue;
            }
            let dx = (nodes[b].x - nodes[a].x) * 0.013;
            let dy = (nodes[b].y - nodes[a].y) * 0.013;
            offsets[a].0 += dx;
            offsets[a].1 += dy;
            offsets[b].0 -= dx;
            offsets[b].1 -= dy;
        }
        for (i, node) in nodes.iter_mut().enumerate() {
            node.x = (node.x + offsets[i].0.clamp(-0.015, 0.015)).clamp(0.035, 0.965);
            node.y = (node.y + offsets[i].1.clamp(-0.015, 0.015)).clamp(0.035, 0.965);
        }
    }
}
fn node_position(node: &MapNode, bounds: Bounds<Pixels>, zoom: f32, pan: (f32, f32)) -> (f32, f32) {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    (
        f32::from(bounds.origin.x) + w * 0.5 + (node.x - 0.5) * w * zoom + pan.0,
        f32::from(bounds.origin.y) + h * 0.5 + (node.y - 0.5) * h * zoom + pan.1,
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
