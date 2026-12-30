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
use unicode_segmentation::UnicodeSegmentation;

mod actions;
mod groups;
mod labels;
mod reorder;
mod split;
use crate::session::TabGroup;
use groups::{GroupMenu, StripEntry};
use reorder::{DraggedTab, DropSite};
pub(super) use split::Split;
mod closing;
mod context_menu;
mod global_search;
mod recently_closed;
mod tab_list;
use context_menu::TabContextMenu;
pub(super) use recently_closed::ClosedView;
use recently_closed::{ClosedTab, RecentlyClosed};
use tab_list::TabList;

pub(super) const BAR_HEIGHT: f32 = 36.;
const TAB_MIN_WIDTH: f32 = 112.;
// Allow large type to use otherwise empty space before shortening names.
fn tab_max_width(font_size: f32) -> f32 {
    (18. * font_size).ceil().clamp(228., 356.)
}
const TAB_CLOSE_WIDTH: f32 = 22.;
const TAB_LIST_WIDTH: f32 = 36.;
const TAB_ARROW_WIDTH: f32 = 28.;

fn tab_chrome(icon_width: f32, dirty: bool) -> f32 {
    // Padding, icon, two gaps, close control, both borders and pixel rounding.
    12. + 4. + icon_width + 8. + TAB_CLOSE_WIDTH + 4. + if dirty { 10. } else { 0. }
}

// File names can contain line breaks on Unix. Only normalize the displayed
// title, never the path used to open a document or identify a session tab.
pub(super) fn file_label(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .replace(['\n', '\r', '\t'], " ")
}

pub(super) fn text_width(w: &Window, font: &Font, size: Pixels, text: &str) -> f32 {
    let mut run = w.text_style().to_run(text.len());
    run.font = font.clone();
    f32::from(w.text_system().layout_line(text, size, &[run], None).width)
}

