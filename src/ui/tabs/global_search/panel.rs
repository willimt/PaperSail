use super::*;
use crate::ui::{header, search, welcome};

#[derive(Clone, Copy)]
struct Layout {
    top: Pixels,
    width: Pixels,
    row: Pixels,
    list: Pixels,
}

impl Layout {
    fn new(viewport: Size<Pixels>, rem: Pixels, count: usize) -> Self {
        let top = (viewport.height * 0.10).clamp(px(24.), px(76.));
        let width = (viewport.width - px(32.)).min((rem * 39.).max(px(580.)));
        let row = (rem * 2.45 + px(6.)).max(px(44.));
        // Reserve room for the input, status and borders. Show whole rows at
        // rest, including on a 550 × 400 window with 16 pt UI text.
        let chrome = (rem * 1.65).max(px(26.)) + rem * 3.7 + px(6.);
        let available = (viewport.height - top - chrome - px(16.)).min(px(440.));
        let visible = (f32::from(available) / f32::from(row)).floor().max(1.) as usize;
        Self {
            top,
            width,
            row,
            list: row * count.min(visible) as f32,
        }
    }
}

// Match the strip's middle ellipsis so long revision suffixes stay visible.
// The count, folder line and file name have independent width constraints.
fn file_heading(group: &Group, width: Pixels, c: Colors, font: Font, w: &Window) -> Div {
    let name = file_label(&group.path);
    let size = w.rem_size() * (13. / 16.);
    let available = width - w.rem_size() * 6.25 - px(18.);
    let label = tab_label(&name, f32::from(available), |s| {
        text_width(w, &font, size, s)
    });
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .line_height(relative(1.3))
        .child(
            div()
                .w_full()
                .truncate()
                .text_size(size)
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .children(welcome::directory_line(&group.path, c))
}

impl Workspace {
    fn global_search_row(
        &self,
        row: Row,
        layout: Layout,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let state = self.global_search.as_ref()?;
        let base = div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .h(layout.row)
            .px_2()
            .rounded_sm();
        match row {
            Row::Heading(i) => {
                let group = state.groups.get(i)?;
                let path = group.path.display().to_string();
                let selected = matches!(state.selected, Some(Row::Hit(g, _)) if g == i);
                let tint = if selected {
                    c.selection_background(0.14)
                } else {
                    c.canvas
                };
                let mut heading_font = font(self.current().read(cx).prefs.ui_font.clone());
                heading_font.weight = FontWeight::MEDIUM;
                let suffix = if group.limited { "+" } else { "" };
                Some(
                    base.id(("global-heading", i))
                        .bg(c.panel)
                        .child(header::symbol("\u{e8a5}", 14., c.muted))
                        .child(file_heading(group, layout.width, c, heading_font, w))
                        .child(
                            div()
                                .flex_none()
                                .px_2()
                                .py(px(2.))
                                .rounded_md()
                                .text_xs()
                                .text_color(if selected {
                                    c.accent_on_selection()
                                } else {
                                    c.muted
                                })
                                .bg(tint)
                                .child(format!("{}{suffix}", group.hits.len())),
                        )
                        .tooltip(move |_, cx| cx.new(|_| HeaderTip(path.clone(), c)).into()),
                )
            }
            Row::Hit(i, j) => {
                let group = state.groups.get(i)?;
                let (page, hit) = group.hits.get(j)?;
                let token = state.token();
                let selected = state.selected == Some(row);
                let tip = hit.excerpt.clone();
                let page_number = crate::tr_format!("第 {} 页", "Page {}", page + 1);
                let ordinal = group.occurrence(j);
                Some(
                    base.id((SharedString::from(format!("global-hit-{}", group.tab)), j))
                        .cursor_pointer()
                        .border_l_2()
                        .border_color(if selected {
                            c.accent
                        } else {
                            transparent_black()
                        })
                        .when(selected, |d| d.bg(c.selection_background(0.14)))
                        .when(!selected, |d| d.hover(move |d| d.bg(c.canvas)))
                        .child(
                            div()
                                .flex_none()
                                .w(rems(4.65))
                                .flex()
                                .flex_col()
                                .text_xs()
                                .line_height(relative(1.25))
                                .text_color(if selected {
                                    c.accent_on_selection()
                                } else {
                                    c.muted_on_selection()
                                })
                                .child(div().truncate().child(page_number))
                                .when_some(ordinal, |d, label| {
                                    d.child(div().text_size(rems(11. / 16.)).child(label))
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .overflow_hidden()
                                .child(search::preview_line(hit, c)),
                        )
                        .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.clone(), c)).into())
                        .on_click(cx.listener(move |ws, _, w, cx| {
                            if ws
                                .global_search
                                .as_ref()
                                .is_some_and(|s| s.token() == token)
                            {
                                ws.accept_global_hit(row, w, cx);
                            }
                        })),
                )
            }
        }
    }

    pub(in crate::ui::tabs) fn render_global_search(
        &self,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let state = self.global_search.as_ref()?;
        let c = self.current().read(cx).colors(w);
        let viewport = w.viewport_size();
        let rows = result_rows(&state.groups);
        let count = rows.len();
        let layout = Layout::new(viewport, w.rem_size(), count);
        let width = layout.width;
        let summary = Summary::new(&state.groups, self.tabs.len());
        let list = uniform_list(
            "global-search-results",
            count,
            cx.processor(move |ws, range: std::ops::Range<usize>, w, cx| {
                range
                    .filter_map(|i| ws.global_search_row(rows[i], layout, c, w, cx))
                    .collect()
            }),
        )
        .track_scroll(state.scroll.clone())
        .w_full()
        .h(layout.list);
        let button = |id: &'static str, label: &'static str, active: bool| {
            let hover = if active {
                c.selection_background(0.22)
            } else {
                c.canvas
            };
            div()
                .id(id)
                .flex_none()
                .h(rems(1.65))
                .min_h(px(24.))
                .px(px(6.))
                .rounded_sm()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(if active {
                    c.accent_on_selection()
                } else {
                    c.muted_on_selection()
                })
                .when(active, |d| d.bg(c.selection_background(0.15)))
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .tooltip(move |_, cx| cx.new(|_| HeaderTip(label.to_owned(), c)).into())
        };
        let option = |id,
                      label,
                      short: &'static str,
                      active,
                      focus: &FocusHandle,
                      toggle: fn(&mut SearchOptions)| {
            let reset = focus == &state.reset_focus;
            button(id, label, active)
                .track_focus(focus)
                .border_1()
                .border_color(transparent_black())
                .focus(move |d| d.border_color(c.accent))
                .when(short == "ab", |d| d.underline())
                .child(short)
                .on_click(cx.listener(move |ws, event: &ClickEvent, w, cx| {
                    if let Some(state) = &mut ws.global_search {
                        toggle(&mut state.options);
                        if reset || !event.is_keyboard() {
                            w.focus(&state.input.focus_handle(cx));
                        }
                        ws.restart_global_search(cx);
                    }
                }))
        };
        let status = summary.status(&state.query);
        let detail = status.clone();
        let show_reset = state.show_reset(&summary, w);
        let hints = !show_reset
            && count > 0
            && summary.skipped + summary.unavailable == 0
            && width > w.rem_size() * 29.;
        let switch = width > w.rem_size() * 35. && !summary.running && summary.matching > 1;
        let reset = tr("重置筛选");
        Some(
            c.popup()
                .id("global-search")
                .absolute()
                .top(layout.top)
                .left((viewport.width - width) * 0.5)
                .w(width)
                .flex()
                .flex_col()
                .text_color(c.ink)
                .rounded(px(9.))
                .shadow_lg()
                .occlude()
                .on_mouse_down_out(cx.listener(|ws, _, w, cx| ws.dismiss_global_search(w, cx)))
                .on_key_down(cx.listener(Self::global_search_key))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .text_sm()
                        .child(header::symbol("\u{e721}", 15., c.accent))
                        .child(div().flex_1().min_w_0().pl_1().child(state.input.clone()))
                        .when(!state.query.is_empty() && width > w.rem_size() * 26., |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .rounded_md()
                                    .bg(c.panel)
                                    .px_2()
                                    .py_1()
                                    .text_xs()
                                    .text_color(c.muted)
                                    .child(tr("所有标签页")),
                            )
                        })
                        .child(option(
                            "global-case",
                            tr("区分大小写"),
                            "Aa",
                            state.options.match_case,
                            &state.case_focus,
                            |o| o.match_case = !o.match_case,
                        ))
                        .child(option(
                            "global-word",
                            tr("整词匹配"),
                            "ab",
                            state.options.whole_word,
                            &state.word_focus,
                            |o| o.whole_word = !o.whole_word,
                        ))
                        .child(
                            button("close-global-search", tr("关闭（Esc）"), false)
                                .child(crate::icons::icon("\u{e711}", 12.))
                                .on_click(
                                    cx.listener(|ws, _, w, cx| ws.dismiss_global_search(w, cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        .h(px(1.))
                        .w_full()
                        .bg(c.line)
                        .when(summary.running, |d| {
                            let progress = summary.scanned as f32 / summary.total as f32;
                            d.child(div().h_full().w(relative(progress)).bg(c.accent))
                        }),
                )
                .when(count > 0, |d| {
                    d.child(
                        div()
                            .p_1()
                            .child(list)
                            .on_scroll_wheel(cx.listener(|ws, _, _, _| {
                                if let Some(state) = &mut ws.global_search {
                                    state.follow = Follow::Scrolled;
                                }
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .when(count > 0, |d| d.border_t_1().border_color(c.line))
                        .line_height(relative(1.3))
                        .text_color(c.muted)
                        .text_xs()
                        .child(
                            div()
                                .id("global-status")
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .tooltip(move |_, cx| {
                                    cx.new(|_| HeaderTip(detail.clone(), c)).into()
                                })
                                .child(status),
                        )
                        .when(show_reset, |d| {
                            let clear = |o: &mut SearchOptions| *o = SearchOptions::default();
                            d.child(
                                option(
                                    "reset-global-filters",
                                    reset,
                                    reset,
                                    false,
                                    &state.reset_focus,
                                    clear,
                                )
                                .text_color(c.accent),
                            )
                        })
                        .when(hints, |d| {
                            let key = if cfg!(target_os = "macos") {
                                "Cmd"
                            } else {
                                "Ctrl"
                            };
                            d.child(tr("↑↓ 选择"))
                                .when(switch, |d| {
                                    d.child(crate::tr_format!(
                                        "{key}+↑↓ 切换文档",
                                        "{key}+↑↓ Switch PDF"
                                    ))
                                })
                                .child(tr("Enter 确认"))
                        }),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, px, size};

    #[test]
    fn smallest_window_fits_whole_rows_with_their_heading_at_large_text_sizes() {
        let viewport = size(px(550.), px(400.));
        for rem in [px(13.), px(16.), px(26.26)] {
            let empty = Layout::new(viewport, rem, 0);
            assert_eq!(empty.list, px(0.));
            let single = Layout::new(viewport, rem, 2);
            assert_eq!(single.list, single.row * 2.);
            let full = Layout::new(viewport, rem, 5000);
            assert_eq!(full.width, px(518.));
            assert!(full.list >= full.row * 2.);
            let rows = f32::from(full.list) / f32::from(full.row);
            assert!((rows - rows.round()).abs() < 0.001);
            let content = (rem * 1.65).max(px(26.)) + rem * 3.7 + full.list;
            assert!(full.top + content < viewport.height);
        }
    }
}
