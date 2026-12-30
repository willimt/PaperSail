use super::*;
use crate::ai::{
    self, StreamEvent, TranslationCache,
    http::CancelToken,
    text::{MAX_TRANSLATE_CHARS, clean_pdf_paragraph, resolve_target_language, truncate_for_limit},
};
use crate::find_input::{FindInput, QueryChanged};
use crate::i18n::tr;
use crate::pdf::selection::SelectionQuery;
use crate::preferences::{AiOcrEngine, AiTargetLanguage};
use std::collections::VecDeque;
use std::sync::Arc;

mod popup;

const HISTORY_LIMIT: usize = 10;
const SIDEBAR_DEFAULT_WIDTH: f32 = 340.;

// Compact sidebars keep both rows fixed and give the result first use
// of the remaining height. A popup has its own draggable, auto-sized layout.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PanelLayout {
    Popup(Pixels),
    Sidebar,
    ShortSidebar { editor_min: Pixels },
}

impl PanelLayout {
    const ROW: f32 = 36.;
    const INSET: f32 = 4.;
    const EDITOR_MIN: f32 = 120.;

    fn sidebar(height: f32, rem: f32) -> Self {
        // At large type the title, engine and language controls can each
        // occupy a separate line. Allow for their gaps, padding and borders.
        let header = 3. * (rem * 1.35).ceil().max(28.) + 2. * 6. + 17.;
        let footer = (rem * 1.25 + 8.).ceil().max(28.) + 15.;
        if height >= header + footer + 2. * 14. + Self::EDITOR_MIN {
            Self::Sidebar
        } else {
            // The editor pans its own lines. Its bottom must be in view
            // before any secondary details scroll into the panel.
            let available = height - 2. * (Self::ROW + Self::INSET);
            Self::ShortSidebar {
                editor_min: px(available.clamp(1., Self::EDITOR_MIN)),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum DisplayMode {
    #[default]
    Hidden,
    Popup(Point<Pixels>),
    Sidebar,
}

#[derive(Clone, PartialEq)]
pub(super) enum TranslationStatus {
    Loading,
    Streaming,
    Done,
    Cancelled,
    Error(String),
    Unconfigured,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RetryLocation {
    Inline,
    Footer,
}

// Interrupted requests own their recovery actions, even if a partial result can still be copied.
fn retry_location(status: &TranslationStatus, has_source: bool) -> Option<RetryLocation> {
    if !has_source {
        return None;
    }
    match status {
        TranslationStatus::Loading | TranslationStatus::Streaming => None,
        TranslationStatus::Error(_) | TranslationStatus::Cancelled => Some(RetryLocation::Inline),
        TranslationStatus::Done | TranslationStatus::Unconfigured => Some(RetryLocation::Footer),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum EntryKind {
    #[default]
    SelectionTranslate,
    ScreenshotOcr,
    ScreenshotTranslate,
}

#[derive(Clone, Copy)]
pub(super) struct NoteAnchor {
    pub page: usize,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy)]
pub(super) struct ScreenshotCapture {
    pub page: usize,
    pub bounds: [f32; 4],
    pub dpi: u16,
    pub engine_override: Option<AiOcrEngine>,
}

struct VisionRequest {
    kind: EntryKind,
    png: Arc<Vec<u8>>,
    target_language: AiTargetLanguage,
    anchor: NoteAnchor,
    source_region: Option<ScreenshotCapture>,
}

#[derive(Clone)]
pub(super) struct TranslationEntry {
    pub id: u64,
    pub kind: EntryKind,
    pub ocr_engine: Option<AiOcrEngine>,
    pub cleaned_text: String,
    pub truncated: bool,
    pub target_language: AiTargetLanguage,
    pub translated_text: String,
    pub status: TranslationStatus,
    pub loading_message: Option<String>,
    pub anchor: NoteAnchor,
    pub source_region: Option<ScreenshotCapture>,
    pub source_png: Option<Arc<Vec<u8>>>,
    pub saved_as_note: bool,
    pub copied_feedback: bool,
    pub note_feedback: Option<(bool, String)>,
    pub show_source: bool,
}

enum ScreenshotWorkerEvent {
    Progress(String),
    SourcePng(Arc<Vec<u8>>),
    OcrReady {
        cleaned_text: String,
        truncated: bool,
        target_language: AiTargetLanguage,
    },
    Stream(StreamEvent),
}

pub(super) struct SidebarResize {
    initial_width: f32,
    start_x: f32,
    width: f32,
}

pub(super) struct TranslationState {
    pub(super) mode: DisplayMode,
    pub(super) toolbar_at: Option<Point<Pixels>>,
    pub(super) active: Option<TranslationEntry>,
    pub(super) history: VecDeque<TranslationEntry>,
    cache: TranslationCache,
    task: Option<Task<()>>,
    cancel: Option<Arc<CancelToken>>,
    pub(super) sidebar_drag: Option<SidebarResize>,
    // A pinned translation can be folded away while comparing two pages.
    // Preserve the entry, editor, scroll position and in-flight request.
    pub(super) expanded_in_split: bool,
    popup: popup::PopupState,
    editor: Entity<FindInput>,
    scroll: ScrollHandle,
    next_id: u64,
}

impl Drop for TranslationState {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
    }
}

impl TranslationState {
    pub(super) fn new(cx: &mut Context<Reader>) -> Self {
        let editor = cx.new(|cx| FindInput::multiline(String::new(), "", cx).in_scroll_panel());
        cx.subscribe(&editor, |r, editor, _: &QueryChanged, cx| {
            let edited = editor.read(cx).value().to_owned();
            if let Some(active) = r.translation.active.as_mut()
                && !matches!(
                    active.status,
                    TranslationStatus::Loading | TranslationStatus::Streaming
                )
                && active.translated_text != edited
            {
                active.translated_text = edited;
                active.copied_feedback = false;
                active.saved_as_note = false;
                active.note_feedback = None;
                let snapshot = active.clone();
                r.translation.record_history(&snapshot);
                cx.notify();
            }
        })
        .detach();
        Self {
            mode: DisplayMode::Hidden,
            toolbar_at: None,
            active: None,
            history: VecDeque::new(),
            cache: TranslationCache::default(),
            task: None,
            cancel: None,
            sidebar_drag: None,
            expanded_in_split: false,
            popup: Default::default(),
            editor,
            scroll: ScrollHandle::new(),
            next_id: 0,
        }
    }

    pub(super) fn hide(&mut self) {
        self.mode = DisplayMode::Hidden;
        self.sidebar_drag = None;
        self.popup.reset();
    }

    fn record_history(&mut self, entry: &TranslationEntry) {
        let mut stored = entry.clone();
        stored.source_png = None;
        stored.loading_message = None;
        if let Some(pos) = self.history.iter().position(|item| item.id == stored.id) {
            self.history[pos] = stored;
            return;
        }
        self.history.push_front(stored);
        while self.history.len() > HISTORY_LIMIT {
            self.history.pop_back();
        }
    }
}

impl Reader {
    pub(super) fn show_selection_toolbar(&mut self, anchor: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.prefs.ai.selection_toolbar
            || !self.has_selection()
            || self.selection.menu_at.is_some()
            || self.definition.is_some()
        {
            return;
        }
        self.translation.toolbar_at = Some(anchor);
        cx.notify();
    }

    pub(super) fn hide_selection_toolbar(&mut self) {
        self.translation.toolbar_at = None;
        self.selection.toolbar_pending = None;
    }

    fn translation_editor_visible(&self) -> bool {
        self.translation.mode != DisplayMode::Hidden
            && self.translation.active.as_ref().is_some_and(|e| {
                matches!(e.status, TranslationStatus::Done)
                    || (matches!(
                        e.status,
                        TranslationStatus::Cancelled | TranslationStatus::Error(_)
                    ) && !e.translated_text.is_empty())
            })
    }

    pub(super) fn translation_editor_focused(&self, window: &Window, cx: &App) -> bool {
        self.translation_editor_visible()
            && self.translation.editor.focus_handle(cx).is_focused(window)
    }

    pub(super) fn translation_editor_composing(&self, window: &Window, cx: &App) -> bool {
        self.translation_editor_focused(window, cx)
            && self.translation.editor.read(cx).is_composing()
    }

    fn sync_translation_editor(&self, text: &str, cx: &mut Context<Self>) {
        if self.translation.editor.read(cx).value() != text {
            self.translation
                .editor
                .update(cx, |input, cx| input.set_value_at_top(text, cx));
        }
    }

    // Only a new selection or screenshot chooses a new location. Retrying,
    // changing language and translating OCR text reuse the current surface.
    fn open_translation_surface(&mut self, popup_anchor: Point<Pixels>) {
        self.translation.popup.reset();
        if matches!(self.translation.mode, DisplayMode::Sidebar) || self.prefs.ai.open_in_sidebar {
            self.reveal_translation_sidebar();
        } else {
            self.translation.mode = DisplayMode::Popup(popup_anchor);
        }
    }

    fn selection_anchor_point(&self) -> Point<Pixels> {
        let bounds = self.scroll.bounds();
        let fallback = bounds.center();
        let Some(query) = self.selection.desired else {
            return fallback;
        };
        let focus = match query {
            SelectionQuery::Range { focus, .. } | SelectionQuery::Word(focus) => focus,
        };
        let Some(sheet) = self.layout.sheets.get(focus.page) else {
            return fallback;
        };
        let offset = self.scroll.offset();
        let x = sheet.screen_left(self.viewport_width, -f32::from(offset.x))
            + focus.x as f32 * sheet.width;
        let y = f32::from(offset.y) + sheet.top + focus.y as f32 * sheet.height;
        let p = bounds.origin + point(px(x), px(y));
        if bounds.contains(&p) { p } else { fallback }
    }

    fn selection_note_anchor(&self) -> NoteAnchor {
        if let Some(selected) = &self.selection.result
            && let Some((page, runs)) = selected.pages.last()
            && let Some(run) = runs.last()
        {
            return NoteAnchor {
                page: *page,
                x: run.band.right.clamp(0.02, 0.96),
                y: run.band.top.clamp(0.02, 0.96),
            };
        }
        NoteAnchor {
            page: self.page.min(self.count.saturating_sub(1)),
            x: 0.85,
            y: 0.2,
        }
    }

    pub(super) fn translate_selection(&mut self, cx: &mut Context<Self>) {
        self.translate_selection_at(None, cx);
    }

    pub(super) fn translate_selection_at(
        &mut self,
        anchor: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if self.count == 0 {
            return;
        }
        if self.selection.task.is_some() {
            self.selection.translate_requested = Some(anchor);
            return;
        }
        let Some(selected) = self.selection.result.as_ref() else {
            return;
        };
        if selected.text.trim().is_empty() {
            return;
        }
        let can_copy = selected.can_copy;
        let raw_text = selected.text.clone();
        let popup_anchor = anchor.unwrap_or_else(|| self.selection_anchor_point());
        self.hide_selection_toolbar();
        self.selection.menu_at = None;
        self.definition = None;

        let note_anchor = self.selection_note_anchor();

        if !can_copy {
            self.cancel_translation_request();
            self.translation.next_id += 1;
            let entry = TranslationEntry {
                id: self.translation.next_id,
                kind: EntryKind::SelectionTranslate,
                ocr_engine: None,
                cleaned_text: String::new(),
                truncated: false,
                target_language: AiTargetLanguage::ZhCn,
                translated_text: String::new(),
                status: TranslationStatus::Error(
                    tr("此 PDF 的权限限制了文字复制，无法发送至 AI 翻译。").into(),
                ),
                loading_message: None,
                anchor: note_anchor,
                source_region: None,
                source_png: None,
                saved_as_note: false,
                copied_feedback: false,
                note_feedback: None,
                show_source: false,
            };
            self.translation.active = Some(entry);
            self.open_translation_surface(popup_anchor);
            cx.notify();
            return;
        }

        let cleaned_full = clean_pdf_paragraph(&raw_text);
        if cleaned_full.trim().is_empty() {
            return;
        }
        let (limited, truncated) = truncate_for_limit(&cleaned_full, MAX_TRANSLATE_CHARS);
        let cleaned_text = limited.to_owned();
        let target_language = resolve_target_language(self.prefs.ai.target_language, &cleaned_text);

        self.translation.next_id += 1;
        let entry = TranslationEntry {
            id: self.translation.next_id,
            kind: EntryKind::SelectionTranslate,
            ocr_engine: None,
            cleaned_text,
            truncated,
            target_language,
            translated_text: String::new(),
            status: TranslationStatus::Loading,
            loading_message: None,
            anchor: note_anchor,
            source_region: None,
            source_png: None,
            saved_as_note: false,
            copied_feedback: false,
            note_feedback: None,
            show_source: false,
        };
        self.open_translation_surface(popup_anchor);
        self.start_translation_entry(entry, false, cx);
    }

    pub(super) fn start_screenshot_task(
        &mut self,
        capture: ScreenshotCapture,
        translate: bool,
        target_override: Option<AiTargetLanguage>,
        popup_anchor: Option<Point<Pixels>>,
        anchor: NoteAnchor,
        cx: &mut Context<Self>,
    ) {
        let ScreenshotCapture {
            page,
            bounds,
            dpi: preferred_dpi,
            engine_override,
        } = capture;
        if self.count == 0 || page >= self.sizes.len() {
            return;
        }
        self.cancel_translation_request();
        self.translation.scroll.set_offset(Point::default());
        self.hide_selection_toolbar();
        self.selection.menu_at = None;
        self.definition = None;
        if let Some(anchor) = popup_anchor {
            self.open_translation_surface(anchor);
        }

        let engine = engine_override.unwrap_or(self.prefs.ai.ocr_engine);
        let kind = if translate {
            EntryKind::ScreenshotTranslate
        } else {
            EntryKind::ScreenshotOcr
        };
        let target_language = target_override.unwrap_or(self.prefs.ai.target_language);
        let dpi = crate::ocr::effective_ocr_dpi(self.sizes[page], bounds, preferred_dpi);
        self.translation.next_id += 1;
        let mut entry = TranslationEntry {
            id: self.translation.next_id,
            kind,
            ocr_engine: Some(engine),
            cleaned_text: String::new(),
            truncated: false,
            target_language,
            translated_text: String::new(),
            status: TranslationStatus::Loading,
            loading_message: Some(tr("正在渲染截图区域…").into()),
            anchor,
            source_region: Some(ScreenshotCapture {
                page,
                bounds,
                dpi,
                engine_override,
            }),
            source_png: None,
            saved_as_note: false,
            copied_feedback: false,
            note_feedback: None,
            show_source: false,
        };

        let needs_ai = translate || engine == AiOcrEngine::AiVision;
        let missing_model = if engine == AiOcrEngine::AiVision {
            ai::effective_vision_model(&self.prefs.ai).is_empty()
        } else {
            self.prefs.ai.model.trim().is_empty()
        };
        if needs_ai && (self.prefs.ai.base_url.trim().is_empty() || missing_model) {
            entry.status = TranslationStatus::Unconfigured;
            entry.loading_message = None;
            self.translation.active = Some(entry);
            cx.notify();
            return;
        }

        let api_key = if needs_ai {
            match ai::load_api_key() {
                Ok(key) => key,
                Err(err) => {
                    entry.status = TranslationStatus::Error(crate::tr_format!(
                        "无法读取本机加密密钥：{err}",
                        "Could not read the encrypted API key: {err}"
                    ));
                    entry.loading_message = None;
                    self.translation.active = Some(entry);
                    cx.notify();
                    return;
                }
            }
        } else {
            String::new()
        };

        let snapshot_rx = match self.snapshot_image(page, bounds, dpi, cx) {
            Ok(rx) => rx,
            Err(err) => {
                entry.status = TranslationStatus::Error(err);
                entry.loading_message = None;
                self.translation.active = Some(entry);
                cx.notify();
                return;
            }
        };

        let entry_id = entry.id;
        let ai_prefs = self.prefs.ai.clone();
        let ai_prefs_for_cache = ai_prefs.clone();
        self.translation.active = Some(entry);

        let cancel = Arc::new(CancelToken::new());
        let worker_cancel = cancel.clone();
        let task_cancel = cancel.clone();
        self.translation.cancel = Some(cancel);

        self.translation.task = Some(cx.spawn(async move |this, cx| {
            let shot = match snapshot_rx.await {
                Ok(Ok(shot)) => shot,
                Ok(Err(err)) => {
                    let _ = this.update(cx, |r, cx| {
                        r.finish_screenshot_error(entry_id, err, &task_cancel, cx);
                    });
                    return;
                }
                Err(_) => {
                    let _ = this.update(cx, |r, cx| {
                        r.finish_screenshot_error(
                            entry_id,
                            tr("PDF 工作线程已停止。").into(),
                            &task_cancel,
                            cx,
                        );
                    });
                    return;
                }
            };
            if task_cancel.is_cancelled() {
                return;
            }

            let (tx, rx) = async_channel::unbounded();
            std::thread::spawn(move || {
                let (w, h, bgra) = match crate::ocr::resize_bgra_if_needed(
                    shot.width,
                    shot.height,
                    shot.bgra,
                    crate::ocr::MAX_OCR_EDGE,
                ) {
                    Ok(img) => img,
                    Err(err) => {
                        let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(
                            StreamEvent::Error(err),
                        ));
                        return;
                    }
                };
                if worker_cancel.is_cancelled() {
                    let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(StreamEvent::Cancelled));
                    return;
                }

                match engine {
                    AiOcrEngine::WindowsLocal => {
                        let _ = tx.send_blocking(ScreenshotWorkerEvent::Progress(
                            tr("正在本地 OCR 识别文字…").into(),
                        ));
                        let raw_text = match crate::ocr::recognize_bgra(
                            w,
                            h,
                            &bgra,
                            &ai_prefs.ocr_language,
                        ) {
                            Ok(text) => text,
                            Err(err) => {
                                let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(
                                    StreamEvent::Error(err),
                                ));
                                return;
                            }
                        };
                        if worker_cancel.is_cancelled() {
                            let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(
                                StreamEvent::Cancelled,
                            ));
                            return;
                        }
                        if raw_text.trim().is_empty() {
                            let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(
                                StreamEvent::Error(
                                    tr("未在截图区域识别到文字，请尝试放大选区或在设置中切换为「AI 视觉模型」。").into(),
                                ),
                            ));
                            return;
                        }
                        if !translate {
                            let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(
                                StreamEvent::Delta(raw_text),
                            ));
                            let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(
                                StreamEvent::Done,
                            ));
                            return;
                        }

                        let cleaned_full = clean_pdf_paragraph(&raw_text);
                        let (limited, truncated) =
                            truncate_for_limit(&cleaned_full, MAX_TRANSLATE_CHARS);
                        let cleaned_text = limited.to_owned();
                        let resolved_target =
                            resolve_target_language(target_language, &cleaned_text);
                        let _ = tx.send_blocking(ScreenshotWorkerEvent::OcrReady {
                            cleaned_text: cleaned_text.clone(),
                            truncated,
                            target_language: resolved_target,
                        });
                        let _ = tx.send_blocking(ScreenshotWorkerEvent::Progress(
                            tr("正在请求 AI 生成译文…").into(),
                        ));
                        ai::stream_translate(
                            &ai_prefs,
                            &api_key,
                            &cleaned_text,
                            resolved_target,
                            &worker_cancel,
                            &mut |event| {
                                let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(event));
                            },
                        );
                    }
                    AiOcrEngine::AiVision => {
                        let _ = tx.send_blocking(ScreenshotWorkerEvent::Progress(
                            if translate {
                                tr("正在使用 AI 视觉模型翻译…")
                            } else {
                                tr("正在使用 AI 视觉模型识别…")
                            }
                            .into(),
                        ));
                        let png = match crate::ocr::bgra_to_png(w, h, &bgra) {
                            Ok(bytes) => Arc::new(bytes),
                            Err(err) => {
                                let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(
                                    StreamEvent::Error(err),
                                ));
                                return;
                            }
                        };
                        let _ = tx.send_blocking(ScreenshotWorkerEvent::SourcePng(png.clone()));
                        ai::stream_vision(
                            &ai_prefs,
                            &api_key,
                            &png,
                            translate.then_some(target_language),
                            &worker_cancel,
                            &mut |event| {
                                let _ = tx.send_blocking(ScreenshotWorkerEvent::Stream(event));
                            },
                        );
                    }
                }
            });

