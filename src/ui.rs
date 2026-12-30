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

mod auto_crop;
mod commands;
mod definition;
mod doc_tools;
mod file_labels;
pub(crate) use file_labels::file_details;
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
mod practice;
mod properties;
mod reading_modes;
mod reference;
mod render_cache;
use render_cache::{Raster, raster_bounds, raster_layer};
mod scrollbar;
pub(crate) use scrollbar::ScrollBar;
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
use crate::session::{ReadingPosition, ReadingProgress, Session};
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
    selected: Hsla,
    custom_selection: Option<Hsla>,
}

pub(crate) fn switch_track(
    checked: bool,
    accent: u32,
    on_accent: u32,
    panel: u32,
    muted: u32,
) -> Div {
    div()
        .w(px(34.))
        .h(px(19.))
        .flex_none()
        .rounded_full()
        .border_1()
        .border_color(rgb(if checked { accent } else { muted }))
        .px(px(2.))
        .flex()
        .items_center()
        .when(checked, |d| d.justify_end())
        .bg(rgb(if checked { accent } else { panel }))
        .child(
            div()
                .size(px(13.))
                .rounded_full()
                .bg(rgb(if checked { on_accent } else { muted })),
        )
}

impl Colors {
    fn hairline(self) -> Hsla {
        self.line.opacity(0.65)
    }

    fn popup(self) -> Div {
        div()
            .rounded(px(10.))
            .bg(self.paper)
            .border_1()
            .border_color(self.line)
            .shadow_md()
    }

    fn tooltip(self) -> Div {
        div()
            .rounded(px(6.))
            .bg(self.paper)
            .border_1()
            .border_color(self.line.opacity(0.85))
            .px(px(10.))
            .py(px(6.))
            .line_height(relative(1.4))
            .shadow_md()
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
            selected: rgb(colors.selected).into(),
            custom_selection: (prefs.palette == crate::preferences::Palette::Custom)
                .then(|| rgb(colors.selected).into()),
        }
    }

    fn selection_background(self, opacity: f32) -> Hsla {
        self.custom_selection
            .unwrap_or_else(|| self.accent.opacity(opacity))
    }

    // Small text on a tint of its own accent needs more contrast. Custom
    // palettes already resolve an accent against the exact selection color.
    fn accent_on_selection(self) -> Hsla {
        if self.custom_selection.is_some() {
            self.accent
        } else {
            self.accent.blend(self.ink.opacity(0.25))
        }
    }

    fn muted_on_selection(self) -> Hsla {
        self.muted.blend(self.ink.opacity(0.15))
    }
}

