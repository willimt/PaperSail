use super::{Colors, Reader};
use crate::i18n::tr;
use crate::{
    find_input::{FindInput, QueryChanged},
    pdf::{MAX_SEARCH_HITS, SearchHit, SearchOptions, SearchRect},
};
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};
mod results;

pub(super) const BAR_HEIGHT: f32 = 42.;
pub(super) const RESULTS_WIDTH: f32 = 264.;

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

pub(super) struct SearchState {
    pub(super) input: Entity<FindInput>,
    pub(super) visible: bool,
    pub(super) hits: Vec<(usize, SearchHit)>,
    pub(super) results_open: bool,
    options: SearchOptions,
    results_scroll: UniformListScrollHandle,
    selected: usize,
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
            selected: 0,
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
        self.hits.clear();
        self.selected = 0;
        self.results_scroll = UniformListScrollHandle::new();
        self.scanned = 0;
        self.skipped = 0;
        self.limited = false;
        self.running = false;
        self.error = None;
    }

    fn status(&self, count: usize) -> String {
        if let Some(error) = self.error {
            return tr(error).to_owned();
        }
        let mut text = if self.hits.is_empty() {
            if self.running {
                crate::tr_format!(
                    "正在查找  {} / {} 页",
                    "Searching pages: {} / {}",
                    self.scanned,
                    count
                )
            } else if self.scanned > 0 && self.skipped == self.scanned {
                return tr("所有页面均未能完成查找").into();
            } else if self.scanned > 0 {
                tr("未找到匹配项").to_owned()
            } else {
                String::new()
            }
        } else {
            let suffix = if self.limited { "+" } else { "" };
            let mut hits = format!("{} / {}{suffix}", self.selected + 1, self.hits.len());
            if self.running {
                hits.push_str(tr(" · 查找中"));
            }
            hits
        };
        if self.skipped > 0 {
            text.push_str(&crate::tr_format!(
                " · {} 页未查找",
                " · Pages skipped: {}",
                self.skipped
            ));
        }
        text
    }
}

