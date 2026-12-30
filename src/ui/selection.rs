use super::*;
use crate::i18n::tr;
use crate::pdf::selection::{SelectionQuery, TextPoint, TextSelection};

mod menu;

#[derive(Clone, Copy)]
enum CopyMode {
    Original,
    Smart,
}

impl CopyMode {
    fn text(self, selected: &TextSelection) -> Result<Option<String>, String> {
        if selected.text.is_empty() {
            return Ok(None);
        }
        if !selected.can_copy {
            return Err(tr("此 PDF 的权限限制了文字复制。").into());
        }
        // Paragraph cleanup is entirely local. Never send or truncate copied text.
        let text = match self {
            Self::Original => selected.text.clone(),
            Self::Smart => crate::ai::text::clean_pdf_paragraph(&selected.text),
        };
        Ok((!text.is_empty()).then_some(text))
    }
}

#[derive(Clone, Copy)]
enum LookupAction {
    DoubleClick(Point<Pixels>),
    Manual(Point<Pixels>),
    Menu(Point<Pixels>),
}

#[derive(Clone, Copy)]
struct SelectionPress {
    previously_selected: Option<highlights::MarkId>,
    anchor: TextPoint,
    start: Point<Pixels>,
    cursor: Point<Pixels>,
    dragging: bool,
}

#[derive(Default)]
pub(super) struct Selection {
    press: Option<SelectionPress>,
    pub(super) desired: Option<SelectionQuery>,
    pub(super) result: Option<TextSelection>,
    pub(super) error: Option<String>,
    pub(super) task: Option<Task<()>>,
    copy_requested: Option<CopyMode>,
    mark_requested: Option<crate::pdf::highlights::TextStyle>,
    pending_lookup: Option<LookupAction>,
    pub(super) toolbar_pending: Option<Point<Pixels>>,
    pub(super) translate_requested: Option<Option<Point<Pixels>>>,
    pub(super) menu_at: Option<Point<Pixels>>,
    menu_reference: Option<menu::MenuReference>,
    menu_selected: usize,
    mark_color: Option<[u8; 3]>,
}

impl Selection {
    pub(super) fn pressed(&self) -> bool {
        self.press.is_some()
    }

    pub(super) fn end_gesture(&mut self) {
        self.press = None;
        self.pending_lookup = None;
        self.toolbar_pending = None;
        self.translate_requested = None;
        self.menu_at = None;
        self.menu_reference = None;
        self.copy_requested = None;
        self.mark_requested = None;
    }

    pub(super) fn has_lookup_interaction(&self) -> bool {
        self.pending_lookup.is_some() || self.menu_at.is_some()
    }
}

impl Reader {
    fn mark_color_for(&self, style: crate::pdf::highlights::TextStyle) -> [u8; 3] {
        self.selection.mark_color.unwrap_or_else(|| {
            if style == crate::pdf::highlights::TextStyle::Highlight {
                self.prefs.highlight_color.rgb()
            } else {
                self.ink_color()
            }
        })
    }

    pub(super) fn mark_selection(&mut self, cx: &mut Context<Self>) {
        self.mark_selection_with(crate::pdf::highlights::TextStyle::Highlight, cx);
    }

    pub(super) fn mark_selection_with(
        &mut self,
        style: crate::pdf::highlights::TextStyle,
        cx: &mut Context<Self>,
    ) {
        if self.saving_annotations() {
            return;
        }
        if self.selection.task.is_some() {
            self.selection.mark_requested = Some(style);
            return;
        }
        let Some(selected) = self.selection.result.as_ref() else {
            return;
        };
        if selected.pages.is_empty() {
            return;
        }
        if !selected.can_annotate {
            self.selection.error = Some(tr("此 PDF 的权限限制了添加批注。").to_owned());
            cx.notify();
            return;
        }
        let selected = self.selection.result.take().unwrap();
        let color = self.mark_color_for(style);
        self.selection = Selection::default();
        self.hide_selection_toolbar();
        self.definition = None;
        self.add_highlight(selected.pages, style, color, cx);
    }

    pub(super) fn has_selection(&self) -> bool {
        self.selection
            .result
            .as_ref()
            .is_some_and(|s| !s.text.is_empty())
    }

    pub(super) fn copy_selection(&mut self, cx: &mut Context<Self>) {
        self.copy_with(CopyMode::Original, cx);
    }

