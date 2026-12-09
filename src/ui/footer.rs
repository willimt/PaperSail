use super::*;

impl Reader {
    pub(super) fn footer_bar(
        &self,
        panel: bool,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let file = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|v| v.to_string_lossy().into_owned());
        let status = if self.page_entry.as_ref().is_some_and(|entry| entry.invalid) {
            crate::tr_format!(
                "请输入 1 至 {} 之间的页码。",
                "Enter a page number from 1 to {}.",
                self.count
            )
        } else if self.saving_annotations() {
            tr("正在保存批注副本…").to_owned()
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
        } else {
            file.unwrap_or_else(|| tr("就绪").into())
        };
        let mut footer = div()
            .h(px(28.))
            .px_2()
            .flex_shrink_0()
            .bg(c.chrome)
            .border_t_1()
            .border_color(c.line)
            .flex()
            .items_center()
            .gap(px(if window.viewport_size().width < px(820.) {
                2.
            } else {
                6.
            }))
            .text_color(c.muted)
            .text_size(gpui::rems(12. / 16.))
            .when(self.count > 0, |d| {
                d.child(self.header_button(
                    (
                        "pages",
                        "\u{e8a0}",
                        if panel {
                            self.prefs.shortcuts.format_tip(
                                "收起侧栏",
                                "Hide sidebar",
                                crate::shortcuts::ShortcutAction::ToggleSidebar,
                            )
                        } else {
                            self.prefs.shortcuts.format_tip(
                                "展开文档导航侧栏",
                                "Show sidebar",
                                crate::shortcuts::ShortcutAction::ToggleSidebar,
                            )
                        },
                    ),
                    None,
                    panel,
                    c,
                    |r, w, cx| r.toggle_pages(w, cx),
                    cx,
                ))
            })
            .when(!self.links.back.is_empty(), |d| {
                d.child(self.header_button(
                    (
                        "link-back",
                        "\u{e72b}",
                        self.prefs.shortcuts.format_tip(
                            "返回跳转前的位置",
                            "Go back",
                            crate::shortcuts::ShortcutAction::NavBack,
                        ),
                    ),
                    None,
                    false,
                    c,
                    |r, w, cx| r.step_link_history(false, w, cx),
                    cx,
                ))
            })
            .when(!self.links.forward.is_empty(), |d| {
                d.child(self.header_button(
                    (
                        "link-forward",
                        "\u{e72a}",
                        self.prefs.shortcuts.format_tip(
                            "前往下一个跳转位置",
                            "Go forward",
                            crate::shortcuts::ShortcutAction::NavForward,
                        ),
                    ),
                    None,
                    false,
                    c,
                    |r, w, cx| r.step_link_history(true, w, cx),
                    cx,
                ))
            })
            .child(self.saved_copy_link(c, cx).unwrap_or_else(|| {
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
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
                        self.zoom.is_fit_width() && !self.fit_page,
                        c,
                        |r, _, cx| r.toggle_fit_width(cx),
                        cx,
                    ))
                })
                .child(self.zoom_control(c, cx))
                .child(header::divider(c))
                .child(self.page_step_button(true, c, cx))
                .child(self.page_number_control(c, cx))
                .child(self.page_step_button(false, c, cx));
        }
        footer
    }
}
