use gpui::{prelude::*, *};
use std::ops::Range;
mod history;
mod multiline;
use history::TextHistory;
use multiline::Multiline;

pub(crate) struct QueryChanged;

// Keep empty fields legible in dark and light panels, using the same tint
// for the single-line and multi-line editors.
const PLACEHOLDER_OPACITY: f32 = 0.76;

pub(crate) struct FindInput {
    hint: &'static str,
    focus: FocusHandle,
    text: String,
    anchor: usize,
    caret: usize,
    marked: Option<Range<usize>>,
    line: Option<ShapedLine>,
    origin: Point<Pixels>,
    scroll_x: Pixels,
    dragging: bool,
    multiline: Option<Multiline>,
    secret: bool,
    history: TextHistory,
}

// Return the byte boundary and the UTF-16 offset at that boundary. Windows may
// request a position between the two halves of a surrogate pair.
fn utf8_index(text: &str, units: usize) -> (usize, usize) {
    let mut count = 0;
    for (index, ch) in text.char_indices() {
        if count + ch.len_utf16() > units {
            return (index, count);
        }
        count += ch.len_utf16();
    }
    (text.len(), count)
}

fn byte_range(text: &str, units: Range<usize>) -> Range<usize> {
    let (start, start_units) = utf8_index(text, units.start);
    let end = if units.end <= units.start {
        start
    } else {
        start + utf8_index(&text[start..], units.end - start_units).0
    };
    start..end
}

impl EventEmitter<QueryChanged> for FindInput {}

