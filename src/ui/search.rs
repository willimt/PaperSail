use super::{
    Colors, Reader,
    viewport::{Layout, ViewMode},
};
use crate::i18n::tr;
use crate::session::ReadingPosition;
use crate::{
    find_input::{FindInput, QueryChanged},
    pdf::{MAX_SEARCH_HITS, SearchHit, SearchOptions, SearchRect, selection::TextSelection},
};
use gpui::{prelude::*, *};
use order::SearchOrder;
use std::time::{Duration, Instant};
mod order;
mod results;
pub(super) use results::preview::line as preview_line;

pub(super) const BAR_HEIGHT: f32 = 42.;
pub(super) const RESULTS_WIDTH: f32 = 264.;

fn compact_filters(width: Pixels, rem: Pixels) -> bool {
    // Leave room for the query, navigation, and a full match counter before
    // expanding the two filter buttons from their short labels.
    width < px(380.) + rem * 15.
}

fn selected_query(selection: &TextSelection) -> Option<String> {
    // A query is editable and copyable. Respect the same permission as Ctrl+C
    // and don't silently replace the previous query with a clipped paragraph.
    let text = &selection.text;
    if !selection.can_copy || text.chars().take(257).count() > 256 || text.contains('\0') {
        return None;
    }
    let query = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!query.is_empty()).then_some(query)
}

pub(super) fn paint_hit(
    bounds: Bounds<Pixels>,
    rect: SearchRect,
    active: bool,
    window: &mut Window,
) {
    let area = Bounds::from_corners(
        point(
            bounds.left() + bounds.size.width * rect.left,
            bounds.top() + bounds.size.height * rect.top,
        ),
        point(
            bounds.left() + bounds.size.width * rect.right,
            bounds.top() + bounds.size.height * rect.bottom,
        ),
    );
    if active {
        window.paint_quad(quad(
            area,
            px(1.),
            rgba(0xf39a257a),
            px(1.),
            rgb(0xb36616),
            BorderStyle::Solid,
        ));
    } else {
        window.paint_quad(fill(area, rgba(0xf7d44b66)));
    }
}

struct PendingStep {
    backwards: bool,
    interaction: u64,
    scroll: Point<Pixels>,
}

pub(super) struct SearchState {
    pub(super) input: Entity<FindInput>,
    pub(super) visible: bool,
    pub(super) hits: Vec<(usize, SearchHit)>,
    pub(super) results_open: bool,
    options: SearchOptions,
    results_scroll: UniformListScrollHandle,
    order: SearchOrder,
    pub(super) selected: usize,
    pending_step: Option<PendingStep>,
    pub(super) pending_reveal: Option<(usize, SearchRect)>,
    selection_hint: Option<(usize, SearchRect)>,
    last_jump: Option<u64>,
    pub(super) generation: u64,
    scanned: usize,
    skipped: usize,
    limited: bool,
    running: bool,
    error: Option<&'static str>,
    task: Option<Task<()>>,
}

impl SearchState {
    pub(super) fn new(cx: &mut Context<Reader>) -> Self {
        let input = cx.new(FindInput::new);
        cx.subscribe(&input, |reader, _, _: &QueryChanged, cx| {
            if reader.search.visible {
                reader.start_search(cx);
            }
        })
        .detach();
        Self {
            input,
            visible: false,
            hits: Vec::new(),
            results_open: false,
            options: SearchOptions::default(),
            results_scroll: UniformListScrollHandle::new(),
            order: SearchOrder::default(),
            selected: 0,
            pending_step: None,
            pending_reveal: None,
            selection_hint: None,
            last_jump: None,
            generation: 0,
            scanned: 0,
            skipped: 0,
            limited: false,
            running: false,
            error: None,
            task: None,
        }
    }

    fn reset(&mut self) {
        self.task = None;
        self.generation += 1;
        self.pending_reveal = None;
        self.hits.clear();
        self.selected = 0;
        self.pending_step = None;
        self.results_scroll = UniformListScrollHandle::new();
        self.scanned = 0;
        self.skipped = 0;
        self.limited = false;
        self.running = false;
        self.error = None;
    }

