use super::*;
use crate::pdf::highlights::TextStyle;
use crate::ui::reference::ReferenceTarget;

#[derive(Clone, Copy)]
pub(super) struct MenuReference {
    target: ReferenceTarget,
    standalone: bool,
}

#[derive(Clone, Copy)]
enum Action {
    Reference(ReferenceTarget),
    Lookup,
    Translate,
    Copy,
    SmartCopy,
    Mark(TextStyle),
    Color,
    Bookmark,
    Remove,
}

const SELECTION: &[Action] = &[
    Action::Lookup,
    Action::Translate,
    Action::Copy,
    Action::SmartCopy,
    Action::Mark(TextStyle::Highlight),
    Action::Mark(TextStyle::Underline),
    Action::Mark(TextStyle::Squiggly),
    Action::Mark(TextStyle::Strike),
    Action::Color,
    Action::Bookmark,
];

const EDIT: &[Action] = &[Action::Color, Action::Remove];
const COLORS: &[(&str, [u8; 3])] = &[
    ("黄色", [255, 213, 74]),
    ("绿色", [66, 169, 107]),
    ("蓝色", [65, 136, 212]),
    ("紫色", [153, 104, 197]),
    ("红色", [212, 72, 80]),
    ("深灰色", [52, 61, 74]),
];

// Size a row from its actual label and the user's active shortcut. The
// swatch, gap, panel padding and borders must also fit at large UI sizes.
fn menu_dimensions(
    view: Size<Pixels>,
    rem: Pixels,
    widest: f32,
    rows: usize,
    has_picker: bool,
) -> (Pixels, Pixels) {
    let width = px((widest.ceil() + 64.).max(224.)).min(view.width - px(12.));
    let picker = if has_picker {
        rem * 1.1 + px(32.)
    } else {
        px(0.)
    };
    let available = view.height - px(12. + 12. + 14.) - picker;
    let height = (rem * 1.45)
        .max(px(30.))
        .min(available / rows.max(1) as f32);
    (width, height)
}

impl Action {
    fn labels(self, reader: &Reader) -> (&'static str, Option<String>) {
        let label = match self {
            Action::Reference(_) => "在参考页打开",
            Action::Lookup => "查词",
            Action::Translate => "AI 翻译",
            Action::Copy => "复制选区",
            Action::SmartCopy => "智能复制",
            Action::Mark(style) => style.label(),
            Action::Bookmark => "新建书签",
            Action::Remove => "移除标记",
            Action::Color => "标记颜色",
        };
        let shortcut = match self {
            Action::Lookup => Some(crate::shortcuts::ShortcutAction::LookupSelection),
            Action::Translate => Some(crate::shortcuts::ShortcutAction::TranslateSelection),
            Action::Copy => Some(crate::shortcuts::ShortcutAction::CopySelection),
            Action::SmartCopy => Some(crate::shortcuts::ShortcutAction::SmartCopySelection),
            Action::Mark(TextStyle::Highlight) => {
                Some(crate::shortcuts::ShortcutAction::HighlightSelection)
            }
            Action::Remove => Some(crate::shortcuts::ShortcutAction::DeleteSelectedMarkup),
            _ => None,
        }
        .map(|act| reader.prefs.shortcuts.display_primary(act))
        .filter(|keys| !keys.is_empty());
        (tr(label), shortcut)
    }

    fn enabled(self, reader: &Reader) -> bool {
        let selection = reader.selection.result.as_ref();
        match self {
            Self::Reference(_) => true,
            Self::Lookup | Self::Translate | Self::Bookmark => selection.is_some(),
            Self::Copy => selection.is_some_and(|s| s.can_copy),
            Self::SmartCopy => reader.can_smart_copy(),
            Self::Color | Self::Remove if reader.selected_mark_color().is_some() => {
                reader.selected_mark_editable() && !reader.saving_annotations()
            }
            Self::Mark(_) | Self::Color | Self::Remove => {
                reader.can_annotate && !reader.saving_annotations()
            }
        }
    }

    fn run(self, reader: &mut Reader, w: &mut Window, cx: &mut Context<Reader>) {
        if !self.enabled(reader) {
            return;
        }
        match self {
            Self::Reference(target) => reader.open_reference_target(target, w, cx),
            Self::Lookup => reader.define_selection(cx),
            Self::Translate => {
                let anchor = reader.selection.menu_at.take();
                reader.translate_selection_at(anchor, cx);
            }
            Self::Copy => reader.copy_selection(cx),
            Self::SmartCopy => reader.smart_copy_selection(cx),
            Self::Mark(style) => reader.mark_selection_with(style, cx),
            Self::Bookmark => reader.bookmark_selection(cx),
            Self::Remove => reader.remove_selected_mark(cx),
            Self::Color => {
                reader.cycle_mark_color(1, cx);
                return;
            }
        }
        reader.selection.menu_at = None;
        cx.notify();
    }
}