    pub(super) fn can_smart_copy(&self) -> bool {
        self.selection
            .result
            .as_ref()
            .is_some_and(|s| s.can_copy && !s.text.is_empty())
    }

    pub(super) fn smart_copy_selection(&mut self, cx: &mut Context<Self>) {
        self.copy_with(CopyMode::Smart, cx);
    }

    fn copy_with(&mut self, mode: CopyMode, cx: &mut Context<Self>) {
        // A key press immediately after mouse-up must copy the final extent.
        if self.selection.task.is_some() {
            self.selection.copy_requested = Some(mode);
        } else if let Some(value) = &self.selection.result {
            match mode.text(value) {
                Ok(None) => return,
                Ok(Some(text)) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.selection.toolbar_pending = None;
                    self.hide_selection_toolbar();
                }
                Err(error) => self.selection.error = Some(error),
            }
            cx.notify();
        }
    }

    pub(super) fn text_point(&self, position: Point<Pixels>, clamp: bool) -> Option<TextPoint> {
        let bounds = self.scroll.bounds();
        if !clamp && !bounds.contains(&position) {
            return None;
        }
        let cursor = position - bounds.origin;
        let pan = self.scroll.offset();
        let (page, x, y) = self.layout.selection_point(
            cursor.map(f32::from),
            pan.map(|p| -f32::from(p)),
            self.viewport_width,
            clamp,
        )?;
        Some(TextPoint {
            page,
            x: x.into(),
            y: y.into(),
        })
    }

    pub(super) fn selection_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opening || self.layout.sheets.is_empty() {
            return;
        }
        if self.markup_down(event, window, cx) {
            return;
        }
        if self.notes.placing {
            if let Some(p) = self.text_point(event.position, false) {
                self.place_note(p, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        let previously_selected = self.selected_mark_id();
        self.cancel_page_interaction();
        self.selection = Selection::default();
        self.selection.press =
            self.text_point(event.position, false)
                .map(|anchor| SelectionPress {
                    previously_selected,
                    anchor,
                    start: event.position,
                    cursor: event.position,
                    dragging: false,
                });
        window.focus(&self.focus);
        cx.notify();
    }

    fn drag_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(press) = &mut self.selection.press else {
            return;
        };
        press.cursor = position;
        if !press.dragging
            && (position.x - press.start.x)
                .abs()
                .max((position.y - press.start.y).abs())
                < px(4.)
        {
            return;
        }
        press.dragging = true;
        let anchor = press.anchor;
        if let Some(focus) = self.text_point(position, true) {
            self.request_selection(SelectionQuery::Range { anchor, focus }, cx);
        }
    }

    fn selection_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.press.is_none() || event.button != MouseButton::Left {
            return;
        }
        self.drag_to(event.position, cx);
        let press = self.selection.press.take().unwrap();
        if press.dragging {
            if self.prefs.ai.selection_toolbar {
                if self.selection.task.is_some() {
                    self.selection.toolbar_pending = Some(event.position);
                } else {
                    self.show_selection_toolbar(event.position, cx);
                }
            }
            cx.stop_propagation();
            return;
        }
        let Some(end) = self
            .text_point(event.position, false)
            .filter(|p| p.page == press.anchor.page)
        else {
            return;
        };
        if self.select_clicked_mark(
            event.position,
            press.previously_selected,
            event.click_count > 1,
        ) {
            window.focus(&self.focus);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let link = self
            .cache
            .get(&end.page)
            .and_then(|r| links::hit(&r.links, end.x as f32, end.y as f32))
            .filter(|link| link.contains(press.anchor.x as f32, press.anchor.y as f32));
        if let Some(link) = link {
            if event.click_count == 1 {
                match link.target.clone() {
                    crate::pdf::links::LinkAction::Internal(target) => self.follow_link(
                        target,
                        links::LinkPane::Document { chapter: None },
                        window,
                        cx,
                    ),
                    crate::pdf::links::LinkAction::Web(url) => cx.open_url(&url),
                }
            }
        } else if event.click_count == 2 {
            self.selection.pending_lookup = self
                .prefs
                .lookup_enabled
                .then_some(LookupAction::DoubleClick(event.position));
            if !self.prefs.lookup_enabled && self.prefs.ai.selection_toolbar {
                self.selection.toolbar_pending = Some(event.position);
            }
            self.request_selection(SelectionQuery::Word(end), cx);
            if !self.prefs.lookup_enabled
                && self.prefs.ai.selection_toolbar
                && self.selection.task.is_none()
                && self.has_selection()
                && let Some(pos) = self.selection.toolbar_pending.take()
            {
                self.show_selection_toolbar(pos, cx);
            }
        }
    }

    // Windows captures the mouse on button-down. Listen at window scope so the
    // same drag can cross page, sidebar and window edges before button-up.
    pub(super) fn selection_mouse_capture(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let on_move = cx.listener(|r, event: &MouseMoveEvent, w, cx| {
            let pointer =
                (event.pressed_button == Some(MouseButton::Left)).then_some(event.position);
            if r.move_translation_popup(pointer, false, w, cx) {
                cx.stop_propagation();
                return;
            }
            if r.snapshot_dragging() {
                r.update_snapshot_drag(
                    event.position,
                    event.pressed_button != Some(MouseButton::Left),
                    cx,
                );
                cx.stop_propagation();
                return;
            }
            if r.pan_reference(pointer, false, cx) {
                cx.stop_propagation();
                return;
            }
            if r.reference_drag.is_some() {
                if event.pressed_button == Some(MouseButton::Left) {
                    r.resize_reference(event.position.x, w, cx);
                } else {
                    r.reference_drag = None;
                    cx.notify();
                }
                cx.stop_propagation();
                return;
            }
            if r.sidebar_drag.is_some() {
                if event.pressed_button == Some(MouseButton::Left) {
                    r.resize_sidebar(event.position.x, w, false, cx);
                } else {
                    // A lost native capture must not carry a drag into the next click.
                    r.sidebar_drag = None;
                    cx.notify();
                }
                cx.stop_propagation();
                return;
            }
            if r.translation.sidebar_drag.is_some() {
                if event.pressed_button == Some(MouseButton::Left) {
                    r.resize_translation_sidebar(event.position.x, w, false, cx);
                } else {
                    r.translation.sidebar_drag = None;
                    cx.notify();
                }
                cx.stop_propagation();
                return;
            }
            if r.scrollbar_drag.is_some() {
                if event.pressed_button == Some(MouseButton::Left) {
                    r.drag_scrollbar(event.position.y, false, cx);
                } else {
                    r.scrollbar_drag = None;
                    cx.notify();
                }
                cx.stop_propagation();
                return;
            }
            if event.pressed_button == Some(MouseButton::Left) {
                if r.markup_move(event.position, cx) {
                    return;
                }
                r.drag_to(event.position, cx);
            } else {
                r.selection.press = None;
                r.cancel_interrupted_stroke(cx);
            }
        });
        let on_up = cx.listener(|r, event: &MouseUpEvent, w, cx| {
            if event.button == MouseButton::Left
                && r.move_translation_popup(Some(event.position), true, w, cx)
            {
                cx.stop_propagation();
                return;
            }
            if event.button == MouseButton::Left && r.snapshot_dragging() {
                r.update_snapshot_drag(event.position, true, cx);
                cx.stop_propagation();
                return;
            }
            if event.button == MouseButton::Left && r.pan_reference(Some(event.position), true, cx)
            {
                cx.stop_propagation();
                return;
            }
            if event.button == MouseButton::Left && r.reference_drag.is_some() {
                r.resize_reference(event.position.x, w, cx);
                r.reference_drag = None;
                cx.stop_propagation();
                return;
            }
            if event.button == MouseButton::Left && r.sidebar_drag.is_some() {
                r.resize_sidebar(event.position.x, w, true, cx);
                cx.stop_propagation();
                return;
            }
            if event.button == MouseButton::Left && r.translation.sidebar_drag.is_some() {
                r.resize_translation_sidebar(event.position.x, w, true, cx);
                cx.stop_propagation();
                return;
            }
            if event.button == MouseButton::Left && r.scrollbar_drag.is_some() {
                r.drag_scrollbar(event.position.y, true, cx);
                cx.stop_propagation();
                return;
            }
            if event.button == MouseButton::Left && r.markup_up(event.position, cx) {
                cx.stop_propagation();
                return;
            }
            r.selection_up(event, w, cx);
        });
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        on_move(event, window, cx);
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        on_up(event, window, cx);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn scroll_selection(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(press) = self.selection.press.filter(|p| p.dragging) else {
            return;
        };
        let cursor = (press.cursor - self.scroll.bounds().origin).map(f32::from);
        let step = viewport::selection_scroll_step(
            cursor,
            size(self.viewport_width, self.viewport_height),
        );
        let old = self.scroll.offset();
        let next = point(
            px((f32::from(old.x) - step.x)
                .clamp(-(self.layout.width - self.viewport_width).max(0.), 0.)),
            px((f32::from(old.y) - step.y)
                .clamp(-(self.layout.height - self.viewport_height).max(0.), 0.)),
        );
        if next != old {
            self.scroll.set_offset(next);
            self.drag_to(press.cursor, cx);
            window.request_animation_frame();
        }
    }

    fn request_selection(&mut self, query: SelectionQuery, cx: &mut Context<Self>) {
        if self.selection.desired == Some(query) {
            return;
        }
        self.selection.desired = Some(query);
        if self.selection.task.is_none() {
            self.load_selection(query, cx);
        }
        cx.notify();
    }

    fn load_selection(&mut self, query: SelectionQuery, cx: &mut Context<Self>) {
        let answer = self.worker.select_text(self.document_id, query);
        self.selection.task = Some(cx.spawn(async move |this, cx| {
            let result = answer
                .await
                .unwrap_or_else(|_| Err(tr("文字选区工作线程已停止。").into()));
            let _ = this.update(cx, |r, cx| {
                r.selection.task = None;
                let Some(desired) = r.selection.desired else {
                    return;
                };
                if desired != query {
                    // Keep at most one request in the PDF worker's queue. An
                    // intermediate preview remains useful while dragging.
                    if r.selection.press.is_some()
                        && let Ok(value) = result
                    {
                        r.selection.result = Some(value);
                    }
                    r.load_selection(desired, cx);
                } else {
                    match result {
                        Ok(value) => {
                            r.selection.error = None;
                            r.selection.result = Some(value);
                            if let Some(action) = r.selection.pending_lookup.take() {
                                r.apply_lookup(action, cx);
                            }
                            if let Some(mode) = r.selection.copy_requested.take() {
                                r.copy_with(mode, cx);
                            }
                            if let Some(style) = r.selection.mark_requested.take() {
                                r.mark_selection_with(style, cx);
                            }
                            if let Some(anchor) = r.selection.translate_requested.take() {
                                r.translate_selection_at(anchor, cx);
                            }
                            if let Some(anchor) = r.selection.toolbar_pending.take()
                                && !r
                                    .selection
                                    .result
                                    .as_ref()
                                    .is_none_or(|s| s.text.is_empty())
                                && r.selection.menu_at.is_none()
                                && r.definition.is_none()
                            {
                                r.show_selection_toolbar(anchor, cx);
                            }
                        }
                        Err(error) => {
                            r.selection.result = None;
                            r.selection.copy_requested = None;
                            r.selection.mark_requested = None;
                            r.selection.pending_lookup = None;
                            r.selection.toolbar_pending = None;
                            r.selection.translate_requested = None;
                            r.selection.error = Some(error);
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn can_request_lookup(&self) -> bool {
        self.selection.task.is_some() || self.has_selection()
    }

    pub(super) fn define_selection(&mut self, cx: &mut Context<Self>) {
        let bounds = self.scroll.bounds();
        let anchor = self
            .selection
            .menu_at
            .take()
            .or_else(|| {
                let focus = match self.selection.desired? {
                    SelectionQuery::Range { focus, .. } | SelectionQuery::Word(focus) => focus,
                };
                let sheet = self.layout.sheets.get(focus.page)?;
                let offset = self.scroll.offset();
                let x = sheet.screen_left(self.viewport_width, -f32::from(offset.x))
                    + focus.x as f32 * sheet.width;
                let y = f32::from(offset.y) + sheet.top + focus.y as f32 * sheet.height;
                let p = bounds.origin + point(px(x), px(y));
                bounds.contains(&p).then_some(p)
            })
            .unwrap_or_else(|| bounds.center());
        self.request_lookup(LookupAction::Manual(anchor), cx);
    }

    fn request_lookup(&mut self, action: LookupAction, cx: &mut Context<Self>) {
        if self.selection.task.is_some() {
            self.selection.pending_lookup = Some(action);
        } else {
            self.apply_lookup(action, cx);
        }
        cx.notify();
    }

    fn apply_lookup(&mut self, action: LookupAction, cx: &mut Context<Self>) {
        let Some(selection) = &self.selection.result else {
            return;
        };
        match action {
            LookupAction::DoubleClick(anchor) => {
                if self.prefs.lookup_enabled
                    && let Some(word) = selection.dictionary_word.clone()
                {
                    self.define_word(&word, anchor, cx);
                }
            }
            LookupAction::Manual(anchor) => {
                if let Some(term) = selection.lookup_term() {
                    self.selection.error = None;
                    self.define_word(&term, anchor, cx);
                } else {
                    self.selection.error = Some(tr("请选择要查询的词语或短语。").into());
                }
            }
            LookupAction::Menu(anchor) => {
                self.selection.menu_selected = 0;
                self.selection.menu_at = self
                    .text_point(anchor, false)
                    .filter(|p| selection.contains(*p))
                    .map(|_| anchor);
            }
        }
    }

    pub(super) fn selection_layer(
        &self,
        page: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let reader = cx.entity();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let Some(result) = &reader.read(cx).selection.result else {
                    return;
                };
                let Ok(i) = result.pages.binary_search_by_key(&page, |(page, _)| *page) else {
                    return;
                };
                for rect in merge_selection_rects(&result.pages[i].1) {
                    let origin = point(
                        bounds.left() + bounds.size.width * rect.left,
                        bounds.top() + bounds.size.height * rect.top,
                    );
                    let end = point(
                        bounds.left() + bounds.size.width * rect.right,
                        bounds.top() + bounds.size.height * rect.bottom,
                    );
                    window.paint_quad(
                        fill(Bounds::from_corners(origin, end), rgba(0x3b82f640))
                            .corner_radii(px(2.)),
                    );
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

fn merge_selection_rects(
    runs: &[crate::pdf::selection::SelectedRun],
) -> Vec<crate::pdf::SearchRect> {
    let mut merged: Vec<crate::pdf::SearchRect> = Vec::with_capacity(runs.len());
    for run in runs {
        let rect = run.band;
        if let Some(prev) = merged.last_mut()
            && (prev.top - rect.top).abs() <= 0.002
            && (prev.bottom - rect.bottom).abs() <= 0.002
            && rect.left <= prev.right + 0.003
            && rect.right >= prev.left - 0.003
        {
            prev.left = prev.left.min(rect.left);
            prev.top = prev.top.min(rect.top);
            prev.right = prev.right.max(rect.right);
            prev.bottom = prev.bottom.max(rect.bottom);
        } else {
            merged.push(rect);
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::{CopyMode, TextSelection, merge_selection_rects};
    use crate::pdf::{SearchRect, selection::SelectedRun};

    #[test]
    fn merge_selection_rects_combines_same_line_runs_and_keeps_lines_separate() {
        let band = |l, t, r, b| SelectedRun {
            ink: SearchRect {
                left: l,
                top: t,
                right: r,
                bottom: b,
            },
            band: SearchRect {
                left: l,
                top: t,
                right: r,
                bottom: b,
            },
        };
        let merged = merge_selection_rects(&[
            band(0.10, 0.20, 0.40, 0.25),
            band(0.40, 0.20, 0.43, 0.25),
            band(0.43, 0.20, 0.70, 0.25),
            band(0.10, 0.28, 0.65, 0.33),
        ]);
        assert_eq!(merged.len(), 2);
        assert_eq!(
            (
                merged[0].left,
                merged[0].right,
                merged[0].top,
                merged[0].bottom
            ),
            (0.10, 0.70, 0.20, 0.25)
        );
        assert_eq!(
            (
                merged[1].left,
                merged[1].right,
                merged[1].top,
                merged[1].bottom
            ),
            (0.10, 0.65, 0.28, 0.33)
        );
    }

    #[test]
    fn smart_copy_keeps_full_paragraphs_respects_permissions_and_preserves_the_source() {
        let raw =
            "中\r\n文\r\n\r\n• Long   docu-\nment\n• Next item\n\n".to_owned() + &"A".repeat(7000);
        let mut selected = TextSelection {
            text: raw.clone(),
            ..Default::default()
        };
        assert!(CopyMode::Original.text(&selected).is_err());
        assert!(CopyMode::Smart.text(&selected).is_err());
        selected.can_copy = true;
        assert_eq!(
            CopyMode::Smart.text(&selected).unwrap().unwrap(),
            "中文\n\n• Long document\n• Next item\n\n".to_owned() + &"A".repeat(7000)
        );
        assert_eq!(CopyMode::Original.text(&selected).unwrap(), Some(raw));
        selected.text = "\t \n".to_owned();
        assert_eq!(CopyMode::Smart.text(&selected).unwrap(), None);
    }
}