impl Focusable for FindInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FindInput {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            hint: "查找",
            focus: cx.focus_handle().tab_stop(true),
            text: String::new(),
            caret: 0,
            anchor: 0,
            marked: None,
            line: None,
            origin: Point::default(),
            scroll_x: px(0.),
            dragging: false,
            multiline: None,
            secret: false,
            history: TextHistory::default(),
        }
    }

    pub fn set_hint(&mut self, hint: &'static str, cx: &mut Context<Self>) {
        self.hint = hint;
        cx.notify();
    }

    pub fn with_hint(hint: &'static str, cx: &mut Context<Self>) -> Self {
        Self {
            hint,
            ..Self::new(cx)
        }
    }

    pub fn multiline(text: String, hint: &'static str, cx: &mut Context<Self>) -> Self {
        let mut input = Self::with_hint(hint, cx);
        input.caret = text.len();
        input.anchor = input.caret;
        input.text = text;
        let mut layout = Multiline::default();
        layout.follow_caret = true;
        input.multiline = Some(layout);
        input
    }

    // Let the surrounding panel scroll when its embedded editor reaches
    // an edge. Floating notes still consume the wheel to keep the page still.
    pub(crate) fn in_scroll_panel(mut self) -> Self {
        if let Some(layout) = &mut self.multiline {
            layout.in_scroll_panel = true;
        }
        self
    }

    pub(crate) fn page_text(
        text: String,
        click: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut input = Self::multiline(text, "输入文本…", cx);
        let layout = input.multiline.as_mut().unwrap();
        layout.scale_line_height = true;
        layout.initial_click = click;
        input
    }

    pub fn value(&self) -> &str {
        &self.text
    }

    pub(crate) fn field(
        value: String,
        hint: &'static str,
        secret: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut s = Self::with_hint(hint, cx);
        s.caret = value.len();
        s.anchor = s.caret;
        s.text = value;
        s.secret = secret;
        s
    }

    pub fn set_secret(&mut self, secret: bool, cx: &mut Context<Self>) {
        if self.secret != secret {
            self.secret = secret;
            self.line = None;
            cx.notify();
        }
    }

    fn shaped_index(&self, byte: usize) -> usize {
        if self.secret {
            self.text[..byte].chars().count() * '•'.len_utf8()
        } else {
            byte
        }
    }

    pub fn is_composing(&self) -> bool {
        self.marked.is_some()
    }

    pub fn finish_composition(&mut self, cx: &mut Context<Self>) {
        if self.marked.take().is_some() {
            self.history
                .commit_composition(&self.text, (self.anchor, self.caret));
            cx.emit(QueryChanged);
            cx.notify();
        }
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.anchor = 0;
        self.caret = self.text.len();
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.marked = None;
        self.select_all(cx);
        self.replace(None, "", false, None, cx);
        self.history = TextHistory::default();
    }

    pub fn set_value(&mut self, value: &str, cx: &mut Context<Self>) {
        self.marked = None;
        self.select_all(cx);
        self.replace(None, value, false, None, cx);
        self.history = TextHistory::default();
    }

    pub fn set_value_at_top(&mut self, value: &str, cx: &mut Context<Self>) {
        let normalized = if self.multiline.is_some() {
            value.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            value.replace(['\r', '\n', '\t'], " ")
        };
        self.marked = None;
        self.text = normalized;
        self.anchor = 0;
        self.caret = 0;
        self.scroll_x = px(0.);
        self.line = None;
        self.history = TextHistory::default();
        if let Some(layout) = &mut self.multiline {
            layout.reset_scroll();
        }
        cx.notify();
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn utf16_range(&self, bytes: Range<usize>) -> Range<usize> {
        let start = self.text[..bytes.start].encode_utf16().count();
        start..start + self.text[bytes].encode_utf16().count()
    }

    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        composing: bool,
        ime_selection: Option<Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection());
        let value = if self.multiline.is_some() {
            value.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            value.replace(['\r', '\n', '\t'], " ")
        };
        let start = range.start;
        let next = ime_selection
            .map(|r| byte_range(&value, r))
            .unwrap_or(value.len()..value.len());
        let before = (self.anchor, self.caret);
        if !self.secret {
            if composing || self.history.composing() {
                self.history
                    .track_composition(&self.text, range.clone(), value.len(), before);
            } else {
                self.history.record(
                    start,
                    &self.text[range.clone()],
                    &value,
                    before,
                    (start + next.start, start + next.end),
                );
            }
        }
        self.text.replace_range(range, &value);
        self.marked = (composing && !value.is_empty()).then_some(start..start + value.len());
        self.anchor = start + next.start;
        self.caret = start + next.end;
        if self.marked.is_none() {
            self.history
                .commit_composition(&self.text, (self.anchor, self.caret));
        }
        if let Some(layout) = &mut self.multiline {
            layout.follow_caret = true;
        }
        if self.marked.is_none() || self.multiline.is_some() {
            cx.emit(QueryChanged);
        }
        cx.notify();
    }

    fn index_at(&self, pos: Point<Pixels>) -> usize {
        if let Some(layout) = &self.multiline {
            return self
                .text
                .floor_char_boundary(layout.hit(pos).min(self.text.len()));
        }
        self.line.as_ref().map_or(0, |line| {
            let x = pos.x - self.origin.x;
            let shown = nearest_end_caret(line.closest_index_for_x(x), &line.text, x, |i| {
                point(line.x_for_index(i), px(0.))
            });
            if self.secret {
                return self
                    .text
                    .char_indices()
                    .nth(shown / '•'.len_utf8())
                    .map_or(self.text.len(), |(i, _)| i);
            }
            let byte = shown.min(self.text.len());
            self.text.floor_char_boundary(byte)
        })
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing() {
            return;
        }
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        if crate::shortcuts::has_foreign_platform_modifier(&modifiers) {
            return;
        }
        let range = self.selection();
        if is_word_modifier(&modifiers) {
            let handled = match key.key.as_str() {
                "left" => {
                    self.caret = word_boundary(&self.text, self.caret, self.secret, false);
                    if !modifiers.shift {
                        self.anchor = self.caret;
                    }
                    true
                }
                "right" => {
                    self.caret = word_boundary(&self.text, self.caret, self.secret, true);
                    if !modifiers.shift {
                        self.anchor = self.caret;
                    }
                    true
                }
                "backspace" if !modifiers.shift => {
                    let deleted = if !range.is_empty() {
                        range.clone()
                    } else {
                        word_boundary(&self.text, self.caret, self.secret, false)..self.caret
                    };
                    self.replace(Some(deleted), "", false, None, cx);
                    true
                }
                "delete" if !modifiers.shift => {
                    let deleted = if !range.is_empty() {
                        range.clone()
                    } else {
                        self.caret..word_boundary(&self.text, self.caret, self.secret, true)
                    };
                    self.replace(Some(deleted), "", false, None, cx);
                    true
                }
                _ => false,
            };
            if handled {
                window.prevent_default();
                cx.stop_propagation();
                if let Some(layout) = &mut self.multiline {
                    layout.follow_caret = true;
                }
                cx.notify();
                return;
            }
        }
        if modifiers.alt {
            return;
        }
        let primary = crate::shortcuts::is_primary_modifier(&modifiers);
        let previous = || {
            self.text[..self.caret]
                .char_indices()
                .next_back()
                .map_or(0, |p| p.0)
        };
        let next = || {
            self.caret
                + self.text[self.caret..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8)
        };
        match (primary, key.key.as_str()) {
            (true, "z") | (true, "y") if !modifiers.shift || key.key == "z" => {
                let redo = key.key == "y" || modifiers.shift;
                if let Some((anchor, caret)) = self.history.step(&mut self.text, redo) {
                    self.anchor = anchor;
                    self.caret = caret;
                    cx.emit(QueryChanged);
                }
            }
            (true, "a") if !modifiers.shift => self.select_all(cx),
            (true, "v") if !modifiers.shift => {
                if let Some(value) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace(None, &value, false, None, cx);
                }
            }
            (true, "c" | "x") if !modifiers.shift => {
                if !self.secret && !range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.text[range].to_owned()));
                    if key.key == "x" {
                        self.replace(None, "", false, None, cx);
                    }
                }
            }
            (false, "enter") if self.multiline.is_some() => {
                self.replace(None, "\n", false, None, cx)
            }
            (false, "up" | "down" | "home" | "end") if self.multiline.is_some() => {
                let layout = self.multiline.as_ref().unwrap();
                let mut pos = layout.position(self.caret);
                match key.key.as_str() {
                    "up" => pos.y -= layout.line_height,
                    "down" => pos.y += layout.line_height,
                    "home" => pos.x = layout.origin.x,
                    _ => pos.x = layout.origin.x + layout.width,
                }
                self.caret = self.index_at(pos);
                if !modifiers.shift {
                    self.anchor = self.caret;
                }
            }
            (true, "home" | "end") if self.multiline.is_some() => {
                self.caret = if key.key == "home" {
                    0
                } else {
                    self.text.len()
                };
                if !modifiers.shift {
                    self.anchor = self.caret;
                }
            }
            (true, "left" | "right") if cfg!(target_os = "macos") && !modifiers.control => {
                self.caret = if let Some(layout) = &self.multiline {
                    let mut pos = layout.position(self.caret);
                    pos.x = if key.key == "left" {
                        layout.origin.x
                    } else {
                        layout.origin.x + layout.width
                    };
                    self.index_at(pos)
                } else if key.key == "left" {
                    0
                } else {
                    self.text.len()
                };
                if !modifiers.shift {
                    self.anchor = self.caret;
                }
            }
            (true, "up" | "down")
                if cfg!(target_os = "macos") && !modifiers.control && self.multiline.is_some() =>
            {
                self.caret = if key.key == "up" { 0 } else { self.text.len() };
                if !modifiers.shift {
                    self.anchor = self.caret;
                }
            }
            (true, "backspace")
                if cfg!(target_os = "macos") && !modifiers.control && !modifiers.shift =>
            {
                let deleted = if !range.is_empty() {
                    range
                } else {
                    let start = if let Some(layout) = &self.multiline {
                        let mut pos = layout.position(self.caret);
                        pos.x = layout.origin.x;
                        self.index_at(pos)
                    } else {
                        0
                    };
                    start..self.caret
                };
                self.replace(Some(deleted), "", false, None, cx);
            }
            (false, "left" | "right" | "home" | "end") => {
                self.caret = match key.key.as_str() {
                    "home" => 0,
                    "end" => self.text.len(),
                    "left" if !modifiers.shift && !range.is_empty() => range.start,
                    "right" if !modifiers.shift && !range.is_empty() => range.end,
                    "left" => previous(),
                    _ => next(),
                };
                if !modifiers.shift {
                    self.anchor = self.caret;
                }
            }
            (false, "delete" | "backspace") => {
                let deleted = if !range.is_empty() {
                    range
                } else if key.key == "backspace" {
                    previous()..self.caret
                } else {
                    self.caret..next()
                };
                self.replace(Some(deleted), "", false, None, cx);
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        if let Some(layout) = &mut self.multiline {
            layout.follow_caret = true;
        }
        cx.notify();
    }
}

