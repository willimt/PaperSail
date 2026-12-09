use super::*;
use crate::i18n::tr;
use crate::session::RecentFile;

impl Reader {
    pub(super) fn toggle_recent(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.recent_open {
            self.recent_open = false;
        } else {
            if !self.prepare_tool_panel(cx) {
                return;
            }
            self.dismiss_doc_tools();
            self.refresh_shared_data(cx);
            self.recent_selected = 0;
            self.recent_scroll.scroll_to_item(0);
            self.recent_open = true;
        }
        w.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn recent_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        let count = self.session.recent.len();
        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform || key.key == "tab"
        {
            self.recent_open = false;
            cx.notify();
            return false;
        }
        match key.key.as_str() {
            "escape" => self.recent_open = false,
            "up" if count > 0 => self.recent_selected = (self.recent_selected + count - 1) % count,
            "down" if count > 0 => self.recent_selected = (self.recent_selected + 1) % count,
            "home" => self.recent_selected = 0,
            "end" => self.recent_selected = count.saturating_sub(1),
            "enter" if !event.is_held => {
                if let Some(file) = self.session.recent.get(self.recent_selected) {
                    self.open(file.path.clone(), w, cx);
                }
            }
            _ => return true,
        }
        self.recent_scroll.scroll_to_item(self.recent_selected);
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn welcome_view(&self, c: Colors, cx: &Context<Self>) -> AnyElement {
        let open_key = self
            .prefs
            .shortcuts
            .display_primary(crate::shortcuts::ShortcutAction::OpenPdf);
        let mut content = div()
            .w_full()
            .max_w(px(440.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(13.))
                    .child(img(self.icon.clone()).size(px(38.)))
                    .child(
                        div()
                            .text_size(gpui::rems(25. / 16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("PaperSail"),
                    ),
            )
            .child(
                div()
                    .id("welcome-open")
                    .tab_index(0)
                    .cursor_pointer()
                    .h(px(54.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .bg(c.panel)
                    .rounded(px(6.))
                    .border_1()
                    .border_color(c.line)
                    .hover(move |s| s.bg(c.selection_background(0.09)).border_color(c.accent))
                    .focus(move |s| s.border_color(c.accent))
                    .child(super::header::symbol("\u{e8e5}", 16., c.accent))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .child(tr("打开 PDF 文档")),
                    )
                    .when(!open_key.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(gpui::rems(11. / 16.))
                                .text_color(c.muted)
                                .child(open_key),
                        )
                    })
                    .on_click(cx.listener(|r, _, w, cx| r.pick(w, cx))),
            )
            .child(
                div()
                    .id("welcome-markdown")
                    .tab_index(0)
                    .cursor_pointer()
                    .h(px(46.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .bg(c.panel)
                    .rounded(px(6.))
                    .border_1()
                    .border_color(c.line)
                    .hover(move |s| s.bg(c.selection_background(0.09)).border_color(c.accent))
                    .focus(move |s| s.border_color(c.accent))
                    .child(super::header::symbol("\u{e8a5}", 15., c.muted))
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::MEDIUM)
                            .child(tr("从 Markdown 生成 PDF")),
                    )
                    .child(
                        div()
                            .text_size(gpui::rems(11. / 16.))
                            .text_color(c.muted)
                            .child("Typst"),
                    )
                    .on_click(cx.listener(|r, _, _, cx| r.open_markdown(Vec::new(), cx))),
            );
        if !self.document_tab
            && self
                .workspace
                .upgrade()
                .is_some_and(|ws| ws.read(cx).can_reopen_tab())
        {
            content = content.child(self.button(
                "welcome-reopen-tab",
                tr("恢复刚关闭的标签"),
                c,
                false,
                |_, _, cx| cx.emit(TabRequest::ReopenClosed),
                cx,
            ));
        }
        if self.session.recent.is_empty() {
            content = content.child(
                div()
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(c.muted)
                    .child(tr("也可以将 PDF 或 Markdown 文件拖到窗口中。")),
            );
        } else {
            let list = div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(7.))
                        .pb(px(5.))
                        .text_size(gpui::rems(12. / 16.))
                        .text_color(c.muted)
                        .child(tr("最近打开")),
                )
                .children(
                    self.session
                        .recent
                        .iter()
                        .take(3)
                        .enumerate()
                        .map(|(i, f)| self.recent_row("welcome-file", i, f, c, cx)),
                );
            content = content.child(list);
        }
        div()
            .id("welcome-page")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .p(px(26.))
            .bg(c.paper)
            .child(content.flex_none().my_auto())
            .into_any_element()
    }

    pub(super) fn recent_row(
        &self,
        group: &'static str,
        index: usize,
        entry: &RecentFile,
        c: Colors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let path = entry.path.clone();
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        let parent = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        div()
            .id((group, index))
            .flex_none()
            .h(px(44.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(8.))
            .tab_index(0)
            .cursor_pointer()
            .rounded(px(4.))
            .hover(move |s| s.bg(c.muted.opacity(0.09)))
            .focus(move |s| s.bg(c.selection_background(0.11)))
            .child(super::header::symbol("\u{e8a5}", 14., c.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(gpui::rems(13. / 16.))
                            .child(name),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(c.muted)
                            .text_size(gpui::rems(11. / 16.))
                            .child(parent),
                    ),
            )
            .when_some(entry.position, |el, p| {
                el.child(
                    div()
                        .flex_none()
                        .text_color(c.muted)
                        .text_size(gpui::rems(11. / 16.))
                        .child(crate::tr_format!(
                            "第 {} 页",
                            "Page {}",
                            p.page.saturating_add(1)
                        )),
                )
            })
            .on_click(cx.listener(move |r, _, w, cx| r.open(path.clone(), w, cx)))
    }
}
