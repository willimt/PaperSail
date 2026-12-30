use super::*;
use crate::find_input::FindInput;
use crate::i18n::tr;

pub(super) struct Prompt {
    path: PathBuf,
    pub(super) input: Entity<FindInput>,
    cancel: FocusHandle,
    confirm: FocusHandle,
    retry: bool,
    focus_next: bool,
}
impl Prompt {
    pub(super) fn focus(&self, w: &mut Window, cx: &App) {
        w.focus(&self.input.focus_handle(cx));
    }
    pub(super) fn new(path: PathBuf, retry: bool, cx: &mut Context<Reader>) -> Self {
        Self {
            path,
            input: cx.new(|cx| FindInput::field(String::new(), "文档密码", true, cx)),
            cancel: cx.focus_handle(),
            confirm: cx.focus_handle(),
            retry,
            focus_next: true,
        }
    }
}
impl Reader {
    fn cancel_unlock(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.path.is_some() {
            self.unlock = None;
            self.reopen_view = None;
            w.focus(&self.focus);
            cx.notify();
        } else {
            self.remember_open_file = false;
            cx.emit(TabRequest::Close);
        }
    }

    fn unlock_pdf(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.unlock.take() else {
            return;
        };
        let password = prompt.input.read(cx).value().to_owned();
        w.focus(&self.focus);
        self.start_open_with_password(prompt.path, Some(password), cx);
    }
    pub(super) fn unlock_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(prompt) = &self.unlock else {
            return false;
        };
        if self.prefs.shortcuts.matches_any_non_typing(
            &event.keystroke,
            &[
                crate::shortcuts::ShortcutAction::NextTab,
                crate::shortcuts::ShortcutAction::PrevTab,
                crate::shortcuts::ShortcutAction::CloseTab,
                crate::shortcuts::ShortcutAction::OpenPdf,
                crate::shortcuts::ShortcutAction::QuickOpen,
            ],
        ) {
            return false;
        }
        if prompt.input.read(cx).is_composing() {
            return true;
        }
        let input = prompt.input.focus_handle(cx);
        match event.keystroke.key.as_str() {
            "tab" if !event.keystroke.modifiers.alt && !event.keystroke.modifiers.platform => {
                let fields = [&input, &prompt.cancel, &prompt.confirm];
                let current = fields.iter().position(|item| item.is_focused(w));
                let step = if event.keystroke.modifiers.shift {
                    2
                } else {
                    1
                };
                let next = current.map_or(0, |i| (i + step) % fields.len());
                w.focus(fields[next]);
            }
            "enter" if input.is_focused(w) && !event.keystroke.modifiers.modified() => {
                self.unlock_pdf(w, cx)
            }
            "escape" => self.cancel_unlock(w, cx),
            _ => return true,
        }
        cx.stop_propagation();
        w.prevent_default();
        true
    }
    pub(super) fn unlock_card(
        &mut self,
        c: Colors,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let prompt = self.unlock.as_mut()?;
        if prompt.focus_next {
            prompt.focus_next = false;
            w.focus(&prompt.input.focus_handle(cx));
        }
        let input = prompt.input.clone();
        let cancel = prompt.cancel.clone();
        let confirm = prompt.confirm.clone();
        let name = prompt.path.file_name()?.to_string_lossy().into_owned();
        let retry = prompt.retry;
        let focus = prompt.input.focus_handle(cx).is_focused(w);
        Some(
            div()
                .absolute()
                .top(px(header::HEIGHT + self.tab_height()))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .bg(c.canvas)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    c.popup()
                        .w((w.rem_size() * 20.)
                            .clamp(px(362.), px(480.))
                            .min(w.viewport_size().width - px(32.)))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .p(px(18.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(crate::icons::icon_colored("\u{e72e}", 14., c.accent))
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(tr("解锁 PDF")),
                                ),
                        )
                        .child(file_labels::title(name, 12.).text_color(c.muted))
                        .child(
                            div()
                                .px_2()
                                .border_1()
                                .bg(c.panel)
                                .border_color(if focus { c.accent } else { c.line })
                                .rounded(px(6.))
                                .h(px(32.).max(w.rem_size() * 1.45))
                                .child(input),
                        )
                        .when(retry, |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(c.ink)
                                    .child(tr("密码错误，请重新输入。")),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    self.button(
                                        "cancel-password",
                                        tr("取消"),
                                        c,
                                        false,
                                        Self::cancel_unlock,
                                        cx,
                                    )
                                    .track_focus(&cancel),
                                )
                                .child(
                                    self.button(
                                        "confirm-password",
                                        tr("解锁"),
                                        c,
                                        true,
                                        Self::unlock_pdf,
                                        cx,
                                    )
                                    .track_focus(&confirm)
                                    .bg(c.accent)
                                    .text_color(c.on_accent)
                                    .hover(move |s| {
                                        s.bg(c.accent).border_color(c.on_accent.opacity(0.65))
                                    })
                                    .focus(move |s| s.border_color(c.on_accent)),
                                ),
                        ),
                ),
        )
    }
}
