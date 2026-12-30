use super::{Reader, ScrollBar, file_labels};
use crate::find_input::{FindInput, QueryChanged};
use crate::i18n::{Language, language, tr};
use crate::md2typst::frontmatter::{HeaderRevision, header_revision, write_frontmatter};
use crate::md2typst::mermaid::MermaidSession;
use crate::md2typst::parser::inspect_markdown;
use crate::md2typst::pipeline::run_conversion_pipeline_with_mermaid;
use crate::md2typst::templates::TemplateManager;
use crate::md2typst::typst::{check_typst_version, download_typst, resolve_typst_binary};
use crate::md2typst::{
    ConversionOptions, ConversionOutcome, ConversionResult, DocumentMetadata, EventLevel,
    LayoutOverrides, StageEvent, StageKind, TemplateConfig, TypstSource, TypstStatus,
    is_markdown_path,
};
use crate::preferences::{MarkdownPreferences, Preferences};
use crate::settings_ui::{
    corners::{RADIUS, apply as apply_corners},
    window::{attach_to_owner, macos_traffic_light_position, native_handle},
};
use gpui::{
    AnyWindowHandle, App, Context, Div, Entity, ExternalPaths, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, PathPromptOptions, SharedString, Stateful, Subscription, Window,
    WindowAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, prelude::*, px,
    rgb, size,
};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

mod batch;
mod logs;
mod metadata;
mod preview;
mod templates;
use batch::{Batch, OutputPlan, Scope};

fn conversion_shortcut(key: &str) -> String {
    let primary = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    format!("{primary}+{key}")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ActiveTab {
    Metadata,
    Templates,
    Logs,
}

#[derive(Clone)]
pub(super) struct QueuedFile {
    pub(super) path: PathBuf,
    pub(super) file_name: String,
    pub(super) metadata: DocumentMetadata,
    layout_overrides: LayoutOverrides,
    // Keep unparseable edits on their own row until corrected or cleared.
    invalid_margin: Option<String>,
    source_header: HeaderRevision,
    write_pending: Option<Arc<()>>,
    pub(super) mermaid_count: usize,
    pub(super) image_count: usize,
    pub(super) last_result: Option<ConversionResult>,
    outputs: Vec<PathBuf>,
}

impl QueuedFile {
    fn edit_margin(&mut self, text: String) {
        let parsed = crate::md2typst::PageMargin::parse_shorthand(&text);
        self.invalid_margin = (parsed.is_none() && !text.trim().is_empty()).then_some(text);
        self.metadata.margin = parsed;
    }

    fn margin_text(&self) -> String {
        self.invalid_margin
            .clone()
            .or_else(|| {
                self.metadata
                    .margin
                    .as_ref()
                    .map(crate::md2typst::PageMargin::to_shorthand_string)
            })
            .unwrap_or_default()
    }

    // Changing folders or retrying a failed conversion does not relinquish
    // this row's earlier results. Removing the row releases all of them.
    fn record_result(&mut self, result: ConversionResult) {
        for path in result
            .pdf_path
            .iter()
            .chain(result.typ_path.as_ref().or(result.assets_dir.as_ref()))
        {
            if !self
                .outputs
                .iter()
                .any(|p| crate::session::same_path(p, path))
            {
                self.outputs.push(path.clone());
            }
        }
        self.last_result = Some(result);
    }
}

// Removing an earlier row shifts the same document left. Only removing the
// active row should select a neighbor (next, then previous at the end).
fn selection_after_removal(selected: usize, removed: usize, remaining: usize) -> usize {
    if removed < selected {
        selected - 1
    } else {
        selected.min(remaining.saturating_sub(1))
    }
}

#[derive(Clone, Copy)]
pub(super) struct ThemeColors {
    pub(super) compact: bool,
    preview_columns: u16,
    dark: bool,
    custom: bool,
    pub(super) paper: u32,
    pub(super) panel: u32,
    pub(super) ink: u32,
    pub(super) muted: u32,
    pub(super) line: u32,
    pub(super) selected: u32,
    pub(super) accent: u32,
    pub(super) on_accent: u32,
}

impl ThemeColors {
    fn from_window(prefs: &Preferences, window: &Window) -> Self {
        let dark = prefs.uses_dark(matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ));
        let p = prefs.palette.resolve(&prefs.custom_theme, dark);
        let width = window.viewport_size().width;
        let compact = width < px(236.) + window.rem_size() * 26.;
        let content_width = width - px(if compact { 224. } else { 276. });
        let tile_width = px(66.) + window.rem_size() * 7.;
        Self {
            compact,
            preview_columns: if content_width >= tile_width * 3. {
                3
            } else if content_width >= tile_width * 2. - px(24.) {
                2
            } else {
                1
            },
            dark,
            custom: prefs.palette == crate::preferences::Palette::Custom,
            paper: p.paper,
            panel: p.panel,
            ink: p.ink,
            muted: p.muted,
            line: p.line,
            selected: p.selected,
            accent: p.accent,
            on_accent: p.on_accent,
        }
    }
}

pub(crate) struct MarkdownWindow {
    pub(super) reader: Entity<Reader>,
    owner: AnyWindowHandle,
    focus: FocusHandle,
    corner_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
    pub(super) active_tab: ActiveTab,
    pub(super) queue: Vec<QueuedFile>,
    pub(super) selected: usize,
    pub(super) templates: Vec<TemplateConfig>,
    pub(super) selected_template_id: String,
    choosing_template: bool,
    pub(super) typst_status: TypstStatus,
    pub(super) checking_typst: bool,
    typst_check_gen: u64,
    inspecting_count: usize,
    pub(super) downloading_typst: bool,
    pub(super) download_progress: Option<(u64, Option<u64>)>,
    batch: Option<Batch>,
    pub(super) cancel_flag: Arc<AtomicBool>,
    pub(super) logs: Vec<StageEvent>,
    pub(super) status_message: String,
    pub(super) title_input: Entity<FindInput>,
    pub(super) subtitle_input: Entity<FindInput>,
    pub(super) author_input: Entity<FindInput>,
    pub(super) date_input: Entity<FindInput>,
    pub(super) organization_input: Entity<FindInput>,
    pub(super) version_input: Entity<FindInput>,
    pub(super) status_input: Entity<FindInput>,
    pub(super) document_id_input: Entity<FindInput>,
    pub(super) margin_input: Entity<FindInput>,
    pub(super) show_advanced_options: bool,
    tab_scroll: [gpui::ScrollHandle; 3],
    queue_scroll: gpui::ScrollHandle,
    margin_anchor: gpui::ScrollAnchor,
    reveal_margin: bool,
    title_language: Language,
}

impl Focusable for MarkdownWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MarkdownWindow {
    pub(crate) fn open(
        reader: Entity<Reader>,
        initial_paths: Vec<PathBuf>,
        owner: &Window,
        cx: &mut App,
    ) -> gpui::Result<WindowHandle<Self>> {
        let display = owner.display(cx);
        let available = display.as_ref().map_or(owner.bounds(), |d| d.bounds());
        let width = px(900.).min(available.size.width);
        let height = px(680.).min(available.size.height);
        let center = owner.bounds().center();
        let origin = gpui::point(
            (center.x - width * 0.5).clamp(available.left(), available.right() - width),
            (center.y - height * 0.5).clamp(available.top(), available.bottom() - height),
        );
        let options = WindowOptions {
            kind: WindowKind::Floating,
            show: !cfg!(windows),
            focus: !cfg!(windows),
            display_id: display.map(|d| d.id()),
            window_bounds: Some(WindowBounds::Windowed(gpui::Bounds::new(
                origin,
                size(width, height),
            ))),
            window_min_size: Some(size(px(640.).min(width), px(440.).min(height))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some(tr("Markdown 转 Typst / PDF").into()),
                appears_transparent: true,
                traffic_light_position: macos_traffic_light_position(),
            }),
            ..Default::default()
        };
        let native_owner = native_handle(owner)?;
        let owner_handle = owner.window_handle();

        let handle = cx.open_window(options, move |window, cx| {
            window.on_window_should_close(cx, move |_, cx| {
                cx.defer(move |cx| {
                    let _ = owner_handle.update(cx, |_, w, _| w.activate_window());
                });
                true
            });
            cx.new(|cx| Self::new(reader, owner_handle, initial_paths, window, cx))
        })?;