            while let Ok(event) = rx.recv().await {
                let mut should_stop = false;
                let updated = this.update(cx, |r, cx| {
                    let mut sync_text: Option<String> = None;
                    let Some(active) = r.translation.active.as_mut() else {
                        should_stop = true;
                        return;
                    };
                    if active.id != entry_id {
                        should_stop = true;
                        return;
                    }
                    match event {
                        ScreenshotWorkerEvent::Progress(msg) => {
                            active.loading_message = Some(msg);
                        }
                        ScreenshotWorkerEvent::SourcePng(png) => {
                            active.source_png = Some(png);
                        }
                        ScreenshotWorkerEvent::OcrReady {
                            cleaned_text,
                            truncated,
                            target_language,
                        } => {
                            active.cleaned_text = cleaned_text;
                            active.truncated = truncated;
                            active.target_language = target_language;
                        }
                        ScreenshotWorkerEvent::Stream(stream_event) => match stream_event {
                            StreamEvent::Delta(delta) => {
                                active.loading_message = None;
                                active.translated_text.push_str(&delta);
                                active.status = TranslationStatus::Streaming;
                            }
                            StreamEvent::Done => {
                                active.loading_message = None;
                                active.status = TranslationStatus::Done;
                                sync_text = Some(active.translated_text.clone());
                                if active.kind == EntryKind::ScreenshotTranslate
                                    && !active.cleaned_text.is_empty()
                                {
                                    let cache_key = TranslationCache::key(
                                        &active.cleaned_text,
                                        &ai_prefs_for_cache,
                                        active.target_language,
                                    );
                                    r.translation
                                        .cache
                                        .insert(cache_key, active.translated_text.clone());
                                }
                                let snapshot = active.clone();
                                r.translation.record_history(&snapshot);
                                r.translation.task = None;
                                r.translation.cancel = None;
                                should_stop = true;
                            }
                            StreamEvent::Cancelled => {
                                active.loading_message = None;
                                active.status = TranslationStatus::Cancelled;
                                if !active.translated_text.is_empty() {
                                    sync_text = Some(active.translated_text.clone());
                                }
                                r.translation.task = None;
                                r.translation.cancel = None;
                                should_stop = true;
                            }
                            StreamEvent::Error(err) => {
                                active.loading_message = None;
                                if r.translation
                                    .cancel
                                    .as_ref()
                                    .is_some_and(|c| c.is_cancelled())
                                {
                                    active.status = TranslationStatus::Cancelled;
                                } else {
                                    active.status = TranslationStatus::Error(err);
                                }
                                if !active.translated_text.is_empty() {
                                    sync_text = Some(active.translated_text.clone());
                                }
                                r.translation.task = None;
                                r.translation.cancel = None;
                                should_stop = true;
                            }
                        },
                    }
                    if let Some(text) = sync_text {
                        r.sync_translation_editor(&text, cx);
                    }
                    cx.notify();
                });
                if updated.is_err() || should_stop {
                    break;
                }
            }

