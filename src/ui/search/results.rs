use super::{Colors, Reader, SearchHit};
use crate::i18n::tr;
use crate::ui::{ScrollBar, reference::ReferenceTarget};
use gpui::{prelude::*, *};
use std::ops::Range;

pub(in crate::ui) mod preview;

fn match_style(c: Colors) -> HighlightStyle {
    HighlightStyle {
        font_weight: Some(FontWeight::SEMIBOLD),
        color: Some(c.accent),
        background_color: Some(c.selected),
        ..Default::default()
    }
}

fn marked_excerpt(text: String, range: Range<usize>, c: Colors) -> StyledText {
    let text = StyledText::new(text);
    if range.is_empty() {
        return text;
    }
    text.with_highlights([(range, match_style(c))])
}

struct ExcerptTip(String, Range<usize>, Colors);

impl Render for ExcerptTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.2.tooltip().max_w(px(420.)).child(marked_excerpt(
            self.0.clone(),
            self.1.clone(),
            self.2,
        ))
    }
}

impl Reader {
    pub(in crate::ui) fn search_results(
        &self,
        c: Colors,
        width: f32,
        overlay: bool,
        cx: &Context<Self>,
    ) -> Div {
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(36.))
            .min_h(rems(1.8))
            .flex_none()
            .px_2()
            .border_b_1()
            .border_color(c.hairline())
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(gpui::rems(12. / 16.))
                    .child(tr("查找结果")),
            )
            .child(self.header_button(
                ("hide-find-results", "\u{e76b}", tr("收起查找结果")),
                None,
                false,
                c,
                Self::toggle_search_results,
                cx,
            ));
        let panel = div()
            .w(px(width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(c.panel)
            .border_r_1()
            .border_color(c.hairline())
            .px(px(6.))
            .when(overlay, |d| {
                d.absolute()
                    .left_0()
                    .top_0()
                    .rounded_r(px(10.))
                    .shadow_lg()
                    .occlude()
            })
            .when(overlay, |d| d.child(header))
            .when(!overlay, |d| d.pt(px(6.)));
        if self.search.hits.is_empty() {
            let status = self.search.status(self.count, false);
            let label = if status.is_empty() {
                tr("输入关键词后显示结果").to_string()
            } else {
                status
            };
            let filtered = !self.search.running
                && self.search.scanned > self.search.skipped
                && self.search.error.is_none()
                && (self.search.options.match_case || self.search.options.whole_word);
            return panel.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .justify_center()
                    .px(px(12.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .text_center()
                    .text_size(crate::typography::LABEL)
                    .text_color(c.muted)
                    .child(crate::icons::icon_colored(
                        "\u{e721}",
                        20.,
                        c.muted.opacity(0.55),
                    ))
                    .child(label)
                    .when(filtered, |d| {
                        d.child(
                            self.header_control(
                                "reset-find-filters",
                                tr("重置筛选"),
                                false,
                                c,
                                |r, w, cx| {
                                    r.search.options = Default::default();
                                    r.start_search(cx);
                                    w.focus(&r.search.input.focus_handle(cx));
                                },
                                cx,
                            )
                            .px_2()
                            .min_h(rems(1.4))
                            .text_xs()
                            .text_color(c.accent)
                            .child(tr("重置筛选")),
                        )
                    }),
            );
        }
        let list = uniform_list(
            "find-result-list",
            self.search.hits.len(),
            cx.processor(move |r, range: Range<usize>, _, cx| {
                range
                    .filter_map(|row| {
                        let count = r.search.hits.len();
                        if row >= count {
                            return None;
                        }
                        let i = r.search.order.index(row, count);
                        let (page, hit) = r.search.hits.get(i)?;
                        let selected = r.search.selected == i;
                        let on_page = r.search.order.page_hits(&r.search.hits, *page);
                        let mut label = crate::tr_format!("第 {} 页", "Page {}", page + 1);
                        if on_page.len() > 1 {
                            label.push_str(&format!(
                                " · {}/{}",
                                i - on_page.start + 1,
                                on_page.len()
                            ));
                        }
                        let tip = (hit.excerpt.clone(), hit.highlight.clone());
                        let generation = r.search.generation;
                        let target = ReferenceTarget::SearchHit {
                            generation,
                            index: i,
                        };
                        Some(
                            div()
                                .id(("find-result", i))
                                .w_full()
                                .min_w_0()
                                .h(rems(3.))
                                .min_h(px(50.))
                                .line_height(relative(1.35))
                                .flex()
                                .items_center()
                                .px_2()
                                .gap_1()
                                .rounded(px(6.))
                                .border_l_2()
                                .border_color(if selected {
                                    c.accent
                                } else {
                                    transparent_black()
                                })
                                .cursor_pointer()
                                .when(selected, |row| row.bg(c.selected))
                                .when(!selected, |row| row.hover(move |d| d.bg(c.canvas)))
                                .child(
                                    div()
                                        .id(("find-excerpt", i))
                                        .tooltip(move |_, cx| {
                                            cx.new(|_| ExcerptTip(tip.0.clone(), tip.1.clone(), c))
                                                .into()
                                        })
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_xs()
                                                .text_color(if selected {
                                                    c.accent
                                                } else {
                                                    c.muted
                                                })
                                                .child(label),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .overflow_hidden()
                                                .text_sm()
                                                .text_color(c.ink)
                                                .child(preview::line(hit, c)),
                                        ),
                                )
                                .child(r.reference_target_button(
                                    ("find-reference", i),
                                    target,
                                    c,
                                    cx,
                                ))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |r, e: &MouseDownEvent, w, cx| {
                                        r.reference_target_menu(target, e.position, w, cx)
                                    }),
                                )
                                .on_click(cx.listener(move |r, _, w, cx| {
                                    if r.search.generation != generation {
                                        return;
                                    }
                                    r.search.selected = i;
                                    r.dismiss_search_overlay(w);
                                    r.reveal_search_hit(cx);
                                    w.focus(&r.search.input.focus_handle(cx));
                                })),
                        )
                    })
                    .collect()
            }),
        );
        panel.child(ScrollBar::list(
            "result-scrollbar",
            &self.search.results_scroll,
            c.muted,
            list,
        ))
    }
}
