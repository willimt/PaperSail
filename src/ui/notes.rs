use super::*;
use crate::i18n::tr;
use crate::{
    find_input::{FindInput, QueryChanged},
    pdf::{
        SearchRect,
        notes::{EmbeddedNote, MAX_NOTE_UNITS, Note},
        selection::TextPoint,
    },
};

#[derive(Default)]
pub(super) struct NoteTool {
    pub(super) placing: bool,
    card: Option<NoteCard>,
}

enum NoteCard {
    Draft(Draft),
    Embedded {
        page: usize,
        rect: SearchRect,
        text: String,
    },
}

impl NoteTool {
    pub(in crate::ui) fn has_active_draft(&self) -> bool {
        matches!(&self.card, Some(NoteCard::Draft(_)))
    }
}

enum DraftOrigin {
    Local { id: Option<u64>, x: f32, y: f32 },
    Embedded { index: usize, original: String },
}

struct Draft {
    origin: DraftOrigin,
    page: usize,
    initial: String,
    input: Entity<FindInput>,
    dirty: bool,
    error: Option<String>,
    _subscription: Subscription,
}

impl Reader {
    pub(in crate::ui) fn recovery_note(
        &self,
        cx: &App,
    ) -> Option<super::highlights::draft::Pending> {
        use super::highlights::draft::Pending;
        let NoteCard::Draft(d) = self.notes.card.as_ref()? else {
            return None;
        };
        let text = d.input.read(cx).value();
        if text.trim().is_empty()
            || text == d.initial
            || text.contains('\0')
            || text.encode_utf16().count() > MAX_NOTE_UNITS
        {
            return None;
        }
        Some(match &d.origin {
            DraftOrigin::Local { id, x, y } => Pending::Local(
                *id,
                Note {
                    page: d.page,
                    x: *x,
                    y: *y,
                    text: text.into(),
                },
            ),
            DraftOrigin::Embedded { index, original } => {
                Pending::Embedded(d.page, *index, original.clone(), text.into())
            }
        })
    }
    pub(super) fn restore_tab_focus(&self, window: &mut Window, cx: &App) {
        if let Some(prompt) = &self.unlock {
            prompt.focus(window, cx);
            return;
        }
        if let Some(focus) = self.text_box_focus(cx) {
            window.focus(&focus);
        } else if let Some(NoteCard::Draft(draft)) = &self.notes.card {
            window.focus(&draft.input.focus_handle(cx));
        } else {
            window.focus(&self.focus);
        }
    }

    pub(super) fn prepare_note_history(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(NoteCard::Draft(d)) = &mut self.notes.card
            && d.dirty
        {
            d.error = Some(tr("请先应用或取消当前便签。").into());
            cx.notify();
            return false;
        }
        if self.notes.card.is_some() || self.notes.placing {
            self.notes = Default::default();
            cx.notify();
        }
        true
    }
    pub(super) fn note_draft_dirty(&self) -> bool {
        matches!(&self.notes.card, Some(NoteCard::Draft(d)) if d.dirty)
    }

    fn discard_note_card(&mut self, cx: &mut Context<Self>) {
        self.notes = NoteTool::default();
        self.queue_draft(cx);
        cx.emit(TabRequest::AnnotationsChanged(self.annotations_dirty()));
        cx.notify();
    }