            let _ = this.update(cx, |r, cx| {
                r.finish_screenshot_error(
                    entry_id,
                    tr("连接意外中断，请重试。").into(),
                    &task_cancel,
                    cx,
                );
            });
        }));
        cx.notify();
    }

    fn finish_screenshot_error(
        &mut self,
        entry_id: u64,
        fallback_err: String,
        task_cancel: &Arc<CancelToken>,
        cx: &mut Context<Self>,
    ) {
        let mut partial = None;
        if let Some(active) = self.translation.active.as_mut()
            && active.id == entry_id
            && matches!(
                active.status,
                TranslationStatus::Loading | TranslationStatus::Streaming
            )
        {
            active.loading_message = None;
            if task_cancel.is_cancelled() {
                active.status = TranslationStatus::Cancelled;
            } else {
                active.status = TranslationStatus::Error(fallback_err);
            }
            if !active.translated_text.is_empty() {
                partial = Some(active.translated_text.clone());
            }
            self.translation.task = None;
            self.translation.cancel = None;
        } else {
            return;
        }
        if let Some(text) = partial {
            self.sync_translation_editor(&text, cx);
        }
        cx.notify();
    }

    fn start_vision_entry(&mut self, request: VisionRequest, cx: &mut Context<Self>) {
        let VisionRequest {
            kind,
            png,
            target_language,
            anchor,
            source_region,
        } = request;
        self.cancel_translation_request();
        self.translation.scroll.set_offset(Point::default());
        let translate = kind == EntryKind::ScreenshotTranslate;
        self.translation.next_id += 1;
        let mut entry = TranslationEntry {
            id: self.translation.next_id,
            kind,
            ocr_engine: Some(AiOcrEngine::AiVision),
            cleaned_text: String::new(),
            truncated: false,
            target_language,
            translated_text: String::new(),
            status: TranslationStatus::Loading,
            loading_message: Some(
                if translate {
                    tr("正在使用 AI 视觉模型翻译…")
                } else {
                    tr("正在使用 AI 视觉模型识别…")
                }
                .into(),
            ),
            anchor,
            source_region,
            source_png: Some(png.clone()),
            saved_as_note: false,
            copied_feedback: false,
            note_feedback: None,
            show_source: false,
        };

        if self.prefs.ai.base_url.trim().is_empty()
            || ai::effective_vision_model(&self.prefs.ai).is_empty()
        {
            entry.status = TranslationStatus::Unconfigured;
            entry.loading_message = None;
            self.translation.active = Some(entry);
            cx.notify();
            return;
        }

        let api_key = match ai::load_api_key() {
            Ok(key) => key,
            Err(err) => {
                entry.status = TranslationStatus::Error(crate::tr_format!(
                    "无法读取本机加密密钥：{err}",
                    "Could not read the encrypted API key: {err}"
                ));
                entry.loading_message = None;
                self.translation.active = Some(entry);
                cx.notify();
                return;
            }
        };

        let entry_id = entry.id;
        let ai_prefs = self.prefs.ai.clone();
        self.translation.active = Some(entry);

        let cancel = Arc::new(CancelToken::new());
        let worker_cancel = cancel.clone();
        let task_cancel = cancel.clone();
        self.translation.cancel = Some(cancel);

        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            ai::stream_vision(
                &ai_prefs,
                &api_key,
                &png,
                translate.then_some(target_language),
                &worker_cancel,
                &mut |event| {
                    let _ = tx.send_blocking(event);
                },
            );
        });

        self.translation.task = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                let mut should_stop = false;
                let updated = this.update(cx, |r, cx| {
                    let mut sync_text: Option<String> = None;
                    let Some(active) = r.translation.active.as_mut() else {
                        should_stop = true;
                        return;
                    };
                    if active.id != entry_id {
                        should_stop = true;
                        return;
                    }
                    match event {
                        StreamEvent::Delta(delta) => {
                            active.loading_message = None;
                            active.translated_text.push_str(&delta);
                            active.status = TranslationStatus::Streaming;
                        }
                        StreamEvent::Done => {
                            active.loading_message = None;
                            active.status = TranslationStatus::Done;
                            sync_text = Some(active.translated_text.clone());
                            let snapshot = active.clone();
                            r.translation.record_history(&snapshot);
                            r.translation.task = None;
                            r.translation.cancel = None;
                            should_stop = true;
                        }
                        StreamEvent::Cancelled => {
                            active.loading_message = None;
                            active.status = TranslationStatus::Cancelled;
                            if !active.translated_text.is_empty() {
                                sync_text = Some(active.translated_text.clone());
                            }
                            r.translation.task = None;
                            r.translation.cancel = None;
                            should_stop = true;
                        }
                        StreamEvent::Error(err) => {
                            active.loading_message = None;
                            if r.translation
                                .cancel
                                .as_ref()
                                .is_some_and(|c| c.is_cancelled())
                            {
                                active.status = TranslationStatus::Cancelled;
                            } else {
                                active.status = TranslationStatus::Error(err);
                            }
                            if !active.translated_text.is_empty() {
                                sync_text = Some(active.translated_text.clone());
                            }
                            r.translation.task = None;
                            r.translation.cancel = None;
                            should_stop = true;
                        }
                    }
                    if let Some(text) = sync_text {
                        r.sync_translation_editor(&text, cx);
                    }
                    cx.notify();
                });
                if updated.is_err() || should_stop {
                    break;
                }
            }
            let _ = this.update(cx, |r, cx| {
                r.finish_screenshot_error(
                    entry_id,
                    tr("连接意外中断，请重试。").into(),
                    &task_cancel,
                    cx,
                );
            });
        }));
        cx.notify();
    }

    fn start_translation_entry(
        &mut self,
        mut entry: TranslationEntry,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        self.cancel_translation_request();
        self.translation.scroll.set_offset(Point::default());

        if self.prefs.ai.base_url.trim().is_empty() || self.prefs.ai.model.trim().is_empty() {
            entry.status = TranslationStatus::Unconfigured;
            self.translation.active = Some(entry);
            cx.notify();
            return;
        }

        let cache_key =
            TranslationCache::key(&entry.cleaned_text, &self.prefs.ai, entry.target_language);
        if !force_refresh && let Some(cached) = self.translation.cache.get(&cache_key) {
            entry.translated_text = cached.clone();
            entry.status = TranslationStatus::Done;
            self.translation.record_history(&entry);
            self.translation.active = Some(entry);
            self.sync_translation_editor(&cached, cx);
            cx.notify();
            return;
        }

        let api_key = match ai::load_api_key() {
            Ok(key) => key,
            Err(err) => {
                entry.status = TranslationStatus::Error(crate::tr_format!(
                    "无法读取本机加密密钥：{err}",
                    "Could not read the encrypted API key: {err}"
                ));
                self.translation.active = Some(entry);
                cx.notify();
                return;
            }
        };

        let entry_id = entry.id;
        let cleaned_text = entry.cleaned_text.clone();
        let target_language = entry.target_language;
        let ai_prefs = self.prefs.ai.clone();
        self.translation.active = Some(entry);

        let cancel = Arc::new(CancelToken::new());
        let worker_cancel = cancel.clone();
        let task_cancel = cancel.clone();
        self.translation.cancel = Some(cancel);

        let (tx, rx) = async_channel::unbounded();
        std::thread::spawn(move || {
            ai::stream_translate(
                &ai_prefs,
                &api_key,
                &cleaned_text,
                target_language,
                &worker_cancel,
                &mut |event| {
                    let _ = tx.send_blocking(event);
                },
            );
        });

        self.translation.task = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                let mut should_stop = false;
                let updated = this.update(cx, |r, cx| {
                    let mut sync_text: Option<String> = None;
                    let Some(active) = r.translation.active.as_mut() else {
                        should_stop = true;
                        return;
                    };
                    if active.id != entry_id {
                        should_stop = true;
                        return;
                    }
                    match event {
                        StreamEvent::Delta(delta) => {
                            active.translated_text.push_str(&delta);
                            active.status = TranslationStatus::Streaming;
                        }
                        StreamEvent::Done => {
                            active.status = TranslationStatus::Done;
                            let finished_text = active.translated_text.clone();
                            sync_text = Some(finished_text.clone());
                            let snapshot = active.clone();
                            r.translation.cache.insert(cache_key.clone(), finished_text);
                            r.translation.record_history(&snapshot);
                            r.translation.task = None;
                            r.translation.cancel = None;
                            should_stop = true;
                        }
                        StreamEvent::Cancelled => {
                            active.status = TranslationStatus::Cancelled;
                            if !active.translated_text.is_empty() {
                                sync_text = Some(active.translated_text.clone());
                            }
                            r.translation.task = None;
                            r.translation.cancel = None;
                            should_stop = true;
                        }
                        StreamEvent::Error(err) => {
                            if r.translation
                                .cancel
                                .as_ref()
                                .is_some_and(|c| c.is_cancelled())
                            {
                                active.status = TranslationStatus::Cancelled;
                            } else {
                                active.status = TranslationStatus::Error(err);
                            }
                            if !active.translated_text.is_empty() {
                                sync_text = Some(active.translated_text.clone());
                            }
                            r.translation.task = None;
                            r.translation.cancel = None;
                            should_stop = true;
                        }
                    }
                    if let Some(text) = sync_text {
                        r.sync_translation_editor(&text, cx);
                    }
                    cx.notify();
                });
                if updated.is_err() || should_stop {
                    break;
                }
            }
            let _ = this.update(cx, |r, cx| {
                let mut partial = None;
                if let Some(active) = r.translation.active.as_mut()
                    && active.id == entry_id
                    && matches!(
                        active.status,
                        TranslationStatus::Loading | TranslationStatus::Streaming
                    )
                {
                    if task_cancel.is_cancelled() {
                        active.status = TranslationStatus::Cancelled;
                    } else {
                        active.status =
                            TranslationStatus::Error(tr("翻译连接意外中断，请重试。").into());
                    }
                    if !active.translated_text.is_empty() {
                        partial = Some(active.translated_text.clone());
                    }
                    r.translation.task = None;
                    r.translation.cancel = None;
                } else {
                    return;
                }
                if let Some(text) = partial {
                    r.sync_translation_editor(&text, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn reset_translation_for_document(&mut self, cx: &mut Context<Self>) {
        self.cancel_translation_request();
        self.translation.toolbar_at = None;
        self.translation.active = None;
        self.translation.history.clear();
        self.translation.sidebar_drag = None;
        self.translation.popup.reset();
        self.translation.scroll.set_offset(Point::default());
        self.sync_translation_editor("", cx);
        if matches!(self.translation.mode, DisplayMode::Popup(_)) {
            self.translation.mode = DisplayMode::Hidden;
        }
    }

    pub(super) fn cancel_translation_request(&mut self) {
        if let Some(cancel) = self.translation.cancel.take() {
            cancel.cancel();
        }
        self.translation.task = None;
        if let Some(active) = self.translation.active.as_mut()
            && matches!(
                active.status,
                TranslationStatus::Loading | TranslationStatus::Streaming
            )
        {
            active.status = TranslationStatus::Cancelled;
        }
    }

    fn sync_cancelled_translation_editor(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self
            .translation
            .active
            .as_ref()
            .filter(|e| e.status == TranslationStatus::Cancelled && !e.translated_text.is_empty())
            .map(|e| e.translated_text.clone())
        {
            self.sync_translation_editor(&text, cx);
        }
    }

    pub(super) fn close_translation(&mut self, cx: &mut Context<Self>) {
        self.cancel_translation_request();
        self.sync_cancelled_translation_editor(cx);
        self.translation.hide();
        cx.notify();
    }

    pub(super) fn close_translation_popup_if_open(&mut self, cx: &mut Context<Self>) -> bool {
        if matches!(self.translation.mode, DisplayMode::Popup(_)) {
            self.close_translation(cx);
            true
        } else {
            false
        }
    }

    fn reveal_translation_sidebar(&mut self) {
        self.translation.mode = DisplayMode::Sidebar;
        self.translation.expanded_in_split = self.reference.is_some() || self.split.is_some();
    }

    fn pin_translation_sidebar(&mut self, cx: &mut Context<Self>) {
        self.translation.toolbar_at = None;
        self.end_translation_drag(cx);
        self.reveal_translation_sidebar();
        cx.notify();
    }

    fn unpin_translation_popup(&mut self, window: &Window, cx: &mut Context<Self>) {
        let bounds = self.scroll.bounds();
        let anchor = if bounds.size.width > px(40.) && bounds.size.height > px(40.) {
            point(
                (bounds.right() - px(436.)).max(bounds.left() + px(12.)),
                bounds.top() + px(24.),
            )
        } else {
            let size = window.viewport_size();
            point((size.width - px(436.)).max(px(12.)), px(72.))
        };
        self.translation.sidebar_drag = None;
        self.translation.mode = DisplayMode::Popup(anchor);
        cx.notify();
    }

    fn foldable_translation_sidebar(&self, window: &Window) -> bool {
        self.translation_sidebar_open()
            && (self.reference.is_some() || self.split.is_some())
            && self.translation_sidebar_width(window) == 0.
    }

    pub(super) fn toggle_translation_sidebar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.count == 0 {
            return;
        }
        if self.foldable_translation_sidebar(window) {
            // The command and the tab bar toggle the same view. Folding a
            // live result must not cancel it like the panel's Close button.
            self.translation.expanded_in_split = !self.translation.expanded_in_split;
            if self.translation.expanded_in_split {
                self.dismiss_search_overlay(window);
            }
            window.focus(&self.focus);
            cx.notify();
        } else if matches!(self.translation.mode, DisplayMode::Sidebar) {
            self.close_translation(cx);
        } else {
            self.dismiss_search_overlay(window);
            self.sync_cancelled_translation_editor(cx);
            self.pin_translation_sidebar(cx);
        }
    }

    fn retranslate_active(
        &mut self,
        target: AiTargetLanguage,
        force_refresh: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(prev) = self.translation.active.clone() else {
            return;
        };
        let effective_ocr_engine = prev
            .source_region
            .and_then(|c| c.engine_override)
            .unwrap_or(self.prefs.ai.ocr_engine);
        if !prev.cleaned_text.trim().is_empty() {
            self.translation.next_id += 1;
            let next = TranslationEntry {
                id: self.translation.next_id,
                kind: prev.kind,
                ocr_engine: prev.ocr_engine,
                cleaned_text: prev.cleaned_text,
                truncated: prev.truncated,
                target_language: target,
                translated_text: String::new(),
                status: TranslationStatus::Loading,
                loading_message: None,
                anchor: prev.anchor,
                source_region: prev.source_region,
                source_png: prev.source_png,
                saved_as_note: false,
                copied_feedback: false,
                note_feedback: None,
                show_source: prev.show_source,
            };
            self.start_translation_entry(next, force_refresh, cx);
        } else if effective_ocr_engine == AiOcrEngine::AiVision
            && let Some(png) = prev.source_png
        {
            self.start_vision_entry(
                VisionRequest {
                    kind: prev.kind,
                    png,
                    target_language: target,
                    anchor: prev.anchor,
                    source_region: prev.source_region,
                },
                cx,
            );
        } else if let Some(capture) = prev.source_region {
            self.start_screenshot_task(
                capture,
                prev.kind == EntryKind::ScreenshotTranslate,
                Some(target),
                None,
                prev.anchor,
                cx,
            );
        }
    }

    fn translate_ocr_result(&mut self, cx: &mut Context<Self>) {
        let Some(prev) = self.translation.active.clone() else {
            return;
        };
        if prev.translated_text.trim().is_empty() {
            return;
        }
        let cleaned_full = clean_pdf_paragraph(&prev.translated_text);
        if cleaned_full.trim().is_empty() {
            return;
        }
        let (limited, truncated) = truncate_for_limit(&cleaned_full, MAX_TRANSLATE_CHARS);
        let cleaned_text = limited.to_owned();
        let target_language = resolve_target_language(self.prefs.ai.target_language, &cleaned_text);
        self.translation.next_id += 1;
        let next = TranslationEntry {
            id: self.translation.next_id,
            kind: EntryKind::ScreenshotTranslate,
            ocr_engine: prev.ocr_engine,
            cleaned_text,
            truncated,
            target_language,
            translated_text: String::new(),
            status: TranslationStatus::Loading,
            loading_message: None,
            anchor: prev.anchor,
            source_region: prev.source_region,
            source_png: prev.source_png,
            saved_as_note: false,
            copied_feedback: false,
            note_feedback: None,
            show_source: false,
        };
        self.start_translation_entry(next, false, cx);
    }

    fn copy_translation(&mut self, cx: &mut Context<Self>) {
        if let Some(active) = self.translation.active.as_mut()
            && !active.translated_text.is_empty()
        {
            let text = active.translated_text.clone();
            active.copied_feedback = true;
            let snapshot = active.clone();
            self.translation.record_history(&snapshot);
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.notify();
        }
    }

    fn save_translation_as_note(&mut self, cx: &mut Context<Self>) {
        let Some((anchor, text)) = self
            .translation
            .active
            .as_ref()
            .map(|e| (e.anchor, e.translated_text.clone()))
        else {
            return;
        };
        match self.add_note_at(anchor.page, anchor.x, anchor.y, text, cx) {
            Ok(()) => {
                if let Some(active) = self.translation.active.as_mut() {
                    active.saved_as_note = true;
                    let undo_key = self
                        .prefs
                        .shortcuts
                        .display_primary(crate::shortcuts::ShortcutAction::UndoAnnotation);
                    let page_num = anchor.page + 1;
                    let feedback = if undo_key.is_empty() {
                        crate::tr_format!(
                            "已存为第 {page_num} 页附注",
                            "Saved as note on page {page_num}"
                        )
                    } else {
                        crate::tr_format!(
                            "已存为第 {page_num} 页附注（{undo_key} 可撤销）",
                            "Saved as note on page {page_num} ({undo_key} to undo)"
                        )
                    };
                    active.note_feedback = Some((true, feedback));
                    let snapshot = active.clone();
                    self.translation.record_history(&snapshot);
                }
            }
            Err(err) => {
                if let Some(active) = self.translation.active.as_mut() {
                    active.note_feedback = Some((false, err));
                }
            }
        }
        cx.notify();
    }

    pub(super) fn translation_sidebar_open(&self) -> bool {
        matches!(self.translation.mode, DisplayMode::Sidebar) && !self.focus_mode && self.count > 0
    }

    pub(super) fn translation_sidebar_width(&self, window: &Window) -> f32 {
        if !self.translation_sidebar_open() {
            return 0.;
        }
        let desired = self
            .translation
            .sidebar_drag
            .as_ref()
            .map(|d| d.width)
            .or(self.prefs.ai.sidebar_width.map(f32::from))
            .unwrap_or(SIDEBAR_DEFAULT_WIDTH);
        self.sidebar_space(window)
            .translation_width(self.docked_sidebar_width(window), desired)
            .unwrap_or_default()
    }

    pub(super) fn resize_translation_sidebar(
        &mut self,
        pointer_x: Pixels,
        window: &Window,
        finished: bool,
        cx: &mut Context<Self>,
    ) {
        let space = self.sidebar_space(window);
        let navigation = self.docked_sidebar_width(window);
        let Some(drag) = self.translation.sidebar_drag.as_mut() else {
            return;
        };
        let desired = drag.initial_width + (drag.start_x - f32::from(pointer_x));
        let Some(width) = space.translation_width(navigation, desired) else {
            // A window resize turned the panel into an overlay during the drag.
            self.translation.sidebar_drag = None;
            cx.notify();
            return;
        };
        let width = width.round();
        if finished {
            let changed = width != drag.initial_width.round();
            self.translation.sidebar_drag = None;
            if changed {
                self.set_preference(cx, |p| p.ai.sidebar_width = Some(width as u16));
            }
            cx.notify();
        } else if drag.width != width {
            drag.width = width;
            cx.notify();
        }
    }

    fn translation_action_pill(
        id: &'static str,
        label: &'static str,
        primary: bool,
        enabled: bool,
        c: Colors,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .min_h(px(27.))
            .px(px(10.))
            .py(px(3.))
            .rounded(px(6.))
            .border_1()
            .border_color(if primary && enabled { c.accent } else { c.line })
            .bg(if primary && enabled {
                c.accent
            } else {
                c.panel
            })
            .text_size(gpui::rems(12. / 16.))
            .text_color(if primary && enabled {
                c.on_accent
            } else if enabled {
                c.ink
            } else {
                c.muted
            })
            .flex()
            .items_center()
            .justify_center()
            .when(!enabled, |d| d.opacity(0.55))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .tab_index(0)
                    .focus(move |s| s.border_color(if primary { c.on_accent } else { c.accent }))
                    .active(move |s| s.border_color(if primary { c.on_accent } else { c.accent }))
                    .hover(move |s| {
                        if primary {
                            s.border_color(c.on_accent.opacity(0.65))
                        } else {
                            s.bg(c.canvas)
                        }
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |r, _, w, cx| {
                        cx.stop_propagation();
                        click(r, w, cx);
                    }))
            })
            .child(tr(label))
    }

    pub(super) fn translation_toolbar(
        &self,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Anchored> {
        if !self.prefs.ai.selection_toolbar
            || self.selection.menu_at.is_some()
            || self.definition.is_some()
            || !self.has_selection()
        {
            return None;
        }
        let anchor = self.translation.toolbar_at?;
        let selected = self.selection.result.as_ref()?;
        let can_copy = selected.can_copy;
        let can_annotate = selected.can_annotate && self.can_annotate && !self.saving_annotations();
        let has_lookup = selected.lookup_term().is_some();

        // Place the tools outside the selected lines, including a backwards drag.
        let bounds = self.scroll.bounds();
        let project = |page: usize, y: f32| {
            let sheet = self.layout.sheets.get(page)?;
            Some(bounds.top() + self.scroll.offset().y + px(sheet.top + sheet.height * y))
        };
        let first = selected
            .pages
            .first()
            .and_then(|(p, runs)| project(*p, runs.first()?.band.top))
            .unwrap_or(anchor.y - px(10.));
        let last = selected
            .pages
            .last()
            .and_then(|(p, runs)| project(*p, runs.last()?.band.bottom))
            .unwrap_or(anchor.y + px(10.));
        let (above, y) = toolbar_edge(
            first,
            last,
            anchor.y,
            bounds.top(),
            bounds.bottom(),
            (window.rem_size() * 2. + px(16.)).max(px(48.)),
        );

        let bar = c
            .popup()
            .max_w(window.viewport_size().width - px(16.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(6.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(Self::translation_action_pill(
                "mini-ai-translate",
                "AI 翻译",
                true,
                true,
                c,
                move |r, _, cx| r.translate_selection_at(Some(anchor), cx),
                cx,
            ))
            .when(can_copy, |d| {
                d.child(Self::translation_action_pill(
                    "mini-copy",
                    "复制文本",
                    false,
                    true,
                    c,
                    |r, _, cx| {
                        r.copy_selection(cx);
                        r.hide_selection_toolbar();
                        cx.notify();
                    },
                    cx,
                ))
            })
            .when(can_copy && selected.text.contains(['\n', '\r']), |d| {
                d.child(Self::translation_action_pill(
                    "mini-smart-copy",
                    "智能复制",
                    false,
                    true,
                    c,
                    |r, _, cx| r.smart_copy_selection(cx),
                    cx,
                ))
            })
            .when(can_annotate, |d| {
                d.child(Self::translation_action_pill(
                    "mini-highlight",
                    "高亮",
                    false,
                    true,
                    c,
                    |r, _, cx| {
                        r.hide_selection_toolbar();
                        r.mark_selection(cx);
                    },
                    cx,
                ))
            })
            .when(has_lookup, |d| {
                d.child(Self::translation_action_pill(
                    "mini-lookup",
                    "查词",
                    false,
                    true,
                    c,
                    move |r, _, cx| {
                        r.hide_selection_toolbar();
                        if let Some(term) =
                            r.selection.result.as_ref().and_then(|s| s.lookup_term())
                        {
                            r.define_word(&term, anchor, cx);
                            cx.notify();
                        }
                    },
                    cx,
                ))
            });

        Some(
            anchored()
                .anchor(if above {
                    Corner::BottomLeft
                } else {
                    Corner::TopLeft
                })
                .position(point(anchor.x, y))
                .snap_to_window_with_margin(px(6.))
                .child(bar),
        )
    }

    fn retry_translation(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(entry) = self.translation.active.as_ref() {
            self.retranslate_active(entry.target_language, true, cx);
        }
    }

    fn translation_panel_content(
        &self,
        layout: PanelLayout,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let is_sidebar = !matches!(layout, PanelLayout::Popup(_));
        let compact = matches!(layout, PanelLayout::ShortSidebar { .. });
        let entry = self.translation.active.as_ref();
        let active_target = entry.map(|e| e.target_language);
        let retry = entry.and_then(|e| {
            retry_location(
                &e.status,
                !e.cleaned_text.is_empty() || e.source_png.is_some() || e.source_region.is_some(),
            )
        });
        let is_busy = entry.is_some_and(|e| {
            matches!(
                e.status,
                TranslationStatus::Loading | TranslationStatus::Streaming
            )
        });

        let panel_title = match entry.map(|e| e.kind) {
            Some(EntryKind::ScreenshotOcr) => tr("截图识别"),
            Some(EntryKind::ScreenshotTranslate) => tr("截图翻译"),
            _ => tr("AI 翻译"),
        };
        let panel_icon = match entry.map(|e| e.kind) {
            Some(EntryKind::ScreenshotOcr | EntryKind::ScreenshotTranslate) => "\u{e722}",
            _ => "\u{e8c1}",
        };

        let mut header_left = div()
            .flex()
            .when(!compact, |d| d.flex_wrap())
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .child(
                div()
                    .id("ai-entry-kind")
                    .flex_none()
                    .child(header::symbol(panel_icon, 13., c.accent))
                    .when(compact, |d| {
                        d.tooltip(move |_, cx| {
                            cx.new(|_| tabs::HeaderTip(panel_title.into(), c)).into()
                        })
                    }),
            )
            .when(!compact || entry.is_none(), |d| {
                d.child(
                    div()
                        .text_size(gpui::rems(13. / 16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(panel_title),
                )
            });
        if let Some(entry) = entry
            && let Some(engine) = entry.ocr_engine
        {
            let switchable = !is_busy && entry.source_region.is_some();
            let (name, short_name) = match engine {
                AiOcrEngine::WindowsLocal => (tr("本地 OCR"), "OCR"),
                AiOcrEngine::AiVision => (tr("AI 视觉"), "AI"),
            };
            let next_engine = match engine {
                AiOcrEngine::WindowsLocal => AiOcrEngine::AiVision,
                AiOcrEngine::AiVision => AiOcrEngine::WindowsLocal,
            };
            let tip = match next_engine {
                AiOcrEngine::AiVision => tr("点击切换为 AI 视觉模型重试"),
                AiOcrEngine::WindowsLocal => tr("点击切换为 Windows 本地 OCR 重试"),
            };
            header_left = header_left.child(
                div()
                    .id("ai-ocr-engine-badge")
                    .flex_none()
                    .min_h(px(21.))
                    .line_height(relative(1.35))
                    .px(px(5.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(c.line)
                    .bg(c.panel)
                    .text_size(gpui::rems(10.5 / 16.))
                    .text_color(c.muted)
                    .flex()
                    .items_center()
                    .cursor(CursorStyle::Arrow)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .when(switchable || compact, |d| {
                        let tip = if switchable { tip } else { name };
                        d.tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(tip.into(), c)).into())
                    })
                    .when(switchable, |d| {
                        d.cursor_pointer()
                            .tab_index(0)
                            .focus(move |s| s.border_color(c.accent).text_color(c.ink))
                            .hover(move |s| s.border_color(c.accent).text_color(c.ink))
                            .on_click(cx.listener(move |r, _, _, cx| {
                                if let Some(prev) = r.translation.active.clone()
                                    && let Some(mut capture) = prev.source_region
                                {
                                    capture.engine_override = Some(next_engine);
                                    r.start_screenshot_task(
                                        capture,
                                        prev.kind == EntryKind::ScreenshotTranslate,
                                        Some(prev.target_language),
                                        None,
                                        prev.anchor,
                                        cx,
                                    );
                                }
                            }))
                    })
                    .child(if compact { short_name } else { name }),
            );
        }

        let mut header = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .when(!compact, |d| d.flex_wrap().px(px(12.)).py(px(8.)))
            .when(compact, |d| d.h(px(PanelLayout::ROW)).px(px(8.)))
            .bg(c.chrome)
            .border_b_1()
            .border_color(c.line)
            .when(!is_sidebar, |d| self.movable_translation_header(d, cx))
            .child(header_left);

        let mut header_right = div()
            .flex()
            .items_center()
            .ml_auto()
            .gap(px(4.))
            .flex_none()
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if let Some(entry) = entry.filter(|e| {
            e.kind != EntryKind::ScreenshotOcr
                && (!e.cleaned_text.is_empty()
                    || e.source_png.is_some()
                    || e.source_region.is_some())
        }) {
            let can_retry_same = matches!(
                entry.status,
                TranslationStatus::Error(_)
                    | TranslationStatus::Cancelled
                    | TranslationStatus::Unconfigured
            );
            for (id, label, lang) in [
                ("ai-lang-zh", "中文", AiTargetLanguage::ZhCn),
                ("ai-lang-en", "EN", AiTargetLanguage::En),
            ] {
                let selected = active_target == Some(lang);
                let clickable = !selected || can_retry_same;
                header_right = header_right.child(
                    div()
                        .id(id)
                        .min_h(px(24.))
                        .px(px(if compact { 5. } else { 7. }))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if selected { c.accent } else { c.line })
                        .bg(if selected {
                            c.selection_background(0.14)
                        } else {
                            c.panel
                        })
                        .text_size(gpui::rems(11. / 16.))
                        .text_color(if selected {
                            c.accent_on_selection()
                        } else {
                            c.muted
                        })
                        .flex()
                        .items_center()
                        .when(clickable, |d| {
                            d.tab_index(0)
                                .focus(move |s| s.border_color(c.accent).text_color(c.ink))
                                .cursor_pointer()
                                .hover(move |s| s.border_color(c.accent))
                                .on_click(cx.listener(move |r, _, _, cx| {
                                    r.retranslate_active(lang, false, cx);
                                }))
                        })
                        .child(if lang == AiTargetLanguage::ZhCn {
                            tr(label)
                        } else {
                            label
                        }),
                );
            }
        }

        if is_sidebar {
            if entry.is_some() {
                header_right = header_right.child(self.header_button(
                    ("ai-unpin", "\u{e8a7}", tr("取消固定，切回浮窗")),
                    None,
                    false,
                    c,
                    |r, w, cx| r.unpin_translation_popup(w, cx),
                    cx,
                ));
            }
        } else {
            header_right = header_right.child(self.header_button(
                ("ai-pin", "\u{e718}", tr("固定到右侧栏")),
                None,
                false,
                c,
                |r, _, cx| r.pin_translation_sidebar(cx),
                cx,
            ));
        }

        header_right = header_right.child(self.header_button(
            ("ai-close", "\u{e711}", tr("关闭翻译")),
            None,
            false,
            c,
            |r, _, cx| r.close_translation(cx),
            cx,
        ));
        header = header.child(header_right);

        // The result editor can fill spare height. Keep the whole column
        // scrollable when expanded source text, errors or history need it.
        let mut body = div()
            .id("translation-body")
            .map(|d| match layout {
                PanelLayout::Popup(h) => d.p(px(14.)).max_h(h),
                PanelLayout::Sidebar => d.p(px(14.)),
                PanelLayout::ShortSidebar { .. } => d.px(px(12.)).py(px(PanelLayout::INSET)),
            })
            .flex()
            .flex_col()
            .gap(px(if compact { 4. } else { 10. }));

        if let Some(entry) = entry {
            let mut source = Vec::new();
            if entry.truncated {
                source.push(
                    div()
                        .flex_none()
                        .px_2()
                        .py_1()
                        .rounded(px(4.))
                        .bg(c.panel)
                        .border_1()
                        .border_color(c.line)
                        .text_xs()
                        .text_color(c.muted)
                        .child(crate::tr_format!(
                            "所选文本较长，已截取前 {} 字进行翻译。",
                            "Selection exceeded the limit; translated the first {} characters.",
                            MAX_TRANSLATE_CHARS
                        )),
                );
            }

            if entry.kind != EntryKind::ScreenshotOcr && !entry.cleaned_text.is_empty() {
                let show_source = entry.show_source;
                source.push(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .id("ai-toggle-source")
                                .tab_index(0)
                                .focus(move |s| s.text_color(c.accent).underline())
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_xs()
                                .text_color(c.muted)
                                .cursor_pointer()
                                .hover(move |s| s.text_color(c.ink))
                                .on_click(cx.listener(|r, _, _, cx| {
                                    if let Some(active) = r.translation.active.as_mut() {
                                        active.show_source = !active.show_source;
                                        cx.notify();
                                    }
                                }))
                                .child(if show_source {
                                    tr("▾ 收起原文")
                                } else if entry.kind == EntryKind::ScreenshotTranslate {
                                    tr("▸ 查看识别原文")
                                } else {
                                    tr("▸ 查看清洗后原文")
                                }),
                        )
                        .when(show_source, |d| {
                            d.child(
                                div()
                                    .id("ai-source-scroll")
                                    .when(is_sidebar, |d| d.max_h(px(180.)).overflow_y_scroll())
                                    .p_2()
                                    .rounded(px(4.))
                                    .bg(c.panel)
                                    .border_1()
                                    .border_color(c.line)
                                    .text_xs()
                                    .text_color(c.muted)
                                    .child(entry.cleaned_text.clone()),
                            )
                        }),
                );
            }

            if !compact {
                body = body.children(source.drain(..));
            }
            match &entry.status {
                TranslationStatus::Unconfigured => {
                    body = body.child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(crate::typography::BODY)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.ink)
                                    .child(tr("尚未配置 AI 服务")),
                            )
                            .child(
                                div()
                                    .text_size(crate::typography::LABEL)
                                    .line_height(relative(1.4))
                                    .text_color(c.muted)
                                    .child(tr("请在「AI 与翻译」中填写服务地址、密钥和模型。")),
                            ),
                    );
                }
                TranslationStatus::Loading => {
                    body = body.child(
                        div()
                            .flex_none()
                            .text_size(crate::typography::BODY)
                            .text_color(c.muted)
                            .child(
                                entry
                                    .loading_message
                                    .clone()
                                    .unwrap_or_else(|| tr("正在请求 AI 生成译文…").into()),
                            ),
                    );
                }
                TranslationStatus::Streaming => {
                    body = body
                        .child(
                            div()
                                .flex_none()
                                .text_size(crate::typography::CAPTION)
                                .text_color(c.muted)
                                .child(tr("正在流式输出…")),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(crate::typography::BODY)
                                .text_color(c.ink)
                                .child(entry.translated_text.clone()),
                        );
                }
                TranslationStatus::Done => {
                    body = body.child(self.result_editor_box(
                        &entry.translated_text,
                        layout,
                        c,
                        window,
                        cx,
                    ));
                }
                TranslationStatus::Cancelled | TranslationStatus::Error(_) => {
                    if !entry.translated_text.is_empty() {
                        body = body.child(self.result_editor_box(
                            &entry.translated_text,
                            layout,
                            c,
                            window,
                            cx,
                        ));
                    }
                    let (notice, show_settings) =
                        if let TranslationStatus::Error(err) = &entry.status {
                            (err.clone(), true)
                        } else {
                            let cancelled = if entry.kind == EntryKind::ScreenshotOcr {
                                tr("已取消本次识别。")
                            } else {
                                tr("已取消本次翻译。")
                            };
                            (cancelled.into(), false)
                        };
                    body = body.child(
                        div()
                            .flex_none()
                            .rounded(px(5.))
                            .bg(c.panel)
                            .border_1()
                            .border_color(c.line)
                            .flex()
                            .flex_col()
                            .when(!compact, |d| d.p_2().gap_2())
                            .when(compact, |d| d.px(px(8.)).py(px(4.)).gap(px(4.)))
                            .child(
                                div()
                                    .text_size(crate::typography::LABEL)
                                    .line_height(relative(1.38))
                                    .text_color(c.ink)
                                    .child(notice),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .when(compact, |d| d.gap(px(6.)).line_height(relative(1.15)))
                                    .when(retry == Some(RetryLocation::Inline), |row| {
                                        row.child(Self::translation_action_pill(
                                            "ai-retry-err",
                                            "重试",
                                            true,
                                            true,
                                            c,
                                            Self::retry_translation,
                                            cx,
                                        ))
                                    })
                                    .when(show_settings, |d| {
                                        d.child(Self::translation_action_pill(
                                            "ai-err-settings",
                                            "检查设置",
                                            false,
                                            true,
                                            c,
                                            |r, _, cx| {
                                                r.open_settings(
                                                    Some(crate::settings_ui::AI_SECTION),
                                                    cx,
                                                );
                                            },
                                            cx,
                                        ))
                                    }),
                            ),
                    );
                }
            }

            // In a short pane, keep source controls below the result so a
            // collapsed source, warning or long original cannot displace it.
            body = body.children(source);
            if let Some((ok, msg)) = &entry.note_feedback {
                body = body.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(if *ok { c.accent } else { c.ink })
                        .child(msg.clone()),
                );
            }
        } else {
            body = body.child(
                div()
                    .when(!compact, |d| d.py_6())
                    .text_sm()
                    .text_color(c.muted)
                    .child(tr("在文档中选中段落并点击「AI 翻译」，译文会显示在此处。")),
            );
        }

        if is_sidebar && self.translation.history.len() > 1 {
            let active_id = entry.map(|e| e.id);
            let mut strip = div()
                .flex_none()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(5.))
                .pt(px(9.))
                .border_t_1()
                .border_color(c.line)
                .bg(c.panel)
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(c.muted)
                        .child(tr("记录:")),
                );
            for (idx, item) in self.translation.history.iter().enumerate() {
                let selected = active_id == Some(item.id);
                let mut item_clone = item.clone();
                item_clone.copied_feedback = false;
                let source_for_tip = if !item.cleaned_text.trim().is_empty() {
                    &item.cleaned_text
                } else {
                    &item.translated_text
                };
                let prefix = match item.kind {
                    EntryKind::ScreenshotOcr => "[OCR] ",
                    EntryKind::ScreenshotTranslate => {
                        if crate::i18n::language().is_english() {
                            "[Img] "
                        } else {
                            "[图译] "
                        }
                    }
                    EntryKind::SelectionTranslate => "",
                };
                let preview = format!("{prefix}{}", history_preview(source_for_tip));
                strip = strip.child(
                    div()
                        .id(("ai-hist", idx))
                        .flex_none()
                        .tab_index(0)
                        .focus(move |d| d.border_color(c.accent).underline())
                        .hover(move |d| d.bg(c.selected).text_color(c.ink))
                        .min_h(px(23.))
                        .line_height(relative(1.35))
                        .px(px(6.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if selected { c.accent } else { c.line })
                        .bg(if selected {
                            c.selection_background(0.14)
                        } else {
                            c.paper
                        })
                        .text_size(gpui::rems(11. / 16.))
                        .text_color(if selected {
                            c.accent_on_selection()
                        } else {
                            c.muted
                        })
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_click(cx.listener(move |r, _, _, cx| {
                            r.cancel_translation_request();
                            let text = item_clone.translated_text.clone();
                            r.translation.active = Some(item_clone.clone());
                            r.sync_translation_editor(&text, cx);
                            r.translation.scroll.set_offset(Point::default());
                            cx.notify();
                        }))
                        .tooltip(move |_, cx| {
                            cx.new(|_| tabs::HeaderTip(preview.clone(), c)).into()
                        })
                        .child(format!("#{}", idx + 1)),
                );
            }
            body = body.child(strip);
        }

        let body = if is_sidebar {
            ScrollBar::panel(
                "translation-scrollbar",
                &self.translation.scroll,
                c.muted,
                body,
            )
            .into_any_element()
        } else {
            ScrollBar::auto_height(
                "translation-scrollbar",
                &self.translation.scroll,
                c.muted,
                body,
            )
            .into_any_element()
        };
        let mut container = div()
            .flex()
            .flex_col()
            .w_full()
            .when(is_sidebar, |d| d.h_full())
            .min_h_0()
            .child(header)
            .child(body);

        if let Some(entry) = entry {
            let has_text = !entry.translated_text.trim().is_empty();
            let is_ocr = entry.kind == EntryKind::ScreenshotOcr;
            let can_save_note = has_text && !is_busy && !entry.saved_as_note;
            let can_retry = retry == Some(RetryLocation::Footer);

            let needs_setup = matches!(entry.status, TranslationStatus::Unconfigured);
            if has_text || can_retry || needs_setup || is_busy {
                let copy_label = if entry.copied_feedback {
                    "已复制"
                } else if is_ocr {
                    "复制文字"
                } else {
                    "复制译文"
                };
                let footer = div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .when(!compact, |d| d.flex_wrap().px(px(12.)).py(px(7.)))
                    .when(compact, |d| {
                        d.h(px(PanelLayout::ROW))
                            .px(px(8.))
                            .line_height(relative(1.15))
                    })
                    .bg(c.panel)
                    .when(!is_sidebar, |d| d.rounded_b(px(9.)))
                    .border_t_1()
                    .border_color(c.line)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .when(has_text, |row| {
                                if is_sidebar {
                                    let glyph = if entry.copied_feedback {
                                        "\u{e73e}"
                                    } else {
                                        "\u{e8c8}"
                                    };
                                    row.child(self.header_button(
                                        ("ai-copy-result", glyph, tr(copy_label)),
                                        None,
                                        entry.copied_feedback,
                                        c,
                                        |r, _, cx| r.copy_translation(cx),
                                        cx,
                                    ))
                                } else {
                                    row.child(Self::translation_action_pill(
                                        "ai-copy-result",
                                        copy_label,
                                        false,
                                        true,
                                        c,
                                        |r, _, cx| r.copy_translation(cx),
                                        cx,
                                    ))
                                }
                            })
                            .when(is_ocr && has_text && !is_busy, |row| {
                                if compact {
                                    return row.child(self.header_button(
                                        ("ocr-translate-now", "\u{e8f2}", tr("AI 翻译")),
                                        None,
                                        false,
                                        c,
                                        |r, _, cx| r.translate_ocr_result(cx),
                                        cx,
                                    ));
                                }
                                row.child(Self::translation_action_pill(
                                    "ocr-translate-now",
                                    "AI 翻译",
                                    true,
                                    true,
                                    c,
                                    |r, _, cx| r.translate_ocr_result(cx),
                                    cx,
                                ))
                            })
                            .when(can_retry, |row| {
                                row.child(self.header_button(
                                    (
                                        "ai-retranslate",
                                        "\u{e72c}",
                                        if is_ocr {
                                            tr("重新识别")
                                        } else {
                                            tr("重新翻译")
                                        },
                                    ),
                                    None,
                                    false,
                                    c,
                                    Self::retry_translation,
                                    cx,
                                ))
                            }),
                    )
                    // Cancellation stays visible even when the reply is many pages long.
                    .when(is_busy, |row| {
                        row.child(Self::translation_action_pill(
                            "ai-cancel-request",
                            if matches!(entry.status, TranslationStatus::Streaming) {
                                "停止"
                            } else {
                                "取消"
                            },
                            false,
                            true,
                            c,
                            |r, _, cx| {
                                r.cancel_translation_request();
                                r.sync_cancelled_translation_editor(cx);
                                cx.notify();
                            },
                            cx,
                        ))
                    })
                    // Keep setup reachable when the source or error text scrolls.
                    .when(needs_setup, |row| {
                        row.child(Self::translation_action_pill(
                            "ai-open-settings",
                            "前往设置",
                            true,
                            true,
                            c,
                            |r, _, cx| r.open_settings(Some(crate::settings_ui::AI_SECTION), cx),
                            cx,
                        ))
                    })
                    .when(has_text && !is_busy, |row| {
                        if is_sidebar && is_ocr && can_save_note {
                            return row.child(self.header_button(
                                ("ai-save-note", "\u{e70b}", tr("存为附注")),
                                None,
                                false,
                                c,
                                |r, _, cx| r.save_translation_as_note(cx),
                                cx,
                            ));
                        }
                        row.child(Self::translation_action_pill(
                            "ai-save-note",
                            if entry.saved_as_note {
                                "已存为附注"
                            } else {
                                "存为附注"
                            },
                            !entry.saved_as_note && !is_ocr,
                            can_save_note,
                            c,
                            |r, _, cx| r.save_translation_as_note(cx),
                            cx,
                        ))
                    });
                container = container.child(footer);
            }
        }

        container
    }

    fn result_editor_box(
        &self,
        text: &str,
        layout: PanelLayout,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let focused = self.translation.editor.focus_handle(cx).is_focused(window);
        let box_div = div()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .pl_2()
            .py(px(2.))
            .bg(c.paper)
            .border_l_2()
            .border_color(if focused { c.accent } else { c.line })
            .text_sm()
            .text_color(c.ink)
            .child(self.translation.editor.clone());
        match layout {
            PanelLayout::Sidebar => box_div.flex_1().min_h(px(PanelLayout::EDITOR_MIN)),
            PanelLayout::ShortSidebar { editor_min } => box_div.flex_1().min_h(editor_min),
            PanelLayout::Popup(h) => {
                let max_h = (f32::from(h) - 52.).max(92.);
                box_div.h(px(estimate_popup_editor_height(text, max_h)))
            }
        }
    }

    pub(super) fn translation_popup(
        &self,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Anchored> {
        let DisplayMode::Popup(anchor) = self.translation.mode else {
            return None;
        };
        let active = self.translation.active.as_ref()?;
        let is_busy = matches!(
            active.status,
            TranslationStatus::Loading | TranslationStatus::Streaming
        );
        let view = window.viewport_size();
        let title = px(self.title_bar_height());
        let width = (window.rem_size() * 19.)
            .clamp(px(420.), px(510.))
            .min((view.width - px(16.)).max(px(220.)));
        let max_h = (view.height - title - popup::MARGIN * 2.).clamp(px(160.), px(390.));
        let body_max_h = (max_h - px(96.)).max(px(64.));
        let popup = c
            .popup()
            .w(width)
            .max_h(max_h)
            .overflow_hidden()
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(cx.listener(move |r, _, _, cx| {
                if !is_busy {
                    r.close_translation(cx);
                }
            }))
            .child(self.translation_panel_content(PanelLayout::Popup(body_max_h), c, window, cx));

        Some(self.translation.popup.place(anchor, view, title, popup))
    }

    pub(super) fn split_translation_button(
        &self,
        window: &Window,
        c: Colors,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        if self.snapshot.is_some() || !self.foldable_translation_sidebar(window) {
            return None;
        }
        let expanded = self.translation.expanded_in_split;
        let tip = if expanded {
            tr("收起翻译侧栏")
        } else {
            tr("展开翻译侧栏")
        };
        Some(
            self.header_button(
                ("split-translation", "\u{e8c1}", tip),
                None,
                expanded,
                c,
                Self::toggle_translation_sidebar,
                cx,
            )
            .size(px(26.)),
        )
    }

    pub(super) fn translation_sidebar(
        &self,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !self.translation_sidebar_open() {
            return None;
        }
        let dock_width = self.translation_sidebar_width(window);
        let docked = dock_width > 0.;
        // An overlay would cover the capture controls. Keep the pinned session
        // and its contents intact so cancelling the capture brings it back.
        if !docked && self.snapshot.is_some() {
            return None;
        }
        // Keep the right pane readable when opening a comparison with a
        // translation already pinned. A new request reveals the result directly.
        let top = if docked {
            0.
        } else {
            self.reference_toolbar_height(window) + self.companion_toolbar_height(window, cx)
        };
        if top > 0. && !self.translation.expanded_in_split {
            return None;
        }
        let width = if docked {
            dock_width
        } else {
            (f32::from(window.viewport_size().width) - 24.).clamp(240., 360.)
        };

        let height = f32::from(window.viewport_size().height) - self.chrome_height() - top;
        let layout = PanelLayout::sidebar(height, f32::from(window.rem_size()));
        let divider = div()
            .id("translation-sidebar-divider")
            .w(px(5.))
            .h_full()
            .flex_none()
            .group("translation-divider")
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(1.))
                    .h_full()
                    .bg(c.line)
                    .when(docked && self.translation.sidebar_drag.is_some(), |d| {
                        d.bg(c.accent)
                    })
                    .when(docked, |d| {
                        d.group_hover("translation-divider", |d| d.bg(c.accent))
                    }),
            )
            .when(docked, |d| {
                d.cursor(CursorStyle::ResizeLeftRight).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |r, e: &MouseDownEvent, w, cx| {
                        r.translation.sidebar_drag = Some(SidebarResize {
                            initial_width: width,
                            start_x: f32::from(e.position.x),
                            width,
                        });
                        w.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
            });

        let panel = div()
            .w(px(width))
            .when(docked, |d| d.h_full())
            .flex_none()
            .flex()
            .flex_row()
            .bg(c.paper)
            .when(!docked, |d| {
                d.absolute()
                    .right_0()
                    .top(px(top))
                    .bottom_0()
                    .shadow_md()
                    .occlude()
            })
            .child(divider)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.translation_panel_content(layout, c, window, cx)),
            );
        Some(panel)
    }
}

