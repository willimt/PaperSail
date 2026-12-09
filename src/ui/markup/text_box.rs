use super::*;
use crate::find_input::QueryChanged;
use crate::pdf::graphics::TextLayout;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragMode {
    Move,
    ResizeLeft,
    ResizeRight,
}

struct TextBoxDrag {
    mode: DragMode,
    start: Vertex,
    original: TextLayout,
}

type GraphicCacheKey = (String, [u32; 4], u32, String, [u8; 3], u64, u64);
type HeightCacheKey = (String, String, u32, u32);

pub(super) struct PageTextEditor {
    pub(super) id: Option<TextBoxId>,
    page: usize,
    original: Option<Graphic>,
    initial: TextLayout,
    initial_color: [u8; 3],
    layout: TextLayout,
    color: [u8; 3],
    input: Entity<FindInput>,
    shaper: Arc<WindowTextSystem>,
    dirty: bool,
    picking_modal: bool,
    drag: Option<TextBoxDrag>,
    cached_graphic: std::cell::RefCell<Option<(GraphicCacheKey, Graphic)>>,
    cached_height: std::cell::RefCell<Option<(HeightCacheKey, f32)>>,
    _changes: Subscription,
}

fn ink_bounds(g: &Graphic) -> Option<[f32; 4]> {
    let mut vertices = g.paths.iter().flatten();
    let &[x, y] = vertices.next()?;
    Some(vertices.fold([x, y, x, y], |[l, t, r, b], &[x, y]| {
        [l.min(x), t.min(y), r.max(x), b.max(y)]
    }))
}

fn translated(mut layout: TextLayout, dx: f32, dy: f32) -> TextLayout {
    let [l, t, r, b] = layout.bounds;
    let dx = dx.clamp(-l, (1. - r).max(-l));
    let dy = dy.clamp(-t, (1. - b).max(-t));
    layout.bounds = [l + dx, t + dy, r + dx, b + dy];
    layout
}

fn resized_width(
    mut layout: TextLayout,
    edge_left: bool,
    dx: f32,
    page_w: f32,
    page_h: f32,
) -> TextLayout {
    let [l, t, r, _] = layout.bounds;
    let min_w = ((3. * layout.font_size).max(36.) / page_w.max(1.)).min(1.);
    let (new_l, new_r) = if edge_left {
        ((l + dx).clamp(0., (r - min_w).max(0.)), r)
    } else {
        (l, (r + dx).clamp((l + min_w).min(1.), 1.))
    };
    let min_h = (layout.font_size * lettering::LINE_SPACING / page_h.max(1.)).min(1. - t);
    layout.bounds = [new_l, t, new_r, (t + min_h).min(1.)];
    layout
}

fn layout_at([x, y]: Vertex, w: f32, h: f32) -> TextLayout {
    let font_size = 12_f32.min(h / 4.).min(w / 3.);
    let width = (160. / w).min((1. - x).max(3. * font_size / w)).min(1.);
    let height = (font_size * lettering::LINE_SPACING / h).min(1.);
    let l = x.clamp(0., 1. - width);
    let t = y.clamp(0., 1. - height);
    TextLayout {
        bounds: [l, t, (l + width).min(1.), (t + height).min(1.)],
        font_size,
        family: crate::pdf::graphics::DEFAULT_TEXT_FAMILY.into(),
    }
}

fn existing_layout(graphic: &Graphic, w: f32, h: f32) -> Option<TextLayout> {
    if let Some(layout) = graphic.text_layout.clone() {
        return Some(layout);
    }
    // Older versions stored glyph outlines without the editable frame or type size.
    let bounds = ink_bounds(graphic)?;
    let rows = graphic.caption.as_deref()?.lines().count().max(1) as f32;
    let font_size = ((bounds[3] - bounds[1]) * h / (1.4 * rows - 0.4)).clamp(3., 144.);
    Some(TextLayout {
        bounds: [
            bounds[0],
            bounds[1],
            bounds[2].max((bounds[0] + 30. / w).min(1.)),
            bounds[3],
        ],
        font_size,
        family: crate::pdf::graphics::DEFAULT_TEXT_FAMILY.into(),
    })
}

