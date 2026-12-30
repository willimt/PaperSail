use super::*;
use crate::ui::{commands, header};

pub(super) struct TabList {
    selected: usize,
    scroll: UniformListScrollHandle,
}

struct TabListLayout {
    top: Pixels,
    row: Pixels,
    heading: Pixels,
    visible: usize,
}

impl TabListLayout {
    fn new(height: Pixels, rem: Pixels, button_bottom: Pixels) -> Self {
        let top = button_bottom + px(4.);
        let row = (rem * 2.85).max(px(42.));
        let heading = rem * 1.25 + px(16.);
        let available = height - top - heading - px(18.);
        let visible = ((available / row) as usize).clamp(1, 9);
        Self {
            top,
            row,
            heading,
            visible,
        }
    }
}

impl Workspace {
    pub(super) fn tab_list_open(&self) -> bool {
        self.tab_menu
            .as_ref()
            .is_some_and(|menu| matches!(menu.kind, TabMenuKind::List(_)))
    }

    pub(super) fn toggle_tab_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_list_open() {
            self.dismiss_tab_menu(window, cx);
        } else if !self.confirming_close && !self.tabs.is_empty() {
            let scroll = UniformListScrollHandle::new();
            scroll.scroll_to_item(self.active, ScrollStrategy::Bottom);
            self.show_tab_menu(
                TabMenuKind::List(TabList {
                    selected: self.active,
                    scroll,
                }),
                window,
                cx,
            );
        }
    }

    fn tab_list_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let button = self.current().read(cx).anchors.tab_list.get();
        let Some(TabMenu {
            kind: TabMenuKind::List(list),
            ..
        }) = &mut self.tab_menu
        else {
            return;
        };
        window.prevent_default();
        cx.stop_propagation();
        match event.keystroke.key.as_str() {
            "escape" | "tab" => self.dismiss_tab_menu(window, cx),
            key => {
                let layout = TabListLayout::new(
                    window.viewport_size().height,
                    window.rem_size(),
                    button.bottom(),
                );
                if let Some(next) =
                    commands::next_index(key, list.selected, self.tabs.len(), layout.visible)
                {
                    list.selected = next;
                    list.scroll.scroll_to_item(next, commands::list_edge(key));
                    cx.notify();
                }
            }
        }
    }

    fn tab_list_row(
        &self,
        i: usize,
        selected: bool,
        size: Size<Pixels>,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tab = &self.tabs[i];
        let target = tab.reader.entity_id();
        let muted = if selected {
            c.muted_on_selection()
        } else {
            c.muted
        };
        let tooltip = tab.group.as_ref().map_or_else(
            || tab.tooltip(),
            |g| format!("{} · {} · {}", tr("标签组"), g.name, tab.tooltip()),
        );
        // The heading gets the entire first line. Place the group next to
        // the directory so its name never displaces a revision suffix.
        let rem = w.rem_size();
        let font = font(self.current().read(cx).prefs.ui_font.clone());
        let available = size.width
            - rem * 2.7
            - px(12.)
            - if tab.dirty {
                rem * 0.5 + px(6.)
            } else {
                px(0.)
            };
        let title = tab_label(&tab.name(), f32::from(available), |s| {
            text_width(w, &font, rem * (13. / 16.), s)
        });
        div()
            .id(("open-tab", target.as_u64()))
            .w_full()
            .h(size.height)
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |d| d.bg(c.selected))
            .child(if i == self.active {
                header::symbol("\u{e73e}", 14., c.accent)
            } else {
                header::symbol("\u{e8a5}", 14., c.muted)
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .line_height(relative(1.35))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(rems(13. / 16.))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().min_w_0().children(
                                    crate::ui::file_labels::directory_line(&tab.path, muted),
                                ),
                            )
                            .when_some(tab.group.as_ref(), |d, g| {
                                let color = groups::color(g);
                                d.child(
                                    div()
                                        .max_w(relative(0.34))
                                        .flex_none()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .px_1()
                                        .rounded_sm()
                                        .bg(color.opacity(0.11))
                                        .child(
                                            div().size(px(6.)).flex_none().rounded_full().bg(color),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(rems(11. / 16.))
                                                .child(g.name.clone()),
                                        ),
                                )
                            }),
                    ),
            )
            .when(tab.dirty, |d| {
                d.child(div().size(px(6.)).flex_none().rounded_full().bg(c.accent))
            })
            .tooltip(move |_, cx| cx.new(|_| HeaderTip(tooltip.clone(), c)).into())
            .on_mouse_move(cx.listener(move |ws, _, _, cx| {
                if let Some(TabMenu {
                    kind: TabMenuKind::List(list),
                    ..
                }) = &mut ws.tab_menu
                    && list.selected != i
                {
                    list.selected = i;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |ws, _, w, cx| ws.activate_tab(target, w, cx)))
    }

    pub(super) fn render_tab_list(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let menu = self.tab_menu.as_ref()?;
        let TabMenuKind::List(list) = &menu.kind else {
            return None;
        };
        let reader = self.current().read(cx);
        let c = reader.colors(window);
        let button = reader.anchors.tab_list.clone();
        let viewport = window.viewport_size();
        let width = (window.rem_size() * 24.)
            .max(px(336.))
            .min(viewport.width - px(16.));
        let layout = TabListLayout::new(viewport.height, window.rem_size(), button.get().bottom());
        let row_height = layout.row;
        let height = row_height * self.tabs.len().min(layout.visible);
        let selected = list.selected;
        let rows = uniform_list(
            "open-tab-rows",
            self.tabs.len(),
            cx.processor(move |ws, range: std::ops::Range<usize>, w, cx| {
                range
                    .map(|i| ws.tab_list_row(i, i == selected, size(width, row_height), c, w, cx))
                    .collect()
            }),
        )
        .w_full()
        .h(height)
        .track_scroll(list.scroll.clone());
        Some(
            c.popup()
                .id("open-tabs")
                .track_focus(&menu.focus)
                .absolute()
                .right(px(8.))
                .top(layout.top)
                .w(width)
                .flex()
                .flex_col()
                .text_color(c.ink)
                .occlude()
                .on_mouse_down_out(cx.listener(move |ws, e: &MouseDownEvent, w, cx| {
                    if !button.get().contains(&e.position) {
                        ws.dismiss_tab_menu(w, cx);
                    }
                }))
                .on_key_down(cx.listener(Self::tab_list_key))
                // GPUI buttons activate on key-up. Commit here too, so a
                // restored list button cannot immediately reopen the popup.
                .on_key_up(cx.listener(|ws, e: &KeyUpEvent, w, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space")
                        && let Some(TabMenu {
                            kind: TabMenuKind::List(list),
                            ..
                        }) = &ws.tab_menu
                        && let Some(tab) = ws.tabs.get(list.selected)
                    {
                        w.prevent_default();
                        cx.stop_propagation();
                        ws.activate_tab(tab.reader.entity_id(), w, cx);
                    }
                }))
                .child(
                    div()
                        .px(px(13.))
                        .h(layout.heading)
                        .flex()
                        .items_center()
                        .border_b_1()
                        .border_color(c.line)
                        .text_size(rems(12. / 16.))
                        .text_color(c.muted)
                        .child(format!("{} ({})", tr("所有标签页"), self.tabs.len())),
                )
                .child(
                    div()
                        .relative()
                        .p(px(4.))
                        .when(self.tabs.len() > layout.visible, |d| d.pr(px(12.)))
                        .child(rows)
                        .child(crate::ui::ScrollBar::for_list(
                            "tabs-scrollbar",
                            &list.scroll,
                            c.muted,
                        )),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{TabListLayout, px};

    #[test]
    fn page_keys_cover_exactly_the_rows_shown_in_the_tab_list() {
        let small = TabListLayout::new(px(400.), px(26.26), px(72.));
        assert_eq!(small.visible, 3);
        let used = small.top + small.heading + small.row * small.visible + px(18.);
        assert!(used <= px(400.) && used + small.row > px(400.));
        assert_eq!(TabListLayout::new(px(900.), px(16.), px(72.)).visible, 9);
    }
}
