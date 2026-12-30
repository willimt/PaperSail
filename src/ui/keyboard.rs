use super::*;
use crate::shortcuts::ShortcutAction;

impl Reader {
    pub(super) fn is_text_input_focused(&self, window: &Window, cx: &App) -> bool {
        (self.search.visible && self.search.input.focus_handle(cx).is_focused(window))
            || self.translation_editor_focused(window, cx)
            || (self.palette.mode.is_some()
                && self.palette.input.focus_handle(cx).is_focused(window))
            || self
                .page_entry
                .as_ref()
                .is_some_and(|e| e.input.focus_handle(cx).is_focused(window))
            || self
                .unlock
                .as_ref()
                .is_some_and(|u| u.input.focus_handle(cx).is_focused(window))
            || (self.tools.visible
                && self
                    .tools
                    .range
                    .as_ref()
                    .is_some_and(|i| i.focus_handle(cx).is_focused(window)))
            || self.bookmark_rename_focused(window, cx)
            || self.note_draft_focused(window, cx)
            || self.text_box_focused(window, cx)
    }

    pub(super) fn is_text_input_composing(&self, window: &Window, cx: &App) -> bool {
        (self.search.visible
            && self.search.input.focus_handle(cx).is_focused(window)
            && self.search.input.read(cx).is_composing())
            || self.translation_editor_composing(window, cx)
            || (self.palette.mode.is_some()
                && self.palette.input.focus_handle(cx).is_focused(window)
                && self.palette.input.read(cx).is_composing())
            || self.page_entry.as_ref().is_some_and(|e| {
                e.input.focus_handle(cx).is_focused(window) && e.input.read(cx).is_composing()
            })
            || self.unlock.as_ref().is_some_and(|u| {
                u.input.focus_handle(cx).is_focused(window) && u.input.read(cx).is_composing()
            })
            || (self.tools.visible
                && self.tools.range.as_ref().is_some_and(|i| {
                    i.focus_handle(cx).is_focused(window) && i.read(cx).is_composing()
                }))
            || self.bookmark_rename_composing(window, cx)
            || self.note_draft_composing(window, cx)
            || self.text_box_composing(window, cx)
    }

    pub(super) fn has_active_draft(&self) -> bool {
        self.notes.has_active_draft() || self.markup.has_active_text_editor()
    }

    pub(super) fn has_active_menu(&self) -> bool {
        self.view_menu.is_some()
            || self.palette.mode.is_some()
            || self.selection.menu_at.is_some()
            || self.library.menu_open()
    }

