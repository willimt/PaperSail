use super::*;

pub(super) const HEIGHT: f32 = 32.;
pub(super) const ACTION_WIDTH: f32 = 28.;
pub(super) const ZOOM_LABEL_WIDTH: f32 = 58.;
const NARROW: f32 = 730.;

// Below the fit-width button breakpoint every annotation action is icon-only.
// Budget for both page arrows, all zoom controls and a usable status/tooltip target.
fn number_space(width: f32, history: bool, actions: usize) -> Option<f32> {
    (width < NARROW).then(|| {
        let history = if history { 2. * (24. + 2.) } else { 0. };
        let actions = actions as f32 * (ACTION_WIDTH + 2.);
        let zoom = 2. * 22. + 18. + ZOOM_LABEL_WIDTH + 6.;
        let page_controls = 2. * 22. + 4. + 6.;
        width - 12. - history - actions - zoom - page_controls - 4. - 26.
    })
}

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
        let history = !self.links.back.is_empty() || !self.links.forward.is_empty();
        let width = f32::from(window.viewport_size().width);
        let footer = div()
            .h(px(HEIGHT))
            .px(px(if width < NARROW { 6. } else { 10. }))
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
            .when(history, |mut bar| {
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
                    bar = if disabled {
                        bar.child(
                            div()
                                .w(px(24.))
                                .flex_none()
                                .flex()
                                .justify_center()
                                .child(header::symbol(glyph, 13., c.muted.opacity(0.38))),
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
            })
            .child(self.saved_copy_link(c, cx).unwrap_or_else(|| {
                div()
                    .id("reader-status")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .when(chapter, |d| {
                        d.flex()
                            .items_center()
                            .gap(px(6.))
                            .when(width >= NARROW, |d| {
                                d.child(header::symbol("\u{e8fd}", 12., c.accent))
                            })
                            .cursor_pointer()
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
                    .child(
                        super::file_labels::title(status, 12.)
                            .when(chapter, |d| d.min_w_0().flex_1()),
                    )
                    .into_any_element()
            }));
        let (mut footer, actions) = self.annotation_controls(footer, c, window, cx);
        if self.count > 0 {
            let budget = number_space(width, history, actions);
            footer = footer
                .when(budget.is_none(), |d| {
                    d.child(self.header_button(
                        ("fit-width", "\u{e9a6}", tr("适合宽度 / 恢复比例")),
                        None,
                        self.effective_zoom().is_fit_width() && !self.fit_page,
                        c,
                        |r, _, cx| r.toggle_fit_width(cx),
                        cx,
                    ))
                })
                .child(self.zoom_control(c, budget.is_some(), window, cx))
                .child(
                    div()
                        .h(px(24.))
                        .px(px(2.))
                        .gap(px(2.))
                        .flex()
                        .items_center()
                        .flex_none()
                        .rounded(px(7.))
                        .bg(c.paper)
                        .border_1()
                        .border_color(c.line)
                        .child(self.page_step_button(true, c, cx))
                        .child(self.page_number_control(c, budget, window, cx))
                        .child(self.page_step_button(false, c, cx)),
                );
        }
        footer
    }
}

#[cfg(test)]
mod tests {
    use super::number_space;

    #[test]
    fn narrow_footer_reserves_page_numbers_even_with_history_and_five_actions() {
        let all = number_space(550., true, 5).unwrap();
        assert!(all >= 120.);
        assert!(number_space(550., true, 4).unwrap() > all);
        assert!(number_space(550., false, 5).unwrap() > all);
        assert!(number_space(610., true, 5).unwrap() > all);
        assert_eq!(number_space(730., true, 5), None);
    }
}
