use super::*;
use crate::find_input::{FindInput, QueryChanged};
use crate::i18n::tr;
use crate::reader::LabelMatch;
use crate::shortcuts::ShortcutAction;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Physical,
    Printed,
    Calibrate,
}

impl Mode {
    const ALL: [Self; 3] = [Self::Physical, Self::Printed, Self::Calibrate];

    fn label(self) -> &'static str {
        match self {
            Self::Physical => tr("PDF 页码"),
            Self::Printed => tr("印刷页码"),
            Self::Calibrate => tr("校准页码"),
        }
    }

    fn next(self, backwards: bool) -> Self {
        let index = Self::ALL.iter().position(|mode| *mode == self).unwrap();
        Self::ALL[(index + if backwards { 2 } else { 1 }) % 3]
    }
}

pub(super) struct PageEntry {
    pub(super) input: Entity<FindInput>,
    mode: Mode,
    error: Option<String>,
    lookup: Option<Task<()>>,
    _blur: Subscription,
    _changes: Subscription,
}

impl PageEntry {
    fn fail(&mut self, message: String, cx: &mut Context<Reader>) {
        self.lookup = None;
        self.error = Some(message);
        self.input.update(cx, |s, cx| s.select_all(cx));
        cx.notify();
    }
}

pub(super) fn page_index(text: &str, count: usize) -> Option<usize> {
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

#[derive(Debug, PartialEq)]
enum Request {
    Jump(usize),
    Label(Arc<str>),
    Calibrate(Option<i32>),
}

fn printed_number(page: usize, offset: i32) -> Option<usize> {
    page.checked_add_signed(offset as isize)?.checked_add(1)
}

// Bare numbers always keep their existing physical meaning in the default field.
// An explicit calibration overrides numeric labels only. Front matter may still use Roman numerals.
fn parse(
    text: &str,
    mode: Mode,
    current: usize,
    count: usize,
    offset: Option<i32>,
) -> Option<Request> {
    let text = text.trim();
    let (mode, value) = if let Some(raw) = text.strip_prefix(['=', '＝']) {
        if raw.trim().is_empty() {
            return Some(Request::Calibrate(None));
        }
        (Mode::Calibrate, raw.trim())
    } else if let Some(raw) = text.strip_prefix(['@', '＠']) {
        (Mode::Printed, raw.trim())
    } else {
        (mode, text)
    };
    if value.is_empty() {
        return None;
    }
    if mode == Mode::Calibrate {
        let printed = page_index(value, i32::MAX as usize)? as i32;
        return Some(Request::Calibrate(Some(
            printed.checked_sub(i32::try_from(current).ok()?)?,
        )));
    }
    let numeric = value
        .chars()
        .all(|ch| matches!(ch, '0'..='9' | '０'..='９'));
    if numeric {
        if mode == Mode::Physical {
            return page_index(value, count).map(Request::Jump);
        }
        if let Some(offset) = offset {
            let printed = page_index(value, usize::MAX)?;
            let page = printed.checked_add_signed(-(offset as isize))?;
            return (page < count).then_some(Request::Jump(page));
        }
    }
    Some(Request::Label(value.into()))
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
            .w(px(22.))
            .h(px(20.))
            .rounded(px(5.))
            .into_any_element()
        } else {
            div()
                .flex_none()
                .w(px(22.))
                .h(px(20.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .child(super::header::symbol(glyph, 12., c.muted.opacity(0.38)))
                .into_any_element()
        }
    }

    fn print_label(&self) -> Option<String> {
        if let Some(offset) = self.print_offset
            && let Some(number) = printed_number(self.page, offset)
        {
            return Some(number.to_string());
        }
        self.cache
            .get(&self.page)
            .map(|r| r.label.trim())
            .filter(|label| !label.is_empty())
            .map(str::to_owned)
    }

    pub(super) fn edit_page_number(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening {
            return;
        }
        self.cancel_page_interaction();
        if let Some(entry) = &mut self.page_entry {
            entry.lookup = None;
            entry.input.update(cx, |input, cx| input.select_all(cx));
            w.focus(&entry.input.focus_handle(cx));
            cx.notify();
            return;
        }
        let input = cx.new(|cx| FindInput::field((self.page + 1).to_string(), "", false, cx));
        input.update(cx, |s, cx| s.select_all(cx));
        let focus = input.focus_handle(cx);
        let blur = cx.on_blur(&focus, w, |r, _, cx| {
            r.page_entry = None;
            cx.notify();
        });
        let changes = cx.subscribe(&input, |r, input, _: &QueryChanged, cx| {
            if let Some(entry) = &mut r.page_entry
                && entry.input == input
            {
                entry.error = None;
                entry.lookup = None;
                cx.notify();
            }
        });
        self.page_entry = Some(PageEntry {
            input,
            mode: Mode::Physical,
            error: None,
            lookup: None,
            _blur: blur,
            _changes: changes,
        });
        w.focus(&focus);
        cx.notify();
    }

    fn switch_page_mode(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        let value = match mode {
            Mode::Physical => (self.page + 1).to_string(),
            Mode::Printed => self.print_label().unwrap_or_default(),
            Mode::Calibrate => self
                .print_label()
                .filter(|value| page_index(value, i32::MAX as usize).is_some())
                .unwrap_or_else(|| "1".into()),
        };
        let Some(entry) = &mut self.page_entry else {
            return;
        };
        entry.mode = mode;
        entry.error = None;
        entry.lookup = None;
        entry.input.update(cx, |input, cx| {
            input.set_value(&value, cx);
            input.select_all(cx);
        });
        w.focus(&entry.input.focus_handle(cx));
        cx.notify();
    }

    fn calibrate_page(&mut self, offset: Option<i32>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        let remembered = if self.remember_open_file {
            match self.session.set_print_offset(path, offset) {
                Ok(remembered) => remembered,
                Err(error) => {
                    if let Some(entry) = &mut self.page_entry {
                        entry.fail(error, cx);
                    }
                    return;
                }
            }
        } else {
            false
        };
        self.print_offset = offset;
        let message = if let Some(number) = offset.and_then(|d| printed_number(self.page, d)) {
            let physical = self.page + 1;
            if remembered {
                crate::tr_format!(
                    "PDF 第 {physical} 页对应印刷第 {number} 页。",
                    "PDF page {physical} is printed page {number}."
                )
            } else {
                crate::tr_format!(
                    "仅本标签生效。PDF 第 {physical} 页对应印刷第 {number} 页。",
                    "This tab only. PDF page {physical} is printed page {number}."
                )
            }
        } else {
            tr("已重置印刷页码。").into()
        };
        // A successful calibration must not permanently hide the chapter picker
        // or displace an unrelated error already shown in the status bar.
        let timer = cx.background_executor().timer(Duration::from_secs(3));
        let task = cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |r, cx| {
                r.print_notice = None;
                cx.notify();
            });
        });
        self.print_notice = Some((message, task));
        self.page_entry = None;
        w.focus(&self.focus);
        cx.notify();
    }

    fn submit_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = &mut self.page_entry else {
            return;
        };
        if entry.lookup.is_some() || entry.input.read(cx).is_composing() {
            return;
        }
        let parsed = parse(
            entry.input.read(cx).value(),
            entry.mode,
            self.page,
            self.count,
            self.print_offset,
        );
        match parsed {
            Some(Request::Jump(page)) => {
                self.page_entry = None;
                self.go_to(page, cx);
                w.focus(&self.focus);
                cx.notify();
            }
            Some(Request::Calibrate(offset)) => self.calibrate_page(offset, w, cx),
            Some(Request::Label(label)) => self.lookup_page_label(label, w, cx),
            None => entry.fail(tr("页码无效或超出范围。").into(), cx),
        }
    }

    fn lookup_page_label(&mut self, label: Arc<str>, w: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = &mut self.page_entry else {
            return;
        };
        let id = self.document_id;
        let count = self.count;
        let input = entry.input.clone();
        // Query only on submit. Small chunks allow rendering and other tabs to make progress,
        // and dropping the input or editing its text cancels the receiver and all later chunks.
        entry.error = None;
        entry.lookup = Some(cx.spawn_in(w, async move |this, cx| {
            let mut fallback = None;
            let mut error = None;
            for start in (0..count).step_by(64) {
                let Ok(reply) = this.update(cx, |r, _| {
                    r.worker
                        .find_page_label(id, start..(start + 64).min(count), label.clone())
                }) else {
                    return;
                };
                match reply
                    .await
                    .unwrap_or_else(|_| Err(tr("PDF 工作线程已停止。").into()))
                {
                    Ok(Some(LabelMatch::Exact(page))) => {
                        fallback = Some(page);
                        break;
                    }
                    Ok(Some(LabelMatch::Folded(page))) => {
                        fallback.get_or_insert(page);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        error = Some(e);
                        break;
                    }
                }
            }
            let _ = this.update_in(cx, |r, w, cx| {
                let Some(entry) = &mut r.page_entry else {
                    return;
                };
                if entry.input != input || !input.focus_handle(cx).is_focused(w) {
                    return;
                }
                if r.opening || r.document_id != id {
                    r.page_entry = None;
                    w.focus(&r.focus);
                } else if let Some(error) = error {
                    entry.fail(error, cx);
                } else if let Some(page) = fallback {
                    r.page_entry = None;
                    r.go_to(page, cx);
                    w.focus(&r.focus);
                } else {
                    entry.fail(tr("未找到页码标签。可在对应页校准印刷页码。").into(), cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn page_entry_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(entry) = &self.page_entry else {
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
                ShortcutAction::NextTab,
                ShortcutAction::PrevTab,
                ShortcutAction::CloseTab,
                ShortcutAction::OpenPdf,
                ShortcutAction::Find,
                ShortcutAction::FindInTabs,
                ShortcutAction::QuickOpen,
                ShortcutAction::SearchOutline,
                ShortcutAction::GoToPage,
                ShortcutAction::ToggleCommandPalette,
            ],
        ) {
            return false;
        }
        if key.modifiers.alt || key.modifiers.platform || key.modifiers.control {
            return true;
        }
        match key.key.as_str() {
            "tab" => self.switch_page_mode(entry.mode.next(key.modifiers.shift), w, cx),
            "enter" => self.submit_page(w, cx),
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

    pub(super) fn page_entry_panel(
        &self,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let entry = self.page_entry.as_ref()?;
        let mode = entry.mode;
        let value = entry.input.read(cx).value().trim();
        let resetting = matches!(value, "=" | "＝");
        let calibrating = value.starts_with(['=', '＝'])
            || (mode == Mode::Calibrate && !value.starts_with(['@', '＠']));
        let hint = if let Some(error) = &entry.error {
            error.clone()
        } else if entry.lookup.is_some() {
            tr("正在查找页码标签…").into()
        } else if resetting {
            tr("重置后将使用 PDF 自带的页码标签。").into()
        } else if calibrating {
            crate::tr_format!(
                "输入 PDF 第 {} 页上的印刷页码。",
                "Enter the number printed on PDF page {}.",
                self.page + 1
            )
        } else if mode == Mode::Printed || value.starts_with(['@', '＠']) {
            if let Some(offset) = self.print_offset {
                crate::tr_format!(
                    "印刷页码 = PDF 页码 {offset:+}。也可输入 iv、A-12 等标签。",
                    "Printed page = PDF page {offset:+}. You can also enter labels like iv or A-12."
                )
            } else {
                tr("输入文档中的页码标签。如无标签，请先校准。").into()
            }
        } else {
            crate::tr_format!(
                "输入 1–{}、标签（iv、A-12）或印刷页码（@12）。",
                "Enter 1–{}, a label (iv, A-12) or a printed page (@12).",
                self.count
            )
        };
        let mut modes = div()
            .flex()
            .items_center()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(7.))
            .bg(c.muted.opacity(0.09));
        for (index, option) in Mode::ALL.into_iter().enumerate() {
            let selected = option == mode;
            modes = modes.child(
                div()
                    .id(("page-entry-mode", index))
                    .flex_1()
                    .flex()
                    .justify_center()
                    .py_1()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(if selected {
                        c.line.opacity(0.55)
                    } else {
                        transparent_black()
                    })
                    .text_size(rems(12. / 16.))
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(c.paper)
                            .shadow_sm()
                            .text_color(c.ink)
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .when(!selected, |d| {
                        d.text_color(c.muted).hover(move |d| d.text_color(c.ink))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |r, _, w, cx| {
                            w.prevent_default();
                            r.switch_page_mode(option, w, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .child(option.label()),
            );
        }
        let reset = self.print_offset.is_some() && calibrating && !resetting;
        let action = if resetting {
            tr("重置")
        } else if calibrating {
            tr("校准")
        } else {
            tr("跳转")
        };
        let field = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .py_1()
                    .border_1()
                    .rounded(px(6.))
                    .border_color(if entry.error.is_some() {
                        rgb(0xc75b55).into()
                    } else {
                        c.accent
                    })
                    .child(entry.input.clone()),
            )
            .when(reset, |d| {
                d.child(
                    div()
                        .id("page-entry-reset")
                        .cursor_pointer()
                        .text_color(c.muted)
                        .hover(move |d| d.text_color(c.accent))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|r, _, w, cx| {
                                w.prevent_default();
                                r.calibrate_page(None, w, cx);
                                cx.stop_propagation();
                            }),
                        )
                        .child(tr("重置")),
                )
            })
            .child(
                div()
                    .id("page-entry-go")
                    .rounded(px(6.))
                    .cursor_pointer()
                    .bg(c.accent)
                    .text_color(c.on_accent)
                    .px_3()
                    .py_1()
                    .hover(move |d| d.opacity(0.85))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|r, _, w, cx| {
                            w.prevent_default();
                            r.submit_page(w, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .child(action),
            );
        Some(
            c.popup()
                .absolute()
                .right(px(8.))
                .bottom(px(if self.focus_mode {
                    8.
                } else {
                    footer::HEIGHT + 4.
                }))
                .w((w.rem_size() * 21.).min(w.viewport_size().width - px(16.)))
                .p(px(10.))
                .flex()
                .flex_col()
                .gap_2()
                .occlude()
                .on_mouse_down_out(cx.listener(|r, _, w, cx| {
                    r.page_entry = None;
                    w.focus(&r.focus);
                    cx.notify();
                }))
                .child(modes)
                .child(field)
                .child(
                    div()
                        .text_size(rems(12. / 16.))
                        .text_color(if entry.error.is_some() {
                            c.ink
                        } else {
                            c.muted
                        })
                        .child(hint),
                ),
        )
    }

    pub(super) fn page_number_control(
        &self,
        c: Colors,
        budget: Option<f32>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let physical = (self.page + 1).to_string();
        let label = self.print_label().filter(|l| *l != physical);
        let total = format!("/ {}", self.count);
        let mut width =
            window.rem_size() * ((self.count.to_string().len() as f32 * 8. + 14.).max(30.) / 16.);
        let mut size = window.rem_size() * 0.75;
        let mut printed_width = 54.;
        if let Some(available) = budget {
            let font = font(self.prefs.ui_font.clone());
            let measure = |text: &str| tabs::text_width(window, &font, size, text).ceil();
            let digits = measure(&self.count.to_string()).max(measure(&physical));
            let printed = label.as_deref().map_or(0., |s| measure(s).min(54.));
            let gaps = if label.is_some() { 8. } else { 4. };
            let natural = (digits + 10.).max(30.);
            let scale =
                ((available - gaps - 3.) / (natural + printed + measure(&total))).clamp(0.5, 1.);
            width = px((natural * scale).ceil());
            size *= scale;
            printed_width *= scale;
        }
        let field = div()
            .w(width)
            .h(px(20.))
            .flex_none()
            .flex()
            .items_center()
            .overflow_hidden()
            .rounded(px(5.))
            .border_1()
            .border_color(if self.page_entry.is_some() {
                c.accent
            } else {
                transparent_black()
            })
            .bg(c.selected)
            .text_color(c.ink)
            .id("page-number")
            .justify_center()
            .tab_index(0)
            .cursor_pointer()
            .hover(move |d| d.border_color(c.accent))
            .focus(move |d| d.border_color(c.accent))
            .tooltip({
                let tip = self.prefs.shortcuts.format_tip(
                    "跳转到 PDF 页码、印刷页码或标签",
                    "Go to PDF page, printed page or label",
                    ShortcutAction::GoToPage,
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
            .child(physical);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .text_size(size)
            .whitespace_nowrap()
            .when_some(label, |d, label| {
                d.child(
                    div()
                        .id("printed-page-number")
                        .max_w(px(printed_width))
                        .truncate()
                        .cursor_pointer()
                        .hover(move |d| d.text_color(c.accent))
                        .on_click(cx.listener(|r, _, w, cx| {
                            r.edit_page_number(w, cx);
                            r.switch_page_mode(Mode::Printed, w, cx);
                        }))
                        .child(label),
                )
            })
            .child(field)
            .child(total)
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, Request, page_index, parse, printed_number};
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

    #[test]
    fn physical_numbers_labels_and_printed_numbers_remain_distinct() {
        let parse_at = |text, mode| parse(text, mode, 8, 100, Some(-8));
        assert_eq!(parse_at("12", Mode::Physical), Some(Request::Jump(11)));
        assert_eq!(parse_at("＠１２", Mode::Physical), Some(Request::Jump(19)));
        assert_eq!(parse_at("12", Mode::Printed), Some(Request::Jump(19)));
        assert_eq!(
            parse_at("iv", Mode::Physical),
            Some(Request::Label("iv".into()))
        );
        assert_eq!(
            parse_at(" A-12 ", Mode::Printed),
            Some(Request::Label("A-12".into()))
        );
        assert_eq!(
            parse("@01", Mode::Physical, 0, 20, None),
            Some(Request::Label("01".into()))
        );
        assert_eq!(parse_at("@93", Mode::Physical), None);
        assert_eq!(parse_at("@0", Mode::Physical), None);
        assert_eq!(parse_at("101", Mode::Physical), None);
        assert_eq!(parse_at("@", Mode::Physical), None);
        assert_eq!(parse_at("", Mode::Printed), None);
    }

    #[test]
    fn calibration_is_checked_in_both_directions_and_can_be_reset() {
        assert_eq!(
            parse("=1", Mode::Physical, 8, 100, None),
            Some(Request::Calibrate(Some(-8)))
        );
        assert_eq!(
            parse("56", Mode::Calibrate, 0, 10, None),
            Some(Request::Calibrate(Some(55)))
        );
        assert_eq!(parse("1", Mode::Printed, 0, 10, Some(55)), None);
        assert_eq!(
            parse("65", Mode::Printed, 0, 10, Some(55)),
            Some(Request::Jump(9))
        );
        assert_eq!(
            parse("=", Mode::Physical, 0, 10, Some(-8)),
            Some(Request::Calibrate(None))
        );
        for invalid in ["", "0", "-1", "=2147483648", "2.0", "abc"] {
            assert_eq!(parse(invalid, Mode::Calibrate, 0, 10, None), None);
        }
        assert_eq!(printed_number(8, -8), Some(1));
        assert_eq!(printed_number(7, -8), None);
        for offset in [-5, 0, 5] {
            for page in 0..30 {
                if let Some(number) = printed_number(page, offset) {
                    assert_eq!(
                        parse(&number.to_string(), Mode::Printed, 0, 30, Some(offset)),
                        Some(Request::Jump(page))
                    );
                }
            }
        }
    }
}