        handle.update(cx, |this, window, cx| {
            let hwnd = match attach_to_owner(window, native_owner) {
                Ok(hwnd) => hwnd,
                Err(error) => {
                    window.remove_window();
                    return Err(error);
                }
            };
            this.corner_subscription = apply_corners(hwnd, window, cx);
            window.activate_window();
            window.focus(&this.focus);
            Ok(())
        })??;

        Ok(handle)
    }

    fn new(
        reader: Entity<Reader>,
        owner: AnyWindowHandle,
        initial_paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let md_prefs = reader.read(cx).prefs.markdown.clone();
        let (templates, init_tpl_err) = match TemplateManager::load_default() {
            Ok(m) => (m.list_templates(), None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let default_tpl = templates
            .iter()
            .find(|t| t.id == md_prefs.default_template_id)
            .or_else(|| templates.first())
            .map(|t| t.id.clone())
            .unwrap_or_else(|| "formal-spec".into());
        let typst_status = TypstStatus {
            available: false,
            path: String::new(),
            version: String::new(),
            source: TypstSource::None,
            error: None,
        };

        let title_input = cx.new(|cx| FindInput::with_hint("输入文档标题", cx));
        let subtitle_input = cx.new(|cx| FindInput::with_hint("可选副标题", cx));
        let author_input = cx.new(|cx| FindInput::with_hint("可选作者", cx));
        let date_input = cx.new(|cx| FindInput::with_hint("例如 2026 年 12 月 3 日", cx));
        let organization_input = cx.new(|cx| FindInput::with_hint("可选单位或团队", cx));
        let version_input = cx.new(|cx| FindInput::with_hint("例如 v1.0", cx));
        let status_input = cx.new(|cx| FindInput::with_hint("例如 评审稿", cx));
        let document_id_input = cx.new(|cx| FindInput::with_hint("例如 DOC-001", cx));
        let margin_input = cx.new(|cx| FindInput::with_hint("留空沿用模板，如 2cm 2.4cm", cx));

        let mut subs = vec![
            cx.observe(&reader, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            // Picking a template or removing a row can remove the focused button.
            cx.on_focus_lost(window, |this, window, _| window.focus(&this.focus)),
        ];

        for (field, input) in [
            (0usize, &title_input),
            (1, &subtitle_input),
            (2, &author_input),
            (3, &date_input),
            (4, &organization_input),
            (5, &version_input),
            (6, &status_input),
            (7, &document_id_input),
            (8, &margin_input),
        ] {
            subs.push(
                cx.subscribe(input, move |this, entity, _: &QueryChanged, cx| {
                    let val = entity.read(cx).value().to_string();
                    if let Some(item) = this.queue.get_mut(this.selected) {
                        match field {
                            0 => item.metadata.title = val,
                            1 => item.metadata.subtitle = val,
                            2 => item.metadata.author = val,
                            3 => item.metadata.date = val,
                            4 => item.metadata.organization = val,
                            5 => item.metadata.version = val,
                            6 => item.metadata.status = val,
                            7 => item.metadata.layout.document_id = val,
                            _ => {
                                item.edit_margin(val);
                                cx.notify();
                            }
                        }
                    }
                }),
            );
        }

        let tab_scroll = std::array::from_fn(|_| gpui::ScrollHandle::new());
        let mut this = Self {
            reader,
            owner,
            focus: cx.focus_handle(),
            corner_subscription: None,
            _subscriptions: subs,
            active_tab: ActiveTab::Metadata,
            queue: Vec::new(),
            selected: 0,
            templates,
            selected_template_id: default_tpl,
            choosing_template: false,
            typst_status,
            checking_typst: true,
            typst_check_gen: 0,
            inspecting_count: 0,
            downloading_typst: false,
            download_progress: None,
            batch: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            logs: Vec::new(),
            status_message: init_tpl_err.unwrap_or_else(|| tr("就绪").into()),
            title_input,
            subtitle_input,
            author_input,
            date_input,
            organization_input,
            version_input,
            status_input,
            document_id_input,
            margin_input,
            show_advanced_options: false,
            margin_anchor: gpui::ScrollAnchor::for_handle(
                tab_scroll[ActiveTab::Metadata as usize].clone(),
            ),
            tab_scroll,
            queue_scroll: gpui::ScrollHandle::new(),
            reveal_margin: false,
            title_language: language(),
        };
        this.refresh_typst_status(cx);
        this.add_files(initial_paths, cx);
        this
    }

    pub(crate) fn reveal_and_add(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_files(paths, cx);
        window.activate_window();
        window.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn md_prefs(&self, cx: &App) -> MarkdownPreferences {
        self.reader.read(cx).prefs.markdown.clone()
    }

    pub(super) fn update_md_prefs(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut MarkdownPreferences),
    ) {
        self.reader.update(cx, |r, cx| {
            r.set_preference(cx, |p| change(&mut p.markdown));
        });
    }

    pub(super) fn refresh_templates(&mut self) {
        match TemplateManager::load_default() {
            Ok(mgr) => {
                self.templates = mgr.list_templates();
                if !self
                    .templates
                    .iter()
                    .any(|t| t.id == self.selected_template_id)
                    && let Some(first) = self.templates.first()
                {
                    self.selected_template_id = first.id.clone();
                }
            }
            Err(e) => {
                self.status_message = e;
            }
        }
    }

    pub(super) fn refresh_typst_status(&mut self, cx: &mut Context<Self>) {
        let configured = self.md_prefs(cx).typst_path;
        self.typst_check_gen = self.typst_check_gen.wrapping_add(1);
        let check_id = self.typst_check_gen;
        self.checking_typst = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let status = cx
                .background_executor()
                .spawn(async move { check_typst_version(&configured) })
                .await;
            let _ = this.update(cx, |win, cx| {
                if win.typst_check_gen == check_id {
                    win.typst_status = status;
                    win.checking_typst = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn add_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let mut raw_candidates = Vec::new();
        for path in paths {
            if !is_markdown_path(&path) {
                continue;
            }
            raw_candidates.push(std::path::absolute(&path).unwrap_or(path));
        }
        if raw_candidates.is_empty() {
            if !self.busy() {
                self.status_message = tr("请选择 .md 或 .markdown 文件。").into();
                cx.notify();
            }
            return;
        }
        let existing_paths: Vec<PathBuf> =
            self.queue.iter().map(|item| item.path.clone()).collect();

        self.inspecting_count += 1;
        if !self.busy() {
            self.status_message = tr("正在读取 Markdown 文件…").into();
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            enum Inspected {
                Ok {
                    abs: PathBuf,
                    canon: PathBuf,
                    info: Box<crate::md2typst::FileInspection>,
                    source_header: HeaderRevision,
                },
                Err(String),
            }
            struct AddOutcome {
                existing_match: Option<PathBuf>,
                existing_canons: Vec<(PathBuf, PathBuf)>,
                results: Vec<Inspected>,
            }
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let existing_canons: Vec<(PathBuf, PathBuf)> = existing_paths
                        .into_iter()
                        .map(|p| {
                            let c = p.canonicalize().unwrap_or_else(|_| p.clone());
                            (p, c)
                        })
                        .collect();
                    let mut existing_match: Option<PathBuf> = None;
                    let mut candidates = Vec::new();
                    let mut seen_new = std::collections::HashSet::new();
                    for abs in raw_candidates {
                        let canon = abs.canonicalize().unwrap_or_else(|_| abs.clone());
                        if let Some((orig, _)) = existing_canons.iter().find(|(_, c)| *c == canon) {
                            if existing_match.is_none() {
                                existing_match = Some(orig.clone());
                            }
                            continue;
                        }
                        if seen_new.insert(canon.clone()) {
                            candidates.push((abs, canon));
                        }
                    }

                    let mut results = Vec::with_capacity(candidates.len());
                    for (abs, canon) in candidates {
                        match std::fs::read_to_string(&abs) {
                            Ok(content) => {
                                let info = Box::new(inspect_markdown(&content, &abs));
                                results.push(Inspected::Ok {
                                    abs,
                                    canon,
                                    info,
                                    source_header: header_revision(&content),
                                });
                            }
                            Err(e) => {
                                results.push(Inspected::Err(crate::tr_format!(
                                    "读取 {} 失败，{e}",
                                    "Could not read {}. {e}",
                                    abs.display()
                                )));
                            }
                        }
                    }
                    AddOutcome {
                        existing_match,
                        existing_canons,
                        results,
                    }
                })
                .await;

            let _ = this.update(cx, |win, cx| {
                win.inspecting_count = win.inspecting_count.saturating_sub(1);
                let mut first_new: Option<usize> = None;
                let mut first_err: Option<String> = None;
                let mut known_canons: std::collections::HashSet<PathBuf> = outcome
                    .existing_canons
                    .iter()
                    .map(|(_, c)| c.clone())
                    .collect();
                for q in &win.queue {
                    if !outcome.existing_canons.iter().any(|(p, _)| p == &q.path) {
                        known_canons.insert(
                            std::path::absolute(&q.path).unwrap_or_else(|_| q.path.clone()),
                        );
                    }
                }
                for item in outcome.results {
                    match item {
                        Inspected::Ok {
                            abs,
                            canon,
                            info,
                            source_header,
                        } => {
                            if win.queue.iter().any(|q| q.path == abs)
                                || !known_canons.insert(canon)
                            {
                                continue;
                            }
                            let mut meta = info.metadata;
                            if let Some(tpl) = win
                                .templates
                                .iter()
                                .find(|t| t.id == win.selected_template_id)
                            {
                                info.layout_overrides
                                    .apply_defaults(&mut meta, &tpl.defaults);
                            }
                            let idx = win.queue.len();
                            win.queue.push(QueuedFile {
                                path: abs,
                                file_name: info.file_name,
                                metadata: meta,
                                layout_overrides: info.layout_overrides,
                                invalid_margin: None,
                                source_header,
                                write_pending: None,
                                mermaid_count: info.mermaid_count,
                                image_count: info.image_count,
                                last_result: None,
                                outputs: Vec::new(),
                            });
                            if first_new.is_none() {
                                first_new = Some(idx);
                            }
                        }
                        Inspected::Err(e) => {
                            if first_err.is_none() {
                                first_err = Some(e);
                            }
                        }
                    }
                }
                if let Some(idx) = first_new {
                    win.select_queue_item(idx, cx);
                } else if let Some(matched_path) = outcome.existing_match
                    && let Some(pos) = win.queue.iter().position(|q| q.path == matched_path)
                {
                    win.select_queue_item(pos, cx);
                }
                if win.inspecting_count == 0 && !win.busy() {
                    win.status_message = first_err.unwrap_or_else(|| tr("就绪").into());
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn select_queue_item(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.queue.len() {
            return;
        }
        self.selected = idx;
        self.queue_scroll.scroll_to_item(idx);
        self.sync_inputs_from_selected(cx);
        cx.notify();
    }

    pub(super) fn sync_inputs_from_selected(&mut self, cx: &mut Context<Self>) {
        // Loading a row must not emit QueryChanged events for the new selection.
        let item = self.queue.get(self.selected);
        let meta = item.map(|row| &row.metadata);
        let margin = item.map(QueuedFile::margin_text).unwrap_or_default();
        for (input, text) in [
            (&self.title_input, meta.map(|m| &m.title)),
            (&self.subtitle_input, meta.map(|m| &m.subtitle)),
            (&self.author_input, meta.map(|m| &m.author)),
            (&self.date_input, meta.map(|m| &m.date)),
            (&self.organization_input, meta.map(|m| &m.organization)),
            (&self.version_input, meta.map(|m| &m.version)),
            (&self.status_input, meta.map(|m| &m.status)),
            (&self.document_id_input, meta.map(|m| &m.layout.document_id)),
            (&self.margin_input, Some(&margin)),
        ] {
            input.update(cx, |field, cx| {
                field.set_value_at_top(text.map_or("", String::as_str), cx)
            });
        }
    }

    pub(super) fn remove_queue_item(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.batch.is_some() || idx >= self.queue.len() {
            return;
        }
        let removed = self.queue.remove(idx);
        self.logs.retain(|evt| evt.file_path != removed.path);
        if self.queue.is_empty() {
            self.choosing_template = false;
            if !self.busy() {
                self.status_message = tr("就绪").into();
            }
        }
        let switched = idx == self.selected;
        self.selected = selection_after_removal(self.selected, idx, self.queue.len());
        if switched {
            if !self.queue.is_empty() {
                self.queue_scroll.scroll_to_item(self.selected);
            }
            self.sync_inputs_from_selected(cx);
        }
        cx.notify();
    }

    pub(super) fn select_template(&mut self, id: String, cx: &mut Context<Self>) {
        if self.choosing_template {
            self.tab_scroll[ActiveTab::Metadata as usize].set_offset(gpui::Point::default());
        }
        self.choosing_template = false;
        self.selected_template_id = id.clone();
        self.update_md_prefs(cx, |p| p.default_template_id = id.clone());
        if let Some(tpl) = self.templates.iter().find(|t| t.id == id) {
            for item in &mut self.queue {
                item.layout_overrides
                    .apply_defaults(&mut item.metadata, &tpl.defaults);
            }
        }
        cx.notify();
    }

    pub(super) fn pick_markdown_files(&mut self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("添加 Markdown 文件").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = prompt.await {
                let _ = this.update(cx, |w, cx| w.add_files(paths, cx));
            }
        })
        .detach();
    }

    fn check_margins(&mut self, scope: Scope, cx: &mut Context<Self>) -> bool {
        let Some(idx) = scope.invalid_margin(&self.queue) else {
            return true;
        };
        self.active_tab = ActiveTab::Metadata;
        self.choosing_template = false;
        self.show_advanced_options = true;
        self.reveal_margin = true;
        if idx != self.selected {
            self.select_queue_item(idx, cx);
        }
        self.margin_input
            .update(cx, |field, cx| field.select_all(cx));
        cx.notify();
        false
    }

    pub(super) fn write_back_frontmatter(&mut self, cx: &mut Context<Self>) {
        if !self.check_margins(Scope::One(self.selected), cx) {
            return;
        }
        let Some(item) = self.queue.get_mut(self.selected) else {
            return;
        };
        if item.write_pending.is_some() {
            return;
        }
        let ticket = Arc::new(());
        item.write_pending = Some(ticket.clone());
        let expected = item.source_header;
        let path = item.path.clone();
        let metadata = item.metadata.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let source = path.clone();
            let res = cx
                .background_executor()
                .spawn(async move { write_frontmatter(&source, expected, &metadata) })
                .await;
            let _ = this.update(cx, |win, cx| {
                // A removed and re-added file has a new inspection and must
                // never inherit the completion of the previous queue entry.
                let Some(item) = win.queue.iter_mut().find(|q| {
                    q.write_pending
                        .as_ref()
                        .is_some_and(|t| Arc::ptr_eq(t, &ticket))
                }) else {
                    return;
                };
                item.write_pending = None;
                match res {
                    Ok(revision) => {
                        item.source_header = revision;
                        item.layout_overrides = LayoutOverrides::ALL;
                        win.status_message = crate::tr_format!(
                            "已将元数据写回 {}",
                            "Saved metadata to {}",
                            path.display()
                        );
                    }
                    Err(e) => {
                        win.status_message = crate::tr_format!(
                            "写回失败（{}）　{e}",
                            "Could not update {}. {e}",
                            item.file_name
                        )
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn busy(&self) -> bool {
        self.batch.is_some() || self.downloading_typst
    }

    fn start_conversion(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.busy() || self.inspecting_count != 0 {
            return;
        }
        if self.queue.is_empty() {
            self.status_message = tr("请先添加至少一个 Markdown 文件。").into();
            cx.notify();
            return;
        }
        if !self.check_margins(scope, cx) {
            return;
        }
        let md_prefs = self.md_prefs(cx);
        let outputs = match OutputPlan::new(&self.queue, scope, &md_prefs) {
            Ok(plan) => plan,
            Err(error) => {
                self.active_tab = ActiveTab::Metadata;
                self.status_message = error;
                cx.notify();
                return;
            }
        };
        let indices = outputs.indices();
        if indices.is_empty() {
            return;
        }

        let tpl_id = self.selected_template_id.clone();
        let open_after = md_prefs.open_after_convert;

        let targets: Vec<_> = indices
            .iter()
            .map(|&i| {
                let q = &self.queue[i];
                (i, q.path.clone(), q.metadata.clone())
            })
            .collect();
        self.batch = Some(Batch::new(indices));
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        self.status_message = tr("转换中").into();
        cx.notify();

        enum Msg {
            PreflightFailed(String),
            FileStart(usize),
            Event(StageEvent),
            CheckTarget {
                path: PathBuf,
                identity: PathBuf,
                reply: std::sync::mpsc::SyncSender<Result<(), String>>,
            },
            FileDone(usize, ConversionResult),
            SetupFailed(StageEvent),
        }

        let (tx, rx) = async_channel::unbounded::<Msg>();
        let error_target = targets
            .first()
            .map(|(_, p, _)| p.clone())
            .unwrap_or_default();
        cx.background_executor()
            .spawn(async move {
                if let Err(error) = outputs.check(&cancel) {
                    let _ = tx.send_blocking(Msg::PreflightFailed(error));
                    return;
                }
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if resolve_typst_binary(&md_prefs.typst_path).0.is_none() {
                    let _ = tx.send_blocking(Msg::PreflightFailed(
                        tr(if cfg!(windows) {
                            "未找到 Typst（typst.exe），请先点击「自动下载 Typst」或手动指定路径。"
                        } else {
                            "未找到 Typst（typst），请先点击「自动下载 Typst」或手动指定路径。"
                        }).into()
                    ));
                    return;
                }
                let mgr = match TemplateManager::load_default() {
                    Ok(m) => m,
                    Err(e) => {
                        let _ = tx.send_blocking(Msg::SetupFailed(StageEvent {
                            file_path: error_target,
                            stage: StageKind::Error,
                            message: crate::tr_format!(
                                "加载模板管理器失败: {}",
                                "Failed to load templates: {}",
                                e
                            ),
                            level: EventLevel::Error,
                        }));
                        return;
                    }
                };
                let mut mermaid_session = MermaidSession::new(md_prefs.browser_path.clone());
                for (i, path, meta) in targets {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = tx.send_blocking(Msg::FileStart(i));
                    let opts = ConversionOptions {
                        template_id: tpl_id.clone(),
                        metadata: meta,
                        output_mode: md_prefs.output_mode,
                        custom_output_dir: md_prefs.custom_output_dir.clone(),
                        keep_typst: md_prefs.keep_typst,
                        mermaid_scale: md_prefs.mermaid_scale,
                        typst_path: md_prefs.typst_path.clone(),
                        browser_path: md_prefs.browser_path.clone(),
                    };
                    let res = run_conversion_pipeline_with_mermaid(
                        &path,
                        &opts,
                        &mgr,
                        Some(&mut mermaid_session),
                        &cancel,
                        &|target| {
                            // Resolve filesystem aliases off the UI thread. Check live edits
                            // right before replacing the PDF, even with auto-open disabled.
                            let path = std::path::absolute(target).map_err(|e| e.to_string())?;
                            let identity = path.canonicalize().unwrap_or_else(|_| path.clone());
                            let (reply, answer) = std::sync::mpsc::sync_channel(1);
                            tx.send_blocking(Msg::CheckTarget { path, identity, reply })
                                .map_err(|_| tr("阅读窗口已经关闭").to_owned())?;
                            answer.recv_timeout(std::time::Duration::from_secs(10)).map_err(|_| {
                                crate::tr_format!(
                                    "无法确认目标 PDF 的编辑状态，已停止写入。",
                                    "Could not verify the editing state of the target PDF. No PDF was replaced."
                                )
                            })?
                        },
                        &|evt| {
                            let _ = tx.send_blocking(Msg::Event(evt));
                        },
                    );
                    let _ = tx.send_blocking(Msg::FileDone(i, res));
                }
            })
            .detach();

        cx.spawn(async move |this, cx| {
            let mut setup_failed = false;
            while let Ok(msg) = rx.recv().await {
                let _ = this.update(cx, |win, cx| {
                    let Some(batch) = &mut win.batch else { return };
                    match msg {
                        Msg::PreflightFailed(error) => {
                            setup_failed = true;
                            win.active_tab = ActiveTab::Metadata;
                            win.status_message = error;
                        }
                        Msg::FileStart(i) => {
                            if batch.completed() == 0 {
                                win.logs.clear();
                            }
                            batch.running = Some(i);
                        }
                        Msg::CheckTarget {
                            path,
                            identity,
                            reply,
                        } => {
                            let result = win
                                .reader
                                .read(cx)
                                .workspace
                                .upgrade()
                                .ok_or_else(|| tr("阅读窗口已经关闭").to_owned())
                                .and_then(|workspace| {
                                    workspace
                                        .read(cx)
                                        .check_markdown_output(&path, &identity, cx)
                                });
                            let _ = reply.send(result);
                        }
                        Msg::SetupFailed(evt) => {
                            setup_failed = true;
                            win.status_message = evt.message.clone();
                            win.logs.clear();
                            win.logs.push(evt);
                            win.active_tab = ActiveTab::Logs;
                        }
                        Msg::Event(evt) => {
                            if !win.cancel_flag.load(Ordering::Relaxed) {
                                win.status_message = evt.message.clone();
                            }
                            win.logs.push(evt);
                        }
                        Msg::FileDone(i, res) => {
                            batch.record(i, &res);
                            if open_after && let Some(pdf) = res.pdf_path.clone() {
                                win.reader.update(cx, |r, cx| r.open_or_reload_pdf(pdf, cx));
                            }
                            win.queue[i].record_result(res);
                        }
                    }
                    cx.notify();
                });
            }
            let _ = this.update(cx, |win, cx| {
                if let Some(batch) = win.batch.take()
                    && !setup_failed
                {
                    let cancelled = win.cancel_flag.load(Ordering::Relaxed);
                    if batch.targets.len() > 1 || cancelled || batch.completed() == 0 {
                        win.status_message = batch.summary(cancelled);
                    }
                    if let Some(i) = batch.first_failure {
                        win.select_queue_item(i, cx);
                        win.active_tab = ActiveTab::Logs;
                    }
                }
                win.refresh_typst_status(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn start_download_typst(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.downloading_typst = true;
        self.download_progress = Some((0, None));
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        self.status_message = tr("正在下载 Typst…").into();
        cx.notify();

        enum DlMsg {
            Progress(u64, Option<u64>),
            Done(Result<PathBuf, String>),
        }

        let (tx, rx) = async_channel::unbounded::<DlMsg>();
        cx.background_executor()
            .spawn(async move {
                let started = std::time::Instant::now();
                let last_emit_ms = std::sync::atomic::AtomicU64::new(0);
                let res = download_typst(&cancel, &|got, total| {
                    let elapsed = started.elapsed().as_millis() as u64;
                    let prev = last_emit_ms.load(Ordering::Relaxed);
                    let complete = total.is_some_and(|t| got >= t);
                    if complete || got == 0 || elapsed.saturating_sub(prev) >= 75 {
                        last_emit_ms.store(elapsed, Ordering::Relaxed);
                        let _ = tx.try_send(DlMsg::Progress(got, total));
                    }
                });
                let _ = tx.send_blocking(DlMsg::Done(res));
            })
            .detach();

        cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                let _ = this.update(cx, |win, cx| {
                    match msg {
                        DlMsg::Progress(got, total) => {
                            win.download_progress = Some((got, total));
                        }
                        DlMsg::Done(res) => {
                            win.downloading_typst = false;
                            win.download_progress = None;
                            match res {
                                Ok(_) => {
                                    win.status_message = tr("Typst 下载并校验完成。").into();
                                    win.refresh_typst_status(cx);
                                }
                                Err(e) => {
                                    win.status_message = e;
                                }
                            }
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn cancel_active(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            self.cancel_flag.store(true, Ordering::Relaxed);
            self.status_message = tr("正在取消…").into();
            cx.notify();
        }
    }

    pub(crate) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        window.remove_window();
        let owner = self.owner;
        App::defer(cx, move |cx| {
            let _ = owner.update(cx, |_, w, _| w.activate_window());
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let m = k.modifiers;
        let primary = crate::shortcuts::is_primary_modifier(&m);
        if m.alt
            || crate::shortcuts::has_foreign_platform_modifier(&m)
            || self.title_input.read(cx).is_composing()
            || self.subtitle_input.read(cx).is_composing()
            || self.author_input.read(cx).is_composing()
            || self.date_input.read(cx).is_composing()
            || self.organization_input.read(cx).is_composing()
            || self.version_input.read(cx).is_composing()
            || self.status_input.read(cx).is_composing()
            || self.document_id_input.read(cx).is_composing()
            || self.margin_input.read(cx).is_composing()
        {
            return;
        }
        match (primary, m.shift, k.key.as_str()) {
            (true, false, "o") => {
                if !event.is_held {
                    self.pick_markdown_files(cx);
                }
            }
            (true, all, "enter") => {
                if !event.is_held {
                    self.start_conversion(
                        if all {
                            Scope::All
                        } else {
                            Scope::One(self.selected)
                        },
                        cx,
                    );
                }
            }
            (false, false, "escape") if self.busy() => {
                if !event.is_held {
                    self.cancel_active(cx);
                }
            }
            (false, false, "escape")
                if self.choosing_template
                    && self.active_tab == ActiveTab::Metadata
                    && !self.queue.is_empty() =>
            {
                self.choosing_template = false;
                self.tab_scroll[ActiveTab::Metadata as usize].set_offset(gpui::Point::default());
                window.focus(&self.focus);
                cx.notify();
            }
            (false, false, "escape") | (true, false, "w") => {
                if !event.is_held {
                    self.close_window(window, cx);
                }
            }
            (false, false, "pageup" | "pagedown" | "home" | "end") => {
                ScrollBar::scroll_key(&self.tab_scroll[self.active_tab as usize], k.key.as_str());
                window.refresh();
            }
            (false, false, "tab") => window.focus_next(),
            (false, true, "tab") => window.focus_prev(),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Drop for MarkdownWindow {
    fn drop(&mut self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }
}

impl Render for MarkdownWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current_lang = language();
        if self.title_language != current_lang {
            self.title_language = current_lang;
            window.set_window_title(tr("Markdown 转 Typst / PDF"));
            if self.status_message == "就绪" || self.status_message == "Ready" {
                self.status_message = tr("就绪").into();
            }
        }
        let prefs = self.reader.read(cx).prefs.clone();
        crate::typography::apply_size(window, prefs.ui_font_size);
        let c = ThemeColors::from_window(&prefs, window);
        let titlebar = self.reader.update(cx, |r, cx| {
            r.tool_titlebar(tr("Markdown 转 Typst / PDF"), window, cx)
        });
        let windowed_border = self.corner_subscription.is_some() && !window.is_maximized();

        if std::mem::take(&mut self.reveal_margin) {
            // The advanced section may have just been expanded. Use the anchor
            // from this frame's layout, not the previous file's scroll offset.
            self.margin_anchor.scroll_to(window, cx);
            let focus = self.margin_input.focus_handle(cx);
            window.on_next_frame(move |window, _| {
                window.focus(&focus);
                window.refresh();
            });
        }
        let queue_panel = self.render_queue_panel(c, cx);
        let tab_bar = self.render_tabs_bar(c, cx);
        let current_file = self
            .queue
            .get(self.selected)
            .filter(|_| self.active_tab != ActiveTab::Templates)
            .map(|item| {
                div()
                    .id("md-current-file")
                    .flex_none()
                    .px(px(if c.compact { 14. } else { 20. }))
                    .py(px(7.))
                    .border_b_1()
                    .border_color(rgb(c.line))
                    .text_size(gpui::rems(12. / 16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .tooltip(self.path_tip(&item.path))
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(c.muted))
                            .font_weight(FontWeight::NORMAL)
                            .child(tr("当前文件")),
                    )
                    .child(
                        file_labels::title(item.file_name.clone(), 12.)
                            .min_w_0()
                            .flex_1(),
                    )
            });
        let right_body = match self.active_tab {
            ActiveTab::Metadata => metadata::render(self, &prefs.markdown, c, window, cx),
            ActiveTab::Templates => templates::render(self, c, cx),
            ActiveTab::Logs => logs::render(self, c, cx),
        };
        let footer = self.render_footer(c, cx);

        div()
            .id("markdown-window")
            .on_key_down(cx.listener(Self::key))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| {
                this.add_files(files.paths().to_vec(), cx);
            }))
            .font_family(prefs.ui_font)
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(windowed_border, |d| {
                d.rounded(px(RADIUS))
                    .border_1()
                    .border_color(rgb(c.line))
                    .bg(rgb(c.line))
            })
            .child(titlebar)
            .child(
                div()
                    .id("markdown-content")
                    .tab_group()
                    .track_focus(&self.focus)
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .bg(rgb(c.paper))
                    .text_color(rgb(c.ink))
                    .child(queue_panel)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(tab_bar)
                            .children(current_file)
                            .child(ScrollBar::panel(
                                "md-body-bar",
                                &self.tab_scroll[self.active_tab as usize],
                                rgb(c.muted),
                                div()
                                    .id(("md-right-scroll", self.active_tab as usize))
                                    .px(px(if c.compact { 12. } else { 20. }))
                                    .when(self.active_tab == ActiveTab::Templates, |d| {
                                        d.pt(px(14.))
                                    })
                                    .pb(px(14.))
                                    .child(right_body),
                            )),
                    ),
            )
            .child(footer)
    }
}

impl MarkdownWindow {
    fn path_tip(&self, path: &Path) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + use<> {
        self.text_tip(path.display().to_string())
    }

    fn text_tip(&self, text: String) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + use<> {
        let reader = self.reader.clone();
        move |window, cx| {
            let colors = reader.read(cx).colors(window);
            cx.new(|_| super::tabs::HeaderTip(text.clone(), colors))
                .into()
        }
    }

    fn render_queue_panel(&self, c: ThemeColors, cx: &Context<Self>) -> Div {
        let mut list = div()
            .id("md-queue-list")
            .flex()
            .flex_col()
            .gap(px(4.))
            .pl(px(8.))
            .pr(px(12.))
            .py(px(8.));

        if self.queue.is_empty() {
            list = list.child(
                div()
                    .id("md-queue-drop")
                    .tab_index(0)
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_center()
                    .gap(px(7.))
                    .py(px(22.))
                    .px(px(8.))
                    .rounded(px(9.))
                    .bg(rgb(c.paper))
                    .border_1()
                    .border_color(rgb(c.line))
                    .hover(move |s| s.bg(rgb(c.selected)).border_color(rgb(c.accent)))
                    .focus(move |s| s.border_color(rgb(c.accent)))
                    .drag_over::<ExternalPaths>(move |s, _, _, _| {
                        s.bg(rgb(c.selected)).border_color(rgb(c.accent))
                    })
                    .on_click(cx.listener(|w, _, _, cx| w.pick_markdown_files(cx)))
                    .text_center()
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(rgb(c.muted))
                    .child(crate::icons::icon_colored(
                        "\u{e710}",
                        23.,
                        rgb(c.accent).into(),
                    ))
                    .child(
                        div()
                            .text_color(rgb(c.ink))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("添加 Markdown 文件")),
                    )
                    .child(tr("也可拖入 .md 文件"))
                    .child(
                        div()
                            .text_size(gpui::rems(11. / 16.))
                            .child(conversion_shortcut("O")),
                    ),
            );
        } else {
            // Only spend a row on folder names where the filename alone
            // cannot distinguish two inputs.
            let mut seen = std::collections::HashSet::new();
            let duplicates: std::collections::HashSet<_> = self
                .queue
                .iter()
                .map(|q| q.file_name.as_str())
                .filter(|name| !seen.insert(*name))
                .collect();
            for (i, item) in self.queue.iter().enumerate() {
                let selected = i == self.selected;
                let (badge, badge_color) =
                    if self.batch.as_ref().is_some_and(|b| b.running == Some(i)) {
                        (tr("转换中"), c.accent)
                    } else if self.batch.as_ref().is_some_and(|b| b.pending(i)) {
                        (tr("等待转换"), c.muted)
                    } else if item.invalid_margin.is_some() {
                        (tr("页边距有误"), level_color(EventLevel::Error, c))
                    } else if let Some(res) = &item.last_result {
                        match res.outcome {
                            ConversionOutcome::Done if !res.diagnostics.is_empty() => {
                                (tr("有警告"), level_color(EventLevel::Warn, c))
                            }
                            ConversionOutcome::Done => {
                                (tr("已完成"), level_color(EventLevel::Success, c))
                            }
                            ConversionOutcome::Cancelled => (tr("已取消"), c.muted),
                            ConversionOutcome::Failed(_) => {
                                (tr("失败"), level_color(EventLevel::Error, c))
                            }
                        }
                    } else {
                        (tr("等待转换"), c.muted)
                    };
                let detail = match (item.mermaid_count, item.image_count) {
                    (0, 0) => String::new(),
                    (n, 0) => format!("{n} Mermaid"),
                    (0, n) => crate::tr_format!("{n} 张图片", "Images: {n}"),
                    (m, n) => crate::tr_format!("{m} 图表 · {n} 图片", "{m} Mermaid · {n} img"),
                };
                list = list.child(
                    div()
                        .id(("md-queue-item", i))
                        .tab_index(0)
                        .cursor_pointer()
                        .flex_none()
                        .tooltip(self.path_tip(&item.path))
                        .rounded(px(7.))
                        .pl(px(9.))
                        .pr(px(6.))
                        .py(px(9.))
                        .line_height(gpui::relative(1.36))
                        .border_1()
                        .border_color(rgb(if selected { c.line } else { c.panel }))
                        .bg(rgb(if selected { c.selected } else { c.panel }))
                        .when(selected, |d| d.text_color(rgb(c.accent)))
                        .when(!selected, |d| d.hover(move |s| s.bg(rgb(c.paper))))
                        .active(move |s| s.bg(rgb(c.selected)).border_color(rgb(c.accent)))
                        .focus(move |s| s.border_color(rgb(c.accent)))
                        .on_click(cx.listener(move |w, _, _, cx| w.select_queue_item(i, cx)))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(file_labels::title(item.file_name.clone(), 12.).font_weight(
                                    if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    },
                                ))
                                .when(duplicates.contains(item.file_name.as_str()), |d| {
                                    d.children(file_labels::directory_line(
                                        &item.path,
                                        rgb(c.muted).into(),
                                    ))
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .when(c.compact, |d| d.flex_col().items_start().gap(px(2.)))
                                        .text_size(crate::typography::CAPTION)
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_color(rgb(badge_color))
                                                .child(badge),
                                        )
                                        .when(!detail.is_empty(), |d| {
                                            d.child(
                                                file_labels::title(detail, 11.)
                                                    .when(c.compact, |line| line.w_full())
                                                    .when(!c.compact, |line| line.flex_1())
                                                    .min_w_0()
                                                    .text_color(rgb(c.muted)),
                                            )
                                        }),
                                ),
                        )
                        // Reserve the remove button's space while the queue is locked.
                        .when(self.batch.is_some(), |d| {
                            d.child(div().size(px(23.)).flex_none())
                        })
                        .when(self.batch.is_none(), |d| {
                            d.child(
                                div()
                                    .id(("md-queue-rm", i))
                                    .tooltip(self.text_tip(tr("从队列中移除").into()))
                                    .tab_index(0)
                                    .size(px(23.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(5.))
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .text_color(rgb(c.muted))
                                    .hover(move |s| s.bg(rgb(c.paper)).text_color(rgb(c.ink)))
                                    .focus(move |s| s.border_color(rgb(c.accent)))
                                    .on_click(cx.listener(move |w, _, _, cx| {
                                        cx.stop_propagation();
                                        w.remove_queue_item(i, cx);
                                    }))
                                    .child(crate::icons::icon("\u{e711}", 10.)),
                            )
                        }),
                );
            }
        }

        let failed = self.queue.iter().filter(|q| q.failed()).count();
        div()
            .w(px(if c.compact { 200. } else { 236. }))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(c.panel))
            .border_r_1()
            .border_color(rgb(c.line))
            .child(
                div()
                    .min_h(px(46.))
                    .flex_none()
                    .py(px(7.))
                    .px(px(10.))
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(c.line))
                    .child(
                        div()
                            .text_size(gpui::rems(12. / 16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(tr("文件队列"))
                            .child(
                                div()
                                    .rounded(px(5.))
                                    .px(px(6.))
                                    .line_height(gpui::relative(1.45))
                                    .bg(rgb(c.selected))
                                    .text_color(rgb(c.accent))
                                    .text_size(crate::typography::CAPTION)
                                    .child(self.queue.len().to_string()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(5.))
                            .when(!self.queue.is_empty(), |d| {
                                d.child(
                                    ui_button("md-add-files", tr("添加…"), false, c)
                                        .tooltip(self.text_tip(conversion_shortcut("O")))
                                        .on_click(
                                            cx.listener(|w, _, _, cx| w.pick_markdown_files(cx)),
                                        ),
                                )
                            })
                            .when(!self.queue.is_empty(), |d| {
                                d.child(
                                    action_button(
                                        "md-clear-files",
                                        tr("清空"),
                                        false,
                                        self.batch.is_none(),
                                        c,
                                    )
                                    .on_click(cx.listener(
                                        |w, _, _, cx| {
                                            if w.batch.is_some() {
                                                return;
                                            }
                                            w.queue.clear();
                                            w.choosing_template = false;
                                            w.logs.clear();
                                            w.selected = 0;
                                            if !w.busy() {
                                                w.status_message = tr("就绪").into();
                                            }
                                            w.sync_inputs_from_selected(cx);
                                            cx.notify();
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            .child(ScrollBar::panel(
                "md-queue-bar",
                &self.queue_scroll,
                rgb(c.muted),
                list,
            ))
            .when(
                failed > 0 && !self.busy() && self.inspecting_count == 0,
                |d| {
                    d.child(
                        div()
                            .p(px(8.))
                            .flex_none()
                            .border_t_1()
                            .border_color(rgb(c.line))
                            .child(
                                ui_button(
                                    "md-retry-failed",
                                    crate::tr_format!(
                                        "重试失败项 ({failed})",
                                        "Retry failed ({failed})"
                                    ),
                                    false,
                                    c,
                                )
                                .on_click(
                                    cx.listener(|w, _, _, cx| {
                                        w.start_conversion(Scope::Failed, cx)
                                    }),
                                ),
                            ),
                    )
                },
            )
    }

    fn render_tabs_bar(&self, c: ThemeColors, cx: &Context<Self>) -> Div {
        let tabs = if c.compact {
            [
                (ActiveTab::Metadata, tr("排版")),
                (ActiveTab::Templates, tr("模板")),
                (ActiveTab::Logs, tr("日志")),
            ]
        } else {
            [
                (ActiveTab::Metadata, tr("排版与元数据")),
                (ActiveTab::Templates, tr("模板管理")),
                (ActiveTab::Logs, tr("日志与诊断")),
            ]
        };
        let mut bar = div()
            .min_h(px(46.))
            .py(px(6.))
            .flex_none()
            .px(px(if c.compact { 12. } else { 16. }))
            .flex()
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(rgb(c.line))
            .bg(rgb(c.paper));
        for (tab, label) in tabs {
            let active = self.active_tab == tab;
            let glyph = match tab {
                ActiveTab::Metadata => "\u{e70b}",
                ActiveTab::Templates => "\u{e8a5}",
                ActiveTab::Logs => "\u{e8fd}",
            };
            bar = bar.child(
                div()
                    .id(label)
                    .tab_index(0)
                    .cursor_pointer()
                    .min_h(px(31.))
                    .line_height(gpui::relative(1.5))
                    .gap(px(6.))
                    .px(px(11.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus(move |s| s.border_color(rgb(c.accent)))
                    .flex()
                    .items_center()
                    .text_size(gpui::rems(12. / 16.))
                    .when(active, |d| {
                        d.bg(rgb(c.selected))
                            .text_color(rgb(c.accent))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| {
                        d.text_color(rgb(c.muted))
                            .hover(move |s| s.bg(rgb(c.panel)).text_color(rgb(c.ink)))
                    })
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.active_tab = tab;
                        cx.notify();
                    }))
                    .when(!c.compact, |d| d.child(crate::icons::icon(glyph, 12.)))
                    .child(label),
            );
        }
        bar
    }

    fn render_footer(&self, c: ThemeColors, cx: &Context<Self>) -> Div {
        let busy = self.busy();
        let can_convert = !busy && self.inspecting_count == 0 && !self.queue.is_empty();
        // Keep the full path and timing in the tooltip and log, but use the
        // output name for a short, unambiguous confirmation in the footer.
        let output = self
            .logs
            .last()
            .filter(|e| e.stage == StageKind::Done && e.message == self.status_message)
            .and_then(|e| self.queue.iter().find(|q| q.path == e.file_path))
            .and_then(|q| q.last_result.as_ref())
            .and_then(|r| r.pdf_path.as_deref())
            .and_then(Path::file_name);
        div()
            .min_h(px(50.))
            .py(px(8.))
            .px(px(14.))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .bg(rgb(c.panel))
            .border_t_1()
            .border_color(rgb(c.line))
            .when_some(self.batch.as_ref(), |d, b| {
                let total = b.targets.len();
                let current = (b.completed() + usize::from(b.running.is_some())).min(total);
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .flex_none()
                        .text_size(gpui::rems(12. / 16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(c.ink))
                        .child(format!("{current} / {total}"))
                        .child(
                            div()
                                .w(px(if c.compact { 64. } else { 104. }))
                                .h(px(5.))
                                .rounded_full()
                                .bg(rgb(c.line))
                                .child(
                                    div()
                                        .w(gpui::relative(b.completed() as f32 / total as f32))
                                        .h_full()
                                        .rounded_full()
                                        .bg(rgb(c.accent)),
                                ),
                        ),
                )
            })
            .child(
                div()
                    .id("md-status")
                    .flex_1()
                    .min_w_0()
                    .text_color(rgb(c.muted))
                    .tooltip(self.text_tip(self.status_message.clone()))
                    .child(if let Some(name) = output {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .text_color(rgb(level_color(EventLevel::Success, c)))
                            .child(crate::icons::icon("\u{e73e}", 12.))
                            .child(
                                file_labels::title(
                                    format!("{} · {}", tr("已完成"), name.to_string_lossy()),
                                    12.,
                                )
                                .min_w_0()
                                .flex_1(),
                            )
                    } else {
                        div()
                            .text_size(crate::typography::LABEL)
                            .truncate()
                            .child(self.status_message.clone())
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_none()
                    .when(busy, |d| {
                        d.child(
                            ui_button("md-cancel-btn", tr("取消"), false, c)
                                .tooltip(self.text_tip("Esc".into()))
                                .on_click(cx.listener(|w, _, _, cx| w.cancel_active(cx))),
                        )
                    })
                    .when(!busy, |d| {
                        d.child(
                            action_button(
                                "md-convert-one",
                                tr("转换当前"),
                                self.queue.len() <= 1,
                                can_convert,
                                c,
                            )
                            .tooltip(self.text_tip(conversion_shortcut("Enter")))
                            .when(can_convert, |d| {
                                d.on_click(cx.listener(|w, _, _, cx| {
                                    w.start_conversion(Scope::One(w.selected), cx)
                                }))
                            }),
                        )
                        .when(self.queue.len() > 1, |d| {
                            d.child(
                                action_button(
                                    "md-convert-all",
                                    tr("全部转换"),
                                    true,
                                    can_convert,
                                    c,
                                )
                                .tooltip(self.text_tip(conversion_shortcut("Shift+Enter")))
                                .when(can_convert, |d| {
                                    d.on_click(
                                        cx.listener(|w, _, _, cx| {
                                            w.start_conversion(Scope::All, cx)
                                        }),
                                    )
                                }),
                            )
                        })
                    }),
            )
    }
}

pub(super) fn ui_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    c: ThemeColors,
) -> Stateful<Div> {
    action_button(id, label, primary, true, c)
}

fn action_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
    c: ThemeColors,
) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(px(30.))
        .max_w(gpui::relative(1.))
        .py(px(4.))
        .px(px(10.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(if primary { c.accent } else { c.line }))
        .bg(rgb(if primary { c.accent } else { c.paper }))
        .text_color(rgb(if primary { c.on_accent } else { c.ink }))
        .when(primary, |d| d.font_weight(FontWeight::SEMIBOLD))
        .text_size(crate::typography::LABEL)
        .line_height(gpui::relative(1.35))
        .flex()
        .items_center()
        .justify_center()
        .when(!enabled, |d| d.opacity(0.5))
        .when(enabled, |d| {
            d.tab_index(0)
                .cursor_pointer()
                .hover(move |s| {
                    if primary {
                        s.border_color(gpui::Hsla::from(rgb(c.on_accent)).opacity(0.7))
                    } else {
                        s.bg(rgb(c.selected)).border_color(rgb(c.line))
                    }
                })
                .active(move |s| s.border_color(rgb(if primary { c.on_accent } else { c.accent })))
                .focus(move |s| {
                    s.border_color(rgb(if primary { c.on_accent } else { c.accent }))
                        .underline()
                })
        })
        .child(label.into())
}

fn option_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    c: ThemeColors,
) -> Stateful<Div> {
    ui_button(id, label, false, c)
        .px(px(8.))
        .when(selected, |d| {
            d.bg(rgb(c.selected))
                .border_color(rgb(c.accent))
                .text_color(rgb(c.accent))
                .font_weight(FontWeight::SEMIBOLD)
        })
}

pub(super) fn section_hdr(title: &'static str, c: ThemeColors) -> Div {
    div()
        .pt(px(14.))
        .pb(px(4.))
        .text_size(crate::typography::HEADING)
        .line_height(gpui::relative(1.35))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(c.ink))
        .child(tr(title))
}

pub(super) fn toggle_pill(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    checked: bool,
    c: ThemeColors,
) -> Stateful<Div> {
    let track = super::switch_track(checked, c.accent, c.on_accent, c.panel, c.muted);
    div()
        .id(id)
        .tab_index(0)
        .cursor_pointer()
        .min_h(px(31.))
        .py(px(4.))
        .px(px(9.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(c.line))
        .bg(rgb(c.paper))
        .line_height(gpui::relative(1.4))
        .hover(move |s| s.bg(rgb(c.panel)))
        .focus(move |s| s.border_color(rgb(c.accent)).bg(rgb(c.selected)))
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(gpui::rems(12. / 16.))
        .child(track)
        .child(tr(label))
}

pub(super) fn open_with_system_path(path: &Path, cx: &mut App) {
    cx.open_with_system(path);
}

pub(super) fn level_color(level: EventLevel, c: ThemeColors) -> u32 {
    // User-defined palettes can have any background. Prefer their
    // contrast-corrected foreground colors over fixed semantic colors.
    match (level, c.dark) {
        (EventLevel::Info, _) => c.muted,
        _ if c.custom => c.ink,
        (EventLevel::Warn, true) => 0xffcf88,
        (EventLevel::Warn, false) => 0x854309,
        (EventLevel::Error, true) => 0xffa6a2,
        (EventLevel::Error, false) => 0xac2229,
        (EventLevel::Success, true) => 0x92dfa9,
        (EventLevel::Success, false) => 0x226435,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ConversionOutcome, ConversionResult, MarkdownPreferences, OutputPlan, QueuedFile, Scope,
        selection_after_removal,
    };
    use crate::preferences::MarkdownOutputMode;
    use std::sync::atomic::AtomicBool;

    fn check_output_paths(
        queue: &[QueuedFile],
        scope: Scope,
        prefs: &MarkdownPreferences,
    ) -> Result<Vec<usize>, String> {
        let outputs = OutputPlan::new(queue, scope, prefs)?;
        let indices = outputs.indices();
        outputs.check(&AtomicBool::new(false))?;
        Ok(indices)
    }

    fn queued(path: &str) -> QueuedFile {
        QueuedFile {
            path: path.into(),
            file_name: path.into(),
            metadata: Default::default(),
            layout_overrides: Default::default(),
            invalid_margin: None,
            source_header: None,
            write_pending: None,
            mermaid_count: 0,
            image_count: 0,
            last_result: None,
            outputs: Vec::new(),
        }
    }

    #[test]
    fn invalid_margin_stays_with_its_row_and_only_blocks_affected_exports() {
        let mut queue = [queued("a.md"), queued("b.md")];
        queue[1].edit_margin("1cm 2cm".into());
        assert_eq!(queue[1].margin_text(), "1cm 2cm");
        queue[1].edit_margin("2cm 3".into());
        assert_eq!(queue[1].margin_text(), "2cm 3");
        assert!(queue[1].metadata.margin.is_none());
        assert_eq!(Scope::All.invalid_margin(&queue), Some(1));
        assert_eq!(Scope::One(0).invalid_margin(&queue), None);
        assert_eq!(Scope::One(1).invalid_margin(&queue), Some(1));
        assert_eq!(Scope::Failed.invalid_margin(&queue), None);
        queue[1].edit_margin("2cm 3mm".into());
        assert_eq!(Scope::All.invalid_margin(&queue), None);
        queue[1].edit_margin("bad".into());
        queue[1].edit_margin("  ".into());
        assert_eq!(Scope::All.invalid_margin(&queue), None);
        assert!(queue[1].margin_text().is_empty());
    }

    #[test]
    fn batch_preflight_uses_the_actual_output_folder_and_full_stem() {
        let queue = [queued("a/spec.v1.md"), queued("b/spec.v1.markdown")];
        let mut prefs = MarkdownPreferences::default();
        assert!(check_output_paths(&queue, Scope::All, &prefs).is_ok());
        let same_dir = [queued("a/spec.v1.md"), queued("a/spec.v1.markdown")];
        assert!(check_output_paths(&same_dir, Scope::All, &prefs).is_err());
        prefs.output_mode = MarkdownOutputMode::CustomDir;
        assert!(check_output_paths(&queue, Scope::One(0), &prefs).is_err());
        prefs.custom_output_dir = "shared".into();
        let conflict = check_output_paths(&queue, Scope::All, &prefs).unwrap_err();
        assert!(conflict.contains("a/spec.v1.md"));
        assert!(conflict.contains("b/spec.v1.markdown"));
        assert!(conflict.contains("spec.v1.pdf"));
        let versions = [queued("a/spec.v1.md"), queued("b/spec.v2.md")];
        assert!(check_output_paths(&versions, Scope::All, &prefs).is_ok());
        #[cfg(any(windows, target_os = "macos"))]
        assert!(
            check_output_paths(
                &[queued("a/Spec.md"), queued("b/spec.md")],
                Scope::All,
                &prefs
            )
            .is_err()
        );
    }

    #[test]
    fn missing_folders_with_parent_segments_do_not_hide_duplicate_outputs() {
        let tmp = tempfile::tempdir().unwrap();
        let one = tmp.path().join("missing/../out/spec.md");
        let two = tmp.path().join("out/spec.markdown");
        let files = [queued(one.to_str().unwrap()), queued(two.to_str().unwrap())];
        assert!(check_output_paths(&files, Scope::All, &Default::default()).is_err());
        assert!(!tmp.path().join("out").exists());
    }

    #[test]
    fn aliases_cannot_claim_the_same_new_pdf_or_another_rows_previous_output() {
        use std::fs;
        let temp = tempfile::tempdir().unwrap();
        let real = temp.path().join("reports");
        let alias = temp.path().join("alias");
        fs::create_dir(&real).unwrap();
        // A regular Windows user may lack symlink privileges. The verbatim
        // and DOS forms of the same directory still exercise alias resolution.
        #[cfg(windows)]
        let alias = match std::os::windows::fs::symlink_dir(&real, &alias) {
            Ok(()) => alias,
            Err(_) => real.canonicalize().unwrap(),
        };
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        assert!(!crate::session::same_path(&real, &alias));
        let mut queue = [
            queued(real.join("spec.v1.md").to_str().unwrap()),
            queued(alias.join("spec.v1.markdown").to_str().unwrap()),
        ];
        let mut prefs = MarkdownPreferences::default();
        let conflict = check_output_paths(&queue, Scope::All, &prefs).unwrap_err();
        assert!(conflict.contains("spec.v1.md") && conflict.contains("spec.v1.markdown"));
        assert!(!real.join("spec.v1.pdf").exists());

        let pdf = real.join("spec.v1.pdf");
        fs::write(&pdf, b"first result").unwrap();
        queue[0].outputs.push(pdf.clone());
        assert!(check_output_paths(&queue, Scope::One(1), &prefs).is_err());
        assert!(check_output_paths(&queue, Scope::One(0), &prefs).is_ok());

        // An earlier conversion in a different folder left only its source
        // files. Protect those too, even if the folder needs to be recreated.
        queue[0].outputs.push(real.join("new/sub/spec.v1.typ"));
        prefs.output_mode = MarkdownOutputMode::CustomDir;
        prefs.custom_output_dir = alias.join("new/sub").to_string_lossy().into_owned();
        prefs.keep_typst = true;
        assert!(check_output_paths(&queue, Scope::One(1), &prefs).is_err());
        prefs.keep_typst = false;
        assert!(check_output_paths(&queue, Scope::One(1), &prefs).is_ok());
        assert!(!real.join("new").exists());
        assert_eq!(fs::read(&pdf).unwrap(), b"first result");
    }

    #[test]
    fn converting_one_file_can_refresh_its_own_results_but_not_other_rows() {
        let mut queue = [queued("a/doc.md"), queued("b/doc.md")];
        let mut prefs = MarkdownPreferences {
            output_mode: MarkdownOutputMode::CustomDir,
            custom_output_dir: "out".into(),
            ..Default::default()
        };
        assert!(check_output_paths(&queue, Scope::One(1), &prefs).is_ok());
        queue[1].record_result(ConversionResult {
            outcome: ConversionOutcome::Failed("compile failed".into()),
            pdf_path: None,
            typ_path: Some("out/doc.typ".into()),
            assets_dir: Some("out/doc.assets".into()),
            diagnostics: Vec::new(),
        });
        assert!(check_output_paths(&queue, Scope::One(0), &prefs).is_err());
        prefs.keep_typst = false;
        assert!(check_output_paths(&queue, Scope::One(0), &prefs).is_ok());
        let mut result = queue[1].last_result.take().unwrap();
        result.outcome = ConversionOutcome::Done;
        result.pdf_path = Some("out/doc.pdf".into());
        queue[1].record_result(result);
        assert!(check_output_paths(&queue, Scope::One(0), &prefs).is_err());
        assert!(check_output_paths(&queue, Scope::One(1), &prefs).is_ok());
        prefs.custom_output_dir = "elsewhere".into();
        assert!(check_output_paths(&queue, Scope::One(0), &prefs).is_ok());
    }

    #[test]
    fn retry_only_targets_failed_rows_and_protects_outputs_of_successful_rows() {
        let mut queue = [
            queued("a/doc.md"),
            queued("b/doc.md"),
            queued("c/test.md"),
            queued("d/test.md"),
        ];
        let prefs = MarkdownPreferences {
            output_mode: MarkdownOutputMode::CustomDir,
            custom_output_dir: "out".into(),
            ..Default::default()
        };
        let result = |outcome| ConversionResult {
            outcome,
            pdf_path: None,
            typ_path: None,
            assets_dir: None,
            diagnostics: Vec::new(),
        };
        queue[1].record_result(result(ConversionOutcome::Failed("failed".into())));
        queue[2].record_result(result(ConversionOutcome::Cancelled));
        assert_eq!(
            check_output_paths(&queue, Scope::Failed, &prefs).unwrap(),
            [1]
        );
        queue[0].record_result(ConversionResult {
            pdf_path: Some("out/doc.pdf".into()),
            ..result(ConversionOutcome::Done)
        });
        assert!(check_output_paths(&queue, Scope::Failed, &prefs).is_err());
        queue[0].record_result(result(ConversionOutcome::Cancelled));
        assert!(check_output_paths(&queue, Scope::Failed, &prefs).is_err());
        queue[0].record_result(ConversionResult {
            pdf_path: Some("elsewhere/doc.pdf".into()),
            ..result(ConversionOutcome::Done)
        });
        assert!(check_output_paths(&queue, Scope::Failed, &prefs).is_err());
    }

    #[test]
    fn removing_other_rows_keeps_the_current_document() {
        for removed in [0, 2] {
            let mut queue = vec!["A", "B", "C"];
            queue.remove(removed);
            assert_eq!(queue[selection_after_removal(1, removed, queue.len())], "B");
        }
    }

    #[test]
    fn removing_current_row_selects_next_then_previous_or_empty() {
        assert_eq!(selection_after_removal(0, 0, 2), 0);
        assert_eq!(selection_after_removal(1, 1, 2), 1);
        assert_eq!(selection_after_removal(2, 2, 2), 1);
        assert_eq!(selection_after_removal(0, 0, 0), 0);
    }
}