impl Reader {
    fn mark_menu_items(&self) -> Vec<Action> {
        let reference = self.selection.menu_reference;
        let regular = if reference.is_some_and(|r| r.standalone) {
            &[][..]
        } else if self.selected_mark_color().is_some() {
            EDIT
        } else {
            SELECTION
        };
        reference
            .map(|r| Action::Reference(r.target))
            .into_iter()
            .chain(regular.iter().copied())
            .collect()
    }

    pub(in crate::ui) fn reference_target_menu(
        &mut self,
        target: ReferenceTarget,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_page_interaction();
        self.selection.menu_reference = Some(MenuReference {
            target,
            standalone: true,
        });
        self.selection.menu_at = Some(at);
        self.selection.menu_selected = 0;
        w.focus(&self.focus);
        cx.stop_propagation();
        cx.notify();
    }

    fn set_menu_color(&mut self, color: [u8; 3], cx: &mut Context<Self>) {
        if !Action::Color.enabled(self) {
            return;
        }
        if self.selected_mark_color().is_some() {
            self.recolor_selected_mark(color, cx);
        } else {
            self.selection.mark_color = Some(color);
        }
        cx.notify();
    }

    fn cycle_mark_color(&mut self, step: isize, cx: &mut Context<Self>) {
        let current = self.selected_mark_color().or(self.selection.mark_color);
        let i = COLORS.iter().position(|(_, c)| Some(*c) == current);
        let next = i.map_or(0, |i| {
            (i as isize + step).rem_euclid(COLORS.len() as isize) as usize
        });
        self.set_menu_color(COLORS[next].1, cx);
    }

    pub(in crate::ui) fn selection_right_click(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opening || self.markup_active() || self.notes.placing {
            return;
        }
        self.hide_selection_toolbar();
        let point = self.text_point(event.position, false);
        let link = point.and_then(|p| {
            let hit = links::hit(&self.cache.get(&p.page)?.links, p.x as f32, p.y as f32)?;
            match hit.target {
                crate::pdf::links::LinkAction::Internal(link) => Some(ReferenceTarget::Link(link)),
                _ => None,
            }
        });
        let in_selection = (link.is_none() && self.selection.task.is_some())
            || point.is_some_and(|p| {
                self.selection
                    .result
                    .as_ref()
                    .is_some_and(|s| s.contains(p))
            });
        if in_selection {
            self.clear_selected_mark();
            self.selection.menu_reference = link.map(|target| MenuReference {
                target,
                standalone: false,
            });
            window.focus(&self.focus);
            self.request_lookup(LookupAction::Menu(event.position), cx);
            cx.stop_propagation();
        } else if self.select_mark_at(event.position) {
            self.selection = Selection::default();
            self.selection.menu_reference = link.map(|target| MenuReference {
                target,
                standalone: false,
            });
            self.selection.menu_at = Some(event.position);
            window.focus(&self.focus);
            cx.stop_propagation();
            cx.notify();
        } else if let Some(target) = link {
            self.reference_target_menu(target, event.position, window, cx);
        }
    }

