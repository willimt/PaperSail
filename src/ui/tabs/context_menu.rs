use super::*;
use crate::i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TabMenuAction {
    Save,
    SaveCopy,
    CopyPath,
    Reveal,
    Close,
    CloseOthers,
    CloseRight,
    ReopenClosed,
}

impl TabMenuAction {
    const ITEMS: [(Self, &'static str); 8] = [
        (Self::Save, "保存到原文件"),
        (Self::SaveCopy, "另存副本…"),
        (Self::CopyPath, "复制文件路径"),
        (Self::Reveal, "在文件资源管理器中显示"),
        (Self::Close, "关闭此标签"),
        (Self::CloseOthers, "关闭其他标签"),
        (Self::CloseRight, "关闭右侧标签"),
        (Self::ReopenClosed, "恢复刚关闭的标签"),
    ];

    fn enabled(self, ws: &Workspace, index: usize, cx: &App) -> bool {
        let reader = ws.tabs[index].reader.read(cx);
        match self {
            Self::Save | Self::SaveCopy => {
                reader.count > 0
                    && !reader.saving_annotations()
                    && (self == Self::SaveCopy || reader.has_edits_to_save())
            }
            Self::CopyPath | Self::Reveal => true,
            Self::ReopenClosed => ws.can_reopen_tab(),
            Self::Close => !reader.saving_annotations(),
            Self::CloseOthers => {
                ws.tabs.len() > 1
                    && ws
                        .tabs
                        .iter()
                        .enumerate()
                        .all(|(i, tab)| i == index || !tab.reader.read(cx).saving_annotations())
            }
            Self::CloseRight => {
                let right = &ws.tabs[index + 1..];
                !right.is_empty()
                    && right
                        .iter()
                        .all(|tab| !tab.reader.read(cx).saving_annotations())
            }
        }
    }
}

pub(super) struct TabMenu {
    pub(super) target: EntityId,
    anchor: Point<Pixels>,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
    selected: Option<TabMenuAction>,
}

impl Workspace {
    pub(super) fn open_tab_menu(
        &mut self,
        target: EntityId,
        anchor: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.confirming_close || !self.tabs.iter().any(|tab| tab.reader.entity_id() == target) {
            return;
        }
        self.dismiss_tab_menu(window, cx);
        let previous_focus = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.tab_menu = Some(TabMenu {
            target,
            anchor,
            focus,
            previous_focus,
            selected: None,
        });
        cx.notify();
    }

    pub(super) fn dismiss_tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.tab_menu.take() {
            if menu.focus.is_focused(window) {
                if let Some(previous) = menu.previous_focus {
                    window.focus(&previous);
                } else {
                    self.current().read(cx).restore_tab_focus(window, cx);
                }
            }
            cx.notify();
        }
    }

    fn select_menu_item(&mut self, selected: Option<TabMenuAction>, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.tab_menu
            && menu.selected != selected
        {
            menu.selected = selected;
            cx.notify();
        }
    }