    pub(super) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_link_preview(window, cx);
        if self.view_menu_key(event, window, cx) {
            return;
        }
        if self.bookmark_rename_key(event, window, cx) {
            return;
        }
        if self.selection_menu_key(event, window, cx) {
            return;
        }
        if self.snapshot_key(event, window, cx) {
            return;
        }
        let k = &event.keystroke;
        if k.key == "escape" && !k.modifiers.modified() && self.cancel_translation_drag(cx) {
            cx.stop_propagation();
            return;
        }
        if !self.is_text_input_composing(window, cx)
            && self.prefs.shortcuts.matches_in_context(
                ShortcutAction::OpenSettings,
                k,
                self.is_text_input_focused(window, cx),
            )
        {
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
        if self.palette.mode.is_some() && self.palette_key(event, window, cx, true) {
            return;
        }
        if self.unlock_key(event, window, cx) {
            return;
        }
        if self.doc_tools_key(event, window, cx) {
            return;
        }
        let editing_search =
            self.search.visible && self.search.input.focus_handle(cx).is_focused(window);
        if editing_search {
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
        let editing_translation = self.translation_editor_focused(window, cx);
        let editing_query = editing_search || editing_translation;
        if editing_translation && self.translation_editor_composing(window, cx) {
            return;
        }
        if self.palette_key(event, window, cx, editing_query) {
            return;
        }

        let shortcuts = &self.prefs.shortcuts;
        if !editing_query
            && self.focus.is_focused(window)
            && self.selected_mark_editable()
            && shortcuts.matches(ShortcutAction::DeleteSelectedMarkup, k)
        {
            self.remove_selected_mark(cx);
        } else if !editing_query
            && !k.modifiers.modified()
            && k.key == "escape"
            && self.selected_mark_color().is_some()
        {
            self.clear_selected_mark();
            cx.notify();
        } else if shortcuts.matches_in_context(ShortcutAction::FindInTabs, k, editing_query)
            && self.count > 0
        {
            if !event.is_held {
                self.find_in_tabs(cx);
            }
        } else if shortcuts.matches_in_context(ShortcutAction::Find, k, editing_query)
            && self.count > 0
        {
            self.show_search(window, cx);
        } else if editing_search
            && !k.modifiers.control
            && !k.modifiers.alt
            && !k.modifiers.platform
            && k.key == "enter"
        {
            self.step_search(k.modifiers.shift, window, cx);
        } else if editing_search
            && !k.modifiers.modified()
            && matches!(k.key.as_str(), "up" | "down")
        {
            self.step_search(k.key == "up", window, cx);
        } else if shortcuts.matches_in_context(ShortcutAction::FindNext, k, editing_query)
            && self.search.visible
        {
            self.step_search(false, window, cx);
        } else if shortcuts.matches_in_context(ShortcutAction::FindPrev, k, editing_query)
            && self.search.visible
        {
            self.step_search(true, window, cx);
        } else if shortcuts.matches_in_context(ShortcutAction::ToggleSidebar, k, editing_query)
            && !event.is_held
        {
            self.toggle_pages(window, cx);
        } else if !k.modifiers.control
            && !k.modifiers.alt
            && !k.modifiers.platform
            && k.key == "tab"
        {
            if k.modifiers.shift {
                window.focus_prev();
            } else {
                window.focus_next();
            }
        } else if shortcuts.matches_in_context(ShortcutAction::NextTab, k, editing_query) {
            cx.emit(TabRequest::Cycle(false));
        } else if shortcuts.matches_in_context(ShortcutAction::PrevTab, k, editing_query) {
            cx.emit(TabRequest::Cycle(true));
        } else if !event.is_held
            && let Some(back) =
                shortcuts.tab_move_direction(k, self.is_text_input_focused(window, cx))
            && self.can_move_tab(back, cx)
        {
            cx.emit(TabRequest::MoveTab(back));
        } else if shortcuts.matches_in_context(ShortcutAction::CloseTab, k, editing_query)
            && !event.is_held
        {
            cx.emit(TabRequest::Close);
        } else if shortcuts.matches_in_context(ShortcutAction::OpenPdf, k, editing_query)
            && !event.is_held
        {
            self.pick(window, cx);
        } else if shortcuts.matches_in_context(ShortcutAction::ZoomIn, k, editing_query) {
            self.resize_page(25, window, cx);
        } else if shortcuts.matches_in_context(ShortcutAction::ZoomOut, k, editing_query) {
            self.resize_page(-25, window, cx);
        } else if shortcuts.matches_in_context(ShortcutAction::ResetZoom, k, editing_query) {
            self.reset_zoom(cx);
        } else if !editing_translation
            && shortcuts.matches_in_context(ShortcutAction::NavBack, k, editing_search)
        {
            self.step_link_history(false, window, cx);
        } else if !editing_translation
            && shortcuts.matches_in_context(ShortcutAction::NavForward, k, editing_search)
        {
            self.step_link_history(true, window, cx);
        } else if !k.modifiers.modified() && k.key == "escape" {
            let toolbar_visible = self.translation.toolbar_at.is_some()
                && self.prefs.ai.selection_toolbar
                && self.has_selection()
                && self.selection.menu_at.is_none()
                && self.definition.is_none();
            if toolbar_visible {
                self.hide_selection_toolbar();
                cx.notify();
            } else if editing_translation {
                self.close_translation_popup_if_open(cx);
                window.focus(&self.focus);
                cx.notify();
            } else if self.close_translation_popup_if_open(cx) {
                cx.notify();
            } else if self.definition.is_some() {
                self.cancel_page_interaction();
                cx.notify();
            } else if !editing_query
                && !self.focus_mode
                && super::sidebar::overlays_document(f32::from(window.viewport_size().width))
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
            } else if !self.zen_mode && window.is_fullscreen() && !event.is_held {
                self.toggle_focus(window, cx);
            }
        } else if editing_query {
            return;
        } else if shortcuts.matches(ShortcutAction::HighlightSelection, k) {
            self.mark_selection(cx);
        } else if shortcuts.matches(ShortcutAction::UndoAnnotation, k) {
            self.step_annotation_history(false, cx);
        } else if shortcuts.matches(ShortcutAction::RedoAnnotation, k) {
            self.step_annotation_history(true, cx);
        } else if shortcuts.matches(ShortcutAction::SaveAnnotatedCopy, k) && !event.is_held {
            self.save_annotations(window, cx);
        } else if shortcuts.matches(ShortcutAction::SmartCopySelection, k) {
            self.smart_copy_selection(cx);
        } else if shortcuts.matches(ShortcutAction::CopySelection, k) {
            self.copy_selection(cx);
        } else if shortcuts.matches(ShortcutAction::TranslateSelection, k) && !event.is_held {
            self.translate_selection(cx);
        } else if shortcuts.matches(ShortcutAction::ToggleSnapshot, k) && !event.is_held {
            self.toggle_snapshot(window, cx);
        } else if shortcuts.matches(ShortcutAction::NextPage, k) {
            self.turn(1, window, cx);
        } else if shortcuts.matches(ShortcutAction::PrevPage, k) {
            self.turn(-1, window, cx);
        } else if shortcuts.matches(ShortcutAction::PrevSpread, k) {
            if let Some(page) =
                viewport::adjacent_spread(self.view_mode, self.page, self.count, false)
            {
                self.scroll_to_page(page, cx);
            }
        } else if shortcuts.matches(ShortcutAction::NextSpread, k) {
            if let Some(page) =
                viewport::adjacent_spread(self.view_mode, self.page, self.count, true)
            {
                self.scroll_to_page(page, cx);
            }
        } else if shortcuts.matches(ShortcutAction::FirstPage, k) && self.count > 0 {
            self.go_to(0, cx);
        } else if shortcuts.matches(ShortcutAction::LastPage, k) && self.count > 0 {
            self.go_to(self.count - 1, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }
}
