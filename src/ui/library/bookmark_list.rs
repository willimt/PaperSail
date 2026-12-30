use super::*;
use crate::find_input::FindInput;

pub(super) struct Rename {
    bookmark: Bookmark,
    input: Entity<FindInput>,
}

#[derive(Clone, Copy, PartialEq)]
enum MenuItem {
    Edit,
    Remove,
}

pub(super) struct BookmarkMenu {
    target: Bookmark,
    anchor: Point<Pixels>,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
    selected: MenuItem,
}

impl Reader {
    fn open_bookmark_menu(
        &mut self,
        target: Bookmark,
        anchor: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_page_interaction();
        let previous_focus = w.focused(cx);
        let focus = cx.focus_handle();
        w.focus(&focus);
        self.library.menu = Some(BookmarkMenu {
            target,
            anchor,
            focus,
            previous_focus,
            selected: MenuItem::Edit,
        });
        cx.notify();
    }

    pub(in crate::ui) fn close_bookmark_menu(&mut self) {
        self.library.menu = None;
    }

    fn dismiss_bookmark_menu(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.library.menu.take() {
            if menu.focus.is_focused(w) {
                w.focus(menu.previous_focus.as_ref().unwrap_or(&self.focus));
            }
            cx.notify();
        }
    }

    fn run_bookmark_menu(&mut self, action: MenuItem, w: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.library.menu.take() else {
            return;
        };
        match action {
            MenuItem::Edit => self.start_bookmark_rename(menu.target, w, cx),
            MenuItem::Remove => {
                w.focus(&self.focus);
                self.delete_bookmark(&menu.target, cx);
            }
        }
        cx.notify();
    }

