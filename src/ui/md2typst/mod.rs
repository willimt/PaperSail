use super::Reader;
use crate::find_input::{FindInput, QueryChanged};
use crate::i18n::{Language, language, tr};
use crate::md2typst::frontmatter::update_frontmatter;
use crate::md2typst::mermaid::MermaidSession;
use crate::md2typst::parser::inspect_markdown;
use crate::md2typst::pipeline::run_conversion_pipeline_with_mermaid;
use crate::md2typst::templates::TemplateManager;
use crate::md2typst::typst::{check_typst_version, download_typst, resolve_typst_binary};
use crate::md2typst::{
    ConversionOptions, ConversionResult, DiagnosticItem, DocumentMetadata, EventLevel, StageEvent,
    StageKind, TemplateConfig, TypstSource, TypstStatus, is_markdown_path,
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

mod logs;
mod metadata;
mod templates;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ActiveTab {
    Metadata,
    Templates,
    Logs,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum QueueStatus {
    Pending,
    Running,
    Done,
    Failed,
}

#[derive(Clone)]
pub(super) struct QueuedFile {
    pub(super) path: PathBuf,
    pub(super) file_name: String,
    pub(super) metadata: DocumentMetadata,
    pub(super) has_frontmatter: bool,
    pub(super) mermaid_count: usize,
    pub(super) image_count: usize,
    pub(super) status: QueueStatus,
    pub(super) last_result: Option<ConversionResult>,
}

#[derive(Clone, Copy)]
pub(super) struct ThemeColors {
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
        Self {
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
    pub(super) typst_status: TypstStatus,
    pub(super) checking_typst: bool,
    typst_check_gen: u64,
    inspecting_count: usize,
    pub(super) downloading_typst: bool,
    pub(super) download_progress: Option<(u64, Option<u64>)>,
    pub(super) converting: bool,
    pub(super) cancel_flag: Arc<AtomicBool>,
    pub(super) logs: Vec<StageEvent>,
    pub(super) diagnostics: Vec<DiagnosticItem>,
    pub(super) last_result: Option<ConversionResult>,
    pub(super) status_message: String,
    pub(super) title_input: Entity<FindInput>,
    pub(super) subtitle_input: Entity<FindInput>,
    pub(super) author_input: Entity<FindInput>,
    pub(super) date_input: Entity<FindInput>,
    syncing_inputs: bool,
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
        let height = px(640.).min(available.size.height);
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

        let mut subs = vec![
            cx.observe(&reader, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
        ];

        for (field, input) in [
            (0usize, &title_input),
            (1, &subtitle_input),
            (2, &author_input),
            (3, &date_input),
        ] {
            subs.push(
                cx.subscribe(input, move |this, entity, _: &QueryChanged, cx| {
                    if this.syncing_inputs {
                        return;
                    }
                    let val = entity.read(cx).value().to_string();
                    if let Some(item) = this.queue.get_mut(this.selected) {
                        match field {
                            0 => item.metadata.title = val,
                            1 => item.metadata.subtitle = val,
                            2 => item.metadata.author = val,
                            _ => item.metadata.date = val,
                        }
                    }
                }),
            );
        }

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
            typst_status,
            checking_typst: true,
            typst_check_gen: 0,
            inspecting_count: 0,
            downloading_typst: false,
            download_progress: None,
            converting: false,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            logs: Vec::new(),
            diagnostics: Vec::new(),
            last_result: None,
            status_message: init_tpl_err.unwrap_or_else(|| tr("就绪").into()),
            title_input,
            subtitle_input,
            author_input,
            date_input,
            syncing_inputs: false,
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
        let mut raw_candidates = Vec::new();
        for path in paths {
            if !is_markdown_path(&path) {
                continue;
            }
            raw_candidates.push(std::path::absolute(&path).unwrap_or(path));
        }
        if raw_candidates.is_empty() {
            return;
        }
        let existing_paths: Vec<PathBuf> =
            self.queue.iter().map(|item| item.path.clone()).collect();

        self.inspecting_count += 1;
        self.status_message = tr("正在读取 Markdown 文件…").into();
        cx.notify();

        cx.spawn(async move |this, cx| {
            enum Inspected {
                Ok {
                    abs: PathBuf,
                    canon: PathBuf,
                    info: Box<crate::md2typst::FileInspection>,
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
                        if !abs.is_file() {
                            continue;
                        }
                        match std::fs::read_to_string(&abs) {
                            Ok(content) => {
                                let info = Box::new(inspect_markdown(&content, &abs));
                                results.push(Inspected::Ok { abs, canon, info });
                            }
                            Err(e) => {
                                results.push(Inspected::Err(format!(
                                    "读取失败 {}: {e}",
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
                        Inspected::Ok { abs, canon, info } => {
                            if win.queue.iter().any(|q| q.path == abs)
                                || !known_canons.insert(canon)
                            {
                                continue;
                            }
                            let mut meta = info.metadata;
                            if !info.has_frontmatter
                                && let Some(tpl) = win
                                    .templates
                                    .iter()
                                    .find(|t| t.id == win.selected_template_id)
                            {
                                meta.show_cover = tpl.defaults.show_cover;
                                meta.show_toc = tpl.defaults.show_toc;
                                meta.toc_depth = tpl.defaults.toc_depth;
                                meta.shift_headings = tpl.defaults.shift_headings;
                            }
                            let idx = win.queue.len();
                            win.queue.push(QueuedFile {
                                path: abs,
                                file_name: info.file_name,
                                metadata: meta,
                                has_frontmatter: info.has_frontmatter,
                                mermaid_count: info.mermaid_count,
                                image_count: info.image_count,
                                status: QueueStatus::Pending,
                                last_result: None,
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
                if win.inspecting_count == 0 && !win.converting && !win.downloading_typst {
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
        self.sync_inputs_from_selected(cx);
        cx.notify();
    }

    pub(super) fn sync_inputs_from_selected(&mut self, cx: &mut Context<Self>) {
        self.syncing_inputs = true;
        if let Some(item) = self.queue.get(self.selected).cloned() {
            self.title_input
                .update(cx, |f, cx| f.set_value(&item.metadata.title, cx));
            self.subtitle_input
                .update(cx, |f, cx| f.set_value(&item.metadata.subtitle, cx));
            self.author_input
                .update(cx, |f, cx| f.set_value(&item.metadata.author, cx));
            self.date_input
                .update(cx, |f, cx| f.set_value(&item.metadata.date, cx));
        } else {
            self.title_input.update(cx, |f, cx| f.set_value("", cx));
            self.subtitle_input.update(cx, |f, cx| f.set_value("", cx));
            self.author_input.update(cx, |f, cx| f.set_value("", cx));
            self.date_input.update(cx, |f, cx| f.set_value("", cx));
        }
        self.syncing_inputs = false;
    }

    pub(super) fn remove_queue_item(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.converting || idx >= self.queue.len() {
            return;
        }
        self.queue.remove(idx);
        if self.selected >= self.queue.len() && !self.queue.is_empty() {
            self.selected = self.queue.len() - 1;
        }
        self.sync_inputs_from_selected(cx);
        cx.notify();
    }

    pub(super) fn select_template(&mut self, id: String, cx: &mut Context<Self>) {
        self.selected_template_id = id.clone();
        self.update_md_prefs(cx, |p| p.default_template_id = id.clone());
        if let Some(tpl) = self.templates.iter().find(|t| t.id == id).cloned()
            && let Some(item) = self.queue.get_mut(self.selected)
            && !item.has_frontmatter
        {
            item.metadata.show_cover = tpl.defaults.show_cover;
            item.metadata.show_toc = tpl.defaults.show_toc;
            item.metadata.toc_depth = tpl.defaults.toc_depth;
            item.metadata.shift_headings = tpl.defaults.shift_headings;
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

    pub(super) fn write_back_frontmatter(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.queue.get(self.selected).cloned() else {
            return;
        };
        let path = item.path.clone();
        let metadata = item.metadata.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    std::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|raw| {
                            let updated = update_frontmatter(&raw, &metadata);
                            crate::preferences::write_atomic(&path, updated.as_bytes())
                                .map_err(|e| e.to_string())?;
                            Ok(path)
                        })
                })
                .await;
            let _ = this.update(cx, |win, cx| {
                match res {
                    Ok(saved_path) => {
                        if let Some(q) = win.queue.iter_mut().find(|q| q.path == saved_path) {
                            q.has_frontmatter = true;
                        }
                        win.status_message = tr("已写回 Markdown Frontmatter。").into();
                    }
                    Err(e) => {
                        win.status_message =
                            crate::tr_format!("写回失败: {}", "Failed to update frontmatter: {}", e)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn start_conversion(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.converting {
            return;
        }
        if self.queue.is_empty() {
            self.status_message = tr("请先添加至少一个 Markdown 文件。").into();
            cx.notify();
            return;
        }
        let targets: Vec<(usize, PathBuf, DocumentMetadata)> = if all {
            self.queue
                .iter()
                .enumerate()
                .map(|(i, q)| (i, q.path.clone(), q.metadata.clone()))
                .collect()
        } else {
            let Some(q) = self.queue.get(self.selected) else {
                return;
            };
            vec![(self.selected, q.path.clone(), q.metadata.clone())]
        };

        let md_prefs = self.md_prefs(cx);
        if resolve_typst_binary(&md_prefs.typst_path).0.is_none() {
            let err_msg: String = tr({
                #[cfg(windows)]
                {
                    "未找到 Typst（typst.exe），请先点击「自动下载 Typst」或手动指定路径。"
                }
                #[cfg(not(windows))]
                {
                    "未找到 Typst（typst），请先点击「自动下载 Typst」或手动指定路径。"
                }
            })
            .into();
            self.typst_status = TypstStatus {
                available: false,
                path: String::new(),
                version: String::new(),
                source: TypstSource::None,
                error: Some(err_msg.clone()),
            };
            self.active_tab = ActiveTab::Metadata;
            self.status_message = err_msg;
            cx.notify();
            return;
        }
        let tpl_id = self.selected_template_id.clone();
        let open_after = md_prefs.open_after_convert;

        self.converting = true;
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        self.logs.clear();
        self.diagnostics.clear();
        for (i, _, _) in &targets {
            if let Some(q) = self.queue.get_mut(*i) {
                q.status = QueueStatus::Pending;
            }
        }
        self.status_message = tr("转换中").into();
        cx.notify();

        enum Msg {
            FileStart(PathBuf),
            Event(StageEvent),
            FileDone(PathBuf, ConversionResult),
        }

        let (tx, rx) = async_channel::unbounded::<Msg>();
        let error_target = targets
            .first()
            .map(|(_, p, _)| p.clone())
            .unwrap_or_default();
        cx.background_executor()
            .spawn(async move {
                let mgr = match TemplateManager::load_default() {
                    Ok(m) => m,
                    Err(e) => {
                        let _ = tx.send_blocking(Msg::Event(StageEvent {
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
                for (_, path, meta) in targets {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let _ = tx.send_blocking(Msg::FileStart(path.clone()));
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
                        &|evt| {
                            let _ = tx.send_blocking(Msg::Event(evt));
                        },
                    );
                    let _ = tx.send_blocking(Msg::FileDone(path, res));
                }
            })
            .detach();

        cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                let _ = this.update(cx, |win, cx| {
                    match msg {
                        Msg::FileStart(path) => {
                            if let Some(q) = win.queue.iter_mut().find(|q| q.path == path) {
                                q.status = QueueStatus::Running;
                            }
                        }
                        Msg::Event(evt) => {
                            win.status_message = evt.message.clone();
                            win.logs.push(evt);
                        }
                        Msg::FileDone(path, res) => {
                            win.diagnostics.extend(res.diagnostics.clone());
                            if let Some(q) = win.queue.iter_mut().find(|q| q.path == path) {
                                q.status = if res.success {
                                    QueueStatus::Done
                                } else {
                                    QueueStatus::Failed
                                };
                                q.last_result = Some(res.clone());
                            }
                            if res.success {
                                if open_after && let Some(pdf) = res.pdf_path.clone() {
                                    win.reader.update(cx, |r, cx| r.open_or_reload_pdf(pdf, cx));
                                }
                            } else {
                                if let Some(err) = res.error_message.as_ref() {
                                    win.status_message = err.clone();
                                }
                                win.active_tab = ActiveTab::Logs;
                            }
                            win.last_result = Some(res);
                        }
                    }
                    cx.notify();
                });
            }
            let _ = this.update(cx, |win, cx| {
                win.converting = false;
                win.refresh_typst_status(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn start_download_typst(&mut self, cx: &mut Context<Self>) {
        if self.downloading_typst || self.converting {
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
        if self.converting || self.downloading_typst {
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
        {
            return;
        }
        match (primary, m.shift, k.key.as_str()) {
            (false, false, "escape") | (true, false, "w") => {
                if !event.is_held {
                    self.close_window(window, cx);
                }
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

        let queue_panel = self.render_queue_panel(c, cx);
        let tab_bar = self.render_tabs_bar(c, cx);
        let right_body = match self.active_tab {
            ActiveTab::Metadata => metadata::render(self, &prefs.markdown, c, cx),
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
                            .child(
                                div()
                                    .id("md-right-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .px(px(20.))
                                    .py(px(14.))
                                    .child(right_body),
                            ),
                    ),
            )
            .child(footer)
    }
}

impl MarkdownWindow {
    fn render_queue_panel(&self, c: ThemeColors, cx: &Context<Self>) -> Div {
        let mut list = div()
            .id("md-queue-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(8.));

        if self.queue.is_empty() {
            list = list.child(
                div()
                    .p(px(12.))
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(rgb(c.muted))
                    .child(tr("拖入 .md 文件或点击「添加…」")),
            );
        } else {
            for (i, item) in self.queue.iter().enumerate() {
                let selected = i == self.selected;
                let badge = match item.status {
                    QueueStatus::Pending => tr("等待转换"),
                    QueueStatus::Running => tr("转换中"),
                    QueueStatus::Done => tr("已完成"),
                    QueueStatus::Failed => tr("失败"),
                };
                let badge_color = match item.status {
                    QueueStatus::Done => 0x2e7d32,
                    QueueStatus::Failed => 0xc62828,
                    QueueStatus::Running => c.accent,
                    QueueStatus::Pending => c.muted,
                };
                let detail = format!("{} Mermaid · {} img", item.mermaid_count, item.image_count);
                list = list.child(
                    div()
                        .id(("md-queue-item", i))
                        .tab_index(0)
                        .cursor_pointer()
                        .rounded(px(5.))
                        .px(px(9.))
                        .py(px(7.))
                        .border_1()
                        .border_color(rgb(if selected { c.accent } else { c.panel }))
                        .bg(rgb(if selected { c.selected } else { c.panel }))
                        .hover(move |s| s.border_color(rgb(c.accent)))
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
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(gpui::rems(13. / 16.))
                                        .font_weight(if selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .child(item.file_name.clone()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(gpui::rems(11. / 16.))
                                        .child(div().text_color(rgb(badge_color)).child(badge))
                                        .child(div().text_color(rgb(c.muted)).child(detail)),
                                ),
                        )
                        .when(!self.converting, |d| {
                            d.child(
                                div()
                                    .id(("md-queue-rm", i))
                                    .px(px(5.))
                                    .py(px(2.))
                                    .rounded(px(3.))
                                    .text_size(gpui::rems(11. / 16.))
                                    .text_color(rgb(c.muted))
                                    .hover(move |s| s.bg(rgb(c.line)).text_color(rgb(c.ink)))
                                    .on_click(cx.listener(move |w, _, _, cx| {
                                        cx.stop_propagation();
                                        w.remove_queue_item(i, cx);
                                    }))
                                    .child("×"),
                            )
                        }),
                );
            }
        }

        div()
            .w(px(236.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(c.panel))
            .border_r_1()
            .border_color(rgb(c.line))
            .child(
                div()
                    .h(px(40.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(rgb(c.line))
                    .child(
                        div()
                            .text_size(gpui::rems(12. / 16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr("文件队列")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(5.))
                            .child(
                                ui_button("md-add-files", tr("添加…"), false, c)
                                    .on_click(cx.listener(|w, _, _, cx| w.pick_markdown_files(cx))),
                            )
                            .when(!self.queue.is_empty() && !self.converting, |d| {
                                d.child(ui_button("md-clear-files", tr("清空"), false, c).on_click(
                                    cx.listener(|w, _, _, cx| {
                                        w.queue.clear();
                                        w.selected = 0;
                                        w.sync_inputs_from_selected(cx);
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            )
            .child(list)
    }

    fn render_tabs_bar(&self, c: ThemeColors, cx: &Context<Self>) -> Div {
        let tabs = [
            (ActiveTab::Metadata, tr("排版与元数据")),
            (ActiveTab::Templates, tr("模板管理")),
            (ActiveTab::Logs, tr("日志与诊断")),
        ];
        let mut bar = div()
            .h(px(40.))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(rgb(c.line))
            .bg(rgb(c.paper));
        for (tab, label) in tabs {
            let active = self.active_tab == tab;
            bar = bar.child(
                div()
                    .id(label)
                    .tab_index(0)
                    .cursor_pointer()
                    .h(px(28.))
                    .px(px(11.))
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .text_size(gpui::rems(12. / 16.))
                    .when(active, |d| {
                        d.bg(rgb(c.selected))
                            .text_color(rgb(c.ink))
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
                    .child(label),
            );
        }
        bar
    }

    fn render_footer(&self, c: ThemeColors, cx: &Context<Self>) -> Div {
        let busy = self.converting || self.downloading_typst;
        let can_convert = !busy && self.inspecting_count == 0 && !self.queue.is_empty();
        div()
            .h(px(46.))
            .px(px(14.))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .bg(rgb(c.panel))
            .border_t_1()
            .border_color(rgb(c.line))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(rgb(c.muted))
                    .child(self.status_message.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(busy, |d| {
                        d.child(
                            ui_button("md-cancel-btn", tr("取消"), false, c)
                                .on_click(cx.listener(|w, _, _, cx| w.cancel_active(cx))),
                        )
                    })
                    .child(
                        ui_button("md-convert-one", tr("转换当前"), false, c)
                            .when(!can_convert, |d| d.opacity(0.5))
                            .when(can_convert, |d| {
                                d.on_click(cx.listener(|w, _, _, cx| w.start_conversion(false, cx)))
                            }),
                    )
                    .child(
                        ui_button("md-convert-all", tr("全部转换"), true, c)
                            .when(!can_convert, |d| d.opacity(0.5))
                            .when(can_convert, |d| {
                                d.on_click(cx.listener(|w, _, _, cx| w.start_conversion(true, cx)))
                            }),
                    ),
            )
    }
}

pub(super) fn ui_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    c: ThemeColors,
) -> Stateful<Div> {
    div()
        .id(id)
        .tab_index(0)
        .cursor_pointer()
        .h(px(27.))
        .px(px(10.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(if primary { c.accent } else { c.line }))
        .bg(rgb(if primary { c.accent } else { c.paper }))
        .text_color(rgb(if primary { c.on_accent } else { c.ink }))
        .text_size(gpui::rems(12. / 16.))
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| {
            if primary {
                s.opacity(0.92)
            } else {
                s.border_color(rgb(c.accent))
            }
        })
        .focus(move |s| s.border_color(rgb(c.accent)))
        .child(label.into())
}

pub(super) fn section_hdr(title: &'static str, c: ThemeColors) -> Div {
    div()
        .pt(px(14.))
        .pb(px(6.))
        .text_size(gpui::rems(13. / 16.))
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
    let track = div()
        .w(px(28.))
        .h(px(15.))
        .rounded_full()
        .px(px(2.))
        .flex()
        .items_center()
        .when(checked, |d| d.justify_end())
        .bg(rgb(if checked { c.accent } else { c.line }))
        .child(div().size(px(11.)).rounded_full().bg(rgb(if checked {
            c.on_accent
        } else {
            c.muted
        })));
    div()
        .id(id)
        .tab_index(0)
        .cursor_pointer()
        .h(px(28.))
        .px(px(9.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(c.line))
        .bg(rgb(c.panel))
        .hover(move |s| s.border_color(rgb(c.accent)))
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

#[allow(dead_code)]
pub(super) fn level_color(level: EventLevel, c: ThemeColors) -> u32 {
    match level {
        EventLevel::Info => c.muted,
        EventLevel::Warn => 0xb45309,
        EventLevel::Error => 0xc62828,
        EventLevel::Success => 0x2e7d32,
    }
}
