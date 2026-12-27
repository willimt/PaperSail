use super::*;

pub(super) const HEIGHT: f32 = 32.;

impl Reader {
    pub(super) fn footer_bar(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
        let mut chapter = false;
        let status = if let Some(progress) = self.saving_status() {
            progress.to_owned()
        } else if let Some((notice, _)) = &self.print_notice {
            notice.clone()
        } else if self.notes.placing {
            tr("点击页面放置便签，Esc 取消").to_string()
        } else if let Some(error) = &self.selection.error {
            error.clone()
        } else if let Some(hint) = self.selected_mark_hint() {
            hint
        } else if !self.message.is_empty() {
            self.message.clone()
        } else if let Some(hint) = self.markup_hint() {
            hint.to_owned()
        } else if self.opening {
            tr("正在载入页面…").into()
        } else if let Some(entry) = self
            .active_chapter()
            .and_then(|index| self.outline.entries().ok()?.get(index))
            && !entry.title.trim().is_empty()
        {
            chapter = true;
            entry.title.clone()
        } else {
            self.path
                .as_ref()
                .and_then(|p| p.file_name())
                .map_or_else(|| tr("就绪").into(), |v| v.to_string_lossy().into_owned())
        };
        let mut footer =
            div()
                .h(px(HEIGHT))
                .px(px(10.))
                .flex_shrink_0()
                .bg(c.chrome)
                .border_t_1()
                .border_color(c.hairline())
                .flex()
                .items_center()
                .gap(px(if window.viewport_size().width < px(820.) {
                    2.
                } else {
                    6.
                }))
                .text_color(c.muted)
                .text_size(gpui::rems(12. / 16.))
                .when(
                    !self.links.back.is_empty() || !self.links.forward.is_empty(),
                    |mut bar| {
                        // Keep the arrows in place when either end of the history is reached.
                        for (forward, id, glyph, tip, disabled) in [
                            (
                                false,
                                "link-back",
                                "\u{e72b}",
                                self.prefs.shortcuts.format_tip(
                                    "返回跳转前的位置",
                                    "Go back",
                                    crate::shortcuts::ShortcutAction::NavBack,
                                ),
                                self.links.back.is_empty(),
                            ),
                            (
                                true,
                                "link-forward",
                                "\u{e72a}",
                                self.prefs.shortcuts.format_tip(
                                    "前往下一个跳转位置",
                                    "Go forward",
                                    crate::shortcuts::ShortcutAction::NavForward,
                                ),
                                self.links.forward.is_empty(),
                            ),
                        ] {
                            bar =
                                if disabled {
                                    bar.child(
                                        div().w(px(24.)).flex_none().flex().justify_center().child(
                                            header::symbol(glyph, 13., c.muted.opacity(0.38)),
                                        ),
                                    )
                                } else {
                                    bar.child(
                                        self.header_button(
                                            (id, glyph, tip),
                                            None,
                                            false,
                                            c,
                                            move |r, w, cx| r.step_link_history(forward, w, cx),
                                            cx,
                                        )
                                        .w(px(24.)),
                                    )
                                };
                        }
                        bar
                    },
                )
                .child(self.saved_copy_link(c, cx).unwrap_or_else(|| {
                    div()
                        .id("reader-status")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(chapter, |d| {
                            d.cursor_pointer()
                                .tab_index(0)
                                .hover(move |d| d.text_color(c.accent))
                                .focus(move |d| d.text_color(c.accent))
                                .on_click(cx.listener(|r, _, w, cx| r.chapter_picker(w, cx)))
                        })
                        .tooltip({
                            let text = if chapter {
                                format!(
                                    "{} · {}",
                                    status,
                                    self.prefs.shortcuts.format_tip(
                                        "搜索目录",
                                        "Search outline",
                                        crate::shortcuts::ShortcutAction::SearchOutline
                                    )
                                )
                            } else {
                                status.clone()
                            };
                            move |_, cx| cx.new(|_| tabs::HeaderTip(text.clone(), c)).into()
                        })
                        .child(status)
                        .into_any_element()
                }));
        footer = self.annotation_controls(footer, c, window, cx);
        if self.count > 0 {
            footer = footer
                .when(window.viewport_size().width >= px(730.), |d| {
                    d.child(self.header_button(
                        ("fit-width", "\u{e9a6}", tr("适合宽度 / 恢复比例")),
                        None,
                        self.effective_zoom().is_fit_width() && !self.fit_page,
                        c,
                        |r, _, cx| r.toggle_fit_width(cx),
                        cx,
                    ))
                })
                .child(self.zoom_control(c, cx))
                .child(
                    div()
                        .h(px(24.))
                        .px(px(2.))
                        .gap(px(2.))
                        .flex()
                        .items_center()
                        .flex_none()
                        .rounded(px(7.))
                        .bg(c.muted.opacity(0.08))
                        .border_1()
                        .border_color(c.line.opacity(0.45))
                        .child(self.page_step_button(true, c, cx))
                        .child(self.page_number_control(c, cx))
                        .child(self.page_step_button(false, c, cx)),
                );
        }
        footer
    }
}