    fn keep_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(NoteCard::Draft(d)) = &mut self.notes.card
            && d.dirty
        {
            d.error = Some(tr("请先应用或取消当前便签。").into());
            w.focus(&d.input.focus_handle(cx));
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn toggle_note_tool(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0
            || self.saving_annotations()
            || self.keep_draft(w, cx)
            || !self.commit_text_box(cx)
        {
            return;
        }
        if !self.can_annotate {
            self.message = tr("此 PDF 的权限限制了添加便签。").into();
            cx.notify();
            return;
        }
        self.end_snapshot();
        self.stop_drawing();
        self.markup.close_panel();
        self.dismiss_doc_tools();
        self.cancel_page_interaction();
        self.selection = Default::default();
        self.notes.card = None;
        self.notes.placing = !self.notes.placing;
        self.palette.mode = None;
        w.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn place_note(&mut self, p: TextPoint, w: &mut Window, cx: &mut Context<Self>) {
        self.edit_note(
            p.page,
            DraftOrigin::Local {
                id: None,
                x: p.x as f32,
                y: p.y as f32,
            },
            String::new(),
            w,
            cx,
        );
    }

    pub(super) fn add_note_at(
        &mut self,
        page: usize,
        x: f32,
        y: f32,
        text: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.saving_annotations() {
            return Err(tr("正在保存 PDF，请稍候再添加便签。").into());
        }
        if !self.can_annotate {
            return Err(tr("此 PDF 的权限限制了添加便签。").into());
        }
        if page >= self.count {
            return Err(tr("页码超出范围").into());
        }
        if text.trim().is_empty() || text.contains('\0') {
            return Err(tr("译文为空或包含无效字符，无法保存为附注。").into());
        }
        if text.encode_utf16().count() > MAX_NOTE_UNITS {
            return Err(tr("译文超过 PDF 便签长度上限，请缩短后重试。").into());
        }
        let note = Note {
            page,
            x: x.clamp(0.02, 0.96),
            y: y.clamp(0.02, 0.96),
            text,
        };
        self.change_note(None, Some(note), cx);
        Ok(())
    }

    fn edit_note(
        &mut self,
        page: usize,
        origin: DraftOrigin,
        initial: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving_annotations() || self.keep_draft(w, cx) || !self.commit_text_box(cx) {
            return;
        }
        self.cancel_page_interaction();
        self.notes.placing = false;
        self.stop_drawing();
        self.markup.close_panel();
        self.dismiss_doc_tools();
        let input = cx.new(|cx| FindInput::multiline(initial.clone(), "写下便签内容…", cx));
        let subscription = cx.subscribe(&input, |r, input, _: &QueryChanged, cx| {
            if let Some(NoteCard::Draft(draft)) = &mut r.notes.card {
                let changed = input.read(cx).value() != draft.initial;
                let update = draft.dirty != changed;
                draft.dirty = changed;
                draft.error = None;
                r.queue_draft(cx);
                if update {
                    cx.emit(TabRequest::AnnotationsChanged(r.annotations_dirty()));
                }
                cx.notify();
            }
        });
        w.focus(&input.focus_handle(cx));
        self.notes.card = Some(NoteCard::Draft(Draft {
            origin,
            page,
            initial,
            input,
            dirty: false,
            error: None,
            _subscription: subscription,
        }));
        cx.notify();
    }

    fn show_embedded(
        &mut self,
        page: usize,
        note: EmbeddedNote,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.keep_draft(w, cx) || !self.commit_text_box(cx) {
            return;
        }
        if note.editable {
            let text = self
                .annotations
                .embedded_text(page, note.index)
                .unwrap_or(&note.text)
                .to_owned();
            self.edit_note(
                page,
                DraftOrigin::Embedded {
                    index: note.index,
                    original: note.text,
                },
                text,
                w,
                cx,
            );
        } else {
            self.cancel_page_interaction();
            self.notes.placing = false;
            self.notes.card = Some(NoteCard::Embedded {
                page,
                rect: note.rect,
                text: note.text,
            });
            w.focus(&self.focus);
            cx.notify();
        }
    }

    pub(super) fn apply_annotation_drafts(&mut self, cx: &mut Context<Self>) -> bool {
        self.commit_text_box(cx) && self.apply_note_draft(cx)
    }

    pub(super) fn apply_note_draft(&mut self, cx: &mut Context<Self>) -> bool {
        let saving = self.saving_annotations();
        let Some(NoteCard::Draft(d)) = &mut self.notes.card else {
            return true;
        };
        let text = d.input.read(cx).value();
        if saving && text != d.initial {
            d.error = Some(tr("正在保存 PDF，请稍候再应用便签。").into());
            cx.notify();
            return false;
        }
        // Empty new cards can be ignored when saving unrelated annotations.
        if text == d.initial {
            self.discard_note_card(cx);
            return true;
        }
        d.error = if text.trim().is_empty() {
            Some(tr("请输入便签内容。").into())
        } else if text.contains('\0') || text.encode_utf16().count() > MAX_NOTE_UNITS {
            Some(tr("便签包含无效字符或超过长度上限，请缩短内容。").into())
        } else {
            None
        };
        if d.error.is_some() {
            cx.notify();
            return false;
        }
        let text = text.to_owned();
        let Some(NoteCard::Draft(d)) = self.notes.card.take() else {
            unreachable!()
        };
        match d.origin {
            DraftOrigin::Local { id, x, y } => self.change_note(
                id,
                Some(Note {
                    page: d.page,
                    x,
                    y,
                    text,
                }),
                cx,
            ),
            DraftOrigin::Embedded { index, original } => {
                self.change_embedded_note(d.page, index, &original, text, cx)
            }
        }
        true
    }

    fn accept_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(NoteCard::Draft(d)) = &mut self.notes.card
            && d.input.read(cx).value().trim().is_empty()
        {
            d.error = Some(tr("请输入便签内容。").into());
            let focus = d.input.focus_handle(cx);
            w.focus(&focus);
            cx.notify();
            return;
        }
        if self.apply_note_draft(cx) {
            w.focus(&self.focus);
        } else if let Some(NoteCard::Draft(d)) = &self.notes.card {
            let focus = d.input.focus_handle(cx);
            w.focus(&focus);
        }
    }

    fn cancel_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.discard_note_card(cx);
        w.focus(&self.focus);
    }

