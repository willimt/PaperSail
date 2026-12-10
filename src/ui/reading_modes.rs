use super::*;
use crate::preferences::ViewMode;

impl Reader {
    pub(super) fn toggle_reading_modes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.reading_mode_cursor.take().is_none() {
            if self.count == 0 || self.opening || !self.prepare_tool_panel(cx) {
                return;
            }
            self.dismiss_doc_tools();
            self.palette.open = false;
            self.reading_mode_cursor = ViewMode::ALL
                .iter()
                .position(|&mode| mode == self.view_mode);
        }
        w.focus(&self.focus);
        cx.notify();
    }

    fn choose_reading_mode(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.reading_mode_cursor = None;
        w.focus(&self.focus);
        if let Some(&mode) = ViewMode::ALL.get(index) {
            self.set_reading_layout(mode, cx);
        } else {
            self.toggle_zen(w, cx);
        }
        cx.notify();
    }

    pub(super) fn reading_modes_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self.reading_mode_cursor else {
            return false;
        };
        let key = &event.keystroke;
        if key.modifiers.modified() {
            self.reading_mode_cursor = None;
            cx.notify();
            return false;
        }
        let count = ViewMode::ALL.len() + 1;
        match key.key.as_str() {
            "escape" => self.reading_mode_cursor = None,
            "up" => self.reading_mode_cursor = Some((index + count - 1) % count),
            "down" => self.reading_mode_cursor = Some((index + 1) % count),
            "enter" | "space" => self.choose_reading_mode(index, w, cx),
            _ => {
                self.reading_mode_cursor = None;
                cx.notify();
                return false;
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn reading_modes_menu(
        &self,
        cursor: usize,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let anchor = self.anchors.reading_mode.get();
        let available = w.viewport_size().width;
        let width = (w.rem_size() * 19.).min(available - px(16.));
        let left = anchor.right().min(available - px(8.)) - width;
        let layouts = ViewMode::ALL.map(|mode| {
            (
                mode.label(),
                self.prefs.shortcuts.display_primary(mode.shortcut_action()),
                self.view_mode == mode,
            )
        });
        let zen = (
            tr("禅模式"),
            self.prefs
                .shortcuts
                .display_primary(crate::shortcuts::ShortcutAction::ToggleZen),
            self.zen_mode,
        );
        c.popup()
            .id("reading-modes-menu")
            .absolute()
            .left(left.max(px(8.)))
            .top(anchor.bottom() + px(4.))
            .w(width)
            .p_1()
            .flex()
            .flex_col()
            .occlude()
            .shadow_md()
            .on_mouse_down_out(cx.listener(|r, e: &MouseDownEvent, _, cx| {
                if !r.anchors.reading_mode.get().contains(&e.position) {
                    r.reading_mode_cursor = None;
                    cx.notify();
                }
            }))
            .children(layouts.into_iter().chain([zen]).enumerate().map(
                |(i, (label, shortcut, checked))| {
                    div()
                        .id(("reading-mode-choice", i))
                        .flex()
                        .items_center()
                        .h(rems(1.9))
                        .px_2()
                        .gap_2()
                        .rounded_sm()
                        .when(i == ViewMode::ALL.len(), |d| {
                            d.mt_1().border_t_1().border_color(c.line)
                        })
                        .when(i == cursor, |d| d.bg(c.selection_background(0.13)))
                        .cursor_pointer()
                        .child(div().w(px(14.)).flex_none().when(checked, |d| {
                            d.child(header::symbol("\u{e73e}", 12., c.accent))
                        }))
                        .child(div().flex_1().min_w_0().child(label))
                        .when(!shortcut.is_empty(), |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_color(c.muted)
                                    .text_size(rems(11. / 16.))
                                    .child(shortcut),
                            )
                        })
                        .on_mouse_move(cx.listener(move |r, _, _, cx| {
                            if r.reading_mode_cursor != Some(i) {
                                r.reading_mode_cursor = Some(i);
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |r, _, w, cx| r.choose_reading_mode(i, w, cx)))
                },
            ))
    }
}
