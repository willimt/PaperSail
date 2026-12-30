use super::*;
use crate::i18n::tr;

#[derive(Default)]
pub(super) struct Multiline {
    lines: Vec<WrappedLine>,
    pub(super) line_height: Pixels,
    pub(super) scale_line_height: bool,
    pub(super) in_scroll_panel: bool,
    height: Pixels,
    pub(super) initial_click: Option<Point<Pixels>>,
    pub(super) origin: Point<Pixels>,
    pub(super) width: Pixels,
    scroll: Pixels,
    max_scroll: Pixels,
    pub(super) follow_caret: bool,
}

impl Multiline {
    pub(super) fn position(&self, byte: usize) -> Point<Pixels> {
        let mut origin = self.origin;
        let mut start = 0;
        for line in &self.lines {
            if byte <= start + line.len() {
                return origin
                    + line
                        .position_for_index(byte - start, self.line_height)
                        .unwrap_or_default();
            }
            start += line.len() + 1;
            origin.y += line.size(self.line_height).height;
        }
        origin
    }

    pub(super) fn hit(&self, pos: Point<Pixels>) -> usize {
        let mut origin = self.origin;
        if pos.y < origin.y {
            return 0;
        }
        let mut start: usize = 0;
        for line in &self.lines {
            let h = line.size(self.line_height).height;
            if pos.y < origin.y + h {
                let local = pos - origin;
                let byte = match line.closest_index_for_position(local, self.line_height) {
                    Ok(hit) => nearest_end_caret(hit, &line.text, local.x, |i| {
                        line.position_for_index(i, self.line_height)
                            .unwrap_or_default()
                    }),
                    Err(edge) => edge,
                };
                return start + byte;
            }
            start += line.len() + 1;
            origin.y += h;
        }
        start.saturating_sub(1)
    }

    pub(super) fn reset_scroll(&mut self) {
        self.scroll = px(0.);
        self.follow_caret = false;
    }

    fn update_scroll_range(&mut self, height: Pixels, content: Pixels) {
        let limit = (content - height).max(px(0.));
        // Toggling Find changes the height of an open translation. Keep
        // its last line visible only when the reader was already at the end.
        if self.in_scroll_panel
            && height != self.height
            && self.scroll > px(0.)
            && self.scroll == self.max_scroll
            && !self.follow_caret
        {
            self.scroll = limit;
        }
        self.height = height;
        self.max_scroll = limit;
    }

    pub(super) fn pan(&mut self, delta: ScrollDelta) -> bool {
        let mut distance = delta.pixel_delta(self.line_height).y;
        if self.in_scroll_panel && !delta.precise() && self.line_height > px(0.) {
            // A wheel notch can be three lines even when only two fit.
            // Keep touchpad pixel deltas and fractional lines intact.
            let page = self.line_height * (self.height / self.line_height).floor().max(1.);
            distance = distance.clamp(-page, page);
        }
        let next = (self.scroll - distance).clamp(px(0.), self.max_scroll);
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        self.follow_caret = false;
        true
    }
}