    pub(in crate::ui) fn bookmark_menu(&self, c: Colors, cx: &Context<Self>) -> Option<Anchored> {
        let menu = self.library.menu.as_ref()?;
        let mut popup = c
            .popup()
            .id("bookmark-menu")
            .track_focus(&menu.focus)
            .occlude()
            .w(px(150.))
            .p(px(4.))
            .flex()
            .flex_col()
            .shadow_md()
            .on_mouse_down_out(cx.listener(|r, _, w, cx| r.dismiss_bookmark_menu(w, cx)))
            .on_key_down(cx.listener(|r, e: &KeyDownEvent, w, cx| {
                let Some(menu) = &mut r.library.menu else {
                    return;
                };
                match e.keystroke.key.as_str() {
                    "up" | "down" => {
                        menu.selected = if menu.selected == MenuItem::Edit {
                            MenuItem::Remove
                        } else {
                            MenuItem::Edit
                        };
                        cx.notify();
                    }
                    "enter" | "space" if !e.is_held => {
                        let action = menu.selected;
                        r.run_bookmark_menu(action, w, cx);
                    }
                    "escape" | "tab" => r.dismiss_bookmark_menu(w, cx),
                    _ => (),
                }
                w.prevent_default();
                cx.stop_propagation();
            }));
        for (action, label, glyph) in [
            (MenuItem::Edit, "编辑", "\u{e70f}"),
            (MenuItem::Remove, "移除书签", "\u{e74d}"),
        ] {
            popup = popup.child(
                div()
                    .id(label)
                    .h(px(28.))
                    .px_2()
                    .flex()
                    .gap_2()
                    .items_center()
                    .rounded_sm()
                    .cursor_pointer()
                    .when(menu.selected == action, |s| s.bg(c.canvas))
                    .on_mouse_move(cx.listener(move |r, _, _, cx| {
                        if let Some(menu) = &mut r.library.menu
                            && menu.selected != action
                        {
                            menu.selected = action;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |r, _, w, cx| r.run_bookmark_menu(action, w, cx)))
                    .child(header::symbol(glyph, 12., c.muted))
                    .child(tr(label)),
            );
        }
        Some(
            anchored()
                .position(menu.anchor)
                .snap_to_window_with_margin(px(6.))
                .child(popup),
        )
    }

    fn start_bookmark_rename(
        &mut self,
        bookmark: Bookmark,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| FindInput::field(bookmark.label(), tr("书签名称"), false, cx));
        input.update(cx, |field, cx| field.select_all(cx));
        w.focus(&input.focus_handle(cx));
        self.library.rename = Some(Rename { bookmark, input });
        cx.notify();
    }

    pub(in crate::ui) fn cancel_bookmark_rename(&mut self) {
        self.library.rename = None;
    }

    fn finish_bookmark_rename(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.library.rename.take() else {
            return;
        };
        if save {
            edit.input
                .update(cx, |input, cx| input.finish_composition(cx));
            let title = edit.input.read(cx).value().trim().to_owned();
            let saved = if title.is_empty() {
                self.message = tr("请输入书签名称").into();
                false
            } else {
                self.rename_bookmark(&edit.bookmark, title, cx)
            };
            if !saved {
                if self.library.marks.contains(&edit.bookmark) {
                    w.focus(&edit.input.focus_handle(cx));
                    self.library.rename = Some(edit);
                } else {
                    w.focus(&self.focus);
                }
                cx.notify();
                return;
            }
        }
        w.focus(&self.focus);
        cx.notify();
    }

    pub(in crate::ui) fn bookmark_rename_focused(&self, w: &Window, cx: &App) -> bool {
        self.library
            .rename
            .as_ref()
            .is_some_and(|edit| edit.input.focus_handle(cx).is_focused(w))
    }

    pub(in crate::ui) fn bookmark_rename_composing(&self, w: &Window, cx: &App) -> bool {
        self.library.rename.as_ref().is_some_and(|edit| {
            edit.input.focus_handle(cx).is_focused(w) && edit.input.read(cx).is_composing()
        })
    }

    pub(in crate::ui) fn bookmark_rename_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(edit) = &self.library.rename else {
            return false;
        };
        if !edit.input.focus_handle(cx).is_focused(w) {
            return false;
        }
        if edit.input.read(cx).is_composing() {
            return true;
        }
        let key = &e.keystroke;
        if self.prefs.shortcuts.matches_any_non_typing(
            key,
            &[
                crate::shortcuts::ShortcutAction::NextTab,
                crate::shortcuts::ShortcutAction::PrevTab,
                crate::shortcuts::ShortcutAction::CloseTab,
                crate::shortcuts::ShortcutAction::OpenPdf,
                crate::shortcuts::ShortcutAction::OpenSettings,
                crate::shortcuts::ShortcutAction::ToggleCommandPalette,
            ],
        ) {
            return false;
        }
        if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
            return true;
        }
        if key.key == "tab" {
            return false;
        }
        if matches!(key.key.as_str(), "enter" | "escape") {
            self.finish_bookmark_rename(key.key == "enter", w, cx);
            w.prevent_default();
            cx.stop_propagation();
        }
        true
    }

    fn jump_to_bookmark(&mut self, mut p: ReadingPosition, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_bookmark_rename();
        if self.count > 0 {
            p.page = p.page.min(self.count - 1);
        } else {
            p.page = 0;
        }
        p.page_count = Some(self.count);
        if self.current_position() != Some(p) {
            self.remember_jump();
        }
        self.scroll_to_page(p.page, cx);
        self.view_mode = p.view_mode.unwrap_or(self.view_mode);
        self.fit_page = p.fit_page;
        self.auto_crop.enabled = p.auto_crop;
        self.clear_temporary_fit();
        self.zoom = p.zoom_mode(self.prefs.default_zoom);
        self.pending_position = Some(p);
        self.finish_sidebar_jump(w);
        cx.notify();
    }

    fn bookmark_action(
        &self,
        id: &'static str,
        label: &'static str,
        c: Colors,
        callback: impl Fn(&mut Reader, &mut Window, &mut Context<Reader>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.button(id, tr(label), c, false, callback, cx)
            .flex_none()
            .h(px(26.))
            .px(px(5.))
            .text_size(rems(12. / 16.))
            .text_color(c.muted)
    }

    fn bookmark_row(&self, index: usize, c: Colors, cx: &Context<Self>) -> Stateful<Div> {
        let mark = &self.library.marks[index];
        let anchor = Rc::new(Cell::new(Point::default()));
        let measured = anchor.clone();
        let row = div()
            .on_children_prepainted(move |children, _, _| {
                if let Some(title) = children.first() {
                    measured.set(title.bottom_left());
                }
            })
            .id(("bookmark-row", index))
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(32.))
            .min_h(rems(1.55))
            .px(px(2.))
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .when(mark.position.page == self.page, |d| {
                d.bg(c.selected)
                    .text_color(c.accent)
                    .font_weight(FontWeight::MEDIUM)
            });
        if let Some(edit) = self
            .library
            .rename
            .as_ref()
            .filter(|edit| edit.bookmark == *mark)
        {
            return row
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(26.))
                        .px_1()
                        .border_1()
                        .rounded(px(6.))
                        .border_color(c.accent)
                        .bg(c.paper)
                        .child(edit.input.clone()),
                )
                .child(self.bookmark_action(
                    "save-name",
                    "保存",
                    c,
                    |r, w, cx| r.finish_bookmark_rename(true, w, cx),
                    cx,
                ))
                .child(self.bookmark_action(
                    "cancel-name",
                    "取消",
                    c,
                    |r, w, cx| r.finish_bookmark_rename(false, w, cx),
                    cx,
                ));
        }

        let label = mark.label();
        let p = mark.position;
        let menu_mark = mark.clone();
        let key_mark = mark.clone();
        row.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |r, e: &MouseDownEvent, w, cx| {
                r.open_bookmark_menu(menu_mark.clone(), e.position, w, cx);
                cx.stop_propagation();
            }),
        )
        .on_key_down(cx.listener(move |r, e: &KeyDownEvent, w, cx| {
            if (e.keystroke.key == "f10" && e.keystroke.modifiers.shift)
                || e.keystroke.key == "menu"
            {
                r.open_bookmark_menu(key_mark.clone(), anchor.get(), w, cx);
                w.prevent_default();
                cx.stop_propagation();
            }
        }))
        .tab_index(0)
        .cursor_pointer()
        .gap_1()
        .px_1()
        .hover(move |s| s.bg(c.canvas))
        .focus(move |s| s.bg(c.selected).border_color(c.accent))
        .child(header::symbol("\u{e8a4}", 12., c.accent))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(file_labels::excerpt(label.clone(), 13.)),
        )
        .when(mark.title.is_some(), |d| {
            d.child(
                div()
                    .flex_none()
                    .text_size(crate::typography::CAPTION)
                    .text_color(c.muted)
                    .child((p.page + 1).to_string()),
            )
        })
        .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(label.clone(), c)).into())
        .on_click(cx.listener(move |r, _, w, cx| r.jump_to_bookmark(p, w, cx)))
    }

    pub(in crate::ui) fn bookmark_list(&self, c: Colors, cx: &Context<Self>) -> AnyElement {
        if self.library.marks.is_empty() {
            let bookmark_key = self
                .prefs
                .shortcuts
                .display_primary(crate::shortcuts::ShortcutAction::ToggleBookmark);
            let empty_hint = if bookmark_key.is_empty() {
                tr("点击命令面板可收藏当前阅读位置").to_owned()
            } else {
                crate::tr_format!(
                    "按 {bookmark_key} 收藏当前阅读位置",
                    "Press {bookmark_key} to bookmark your reading position."
                )
            };
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .px_4()
                .text_center()
                .child(header::symbol("\u{e8a4}", 20., c.muted.opacity(0.45)))
                .child(
                    div()
                        .text_size(gpui::rems(12. / 16.))
                        .text_color(c.muted)
                        .child(empty_hint),
                )
                .into_any_element();
        }
        let list = uniform_list(
            "bookmarks",
            self.library.marks.len(),
            cx.processor(move |r, range: Range<usize>, _, cx| {
                range.map(|i| r.bookmark_row(i, c, cx)).collect()
            }),
        );
        ScrollBar::list(
            "bookmark-scrollbar",
            &self.library.marks_scroll,
            c.muted,
            list,
        )
        .into_any_element()
    }
}
