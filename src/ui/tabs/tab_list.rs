use super::*;
use crate::ui::{commands, header};

pub(super) struct TabList {
    selected: usize,
    scroll: UniformListScrollHandle,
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
            scroll.scroll_to_item(self.active, ScrollStrategy::Center);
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
                if let Some(next) = commands::next_index(key, list.selected, self.tabs.len()) {
                    list.selected = next;
                    list.scroll.scroll_to_item(next, ScrollStrategy::Center);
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
        let directory_colors = if selected {
            Colors {
                muted: c.muted_on_selection(),
                ..c
            }
        } else {
            c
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
            .rounded_sm()
            .cursor_pointer()
            .when(selected, |d| d.bg(c.selection_background(0.13)))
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
                            .line_clamp(1)
                            .text_ellipsis()
                            .text_size(rems(13. / 16.))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().children(
                                crate::ui::welcome::directory_line(&tab.path, directory_colors),
                            ))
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
        let top = button.get().bottom() + px(4.);
        let row_height = (window.rem_size() * 2.85).max(px(42.));
        let heading_height = window.rem_size() * 1.25 + px(16.);
        let height = (row_height * self.tabs.len().min(9) as f32)
            .min(viewport.height - top - heading_height - px(18.));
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
                .top(top)
                .w(width)
                .flex()
                .flex_col()
                .text_color(c.ink)
                .occlude()
                .shadow_md()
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
                        .h(heading_height)
                        .flex()
                        .items_center()
                        .border_b_1()
                        .border_color(c.line)
                        .text_size(rems(12. / 16.))
                        .text_color(c.muted)
                        .child(format!("{} ({})", tr("所有标签页"), self.tabs.len())),
                )
                .child(div().p(px(4.)).child(rows)),
        )
    }
}
