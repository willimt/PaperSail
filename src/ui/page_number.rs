use super::*;
use crate::find_input::{FindInput, QueryChanged};
use crate::i18n::tr;

pub(super) struct PageEntry {
    pub(super) input: Entity<FindInput>,
    pub(super) invalid: bool,
    _blur: Subscription,
    _changes: Subscription,
}

fn page_index(text: &str, count: usize) -> Option<usize> {
    let number = text.trim().chars().try_fold(0usize, |number, ch| {
        let digit = match ch {
            '0'..='9' => ch as u32 - '0' as u32,
            '０'..='９' => ch as u32 - '０' as u32,
            _ => return None,
        };
        number.checked_mul(10)?.checked_add(digit as usize)
    })?;
    (1..=count).contains(&number).then(|| number - 1)
}

impl Reader {
    pub(super) fn page_step_button(&self, back: bool, c: Colors, cx: &Context<Self>) -> AnyElement {
        let (id, glyph, label, available, delta) = if back {
            ("prev", "\u{e76b}", tr("上一页"), self.page > 0, -1)
        } else {
            (
                "next",
                "\u{e76c}",
                tr("下一页"),
                self.page + 1 < self.count,
                1,
            )
        };
        if available {
            self.header_button(
                (id, glyph, label),
                None,
                false,
                c,
                move |r, w, cx| {
                    w.focus(&r.focus);
                    r.turn(delta, w, cx);
                },
                cx,
            )
            .into_any_element()
        } else {
            div()
                .flex_none()
                .w(px(30.))
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .child(super::header::symbol(glyph, 13., c.muted.opacity(0.4)))
                .into_any_element()
        }
    }

    pub(super) fn edit_page_number(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening {
            return;
        }
        if let Some(entry) = &self.page_entry {
            entry.input.update(cx, |input, cx| input.select_all(cx));
            w.focus(&entry.input.focus_handle(cx));
            return;
        }
        let input = cx.new(|cx| FindInput::field((self.page + 1).to_string(), "", false, cx));
        input.update(cx, |s, cx| s.select_all(cx));
        let focus = input.focus_handle(cx);
        let blur = cx.on_blur(&focus, w, |r, _, cx| {
            r.page_entry = None;
            cx.notify();
        });
        let changes = cx.subscribe(&input, |r, _, _: &QueryChanged, cx| {
            if let Some(entry) = &mut r.page_entry
                && entry.invalid
            {
                entry.invalid = false;
                cx.notify();
            }
        });
        self.page_entry = Some(PageEntry {
            input,
            invalid: false,
            _blur: blur,
            _changes: changes,
        });
        w.focus(&focus);
        cx.notify();
    }

    pub(super) fn page_entry_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(entry) = &mut self.page_entry else {
            return false;
        };
        if !entry.input.focus_handle(cx).is_focused(w) {
            return false;
        }
        if entry.input.read(cx).is_composing() {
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
                crate::shortcuts::ShortcutAction::Find,
                crate::shortcuts::ShortcutAction::GoToPage,
                crate::shortcuts::ShortcutAction::ToggleCommandPalette,
            ],
        ) {
            return false;
        }
        if key.modifiers.alt || key.modifiers.platform || key.modifiers.control {
            return true;
        }
        if key.key == "tab" {
            return false;
        }
        match key.key.as_str() {
            "enter" => {
                if let Some(page) = page_index(entry.input.read(cx).value(), self.count) {
                    self.page_entry = None;
                    self.go_to(page, cx);
                    w.focus(&self.focus);
                } else {
                    entry.invalid = true;
                    entry.input.update(cx, |s, cx| s.select_all(cx));
                }
            }
            "escape" => {
                self.page_entry = None;
                w.focus(&self.focus);
            }
            _ => return true,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn page_number_control(&self, c: Colors, cx: &Context<Self>) -> Div {
        let physical = (self.page + 1).to_string();
        let label = self
            .cache
            .get(&self.page)
            .map(|r| r.label.as_str())
            .filter(|l| !l.is_empty() && *l != physical);
        let width = px((self.count.to_string().len() as f32 * 8. + 14.).max(30.));
        let field = div()
            .w(width)
            .h(px(22.))
            .flex_none()
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded_sm()
            .border_1()
            .bg(c.paper)
            .text_color(c.ink);
        let field = if let Some(entry) = &self.page_entry {
            field
                .border_color(if entry.invalid {
                    rgb(0xc75b55).into()
                } else {
                    c.accent
                })
                .px(px(4.))
                .child(entry.input.clone())
                .into_any_element()
        } else {
            field
                .id("page-number")
                .border_color(c.line)
                .justify_center()
                .tab_index(0)
                .cursor(CursorStyle::IBeam)
                .hover(move |d| d.border_color(c.accent))
                .focus(move |d| d.border_color(c.accent))
                .tooltip({
                    let tip = self.prefs.shortcuts.format_tip(
                        "输入页码并按 Enter 跳转",
                        "Enter a page number and press Enter",
                        crate::shortcuts::ShortcutAction::GoToPage,
                    );
                    move |_, cx| cx.new(|_| tabs::HeaderTip(tip.clone(), c)).into()
                })
                .on_click(cx.listener(|r, _, w, cx| r.edit_page_number(w, cx)))
                .on_key_down(cx.listener(|r, e: &KeyDownEvent, w, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        r.edit_page_number(w, cx);
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                }))
                .child(physical)
                .into_any_element()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .whitespace_nowrap()
            .when_some(label, |d, l| {
                d.child(div().max_w(px(54.)).truncate().child(l.to_owned()))
            })
            .child(field)
            .child(format!("/ {}", self.count))
    }
}

#[cfg(test)]
mod tests {
    use super::page_index;
    #[test]
    fn accepts_only_physical_page_numbers_within_this_document() {
        assert_eq!(page_index("1", 3), Some(0));
        assert_eq!(page_index(" ０3 ", 3), Some(2));
        for text in [
            "",
            "0",
            "4",
            "-1",
            "+2",
            "3.0",
            "i",
            "99999999999999999999999",
        ] {
            assert_eq!(page_index(text, 3), None);
        }
    }
}
