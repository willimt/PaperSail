use super::{Colors, Reader};
use crate::i18n::tr;
use crate::{
    reader::PdfService,
    session::{TabSession, same_path},
    settings_ui::{lookup::LookupState, window::SettingsWindow},
    window_state::WindowState,
};
use gpui::{prelude::*, *};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

mod actions;
mod closing;
mod context_menu;
mod recently_closed;
use context_menu::TabMenu;
pub(super) use recently_closed::ClosedView;
use recently_closed::{ClosedTab, RecentlyClosed};

pub(super) const BAR_HEIGHT: f32 = 34.;
const TAB_MIN_WIDTH: f32 = 112.;
const TAB_MAX_WIDTH: f32 = 228.;
const TAB_CLOSE_WIDTH: f32 = 22.;

fn visible_tab_range(
    widths: &[f32],
    active: usize,
    available: f32,
) -> (std::ops::Range<usize>, bool) {
    if widths.is_empty() {
        return (0..0, false);
    }
    let total: f32 = widths.iter().sum();
    if total <= available {
        return (0..widths.len(), false);
    }
    let budget = (available - 56.).max(TAB_MIN_WIDTH);
    let active = active.min(widths.len() - 1);
    let mut start = active;
    let mut end = active + 1;
    let mut used = widths[active];
    loop {
        let mut extended = false;
        if start > 0 && used + widths[start - 1] <= budget {
            start -= 1;
            used += widths[start];
            extended = true;
        }
        if end < widths.len() && used + widths[end] <= budget {
            used += widths[end];
            end += 1;
            extended = true;
        }
        if !extended {
            break;
        }
    }
    (start..end, true)
}

fn evict_previews(
    mut pages: Vec<(usize, usize)>,
    visible: &std::ops::Range<usize>,
    anchor: usize,
    remaining: &mut usize,
) -> impl Iterator<Item = usize> {
    pages.sort_unstable_by_key(|(page, _)| (page.abs_diff(anchor), *page));
    pages.into_iter().filter_map(move |(page, bytes)| {
        if visible.contains(&page) && bytes <= *remaining {
            *remaining -= bytes;
            None
        } else {
            Some(page)
        }
    })
}

pub(super) enum TabRequest {
    Open(Vec<PathBuf>),
    OpenMarkdown(Vec<PathBuf>),
    OpenOrReloadPdf(PathBuf),
    OpenFromSettings(PathBuf),
    Settings(Option<usize>),
    PreferencesChanged,
    ContinueOpening,
    ClearHistory,
    ClearUnusedDrafts,
    ReopenClosed,
    ToggleFullscreen,
    Cycle(bool),
    Close,
    RestartForUpdate(PathBuf),
    Opened,
    AnnotationsChanged(bool),
    Failed(String),
}
impl EventEmitter<TabRequest> for Reader {}

impl Reader {
    pub(crate) fn request_history_clear(&self, cx: &mut Context<Self>) {
        cx.emit(TabRequest::ClearHistory);
    }

    pub(crate) fn request_draft_cleanup(&self, cx: &mut Context<Self>) {
        cx.emit(TabRequest::ClearUnusedDrafts);
    }

    pub(crate) fn request_update_restart(&self, target: PathBuf, cx: &mut Context<Self>) {
        cx.emit(TabRequest::RestartForUpdate(target));
    }

    pub(crate) fn open_from_settings(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.emit(TabRequest::OpenFromSettings(path));
        window.remove_window();
    }
}

struct DocumentTab {
    path: PathBuf,
    identity: PathBuf,
    reader: Entity<Reader>,
    // Restored paths already belong to the last session while PDFium reopens them.
    in_session: bool,
    pending_open: bool,
    dirty: bool,
    opened_from: Option<EntityId>,
}

enum OpenOrigin<'a> {
    User,
    Session(Option<&'a Path>),
    Reopen { index: usize, view: ClosedView },
}

#[derive(Default)]
struct TabBarCache {
    rem_bits: u32,
    entries: std::collections::HashMap<u64, CachedTabText>,
}

struct CachedTabText {
    name: String,
    is_pdf: bool,
    dirty: bool,
    width: f32,
    truncated_for_width: Option<(u32, SharedString)>,
}