    fn show_selected_row(&self) {
        if self.results_open && !self.hits.is_empty() {
            self.results_scroll.scroll_to_item(
                self.order.row(self.selected, self.hits.len()),
                ScrollStrategy::Center,
            );
        }
    }

    fn status(&self, count: usize, compact: bool) -> String {
        if let Some(error) = self.error {
            return tr(if compact { "查找失败" } else { error }).into();
        }
        let mut text = if self.hits.is_empty() {
            if self.running && compact {
                tr("查找中…").into()
            } else if self.running {
                crate::tr_format!(
                    "正在查找  {} / {} 页",
                    "Searching pages: {} / {}",
                    self.scanned,
                    count
                )
            } else if self.scanned > 0 && self.skipped == self.scanned {
                return tr(if compact {
                    "查找失败"
                } else {
                    "所有页面均未能完成查找"
                })
                .into();
            } else if self.scanned > 0 {
                tr("未找到匹配项").to_owned()
            } else {
                String::new()
            }
        } else {
            let suffix = if self.limited { "+" } else { "" };
            let separator = if compact { "/" } else { " / " };
            let mut hits = format!(
                "{}{separator}{}{suffix}",
                self.order.row(self.selected, self.hits.len()) + 1,
                self.hits.len()
            );
            if self.running {
                hits.push_str(if compact { "…" } else { tr(" · 查找中") });
            }
            hits
        };
        if self.skipped > 0 {
            if compact {
                text.push_str(" !");
            } else {
                text.push_str(&crate::tr_format!(
                    " · {} 页未查找",
                    " · Pages skipped: {}",
                    self.skipped
                ));
            }
        }
        text
    }
}

// Use the actual sheet once auto-crop has expanded it for an OCR hit.
// A hit in a previously hidden margin could otherwise anchor to the next page.
fn align_hit(
    layout: &Layout,
    viewport: Size<f32>,
    position: &mut ReadingPosition,
    page: usize,
    rect: SearchRect,
) {
    let Some(sheet) = layout.sheets.get(page) else {
        return;
    };
    let y = (sheet.top + rect.top * sheet.height - viewport.height * 0.32)
        .clamp(0., (layout.height - viewport.height).max(0.));
    let anchor = if layout.mode == ViewMode::Single {
        (page, sheet.anchor_y(y))
    } else {
        layout.anchor(y)
    };
    position.set_anchor(page, anchor);

    // A vertical jump should not move a column that is already in view.
    let extent = layout.destination_extent(*sheet, viewport.width);
    let left = sheet.screen_left(viewport.width, position.x * extent);
    if extent == 0. {
        position.x = 0.;
    } else if left + rect.left * sheet.width < 0.
        || left + rect.right * sheet.width > viewport.width
    {
        // Leave some leading context for short hits, but fit longer matches
        // in full before reserving space on either side.
        let span = (rect.right - rect.left) * sheet.width;
        let inset = ((viewport.width - span) * 0.5)
            .min(viewport.width * 0.25)
            .max(0.);
        let pan = sheet.screen_left(viewport.width, 0.) + rect.left * sheet.width - inset;
        position.x = layout.destination_x(*sheet, viewport.width, pan);
    }
}

impl Reader {
    pub(super) fn align_pending_hit(&mut self) {
        if let Some((page, rect)) = self.search.pending_reveal.take()
            && self.navigation_target == Some(page)
            && let Some(position) = &mut self.pending_position
            && position.page == page
        {
            align_hit(
                &self.layout,
                size(self.viewport_width, self.viewport_height),
                position,
                page,
                rect,
            );
        }
    }

    pub(super) fn find_in_tabs(&mut self, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening || !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        cx.emit(super::TabRequest::FindInTabs);
        cx.notify();
    }

    pub(super) fn tab_search_seed(&self, cx: &App) -> (String, SearchOptions) {
        let selection = self.selection.result.as_ref().filter(|s| {
            s.pages
                .first()
                .is_some_and(|(page, _)| self.visible.contains(page))
        });
        let query = selection
            .and_then(selected_query)
            .unwrap_or_else(|| self.search.input.read(cx).value().to_owned());
        (query, self.search.options)
    }