    fn delete_note(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving_annotations() {
            return;
        }
        if let Some(NoteCard::Draft(Draft {
            origin: DraftOrigin::Local { id: Some(id), .. },
            ..
        })) = &self.notes.card
        {
            let id = *id;
            self.notes.card = None;
            self.change_note(Some(id), None, cx);
            w.focus(&self.focus);
        }
    }

    pub(super) fn note_draft_focused(&self, w: &Window, cx: &App) -> bool {
        matches!(
            &self.notes.card,
            Some(NoteCard::Draft(d)) if d.input.focus_handle(cx).is_focused(w)
        )
    }

    pub(super) fn note_draft_composing(&self, w: &Window, cx: &App) -> bool {
        matches!(
            &self.notes.card,
            Some(NoteCard::Draft(d))
                if d.input.focus_handle(cx).is_focused(w) && d.input.read(cx).is_composing()
        )
    }

    pub(super) fn note_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &event.keystroke;
        let input = match &self.notes.card {
            Some(NoteCard::Draft(d)) => Some(&d.input),
            _ => None,
        };
        let typing = input.is_some_and(|i| i.focus_handle(cx).is_focused(w));
        if typing && input.is_some_and(|i| i.read(cx).is_composing()) {
            return true;
        }
        let primary = crate::shortcuts::is_primary_modifier(&k.modifiers);
        if !k.modifiers.modified()
            && k.key == "escape"
            && (self.notes.placing || self.notes.card.is_some())
        {
            self.cancel_note(w, cx);
        } else if primary
            && !k.modifiers.alt
            && !k.modifiers.shift
            && k.key == "enter"
            && input.is_some()
        {
            self.accept_note(w, cx);
        } else if primary
            && k.modifiers.shift
            && !k.modifiers.alt
            && k.key == "delete"
            && input.is_some()
        {
            self.delete_note(w, cx);
        } else if !self.is_text_input_composing(w, cx)
            && self.prefs.shortcuts.matches_in_context(
                crate::shortcuts::ShortcutAction::ToggleNoteMode,
                k,
                typing || self.is_text_input_focused(w, cx),
            )
        {
            if !event.is_held {
                self.toggle_note_tool(w, cx);
            }
        } else if self.prefs.shortcuts.matches_any_non_typing(
            k,
            &[
                crate::shortcuts::ShortcutAction::NextTab,
                crate::shortcuts::ShortcutAction::PrevTab,
                crate::shortcuts::ShortcutAction::CloseTab,
                crate::shortcuts::ShortcutAction::SaveAnnotatedCopy,
                crate::shortcuts::ShortcutAction::OpenPdf,
            ],
        ) || (!k.modifiers.control
            && !k.modifiers.alt
            && !k.modifiers.platform
            && k.key == "tab")
        {
            return false;
        } else {
            return typing;
        }
        cx.stop_propagation();
        w.prevent_default();
        true
    }

    pub(super) fn add_note_markers(
        &self,
        mut sheet: Stateful<Div>,
        page: usize,
        raster: &Raster,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let slot = self.layout.sheets[page];
        let interactive = self.markup_hint().is_none() && !self.notes.placing;
        let area = |r: SearchRect| {
            div()
                .absolute()
                .left(px(r.left * slot.width))
                .top(px(r.top * slot.height))
                .w(px((r.right - r.left) * slot.width))
                .h(px((r.bottom - r.top) * slot.height))
                .when(interactive, |d| d.cursor_pointer())
        };
        for item in &raster.notes {
            // The file's appearance is already painted on the page. Only add a hit target.
            let index = item.index;
            sheet = sheet.child(area(item.rect).id(("file-note", index)).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |r, _, w, cx| {
                    if !interactive {
                        return;
                    }
                    cx.stop_propagation();
                    if let Some(note) = r
                        .cache
                        .get(&page)
                        .and_then(|p| p.notes.iter().find(|n| n.index == index))
                        .cloned()
                    {
                        r.show_embedded(page, note, w, cx);
                    }
                }),
            ));
        }
        for (id, note) in self.annotations.notes_on_page(page) {
            let bounds = note.rect(self.sizes[page]);
            sheet = sheet.child(
                area(bounds)
                    .id(("local-note", id))
                    .border_1()
                    .border_color(rgb(0xb08527))
                    .rounded_sm()
                    .bg(rgb(0xffdc76))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap(px(2.))
                    .child(div().w(relative(0.56)).h(px(1.)).bg(rgb(0x806325)))
                    .child(div().w(relative(0.40)).h(px(1.)).bg(rgb(0x806325)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |r, _, w, cx| {
                            if !interactive {
                                return;
                            }
                            cx.stop_propagation();
                            let note = r
                                .annotations
                                .notes_on_page(page)
                                .find(|(i, _)| *i == id)
                                .map(|(_, n)| n.clone());
                            if let Some(n) = note {
                                r.edit_note(
                                    page,
                                    DraftOrigin::Local {
                                        id: Some(id),
                                        x: n.x,
                                        y: n.y,
                                    },
                                    n.text,
                                    w,
                                    cx,
                                );
                            }
                        }),
                    ),
            );
        }
        // This canvas is paint-only: selecting a pin uses the same hit area at every state.
        sheet.when_some(
            self.active_note_rect(page, raster),
            |sheet, (rect, preview)| {
                sheet.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            let origin = point(
                                bounds.left() + bounds.size.width * rect.left,
                                bounds.top() + bounds.size.height * rect.top,
                            );
                            let marker = Bounds::new(
                                origin,
                                size(
                                    bounds.size.width * (rect.right - rect.left),
                                    bounds.size.height * (rect.bottom - rect.top),
                                ),
                            );
                            if preview {
                                window.paint_quad(quad(
                                    marker,
                                    px(3.),
                                    rgba(0xffdc767a),
                                    px(1.5),
                                    rgb(0x9d7423),
                                    BorderStyle::Dashed,
                                ));
                            } else {
                                window.paint_quad(quad(
                                    marker.dilate(px(2.)),
                                    px(3.),
                                    transparent_black(),
                                    px(1.5),
                                    rgb(0x806125),
                                    BorderStyle::Solid,
                                ));
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                )
            },
        )
    }

    fn active_note_rect(&self, page: usize, raster: &Raster) -> Option<(SearchRect, bool)> {
        match self.notes.card.as_ref()? {
            NoteCard::Embedded { page: p, rect, .. } if page == *p => Some((*rect, false)),
            NoteCard::Draft(d) if page == d.page => match d.origin {
                DraftOrigin::Local { id, x, y } => {
                    let note = Note {
                        page,
                        x,
                        y,
                        text: String::new(),
                    };
                    Some((note.rect(self.sizes[page]), id.is_none()))
                }
                DraftOrigin::Embedded { index, .. } => raster
                    .notes
                    .iter()
                    .find(|n| n.index == index)
                    .map(|n| (n.rect, false)),
            },
            _ => None,
        }
    }

    pub(super) fn note_card(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let card = self.notes.card.as_ref()?;
        let top = self.content_top() + 12.;
        let rem = f32::from(window.rem_size());
        let width = (16. * rem)
            .max(330.)
            .min(f32::from(window.viewport_size().width) - 28.);
        // Reserve the title, actions and borders even with Find open at minimum height.
        let bottom = if self.focus_mode { 0. } else { footer::HEIGHT };
        let body = f32::from(window.viewport_size().height) - top - bottom - 12. - 39. - 47. - 2.;
        let mut container = c
            .popup()
            .absolute()
            .right(px(14.))
            .top(px(top))
            .w(px(width.max(1.)))
            .rounded(px(10.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(cx.listener(|r, _, w, cx| {
                if r.apply_note_draft(cx) {
                    r.notes.card = None;
                    w.focus(&r.focus);
                    cx.notify();
                } else {
                    if let Some(NoteCard::Draft(d)) = &r.notes.card {
                        w.focus(&d.input.focus_handle(cx));
                    }
                    cx.stop_propagation();
                }
            }));
        let page = match card {
            NoteCard::Draft(d) => d.page,
            NoteCard::Embedded { page, .. } => *page,
        };
        container = container.child(
            div()
                .flex()
                .items_center()
                .h(px(39.))
                .rounded_t(px(9.))
                .px(px(12.))
                .gap(px(8.))
                .bg(c.chrome)
                .border_b_1()
                .border_color(c.line)
                .child(
                    div()
                        .size(px(23.))
                        .rounded_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(c.selection_background(0.09))
                        .text_color(c.accent)
                        .child(crate::icons::icon("\u{e70b}", 12.)),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(gpui::rems(13. / 16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(match card {
                            NoteCard::Embedded { .. } => tr("便签 · 只读"),
                            NoteCard::Draft(_) => tr("便签"),
                        }),
                )
                .child(div().text_xs().text_color(c.muted).child(crate::tr_format!(
                    "第 {} 页",
                    "Page {}",
                    page + 1
                ))),
        );
        match card {
            NoteCard::Embedded { text, .. } => {
                container = container
                    .child(
                        div()
                            .id("read-note-body")
                            .p(px(12.))
                            .max_h(px(body.clamp(48., 152.)))
                            .overflow_y_scroll()
                            .text_sm()
                            .child(text.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .px(px(12.))
                            .py(px(8.))
                            .bg(c.panel)
                            .border_t_1()
                            .border_color(c.line)
                            .child(self.button(
                                "close-note",
                                tr("关闭"),
                                c,
                                false,
                                Self::cancel_note,
                                cx,
                            )),
                    );
            }
            NoteCard::Draft(d) => {
                // Let validation messages borrow space from the input without
                // moving Apply or Cancel underneath the pointer.
                let field = div()
                    .flex_1()
                    .min_h_0()
                    .m(px(12.))
                    .pl(px(8.))
                    .bg(c.paper)
                    .border_l_2()
                    .border_color(if d.input.focus_handle(cx).is_focused(window) {
                        c.accent
                    } else {
                        c.line
                    })
                    .child(d.input.clone());
                container = container.child(
                    div()
                        .flex()
                        .flex_col()
                        .h(px(body.clamp(72., 144.)))
                        .child(field)
                        .when_some(d.error.as_ref(), |body, error| {
                            body.child(
                                div()
                                    .id("note-error")
                                    .flex_none()
                                    .max_h(px(2.25 * rem + 6.))
                                    .overflow_y_scroll()
                                    .px(px(12.))
                                    .pb(px(6.))
                                    .text_xs()
                                    .text_color(c.ink)
                                    .child(error.clone()),
                            )
                        }),
                );
                let secondary =
                    |id, label, action: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                        self.button(id, label, c, false, action, cx)
                            .flex_none()
                            .px(px(8.))
                            .text_size(rems(12. / 16.))
                    };
                container = container.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded_b(px(9.))
                        .bg(c.panel)
                        .border_t_1()
                        .border_color(c.line)
                        .when(
                            matches!(d.origin, DraftOrigin::Local { id: Some(_), .. }),
                            |s| s.child(secondary("delete-note", tr("删除"), Self::delete_note)),
                        )
                        .child(div().flex_1())
                        .child(secondary("cancel-note", tr("取消"), Self::cancel_note))
                        .child(self.primary_button(
                            ("apply-note", "\u{e73e}", tr("应用便签（Ctrl+Enter）")),
                            tr("应用便签"),
                            c,
                            Self::accept_note,
                            cx,
                        )),
                );
            }
        }
        Some(container)
    }
}