    fn invoke_menu_item(
        &mut self,
        action: TabMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.tab_menu.as_ref().map(|menu| menu.target) else {
            return;
        };
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.reader.entity_id() == target)
        else {
            self.dismiss_tab_menu(window, cx);
            return;
        };
        if !self.confirming_close && action.enabled(self, index, cx) {
            self.dismiss_tab_menu(window, cx);
            self.run_tab_menu_action(target, action, window, cx);
        }
    }

    fn on_menu_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = &self.tab_menu else { return };
        window.prevent_default();
        cx.stop_propagation();
        let key = event.keystroke.key.as_str();
        match key {
            "escape" | "tab" => self.dismiss_tab_menu(window, cx),
            "enter" | "space" => {
                if let Some(action) = menu.selected {
                    self.invoke_menu_item(action, window, cx);
                }
            }
            "home" | "end" | "up" | "down" => {
                let Some(index) = self
                    .tabs
                    .iter()
                    .position(|tab| tab.reader.entity_id() == menu.target)
                else {
                    self.dismiss_tab_menu(window, cx);
                    return;
                };
                let items: Vec<_> = TabMenuAction::ITEMS
                    .into_iter()
                    .map(|(action, _)| action)
                    .filter(|action| action.enabled(self, index, cx))
                    .collect();
                let current = items.iter().position(|item| Some(*item) == menu.selected);
                let last = items.len() - 1; // The path commands are always available.
                let next = match key {
                    "home" => 0,
                    "end" => last,
                    "up" => current.and_then(|i| i.checked_sub(1)).unwrap_or(last),
                    _ => current.filter(|&i| i < last).map_or(0, |i| i + 1),
                };
                self.select_menu_item(Some(items[next]), cx);
            }
            _ => {}
        }
    }

    pub(super) fn render_tab_menu(&self, window: &Window, cx: &Context<Self>) -> Option<Anchored> {
        let menu = self.tab_menu.as_ref()?;
        let index = self
            .tabs
            .iter()
            .position(|tab| tab.reader.entity_id() == menu.target)?;
        let c = self.current().read(cx).colors(window);
        let shortcuts = &self.current().read(cx).prefs.shortcuts;
        let mut popup = c
            .popup()
            .id("tab-context-menu")
            .track_focus(&menu.focus)
            .occlude()
            .w(px(260.))
            .p(px(5.))
            .flex()
            .flex_col()
            .text_size(gpui::rems(13. / 16.))
            .text_color(c.ink)
            .shadow_md()
            .on_mouse_down_out(cx.listener(|ws, _, w, cx| ws.dismiss_tab_menu(w, cx)))
            .on_key_down(cx.listener(Self::on_menu_key));
        for (position, (action, label)) in TabMenuAction::ITEMS.into_iter().enumerate() {
            let enabled = action.enabled(self, index, cx);
            if matches!(action, TabMenuAction::CopyPath | TabMenuAction::Close) {
                popup = popup.child(div().mx(px(5.)).my(px(3.)).h(px(1.)).bg(c.line));
            }
            popup = popup.child(
                div()
                    .id(("tab-menu-action", position))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(10.))
                    .rounded_sm()
                    .whitespace_nowrap()
                    .when(!enabled, |d| d.text_color(c.muted.opacity(0.55)))
                    .when(enabled && menu.selected == Some(action), |d| d.bg(c.canvas))
                    .on_mouse_move(cx.listener(move |ws, _, _, cx| {
                        ws.select_menu_item(enabled.then_some(action), cx)
                    }))
                    .when(enabled, |d| {
                        d.cursor_pointer().on_click(
                            cx.listener(move |ws, _, w, cx| ws.invoke_menu_item(action, w, cx)),
                        )
                    })
                    .child(super::super::header::symbol(
                        match action {
                            TabMenuAction::Save => "\u{e74e}",
                            TabMenuAction::SaveCopy => "\u{e792}",
                            TabMenuAction::CopyPath => "\u{e8c8}",
                            TabMenuAction::Reveal => "\u{e838}",
                            TabMenuAction::Close => "\u{e711}",
                            TabMenuAction::CloseOthers | TabMenuAction::CloseRight => "\u{e8c4}",
                            TabMenuAction::ReopenClosed => "\u{e7a7}",
                        },
                        12.,
                        if enabled {
                            c.muted
                        } else {
                            c.muted.opacity(0.55)
                        },
                    ))
                    .child(div().flex_1().child(tr(label)))
                    .when_some(
                        if action == TabMenuAction::Close && index == self.active {
                            Some(
                                shortcuts
                                    .display_primary(crate::shortcuts::ShortcutAction::CloseTab),
                            )
                        } else if action == TabMenuAction::ReopenClosed {
                            Some(
                                shortcuts.display_primary(
                                    crate::shortcuts::ShortcutAction::ReopenClosedTab,
                                ),
                            )
                        } else {
                            None
                        }
                        .filter(|keys| !keys.is_empty()),
                        |d, keys| {
                            d.child(
                                div()
                                    .text_size(gpui::rems(11. / 16.))
                                    .text_color(c.muted)
                                    .child(keys),
                            )
                        },
                    ),
            );
        }
        Some(
            anchored()
                .position(menu.anchor)
                .snap_to_window_with_margin(px(6.))
                .child(popup),
        )
    }
}