#[derive(Default)]
struct OverlayAnchors {
    recent: Rc<Cell<Bounds<Pixels>>>,
    chapters: Rc<Cell<Bounds<Pixels>>>,
    tab_list: Rc<Cell<Bounds<Pixels>>>,
    reading_mode: Rc<Cell<Bounds<Pixels>>>,
    zoom: Rc<Cell<Bounds<Pixels>>>,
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
    auto_crop: auto_crop::AutoCrop,
    layout_dirty: bool,
    layout_view: Option<(Viewport, Option<f32>)>,
    layout: Layout,
    visible: Range<usize>,
    page: usize,
    page_entry: Option<page_number::PageEntry>,
    print_offset: Option<i32>,
    print_notice: Option<(String, Task<()>)>,
    navigation_target: Option<usize>,
    links: LinkHistory,
    link_preview: Option<links::LinkPreview>,
    count: usize,
    zoom: Zoom,
    opening: bool,
    restoring_session_tab: bool,
    busy_picker: bool,
    render_task: Option<(usize, bool, Vec<usize>, Task<()>)>,
    page_interaction_task: Option<Task<()>>,
    cache: HashMap<usize, Raster>,
    tiles: tiles::TileCache,
    split: Option<tabs::Split>,
    reference: Option<reference::ReferencePage>,
    reference_ratio: f32,
    reference_drag: Option<f32>,
    snapshot: Option<snapshot::Snapshot>,
    snapshot_output: Option<Task<()>>,
    failed: HashMap<usize, Vec<usize>>,
    pub(crate) session: crate::session::Session,
    reopen_view: Option<tabs::ClosedView>,
    pending_position: Option<ReadingPosition>,
    last_position: Option<ReadingProgress>,
    last_saved_position: Option<ReadingProgress>,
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
    view_menu: Option<(reading_modes::ViewMenu, usize)>,
    anchors: OverlayAnchors,
    workspace_sidebar: Rc<sidebar::WorkspaceSidebar>,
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
    sidebar_focus: FocusHandle,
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
        workspace_sidebar: Rc<sidebar::WorkspaceSidebar>,
        defaults: Option<&Entity<Reader>>,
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
            auto_crop: Default::default(),
            layout_dirty: false,
            layout_view: None,
            visible: 0..0,
            interaction_generation: 0,
            path: None,
            page: 0,
            page_entry: None,
            print_offset: None,
            print_notice: None,
            navigation_target: None,
            links: LinkHistory::default(),
            link_preview: None,
            count: 0,
            opening: false,
            restoring_session_tab: false,
            busy_picker: false,
            render_task: None,
            page_interaction_task: None,
            cache: HashMap::new(),
            tiles: Default::default(),
            split: None,
            reference: None,
            reference_ratio: 0.5,
            reference_drag: None,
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
            view_menu: None,
            anchors: OverlayAnchors::default(),
            workspace_sidebar,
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
            sidebar_focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            icon,
        }
    }

    pub(crate) fn open(&mut self, path: PathBuf, _window: &Window, cx: &mut Context<Self>) {
        self.palette.mode = None;
        cx.emit(TabRequest::Open(vec![path]));
    }

    pub(crate) fn open_markdown(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.palette.mode = None;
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
            || self.unlock.is_some()
            || self.saving_annotations()
            || self.tools_busy()
            || self.has_edits_to_save()
        {
            self.message =
                tr("当前有未保存的修改或后台任务正在进行，暂时无法从磁盘重新加载。").into();
            cx.notify();
            return;
        }
        if self.markup.draft_cleanup_pending
            && let Err(error) = self.clear_markup_draft()
        {
            self.message = error;
            cx.notify();
            return;
        }
        // A reload restores the reference from ClosedView. Detach the live
        // comparison first so the restored reference owns the only right pane.
        self.end_split(window, cx);
        self.reopen_view = Some(tabs::ClosedView::capture(self, &path));
        self.reset_images(Some(window), cx);
        self.release_thumbnails(window, cx);
        self.start_open(path, cx);
    }

    fn start_open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.start_open_with_password(path, None, cx);
    }

    fn remembers_progress(&self) -> bool {
        self.remember_open_file && self.prefs.remember_position
    }

    fn remembered_progress(&self, path: &std::path::Path) -> Option<ReadingProgress> {
        if self.remembers_progress() {
            self.session.progress(path)
        } else {
            None
        }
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
        self.page_entry = None;
        self.print_notice = None;
        self.message.clear();
        self.opening = true;
        self.end_snapshot();
        self.palette.mode = None;
        self.dismiss_search(cx);
        self.search.input.update(cx, |input, cx| input.clear(cx));
        self.next_id += 1;
        let id = self.next_id;
        let tried_password = password.is_some();
        let preferred_page = tabs::ClosedView::resolve(
            self.reopen_view,
            self.remembered_progress(&path),
            self.remembers_progress(),
        )
        .map_or(0, |p| p.position.page);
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
                                r.session.opened_with_calibration(
                                    &path,
                                    r.reopen_view.and_then(|view| view.print_offset),
                                )
                            };
                            if let Err(e) = history {
                                r.message = e;
                            }
                        }
                        r.restoring_session_tab = false;
                        let remembered = r.remembered_progress(&path);
                        let reopened = r.reopen_view.take();
                        let initial =
                            tabs::ClosedView::resolve(reopened, remembered, r.remembers_progress());
                        let position = initial
                            .map(|p| p.position)
                            .unwrap_or(ReadingPosition {
                                zoom: Some(r.prefs.default_zoom),
                                ..ReadingPosition::default()
                            })
                            .for_document(sizes.len());
                        r.document_id = id;
                        r.selection = Default::default();
                        r.annotations = Default::default();
                        r.tools = Default::default();
                        r.notes = Default::default();
                        r.reset_translation_for_document(cx);
                        r.clear_marks();
                        r.can_annotate = opened.can_annotate;
                        r.properties = opened.properties;
                        r.print_offset = r.session.print_offset(&path);
                        r.path = Some(path);
                        r.count = sizes.len();
                        r.sizes = sizes;
                        r.page_sizes = page_sizes::PageSizeLoader::new(r.count, opened.measured);
                        r.restore_markup_draft(draft, cx);
                        r.wheel_remainder = 0.;
                        r.page_wheel = Default::default();
                        r.wheel_anchor = None;
                        let navigation = r.outline.tab;
                        r.outline = Default::default();
                        r.outline.tab = navigation;
                        if r.sidebar_open() && navigation == outline_panel::NavigationTab::Bookmarks
                        {
                            r.show_bookmarks(cx);
                        }
                        r.markup.reset_summary();
                        r.page = position.page;
                        r.navigation_target = initial.map(|_| r.page);
                        r.links.back.clear();
                        r.links.forward.clear();
                        r.zoom = position.zoom_mode(r.prefs.default_zoom);
                        r.view_mode = position.view_mode.unwrap_or(r.prefs.default_view);
                        r.fit_page = position.fit_page;
                        r.auto_crop.enabled = position.auto_crop;
                        r.pending_position = Some(position);
                        if let Some(view) = reopened {
                            r.zen_mode = view.zen;
                        }
                        r.restore_reference(initial.and_then(|p| p.reference));
                        r.last_position = remembered;
                        r.last_saved_position = remembered;
                        r.view = None;
                        cx.emit(TabRequest::Opened);
                        r.pages_scroll
                            .scroll_to_item(r.page, ScrollStrategy::Center);
                    }
                    Ok(_) => r.open_failed(tr("PDF 中没有可显示的页面。").into(), cx),
                    Err(e) if e == crate::pdf::PASSWORD_REQUIRED => {
                        r.palette.mode = None;
                        cx.emit(TabRequest::ContinueOpening);
                        r.unlock = Some(unlock::Prompt::new(path, tried_password, cx));
                    }
                    Err(e) => r.open_failed(e, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_failed(&mut self, error: String, cx: &mut Context<Self>) {
        // The worker replaces an open document only after the new PDF loads.
        // A failed refresh must not close the tab containing the previous version.
        if self.path.is_some() {
            self.reopen_view = None;
            self.message = crate::tr_format!(
                "重新加载失败，仍显示之前的版本。{error}",
                "Reload failed. Showing the previous version. {error}"
            );
            cx.emit(TabRequest::ContinueOpening);
        } else {
            cx.emit(TabRequest::Failed(error));
        }
    }

    fn pick(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.busy_picker {
            return;
        }
        self.palette.mode = None;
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
        f32::from(window.viewport_size().width) - self.docked_sidebar_width(window)
    }

    fn reading_width(&self, window: &Window) -> f32 {
        if let Some(width) = self.split_width() {
            return width;
        }
        (self.document_area_width(window)
            - self.reference_width(window)
            - self.translation_sidebar_width(window))
        .max(1.)
    }

    fn toggle_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0 || self.focus_mode {
            return;
        }
        self.cancel_page_interaction();
        let open = !self.sidebar_visible(window);
        if open
            && self.snapshot.is_some()
            && sidebar::overlays_document(f32::from(window.viewport_size().width))
        {
            // Switching to overlay navigation leaves capture mode, but should
            // never cancel a pending image copy or save.
            if self.snapshot_output.is_some() {
                return;
            }
            self.end_snapshot();
        }
        self.workspace_sidebar.set_open_manual(open);
        if open && self.outline.empty_outline() {
            self.outline.tab = outline_panel::NavigationTab::Pages;
        }
        self.search.results_open = false;
        if !open {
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
            available_width =
                available_width.min((self.split_height(window) - 44.).max(1.) * (w / h) as f32);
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
        let mut position = self.viewport_position()?;
        if let Some(split) = &self.split {
            split.suspended.restore_pan(&mut position);
        }
        Some(position)
    }

    fn viewport_position(&self) -> Option<ReadingPosition> {
        if let Some(mut position) = self.pending_position {
            position.page_count = Some(self.count);
            position.view_mode = Some(self.view_mode);
            position.fit_page = self.fit_page;
            position.auto_crop = self.auto_crop.enabled;
            return Some(position.with_zoom(self.zoom));
        }
        self.view?;
        let offset = self.scroll.offset();
        let y =
            (-f32::from(offset.y)).clamp(0., (self.layout.height - self.viewport_height).max(0.));
        let (mut page, mut fraction) = self.layout.anchor(y);
        if self
            .layout
            .sheets
            .get(self.page)
            .is_some_and(|s| s.row_top == self.layout.sheets[page].row_top)
        {
            page = self.page;
            fraction = self.layout.sheets[page].anchor_y(y);
        }
        let max_x = (self.layout.width - self.viewport_width).max(0.);
        Some(
            ReadingPosition {
                page: self.page,
                page_count: Some(self.count),
                viewport_page: (page != self.page).then_some(page),
                view_mode: Some(self.view_mode),
                fit_page: self.fit_page,
                auto_crop: self.auto_crop.enabled,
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

    fn current_progress(&self) -> Option<ReadingProgress> {
        Some(ReadingProgress {
            position: self.current_position()?,
            reference: self.reference_snapshot(),
        })
    }

    fn flush_position(&mut self) {
        self.save_task = None;
        if !self.remembers_progress() {
            return;
        }
        if let (Some(path), Some(position)) = (&self.path, self.current_progress()) {
            // Avoid rewriting progress when the view has not moved.
            if self.last_saved_position != Some(position) {
                self.last_saved_position = Some(position);
                crate::persistence::save_position(path.clone(), position);
            }
        }
    }

    fn track_position(&mut self, cx: &mut Context<Self>) {
        let current = self.current_progress();
        if current == self.last_position {
            return;
        }
        self.last_position = current;
        if self.remembers_progress() {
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

    fn content_top(&self) -> f32 {
        self.title_bar_height()
            + self.tab_height()
            + if self.search.visible {
                search::BAR_HEIGHT
            } else {
                0.
            }
    }

    fn chrome_height(&self) -> f32 {
        self.content_top() + if self.focus_mode { 0. } else { footer::HEIGHT }
    }
    fn prepare_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare_crop(cx);
        if self.layout.mode != self.view_mode {
            self.page_wheel = Default::default();
        }
        let width = self.reading_width(window);
        let height = (self.split_height(window)).max(1.);
        let single = self
            .navigation_target
            .or(self.pending_position.map(|p| p.page))
            .unwrap_or(self.page)
            .min(self.count - 1);
        let view = self.viewport(self.effective_zoom(), window);
        let wheel_anchor = self
            .wheel_anchor
            .take()
            .filter(|(target, _)| *target == view.zoom && self.pending_position.is_none());
        let fit_height = self
            .fit_page
            .then_some((self.split_height(window) - 44.).max(1.));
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
        let needs_layout = self.layout_dirty
            || self.page_sizes.needs_layout(self.visible.clone())
            || self.page_sizes.needs_layout(single..single + 1)
            || self.view.is_none()
            || self.layout_view != Some((layout_view, fit_height))
            || self.viewport_width != width
            || self.layout.mode != self.view_mode;
        let before_reflow = if needs_layout || self.viewport_height != height {
            self.split_anchor()
        } else {
            None
        };
        if needs_layout {
            let mut anchor = self.viewport_position();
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
                |index| self.auto_crop.margins(index),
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
        self.align_pending_hit();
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
        self.follow_split(before_reflow, cx);
        self.prepare_rasters(layout_view, fit_height, window, cx);
        self.prepare_tiles(layout_view, fit_height, window, cx);
        self.prepare_chapter_anchors(window, cx);
        self.prepare_bookmarks(window, cx);
        self.prepare_annotations_summary(cx);
        self.measure_page_sizes(cx);
        self.prepare_reference(window, cx);
        self.track_position(cx);
    }

    // Explicit jumps participate in Alt+Left. Sequential turns and scrolling do not.
    fn go_to(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.count && index != self.page && !self.opening {
            self.remember_jump();
        }
        self.scroll_to_page(index, cx);
    }

    fn scroll_to_page(&mut self, index: usize, cx: &mut Context<Self>) {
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
                if max_x > 0.
                    && let Some(sheet) = self.layout.sheets.get(position.page)
                {
                    position.x = (sheet.left / max_x).clamp(0., 1.);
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
                self.scroll_to_page(index, cx);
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
            self.effective_zoom().toggle_fit_width()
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
        if self.path.is_none() || self.opening {
            return;
        }
        let was_fitted = self.clear_temporary_fit();
        if !was_fitted && self.zoom == zoom && self.fit_page == fit_page {
            return;
        }
        self.cancel_page_interaction();
        self.wheel_anchor = None;
        self.zoom = zoom;
        self.fit_page = fit_page;
        cx.notify();
    }

    fn percent(&self) -> u16 {
        self.page_percent(self.page)
    }

    fn page_percent(&self, index: usize) -> u16 {
        match self.effective_zoom() {
            Zoom::Percent(percent) => percent,
            Zoom::FitWidth { previous_percent } => self.view.map_or(previous_percent, |view| {
                let (layout_view, fit_height) = self.layout_view.unwrap_or((view, None));
                self.layout.sheets[index]
                    .margins
                    .page_view(
                        self.sizes[index],
                        Viewport {
                            zoom: self.effective_zoom(),
                            ..layout_view
                        },
                        fit_height,
                    )
                    .percent(self.sizes[index])
            }),
        }
    }

    fn cancel_page_interaction(&mut self) {
        self.search.pending_reveal = None;
        self.view_menu = None;
        self.close_bookmark_menu();
        self.clear_selected_mark();
        self.sidebar_drag = None;
        self.reference_drag = None;
        if let Some(reference) = &mut self.reference {
            reference.pan = None;
        }
        self.scrollbar_drag = None;
        self.selection.end_gesture();
        self.interaction_generation += 1;
        self.page_interaction_task = None;
        self.definition = None;
        self.hide_selection_toolbar();
        if matches!(self.translation.mode, translation::DisplayMode::Popup(_)) {
            self.cancel_translation_request();
            self.translation.hide();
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
            || self.palette.mode.is_some()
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
        self.dismiss_doc_tools();
        self.markup.close_panel();
        self.palette.mode = None;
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
            .min_h(rems(1.35))
            .px(px(12.))
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .flex()
            .items_center()
            .justify_center()
            .tab_index(0)
            .focus(move |d| d.border_color(colors.accent))
            .whitespace_nowrap()
            .cursor_pointer()
            .text_size(gpui::rems(13. / 16.))
            .text_color(colors.ink)
            .when(active, |d| {
                d.bg(colors.selected)
                    .text_color(colors.accent)
                    .font_weight(FontWeight::MEDIUM)
            })
            .hover(move |d| {
                if active {
                    d.border_color(colors.accent)
                } else {
                    d.bg(colors.panel)
                }
            })
            .active(move |d| d.bg(colors.selected).text_color(colors.accent))
            .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
            .child(label)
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
        if self.opening || self.view.is_none() || self.layout.sheets.is_empty() {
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
        let base = self.page_percent(anchor.page);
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
            return self.welcome_view(c, window, cx);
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
            let cropped = slot.margins != viewport::Margins::default();
            let sheet = div()
                .absolute()
                .top(px(if cropped { -slot.inset_y() } else { slot.top }))
                .left(px(if cropped { -slot.inset_x() } else { left }))
                .w(px(slot.width))
                .h(px(slot.height));
            let content = if let Some(raster) = self.cache.get(&index) {
                let page = sheet
                    .bg(rgb(0xffffff))
                    .when(!cropped, |d| {
                        d.shadow_sm()
                            .when(!c.dark, |d| d.border_1().border_color(c.line))
                    })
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
                        |page| page.child(self.link_cursor_layer(index, raster.links.clone(), cx)),
                    )
                    .when(self.selection.result.is_some(), |page| {
                        page.child(self.selection_layer(index, cx))
                    });
                let page = self.add_note_markers(page, index, raster, cx);
                self.markup_sheet(page, index, c, cx).into_any_element()
            } else {
                let label = if self.failed.contains_key(&index) {
                    tr("页面无法显示")
                } else {
                    tr("正在载入")
                };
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
                    ))
                    .into_any_element()
            };
            // Clip the entire original page as a unit. All overlays and input
            // coordinates still use the same uncropped, rotated PDF geometry.
            extent = if cropped {
                extent.child(
                    div()
                        .absolute()
                        .top(px(slot.row_top))
                        .left(px(left + slot.inset_x()))
                        .w(px(slot.visible_width()))
                        .h(px(slot.visible_height()))
                        .overflow_hidden()
                        .shadow_sm()
                        .child(content),
                )
            } else {
                extent.child(content)
            };
        }
        if self.snapshot.is_some() {
            extent = extent.child(self.snapshot_overlay(c, window, cx));
        }
        if self.secondary() {
            // Right pane is a reading surface. Keep the scrollbar and wheel,
            // but don't edit annotations through a hidden tool or draft.
            extent = extent.child(div().absolute().inset_0().block_mouse_except_scroll());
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
                    .when(!self.secondary(), |d| {
                        d.on_mouse_down(MouseButton::Left, cx.listener(Self::selection_down))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(Self::selection_right_click),
                            )
                    })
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
            .when(self.snapshot.is_none(), |d| {
                d.child(
                    ScrollBar::horizontal("document-scroll-x", &self.scroll, c.muted).on_start(
                        cx.listener(|r, _, _, cx| {
                            r.cancel_page_interaction();
                            r.pending_position = None;
                            r.wheel_anchor = None;
                            cx.notify();
                        }),
                    ),
                )
            })
            .when_some(
                self.snapshot.as_ref().filter(|_| !self.snapshot_dragging()),
                |d, snapshot| d.child(self.snapshot_bar(snapshot, c, window, cx)),
            )
            .into_any_element()
    }

    fn page_navigation(
        &self,
        c: Colors,
        width: f32,
        overlay: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        if self.search.results_open {
            return self
                .search_results(c, width, overlay, cx)
                .track_focus(&self.sidebar_focus);
        }
        let list = match self.outline.tab {
            outline_panel::NavigationTab::Outline => self.outline_list(c, cx),
            outline_panel::NavigationTab::Bookmarks => self.bookmark_list(c, cx),
            outline_panel::NavigationTab::Pages => self.preview_list(c, cx),
            outline_panel::NavigationTab::Annotations => {
                self.annotations_list(c, width, window, cx)
            }
        };
        div()
            .track_focus(&self.sidebar_focus)
            .w(px(width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .when(overlay, |d| {
                d.absolute()
                    .left_0()
                    .top_0()
                    .rounded_r(px(10.))
                    .shadow_lg()
                    .occlude()
            })
            .bg(c.panel)
            .border_r_1()
            .border_color(c.hairline())
            .px(px(8.))
            .pt(px(4.))
            .pb(px(6.))
            .child(self.navigation_tabs(c, width, window, cx))
            .child(list)
    }
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.secondary() {
            self.focus_mode = true;
            if self.count > 0 {
                self.prepare_view(window, cx);
            }
            return self.secondary_view(window, cx);
        }
        self.focus_mode = self.zen_mode || window.is_fullscreen();
        if self.count > 0 {
            self.scroll_selection(window, cx);
            self.prepare_view(window, cx);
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
            root = root.child(workspace.read(cx).tab_bar(self, c, window, cx));
        }
        if self.search.visible {
            root = root.child(self.search_bar(c, window, cx));
        }
        let panel = self.sidebar_visible(window);
        if !panel
            || self.search.results_open
            || self.outline.tab != outline_panel::NavigationTab::Pages
        {
            self.release_thumbnails(window, cx);
        }
        let overlay = sidebar::overlays_document(f32::from(window.viewport_size().width));
        let panel_width = self.sidebar_width(window);
        root = root.child(
            div()
                // A focusable ancestor cancels native caption mouse handling in GPUI.
                .id("reader-content")
                .map(|d| {
                    if let Some(ws) = self.workspace.upgrade() {
                        ws.read(cx).drop_target(d, self.workspace.clone(), c)
                    } else {
                        d
                    }
                })
                .track_focus(&self.focus)
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .when(panel && !overlay, |d| {
                    d.child(self.page_navigation(c, panel_width, false, window, cx))
                })
                .child(self.reading_area(c, window, cx))
                .when_some(self.reference.as_ref(), |d, reference| {
                    d.child(self.reference_panel(reference, c, window, cx))
                        .child(self.reference_divider(c, window, cx))
                })
                .when_some(self.split_panel(window), |d, panel| {
                    d.child(panel).child(self.reference_divider(c, window, cx))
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
                    d.child(self.page_navigation(c, panel_width, true, window, cx))
                })
                .when(panel, |d| d.child(self.sidebar_divider(c, panel_width, cx))),
        );
        if !self.focus_mode && (self.document_tab || !self.message.is_empty()) {
            root = root.child(self.footer_bar(c, window, cx));
        }
        if let Some(preview) = self.link_preview_panel(c, window, cx) {
            root = root.child(preview);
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
        if let Some(toolbar) = self.translation_toolbar(c, window, cx) {
            root = root.child(toolbar);
        }
        if let Some(card) = self.translation_popup(c, window, cx) {
            root = root.child(card);
        }
        if let Some(banner) = self.save_error_banner(c, window, cx) {
            root = root.child(banner);
        }
        if let Some((menu, cursor)) = self.view_menu {
            root = root.child(self.view_menu_popup(menu, cursor, c, window, cx));
        }
        if let Some(menu) = self.selection_menu(c, window, cx) {
            root = root.child(menu);
        }
        if let Some(menu) = self.bookmark_menu(c, cx) {
            root = root.child(menu);
        }
        if let Some(panel) = self.page_entry_panel(c, window, cx) {
            root = root.child(panel);
        }
        if let Some(prompt) = self.unlock_card(c, window, cx) {
            root = root.child(prompt);
        }
        if let Some(mode) = self.palette.mode {
            root = root.child(self.palette_panel(mode, c, window, cx));
        }
        root
    }
}