impl Reader {
    pub(super) fn show_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening || self.count == 0 || !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        if !self.search.visible {
            self.search.visible = true;
            self.start_search(cx);
        }
        window.focus(&self.search.input.focus_handle(cx));
        self.search
            .input
            .update(cx, |input, cx| input.select_all(cx));
        cx.notify();
    }

    pub(super) fn dismiss_search(&mut self, cx: &mut Context<Self>) {
        self.search.visible = false;
        self.search.results_open = false;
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
        let pause = cx.background_executor().timer(Duration::from_millis(180));
        const BATCH_PAGES: usize = 16;
        self.search.task = Some(cx.spawn(async move |reader, cx| {
            pause.await;
            let mut last_refresh = Instant::now();
            let mut next_page = 0usize;
            while next_page < pages {
                let Ok(Some(reply)) = reader.update(cx, |r, _| {
                    (r.document_id == document && r.search.generation == generation).then(|| {
                        r.worker.search_batch(
                            document,
                            next_page,
                            BATCH_PAGES,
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
                        return None;
                    }
                    let first_new = r.search.hits.len();
                    let mut advanced_to = next_page;
                    match result {
                        Ok(Ok(batch)) => {
                            for (page, outcome) in batch {
                                advanced_to = page + 1;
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
                        Ok(Err(_)) => {
                            r.search.skipped += 1;
                            advanced_to = (next_page + 1).min(pages);
                        }
                        Err(_) => r.search.error = Some("PDF 工作线程已停止"),
                    }
                    r.search.scanned = advanced_to.max(r.search.scanned);
                    let first_match = first_new == 0 && !r.search.hits.is_empty();
                    if first_match
                        && r.interaction_generation == interaction
                        && r.scroll.offset() == scroll_at_start
                    {
                        r.reveal_search_hit(cx);
                    }
                    let done = r.search.scanned >= pages
                        || r.search.error.is_some()
                        || (r.search.hits.len() == MAX_SEARCH_HITS && r.search.limited);
                    r.search.running = !done;
                    if first_match || done || last_refresh.elapsed() >= Duration::from_millis(70) {
                        last_refresh = Instant::now();
                        cx.notify();
                    }
                    (!done).then_some(advanced_to)
                });
                match keep_searching {
                    Ok(Some(next)) if next > next_page => next_page = next,
                    _ => break,
                }
            }
        }));
    }

    pub(super) fn step_search(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let count = self.search.hits.len();
        if count == 0 {
            return;
        }
        self.search.selected = if backwards {
            self.search.selected.checked_sub(1).unwrap_or(count - 1)
        } else {
            (self.search.selected + 1) % count
        };
        self.reveal_search_hit(cx);
        cx.notify();
    }

    fn reveal_search_hit(&mut self, cx: &mut Context<Self>) {
        let Some(&(page, ref hit)) = self.search.hits.get(self.search.selected) else {
            return;
        };
        let Some(rect) = hit.rects.first().copied() else {
            return;
        };
        let Some(sheet) = self.layout.sheets.get(page) else {
            return;
        };
        let Some(mut position) = self.current_position() else {
            return;
        };
        let y = (sheet.top + rect.top * sheet.height - self.viewport_height * 0.32)
            .clamp(0., (self.layout.height - self.viewport_height).max(0.));
        let anchor = if self.view_mode == super::viewport::ViewMode::Single {
            (
                page,
                ((rect.top * sheet.height - self.viewport_height * 0.32 + 22.)
                    / (sheet.height + 16.))
                    .clamp(0., 1.),
            )
        } else {
            self.layout.anchor(y)
        };
        position.set_anchor(page, anchor);
        let pan = sheet.screen_left(self.viewport_width, 0.) + rect.left * sheet.width
            - self.viewport_width * 0.25;
        position.x = self.layout.destination_x(*sheet, self.viewport_width, pan);
        self.cancel_page_interaction();
        self.pending_position = Some(position);
        self.outline.clicked = None;
        self.navigation_target = Some(page);
        self.pages_scroll
            .scroll_to_item(page, ScrollStrategy::Center);
        if self.search.results_open {
            self.search
                .results_scroll
                .scroll_to_item(self.search.selected, ScrollStrategy::Center);
        }
        cx.notify();
    }

    pub(super) fn search_bar(&self, c: Colors, cx: &Context<Self>) -> Div {
        let enabled = !self.search.hits.is_empty();
        let option_button = |id, label, active, toggle: fn(&mut SearchOptions)| {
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
            .px(px(6.))
            .text_xs()
            .whitespace_nowrap()
            .child(SharedString::new_static(label))
        };
        div()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .px(px(10.))
            .gap(px(4.))
            .flex()
            .items_center()
            .bg(c.panel)
            .border_b_1()
            .border_color(c.line)
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .w(px(272.))
                    .min_w(px(60.))
                    .px_2()
                    .bg(c.paper)
                    .border_1()
                    .border_color(c.line)
                    .rounded_md()
                    .text_sm()
                    .child(
                        div()
                            .font_family("Segoe MDL2 Assets")
                            .text_size(gpui::rems(12. / 16.))
                            .text_color(c.muted)
                            .child("\u{e721}"),
                    )
                    .child(div().flex_1().min_w_0().child(self.search.input.clone())),
            )
            .child(option_button(
                "find-case",
                tr("区分大小写"),
                self.search.options.match_case,
                |o| o.match_case = !o.match_case,
            ))
            .child(option_button(
                "find-whole-word",
                tr("整词匹配"),
                self.search.options.whole_word,
                |o| o.whole_word = !o.whole_word,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(72.))
                    .truncate()
                    .text_xs()
                    .text_color(c.muted)
                    .child(self.search.status(self.count)),
            )
            .when(!self.focus_mode, |bar| {
                bar.child(self.header_button(
                    ("find-results", "\u{e8fd}", tr("显示或收起查找结果")),
                    None,
                    self.search.results_open,
                    c,
                    |r, _, cx| {
                        r.search.results_open = !r.search.results_open;
                        if r.search.results_open && !r.search.hits.is_empty() {
                            r.search
                                .results_scroll
                                .scroll_to_item(r.search.selected, ScrollStrategy::Center);
                        }
                        cx.notify();
                    },
                    cx,
                ))
            })
            .child(
                self.header_button(
                    ("find-prev", "\u{e70e}", tr("上一处（Shift+Enter）")),
                    None,
                    false,
                    c,
                    |r, _, cx| r.step_search(true, cx),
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
                    |r, _, cx| r.step_search(false, cx),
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
                let first = search.hits.partition_point(|(index, _)| *index < page);
                for (offset, (_, hit)) in search.hits[first..]
                    .iter()
                    .take_while(|(index, _)| *index == page)
                    .enumerate()
                {
                    let active = first + offset == search.selected;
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