    pub(in crate::ui) fn selection_menu_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.selection.menu_at.is_none() {
            return false;
        }
        let items = self.mark_menu_items();
        self.selection.menu_selected = self.selection.menu_selected.min(items.len() - 1);
        if self.selected_mark_color().is_some()
            && self.prefs.shortcuts.matches(
                crate::shortcuts::ShortcutAction::DeleteSelectedMarkup,
                &event.keystroke,
            )
        {
            Action::Remove.run(self, window, cx);
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        let modified = event.keystroke.modifiers.modified();
        match event.keystroke.key.as_str() {
            "escape" if !modified => self.selection.menu_at = None,
            "enter" | "space" if !modified => {
                items[self.selection.menu_selected].run(self, window, cx)
            }
            key @ ("left" | "right")
                if !modified && matches!(items[self.selection.menu_selected], Action::Color) =>
            {
                self.cycle_mark_color(if key == "right" { 1 } else { -1 }, cx)
            }
            key @ ("up" | "down") if !modified => {
                let step = if key == "down" { 1 } else { items.len() - 1 };
                for _ in 0..items.len() {
                    self.selection.menu_selected =
                        (self.selection.menu_selected + step) % items.len();
                    if items[self.selection.menu_selected].enabled(self) {
                        break;
                    }
                }
            }
            _ => {
                self.selection.menu_at = None;
                cx.notify();
                return false;
            }
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    fn mark_color_picker(&self, index: usize, colors: Colors, cx: &Context<Self>) -> Div {
        let active = self.selected_mark_color().or(self.selection.mark_color);
        let enabled = Action::Color.enabled(self);
        let mut row = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(6.))
            .rounded(px(6.))
            .h(px(28.))
            .when(self.selection.menu_selected == index, |s| {
                s.bg(colors.selected)
            })
            .when(!enabled, |s| s.opacity(0.5));
        for (i, &(name, color)) in COLORS.iter().enumerate() {
            let [r, g, b] = color;
            row = row.child(
                div()
                    .id(("mark-color", i))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(26.))
                    .rounded_full()
                    .border_2()
                    .border_color(if active == Some(color) {
                        colors.ink
                    } else {
                        colors.paper
                    })
                    .child(
                        div()
                            .size(px(17.))
                            .rounded_full()
                            .border_1()
                            .border_color(colors.ink.opacity(0.24))
                            .bg(rgb(u32::from_be_bytes([0, r, g, b]))),
                    )
                    .when(enabled, |swatch| {
                        swatch
                            .cursor_pointer()
                            .hover(move |s| s.border_color(colors.accent))
                            .on_click(cx.listener(move |r, _, _, cx| r.set_menu_color(color, cx)))
                    })
                    .tooltip(move |_, cx| {
                        cx.new(|_| tabs::HeaderTip(tr(name).into(), colors)).into()
                    }),
            );
        }
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(10.))
                    .pt(px(4.))
                    .text_color(colors.muted)
                    .text_size(gpui::rems(11. / 16.))
                    .child(tr("标记颜色")),
            )
            .child(row)
    }

    pub(in crate::ui) fn selection_menu(
        &self,
        colors: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Anchored> {
        let anchor = self.selection.menu_at?;
        let rem = window.rem_size();
        let font = font(self.prefs.ui_font.clone());
        let mut widest = 0_f32;
        let mut has_picker = false;
        let items: Vec<_> = self
            .mark_menu_items()
            .into_iter()
            .map(|action| {
                let (label, keys) = action.labels(self);
                has_picker |= matches!(action, Action::Color);
                let label_width =
                    tabs::text_width(window, &font, rem * crate::typography::BODY.0, label);
                let key_width = keys.as_deref().map_or(0., |text| {
                    tabs::text_width(window, &font, rem * crate::typography::CAPTION.0, text)
                });
                widest = widest.max(label_width + key_width);
                (action, label, keys)
            })
            .collect();
        let (width, row_height) = menu_dimensions(
            window.viewport_size(),
            rem,
            widest,
            items.len() - usize::from(has_picker),
            has_picker,
        );
        let mut menu = colors
            .popup()
            .occlude()
            .w(width)
            .flex()
            .flex_col()
            .text_size(crate::typography::BODY)
            .line_height(relative(1.22))
            .p(px(5.))
            .on_mouse_down_out(cx.listener(|r, _, _, cx| {
                r.selection.menu_at = None;
                cx.notify();
            }));
        for (index, (action, label, shortcut)) in items.into_iter().enumerate() {
            if matches!(
                action,
                Action::Mark(TextStyle::Highlight) | Action::Bookmark | Action::Remove
            ) {
                menu = menu.child(div().mx_1().my(px(3.)).h(px(1.)).bg(colors.line));
            }
            if matches!(action, Action::Color) {
                menu = menu.child(self.mark_color_picker(index, colors, cx));
                continue;
            }
            let enabled = action.enabled(self);
            menu = menu.child(
                div()
                    .id(("selection-menu-item", index))
                    .h(row_height)
                    .px(px(10.))
                    .gap(px(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(6.))
                    .when(!enabled, |item| item.text_color(colors.muted).opacity(0.65))
                    .when(enabled, |item| {
                        item.cursor_pointer()
                            .when(self.selection.menu_selected == index, |item| {
                                item.bg(colors.selected)
                            })
                            .on_hover(cx.listener(move |r, over: &bool, _, cx| {
                                if *over && r.selection.menu_selected != index {
                                    r.selection.menu_selected = index;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |r, _, w, cx| action.run(r, w, cx)))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .gap(px(8.))
                            .when_some(
                                match action {
                                    Action::Mark(style) => Some(self.mark_color_for(style)),
                                    _ => None,
                                },
                                |row, [r, g, b]| {
                                    row.child(
                                        div()
                                            .size(px(9.))
                                            .flex_none()
                                            .border_1()
                                            .border_color(colors.ink.opacity(0.25))
                                            .rounded_full()
                                            .bg(rgb(u32::from_be_bytes([0, r, g, b]))),
                                    )
                                },
                            )
                            .child(div().min_w_0().truncate().child(label)),
                    )
                    .when_some(shortcut, |item, keys| {
                        item.child(
                            div()
                                .flex_none()
                                .text_color(colors.muted)
                                .text_size(crate::typography::CAPTION)
                                .child(keys),
                        )
                    }),
            );
        }
        Some(
            anchored()
                .position(anchor)
                .snap_to_window_with_margin(px(6.))
                .child(menu),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{SELECTION, menu_dimensions};
    use gpui::{px, size};

    #[test]
    fn selection_menu_fits_the_longest_link_selection_at_sixteen_points() {
        let view = size(px(550.), px(400.));
        let rem = px(26.3);
        // The color picker replaces a row. A link adds one.
        let rows = SELECTION.len();
        let (width, h) = menu_dimensions(view, rem, 252., rows, true);
        assert!(width >= px(316.));
        assert!(h >= rem);
        assert!(h * rows + rem * 1.1 + px(70.) <= view.height);
        let (width, _) = menu_dimensions(view, rem, 610., rows, true);
        assert_eq!(width, px(538.));
    }
}