impl FindInput {
    pub(super) fn paint_multiline(
        &mut self,
        bounds: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let style = w.text_style();
        let empty = self.text.is_empty();
        let label: SharedString = if empty {
            tr(self.hint).into()
        } else {
            self.text.clone().into()
        };
        let focused = self.focus.is_focused(w);
        let selection = self.selection();
        let mut stops = vec![0, label.len(), selection.start, selection.end];
        if let Some(marked) = &self.marked {
            stops.extend([marked.start, marked.end]);
        }
        stops.sort_unstable();
        stops.dedup();
        let runs: Vec<_> = stops
            .windows(2)
            .map(|span| {
                let mut run = style.to_run(span[1] - span[0]);
                if empty {
                    run.color = style.color.opacity(super::PLACEHOLDER_OPACITY);
                }
                if focused && selection.contains(&span[0]) {
                    run.background_color = Some(style.color.opacity(0.19));
                }
                if self.marked.as_ref().is_some_and(|r| r.contains(&span[0])) {
                    run.underline = Some(UnderlineStyle {
                        thickness: px(1.),
                        ..Default::default()
                    });
                }
                run
            })
            .collect();
        let layout = self.multiline.as_mut().unwrap();
        layout.width = (bounds.size.width
            - if layout.scale_line_height {
                px(0.)
            } else {
                px(2.)
            })
        .max(px(1.));
        let font_size = style.font_size.to_pixels(w.rem_size());
        layout.line_height = if layout.scale_line_height {
            font_size * 1.4
        } else {
            // The note editor inherits the reader font, which can exceed 21 px.
            px(21.).max(font_size * 1.35)
        };
        let Ok(lines) =
            w.text_system()
                .shape_text(label, font_size, &runs, Some(layout.width), None)
        else {
            return;
        };
        layout.lines = lines.into_vec();
        let content_h: Pixels = layout.lines.iter().fold(px(0.), |height, line| {
            height + line.size(layout.line_height).height
        });
        layout.update_scroll_range(bounds.size.height, content_h);
        layout.origin = bounds.origin;
        if let Some(click) = layout.initial_click.take() {
            self.caret = self
                .text
                .floor_char_boundary(layout.hit(click).min(self.text.len()));
            self.anchor = self.caret;
        }
        let caret = layout.position(self.caret);
        if layout.follow_caret {
            let y = caret.y - bounds.top();
            layout.scroll = layout
                .scroll
                .min(y)
                .max(y + layout.line_height - layout.height);
            layout.follow_caret = false;
        }
        layout.scroll = layout.scroll.clamp(px(0.), layout.max_scroll);
        layout.origin.y -= layout.scroll;
        let mut origin = layout.origin;
        for line in &layout.lines {
            let h = line.size(layout.line_height).height;
            if origin.y >= bounds.bottom() {
                break;
            }
            if origin.y + h > bounds.top() {
                let _ =
                    line.paint_background(origin, layout.line_height, TextAlign::Left, None, w, cx);
                let _ = line.paint(origin, layout.line_height, TextAlign::Left, None, w, cx);
            }
            origin.y += h;
        }
        if focused && selection.is_empty() {
            let origin = point(caret.x, caret.y - layout.scroll + px(3.));
            w.paint_quad(fill(
                Bounds::new(
                    origin,
                    size(px(1.), (layout.line_height - px(6.)).max(px(1.))),
                ),
                style.color,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Multiline;
    use gpui::{ScrollDelta, point, px};

    #[test]
    fn resizing_the_panel_keeps_the_last_line_or_the_current_reading_position() {
        let mut editor = Multiline {
            in_scroll_panel: true,
            ..Default::default()
        };
        editor.update_scroll_range(px(65.), px(620.));
        assert_eq!(editor.scroll, px(0.));
        editor.scroll = editor.max_scroll;
        editor.update_scroll_range(px(107.), px(620.));
        assert_eq!(editor.scroll, px(513.));
        editor.update_scroll_range(px(65.), px(620.));
        assert_eq!(editor.scroll, px(555.));
        editor.scroll = px(93.);
        editor.update_scroll_range(px(107.), px(620.));
        assert_eq!(editor.scroll, px(93.));
        editor.reset_scroll();
        editor.update_scroll_range(px(65.), px(930.));
        assert_eq!(editor.scroll, px(0.));
    }

    #[test]
    fn a_short_embedded_editor_never_skips_a_line_on_a_wheel_notch() {
        let mut editor = Multiline {
            line_height: px(31.),
            height: px(65.),
            max_scroll: px(200.),
            in_scroll_panel: true,
            ..Default::default()
        };
        let wheel = |n| ScrollDelta::Lines(point(0., n));
        assert!(!editor.pan(wheel(3.)));
        assert!(editor.pan(wheel(-3.)));
        assert_eq!(editor.scroll, px(62.));
        assert!(editor.pan(wheel(0.5)));
        assert_eq!(editor.scroll, px(46.5));
        assert!(editor.pan(ScrollDelta::Pixels(point(px(0.), px(-85.)))));
        assert_eq!(editor.scroll, px(131.5));
        editor.in_scroll_panel = false;
        assert!(editor.pan(wheel(3.)));
        assert_eq!(editor.scroll, px(38.5));
    }
}