    pub(super) fn open_tab_hit(
        &mut self,
        query: &str,
        options: SearchOptions,
        target: (usize, usize, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (page, occurrence, top) = target;
        if page >= self.count || self.opening || !self.prepare_reader_overlay(cx) {
            return;
        }
        self.dismiss_doc_tools();
        self.cancel_interrupted_stroke(cx);
        self.selection = Default::default();
        self.dismiss_search_overlay(window);
        self.search.input.update(cx, |input, cx| {
            input.set_value_at_top(query, cx);
            input.select_all(cx);
        });
        self.search.visible = true;
        self.search.options = options;
        self.search.selection_hint = None;
        self.remember_jump();
        self.go_to_at(page, Some(top), cx);
        self.search.last_jump = Some(self.interaction_generation);
        // The global results can be partial. Resume with the regular per-document
        // search, starting on the exact occurrence, even on a never-rendered tab.
        self.start_search_at(Some((page, occurrence)), cx);
        window.focus(&self.search.input.focus_handle(cx));
    }

    pub(super) fn show_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening || self.count == 0 || !self.prepare_reader_overlay(cx) {
            return;
        }
        // Moving the document invalidates a stroke in progress, but the drawing
        // tool can stay active while navigating search results.
        self.cancel_interrupted_stroke(cx);
        self.dismiss_doc_tools();
        let opening = !self.search.visible;
        self.search.visible = true;
        let input = self.search.input.focus_handle(cx);
        if !input.is_focused(window)
            && let Some(selection) = self.selection.result.as_ref()
            && let Some((page, runs)) = selection.pages.first()
            && self.visible.contains(page)
            && let Some(value) = selected_query(selection)
        {
            self.search.selection_hint = runs.first().map(|run| (*page, run.ink));
            self.selection = Default::default();
            // set_value emits QueryChanged, which starts a single search.
            self.search
                .input
                .update(cx, |input, cx| input.set_value(&value, cx));
        } else if opening {
            self.start_search(cx);
        }
        window.focus(&input);
        self.search
            .input
            .update(cx, |input, cx| input.select_all(cx));
        cx.notify();
    }

    pub(super) fn dismiss_search(&mut self, cx: &mut Context<Self>) {
        self.search.visible = false;
        self.search.results_open = false;
        self.search.selection_hint = None;
        self.search.last_jump = None;
        self.search.reset();
        if let Some(reference) = &mut self.reference {
            reference.hit_rects.clear();
        }
        self.search
            .input
            .update(cx, |input, cx| input.finish_composition(cx));
    }

