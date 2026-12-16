use super::*;

impl Reader {
    pub(super) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.view_menu_key(event, window, cx) {
            return;
        }
        if self.bookmark_rename_key(event, window, cx) {
            return;
        }
        if self.selection_menu_key(event, window, cx) {
            return;
        }
        let k = &event.keystroke;
        if k.modifiers.control && !k.modifiers.alt && !k.modifiers.shift && k.key == "," {
            if !event.is_held {
                if self.palette.mode.is_some() {
                    self.restore_tab_focus(window, cx);
                }
                self.open_settings(None, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.page_entry_key(event, window, cx) {
            return;
        }
        if self.snapshot_key(event, window, cx) {
            return;
        }
        if self.palette.mode.is_some() && self.palette_key(event, window, cx) {
            return;
        }
        if self.unlock_key(event, window, cx) {
            return;
        }
        if self.doc_tools_key(event, window, cx) {
            return;
        }
        let editing_query =
            self.search.visible && self.search.input.focus_handle(cx).is_focused(window);
        if editing_query {
            if self.search.input.read(cx).is_composing() {
                return;
            }
            if k.key == "escape" {
                self.close_search(window, cx);
                cx.stop_propagation();
                return;
            }
        }
        if self.markup_key(event, window, cx) {
            return;
        }
        if self.note_key(event, window, cx) {
            return;
        }
        if (!editing_query || commands::Mode::shortcut(k, self.count > 0).is_some())
            && self.palette_key(event, window, cx)
        {
            return;
        }
        match (k.modifiers.control, k.key.as_str()) {
            (false, "delete")
                if !editing_query
                    && self.focus.is_focused(window)
                    && self.selected_mark_editable() =>
            {
                self.remove_selected_mark(cx);
            }
            (false, "escape") if !editing_query && self.selected_mark_color().is_some() => {
                self.clear_selected_mark();
                cx.notify();
            }
            (true, "h") if k.modifiers.shift && !k.modifiers.alt && !editing_query => {
                self.mark_selection(cx);
            }
            (true, "z") if !k.modifiers.alt && !editing_query => {
                self.step_annotation_history(k.modifiers.shift, cx);
            }
            (true, "y") if !k.modifiers.alt && !editing_query => {
                self.step_annotation_history(true, cx);
            }
            (true, "s") if !k.modifiers.alt && !editing_query && !event.is_held => {
                self.save_annotations(window, cx);
            }
            (true, "c") if !editing_query && !k.modifiers.alt => self.copy_selection(cx),
            (true, "f") if self.count > 0 => self.show_search(window, cx),
            (false, "enter") if editing_query => self.step_search(k.modifiers.shift, cx),
            (false, "up" | "down") if editing_query && !k.modifiers.modified() => {
                self.step_search(k.key == "up", cx)
            }
            (false, "f3") if self.search.visible => self.step_search(k.modifiers.shift, cx),
            (false, "f12") if !event.is_held => self.toggle_pages(window, cx),
            (false, "tab") => {
                if k.modifiers.shift {
                    window.focus_prev()
                } else {
                    window.focus_next()
                }
            }
            (true, "tab") if !k.modifiers.alt => cx.emit(TabRequest::Cycle(k.modifiers.shift)),
            (true, "w") if !k.modifiers.alt && !k.modifiers.shift && !event.is_held => {
                cx.emit(TabRequest::Close)
            }
            (true, "o") if !k.modifiers.alt && !k.modifiers.shift && !event.is_held => {
                self.pick(window, cx)
            }
            (true, "+" | "=") if !k.modifiers.alt => self.resize_page(25, window, cx),
            (true, "-") if !k.modifiers.alt => self.resize_page(-25, window, cx),
            (true, "0") if !k.modifiers.alt => self.reset_zoom(cx),
            (false, "escape") => {
                if self.definition.is_some() {
                    self.cancel_page_interaction();
                    cx.notify();
                } else if !editing_query
                    && !self.focus_mode
                    && window.viewport_size().width < px(820.)
                    && self.sidebar_visible(window)
                {
                    self.toggle_pages(window, cx);
                } else if self.selection.desired.is_some() && !editing_query {
                    self.selection = Default::default();
                    cx.notify();
                } else if self.search.visible {
                    self.close_search(window, cx);
                } else if self.zen_mode && !event.is_held {
                    self.toggle_zen(window, cx);
                }
            }
            (false, "left" | "right")
                if k.modifiers.alt && !k.modifiers.shift && !k.modifiers.platform =>
            {
                self.step_link_history(k.key == "right", window, cx);
            }
            _ if editing_query => return,
            _ if k.modifiers.alt || k.modifiers.platform || k.modifiers.shift => return,
            (false, "right") => self.turn(1, window, cx),
            (false, "left") => self.turn(-1, window, cx),
            (false, "pageup" | "pagedown") => {
                if let Some(page) = viewport::adjacent_spread(
                    self.view_mode,
                    self.page,
                    self.count,
                    k.key == "pagedown",
                ) {
                    self.scroll_to_page(page, cx);
                }
            }
            (false, "home") if self.count > 0 => self.go_to(0, cx),
            (false, "end") if self.count > 0 => self.go_to(self.count - 1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}