fn toolbar_edge(
    first: Pixels,
    last: Pixels,
    pointer: Pixels,
    top: Pixels,
    bottom: Pixels,
    needed: Pixels,
) -> (bool, Pixels) {
    let gap = px(6.);
    let start = first.min(last);
    let end = last.max(first);
    if start - top >= needed {
        (true, start - gap)
    } else if bottom - end >= needed {
        (false, end + gap)
    } else if pointer - top >= needed {
        (true, pointer - px(16.))
    } else {
        (false, pointer + px(16.))
    }
}

fn estimate_popup_editor_height(text: &str, max_h: f32) -> f32 {
    let estimated_lines = text
        .lines()
        .map(|line| {
            let units: usize = line
                .chars()
                .map(|ch| if ch.is_ascii() { 1 } else { 2 })
                .sum();
            units.div_ceil(46).max(1)
        })
        .sum::<usize>()
        .max(3);
    (estimated_lines as f32 * 21. + 16.).clamp(76., max_h.max(76.))
}

fn history_preview(text: &str) -> String {
    let mut out = String::new();
    for (count, ch) in text
        .split_whitespace()
        .flat_map(|w| w.chars().chain(Some(' ')))
        .enumerate()
    {
        if count >= 36 {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        RetryLocation, TranslationStatus, estimate_popup_editor_height, retry_location,
        toolbar_edge,
    };
    use gpui::px;

    #[test]
    fn split_translation_reserves_readable_lines_above_the_footer_with_find_open() {
        use super::PanelLayout;
        use crate::ui::{footer, header, reference::ToolbarLayout, search, tabs};

        for points in [8., 10., 16.] {
            let rem = points * (96. / 72.) * (16. / 13.);
            // FindInput uses text_sm in the result editor, plus 2 px on each edge.
            let line = (rem * 0.875_f32 * 1.35).max(21.);
            for pane in [240., 280., 360.] {
                let toolbar = ToolbarLayout::for_width(pane - 1., rem, 4).height();
                for find in [0., search::BAR_HEIGHT] {
                    let chrome = header::HEIGHT + tabs::BAR_HEIGHT + footer::HEIGHT + find;
                    let height = 400. - chrome - toolbar;
                    let PanelLayout::ShortSidebar { editor_min } =
                        PanelLayout::sidebar(height, rem)
                    else {
                        panic!("Expected short layout at {height} px");
                    };
                    assert!(editor_min >= px(line * 2. + 4.));
                    assert!(
                        f32::from(editor_min) + 2. * (PanelLayout::ROW + PanelLayout::INSET)
                            <= height
                    );
                    assert_eq!(
                        PanelLayout::sidebar(760. - chrome - toolbar, rem),
                        PanelLayout::Sidebar
                    );
                }
            }
        }
    }

    #[test]
    fn failed_requests_offer_one_retry_next_to_the_error() {
        use TranslationStatus::*;
        let error = Error("HTTP 429".into());
        assert_eq!(retry_location(&error, true), Some(RetryLocation::Inline));
        for status in [Loading, Streaming] {
            assert_eq!(retry_location(&status, true), None);
        }
        assert_eq!(
            retry_location(&Cancelled, true),
            Some(RetryLocation::Inline)
        );
        for status in [Done, Unconfigured] {
            assert_eq!(retry_location(&status, true), Some(RetryLocation::Footer));
        }
        for status in [Done, Cancelled, Unconfigured, error] {
            assert_eq!(retry_location(&status, false), None);
        }
    }

    #[test]
    fn selection_tools_clear_lines_in_either_drag_direction() {
        let edge = |a, b, focus| toolbar_edge(px(a), px(b), px(focus), px(74.), px(368.), px(56.));
        for (a, b) in [(180., 252.), (252., 180.)] {
            assert_eq!(edge(a, b, b), (true, px(174.)));
        }
        assert_eq!(edge(85., 124., 85.), (false, px(130.)));
        assert_eq!(edge(-540., 340., 340.), (true, px(324.)));
        assert_eq!(edge(96., 900., 96.), (false, px(112.)));
    }

    #[test]
    fn popup_editor_height_weights_wide_cjk_characters_higher() {
        let ascii = "a".repeat(120);
        let cjk = "中".repeat(120);
        assert!(
            estimate_popup_editor_height(&cjk, 240.) > estimate_popup_editor_height(&ascii, 240.)
        );
    }
}
