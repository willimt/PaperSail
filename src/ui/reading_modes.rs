use super::commands::Command;
use super::*;
use crate::preferences::ViewMode;
use crate::shortcuts::ShortcutAction;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewMenu {
    Reading,
    Zoom,
}

struct Choice {
    label: SharedString,
    shortcut: String,
    checked: bool,
    action: Command,
}

impl ViewMenu {
    fn choices(self, r: &Reader) -> Vec<Choice> {
        match self {
            Self::Reading => ViewMode::ALL
                .into_iter()
                .map(|mode| Choice {
                    label: mode.label().into(),
                    shortcut: r.prefs.shortcuts.display_primary(mode.shortcut_action()),
                    checked: mode == r.view_mode,
                    action: Command::ReadingLayout(mode),
                })
                .chain([
                    Choice {
                        label: tr("自动裁剪白边").into(),
                        shortcut: String::new(),
                        checked: r.auto_crop.enabled,
                        action: Command::AutoCrop,
                    },
                    Choice {
                        label: tr("禅模式").into(),
                        shortcut: r.prefs.shortcuts.display_primary(ShortcutAction::ToggleZen),
                        checked: r.zen_mode,
                        action: Command::Zen,
                    },
                ])
                .collect(),
            Self::Zoom => [
                Choice {
                    label: tr("适合宽度").into(),
                    shortcut: String::new(),
                    checked: r.effective_zoom().is_fit_width() && !r.fit_page,
                    action: Command::FitWidth,
                },
                Choice {
                    label: tr("适合整页").into(),
                    shortcut: String::new(),
                    checked: r.fit_page,
                    action: Command::FitPage,
                },
            ]
            .into_iter()
            .chain([50, 75, 100, 125, 150, 200].map(|percent| Choice {
                label: format!("{percent}%").into(),
                shortcut: if percent == 100 {
                    r.prefs.shortcuts.display_primary(ShortcutAction::ResetZoom)
                } else {
                    String::new()
                },
                checked: r.effective_zoom() == Zoom::Percent(percent) && !r.fit_page,
                action: Command::ZoomPercent(percent),
            }))
            .collect(),
        }
    }

    fn anchor(self, r: &Reader) -> Bounds<Pixels> {
        match self {
            Self::Reading => r.anchors.reading_mode.get(),
            Self::Zoom => r.anchors.zoom.get(),
        }
    }
}

impl Reader {
    pub(super) fn menu_open(&self, menu: ViewMenu) -> bool {
        self.view_menu.is_some_and(|(current, _)| current == menu)
    }

    pub(super) fn toggle_view_menu(
        &mut self,
        menu: ViewMenu,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu_open(menu) {
            self.view_menu = None;
        } else {
            if self.count == 0 || self.opening || !self.prepare_tool_panel(cx) {
                return;
            }
            self.dismiss_doc_tools();
            self.palette.mode = None;
            let selected = menu
                .choices(self)
                .iter()
                .position(|item| item.checked)
                .unwrap_or(0);
            self.view_menu = Some((menu, selected));
        }
        w.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn view_menu_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((menu, index)) = self.view_menu.take() else {
            return false;
        };
        if event.keystroke.modifiers.modified() {
            cx.notify();
            return false;
        }
        let choices = menu.choices(self);
        let count = choices.len();
        match event.keystroke.key.as_str() {
            "escape" => {}
            "up" => self.view_menu = Some((menu, (index + count - 1) % count)),
            "down" => self.view_menu = Some((menu, (index + 1) % count)),
            "home" => self.view_menu = Some((menu, 0)),
            "end" => self.view_menu = Some((menu, count - 1)),
            "enter" | "space" => self.run_command(choices[index].action, w, cx),
            _ => {
                cx.notify();
                return false;
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn view_menu_popup(
        &self,
        menu: ViewMenu,
        cursor: usize,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let anchor = menu.anchor(self);
        let available = w.viewport_size().width;
        let zoom = menu == ViewMenu::Zoom;
        let width = (w.rem_size() * if zoom { 10. } else { 19. })
            .max(px(152.))
            .min(available - px(16.));
        let left = anchor.right().min(available - px(8.)) - width;
        let separator = if zoom { 2 } else { ViewMode::ALL.len() };
        let choices = menu.choices(self);
        // Zoom opens upwards. Leave the title bar and caption buttons available.
        let chrome = if zoom {
            self.title_bar_height() + footer::HEIGHT + 30.
        } else {
            68.
        };
        let row_height = (w.rem_size() * 1.85)
            .max(px(30.))
            .min((w.viewport_size().height - px(chrome)) / choices.len() as f32);
        c.popup()
            .id("view-menu")
            .absolute()
            .left(left.max(px(8.)))
            .when(zoom, |d| d.bottom(px(footer::HEIGHT + 4.)))
            .when(!zoom, |d| d.top(anchor.bottom() + px(4.)))
            .w(width)
            .p(px(5.))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(cx.listener(move |r, e: &MouseDownEvent, _, cx| {
                if !menu.anchor(r).contains(&e.position) {
                    r.view_menu = None;
                    cx.notify();
                }
            }))
            .children(choices.into_iter().enumerate().map(|(i, choice)| {
                div()
                    .id(("view-choice", i))
                    .flex()
                    .items_center()
                    .h(row_height)
                    .px_2()
                    .gap_2()
                    .rounded(px(6.))
                    .when(i == separator, |d| {
                        d.mt_1().border_t_1().border_color(c.hairline())
                    })
                    .when(i == cursor, |d| d.bg(c.selected))
                    .cursor_pointer()
                    .child(div().w(px(14.)).flex_none().when(choice.checked, |d| {
                        d.child(header::symbol("\u{e73e}", 12., c.accent))
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(choice.label))
                    .when(!choice.shortcut.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_color(c.muted)
                                .text_size(rems(11. / 16.))
                                .child(choice.shortcut),
                        )
                    })
                    .on_mouse_move(cx.listener(move |r, _, _, cx| {
                        // A final mouse move can arrive after the click dismissed this menu.
                        if let Some((active, current)) = &mut r.view_menu
                            && *active == menu
                            && *current != i
                        {
                            *current = i;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |r, _, w, cx| {
                        r.view_menu = None;
                        r.run_command(choice.action, w, cx);
                    }))
            }))
    }
}