pub(crate) struct Workspace {
    window_state: Option<WindowState>,
    placement_changed: bool,
    placement_save: Option<Task<()>>,
    service: PdfService,
    dictionary: Entity<LookupState>,
    sidebar_width: Rc<Cell<Option<u16>>>,
    welcome: Entity<Reader>,
    settings: Option<WindowHandle<SettingsWindow>>,
    markdown: Option<WindowHandle<super::md2typst::MarkdownWindow>>,
    tabs: Vec<DocumentTab>,
    recently_closed: RecentlyClosed,
    standby: Vec<gpui::EntityId>,
    active: usize,
    restoring_recent: bool,
    confirming_close: bool,
    clearing_drafts: bool,
    pending_restart: Option<PathBuf>,
    tab_menu: Option<TabMenu>,
    tab_bar_cache: std::cell::RefCell<TabBarCache>,
}

impl Workspace {
    pub fn new(
        paths: Vec<PathBuf>,
        initial: Option<WindowState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let service = PdfService::start();
        let dictionary = cx.new(|_| LookupState::default());
        let sidebar_width = Rc::new(Cell::new(None));
        let welcome = Self::make_reader(
            &service,
            dictionary.clone(),
            sidebar_width.clone(),
            None,
            window,
            cx,
        );
        let mut this = Self {
            window_state: initial,
            placement_changed: false,
            placement_save: None,
            service,
            dictionary,
            sidebar_width,
            welcome,
            settings: None,
            markdown: None,
            tabs: Vec::new(),
            recently_closed: RecentlyClosed::default(),
            standby: Vec::new(),
            active: 0,
            restoring_recent: false,
            confirming_close: false,
            clearing_drafts: false,
            pending_restart: None,
            tab_menu: None,
            tab_bar_cache: Default::default(),
        };
        window.focus(&this.welcome.read(cx).focus);
        cx.observe_window_appearance(window, |_, window, _| window.refresh())
            .detach();
        cx.observe_window_bounds(window, |ws, window, cx| {
            if ws.capture_placement(window) {
                ws.placement_save = Some(cx.spawn(async move |ws, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                    let _ = ws.update(cx, |ws, _| ws.save_placement());
                }));
            }
        })
        .detach();
        let workspace = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            workspace
                .update(cx, |ws, cx| ws.request_close(None, window, cx))
                .unwrap_or(true)
        });
        cx.on_app_quit(|ws, cx| {
            ws.save_placement();
            ws.flush_all(cx);
            crate::persistence::flush_blocking();
            async {}
        })
        .detach();
        cx.observe_window_activation(window, |ws, window, cx| {
            if window.is_window_active() {
                ws.current().update(cx, |r, cx| r.refresh_shared_data(cx));
            } else {
                ws.dismiss_tab_menu(window, cx);
            }
        })
        .detach();
        if !paths.is_empty() {
            this.open_paths(paths, window, cx);
        } else if this.welcome.read(cx).prefs.restore_on_startup {
            match this.welcome.read(cx).session.tabs() {
                Some(snapshot) => {
                    let had_paths = !snapshot.paths.is_empty();
                    let usable: Vec<_> = snapshot
                        .paths
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| p.is_file())
                        .collect();
                    let active = usable
                        .iter()
                        .min_by_key(|(i, _)| i.abs_diff(snapshot.active))
                        .map(|(_, p)| (*p).clone());
                    this.open_batch(
                        usable.into_iter().map(|(_, p)| p.clone()).collect(),
                        OpenOrigin::Session(active.as_deref()),
                        window,
                        cx,
                    );
                    if this.tabs.is_empty() && had_paths {
                        this.save_tabs(cx);
                    }
                }
                None => {
                    if let Some(path) = this.welcome.read(cx).session.reopen_path() {
                        this.restoring_recent = true;
                        this.open_paths(vec![path], window, cx);
                    }
                }
            }
        }
        this
    }

    fn make_reader(
        service: &PdfService,
        dictionary: Entity<LookupState>,
        sidebar_width: Rc<Cell<Option<u16>>>,
        defaults: Option<&Entity<Reader>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Entity<Reader> {
        let workspace = cx.weak_entity();
        let worker = service.new_tab();
        let reader = cx.new(|cx| {
            Reader::new(
                workspace,
                worker,
                dictionary,
                sidebar_width,
                defaults,
                window,
                cx,
            )
        });
        cx.subscribe_in(&reader, window, Self::on_request).detach();
        reader
    }

    fn current(&self) -> &Entity<Reader> {
        self.tabs
            .get(self.active)
            .map(|tab| &tab.reader)
            .unwrap_or(&self.welcome)
    }

    pub(super) fn open_document_paths(&self) -> Vec<PathBuf> {
        self.tabs.iter().map(|tab| tab.path.clone()).collect()
    }

    pub(super) fn is_active_tab(&self, id: EntityId) -> bool {
        self.current().entity_id() == id
    }

    fn report(&self, message: String, cx: &mut Context<Self>) {
        self.current().update(cx, |r, cx| {
            r.message = message;
            cx.notify();
        });
    }

    fn flush_all(&self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            tab.reader.update(cx, |r, _| r.flush_position());
        }
    }

    fn capture_placement(&mut self, window: &Window) -> bool {
        if let Some(state) = WindowState::capture(window, self.window_state.as_ref())
            && self.window_state.as_ref() != Some(&state)
        {
            self.window_state = Some(state);
            self.placement_changed = true;
            return true;
        }
        false
    }

    fn save_placement(&mut self) {
        if self.placement_changed
            && let Some(state) = &self.window_state
        {
            self.placement_changed = false;
            crate::persistence::save_window_state(state.clone());
        }
    }

    fn save_tabs(&self, _cx: &mut Context<Self>) {
        let snapshot = TabSession::from_open_tabs(
            self.tabs.iter().map(|tab| (&tab.path, tab.in_session)),
            self.active,
        );
        crate::persistence::save_tabs(snapshot);
    }

    pub fn open_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let mut pdf_paths = Vec::new();
        let mut md_paths = Vec::new();
        for path in paths {
            if crate::md2typst::is_markdown_path(&path) {
                md_paths.push(path);
            } else {
                pdf_paths.push(path);
            }
        }
        if !pdf_paths.is_empty() {
            self.open_batch(pdf_paths, OpenOrigin::User, window, cx);
        }
        if !md_paths.is_empty() {
            self.open_markdown_window(md_paths, window, cx);
        }
    }

    fn open_markdown_window(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.markdown
            && handle
                .update(cx, |view, popup, cx| {
                    view.reveal_and_add(paths.clone(), popup, cx)
                })
                .is_ok()
        {
            return;
        }
        match super::md2typst::MarkdownWindow::open(self.welcome.clone(), paths, window, cx) {
            Ok(handle) => self.markdown = Some(handle),
            Err(error) => self.report(
                crate::tr_format!(
                    "无法打开 Markdown 转换窗口：{error}",
                    "Could not open Markdown converter: {error}"
                ),
                cx,
            ),
        }
    }

    pub(super) fn can_reopen_tab(&self) -> bool {
        !self.confirming_close && !self.recently_closed.entries.is_empty()
    }

    fn reopen_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_reopen_tab()
            && let Some(closed) = self.recently_closed.entries.pop_back()
        {
            self.open_batch(
                vec![closed.path],
                OpenOrigin::Reopen {
                    index: closed.index,
                    view: closed.view,
                },
                window,
                cx,
            );
        }
    }

    fn open_batch(
        &mut self,
        paths: Vec<PathBuf>,
        origin: OpenOrigin<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = self.current().clone();
        let mut selected = None;
        let from_session = matches!(origin, OpenOrigin::Session(_));
        for path in paths {
            let path = std::path::absolute(&path).unwrap_or(path);
            let identity = path.canonicalize().unwrap_or_else(|_| path.clone());
            self.recently_closed.forget(&path, &identity);
            let index = if let Some(existing) = self
                .tabs
                .iter()
                .position(|tab| same_path(&tab.identity, &identity))
            {
                let tab = &mut self.tabs[existing];
                if !from_session && !tab.reader.read(cx).remember_open_file {
                    tab.in_session = tab.reader.update(cx, |r, cx| {
                        r.remember_open_file = true;
                        r.last_saved_position = None;
                        if let Some(open) = &r.path {
                            if let Err(error) = r.session.opened(open) {
                                r.message = error;
                                cx.notify();
                            }
                            return true;
                        }
                        false
                    });
                }
                existing
            } else {
                let reader = Self::make_reader(
                    &self.service,
                    self.dictionary.clone(),
                    self.sidebar_width.clone(),
                    Some(&previous),
                    window,
                    cx,
                );
                let index = match origin {
                    OpenOrigin::Reopen { index, view } => {
                        reader.update(cx, |r, _| r.reopen_view = Some(view));
                        index.min(self.tabs.len())
                    }
                    _ => self.tabs.len(),
                };
                self.tabs.insert(
                    index,
                    DocumentTab {
                        path: path.clone(),
                        identity,
                        reader,
                        in_session: from_session,
                        pending_open: true,
                        dirty: false,
                        opened_from: Some(previous.entity_id()),
                    },
                );
                index
            };
            if selected.is_none()
                || matches!(origin, OpenOrigin::Session(Some(p)) if same_path(p, &path))
            {
                selected = Some(index);
            }
        }
        if let Some(index) = selected {
            self.active = index;
            if self.current() != &previous {
                self.park(&previous, window, cx);
            }
            self.focus_current(window, cx);
            if self.tabs[index].in_session {
                self.save_tabs(cx);
            }
        }
    }

    fn park(&mut self, reader: &Entity<Reader>, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.current().entity_id();
        self.standby
            .retain(|id| *id != reader.entity_id() && *id != active);
        self.standby.push(reader.entity_id());
        reader.update(cx, |r, cx| {
            r.commit_text_box(cx);
        });
        Self::suspend(reader, window, cx);
        let mut budget = 64 * 1024 * 1024;
        for id in self.standby.iter().rev() {
            if let Some(tab) = self.tabs.iter().find(|tab| tab.reader.entity_id() == *id) {
                tab.reader.update(cx, |r, cx| {
                    // Hold only visible previews, preferring the reading anchor.
                    let pages = r
                        .cache
                        .iter()
                        .map(|(&i, raster)| (i, raster.bytes))
                        .collect();
                    for i in evict_previews(pages, &r.visible, r.page, &mut budget) {
                        if let Some(old) = r.cache.remove(&i) {
                            cx.drop_image(old.image, Some(window));
                        }
                    }
                });
            }
        }
        self.standby.retain(|id| {
            self.tabs
                .iter()
                .any(|t| t.reader.entity_id() == *id && !t.reader.read(cx).cache.is_empty())
        });
    }

    fn suspend(reader: &Entity<Reader>, window: &mut Window, cx: &mut Context<Self>) {
        reader.update(cx, |r, cx| {
            r.flush_position();
            r.pending_position = r.current_position();
            r.recent_open = false;
            r.palette.open = false;
            r.end_snapshot();
            r.page_wheel = Default::default();
            r.dismiss_doc_tools();
            r.markup.close_panel();
            r.stop_drawing();
            r.notes.placing = false;
            r.cancel_page_interaction();
            r.cancel_renders(Some(window), cx);
            r.page_sizes.task = None;
            r.release_thumbnails(window, cx);
        });
    }

    fn focus_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_menu = None;
        if let Some(tab) = self.tabs.get_mut(self.active) {
            self.standby.retain(|id| *id != tab.reader.entity_id());
            Self::start_pending(tab, cx);
        }
        self.current().update(cx, |r, cx| {
            r.refresh_shared_data(cx);
            r.restore_tab_focus(window, cx);
        });
        self.update_window_title(window);
        self.open_next_background(cx);
        cx.notify();
    }

    fn update_window_title(&self, window: &mut Window) {
        let brand = "PaperSail";
        if let Some(name) = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.path.file_name())
        {
            window.set_window_title(&format!("{} · {brand}", name.to_string_lossy()));
        } else {
            window.set_window_title(brand);
        }
    }

    fn start_pending(tab: &mut DocumentTab, cx: &mut Context<Self>) {
        if std::mem::take(&mut tab.pending_open) {
            tab.reader.update(cx, |r, cx| {
                r.restoring_session_tab = tab.in_session;
                r.start_open(tab.path.clone(), cx);
            });
        }
    }

    fn open_next_background(&mut self, cx: &mut Context<Self>) {
        let active = self.current().read(cx);
        if active.cache.is_empty() && active.failed.is_empty() && active.unlock.is_none() {
            return;
        }
        if self.tabs.iter().any(|t| t.reader.read(cx).opening) {
            return;
        }
        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.pending_open) {
            Self::start_pending(tab, cx);
        }
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() || index == self.active {
            return;
        }
        let previous = self.current().clone();
        self.active = index;
        self.park(&previous, window, cx);
        self.focus_current(window, cx);
        self.save_tabs(cx);
    }

    fn cycle(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs.len();
        if count > 1 {
            self.activate(
                (self.active + if back { count - 1 } else { 1 }) % count,
                window,
                cx,
            );
        }
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(index) {
            self.request_close(Some(tab.reader.entity_id()), window, cx);
        }
    }

    fn remove_tab(
        &mut self,
        index: usize,
        fallback: Option<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.get(index) {
            self.remove_tabs(&[tab.reader.entity_id()].into(), fallback, window, cx);
        }
    }

    fn on_request(
        &mut self,
        reader: &Entity<Reader>,
        request: &TabRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match request {
            TabRequest::ToggleFullscreen => {
                self.capture_placement(window);
                let leaving = window.is_fullscreen();
                window.toggle_fullscreen();
                if leaving && let Some(state) = &self.window_state {
                    state.restore_frame(window, cx);
                }
                window.on_next_frame(|window, _| window.refresh());
            }
            TabRequest::ContinueOpening => self.open_next_background(cx),
            TabRequest::ClearHistory => {
                crate::persistence::clear_pending_session();
                let session = self.welcome.update(cx, |r, cx| {
                    let result = r.session.clear();
                    r.message = match &result {
                        Ok(()) => tr("已清除阅读记录。").into(),
                        Err(error) => error.clone(),
                    };
                    cx.notify();
                    result.map(|()| r.session.clone())
                });
                if let Ok(clean) = session {
                    self.restoring_recent = false;
                    self.recently_closed.entries.clear();
                    for tab in &mut self.tabs {
                        tab.in_session = false;
                        tab.reader.update(cx, |r, cx| {
                            r.remember_open_file = false;
                            r.reopen_view = None;
                            r.save_task = None;
                            r.session = clean.clone();
                            cx.notify();
                        });
                    }
                }
            }
            TabRequest::ClearUnusedDrafts => {
                if self.clearing_drafts {
                    return;
                }
                self.clearing_drafts = true;
                let mut active = std::collections::HashSet::new();
                let mut unresolved = Vec::new();
                for tab in &self.tabs {
                    if let Some(name) = tab.reader.read(cx).draft_filename() {
                        active.insert(name);
                    } else {
                        unresolved.push(tab.path.clone());
                    }
                }
                let settings = self.settings;
                cx.spawn(async move |ws, cx| {
                    let outcome = cx
                        .background_executor()
                        .spawn(async move {
                            for path in unresolved {
                                let Some(key) = crate::pdf::graphics::draft_key_for_path(&path)
                                else {
                                    return Err(tr(
                                        "部分已打开文档的批注草稿键值暂无法确定，已跳过清理。",
                                    )
                                    .to_owned());
                                };
                                active.insert(key);
                            }
                            crate::ui::highlights::draft::clear_unused_drafts(&active)
                        })
                        .await;
                    let _ = ws.update(cx, |ws, cx| {
                        ws.clearing_drafts = false;
                        ws.welcome.update(cx, |r, cx| {
                            r.message = match outcome {
                                Ok(0) => tr("当前没有需要清理的残留批注草稿。").into(),
                                Ok(count) => crate::tr_format!(
                                    "已清理 {count} 个残留批注草稿。",
                                    "Removed {count} unused annotation drafts."
                                ),
                                Err(error) => error,
                            };
                            cx.notify();
                        });
                        if let Some(handle) = settings {
                            let _ = handle.update(cx, |win, _, cx| {
                                win.refresh_draft_summary(cx);
                                cx.notify();
                            });
                        }
                    });
                })
                .detach();
            }
            TabRequest::ReopenClosed => self.reopen_tab(window, cx),
            TabRequest::Open(paths) => self.open_paths(paths.clone(), window, cx),
            TabRequest::OpenMarkdown(paths) => {
                self.open_markdown_window(paths.clone(), window, cx);
            }
            TabRequest::OpenOrReloadPdf(path) => {
                let abs = std::path::absolute(path).unwrap_or_else(|_| path.clone());
                let identity = abs.canonicalize().unwrap_or_else(|_| abs.clone());
                if let Some(existing) = self
                    .tabs
                    .iter()
                    .position(|tab| same_path(&tab.identity, &identity))
                {
                    self.activate(existing, window, cx);
                    let blocked = self.tabs[existing].dirty
                        || self.tabs[existing].reader.read(cx).saving_annotations()
                        || self.tabs[existing].reader.read(cx).has_edits_to_save()
                        || self.tabs[existing].reader.read(cx).tools_busy();
                    if blocked {
                        self.tabs[existing].reader.update(cx, |r, cx| {
                            r.message = tr("目标 PDF 已在 PaperSail 中打开且包含未保存的批注修改或正在执行后台任务，磁盘文件已更新，请先保存、放弃修改或等待完成后再重新打开。").into();
                            cx.notify();
                        });
                    } else {
                        self.tabs[existing].reader.update(cx, |r, cx| {
                            r.reload_from_disk(abs, window, cx);
                        });
                    }
                    window.activate_window();
                } else {
                    self.open_batch(vec![abs], OpenOrigin::User, window, cx);
                    window.activate_window();
                }
            }
            TabRequest::OpenFromSettings(path) => {
                self.open_paths(vec![path.clone()], window, cx);
                window.activate_window();
            }
            TabRequest::Settings(section) => {
                if let Some(handle) = self.settings
                    && handle
                        .update(cx, |view, popup, cx| view.reveal(*section, popup, cx))
                        .is_ok()
                {
                    return;
                }
                match SettingsWindow::open(self.welcome.clone(), *section, window, cx) {
                    Ok(handle) => self.settings = Some(handle),
                    Err(error) => self.report(
                        crate::tr_format!(
                            "无法打开设置窗口：{error}",
                            "Could not open Settings: {error}"
                        ),
                        cx,
                    ),
                }
            }
            TabRequest::PreferencesChanged => {
                self.update_window_title(window);
                let prefs = reader.read(cx).prefs.clone();
                for other in
                    std::iter::once(&self.welcome).chain(self.tabs.iter().map(|t| &t.reader))
                {
                    if other != reader {
                        other.update(cx, |r, cx| {
                            r.apply_preferences(prefs.clone(), cx);
                            cx.notify();
                        });
                    }
                }
                cx.notify();
            }
            TabRequest::Close => {
                self.request_close(Some(reader.entity_id()), window, cx);
            }
            TabRequest::RestartForUpdate(target) => {
                self.request_restart(target.clone(), window, cx);
            }
            TabRequest::AnnotationsChanged(dirty) => {
                if let Some(tab) = self.tabs.iter_mut().find(|tab| &tab.reader == reader) {
                    tab.dirty = *dirty;
                    cx.notify();
                }
            }
            TabRequest::Cycle(back) => self.cycle(*back, window, cx),
            TabRequest::Opened => {
                if let Some(tab) = self.tabs.iter_mut().find(|tab| &tab.reader == reader) {
                    tab.in_session = reader.read(cx).remember_open_file;
                    tab.opened_from = None;
                    self.restoring_recent = false;
                    self.save_tabs(cx);
                }
                self.open_next_background(cx);
            }
            TabRequest::Failed(error) => {
                if let Some(index) = self.tabs.iter().position(|tab| &tab.reader == reader) {
                    let path = self.tabs[index].path.clone();
                    self.remove_tab(index, self.tabs[index].opened_from, window, cx);
                    if self.restoring_recent {
                        let next = self.welcome.update(cx, |r, _| {
                            r.session.skip_auto(&path).ok()?;
                            r.session.reopen_path()
                        });
                        if let Some(next) = next {
                            self.open_paths(vec![next], window, cx);
                            return;
                        }
                        self.restoring_recent = false;
                    }
                    self.report(
                        crate::tr_format!(
                            "无法打开 {}：{error}",
                            "Could not open {}: {error}",
                            path.display()
                        ),
                        cx,
                    );
                }
            }
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = &self.current().read(cx).prefs;
        crate::typography::apply_size(window, prefs.ui_font_size);
        div()
            .font_family(prefs.ui_font.clone())
            .id("workspace")
            .size_full()
            .relative()
            .capture_key_down(cx.listener(|ws, e: &KeyDownEvent, window, cx| {
                let reader = ws.current().read(cx);
                if reader.is_text_input_composing(window, cx)
                    || reader.snapshot.is_some()
                    || reader.has_active_draft()
                {
                    return;
                }
                let guarded = ws.tab_menu.is_some()
                    || reader.is_text_input_focused(window, cx)
                    || reader.has_active_menu();
                if reader.prefs.shortcuts.matches_for_capture(
                    crate::shortcuts::ShortcutAction::ReopenClosedTab,
                    &e.keystroke,
                    guarded,
                ) {
                    if !e.is_held {
                        ws.reopen_tab(window, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_drop(cx.listener(|ws, files: &ExternalPaths, w, cx| {
                ws.open_paths(files.paths().to_vec(), w, cx)
            }))
            .child(self.current().clone())
            .children(self.render_tab_menu(window, cx))
    }
}

pub(super) struct HeaderTip(pub(super) String, pub(super) Colors);
impl Render for HeaderTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.1.tooltip().max_w(px(520.)).child(self.0.clone())
    }
}

impl Workspace {
    pub(super) fn tab_bar(
        &self,
        handle: WeakEntity<Self>,
        c: Colors,
        window: &Window,
        ui_font: &str,
        sidebar_width: f32,
        sidebar_header: Div,
    ) -> Div {
        let available =
            (f32::from(window.viewport_size().width) - sidebar_width).max(TAB_MIN_WIDTH);
        let font_size = window.rem_size() * (12. / 16.);
        let tab_font = font(ui_font.to_owned());
        let text_system = window.text_system();
        let rem_bits = f32::from(window.rem_size()).to_bits();
        let mut cache = self.tab_bar_cache.borrow_mut();
        if cache.rem_bits != rem_bits {
            cache.entries.clear();
            cache.rem_bits = rem_bits;
        }
        if cache.entries.len() > self.tabs.len().saturating_add(32) {
            let live: std::collections::HashSet<u64> = self
                .tabs
                .iter()
                .map(|t| t.reader.entity_id().as_u64())
                .collect();
            cache.entries.retain(|k, _| live.contains(k));
        }
        let widths: Vec<f32> = self
            .tabs
            .iter()
            .map(|tab| {
                let id = tab.reader.entity_id().as_u64();
                let name = tab
                    .path
                    .file_name()
                    .unwrap_or(tab.path.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                let is_pdf = tab
                    .path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
                if let Some(entry) = cache.entries.get(&id)
                    && entry.name == name
                    && entry.is_pdf == is_pdf
                    && entry.dirty == tab.dirty
                {
                    return entry.width;
                }
                let run = TextRun {
                    len: name.len(),
                    font: tab_font.clone(),
                    color: c.ink,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let text_w = f32::from(
                    text_system
                        .shape_line(SharedString::from(name.clone()), font_size, &[run], None)
                        .width,
                );
                let chrome =
                    12. + 12. + 4. + 4. + TAB_CLOSE_WIDTH + 6. + if tab.dirty { 10. } else { 0. };
                let width = (text_w + chrome).ceil().clamp(TAB_MIN_WIDTH, TAB_MAX_WIDTH);
                cache.entries.insert(
                    id,
                    CachedTabText {
                        name,
                        is_pdf,
                        dirty: tab.dirty,
                        width,
                        truncated_for_width: None,
                    },
                );
                width
            })
            .collect();
        let (range, overflow) = visible_tab_range(&widths, self.active, available);
        let max_single = if overflow {
            (available - 56.).max(TAB_MIN_WIDTH)
        } else {
            available
        };
        let mut bar = div()
            .h(px(BAR_HEIGHT))
            .flex()
            .items_center()
            .flex_none()
            .bg(c.panel)
            .child(sidebar_header);
        let mut wrapper = None;
        // Reserve the icon, 12/4 px padding, 4 px gap, close button, and the right divider.
        for (index, tab) in self
            .tabs
            .iter()
            .enumerate()
            .skip(range.start)
            .take(range.len())
        {
            let tab_width = widths[index].min(max_single);
            let name_px =
                (tab_width - TAB_CLOSE_WIDTH - 40. - if tab.dirty { 10. } else { 0. }).max(24.);
            let name_width = px(name_px);
            let name_width_bits = name_px.to_bits();
            let active = index == self.active;
            let full_path = if tab.dirty {
                crate::tr_format!(
                    "{} · 有未保存的批注",
                    "{} · Unsaved annotations",
                    tab.path.display()
                )
            } else {
                tab.path.display().to_string()
            };
            let target = tab.reader.entity_id();
            let id = target.as_u64();
            let entry = cache
                .entries
                .get_mut(&id)
                .expect("cached entry inserted above");
            let label = match &entry.truncated_for_width {
                Some((bits, cached)) if *bits == name_width_bits => cached.clone(),
                _ => {
                    let wrapper = wrapper.get_or_insert_with(|| {
                        text_system.line_wrapper(tab_font.clone(), font_size)
                    });
                    let suffix = if entry.is_pdf { "….pdf" } else { "…" };
                    let truncated = wrapper.truncate_line(
                        entry.name.clone().into(),
                        name_width,
                        suffix,
                        &mut Vec::new(),
                    );
                    entry.truncated_for_width = Some((name_width_bits, truncated.clone()));
                    truncated
                }
            };
            let select = handle.clone();
            let close = handle.clone();
            let menu = handle.clone();
            let menu_target = self
                .tab_menu
                .as_ref()
                .is_some_and(|menu| menu.target == target);
            bar = bar.child(
                div()
                    .id(("tab", id))
                    .w(px(tab_width))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(12.))
                    .pr(px(4.))
                    .gap(px(4.))
                    .border_r_1()
                    .when(!active, |d| d.border_b_1())
                    .border_color(c.line)
                    .text_color(if active { c.ink } else { c.muted })
                    .when(active, |d| d.bg(c.canvas))
                    .when(!active && menu_target, |d| d.bg(c.muted.opacity(0.12)))
                    .when(!active, |d| {
                        d.hover(move |d| d.bg(c.muted.opacity(0.08)).text_color(c.ink))
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        let _ = menu.update(cx, |ws, cx| {
                            ws.open_tab_menu(target, event.position, window, cx)
                        });
                    })
                    .on_click(move |_, window, cx| {
                        let _ = select.update(cx, |ws, cx| {
                            if let Some(index) = ws
                                .tabs
                                .iter()
                                .position(|tab| tab.reader.entity_id() == target)
                            {
                                ws.activate(index, window, cx);
                            }
                        });
                    })
                    .child(super::header::symbol(
                        "\u{e8a5}",
                        12.,
                        if active { c.accent } else { c.muted },
                    ))
                    .child(
                        div()
                            .id(("tab-name", id))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(gpui::rems(12. / 16.))
                            .tooltip(move |_, cx| {
                                cx.new(|_| HeaderTip(full_path.clone(), c)).into()
                            })
                            .child(label),
                    )
                    .when(tab.dirty, |d| {
                        d.child(div().size(px(6.)).flex_none().rounded_full().bg(c.accent))
                    })
                    .child(
                        div()
                            .id(("tab-close", id))
                            .size(px(TAB_CLOSE_WIDTH))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .text_color(c.muted)
                            .hover(move |d| d.bg(c.muted.opacity(0.16)).text_color(c.ink))
                            .cursor_pointer()
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                let _ = close.update(cx, |ws, cx| {
                                    if let Some(index) = ws
                                        .tabs
                                        .iter()
                                        .position(|tab| tab.reader.entity_id() == target)
                                    {
                                        ws.close_tab(index, window, cx);
                                    }
                                });
                            })
                            .font_family("Segoe MDL2 Assets")
                            .text_size(gpui::rems(9. / 16.))
                            .child("\u{e711}"),
                    ),
            );
        }
        bar = bar.child(div().flex_1().h_full().border_b_1().border_color(c.line));
        if overflow {
            for (back, label) in [(true, "‹"), (false, "›")] {
                let owner = handle.clone();
                bar = bar.child(
                    div()
                        .id(if back { "previous-tab" } else { "next-tab" })
                        .w(px(28.))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_b_1()
                        .border_color(c.line)
                        .cursor_pointer()
                        .text_color(c.muted)
                        .hover(move |d| d.bg(c.canvas))
                        .on_click(move |_, w, cx| {
                            let _ = owner.update(cx, |ws, cx| ws.cycle(back, w, cx));
                        })
                        .child(label),
                );
            }
        }
        bar
    }
}

#[cfg(test)]
mod cache_tests {
    #[test]
    fn parked_tabs_share_one_budget_and_prefer_the_last_visible_page() {
        let mut budget = 64;
        let first: Vec<_> =
            super::evict_previews(vec![(3, 12), (1, 32), (2, 40)], &(2..4), 2, &mut budget)
                .collect();
        assert_eq!(first, vec![1]);
        let second: Vec<_> =
            super::evict_previews(vec![(10, 16), (11, 12)], &(10..12), 10, &mut budget).collect();
        assert_eq!(second, vec![10]);
        assert_eq!(budget, 0);
    }

    #[test]
    fn visible_tab_range_fits_content_widths_and_centers_active_on_overflow() {
        assert_eq!(super::visible_tab_range(&[], 0, 500.), (0..0, false));
        assert_eq!(
            super::visible_tab_range(&[120., 180., 140.], 1, 500.),
            (0..3, false)
        );
        // With 380 px total, overflow reserves 56 px -> 324 px budget.
        // Active index 2 (120) expands left (140 -> 260) then rejects 150 (> 324).
        assert_eq!(
            super::visible_tab_range(&[150., 140., 120., 160.], 2, 380.),
            (1..3, true)
        );
    }
}
