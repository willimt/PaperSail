use crate::i18n::tr;
use crate::{
    pdf::links::PageLink,
    preferences::Preferences,
    reader::{Page, PdfWorker, Viewport, Zoom},
    settings_ui::lookup::LookupState,
};
use gpui::{prelude::*, *};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet, VecDeque},
    mem::{size_of, size_of_val},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

mod commands;
mod definition;
mod doc_tools;
mod footer;
mod header;
mod highlights;
pub(crate) use highlights::draft::{draft_summary, prune_stale_drafts};
mod keyboard;
mod library;
mod links;
pub(super) mod markup;
pub(crate) mod md2typst;
mod notes;
mod outline_panel;
mod page_number;
mod page_sizes;
mod page_wheel;
mod properties;
mod reading_modes;
mod reference;
mod render_cache;
use render_cache::{Raster, raster_bounds, raster_layer};
mod scrollbar;
mod search;
mod selection;
mod sidebar;
mod snapshot;
mod tabs;
mod tiles;
mod translation;
mod unlock;
mod welcome;
mod window_chrome;
use tabs::TabRequest;
pub(crate) use tabs::Workspace;
#[path = "viewport.rs"]
mod viewport;
use crate::session::{ReadingPosition, Session};
use search::SearchState;
use viewport::{Layout, WheelAnchor};

#[derive(Clone, Copy)]
struct Colors {
    dark: bool,
    chrome: Hsla,
    paper: Hsla,
    panel: Hsla,
    canvas: Hsla,
    ink: Hsla,
    muted: Hsla,
    line: Hsla,
    accent: Hsla,
    on_accent: Hsla,
    custom_selection: Option<Hsla>,
}

impl Colors {
    fn popup(self) -> Div {
        div()
            .rounded(px(5.))
            .bg(self.paper)
            .border_1()
            .border_color(self.line)
    }

    fn tooltip(self) -> Div {
        self.popup()
            .rounded(px(4.))
            .px_2()
            .py_1()
            .shadow_sm()
            .text_color(self.ink)
            .text_size(gpui::rems(12. / 16.))
    }

    fn new(prefs: &Preferences, dark: bool) -> Self {
        let colors = prefs.palette.resolve(&prefs.custom_theme, dark);
        Self {
            dark,
            chrome: rgb(colors.chrome).into(),
            paper: rgb(colors.paper).into(),
            panel: rgb(colors.panel).into(),
            canvas: rgb(colors.canvas).into(),
            ink: rgb(colors.ink).into(),
            muted: rgb(colors.muted).into(),
            line: rgb(colors.line).into(),
            accent: rgb(colors.accent).into(),
            on_accent: rgb(colors.on_accent).into(),
            custom_selection: (prefs.palette == crate::preferences::Palette::Custom)
                .then(|| rgb(colors.selected).into()),
        }
    }

    fn selection_background(self, opacity: f32) -> Hsla {
        self.custom_selection
            .unwrap_or_else(|| self.accent.opacity(opacity))
    }
}

#[derive(Default)]
struct OverlayAnchors {
    recent: Rc<Cell<Bounds<Pixels>>>,
    reading_mode: Rc<Cell<Bounds<Pixels>>>,
    palette: Rc<Cell<Bounds<Pixels>>>,
    markup: Rc<Cell<Bounds<Pixels>>>,
    tools: Rc<Cell<Bounds<Pixels>>>,
}

#[derive(Default)]
struct LinkHistory {
    back: VecDeque<links::LinkOrigin>,
    forward: Vec<links::LinkOrigin>,
}

use definition::Definition;

pub(crate) struct Reader {
    properties: crate::pdf::properties::Properties,
    unlock: Option<unlock::Prompt>,
    pub(crate) prefs: Preferences,
    pub(crate) dictionary: Entity<LookupState>,
    pub(crate) shared_fingerprint: Option<crate::settings_ui::SharedFilesFingerprint>,
    workspace: WeakEntity<Workspace>,
    document_tab: bool,
    remember_open_file: bool,
    pub(crate) settings_tab: usize,
    pub(crate) message: String,
    worker: PdfWorker,
    view: Option<Viewport>,
    document_id: u64,
    next_id: u64,
    generation: u64,
    interaction_generation: u64,
    path: Option<PathBuf>,
    sizes: Vec<(f64, f64)>,
    page_sizes: page_sizes::PageSizeLoader,
    layout_dirty: bool,
    layout_view: Option<(Viewport, Option<f32>)>,
    layout: Layout,
    visible: Range<usize>,
    page: usize,
    page_entry: Option<page_number::PageEntry>,
    navigation_target: Option<usize>,
    links: LinkHistory,
    count: usize,
    zoom: Zoom,
    opening: bool,
    restoring_session_tab: bool,
    busy_picker: bool,
    render_task: Option<(usize, bool, Vec<usize>, Task<()>)>,
    page_interaction_task: Option<Task<()>>,
    cache: HashMap<usize, Raster>,
    tiles: tiles::TileCache,
    reference: Option<reference::ReferencePage>,
    snapshot: Option<snapshot::Snapshot>,
    snapshot_output: Option<Task<()>>,
    failed: HashMap<usize, Vec<usize>>,
    pub(crate) session: crate::session::Session,
    reopen_view: Option<tabs::ClosedView>,
    pending_position: Option<ReadingPosition>,
    last_position: Option<ReadingPosition>,
    last_saved_position: Option<ReadingPosition>,
    save_task: Option<Task<()>>,
    viewport_width: f32,
    viewport_height: f32,
    wheel_remainder: f32,
    page_wheel: page_wheel::PageWheel,
    wheel_anchor: Option<(Zoom, WheelAnchor)>,
    definition: Option<Definition>,
    selection: selection::Selection,
    translation: translation::TranslationState,
    annotations: highlights::AnnotationEditor,
    notes: notes::NoteTool,
    can_annotate: bool,
    search: SearchState,
    recent_open: bool,
    recent_selected: usize,
    recent_scroll: ScrollHandle,
    reading_mode_cursor: Option<usize>,
    anchors: OverlayAnchors,
    pages_open: bool,
    workspace_sidebar_width: Rc<Cell<Option<u16>>>,
    sidebar_drag: Option<sidebar::Resize>,
    scrollbar_drag: Option<scrollbar::Drag>,
    palette: commands::CommandPalette,
    library: library::Library,
    markup: markup::MarkupTool,
    tools: doc_tools::DocumentTools,
    zen_mode: bool,
    focus_mode: bool,
    view_mode: viewport::ViewMode,
    fit_page: bool,
    pages_scroll: UniformListScrollHandle,
    outline: outline_panel::OutlinePanel,
    focus: FocusHandle,
    scroll: ScrollHandle,
    pub(crate) icon: Arc<Image>,
}