    pub(super) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_search(cx);
        window.focus(&self.focus);
        cx.notify();
    }

    fn start_search(&mut self, cx: &mut Context<Self>) {
        self.start_search_at(None, cx);
    }

    fn start_search_at(&mut self, target: Option<(usize, usize)>, cx: &mut Context<Self>) {
        self.search.reset();
        if let Some(reference) = &mut self.reference {
            reference.hit_rects.clear();
        }
        let query = self.search.input.read(cx).value().to_owned();
        cx.notify();
        if query.trim().is_empty() || self.count == 0 {
            return;
        }
        if query.contains('\0') {
            self.search.error = Some("查找文字包含无效字符");
            return;
        }

        self.search.running = true;
        let document = self.document_id;
        let interaction = self.interaction_generation;
        let scroll_at_start = self.scroll.offset();
        let generation = self.search.generation;
        let options = self.search.options;
        let pages = self.count;
        let hint = self.search.selection_hint.take();
        let first_page = target
            .map(|(page, _)| page)
            .or_else(|| hint.map(|(page, _)| page))
            .unwrap_or(self.page)
            .min(pages - 1);
        self.search.order = SearchOrder::starting_at(first_page);
        let pause = cx.background_executor().timer(Duration::from_millis(180));
        self.search.task = Some(cx.spawn(async move |reader, cx| {
            pause.await;
            let mut last_refresh = Instant::now();
            loop {
                let Ok(Some(reply)) = reader.update(cx, |r, _| {
                    (r.document_id == document && r.search.generation == generation).then(|| {
                        let batch = r.search.order.batch(r.search.scanned, pages);
                        r.worker.search_batch(
                            document,
                            batch.start,
                            batch.len(),
                            query.clone(),
                            options,
                            MAX_SEARCH_HITS - r.search.hits.len(),
                        )
                    })
                }) else {
                    return;
                };
                let result = reply.await;
                let keep_searching = reader.update(cx, |r, cx| {
                    if r.document_id != document || r.search.generation != generation {
                        return false;
                    }
                    let first_new = r.search.hits.len();
                    match result {
                        Ok(Ok(batch)) if !batch.is_empty() => {
                            r.search.scanned += batch.len();
                            for (page, outcome) in batch {
                                match outcome {
                                    Ok(matches) => {
                                        r.search.limited |= matches.truncated;
                                        r.search.hits.extend(
                                            matches.hits.into_iter().map(|hit| (page, hit)),
                                        );
                                    }
                                    Err(_) => r.search.skipped += 1,
                                }
                            }
                        }
                        Ok(_) => {
                            r.search.skipped += 1;
                            r.search.scanned += 1;
                        }
                        Err(_) => r.search.error = Some("PDF 工作线程已停止"),
                    }
                    let first_match = first_new == 0 && !r.search.hits.is_empty();
                    if first_match
                        && r.interaction_generation == interaction
                        && (target.is_some() || r.scroll.offset() == scroll_at_start)
                    {
                        if let Some((page, index)) = target
                            && r.search.hits.get(index).is_some_and(|(p, _)| *p == page)
                        {
                            r.search.selected = index;
                        } else if let Some(sheet) = r.layout.sheets.get(first_page) {
                            let top = (-f32::from(scroll_at_start.y) - sheet.top) / sheet.height;
                            r.search.selected = order::initial_hit(
                                &r.search.hits,
                                first_page,
                                top,
                                hint.map(|(_, rect)| rect),
                            );
                        }
                        r.reveal_search_hit(cx);
                    }
                    let done = r.search.scanned >= pages
                        || r.search.error.is_some()
                        || (r.search.hits.len() == MAX_SEARCH_HITS && r.search.limited);
                    r.search.running = !done;
                    if done && r.search.order.finish(&r.search.hits) {
                        r.search.show_selected_row();
                    }
                    if let Some(step) = r.search.pending_step.take()
                        && r.interaction_generation == step.interaction
                        && r.scroll.offset() == step.scroll
                    {
                        r.advance_search(step.backwards, cx);
                    }
                    if first_match || done || last_refresh.elapsed() >= Duration::from_millis(70) {
                        last_refresh = Instant::now();
                        cx.notify();
                    }
                    !done
                });
                if !matches!(keep_searching, Ok(true)) {
                    break;
                }
            }
        }));
    }

    pub(super) fn toggle_search_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.results_open = !self.search.results_open;
        self.search.show_selected_row();
        window.focus(&self.search.input.focus_handle(cx));
        cx.notify();
    }

    pub(super) fn step_search(
        &mut self,
        backwards: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search.hits.is_empty() {
            return;
        }
        // Only an explicit jump dismisses the overlay. Neither the first batch
        // nor a delayed wrap may close a list the user has since reopened.
        // The focused button may be about to leave the dispatch tree. Keep
        // focus on controls that survive the jump, including a docked list.
        if self.dismiss_search_overlay(window) && self.sidebar_focus.contains_focused(window, cx) {
            window.focus(&self.search.input.focus_handle(cx));
        }
        self.advance_search(backwards, cx);
        cx.notify();
    }

    fn advance_search(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let count = self.search.hits.len();
        if let Some(index) =
            order::adjacent_hit(self.search.selected, count, self.search.running, backwards)
        {
            self.search.selected = index;
            self.reveal_search_hit(cx);
        } else if count > 0 {
            // Keep just one request, and abandon it on manual navigation.
            self.search.pending_step = Some(PendingStep {
                backwards,
                interaction: self.interaction_generation,
                scroll: self.scroll.offset(),
            });
        }
    }

    fn reveal_search_hit(&mut self, cx: &mut Context<Self>) {
        self.search.pending_step = None;
        let Some(&(page, ref hit)) = self.search.hits.get(self.search.selected) else {
            return;
        };
        let Some(rect) = hit.rects.first().copied() else {
            return;
        };
        let Some(sheet) = self.layout.sheets.get(page) else {
            return;
        };
        let Some(origin) = self.current_position() else {
            return;
        };
        self.search.show_selected_row();
        // Don't shift the text under the reader for every visible hit.
        let offset = self.scroll.offset();
        let left = sheet.screen_left(self.viewport_width, -f32::from(offset.x));
        let top = sheet.top + f32::from(offset.y);
        if self.page == page
            && self.pending_position.is_none()
            && hit.rects.iter().all(|r| {
                r.left >= sheet.margins.left
                    && r.right <= 1. - sheet.margins.right
                    && r.top >= sheet.margins.top
                    && r.bottom <= 1. - sheet.margins.bottom
                    && left + r.left * sheet.width >= 0.
                    && left + r.right * sheet.width <= self.viewport_width
                    && top + r.top * sheet.height >= 0.
                    && top + r.bottom * sheet.height <= self.viewport_height
            })
        {
            cx.notify();
            return;
        }
        let mut position = origin;
        align_hit(
            &self.layout,
            size(self.viewport_width, self.viewport_height),
            &mut position,
            page,
            rect,
        );
        // Treat repeated searches and stepping through hits as one jump until
        // the reader performs a separate navigation or scrolls manually.
        if position != origin
            && (self.search.last_jump != Some(self.interaction_generation)
                || self.navigation_target.is_none())
        {
            self.remember_jump();
        }
        self.cancel_page_interaction();
        self.search.last_jump = Some(self.interaction_generation);
        self.search.pending_reveal = Some((page, rect));
        self.pending_position = Some(position);
        self.outline.clicked = None;
        self.navigation_target = Some(page);
        self.pages_scroll
            .scroll_to_item(page, ScrollStrategy::Center);
        cx.notify();
    }

    pub(super) fn search_bar(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
        let enabled = !self.search.hits.is_empty();
        let compact = compact_filters(window.viewport_size().width, window.rem_size());
        let detail = self.search.status(self.count, false);
        let status = if compact {
            self.search.status(self.count, true)
        } else {
            detail.clone()
        };
        let option_button = |id, label, short, active, toggle: fn(&mut SearchOptions)| {
            self.header_control(
                id,
                label,
                active,
                c,
                move |r, window, cx| {
                    toggle(&mut r.search.options);
                    r.start_search(cx);
                    window.focus(&r.search.input.focus_handle(cx));
                },
                cx,
            )
            .when(compact, |d| d.w(px(36.)))
            .when(!compact, |d| d.px(px(8.)))
            .min_h(rems(1.25))
            .text_size(crate::typography::LABEL)
            .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
            .whitespace_nowrap()
            .when(compact && short == "ab", |d| d.underline())
            .child(SharedString::new_static(if compact {
                short
            } else {
                label
            }))
        };
        div()
            .relative()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .px(px(10.))
            .gap(px(4.))
            .flex()
            .items_center()
            .bg(c.panel)
            .border_b_1()
            .border_color(c.hairline())
            .when(self.search.running && self.search.scanned > 0, |bar| {
                bar.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .h(px(2.))
                        .w(relative(self.search.scanned as f32 / self.count as f32))
                        .bg(c.accent),
                )
            })
            .child(
                div()
                    .h(px(28.))
                    .min_h(rems(1.25))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .w((window.viewport_size().width * 0.34).clamp(px(272.), px(410.)))
                    .min_w(px(144.))
                    .pl(px(8.))
                    .pr(px(4.))
                    .bg(c.paper)
                    .border_1()
                    .border_color(if self.search.input.focus_handle(cx).is_focused(window) {
                        c.accent
                    } else {
                        c.line
                    })
                    .rounded(px(8.))
                    .text_sm()
                    .child(
                        self.header_control(
                            "find-in-tabs",
                            self.prefs.shortcuts.format_tip(
                                "在所有已打开的 PDF 中查找",
                                "Find in all open PDFs",
                                crate::shortcuts::ShortcutAction::FindInTabs,
                            ),
                            false,
                            c,
                            |r, _, cx| r.find_in_tabs(cx),
                            cx,
                        )
                        .size(px(20.))
                        .child(crate::icons::icon("\u{e721}", 12.)),
                    )
                    .child(div().flex_1().min_w_0().child(self.search.input.clone()))
                    .when(!self.search.input.read(cx).value().is_empty(), |field| {
                        field.child(
                            self.header_control(
                                "find-clear",
                                tr("清空"),
                                false,
                                c,
                                |r, w, cx| {
                                    r.search.input.update(cx, |input, cx| input.clear(cx));
                                    w.focus(&r.search.input.focus_handle(cx));
                                },
                                cx,
                            )
                            .size(px(20.))
                            .child(crate::icons::icon("\u{e711}", 10.)),
                        )
                    }),
            )
            .child(option_button(
                "find-case",
                tr("区分大小写"),
                "Aa",
                self.search.options.match_case,
                |o| o.match_case = !o.match_case,
            ))
            .child(option_button(
                "find-whole-word",
                tr("整词匹配"),
                "ab",
                self.search.options.whole_word,
                |o| o.whole_word = !o.whole_word,
            ))
            .child(
                div()
                    .id("find-status")
                    .pl(px(if compact { 2. } else { 8. }))
                    .flex_1()
                    .min_w((window.rem_size() * 5.5).max(px(96.)))
                    .truncate()
                    .text_size(crate::typography::LABEL)
                    .text_color(if enabled { c.accent } else { c.muted })
                    .when(enabled, |d| d.font_weight(FontWeight::MEDIUM))
                    .when(!detail.is_empty(), |d| {
                        d.tooltip(move |_, cx| {
                            cx.new(|_| super::tabs::HeaderTip(detail.clone(), c)).into()
                        })
                    })
                    .child(status),
            )
            .when(!self.focus_mode, |bar| {
                bar.child(self.header_button(
                    ("find-results", "\u{e8fd}", tr("显示或收起查找结果")),
                    None,
                    self.search.results_open,
                    c,
                    Self::toggle_search_results,
                    cx,
                ))
            })
            .child(
                self.header_button(
                    ("find-prev", "\u{e70e}", tr("上一处（Shift+Enter）")),
                    None,
                    false,
                    c,
                    |r, w, cx| {
                        r.step_search(true, w, cx);
                        w.focus(&r.search.input.focus_handle(cx));
                    },
                    cx,
                )
                .when(!enabled, |d| d.opacity(0.45)),
            )
            .child(
                self.header_button(
                    ("find-next", "\u{e70d}", tr("下一处（Enter）")),
                    None,
                    false,
                    c,
                    |r, w, cx| {
                        r.step_search(false, w, cx);
                        w.focus(&r.search.input.focus_handle(cx));
                    },
                    cx,
                )
                .when(!enabled, |d| d.opacity(0.45)),
            )
            .child(div().mx(px(3.)).h(px(16.)).w(px(1.)).bg(c.line))
            .child(self.header_button(
                ("find-close", "\u{e711}", tr("关闭查找（Esc）")),
                None,
                false,
                c,
                |r, w, cx| r.close_search(w, cx),
                cx,
            ))
    }

    pub(super) fn highlight_layer(&self, page: usize, cx: &Context<Self>) -> AnyElement {
        let reader = cx.entity();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let search = &reader.read(cx).search;
                for index in search.order.page_hits(&search.hits, page) {
                    let hit = &search.hits[index].1;
                    let active = index == search.selected;
                    for rect in &hit.rects {
                        paint_hit(bounds, *rect, active, window);
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{TextSelection, compact_filters, px, selected_query};

    #[test]
    fn only_prefill_copyable_short_selections_and_normalize_line_breaks() {
        let mut selection = TextSelection {
            text: "   River\r\n  泥沙\t流域  ".into(),
            ..Default::default()
        };
        assert!(selected_query(&selection).is_none());
        selection.can_copy = true;
        assert_eq!(
            selected_query(&selection).as_deref(),
            Some("River 泥沙 流域")
        );
        for text in ["  \r\n".into(), "x\0y".into(), "河".repeat(257)] {
            selection.text = text;
            assert!(selected_query(&selection).is_none());
        }
    }

    #[test]
    fn ocr_hit_in_trimmed_margin_uses_the_expanded_layout_before_scrolling() {
        use super::{Layout, ReadingPosition, SearchRect, ViewMode, align_hit, size};
        use crate::{
            reader::{Viewport, Zoom},
            ui::viewport::Margins,
        };
        let build = |bottom| {
            Layout::build(
                &[(595., 842.); 2],
                Viewport {
                    zoom: Zoom::Percent(400),
                    scale: 1.,
                    available_width: 936.,
                },
                980.,
                ViewMode::Continuous,
                0,
                None,
                |_| Margins {
                    top: 0.2,
                    bottom,
                    ..Default::default()
                },
            )
        };
        let before = build(0.2);
        let after = build(0.);
        let mut position = ReadingPosition::default();
        let rect = SearchRect {
            left: 0.4,
            right: 0.6,
            top: 0.98,
            bottom: 0.99,
        };
        let viewport = size(980., 700.);
        align_hit(&before, viewport, &mut position, 0, rect);
        assert_eq!(position.viewport_page, Some(1));
        align_hit(&after, viewport, &mut position, 0, rect);
        assert_eq!(position.viewport_page, None);
        let sheet = after.sheets[0];
        let y = sheet.top + rect.top * sheet.height - after.offset(0, position.y);
        assert!((y - viewport.height * 0.32).abs() < 0.01);
    }

    #[test]
    fn crossing_pages_keeps_a_visible_search_column_in_place() {
        use super::{Layout, ReadingPosition, SearchRect, ViewMode, align_hit, size};
        use crate::reader::{Viewport, Zoom};

        let viewport = size(550., 300.);
        let view = Viewport {
            zoom: Zoom::Percent(100),
            scale: 1.,
            available_width: 506.,
        };
        let rect = SearchRect {
            left: 0.35,
            right: 0.48,
            top: 0.5,
            bottom: 0.52,
        };
        for mode in [ViewMode::Continuous, ViewMode::Single] {
            let layout = Layout::for_mode(&[(450., 800.), (600., 800.)], view, 550., mode, 0);
            for x in [0., 0.5] {
                let mut position = ReadingPosition {
                    x,
                    ..Default::default()
                };
                align_hit(&layout, viewport, &mut position, 1, rect);
                assert_eq!(position.page, 1);
                assert_eq!(position.x, x, "{mode:?}");
            }
        }
    }

    #[test]
    fn scrolling_to_wide_hits_reveals_both_ends_when_they_fit() {
        use super::{Layout, ReadingPosition, SearchRect, ViewMode, align_hit, size};
        use crate::reader::{Viewport, Zoom};

        let viewport = size(550., 300.);
        let view = Viewport {
            zoom: Zoom::Percent(100),
            scale: 1.,
            available_width: 506.,
        };
        // The first page fits. The new page needs horizontal scrolling, and
        // its scroll range is only applied after single-page navigation.
        let mut layout = Layout::for_mode(
            &[(330., 700.), (900., 800.)],
            view,
            550.,
            ViewMode::Single,
            0,
        );
        let mut position = ReadingPosition::default();
        let rect = SearchRect {
            left: 0.51,
            right: 0.91,
            top: 0.5,
            bottom: 0.52,
        };
        align_hit(&layout, viewport, &mut position, 1, rect);
        layout.select_single(1, viewport.width);
        let sheet = layout.sheets[1];
        let left = sheet.screen_left(viewport.width, position.x * (layout.width - viewport.width));
        assert!(left + rect.left * sheet.width >= 0.);
        assert!(left + rect.right * sheet.width <= viewport.width);
        let x = position.x;
        align_hit(&layout, viewport, &mut position, 1, rect);
        assert_eq!(position.x, x);
    }

    #[test]
    fn compact_filters_reserve_room_for_the_query_at_large_type_sizes() {
        assert!(compact_filters(px(550.), px(16.)));
        assert!(!compact_filters(px(720.), px(16.)));
        assert!(compact_filters(px(720.), px(26.)));
        assert!(!compact_filters(px(840.), px(26.)));
    }
}