impl EntityInputHandler for FindInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = byte_range(&self.text, range);
        *actual = Some(self.utf16_range(bytes.clone()));
        Some(self.text[bytes].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.utf16_range(self.selection()),
            reversed: self.caret < self.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|r| self.utf16_range(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_composition(cx);
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bytes = range.map(|r| byte_range(&self.text, r));
        self.replace(bytes, value, false, None, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bytes = range.map(|r| byte_range(&self.text, r));
        self.replace(bytes, value, true, selection, cx);
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let bytes = byte_range(&self.text, range);
        if let Some(layout) = &self.multiline {
            let a = layout.position(bytes.start);
            let b = layout.position(bytes.end);
            let end = if a.y == b.y {
                b.x + px(1.)
            } else {
                bounds.right()
            };
            return Some(Bounds::from_corners(
                a,
                point(end, a.y + layout.line_height),
            ));
        }
        let line = self.line.as_ref()?;
        Some(Bounds::from_corners(
            point(
                self.origin.x + line.x_for_index(self.shaped_index(bytes.start)),
                bounds.top(),
            ),
            point(
                self.origin.x + line.x_for_index(self.shaped_index(bytes.end)) + px(1.),
                bounds.bottom(),
            ),
        ))
    }
    fn character_index_for_point(
        &mut self,
        pos: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let i = self.index_at(pos);
        Some(self.text[..i].encode_utf16().count())
    }
}

impl Render for FindInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = cx.entity();
        div()
            .id(if self.multiline.is_some() {
                "note-input"
            } else {
                "query-input"
            })
            .w_full()
            .min_w_0()
            .when(self.multiline.is_some(), |d| d.h_full())
            .when(self.multiline.is_none(), |d| d.h(px(26.)))
            .overflow_hidden()
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .when(self.multiline.is_some(), |d| {
                d.on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                    if crate::shortcuts::is_primary_modifier(&e.modifiers) {
                        return;
                    }
                    if let Some(layout) = &mut s.multiline {
                        let scrolled = layout.pan(e.delta);
                        if !scrolled && (layout.scale_line_height || layout.in_scroll_panel) {
                            return;
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    w.focus(&s.focus);
                    s.dragging = true;
                    s.caret = s.index_at(e.position);
                    if !e.modifiers.shift {
                        s.anchor = s.caret;
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.dragging {
                    s.caret = s.index_at(e.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| s.dragging = false),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| {
                        let focus = input.read(cx).focus.clone();
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, input.clone()),
                            cx,
                        );
                        input.update(cx, |s, cx| {
                            if s.multiline.is_some() {
                                s.paint_multiline(bounds, window, cx);
                                return;
                            }
                            let style = window.text_style();
                            let empty = s.text.is_empty();
                            let label: SharedString = if empty {
                                crate::i18n::tr(s.hint).into()
                            } else if s.secret {
                                "•".repeat(s.text.chars().count()).into()
                            } else {
                                s.text.clone().into()
                            };
                            let run = TextRun {
                                len: label.len(),
                                font: style.font(),
                                color: if empty {
                                    style.color.opacity(PLACEHOLDER_OPACITY)
                                } else {
                                    style.color
                                },
                                background_color: None,
                                underline: None,
                                strikethrough: None,
                            };
                            let font_size = style.font_size.to_pixels(window.rem_size());
                            let line =
                                window
                                    .text_system()
                                    .shape_line(label, font_size, &[run], None);
                            let caret_x = line.x_for_index(s.shaped_index(s.caret));
                            let width = (bounds.size.width - px(3.)).max(px(1.));
                            s.scroll_x = input_scroll_x(s.scroll_x, caret_x, line.width, width);
                            let origin = point(bounds.left() - s.scroll_x, bounds.top());
                            let x_at = |i| origin.x + line.x_for_index(s.shaped_index(i));
                            let draw_range = |r: Range<usize>, top, bottom| {
                                Bounds::from_corners(
                                    point(x_at(r.start), top),
                                    point(x_at(r.end), bottom),
                                )
                            };
                            if focus.is_focused(window) {
                                let selection = s.selection();
                                if !selection.is_empty() {
                                    window.paint_quad(fill(
                                        draw_range(
                                            selection,
                                            bounds.top() + px(2.),
                                            bounds.bottom() - px(2.),
                                        ),
                                        style.color.opacity(0.19),
                                    ));
                                }
                            }
                            let _ = line.paint(origin, bounds.size.height, window, cx);
                            if let Some(marked) = &s.marked {
                                window.paint_quad(fill(
                                    draw_range(
                                        marked.clone(),
                                        bounds.bottom() - px(3.),
                                        bounds.bottom() - px(2.),
                                    ),
                                    style.color,
                                ));
                            }
                            if focus.is_focused(window) && s.selection().is_empty() {
                                window.paint_quad(fill(
                                    Bounds::new(
                                        point(x_at(s.caret), bounds.top() + px(4.)),
                                        size(px(1.), (bounds.size.height - px(8.)).max(px(1.))),
                                    ),
                                    style.color,
                                ));
                            }
                            s.origin = origin;
                            s.line = Some(line);
                        });
                    },
                )
                .size_full(),
            )
    }
}

// GPUI 0.2 returns the end for clicks past the last glyph's origin. Give the
// final grapheme the same midpoint rule as its neighbours, in displayed bytes
// (the secret field maps its bullets back to the original string afterwards).
fn nearest_end_caret(
    hit: usize,
    text: &str,
    x: Pixels,
    position: impl Fn(usize) -> Point<Pixels>,
) -> usize {
    use unicode_segmentation::UnicodeSegmentation;

    if hit != text.len() || text.is_empty() {
        return hit;
    }
    let end = position(hit);
    if x >= end.x {
        return hit;
    }
    let Some((last, _)) = text.grapheme_indices(true).next_back() else {
        return hit;
    };
    let before = position(last);
    // A soft wrap can report the preceding row's end for the next row's start.
    let left = if before.y == end.y { before.x } else { px(0.) };
    if x >= left && x - left <= end.x - x {
        last
    } else {
        hit
    }
}

// Keep the caret in view, but don't scroll past the end of the new line
// when a selection is replaced with shorter text or the field gets wider.
fn input_scroll_x(previous: Pixels, caret: Pixels, line: Pixels, width: Pixels) -> Pixels {
    previous
        .min(caret)
        .max(caret - width)
        .clamp(px(0.), (line - width).max(px(0.)))
}

fn is_word_modifier(modifiers: &Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.alt && !modifiers.control && !modifiers.platform
    } else {
        modifiers.control && !modifiers.alt && !modifiers.platform
    }
}