impl PageTextEditor {
    fn caption(&self) -> &str {
        self.original
            .as_ref()
            .and_then(|g| g.caption.as_deref())
            .unwrap_or("")
    }

    fn is_dirty(&self, cx: &App) -> bool {
        let value = self.input.read(cx).value();
        if self.id.is_none() {
            !value.trim().is_empty()
        } else {
            self.layout != self.initial
                || self.color != self.initial_color
                || value != self.caption()
        }
    }

    fn graphic(&self, size: (f64, f64), cx: &App) -> Result<Option<Graphic>, String> {
        let text = self.input.read(cx).value();
        if text.trim().is_empty() {
            return if self.id.is_some() {
                Err(tr("文本框请输入 1 到 256 个字符。").into())
            } else {
                Ok(None)
            };
        }
        let key: GraphicCacheKey = (
            text.to_owned(),
            self.layout.bounds.map(f32::to_bits),
            self.layout.font_size.to_bits(),
            self.layout.family.clone(),
            self.color,
            size.0.to_bits(),
            size.1.to_bits(),
        );
        if let Some((cached_key, cached)) = &*self.cached_graphic.borrow()
            && *cached_key == key
        {
            return Ok(Some(cached.clone()));
        }
        let [l, t, r, b] = self.layout.bounds;
        let same_width = ((r - l) - (self.initial.bounds[2] - self.initial.bounds[0])).abs() < 1e-5;
        if text == self.caption()
            && self.layout.family == self.initial.family
            && self.layout.font_size == self.initial.font_size
            && same_width
            && let Some(mut g) = self.original.clone()
        {
            // Keep the original glyph shapes and line breaks during a pure move or recolor.
            let dx = l - self.initial.bounds[0];
            let dy = t - self.initial.bounds[1];
            for pt in g.paths.iter_mut().flatten() {
                pt[0] = (pt[0] + dx).clamp(0., 1.);
                pt[1] = (pt[1] + dy).clamp(0., 1.);
            }
            g.color = self.color;
            g.text_layout = Some(self.layout.clone());
            *self.cached_graphic.borrow_mut() = Some((key, g.clone()));
            return Ok(Some(g));
        }
        let (w, h) = (size.0 as f32, size.1 as f32);
        let lines = lettering::layout(
            text,
            &self.layout.family,
            self.layout.font_size,
            (r - l) * w,
            &self.shaper,
        )?;
        let height = lettering::height(&lines, self.layout.font_size);
        let mut paths = lettering::outline(&lines, &self.layout.family, self.layout.font_size)?;
        let mut layout = self.layout.clone();
        let needed = if same_width {
            (height / h).max(b - t)
        } else {
            height / h
        };
        if needed > 1. {
            return Err(tr("文字超出页面，请移动文本框或缩短内容。").into());
        }
        let top = t.min(1. - needed);
        layout.bounds = [l, top, r, (top + needed).min(1.)];
        for pt in paths.iter_mut().flatten() {
            pt[0] = (l + pt[0] / w).clamp(0., 1.);
            pt[1] = (top + pt[1] / h).clamp(0., 1.);
        }
        let graphic = Graphic {
            page: self.page,
            kind: Kind::Text,
            weight: 1.,
            color: self.color,
            image: None,
            paths,
            caption: Some(text.to_owned()),
            text_layout: Some(layout),
            source_index: self.original.as_ref().and_then(|g| g.source_index),
        };
        *self.cached_graphic.borrow_mut() = Some((key, graphic.clone()));
        Ok(Some(graphic))
    }
}