pub(super) fn tab_label(
    name: &str,
    available: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> SharedString {
    if measure(name) <= available {
        return name.to_owned().into();
    }
    let (label, tail) = middle_ellipsis(name, available, &mut measure);
    // On narrow tabs and queue rows the extension can consume the entire
    // suffix. Prefer the revision number when comparing similar files.
    if let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
        && ((tail < 6 && ext.eq_ignore_ascii_case("pdf"))
            || (tail < ext.len() + 5 && crate::md2typst::is_markdown_path(Path::new(name))))
    {
        return if measure(stem) <= available {
            stem.to_owned().into()
        } else {
            middle_ellipsis(stem, available, &mut measure).0
        };
    }
    label
}

fn middle_ellipsis(
    name: &str,
    available: f32,
    measure: &mut impl FnMut(&str) -> f32,
) -> (SharedString, usize) {
    // Keep revision numbers as well as the extension. Measure with the same
    // shaping and fallback fonts as the actual label, including CJK names.
    let mut boundaries: Vec<_> = name.grapheme_indices(true).map(|(i, _)| i).collect();
    let count = boundaries.len();
    boundaries.push(name.len());
    let mut low = 0;
    let mut high = count;
    let mut best = "…".to_owned();
    while low + 1 < high {
        let keep = (low + high) / 2;
        let tail = keep / 2;
        let head = keep - tail;
        let candidate = format!(
            "{}…{}",
            &name[..boundaries[head]],
            &name[boundaries[count - tail]..]
        );
        if measure(&candidate) <= available {
            low = keep;
            best = candidate;
        } else {
            high = keep;
        }
    }
    (best.into(), low / 2)
}

// Avoid hiding whole tabs for a few pixels of overflow. Only shorten the
// longest names, keeping group labels, short names and readable suffixes.
fn fit_tab_widths(widths: &mut [f32], strip: &[StripEntry], bar_width: f32, font_size: f32) {
    let budget = bar_width - TAB_LIST_WIDTH;
    if widths.iter().sum::<f32>() <= budget {
        return;
    }
    let fits = |cap: f32| {
        widths
            .iter()
            .zip(strip)
            .map(|(&width, entry)| match entry {
                StripEntry::Tab(_) => width.min(cap),
                StripEntry::Group(..) => width,
            })
            .sum::<f32>()
            <= budget
    };
    let mut low = (tab_chrome(font_size, true) + 5. * font_size)
        .ceil()
        .max(TAB_MIN_WIDTH);
    if !fits(low) {
        // Even with scrolling, an extra couple of pixels should not hide
        // an entire neighboring tab. Groups have independent fixed widths.
        let available = overflow_tab_width(bar_width);
        let slots = (available / low).floor();
        if slots < 2. || strip.iter().any(|e| matches!(e, StripEntry::Group(..))) {
            return;
        }
        low = (available / slots).floor();
    } else {
        let mut high = tab_max_width(font_size);
        while high - low > 1. {
            let mid = ((low + high) / 2.).floor();
            if fits(mid) {
                low = mid;
            } else {
                high = mid;
            }
        }
    }
    for (width, entry) in widths.iter_mut().zip(strip) {
        if matches!(entry, StripEntry::Tab(_)) {
            *width = width.min(low);
        }
    }
}

fn visible_tab_range(
    widths: &[f32],
    active: usize,
    bar_width: f32,
) -> (std::ops::Range<usize>, bool) {
    if widths.is_empty() {
        return (0..0, false);
    }
    let total: f32 = widths.iter().sum();
    if total <= bar_width - TAB_LIST_WIDTH {
        return (0..widths.len(), false);
    }
    let budget = overflow_tab_width(bar_width);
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

fn overflow_tab_width(bar_width: f32) -> f32 {
    (bar_width - TAB_LIST_WIDTH - 2. * TAB_ARROW_WIDTH).max(TAB_MIN_WIDTH)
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
    ToggleTabList,
    FindInTabs,
    Activate(EntityId),
    SplitRight(EntityId),
    ToggleFullscreen,
    Cycle(bool),
    MoveTab(bool),
    Close,
    RestartForUpdate(PathBuf),
    Opened,
    AnnotationsChanged(bool),
    Failed(String),
}
impl EventEmitter<TabRequest> for Reader {}

impl Reader {
    fn leave_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_position();
        self.pending_position = self.current_position();
        self.palette.mode = None;
        self.end_snapshot();
        self.page_wheel = Default::default();
        self.dismiss_doc_tools();
        self.markup.close_panel();
        self.stop_drawing();
        self.notes.placing = false;
        self.cancel_page_interaction();
        self.cancel_renders(Some(window), cx);
        self.page_sizes.task = None;
        self.release_thumbnails(window, cx);
    }

    pub(crate) fn request_history_clear(&self, cx: &mut Context<Self>) {
        cx.emit(TabRequest::ClearHistory);
    }

    pub(crate) fn remove_recent(&mut self, path: &Path, cx: &mut Context<Self>) {
        let open = self
            .workspace
            .upgrade()
            .is_some_and(|ws| ws.read(cx).tab_paths().any(|(_, p, _)| same_path(p, path)));
        self.message = self
            .session
            .remove_recent(path, open)
            .err()
            .unwrap_or_default();
        cx.notify();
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
    group: Option<TabGroup>,
    path: PathBuf,
    identity: PathBuf,
    reader: Entity<Reader>,
    // Restored paths already belong to the last session while PDFium reopens them.
    in_session: bool,
    pending_open: bool,
    dirty: bool,
    opened_from: Option<EntityId>,
}

impl DocumentTab {
    fn blocks_reload(&self, cx: &App) -> bool {
        let r = self.reader.read(cx);
        self.dirty
            || self.pending_open
            || r.opening
            || r.unlock.is_some()
            || r.saving_annotations()
            || r.has_edits_to_save()
            || r.tools_busy()
    }

    fn name(&self) -> String {
        file_label(&self.path)
    }

    fn tooltip(&self) -> String {
        if self.dirty {
            crate::tr_format!(
                "{} · 有未保存的批注",
                "{} · Unsaved annotations",
                self.path.display()
            )
        } else {
            self.path.display().to_string()
        }
    }
}

struct TabMenu {
    kind: TabMenuKind,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
}

enum TabMenuKind {
    Context(TabContextMenu),
    List(TabList),
    Group(GroupMenu),
}

fn menu_index(key: &str, current: Option<usize>, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match key {
        "home" => 0,
        "end" => last,
        "up" => current.and_then(|i| i.checked_sub(1)).unwrap_or(last),
        "down" => current.filter(|&i| i < last).map_or(0, |i| i + 1),
        _ => return None,
    })
}

enum OpenOrigin<'a> {
    User,
    Session(Option<&'a Path>, &'a TabSession),
    Reopen(&'a [ClosedTab]),
}

#[derive(Default)]
struct TabBarCache {
    drag: reorder::DragState,
    rem_bits: u32,
    font_family: String,
    entries: std::collections::HashMap<u64, CachedTabText>,
}

struct CachedTabText {
    name: labels::StripName,
    dirty: bool,
    width: f32,
    truncated_for_width: Option<(u32, SharedString)>,
}

impl TabBarCache {
    fn update_text(&mut self, tabs: &[DocumentTab], size: f32, measure: impl Fn(&str) -> f32) {
        // A tab keeps its path for the lifetime of its reader. Only a change
        // in membership can change which files need a folder hint.
        if self.entries.len() == tabs.len()
            && tabs.iter().all(|tab| {
                self.entries
                    .get(&tab.reader.entity_id().as_u64())
                    .is_some_and(|entry| entry.dirty == tab.dirty)
            })
        {
            return;
        }
        let mut previous = std::mem::take(&mut self.entries);
        let names = labels::strip_names(tabs.iter().map(|tab| tab.path.as_path()));
        for (tab, name) in tabs.iter().zip(names) {
            let id = tab.reader.entity_id().as_u64();
            let entry = previous
                .remove(&id)
                .filter(|entry| entry.name == name && entry.dirty == tab.dirty)
                .unwrap_or_else(|| {
                    let width = (measure(&name.text) + tab_chrome(size, tab.dirty))
                        .ceil()
                        .clamp(TAB_MIN_WIDTH, tab_max_width(size));
                    CachedTabText {
                        name,
                        dirty: tab.dirty,
                        width,
                        truncated_for_width: None,
                    }
                });
            self.entries.insert(id, entry);
        }
    }
}

pub(crate) struct Workspace {
    window_state: Option<WindowState>,
    placement_changed: bool,
    placement_save: Option<Task<()>>,
    service: PdfService,
    dictionary: Entity<LookupState>,
    sidebar: Rc<super::sidebar::WorkspaceSidebar>,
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
    global_search: Option<global_search::GlobalSearch>,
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
        let sidebar = Rc::new(super::sidebar::WorkspaceSidebar::new(
            !super::sidebar::overlays_document(f32::from(window.viewport_size().width)),
        ));
        let welcome = Self::make_reader(
            &service,
            dictionary.clone(),
            sidebar.clone(),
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
            sidebar,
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
            global_search: None,
            tab_bar_cache: Default::default(),
        };
        window.focus(&this.welcome.read(cx).focus);
        // A virtualized row can disappear on a wheel scroll, a search jump
        // or a resize. Restore focus only after GPUI loses the entire path,
        // so a button that remains on screen keeps its keyboard focus.
        cx.on_focus_lost(window, |ws, window, cx| {
            if ws.global_search.is_some() || ws.tab_menu.is_some() {
                return;
            }
            let reader = ws.current().read(cx);
            if reader.search.results_open && reader.sidebar_visible(window) {
                window.focus(&reader.sidebar_focus);
            } else {
                reader.restore_tab_focus(window, cx);
            }
        })
        .detach();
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
                ws.current().update(cx, |r, cx| r.end_translation_drag(cx));
                ws.dismiss_tab_menu(window, cx);
            }
        })
        .detach();
        if !paths.is_empty() {
            this.open_paths(paths, window, cx);
        } else if this.welcome.read(cx).prefs.restore_on_startup {
            match this.welcome.read(cx).session.tabs().cloned() {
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
                        OpenOrigin::Session(active.as_deref(), &snapshot),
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
        sidebar: Rc<super::sidebar::WorkspaceSidebar>,
        defaults: Option<&Entity<Reader>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Entity<Reader> {
        let workspace = cx.weak_entity();
        let worker = service.new_tab();
        let reader = cx.new(|cx| Reader::new(workspace, worker, dictionary, sidebar, defaults, cx));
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

    pub(super) fn check_markdown_output(
        &self,
        path: &Path,
        identity: &Path,
        cx: &App,
    ) -> Result<(), String> {
        if self.tabs.iter().any(|tab| {
            (same_path(&tab.path, path) || same_path(&tab.identity, identity))
                && tab.blocks_reload(cx)
        }) {
            return Err(crate::tr_format!(
                "未覆盖 {}。目标文档有批注、表单修改或任务尚未完成。请先保存并关闭该标签，或更改输出目录。",
                "Did not replace {}. The document has annotations, form edits or an active task. Save and close the tab or choose another output folder.",
                path.display()
            ));
        }
        Ok(())
    }

    pub(super) fn tab_paths(&self) -> impl Iterator<Item = (&Entity<Reader>, &Path, bool)> + Clone {
        self.tabs
            .iter()
            .map(|tab| (&tab.reader, tab.path.as_path(), tab.dirty))
    }

    pub(super) fn is_active_tab(&self, id: EntityId) -> bool {
        self.current().entity_id() == id
    }

    fn show_tab_menu(&mut self, kind: TabMenuKind, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_tab_menu(window, cx);
        let previous_focus = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.tab_menu = Some(TabMenu {
            kind,
            focus,
            previous_focus,
        });
        cx.notify();
    }

    fn dismiss_tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.tab_menu.take() {
            if menu.focus.is_focused(window) || matches!(menu.kind, TabMenuKind::Group(_)) {
                if let Some(previous) = menu.previous_focus {
                    window.focus(&previous);
                } else {
                    self.current().read(cx).restore_tab_focus(window, cx);
                }
            }
            cx.notify();
        }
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
        let mut snapshot = TabSession::from_open_tabs(
            self.tabs.iter().map(|tab| (&tab.path, tab.in_session)),
            self.active,
        );
        if self.tabs.iter().any(|t| t.in_session && t.group.is_some()) {
            snapshot.groups = self
                .tabs
                .iter()
                .filter(|t| t.in_session)
                .map(|t| t.group.clone())
                .collect();
        }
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
        if self.can_reopen_tab() {
            let batch = self.recently_closed.pop_batch();
            self.open_batch(
                batch.iter().map(|t| t.path.clone()).collect(),
                OpenOrigin::Reopen(&batch),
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
        let mut next_reopen_slot = 0;
        let from_session = matches!(origin, OpenOrigin::Session(..));
        for (ordinal, path) in paths.into_iter().enumerate() {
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
                    self.sidebar.clone(),
                    Some(&previous),
                    window,
                    cx,
                );
                let (index, group) = match origin {
                    OpenOrigin::Reopen(batch) => {
                        let t = &batch[ordinal];
                        reader.update(cx, |r, _| r.reopen_view = Some(t.view));
                        let group = t
                            .group
                            .as_ref()
                            .map(|g| self.find_group(&g.name).unwrap_or(g).clone());
                        let position = groups::restore_index(
                            self.tabs.iter().map(|t| t.group.as_ref()),
                            t.index,
                            group.as_ref(),
                            next_reopen_slot,
                        );
                        next_reopen_slot = position + 1;
                        (position, group)
                    }
                    OpenOrigin::Session(_, snapshot) => {
                        let group = snapshot
                            .paths
                            .iter()
                            .position(|p| same_path(p, &path))
                            .and_then(|i| snapshot.groups.get(i))
                            .cloned()
                            .flatten()
                            .filter(|g| groups::valid_name(&g.name));
                        (self.tabs.len(), group)
                    }
                    OpenOrigin::User => (self.tabs.len(), None),
                };
                self.tabs.insert(
                    index,
                    DocumentTab {
                        group,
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
                || matches!(origin, OpenOrigin::Session(Some(p),_) if same_path(p, &path))
            {
                selected = Some(self.tabs[index].reader.entity_id());
            }
        }
        if let Some(index) =
            selected.and_then(|id| self.tabs.iter().position(|t| t.reader.entity_id() == id))
        {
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
            r.end_split(window, cx);
            r.leave_active_tab(window, cx);
        });
    }

    fn focus_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.global_search = None;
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

    fn activate_tab(&mut self, target: EntityId, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_tab_menu(window, cx);
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.reader.entity_id() == target)
        {
            self.activate(index, window, cx);
        }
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
            TabRequest::Activate(target) => self.activate_tab(*target, window, cx),
            TabRequest::SplitRight(target) => {
                // A queued picker action must never swap panes after a tab switch.
                if self.current() == reader
                    && let Some(index) = self
                        .tabs
                        .iter()
                        .position(|t| t.reader.entity_id() == *target)
                    && index != self.active
                {
                    self.split_right(index, window, cx);
                }
            }
            TabRequest::ToggleTabList => self.toggle_tab_list(window, cx),
            TabRequest::FindInTabs => self.open_global_search(window, cx),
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
                    if self.tabs[existing].blocks_reload(cx) {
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
            TabRequest::MoveTab(back) => {
                if self.is_active_tab(reader.entity_id()) {
                    self.move_active_tab(*back, cx);
                }
            }
            TabRequest::Opened => {
                self.include_loaded_tab(reader, cx);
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
                if e.keystroke.key == "escape"
                    && ws.tab_bar_cache.borrow().drag.source.is_some()
                    && cx.stop_active_drag(window)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if ws.global_search.is_some() {
                    return;
                }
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
            .children(self.render_tab_list(window, cx))
            .children(self.render_global_search(window, cx))
            .children(self.render_group_menu(window, cx))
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
        reader: &Reader,
        c: Colors,
        window: &Window,
        cx: &Context<Reader>,
    ) -> Div {
        let handle = &reader.workspace;
        let sidebar_width = reader.docked_sidebar_width(window);
        let translation = reader.split_translation_button(window, c, cx);
        let bar_width = f32::from(window.viewport_size().width)
            - sidebar_width
            - if translation.is_some() {
                TAB_LIST_WIDTH
            } else {
                0.
            };
        let font_size = window.rem_size() * (12. / 16.);
        let tab_font = font(reader.prefs.ui_font.clone());
        let rem_bits = f32::from(window.rem_size()).to_bits();
        let mut cache = self.tab_bar_cache.borrow_mut();
        if cache.rem_bits != rem_bits || cache.font_family != reader.prefs.ui_font {
            cache.entries.clear();
            cache.rem_bits = rem_bits;
            cache.font_family.clone_from(&reader.prefs.ui_font);
        }
        // The active label uses a heavier, sometimes wider face. Reserve the
        // larger width for both states so activation never clips the suffix.
        let mut active_font = tab_font.clone();
        active_font.weight = FontWeight::MEDIUM;
        let measure = |text: &str| {
            text_width(window, &tab_font, font_size, text).max(text_width(
                window,
                &active_font,
                font_size,
                text,
            ))
        };
        cache.update_text(&self.tabs, f32::from(font_size), measure);
        let membership: Vec<_> = self.tabs.iter().map(|tab| tab.group.as_ref()).collect();
        let (strip, selected) = groups::strip(&membership, self.active);
        let mut widths: Vec<_> = strip
            .iter()
            .map(|entry| match *entry {
                StripEntry::Tab(i) => {
                    cache.entries[&self.tabs[i].reader.entity_id().as_u64()].width
                }
                StripEntry::Group(i, count) => {
                    let g = membership[i].unwrap();
                    let dirty = g.collapsed && self.tabs[i..i + count].iter().any(|t| t.dirty);
                    let chrome = f32::from(window.rem_size()) * 2.85
                        + measure(&count.to_string())
                        + if dirty { 12. } else { 0. };
                    (measure(&g.name) + chrome).ceil().clamp(92., 184.)
                }
            })
            .collect();
        fit_tab_widths(&mut widths, &strip, bar_width, f32::from(font_size));
        let (mut range, overflow) = visible_tab_range(&widths, selected, bar_width);
        if !cx.has_active_drag() {
            cache.drag = Default::default();
        }
        let from = cache
            .drag
            .source
            .and_then(|id| self.tabs.iter().position(|t| t.reader.entity_id() == id));
        if overflow && from.is_some() {
            range = cache
                .drag
                .visible(&widths, range, overflow_tab_width(bar_width), window);
        }
        let max_single = if overflow {
            overflow_tab_width(bar_width)
        } else {
            tab_max_width(f32::from(font_size))
        };
        let mut bar = div()
            .h(px(BAR_HEIGHT))
            .flex()
            .items_center()
            .flex_none()
            .bg(c.panel)
            .when(sidebar_width > 0., |d| {
                d.child(reader.sidebar_header(c, sidebar_width, window, cx))
            });
        for slot in range {
            let tab_width = widths[slot].min(max_single);
            let index = match strip[slot] {
                StripEntry::Tab(i) => i,
                StripEntry::Group(start, count) => {
                    let group = membership[start].unwrap();
                    let color = groups::color(group);
                    let name = group.name.clone();
                    let owner = handle.clone();
                    let menu = handle.clone();
                    let target = self.tabs[start].reader.entity_id();
                    let dest = handle.clone();
                    let label = group.name.clone();
                    let active = selected == slot;
                    let dirty =
                        group.collapsed && self.tabs[start..start + count].iter().any(|t| t.dirty);
                    let mut tip = format!("{} ({count})", group.name);
                    if active {
                        tip.push_str(&format!(" · {}", self.tabs[self.active].name()));
                    }
                    if dirty {
                        tip = crate::tr_format!(
                            "{} · 有未保存的批注",
                            "{} · Unsaved annotations",
                            tip
                        );
                    }
                    bar = bar.child(
                        div()
                            .id(("tab-group", start))
                            .relative()
                            .h_full()
                            .w(px(tab_width))
                            .flex_none()
                            .border_b_1()
                            .border_color(c.hairline())
                            .flex()
                            .items_center()
                            .px(px(2.))
                            .py(px(4.))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let _ = owner.update(cx, |ws, cx| ws.toggle_group(&name, cx));
                            })
                            .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.clone(), c)).into())
                            .on_mouse_down(MouseButton::Right, move |_, w, cx| {
                                w.prevent_default();
                                cx.stop_propagation();
                                let _ = menu.update(cx, |ws, cx| {
                                    if let Some(i) =
                                        ws.tabs.iter().position(|t| t.reader.entity_id() == target)
                                    {
                                        ws.edit_group(i, groups::Scope::Group, w, cx);
                                    }
                                });
                            })
                            .on_drop(move |drag: &DraggedTab, _, cx| {
                                let _ = dest.update(cx, |ws, cx| {
                                    if let Some(g) = ws.find_group(&label).cloned() {
                                        ws.move_to_group(drag.id, Some(g), cx);
                                    }
                                });
                            })
                            .drag_over::<DraggedTab>(move |d, _, _, _| d.bg(color.opacity(0.25)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px(px(6.))
                                    .w_full()
                                    .h_full()
                                    .rounded(px(7.))
                                    .bg(color.opacity(if active { 0.22 } else { 0.12 }))
                                    .when(active, |d| {
                                        d.border_1().border_color(color.opacity(0.45))
                                    })
                                    .when(!active, |d| d.hover(move |d| d.bg(color.opacity(0.18))))
                                    .child(super::header::symbol(
                                        if group.collapsed {
                                            "\u{e76c}"
                                        } else {
                                            "\u{e70d}"
                                        },
                                        10.,
                                        color,
                                    ))
                                    .child(
                                        div()
                                            .text_color(c.ink)
                                            .text_size(rems(12. / 16.))
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .child(group.name.clone()),
                                    )
                                    .when(dirty, |d| {
                                        d.child(
                                            div()
                                                .size(px(6.))
                                                .flex_none()
                                                .rounded_full()
                                                .bg(c.accent),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(rems(11. / 16.))
                                            .text_color(c.ink)
                                            .child(count.to_string()),
                                    ),
                            )
                            .child(reorder::drop_zone(
                                div().absolute().left_0().top_0().bottom_0().w(px(14.)),
                                handle,
                                DropSite::BeforeGroup(target),
                                c.accent,
                            )),
                    );
                    continue;
                }
            };
            let tab = &self.tabs[index];
            let name_px = tab_width - tab_chrome(f32::from(font_size), tab.dirty);
            let name_width_bits = name_px.to_bits();
            let active = index == self.active;
            let full_path = tab.tooltip();
            let target = tab.reader.entity_id();
            let id = target.as_u64();
            let entry = cache
                .entries
                .get_mut(&id)
                .expect("cached entry inserted above");
            let label = match &entry.truncated_for_width {
                Some((bits, cached)) if *bits == name_width_bits => cached.clone(),
                _ => {
                    let truncated = entry.name.fit(name_px, measure);
                    entry.truncated_for_width = Some((name_width_bits, truncated.clone()));
                    truncated
                }
            };
            let select = handle.clone();
            let drag_owner = handle.clone();
            let drag_name = entry.name.text.clone();
            let drag_font = tab_font.clone();
            let close = handle.clone();
            let middle_close = handle.clone();
            let menu = handle.clone();
            let menu_target = self
                .tab_context_menu()
                .is_some_and(|menu| menu.target == target);
            bar = bar.child(
                div()
                    .id(("tab", id))
                    .when(self.tabs.len() > 1 || tab.group.is_some(), |d| {
                        d.on_drag(
                            DraggedTab {
                                id: target,
                                can_split: Cell::new(false),
                            },
                            move |drag, offset, w, cx| {
                                let _ = drag_owner.update(cx, |ws, cx| {
                                    let source = ws
                                        .tabs
                                        .iter()
                                        .position(|t| t.reader.entity_id() == drag.id);
                                    drag.can_split
                                        .set(source.is_some_and(|i| ws.can_split(i, cx)));
                                    ws.tab_bar_cache.borrow_mut().drag.begin(drag.id);
                                    cx.notify();
                                });
                                cx.new(|_| {
                                    reorder::Preview::new(
                                        &drag_name,
                                        &drag_font,
                                        c,
                                        offset,
                                        drag.can_split.get(),
                                        w,
                                    )
                                })
                            },
                        )
                    })
                    .relative()
                    .w(px(tab_width))
                    .h_full()
                    .flex_none()
                    .px(px(2.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(c.hairline())
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        let _ = middle_close.update(cx, |ws, cx| {
                            ws.request_close(Some(target), window, cx);
                        });
                    })
                    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        let _ = menu.update(cx, |ws, cx| {
                            ws.open_tab_menu(target, event.position, window, cx)
                        });
                    })
                    .on_click(move |_, window, cx| {
                        let _ = select.update(cx, |ws, cx| ws.activate_tab(target, window, cx));
                    })
                    .child(
                        div()
                            .relative()
                            .size_full()
                            .rounded(px(7.))
                            .pl(px(8.))
                            .pr(px(4.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .border_1()
                            .when(active, |d| {
                                d.bg(c.paper)
                                    .border_color(c.line)
                                    .shadow_sm()
                                    .text_color(c.accent)
                                    .font_weight(FontWeight::MEDIUM)
                            })
                            .when(!active, |d| {
                                d.border_color(transparent_black())
                                    .text_color(c.muted)
                                    .when(menu_target, |d| d.bg(c.muted.opacity(0.12)))
                                    .when(!menu_target, |d| {
                                        d.hover(move |d| {
                                            d.bg(c.muted.opacity(0.09)).text_color(c.ink)
                                        })
                                    })
                            })
                            .when_some(tab.group.as_ref(), |d, g| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left(px(10.))
                                        .right(px(10.))
                                        .bottom(px(1.))
                                        .h(px(2.))
                                        .rounded_full()
                                        .bg(groups::color(g)),
                                )
                            })
                            .child(
                                super::header::symbol(
                                    "\u{e8a5}",
                                    12.,
                                    if active { c.accent } else { c.muted },
                                )
                                .w(font_size),
                            )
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
                                    .rounded(px(5.))
                                    .text_color(c.muted)
                                    .hover(move |d| d.bg(c.muted.opacity(0.14)).text_color(c.ink))
                                    .active(move |d| d.bg(c.selected).text_color(c.accent))
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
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
                                    .child(crate::icons::icon("\u{e711}", 9.)),
                            ),
                    )
                    .child(reorder::tab_zones(
                        handle,
                        target,
                        tab.group.as_ref().map_or(c.accent, groups::color),
                        from,
                        index,
                    )),
            );
        }
        bar = bar.child(reorder::drop_zone(
            div()
                .flex_1()
                .h_full()
                .border_b_1()
                .border_color(c.hairline()),
            handle,
            // Blank space always means the end, never a hidden group member.
            DropSite::End,
            c.accent,
        ));
        if overflow {
            for (back, label) in [(true, "‹"), (false, "›")] {
                let owner = handle.clone();
                let scroll = handle.clone();
                bar = bar.child(
                    div()
                        .id(if back { "previous-tab" } else { "next-tab" })
                        .w(px(TAB_ARROW_WIDTH))
                        .flex_none()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_b_1()
                        .border_color(c.hairline())
                        .cursor_pointer()
                        .text_color(c.muted)
                        .hover(move |d| d.bg(c.muted.opacity(0.10)).text_color(c.ink))
                        .drag_over::<DraggedTab>(move |d, _, _, _| {
                            d.bg(c.accent.opacity(0.16)).text_color(c.accent)
                        })
                        .on_drag_move::<DraggedTab>(move |event, _, cx| {
                            if event.bounds.contains(&event.event.position) {
                                let _ = scroll.update(cx, |ws, _| {
                                    ws.tab_bar_cache
                                        .borrow_mut()
                                        .drag
                                        .hover_arrow(back, event.bounds)
                                });
                            }
                        })
                        .on_click(move |_, w, cx| {
                            let _ = owner.update(cx, |ws, cx| ws.cycle(back, w, cx));
                        })
                        .child(label),
                );
            }
        }
        let slot = || {
            div()
                .w(px(TAB_LIST_WIDTH))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .border_b_1()
                .border_color(c.hairline())
        };
        if let Some(toggle) = translation {
            bar = bar.child(slot().child(toggle));
        }
        // Tight layouts can leave no blank space after the last tab. Reuse
        // the list button's footprint during a drag so targets never shift.
        let end = slot();
        bar.child(if from.is_some() {
            reorder::drop_zone(
                end.bg(c.selection_background(0.08))
                    .text_color(c.accent_on_selection())
                    .text_size((window.rem_size() * 0.7).clamp(px(10.), px(13.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("末尾")),
                handle,
                DropSite::End,
                c.accent,
            )
        } else {
            end.child(reader.tab_list_button(self.tab_list_open(), c, cx))
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn small_labels_stay_readable_on_selected_and_hovered_surfaces() {
        use super::{Colors, Hsla};
        use crate::preferences::{Palette, Preferences, has_text_contrast};
        let rgb = |color: Hsla| u32::from(color.to_rgb()) >> 8;
        for palette in [Palette::Zed, Palette::Fresh, Palette::Ink, Palette::Custom] {
            let prefs = Preferences {
                palette,
                ..Preferences::default()
            };
            for dark in [false, true] {
                let c = Colors::new(&prefs, dark);
                let check = |text, background| {
                    assert!(
                        has_text_contrast(rgb(text), rgb(background)),
                        "{palette:?} dark={dark}, text #{:06x} on #{:06x}",
                        rgb(text),
                        rgb(background)
                    );
                };
                check(
                    c.muted_on_selection(),
                    c.paper.blend(c.selection_background(0.13)),
                );
                check(c.muted_on_selection(), c.canvas);
                check(
                    c.accent_on_selection(),
                    c.panel.blend(c.selection_background(0.14)),
                );
                check(
                    c.accent_on_selection(),
                    c.paper.blend(c.selection_background(0.22)),
                );
                check(c.on_accent, c.accent);
            }
        }
    }

    #[test]
    fn titles_preserve_short_names_and_distinguishing_suffixes() {
        let measure = |s: &str| s.chars().count() as f32 * 7.3;
        let name = "Document-01.pdf";
        for dirty in [false, true] {
            let chrome = super::tab_chrome(12.3, dirty);
            let width = (measure(name) + chrome).ceil();
            assert_eq!(
                super::tab_label(name, width - chrome, measure).as_ref(),
                name
            );
        }
        for suffix in ["01.pdf", "02.pdf"] {
            let long = format!("控制器技术手册与运行维护说明书-{suffix}");
            let label = super::tab_label(&long, 104., measure);
            assert!(label.starts_with("控制器") && label.ends_with(suffix));
            assert!(measure(&label) <= 104.);
        }
    }

    #[test]
    fn narrow_titles_keep_revision_numbers_and_complete_graphemes() {
        use unicode_segmentation::UnicodeSegmentation;
        let measure = |s: &str| s.graphemes(true).count() as f32;
        for revision in ["01", "02"] {
            let name = format!("e\u{301}👩‍🔬实验室测量记录-版本{revision}.PDF");
            let label = super::tab_label(&name, 5., measure);
            assert_eq!(label.as_ref(), format!("e\u{301}👩‍🔬…{revision}"));
        }
        assert_eq!(super::tab_label("A.pdf", 5., measure).as_ref(), "A.pdf");
        assert_eq!(super::tab_label("ABC.PDF", 4., measure).as_ref(), "ABC");
        assert_eq!(super::tab_label("ABC.txt", 5., measure).as_ref(), "AB…xt");
        for ext in ["md", "MARKDOWN"] {
            let name = format!("2026 产品评审纪要 v5.7.{ext}");
            assert!(super::tab_label(&name, 11., measure).ends_with("v5.7"));
        }
    }

    #[test]
    fn file_titles_are_always_single_line_and_preserve_the_original_path() {
        let path = std::path::Path::new("docs/one\ntwo\tthree\rfour.pdf");
        assert_eq!(super::file_label(path), "one two three four.pdf");
        assert_eq!(path.file_name().unwrap(), "one\ntwo\tthree\rfour.pdf");
    }

    #[test]
    fn fitting_shortens_long_titles_only_if_every_tab_can_stay_readable() {
        use super::{StripEntry::*, TAB_LIST_WIDTH, fit_tab_widths, visible_tab_range};
        let entries = [Tab(0), Group(1, 2), Tab(1), Tab(2)];
        let original = [112., 184., 220., 194.];
        let mut widths = original;
        fit_tab_widths(&mut widths, &entries, 650. + TAB_LIST_WIDTH, 12.);
        assert_eq!(widths, [112., 184., 177., 177.]);
        assert_eq!(
            visible_tab_range(&widths, 2, 650. + TAB_LIST_WIDTH),
            (0..4, false)
        );
        for (budget, font) in [(740., 12.), (480., 12.), (630., 20.)] {
            let mut widths = original;
            fit_tab_widths(&mut widths, &entries, budget + TAB_LIST_WIDTH, font);
            assert_eq!(widths, original);
        }
    }

    #[test]
    fn larger_tabs_use_spare_width_without_displacing_neighbors() {
        use super::{StripEntry::Tab, fit_tab_widths, tab_max_width, visible_tab_range};
        assert_eq!(tab_max_width(12.), 228.);
        let mut widths = [tab_max_width(20.), 284.];
        fit_tab_widths(&mut widths, &[Tab(0), Tab(1)], 900., 20.);
        assert_eq!(widths, [356., 284.]);
        fit_tab_widths(&mut widths, &[Tab(0), Tab(1)], 550., 20.);
        assert_eq!(widths, [257., 257.]);
        assert_eq!(visible_tab_range(&widths, 1, 550.), (0..2, false));
    }

    #[test]
    fn scrollable_strip_keeps_the_next_tab_visible_at_large_font_sizes() {
        use super::{StripEntry::Tab, fit_tab_widths, visible_tab_range};
        let tabs = [Tab(0), Tab(1), Tab(2), Tab(3), Tab(4)];
        let mut widths = [228.; 5];
        // 454 px between the two arrows and the list button. Leaving
        // titles at 228 px would put just one tab in that space.
        fit_tab_widths(&mut widths, &tabs, 546., 20.);
        assert_eq!(widths, [227.; 5]);
        assert_eq!(visible_tab_range(&widths, 0, 546.), (0..2, true));
        assert_eq!(visible_tab_range(&widths, 4, 546.), (3..5, true));
        let mut mixed = [112., 228., 228., 220., 226.];
        fit_tab_widths(&mut mixed, &tabs, 726., 20.);
        assert_eq!(mixed[0], 112.);
        assert_eq!(visible_tab_range(&mixed, 2, 726.), (1..4, true));
    }

    #[test]
    fn tab_menu_navigation_reaches_hidden_tabs_and_wraps() {
        use super::menu_index;

        assert_eq!(menu_index("down", None, 0), None);
        assert_eq!(menu_index("down", None, 3), Some(0));
        assert_eq!(menu_index("up", None, 3), Some(2));
        assert_eq!(menu_index("down", Some(0), 1), Some(0));
        assert_eq!(menu_index("down", Some(11), 12), Some(0));
        assert_eq!(menu_index("up", Some(0), 12), Some(11));
        assert_eq!(menu_index("end", Some(0), 12), Some(11));
        assert_eq!(menu_index("home", Some(11), 12), Some(0));
        assert_eq!(menu_index("up", Some(8), 12), Some(7));
        assert_eq!(menu_index("down", Some(8), 12), Some(9));
        assert_eq!(menu_index("right", Some(8), 12), None);
    }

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
        // The list button and both arrows leave 288 px for the active tab and its neighbors.
        assert_eq!(
            super::visible_tab_range(&[150., 140., 120., 160.], 2, 380.),
            (1..3, true)
        );
    }

    #[test]
    fn tab_bar_reserves_the_list_button_before_deciding_overflow() {
        let widths = [120., 160., 140.];
        let exact = 420. + super::TAB_LIST_WIDTH;
        assert_eq!(super::visible_tab_range(&widths, 2, exact), (0..3, false));
        assert_eq!(
            super::visible_tab_range(&widths, 2, exact - 1.),
            (1..3, true)
        );
        assert_eq!(super::visible_tab_range(&widths, 2, 380.), (2..3, true));
    }
}