impl Reader {
    fn colors(&self, window: &Window) -> Colors {
        let system_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        Colors::new(&self.prefs, self.prefs.uses_dark(system_dark))
    }

    fn new(
        workspace: WeakEntity<Workspace>,
        worker: PdfWorker,
        dictionary: Entity<LookupState>,
        workspace_sidebar_width: Rc<Cell<Option<u16>>>,
        defaults: Option<&Entity<Reader>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut errors = vec![];
        let (prefs, session, icon) = if let Some(entity) = defaults {
            let reader = entity.read(cx);
            (
                reader.prefs.clone(),
                reader.session.clone(),
                reader.icon.clone(),
            )
        } else {
            let prefs = Preferences::load().unwrap_or_else(|e| {
                errors.push(e);
                Preferences::default()
            });
            let session = Session::load().unwrap_or_else(|e| {
                errors.push(e);
                Session::default()
            });
            let icon = Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../assets/icons/PaperSail.png").to_vec(),
            ));
            (prefs, session, icon)
        };
        let focus = cx.focus_handle();
        crate::settings_ui::updates::observe(cx);
        crate::settings_ui::ai::observe(cx);
        cx.observe(&dictionary, |reader, _, cx| {
            if reader.definition.is_none() && reader.document_tab {
                return;
            }
            reader.refresh_definition(cx);
            cx.notify();
        })
        .detach();
        Self {
            workspace,
            unlock: None,
            properties: Default::default(),
            document_tab: defaults.is_some(),
            remember_open_file: true,
            zoom: Zoom::Percent(prefs.default_zoom),
            prefs,
            dictionary,
            shared_fingerprint: None,
            settings_tab: 0,
            message: errors.join("　"),
            worker,
            view: None,
            document_id: 0,
            next_id: 0,
            generation: 0,
            session,
            reopen_view: None,
            pending_position: None,
            last_position: None,
            last_saved_position: None,
            save_task: None,
            viewport_height: 0.,
            viewport_width: 0.,
            wheel_remainder: 0.,
            page_wheel: Default::default(),
            wheel_anchor: None,
            layout: Layout::default(),
            sizes: Vec::new(),
            page_sizes: Default::default(),
            layout_dirty: false,
            layout_view: None,
            visible: 0..0,
            interaction_generation: 0,
            path: None,
            page: 0,
            page_entry: None,
            navigation_target: None,
            links: LinkHistory::default(),
            count: 0,
            opening: false,
            restoring_session_tab: false,
            busy_picker: false,
            render_task: None,
            page_interaction_task: None,
            cache: HashMap::new(),
            tiles: Default::default(),
            reference: None,
            snapshot: None,
            snapshot_output: None,
            failed: HashMap::new(),
            definition: None,
            selection: Default::default(),
            translation: translation::TranslationState::new(cx),
            annotations: Default::default(),
            notes: Default::default(),
            can_annotate: false,
            search: SearchState::new(cx),
            recent_open: false,
            recent_selected: 0,
            recent_scroll: ScrollHandle::new(),
            reading_mode_cursor: None,
            anchors: OverlayAnchors::default(),
            pages_open: window.viewport_size().width >= px(820.),
            workspace_sidebar_width,
            sidebar_drag: None,
            scrollbar_drag: None,
            palette: commands::CommandPalette::new(cx),
            library: Default::default(),
            markup: Default::default(),
            tools: Default::default(),
            zen_mode: false,
            focus_mode: false,
            view_mode: Default::default(),
            fit_page: false,
            pages_scroll: UniformListScrollHandle::new(),
            outline: Default::default(),
            focus,
            scroll: ScrollHandle::new(),
            icon,
        }
    }

    pub(crate) fn open(&mut self, path: PathBuf, _window: &Window, cx: &mut Context<Self>) {
        self.recent_open = false;
        cx.emit(TabRequest::Open(vec![path]));
    }

    pub(crate) fn open_markdown(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.recent_open = false;
        cx.emit(TabRequest::OpenMarkdown(paths));
    }

    pub(crate) fn open_or_reload_pdf(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        cx.emit(TabRequest::OpenOrReloadPdf(path));
    }

    pub(super) fn reload_from_disk(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opening
            || self.saving_annotations()
            || self.tools_busy()
            || self.has_edits_to_save()
        {
            self.message =
                tr("当前有未保存的修改或后台任务正在进行，暂时无法从磁盘重新加载。").into();
            cx.notify();
            return;
        }
        self.reopen_view = Some(tabs::ClosedView::capture(self));
        self.reset_images(Some(window), cx);
        self.release_thumbnails(window, cx);
        self.start_open(path, cx);
    }

    fn start_open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.start_open_with_password(path, None, cx);
    }

    fn start_open_with_password(
        &mut self,
        path: PathBuf,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.opening {
            return;
        }
        self.flush_position();
        self.cancel_page_interaction();
        self.cancel_bookmark_rename();
        self.message.clear();
        self.opening = true;
        self.end_snapshot();
        self.recent_open = false;
        self.dismiss_search(cx);
        self.search.input.update(cx, |input, cx| input.clear(cx));
        self.next_id += 1;
        let id = self.next_id;
        let tried_password = password.is_some();
        let preferred_page = self
            .reopen_view
            .and_then(|view| view.position)
            .or_else(|| {
                self.prefs
                    .remember_position
                    .then(|| self.session.position(&path))
                    .flatten()
            })
            .map_or(0, |p| p.page);
        let opened = self
            .worker
            .open_with_password(id, path.clone(), password, preferred_page);
        cx.spawn(async move |this, cx| {
            let mut response = opened
                .await
                .unwrap_or_else(|_| Err(tr("PDF 工作线程已停止，请重新启动阅读器。").into()));
            let draft = match response.as_mut().ok().and_then(|doc| doc.draft_key.take()) {
                Some(key) => {
                    cx.background_executor()
                        .spawn(async move { highlights::draft::LoadedDraft::load(key) })
                        .await
                }
                None => None,
            };
            let _ = this.update(cx, |r, cx| {
                r.opening = false;
                match response {
                    Ok(opened) if !opened.sizes.is_empty() => {
                        let sizes = opened.sizes;
                        r.flush_position();
                        r.reset_images(None, cx);
                        r.reference = None;
                        if r.remember_open_file {
                            let history = if r.restoring_session_tab {
                                r.session.restored(&path)
                            } else {
                                r.session.opened(&path)
                            };
                            if let Err(e) = history {
                                r.message = e;
                            }
                        }
                        r.restoring_session_tab = false;
                        let remembered = r
                            .prefs
                            .remember_position
                            .then(|| r.session.position(&path))
                            .flatten();
                        let reopened = r.reopen_view.take();
                        let initial = reopened.and_then(|view| view.position).or(remembered);
                        let position = initial.unwrap_or(ReadingPosition {
                            zoom: Some(r.prefs.default_zoom),
                            ..ReadingPosition::default()
                        });
                        r.document_id = id;
                        r.selection = Default::default();
                        r.annotations = Default::default();
                        r.tools = Default::default();
                        r.notes = Default::default();
                        r.reset_translation_for_document(cx);
                        r.clear_marks();
                        if r.pages_open
                            && r.outline.tab == crate::ui::outline_panel::NavigationTab::Bookmarks
                        {
                            r.show_bookmarks(cx);
                        }
                        r.can_annotate = opened.can_annotate;
                        r.properties = opened.properties;
                        crate::md2typst::pipeline::cleanup_stale_backup_for(&path);
                        r.path = Some(path);
                        r.count = sizes.len();
                        r.sizes = sizes;
                        r.page_sizes = page_sizes::PageSizeLoader::new(r.count, opened.measured);
                        r.restore_markup_draft(draft, cx);
                        r.wheel_remainder = 0.;
                        r.page_wheel = Default::default();
                        r.wheel_anchor = None;
                        r.outline = Default::default();
                        r.markup.reset_summary();
                        r.page = position.page.min(r.count - 1);
                        r.navigation_target = initial.map(|_| r.page);
                        r.links.back.clear();
                        r.links.forward.clear();
                        r.zoom = position.zoom_mode(r.prefs.default_zoom);
                        r.view_mode = position.view_mode.unwrap_or(r.prefs.default_view);
                        r.fit_page = position.fit_page;
                        r.pending_position = Some(position);
                        if let Some(view) = reopened {
                            r.zen_mode = view.zen;
                            r.restore_reference(view.reference);
                        }
                        r.last_position = initial;
                        r.last_saved_position = remembered;
                        r.view = None;
                        cx.emit(TabRequest::Opened);
                        r.pages_scroll
                            .scroll_to_item(r.page, ScrollStrategy::Center);
                    }
                    Ok(_) => cx.emit(TabRequest::Failed(tr("PDF 中没有可显示的页面。").into())),
                    Err(e) if e == crate::pdf::PASSWORD_REQUIRED => {
                        cx.emit(TabRequest::ContinueOpening);
                        r.unlock = Some(unlock::Prompt::new(path, tried_password, cx));
                    }
                    Err(e) => cx.emit(TabRequest::Failed(e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pick(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.busy_picker {
            return;
        }
        self.recent_open = false;
        self.busy_picker = true;
        self.cancel_page_interaction();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("打开 PDF 文档").into()),
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = handle.update(cx, |_, _, cx| {
                let _ = this.update(cx, |r, cx| {
                    r.busy_picker = false;
                    match result {
                        Ok(Ok(Some(paths))) => cx.emit(TabRequest::Open(paths)),
                        Ok(Err(e)) => {
                            r.message = crate::tr_format!(
                                "无法选择文件：{e}",
                                "Could not select files: {e}"
                            )
                        }
                        Err(_) => r.message = tr("文件选择窗口已断开。").into(),
                        Ok(Ok(None)) => {}
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn toggle_zen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening {
            return;
        }
        self.pending_position = self.current_position();
        self.navigation_target = Some(self.page);
        self.wheel_anchor = None;
        self.cancel_page_interaction();
        self.zen_mode = !self.zen_mode;
        window.focus(&self.focus);
        cx.notify();
    }

    fn title_bar_height(&self) -> f32 {
        if self.zen_mode {
            window_chrome::ZEN_BAR_HEIGHT
        } else if self.focus_mode {
            0.
        } else {
            header::HEIGHT
        }
    }

    fn tab_height(&self) -> f32 {
        if self.document_tab && !self.focus_mode {
            tabs::BAR_HEIGHT
        } else {
            0.
        }
    }

    fn document_area_width(&self, window: &Window) -> f32 {
        let full = f32::from(window.viewport_size().width);
        if !self.focus_mode && (self.pages_open || self.search.results_open) && full >= 820. {
            full - self.sidebar_width(window)
        } else {
            full
        }
    }

    fn reading_width(&self, window: &Window) -> f32 {
        (self.document_area_width(window)
            - self.reference_width(window)
            - self.translation_sidebar_width(window))
        .max(1.)
    }

    fn toggle_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0 {
            return;
        }
        self.cancel_page_interaction();
        self.pages_open = !(self.pages_open || self.search.results_open);
        self.search.results_open = false;
        if !self.pages_open {
            window.focus(&self.focus);
        }
        self.pages_scroll
            .scroll_to_item(self.page, ScrollStrategy::Center);
        cx.notify();
    }

    fn viewport(&self, zoom: Zoom, window: &Window) -> Viewport {
        let mut available_width = (self.reading_width(window) - 44.).max(1.);
        if matches!(
            self.view_mode,
            viewport::ViewMode::Facing | viewport::ViewMode::Cover
        ) {
            available_width = ((available_width - 16.) / 2.).max(1.);
        }
        if self.fit_page
            && let Some(&(w, h)) = self.sizes.get(
                self.navigation_target
                    .or(self.pending_position.map(|p| p.page))
                    .unwrap_or(self.page)
                    .min(self.count.saturating_sub(1)),
            )
        {
            available_width = available_width.min(
                (f32::from(window.viewport_size().height) - self.chrome_height() - 44.).max(1.)
                    * (w / h) as f32,
            );
        }
        Viewport {
            zoom,
            scale: window.scale_factor(),
            available_width,
        }
    }

    pub(crate) fn apply_preferences(&mut self, prefs: Preferences, cx: &mut Context<Self>) {
        if self.prefs.enhance_text != prefs.enhance_text || self.prefs.lcd_text != prefs.lcd_text {
            // Keep the visible page in place until its replacement is ready.
            self.cancel_renders(None, cx);
        }
        let lookup_changed = self.prefs.match_lemma != prefs.match_lemma;
        self.prefs = prefs;
        if lookup_changed {
            self.refresh_definition(cx);
        }
    }

    fn current_position(&self) -> Option<ReadingPosition> {
        if let Some(mut position) = self.pending_position {
            position.view_mode = Some(self.view_mode);
            position.fit_page = self.fit_page;
            return Some(position.with_zoom(self.zoom));
        }
        self.view?;
        let offset = self.scroll.offset();
        let y =
            (-f32::from(offset.y)).clamp(0., (self.layout.height - self.viewport_height).max(0.));
        let (mut page, fraction) = self.layout.anchor(y);
        if self
            .layout
            .sheets
            .get(self.page)
            .is_some_and(|s| s.top == self.layout.sheets[page].top)
        {
            page = self.page;
        }
        let max_x = (self.layout.width - self.viewport_width).max(0.);
        Some(
            ReadingPosition {
                page: self.page,
                viewport_page: (page != self.page).then_some(page),
                view_mode: Some(self.view_mode),
                fit_page: self.fit_page,
                y: fraction,
                x: if max_x > 0. {
                    (-f32::from(offset.x) / max_x).clamp(0., 1.)
                } else {
                    0.
                },
                ..ReadingPosition::default()
            }
            .with_zoom(self.zoom),
        )
    }

    fn flush_position(&mut self) {
        self.save_task = None;
        if !self.remember_open_file || !self.prefs.remember_position {
            return;
        }
        if let (Some(path), Some(position)) = (&self.path, self.current_position()) {
            // Avoid rewriting progress when the view has not moved.
            if self.last_saved_position != Some(position) {
                self.last_saved_position = Some(position);
                crate::persistence::save_position(path.clone(), position);
            }
        }
    }

    fn track_position(&mut self, cx: &mut Context<Self>) {
        let current = self.current_position();
        if current == self.last_position {
            return;
        }
        self.last_position = current;
        if self.remember_open_file && self.prefs.remember_position {
            let timer = cx.background_executor().timer(Duration::from_millis(400));
            self.save_task = Some(cx.spawn(async move |this, cx| {
                timer.await;
                let _ = this.update(cx, |r, cx| {
                    r.flush_position();
                    if !r.message.is_empty() {
                        cx.notify();
                    }
                });
            }));
        }
    }

    fn chrome_height(&self) -> f32 {
        self.title_bar_height()
            + self.tab_height()
            + if self.focus_mode { 0. } else { 28. }
            + if self.search.visible {
                search::BAR_HEIGHT
            } else {
                0.
            }
    }
    fn prepare_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout.mode != self.view_mode {
            self.page_wheel = Default::default();
        }
        let width = self.reading_width(window);
        let height = (f32::from(window.viewport_size().height) - self.chrome_height()).max(1.);
        let single = self
            .navigation_target
            .or(self.pending_position.map(|p| p.page))
            .unwrap_or(self.page)
            .min(self.count - 1);
        let view = self.viewport(self.zoom, window);
        let wheel_anchor = self
            .wheel_anchor
            .take()
            .filter(|(target, _)| *target == view.zoom && self.pending_position.is_none());
        let fit_height = self.fit_page.then_some(
            (f32::from(window.viewport_size().height) - self.chrome_height() - 44.).max(1.),
        );
        let mut layout_view = view;
        if fit_height.is_some() {
            let mut w = (width - 44.).max(1.);
            if matches!(
                self.view_mode,
                viewport::ViewMode::Facing | viewport::ViewMode::Cover
            ) {
                w = ((w - 16.) / 2.).max(1.);
            }
            layout_view.available_width = w;
        }
        if self.layout_dirty
            || self.page_sizes.needs_layout(self.visible.clone())
            || self.page_sizes.needs_layout(single..single + 1)
            || self.view.is_none()
            || self.layout_view != Some((layout_view, fit_height))
            || self.viewport_width != width
            || self.layout.mode != self.view_mode
        {
            let mut anchor = self.current_position();
            let local_x = self.pending_position.and_then(|p| {
                // An explicit layout switch carries the old layout's position.
                // Sessions and bookmarks already contain pan for their own layout.
                if self.view.is_some()
                    && p.view_mode == Some(self.layout.mode)
                    && self.view_mode != self.layout.mode
                {
                    let sheet = self.layout.sheets.get(p.page)?;
                    let pan = p.x * (self.layout.width - self.viewport_width).max(0.);
                    Some(sheet.reading_x(self.viewport_width, pan))
                } else {
                    None
                }
            });
            self.layout = Layout::build(
                &self.sizes,
                layout_view,
                width,
                self.view_mode,
                single,
                fit_height,
            );
            self.layout_view = Some((layout_view, fit_height));
            self.layout_dirty = false;
            self.page_sizes.layout_applied();
            if let (Some(p), Some(x)) = (&mut anchor, local_x) {
                let sheet = self.layout.sheets[p.page];
                p.x = self
                    .layout
                    .destination_x(sheet, width, sheet.pan_for_reading_x(width, x));
            }
            self.pending_position = anchor;
        } else if self.view_mode == viewport::ViewMode::Single && self.layout.single != single {
            self.layout.select_single(single, width);
        }
        if self.view.is_none_or(|old| {
            old.scale != view.scale
                || old.zoom != view.zoom
                || (view.zoom.is_fit_width()
                    && !self.fit_page
                    && old.available_width != view.available_width)
        }) {
            self.generation += 1;
            self.render_task = None;
            self.failed.clear();
        }
        self.view = Some(view);
        self.viewport_width = width;
        self.viewport_height = height;
        if let Some((_, anchor)) = wheel_anchor {
            let pan = self.layout.pan_for_anchor(&anchor, size(width, height));
            self.scroll.set_offset(point(px(-pan.x), px(-pan.y)));
            self.pending_position = None;
        } else if let Some(p) = self.pending_position.take() {
            let anchor = if self.view_mode == viewport::ViewMode::Single {
                p.page
            } else {
                p.viewport_page.unwrap_or(p.page)
            };
            let y = self
                .layout
                .offset(anchor, p.y)
                .min((self.layout.height - height).max(0.));
            self.scroll.set_offset(point(
                px(-p.x * (self.layout.width - width).max(0.)),
                px(-y),
            ));
        }
        let y =
            (-f32::from(self.scroll.offset().y)).clamp(0., (self.layout.height - height).max(0.));
        self.visible = self.layout.visible(y, height);
        if self.page_sizes.needs_layout(self.visible.clone()) {
            cx.notify();
        }
        let max_y = (self.layout.height - height).max(0.);
        self.navigation_target = self.navigation_target.filter(|i| self.visible.contains(i));
        let current = self.navigation_target.unwrap_or_else(|| {
            if self.view_mode == viewport::ViewMode::Single {
                single
            } else if max_y > 0. && y >= max_y - 0.5 {
                self.count - 1
            } else {
                self.layout.anchor(y).0
            }
        });
        if current != self.page {
            self.page = current;
            self.outline.clicked = None;
            self.pages_scroll
                .scroll_to_item(current, ScrollStrategy::Top);
        }
        self.track_position(cx);
        self.prepare_rasters(view, layout_view, fit_height, window, cx);
        self.prepare_tiles(view, layout_view, fit_height, window, cx);
        self.prepare_chapter_anchors(cx);
        self.prepare_annotations_summary(cx);
        self.measure_page_sizes(cx);
    }

    fn go_to(&mut self, index: usize, cx: &mut Context<Self>) {
        self.go_to_at(index, None, cx);
    }

    pub(super) fn go_to_at(&mut self, index: usize, y: Option<f32>, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening {
            return;
        }
        self.cancel_page_interaction();
        if let Some(mut position) = self.current_position() {
            position.page = index.min(self.count - 1);
            position.viewport_page = None;
            position.y = y.map_or(0., |v| (v - 0.12).clamp(0., 0.95));
            if matches!(
                self.view_mode,
                viewport::ViewMode::Facing | viewport::ViewMode::Cover
            ) {
                let max_x = (self.layout.width - self.viewport_width).max(0.);
                if max_x > 0. {
                    position.x = (self.layout.sheets[position.page].left / max_x).clamp(0., 1.);
                }
            }
            self.outline.clicked = None;
            self.page = position.page;
            self.navigation_target = Some(position.page);
            self.pending_position = Some(position);
            self.pages_scroll
                .scroll_to_item(self.page, ScrollStrategy::Center);
            cx.notify();
        }
    }

    fn turn(&mut self, delta: isize, _window: &Window, cx: &mut Context<Self>) {
        if self.count > 0 {
            let index = self.page.saturating_add_signed(delta).min(self.count - 1);
            if index != self.page {
                self.go_to(index, cx);
            }
        }
    }

    fn resize_page(&mut self, delta: i16, _window: &Window, cx: &mut Context<Self>) {
        if let Some(zoom) = viewport::step_zoom(self.percent(), delta) {
            self.set_zoom(zoom, false, cx);
        }
    }

    fn toggle_fit_width(&mut self, cx: &mut Context<Self>) {
        let zoom = if self.fit_page {
            self.zoom
        } else {
            self.zoom.toggle_fit_width()
        };
        self.set_zoom(zoom, false, cx);
    }

    fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.set_zoom_percent(100, cx);
    }

    fn set_zoom_percent(&mut self, percent: u16, cx: &mut Context<Self>) {
        self.set_zoom(
            Zoom::Percent(percent.clamp(Zoom::MIN_PERCENT, Zoom::MAX_PERCENT)),
            false,
            cx,
        );
    }

    fn set_zoom(&mut self, zoom: Zoom, fit_page: bool, cx: &mut Context<Self>) {
        if self.path.is_none() || self.opening || (self.zoom == zoom && self.fit_page == fit_page) {
            return;
        }
        self.cancel_page_interaction();
        self.wheel_anchor = None;
        self.zoom = zoom;
        self.fit_page = fit_page;
        cx.notify();
    }

    fn percent(&self) -> u16 {
        match self.zoom {
            Zoom::Percent(percent) => percent,
            Zoom::FitWidth { previous_percent } => self.view.map_or(previous_percent, |view| {
                Viewport {
                    zoom: self.zoom,
                    ..view
                }
                .percent(self.sizes[self.page])
            }),
        }
    }

    fn cancel_page_interaction(&mut self) {
        self.reading_mode_cursor = None;
        self.close_bookmark_menu();
        self.clear_selected_mark();
        self.sidebar_drag = None;
        self.scrollbar_drag = None;
        self.selection.end_gesture();
        self.interaction_generation += 1;
        self.page_interaction_task = None;
        self.definition = None;
        self.hide_selection_toolbar();
        if matches!(self.translation.mode, translation::DisplayMode::Popup(_)) {
            self.cancel_translation_request();
            self.translation.mode = translation::DisplayMode::Hidden;
        }
    }

    fn handle_navigation_button(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.count == 0
            || self.opening
            || self.unlock.is_some()
            || self.palette.open
            || self.snapshot.is_some()
        {
            return false;
        }
        self.step_link_history(forward, window, cx);
        true
    }

    fn open_settings(&mut self, section: Option<usize>, cx: &mut Context<Self>) {
        if !self.commit_text_box(cx) {
            return;
        }
        self.recent_open = false;
        self.dismiss_doc_tools();
        self.markup.close_panel();
        self.palette.open = false;
        cx.emit(TabRequest::Settings(section));
        cx.notify();
    }

    pub(crate) fn notify_settings_changed(&self, cx: &mut Context<Self>) {
        cx.emit(TabRequest::PreferencesChanged);
    }

    fn button(
        &self,
        name: &'static str,
        label: &'static str,
        colors: Colors,
        active: bool,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(name)
            .h(px(30.))
            .px_3()
            .rounded_md()
            .flex()
            .items_center()
            .justify_center()
            .tab_index(0)
            .focus(move |d| d.bg(colors.canvas).border_1().border_color(colors.accent))
            .whitespace_nowrap()
            .cursor_pointer()
            .text_size(gpui::rems(13. / 16.))
            .text_color(colors.ink)
            .when(active, |d| d.bg(colors.panel).text_color(colors.accent))
            .hover(move |d| d.bg(colors.canvas))
            .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
            .child(label)
    }

    fn recent_menu(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
        let viewport = window.viewport_size();
        let width = px(336.).min(viewport.width - px(16.));
        let anchor = if self.focus_mode {
            Bounds::default()
        } else {
            self.anchors.recent.get()
        };
        let left = anchor
            .left()
            .min(viewport.width - width - px(8.))
            .max(px(8.));
        let top = anchor.bottom().max(px(header::HEIGHT)) + px(4.);
        c.popup()
            .absolute()
            .left(left)
            .top(top)
            .w(width)
            .max_h((viewport.height - top - px(8.)).min(px(350.)).max(px(38.)))
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .shadow_md()
            .on_mouse_down_out(cx.listener(|r, e: &MouseDownEvent, _, cx| {
                if r.focus_mode || !r.anchors.recent.get().contains(&e.position) {
                    r.recent_open = false;
                    cx.notify();
                }
            }))
            .child(
                div()
                    .px(px(13.))
                    .py(px(8.))
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(c.muted)
                    .border_b_1()
                    .border_color(c.line)
                    .child(tr("最近打开")),
            )
            .child(
                div()
                    .id("recent-list")
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.recent_scroll)
                    .p(px(4.))
                    .when(self.session.recent.is_empty(), |d| {
                        d.child(div().p_2().text_color(c.muted).child(tr("暂无阅读记录")))
                    })
                    .children(self.session.recent.iter().enumerate().map(|(i, f)| {
                        self.recent_row("recent-entry", i, f, c, cx)
                            .when(i == self.recent_selected, |d| {
                                d.bg(c.selection_background(0.10))
                            })
                            .on_mouse_move(cx.listener(move |r, _, _, cx| {
                                if r.recent_selected != i {
                                    r.recent_selected = i;
                                    cx.notify();
                                }
                            }))
                    })),
            )
    }

    fn document_wheel(&mut self, event: &ScrollWheelEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.view_mode == viewport::ViewMode::Single && !event.modifiers.modified() {
            self.wheel_remainder = 0.;
            let max_y = (self.layout.height - self.viewport_height).max(0.);
            if max_y > 1. {
                let y = (-f32::from(self.scroll.offset().y)).clamp(0., max_y);
                let dy = match event.delta {
                    ScrollDelta::Lines(lines) => lines.y,
                    ScrollDelta::Pixels(pixels) => f32::from(pixels.y),
                };
                let at_boundary = (dy > 0. && y <= 1.) || (dy < 0. && y >= max_y - 1.);
                if !at_boundary {
                    self.page_wheel = Default::default();
                    return;
                }
            }
            if let Some(pages) = self.page_wheel.pages(event) {
                cx.stop_propagation();
                if pages != 0 {
                    self.turn(pages, w, cx);
                }
            }
            return;
        }
        self.page_wheel = Default::default();
        if !crate::shortcuts::is_primary_modifier(&event.modifiers) || event.modifiers.alt {
            self.wheel_remainder = 0.;
            return;
        }
        let delta = match event.delta {
            ScrollDelta::Lines(lines) => page_wheel::notches(lines.y) * 10.,
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) * 0.2,
        };
        if delta == 0. {
            return;
        }
        cx.stop_propagation();
        let Some(view) = self.view else { return };
        if self.opening || self.layout.sheets.is_empty() {
            return;
        }
        let origin = self.scroll.bounds().origin;
        let cursor = event.position - origin;
        let offset = self.scroll.offset();
        let anchor = self.layout.wheel_anchor(
            point(f32::from(cursor.x), f32::from(cursor.y)),
            point(-f32::from(offset.x), -f32::from(offset.y)),
            self.viewport_width,
        );
        let base = if self.zoom.is_fit_width() {
            Viewport {
                zoom: self.zoom,
                ..view
            }
            .percent(self.sizes[anchor.page])
        } else {
            self.percent()
        };
        let percent = viewport::wheel_percent(base, delta, &mut self.wheel_remainder);
        if base != percent {
            self.navigation_target = None;
            self.outline.clicked = None;
            self.set_zoom_percent(percent, cx);
            self.wheel_anchor = Some((self.zoom, anchor));
        }
    }

    fn reading_area(&self, c: Colors, window: &Window, cx: &Context<Self>) -> AnyElement {
        if self.count == 0 {
            if self.document_tab {
                let label = if self.unlock.is_some() {
                    tr("文档已加密")
                } else {
                    tr("正在打开文档…")
                };
                return div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .bg(c.canvas)
                    .text_color(c.muted)
                    .child(header::symbol("\u{e8a5}", 25., c.muted))
                    .child(label)
                    .into_any_element();
            }
            return self.welcome_view(c, cx);
        }
        let width = self.reading_width(window);
        let range = self.visible.start.saturating_sub(1)..(self.visible.end + 1).min(self.count);
        let pan =
            (-f32::from(self.scroll.offset().x)).clamp(0., (self.layout.width - width).max(0.));
        let mut extent = div()
            .relative()
            .flex_none()
            .w(px(self.layout.width))
            // Handle page turns and zoom before the parent scrolls, including below a short PDF.
            .h(px(self.layout.height.max(self.viewport_height)))
            .on_scroll_wheel(cx.listener(Self::document_wheel))
            .child(self.selection_mouse_capture(cx));
        for index in range {
            if self.view_mode == viewport::ViewMode::Single && index != self.layout.single {
                continue;
            }
            let slot = self.layout.sheets[index];
            let left = slot.screen_left(width, pan) + pan;
            let sheet = div()
                .absolute()
                .top(px(slot.top))
                .left(px(left))
                .w(px(slot.width))
                .h(px(slot.height));
            if let Some(raster) = self.cache.get(&index) {
                let page = sheet
                    .bg(rgb(0xffffff))
                    .shadow_sm()
                    .when(!c.dark, |d| d.border_1().border_color(c.line))
                    .id(("page-sheet", index))
                    .cursor(if self.notes.placing || self.markup_hint().is_some() {
                        CursorStyle::Crosshair
                    } else {
                        CursorStyle::IBeam
                    })
                    .child(raster_layer(
                        raster.image.clone(),
                        size(slot.width, slot.height),
                    ))
                    .when_some(self.tiles.layer(index), |page, detail| page.child(detail))
                    .when(
                        !raster.marks.is_empty() || self.annotations.page_has_marks(index),
                        |page| page.child(self.annotation_layer(index, cx)),
                    )
                    .when(
                        self.search.visible && !self.search.hits.is_empty(),
                        |page| page.child(self.highlight_layer(index, cx)),
                    )
                    .when(
                        !raster.links.is_empty()
                            && self.snapshot.is_none()
                            && !self.notes.placing
                            && self.markup_hint().is_none(),
                        |page| page.child(links::cursor_layer(raster.links.clone())),
                    )
                    .when(self.selection.result.is_some(), |page| {
                        page.child(self.selection_layer(index, cx))
                    });
                let page = self.add_note_markers(page, index, raster, cx);
                extent = extent.child(self.markup_sheet(page, index, c, cx));
            } else {
                let label = if self.failed.contains_key(&index) {
                    tr("页面无法显示")
                } else {
                    tr("正在载入")
                };
                extent = extent.child(
                    sheet
                        .bg(c.paper)
                        .border_1()
                        .border_color(c.line)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .text_color(c.muted)
                        .child(crate::tr_format!(
                            "第 {} 页 · {label}",
                            "Page {} · {label}",
                            index + 1
                        )),
                );
            }
        }
        if self.snapshot.is_some() {
            extent = extent.child(self.snapshot_overlay(c, cx));
        }
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .child(
                div()
                    .id("document-scroll")
                    .size_full()
                    .overflow_scroll()
                    .track_scroll(&self.scroll)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::selection_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::selection_right_click))
                    .on_scroll_wheel(cx.listener(|r, _, _, cx| {
                        if r.navigation_target.take().is_some() {
                            r.outline.clicked = None;
                            cx.notify();
                        }
                        if r.definition.is_some()
                            || r.selection.has_lookup_interaction()
                            || r.page_interaction_task.is_some()
                            || r.translation.toolbar_at.is_some()
                            || matches!(r.translation.mode, translation::DisplayMode::Popup(_))
                        {
                            r.cancel_page_interaction();
                            cx.notify();
                        }
                    }))
                    .child(extent),
            )
            .when_some(self.document_scrollbar(c, cx), |d, bar| d.child(bar))
            .when_some(
                self.snapshot.as_ref().filter(|_| !self.snapshot_dragging()),
                |d, snapshot| d.child(self.snapshot_bar(snapshot, c, window, cx)),
            )
            .into_any_element()
    }

    fn page_navigation(&self, c: Colors, width: f32, overlay: bool, cx: &Context<Self>) -> Div {
        if self.search.results_open {
            return self.search_results(c, width, overlay, cx);
        }
        let list = match self.outline.tab {
            outline_panel::NavigationTab::Outline => self.outline_list(c, cx),
            outline_panel::NavigationTab::Bookmarks => self.bookmark_list(c, cx),
            outline_panel::NavigationTab::Pages => self.preview_list(c, cx),
            outline_panel::NavigationTab::Annotations => self.annotations_list(c, cx),
        };
        div()
            .w(px(width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .when(overlay, |d| {
                d.absolute().left_0().top_0().shadow_md().occlude()
            })
            .bg(c.panel)
            .border_r_1()
            .border_color(c.line)
            .px(px(6.))
            .pt(px(6.))
            .child(self.navigation_tabs(c, width, cx))
            .child(list)
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus_mode = self.zen_mode || window.is_fullscreen();
        if self.count > 0 {
            self.scroll_selection(window, cx);
            self.prepare_view(window, cx);
            self.prepare_reference(window, cx);
        }
        let c = self.colors(window);
        let mut root = div()
            .id(("reader-root", cx.entity_id().as_u64()))
            .relative()
            .tab_group()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .font_family(self.prefs.ui_font.clone())
            .text_size(gpui::rems(13. / 16.))
            .bg(c.canvas)
            .text_color(c.ink)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|r, _, w, cx| {
                    if r.handle_navigation_button(false, w, cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|r, _, w, cx| {
                    if r.handle_navigation_button(true, w, cx) {
                        cx.stop_propagation();
                    }
                }),
            )
            .when(!self.focus_mode, |r| r.child(self.title_bar(c, window, cx)))
            .when(self.zen_mode, |r| {
                r.child(self.zen_title_bar(c, window, cx))
            });
        if self.document_tab
            && !self.focus_mode
            && let Some(workspace) = self.workspace.upgrade()
        {
            let width = self.sidebar_header_width(window);
            root = root.child(workspace.read(cx).tab_bar(
                workspace.downgrade(),
                c,
                window,
                &self.prefs.ui_font,
                width,
                self.sidebar_header(c, width),
            ));
        }
        if self.search.visible {
            root = root.child(self.search_bar(c, cx));
        }
        let panel =
            !self.focus_mode && (self.pages_open || self.search.results_open) && self.count > 0;
        if !panel
            || self.search.results_open
            || self.outline.tab != outline_panel::NavigationTab::Pages
        {
            self.release_thumbnails(window, cx);
        }
        let overlay = window.viewport_size().width < px(820.);
        let panel_width = self.sidebar_width(window);
        root = root.child(
            div()
                // A focusable ancestor cancels native caption mouse handling in GPUI.
                .id("reader-content")
                .track_focus(&self.focus)
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .when(panel && !overlay, |d| {
                    d.child(self.page_navigation(c, panel_width, false, cx))
                })
                .child(self.reading_area(c, window, cx))
                .when_some(self.reference.as_ref(), |d, reference| {
                    d.child(self.reference_panel(reference, c, window, cx))
                })
                .when_some(self.translation_sidebar(c, window, cx), |d, panel| {
                    d.child(panel)
                })
                .when(panel && overlay, |d| {
                    d.child(div().absolute().inset_0().occlude().on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|r, _, w, cx| {
                            r.toggle_pages(w, cx);
                            cx.stop_propagation();
                        }),
                    ))
                })
                .when(panel && overlay, |d| {
                    d.child(self.page_navigation(c, panel_width, true, cx))
                })
                .when(panel, |d| d.child(self.sidebar_divider(c, panel_width, cx))),
        );
        if !self.focus_mode {
            root = root.child(self.footer_bar(panel, c, window, cx));
        }
        if let Some(panel) = self.markup_panel(c, window, cx) {
            root = root.child(panel);
        }
        if let Some(panel) = self.doc_tools_panel(c, window, cx) {
            root = root.child(panel);
        }
        if let Some(card) = self.note_card(c, window, cx) {
            root = root.child(card);
        }
        if let Some(card) = self.definition_card(c, window, cx) {
            root = root.child(card);
        }
        if let Some(toolbar) = self.translation_toolbar(c, cx) {
            root = root.child(toolbar);
        }
        if let Some(card) = self.translation_popup(c, window, cx) {
            root = root.child(card);
        }
        if self.recent_open {
            root = root.child(self.recent_menu(c, window, cx));
        }
        if let Some(cursor) = self.reading_mode_cursor {
            root = root.child(self.reading_modes_menu(cursor, c, window, cx));
        }
        if let Some(menu) = self.selection_menu(c, cx) {
            root = root.child(menu);
        }
        if let Some(menu) = self.bookmark_menu(c, cx) {
            root = root.child(menu);
        }
        if let Some(prompt) = self.unlock_card(c, window, cx) {
            root = root.child(prompt);
        }
        if self.palette.open {
            root = root.child(self.palette_panel(c, window, cx));
        }
        root
    }
}