fn word_boundary(text: &str, caret: usize, secret: bool, forward: bool) -> usize {
    if secret {
        if forward { text.len() } else { 0 }
    } else if forward {
        next_word_boundary(text, caret)
    } else {
        prev_word_boundary(text, caret)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CharKind {
    Space,
    Word,
    Punct,
}

fn char_kind(c: char) -> CharKind {
    if c.is_whitespace() {
        CharKind::Space
    } else if c.is_alphanumeric() || c == '_' {
        CharKind::Word
    } else {
        CharKind::Punct
    }
}

fn prev_word_boundary(text: &str, caret: usize) -> usize {
    let before = &text[..caret.min(text.len())];
    let mut iter = before.char_indices().rev().peekable();
    while let Some(&(_, c)) = iter.peek() {
        if char_kind(c) == CharKind::Space {
            iter.next();
        } else {
            break;
        }
    }
    let Some((mut start, first)) = iter.next() else {
        return 0;
    };
    let target = char_kind(first);
    for (idx, c) in iter {
        if char_kind(c) != target {
            break;
        }
        start = idx;
    }
    start
}

fn next_word_boundary(text: &str, caret: usize) -> usize {
    let base = caret.min(text.len());
    let after = &text[base..];
    let mut iter = after.char_indices().peekable();
    while let Some(&(_, c)) = iter.peek() {
        if char_kind(c) == CharKind::Space {
            iter.next();
        } else {
            break;
        }
    }
    let Some((_, first)) = iter.next() else {
        return text.len();
    };
    let target = char_kind(first);
    for (idx, c) in iter {
        if char_kind(c) != target {
            return base + idx;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::{
        byte_range, is_word_modifier, next_word_boundary, prev_word_boundary, word_boundary,
    };
    use gpui::{Modifiers, point, px};

    #[test]
    fn final_glyph_hit_uses_the_nearest_edge_in_displayed_text() {
        for (label, last) in [
            ("CAN", 2),
            ("灯", 0),
            ("••", 3),
            ("Ae\u{301}", 1),
            ("纸👩‍🔬", 3),
        ] {
            let hit = |x| {
                super::nearest_end_caret(label.len(), label, px(x), |i| {
                    assert!(i == last || i == label.len());
                    point(px(if i == last { 12. } else { 30. }), px(0.))
                })
            };
            assert_eq!(hit(13.), last, "{label}");
            assert_eq!(hit(21.), last, "{label}");
            assert_eq!(hit(22.), label.len(), "{label}");
            assert_eq!(hit(40.), label.len(), "{label}");
        }
        assert_eq!(
            super::nearest_end_caret(0, "", px(0.), |_| unreachable!()),
            0
        );
        assert_eq!(
            super::nearest_end_caret(1, "abc", px(4.), |_| unreachable!()),
            1
        );
    }

    #[test]
    fn lone_final_glyph_after_a_soft_wrap_starts_at_zero() {
        let hit = |x| {
            super::nearest_end_caret(4, "a纸", px(x), |i| match i {
                1 => point(px(85.), px(0.)),
                4 => point(px(20.), px(24.)),
                _ => unreachable!(),
            })
        };
        assert_eq!(hit(4.), 1);
        assert_eq!(hit(16.), 4);
    }

    #[test]
    fn shorter_text_and_wider_inputs_reveal_the_hidden_prefix() {
        use super::input_scroll_x;
        let scrolled = input_scroll_x(px(0.), px(310.), px(310.), px(100.));
        assert_eq!(scrolled, px(210.));
        assert_eq!(input_scroll_x(scrolled, px(14.), px(14.), px(100.)), px(0.));
        assert_eq!(
            input_scroll_x(scrolled, px(90.), px(130.), px(100.)),
            px(30.)
        );
        assert_eq!(
            input_scroll_x(scrolled, px(310.), px(310.), px(400.)),
            px(0.)
        );
        assert_eq!(
            input_scroll_x(scrolled, px(240.), px(310.), px(100.)),
            scrolled
        );
        assert_eq!(input_scroll_x(scrolled, px(0.), px(310.), px(100.)), px(0.));
    }

    #[test]
    fn windows_composition_offsets_are_relative_to_the_replacement() {
        assert_eq!(byte_range("河🌊川", 1..3), 3..7);
        assert_eq!(byte_range("河🌊川", 1..2), 3..3);
        assert_eq!(byte_range("河🌊川", 4..20), 10..10);
        assert_eq!(byte_range("河🌊川", 2..3), 3..7);
        assert_eq!(byte_range("河🌊川", 2..2), 3..3);
    }

    #[test]
    fn word_boundaries_handle_ascii_punctuation_and_cjk() {
        let s = "hello, 世界 foo_bar  ";
        assert_eq!(prev_word_boundary(s, s.len()), "hello, 世界 ".len());
        assert_eq!(prev_word_boundary(s, "hello, 世界 ".len()), "hello, ".len());
        assert_eq!(prev_word_boundary(s, "hello, ".len()), "hello".len());
        assert_eq!(prev_word_boundary(s, "hello".len()), 0);
        assert_eq!(prev_word_boundary(s, 0), 0);

        assert_eq!(next_word_boundary(s, 0), "hello".len());
        assert_eq!(next_word_boundary(s, "hello".len()), "hello,".len());
        assert_eq!(next_word_boundary(s, "hello,".len()), "hello, 世界".len());
        assert_eq!(
            next_word_boundary(s, "hello, 世界".len()),
            "hello, 世界 foo_bar".len()
        );
        assert_eq!(next_word_boundary(s, "hello, 世界 foo_bar".len()), s.len());
        assert_eq!(word_boundary(s, 3, true, false), 0);
        assert_eq!(word_boundary(s, 3, true, true), s.len());
        let expected_word_mod = if cfg!(target_os = "macos") {
            Modifiers {
                alt: true,
                ..Default::default()
            }
        } else {
            Modifiers {
                control: true,
                ..Default::default()
            }
        };
        assert!(is_word_modifier(&expected_word_mod));
        assert!(!is_word_modifier(&Modifiers {
            control: true,
            alt: true,
            ..Default::default()
        }));
    }
}