impl Reader {
    pub(in crate::ui) fn select_text_box_tool(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.select_draw(Kind::Text, w, cx);
    }
    pub(in crate::ui) fn text_box_open(&self) -> bool {
        self.markup.text_editor.is_some()
    }
    pub(in crate::ui) fn text_box_dirty(&self) -> bool {
        self.markup.text_editor.as_ref().is_some_and(|e| e.dirty)
    }
    pub(in crate::ui) fn text_box_has_text(&self, cx: &App) -> bool {
        self.markup
            .text_editor
            .as_ref()
            .is_some_and(|e| !e.input.read(cx).value().is_empty())
    }
    pub(in crate::ui) fn discard_text_box(&mut self, cx: &mut Context<Self>) {
        if self.markup.text_editor.take().is_some() {
            self.notify_annotation_change(cx);
        }
    }
    pub(in crate::ui) fn text_box_focus(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.markup.text_editor.as_ref()?.input.focus_handle(cx))
    }
    pub(in crate::ui) fn recovery_text_box(
        &self,
        cx: &App,
    ) -> Option<(Option<TextBoxId>, Graphic)> {
        let e = self.markup.text_editor.as_ref().filter(|e| e.dirty)?;
        Some((e.id, e.graphic(*self.sizes.get(e.page)?, cx).ok()??))
    }
    pub(in crate::ui) fn commit_text_box(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(e) = self.markup.text_editor.as_ref() else {
            return true;
        };
        e.input.update(cx, |i, cx| i.finish_composition(cx));
        let dirty = e.is_dirty(cx);
        if dirty {
            match e.graphic(self.sizes[e.page], cx) {
                Ok(Some(g)) => {
                    self.annotations.set_text_box(e.id, g);
                }
                Ok(None) => {}
                Err(message) => {
                    self.message = message;
                    cx.notify();
                    return false;
                }
            }
        }
        self.markup.text_editor = None;
        if dirty {
            self.notify_annotation_change(cx);
        } else {
            cx.notify();
        }
        true
    }

    pub(in crate::ui) fn text_box_focused(&self, w: &Window, cx: &App) -> bool {
        self.markup
            .text_editor
            .as_ref()
            .is_some_and(|e| e.input.focus_handle(cx).is_focused(w))
    }
    pub(in crate::ui) fn text_box_composing(&self, w: &Window, cx: &App) -> bool {
        self.markup.text_editor.as_ref().is_some_and(|e| {
            e.input.focus_handle(cx).is_focused(w) && e.input.read(cx).is_composing()
        })
    }
    pub(super) fn text_box_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = self.markup.text_editor.as_ref().unwrap();
        let focused = editor.input.focus_handle(cx).is_focused(w);
        if focused && editor.input.read(cx).is_composing() {
            return true;
        }
        let key = &e.keystroke;
        match (key.modifiers.control, key.key.as_str()) {
            (false, "escape")
                if !key.modifiers.alt && !key.modifiers.shift && !key.modifiers.platform =>
            {
                self.markup.text_editor = None;
                self.notify_annotation_change(cx);
                w.focus(&self.focus);
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
                true
            }
            (true, "enter")
                if !key.modifiers.alt && !key.modifiers.shift && !key.modifiers.platform =>
            {
                if !self.commit_text_box(cx) {
                    return true;
                }
                w.focus(&self.focus);
                w.prevent_default();
                cx.stop_propagation();
                cx.notify();
                true
            }
            _ if self.prefs.shortcuts.matches_any_non_typing(
                key,
                &[
                    crate::shortcuts::ShortcutAction::SaveAnnotatedCopy,
                    crate::shortcuts::ShortcutAction::CloseTab,
                    crate::shortcuts::ShortcutAction::NextTab,
                    crate::shortcuts::ShortcutAction::PrevTab,
                    crate::shortcuts::ShortcutAction::OpenPdf,
                    crate::shortcuts::ShortcutAction::OpenSettings,
                    crate::shortcuts::ShortcutAction::PrintDocument,
                ],
            ) =>
            {
                false
            }
            _ => focused && key.key != "tab",
        }
    }

    fn hit_text_box(&self, page: usize, point: Vertex) -> Option<(TextBoxId, Graphic)> {
        let slot = self.layout.sheets[page];
        let inside = |[l, t, r, b]: [f32; 4]| {
            point[0] >= l - 3. / slot.width
                && point[0] <= r + 3. / slot.width
                && point[1] >= t - 3. / slot.height
                && point[1] <= b + 3. / slot.height
        };
        let hit = |g: &Graphic| {
            g.text_layout
                .as_ref()
                .is_none_or(|layout| inside(layout.bounds))
                && ink_bounds(g).is_some_and(inside)
        };
        self.annotations
            .text_boxes_on_page(page)
            .rev()
            .find(|(_, g)| hit(g))
            .map(|(id, g)| (id, g.clone()))
            .or_else(|| {
                self.cache
                    .get(&page)?
                    .text_boxes
                    .iter()
                    .rev()
                    .find_map(|g| {
                        let id = TextBoxId::Embedded {
                            page,
                            index: g.source_index?,
                        };
                        (self.annotations.text_box(id).is_none() && hit(g)).then(|| (id, g.clone()))
                    })
            })
    }

    pub(super) fn text_box_down(
        &mut self,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.commit_text_box(cx) {
            cx.stop_propagation();
            return true;
        }
        let mode = self.markup.mode;
        if !self.can_annotate
            || self.saving_annotations()
            || self.notes.placing
            || mode.is_some_and(|k| k != Kind::Text)
        {
            return false;
        }
        let Some(p) = self.text_point(e.position, false) else {
            return false;
        };
        if !self.cache.contains_key(&p.page) {
            return false;
        }
        let pt = [p.x as f32, p.y as f32];
        let existing = self.hit_text_box(p.page, pt);
        if existing.is_none() && mode != Some(Kind::Text) {
            return false;
        }
        if !self.prepare_tool_panel(cx) {
            cx.stop_propagation();
            return true;
        }
        let (pw, ph) = self.sizes[p.page];
        let (id, original) = existing.map_or((None, None), |(id, g)| (Some(id), Some(g)));
        let initial = original
            .as_ref()
            .and_then(|g| existing_layout(g, pw as f32, ph as f32))
            .unwrap_or_else(|| layout_at(pt, pw as f32, ph as f32));
        let caption = original
            .as_ref()
            .and_then(|g| g.caption.clone())
            .unwrap_or_default();
        let color = original
            .as_ref()
            .map_or_else(|| self.ink_color(), |g| g.color);
        self.dismiss_doc_tools();
        self.selection = Default::default();
        let click = id.map(|_| e.position);
        let input = cx.new(|cx| FindInput::page_text(caption, click, cx));
        let changes = cx.subscribe(&input, |r, input, _: &QueryChanged, cx| {
            if let Some(e) = &mut r.markup.text_editor
                && e.input == input
            {
                e.dirty = e.is_dirty(cx);
                r.notify_annotation_change(cx);
            }
        });
        w.focus(&input.focus_handle(cx));
        self.markup.text_editor = Some(PageTextEditor {
            id,
            original,
            input,
            page: p.page,
            initial: initial.clone(),
            initial_color: color,
            layout: initial,
            color,
            dirty: false,
            picking_modal: false,
            drag: None,
            cached_graphic: Default::default(),
            cached_height: Default::default(),
            _changes: changes,
            shaper: w.text_system().clone(),
        });
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn drag_text_box(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(editor) = &self.markup.text_editor else {
            return false;
        };
        let Some(drag) = &editor.drag else {
            return false;
        };
        let mode = drag.mode;
        let start = drag.start;
        let original = drag.original.clone();
        let page = editor.page;
        let Some(pt) = self.clamped_page_point(page, pos) else {
            return true;
        };
        let (pw, ph) = self.sizes[page];
        let layout = match mode {
            DragMode::Move => translated(original, pt[0] - start[0], pt[1] - start[1]),
            DragMode::ResizeLeft => {
                resized_width(original, true, pt[0] - start[0], pw as f32, ph as f32)
            }
            DragMode::ResizeRight => {
                resized_width(original, false, pt[0] - start[0], pw as f32, ph as f32)
            }
        };
        let e = self.markup.text_editor.as_mut().unwrap();
        e.layout = layout;
        e.dirty = e.is_dirty(cx);
        cx.notify();
        true
    }
    pub(super) fn end_text_box_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(e) = &mut self.markup.text_editor
            && e.drag.take().is_some()
        {
            self.notify_annotation_change(cx);
        }
    }
    pub(super) fn page_text_editor(
        &self,
        page: usize,
        c: Colors,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let e = self
            .markup
            .text_editor
            .as_ref()
            .filter(|e| e.page == page)?;
        let [l, t, r, b] = e.layout.bounds;
        let slot = self.layout.sheets[page];
        let scale = slot.width / self.sizes[page].0 as f32;
        let font_px = e.layout.font_size * scale;
        let toolbar_h = 28_f32.min(slot.height);
        let gap = 4.;
        let page_width = self.sizes[page].0 as f32;
        let content_width = (r - l) * page_width;
        let width = (content_width * scale + 2.).min(slot.width);
        let left = (l * slot.width).min(slot.width - width);
        let value = e.input.read(cx).value();
        let line_h = font_px * lettering::LINE_SPACING;
        let height = if value.is_empty() {
            line_h
        } else {
            let hkey: HeightCacheKey = (
                value.to_owned(),
                e.layout.family.clone(),
                e.layout.font_size.to_bits(),
                content_width.to_bits(),
            );
            let unscaled = if let Some((k, cached_h)) = &*e.cached_height.borrow()
                && *k == hkey
            {
                Some(*cached_h)
            } else {
                let measured = lettering::layout(
                    value,
                    &e.layout.family,
                    e.layout.font_size,
                    content_width,
                    &e.shaper,
                )
                .ok()
                .map(|lines| lettering::height(&lines, e.layout.font_size));
                if let Some(h) = measured {
                    *e.cached_height.borrow_mut() = Some((hkey, h));
                }
                measured
            };
            unscaled.map_or(line_h * 8., |h| h * scale)
        };
        let same_width = ((r - l) - (e.initial.bounds[2] - e.initial.bounds[0])).abs() < 1e-5;
        let base_h = if same_width {
            ((b - t) * slot.height).max(height)
        } else {
            height
        };
        let text_height = base_h.clamp(line_h, line_h * 8.) + 2.;
        let text_height = text_height.min((slot.height - toolbar_h - gap).max(1.));
        let text_top = (t * slot.height).min((slot.height - text_height).max(0.));
        // Add breathing room outside the PDF text bounds so the caret and line breaks
        // stay at the same page coordinates when editing ends.
        let inset_l = left.min(6.);
        let inset_r = (slot.width - left - width).clamp(0., 6.);
        let inset_t = text_top.min(4.);
        let inset_b = (slot.height - text_top - text_height).clamp(0., 4.);
        let body_left = left - inset_l;
        let body_top = text_top - inset_t;
        let body_width = width + inset_l + inset_r;
        let body_height = text_height + inset_t + inset_b;
        let toolbar_w = 198_f32.min(slot.width);
        let toolbar_left = body_left.min(slot.width - toolbar_w);
        let toolbar_top = if body_top >= toolbar_h + gap {
            body_top - toolbar_h - gap
        } else {
            (body_top + body_height + gap).min(slot.height - toolbar_h)
        };
        let top = body_top.min(toolbar_top);
        let handle = div()
            .id("move-inline-text-box")
            .flex_none()
            .w(px(20.))
            .h_full()
            .rounded(px(3.))
            .hover(|d| d.bg(c.muted.opacity(0.10)))
            .flex()
            .items_center()
            .justify_center()
            .cursor(
                if e.drag.as_ref().is_some_and(|d| d.mode == DragMode::Move) {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                },
            )
            .tooltip(move |_, cx| {
                cx.new(|_| tabs::HeaderTip(tr("拖动移动文本框").into(), c))
                    .into()
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, event: &MouseDownEvent, w, cx| {
                    if let Some(p) = s.clamped_page_point(page, event.position)
                        && let Some(ed) = &mut s.markup.text_editor
                    {
                        ed.drag = Some(TextBoxDrag {
                            mode: DragMode::Move,
                            start: p,
                            original: ed.layout.clone(),
                        });
                        w.focus(&ed.input.focus_handle(cx));
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children((0..3).map(|_| {
                        div()
                            .flex()
                            .gap(px(2.))
                            .children((0..2).map(|_| div().size(px(2.)).rounded_full().bg(c.muted)))
                    })),
            );
        let mut bar = div()
            .absolute()
            .left_0()
            .top(px(toolbar_top - top))
            .w(px(toolbar_w))
            .h(px(toolbar_h))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(4.))
            .bg(c.paper)
            .rounded(px(6.))
            .shadow_sm()
            .border_1()
            .border_color(c.line)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(handle);
        for (i, (&ink, label)) in super::INKS
            .iter()
            .zip(["墨黑", "朱红", "靛蓝", "松绿"])
            .enumerate()
        {
            let selected = e.color == ink;
            let swatch =
                rgb((u32::from(ink[0]) << 16) | (u32::from(ink[1]) << 8) | u32::from(ink[2]));
            bar = bar.child(
                div()
                    .id(("inline-text-swatch", i))
                    .flex_none()
                    .size(px(18.))
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |d| d.bg(c.muted.opacity(0.12)))
                    .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(tr(label).into(), c)).into())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(ed) = &mut s.markup.text_editor {
                            ed.color = ink;
                            ed.dirty = ed.is_dirty(cx);
                            w.focus(&ed.input.focus_handle(cx));
                            s.notify_annotation_change(cx);
                        }
                    }))
                    .child(
                        div()
                            .size(px(12.))
                            .rounded_full()
                            .bg(swatch)
                            .border_1()
                            .border_color(if selected {
                                c.accent
                            } else {
                                c.ink.opacity(0.20)
                            })
                            .when(selected, |d| d.border_2()),
                    ),
            );
        }
        let custom_color = !super::INKS.contains(&e.color);
        bar = bar
            .child(
                self.header_button(
                    ("inline-text-color", "\u{e790}", tr("自定义颜色")),
                    None,
                    custom_color,
                    c,
                    Self::choose_text_color,
                    cx,
                )
                .h(px(22.))
                .w(px(22.)),
            )
            .child(div().flex_none().w(px(1.)).h(px(14.)).mx(px(1.)).bg(c.line))
            .child(
                self.header_button(
                    ("inline-font", "\u{e8d2}", tr("字体和字号")),
                    None,
                    false,
                    c,
                    Self::choose_text_font,
                    cx,
                )
                .h(px(22.))
                .w(px(22.)),
            )
            .child(
                self.header_button(
                    (
                        "commit-inline-text",
                        "\u{e73e}",
                        tr("保存文本框（Ctrl+Enter）"),
                    ),
                    None,
                    false,
                    c,
                    |s, w, cx| {
                        if s.commit_text_box(cx) {
                            w.focus(&s.focus);
                        }
                    },
                    cx,
                )
                .bg(c.selection_background(0.12))
                .text_color(c.accent)
                .h(px(22.))
                .w(px(22.)),
            );
        let [red, green, blue] = e.color;
        let ink = rgb((u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue));
        let body = div()
            .absolute()
            .left(px(body_left - toolbar_left))
            .top(px(body_top - top))
            .w(px(body_width))
            .h(px(body_height))
            .pl(px(inset_l))
            .pr(px(inset_r))
            .pt(px(inset_t))
            .pb(px(inset_b))
            .rounded(px(4.))
            .overflow_hidden()
            .border_1()
            .border_color(c.accent.opacity(0.6))
            .bg(white())
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .font_family(e.layout.family.clone())
            .text_size(px(font_px))
            .text_color(if value.is_empty() { rgb(0x626b77) } else { ink })
            .child(e.input.clone());
        let resize_handle = |id: &'static str, mode: DragMode, x_pos: f32, always_visible: bool| {
            let active = e.drag.as_ref().is_some_and(|d| d.mode == mode);
            div()
                .id(id)
                .absolute()
                .left(px(x_pos))
                .top(px(body_top - top))
                .w(px(7.))
                .h(px(body_height))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::ResizeLeftRight)
                .group(id)
                .tooltip(move |_, cx| {
                    cx.new(|_| tabs::HeaderTip(tr("拖动调整宽度").into(), c))
                        .into()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, event: &MouseDownEvent, w, cx| {
                        if let Some(p) = s.clamped_page_point(page, event.position)
                            && let Some(ed) = &mut s.markup.text_editor
                        {
                            ed.drag = Some(TextBoxDrag {
                                mode,
                                start: p,
                                original: ed.layout.clone(),
                            });
                            w.focus(&ed.input.focus_handle(cx));
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }),
                )
                .child(
                    div()
                        .w(px(2.5))
                        .h(px(14_f32.min((body_height - 4.).max(4.))))
                        .rounded_full()
                        .bg(if active {
                            c.accent
                        } else if always_visible {
                            c.accent.opacity(0.65)
                        } else {
                            transparent_black()
                        })
                        .group_hover(id, move |d| d.bg(c.accent)),
                )
        };
        let left_handle = resize_handle(
            "resize-text-box-left",
            DragMode::ResizeLeft,
            body_left - toolbar_left,
            false,
        );
        let right_handle = resize_handle(
            "resize-text-box-right",
            DragMode::ResizeRight,
            body_left - toolbar_left + body_width - 7.,
            true,
        );
        let identity = e.input.entity_id();
        let finish =
            move |s: &mut Self, _: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>| {
                if let Some(ed) = &s.markup.text_editor
                    && ed.input.entity_id() == identity
                    && ed.drag.is_none()
                    && !ed.picking_modal
                {
                    let was_focused = ed.input.focus_handle(cx).is_focused(w);
                    if s.commit_text_box(cx) {
                        if was_focused {
                            w.focus(&s.focus);
                        }
                    } else if let Some(focus) = s.text_box_focus(cx) {
                        w.focus(&focus);
                        cx.stop_propagation();
                    }
                }
            };
        Some(
            div()
                .id(("inline-text-editor", page))
                .absolute()
                .left(px(toolbar_left))
                .top(px(top))
                .w(px(toolbar_w.max(body_left - toolbar_left + body_width)))
                .h(px(
                    (body_top + body_height).max(toolbar_top + toolbar_h) - top
                ))
                .on_mouse_down(MouseButton::Left, cx.listener(finish))
                .on_mouse_down_out(cx.listener(finish))
                .child(body)
                .child(left_handle)
                .child(right_handle)
                .child(bar),
        )
    }
}
impl Reader {
    fn choose_text_color(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.markup.text_editor.as_mut() else {
            return;
        };
        if e.picking_modal {
            return;
        }
        let identity = e.input.entity_id();
        let current = e.color;
        e.picking_modal = true;
        let task = cx.background_executor().spawn(async move {
            use windows::Win32::{
                Foundation::{COLORREF, HWND},
                UI::Controls::Dialogs::{
                    CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW, CommDlgExtendedError,
                },
            };
            let mut cust = [COLORREF(0x00ff_ffff); 16];
            let initial = u32::from(current[0])
                | (u32::from(current[1]) << 8)
                | (u32::from(current[2]) << 16);
            let mut dialog = CHOOSECOLORW {
                lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
                hwndOwner: HWND::default(),
                rgbResult: COLORREF(initial),
                lpCustColors: cust.as_mut_ptr(),
                Flags: CC_RGBINIT | CC_FULLOPEN,
                ..Default::default()
            };
            if unsafe { ChooseColorW(&mut dialog) }.as_bool() {
                let raw = dialog.rgbResult.0;
                Ok(Some([raw as u8, (raw >> 8) as u8, (raw >> 16) as u8]))
            } else {
                let code = unsafe { CommDlgExtendedError() }.0;
                if code == 0 { Ok(None) } else { Err(code) }
            }
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |r, w, cx| {
                let Some(e) = r
                    .markup
                    .text_editor
                    .as_mut()
                    .filter(|e| e.input.entity_id() == identity)
                else {
                    return;
                };
                e.picking_modal = false;
                w.focus(&e.input.focus_handle(cx));
                match result {
                    Ok(Some(color)) => {
                        e.color = color;
                        e.dirty = e.is_dirty(cx);
                        r.notify_annotation_change(cx);
                    }
                    Err(code) => {
                        r.message = crate::tr_format!(
                            "无法打开颜色选择器（{code}）。",
                            "Could not open the color picker ({code})."
                        );
                        cx.notify();
                    }
                    Ok(None) => cx.notify(),
                }
            });
        })
        .detach();
    }

    pub(super) fn choose_text_font(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.markup.text_editor.as_mut() else {
            return;
        };
        if e.picking_modal {
            return;
        }
        let identity = e.input.entity_id();
        let family = e.layout.family.clone();
        let font_size = e.layout.font_size;
        e.picking_modal = true;
        let dialog = crate::typography::pick(w, cx, &self.prefs, family, font_size, (4, 144));
        cx.spawn_in(w, async move |this, cx| {
            let choice = dialog.await;
            let _ = this.update_in(cx, |r, w, cx| {
                let Some(e) = r
                    .markup
                    .text_editor
                    .as_mut()
                    .filter(|e| e.input.entity_id() == identity)
                else {
                    return;
                };
                e.picking_modal = false;
                w.focus(&e.input.focus_handle(cx));
                match choice {
                    Ok(Some((family, size))) => {
                        e.layout.family = family;
                        e.layout.font_size = size;
                        e.dirty = e.is_dirty(cx);
                        r.notify_annotation_change(cx);
                    }
                    Err(err) => {
                        r.message = err;
                        cx.notify();
                    }
                    Ok(None) => cx.notify(),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{layout_at, resized_width, translated};

    #[test]
    fn placing_near_the_right_edge_uses_the_remaining_width() {
        let layout = layout_at([0.91, 0.45], 600., 800.);
        assert!((layout.bounds[0] - 0.91).abs() < 1e-6);
        assert!((layout.bounds[2] - 1.).abs() < 1e-6);
        assert_eq!(layout.bounds[1], 0.45);
    }

    #[test]
    fn dragging_beyond_the_sheet_preserves_size_and_type() {
        let initial = layout_at([0.42, 0.25], 600., 800.);
        let moved = translated(initial.clone(), -2., 2.);
        let [l, t, r, b] = moved.bounds;
        assert_eq!(l, 0.);
        assert!((b - 1.).abs() < 1e-6);
        assert!((r - l - (initial.bounds[2] - initial.bounds[0])).abs() < 1e-6);
        assert!((b - t - (initial.bounds[3] - initial.bounds[1])).abs() < 1e-6);
        assert_eq!(initial.font_size, moved.font_size);
    }

    #[test]
    fn resizing_width_clamps_to_page_edges_and_minimum_width() {
        let initial = layout_at([0.3, 0.2], 600., 800.);
        let wider_right = resized_width(initial.clone(), false, 2., 600., 800.);
        assert_eq!(wider_right.bounds[0], initial.bounds[0]);
        assert_eq!(wider_right.bounds[2], 1.);

        let narrow_right = resized_width(initial.clone(), false, -2., 600., 800.);
        assert!((narrow_right.bounds[2] - narrow_right.bounds[0] - 36. / 600.).abs() < 1e-6);

        let wider_left = resized_width(initial.clone(), true, -2., 600., 800.);
        assert_eq!(wider_left.bounds[0], 0.);
        assert_eq!(wider_left.bounds[2], initial.bounds[2]);

        let narrow_left = resized_width(initial.clone(), true, 2., 600., 800.);
        assert!((narrow_left.bounds[2] - narrow_left.bounds[0] - 36. / 600.).abs() < 1e-6);
    }
}
