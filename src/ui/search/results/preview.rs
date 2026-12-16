use super::{Colors, SearchHit, match_style};
use gpui::{prelude::*, *};
use std::ops::Range;

/// Fit one display line. Positions include the semibold match and font fallback.
/// Keep byte ranges in the original excerpt until both edges have been chosen.
fn clip(
    text: &str,
    hit: Range<usize>,
    width: Pixels,
    dots: Pixels,
    x: impl Fn(usize) -> Pixels,
) -> (String, Range<usize>) {
    let total = x(text.len());
    if total <= width {
        return (text.to_owned(), hit);
    }
    let before = |i| if i == 0 { px(0.) } else { dots };
    let after = |i| if i == text.len() { px(0.) } else { dots };
    let fits = |a, b| before(a) + (x(b) - x(a)) + after(b) <= width;
    // Keeping a very short prefix/suffix can cost less than replacing it.
    let mut start = if x(hit.start) <= dots { 0 } else { hit.start };
    let mut end = if total - x(hit.end) <= dots {
        text.len()
    } else {
        hit.end
    };
    if !fits(start, end) {
        // The match itself is too long. Preserve its beginning and leave the
        // trailing ellipsis outside the highlight.
        end = hit.start;
    } else {
        // Reserve most of the row for the match and the following text.
        for (i, _) in text[..start].char_indices().rev() {
            if before(i) + (x(hit.start) - x(i)) > width * 0.4 || !fits(i, end) {
                break;
            }
            start = i;
        }
    }
    let suffix_start = end;
    for (i, ch) in text[suffix_start..].char_indices() {
        let next = suffix_start + i + ch.len_utf8();
        if !fits(start, next) {
            break;
        }
        end = next;
    }
    if end == text.len() {
        for (i, _) in text[..start].char_indices().rev() {
            if !fits(i, end) {
                break;
            }
            start = i;
        }
    }
    if end <= hit.start {
        return ("…".into(), 0..0);
    }
    let left = if start > 0 { "…" } else { "" };
    let right = if end < text.len() { "…" } else { "" };
    let prefix = text[start..hit.start].trim_start();
    let rest = text[hit.start..end].trim_end();
    let offset = left.len() + prefix.len();
    let highlighted = offset..offset + hit.len().min(rest.len());
    (format!("{left}{prefix}{rest}{right}"), highlighted)
}

/// Shape and paint in the actual content bounds after GPUI lays out the row.
/// The underlying PDF text and tooltip remain unchanged and non-editable.
pub(in crate::ui) fn line(hit: &SearchHit, colors: Colors) -> impl IntoElement + use<> {
    let text: SharedString = hit.excerpt.clone().into();
    let range = hit.highlight.clone();
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            if text.is_empty() || bounds.size.width <= px(0.) {
                return;
            }
            let normal = window.text_style();
            let marked = normal.clone().highlight(match_style(colors));
            let size = normal.font_size.to_pixels(window.rem_size());
            let shape = |text: SharedString, hit: Range<usize>| {
                let mut runs = Vec::with_capacity(3);
                for (style, len) in [
                    (&normal, hit.start),
                    (&marked, hit.len()),
                    (&normal, text.len() - hit.end),
                ] {
                    if len != 0 {
                        runs.push(style.to_run(len));
                    }
                }
                window.text_system().shape_line(text, size, &runs, None)
            };
            let full = shape(text, range.clone());
            let width = bounds.size.width.floor();
            let line = if full.width <= width {
                full
            } else {
                let dots = shape("…".into(), 0..0).width;
                let fit = |available| {
                    let (label, highlight) =
                        clip(&full.text, range.clone(), available, dots, |i| {
                            full.x_for_index(i)
                        });
                    shape(label.into(), highlight)
                };
                let clipped = fit(width);
                if clipped.width > width {
                    // Kerning can change next to a newly inserted ellipsis.
                    fit(width - (clipped.width - width).ceil())
                } else {
                    clipped
                }
            };
            let _ = line.paint_background(bounds.origin, bounds.size.height, window, cx);
            let _ = line.paint(bounds.origin, bounds.size.height, window, cx);
        },
    )
    .w_full()
    .h(rems(1.18))
}

#[cfg(test)]
mod tests {
    use super::{Range, clip, px};

    fn width(text: &str) -> f32 {
        text.chars()
            .map(|ch| match ch {
                'i' | ' ' => 0.5,
                'W' | '…' => 1.5,
                c if c.is_ascii() => 1.,
                _ => 2.,
            })
            .sum()
    }

    fn preview(text: &str, needle: &str, available: f32) -> (String, Range<usize>) {
        let start = if needle.is_empty() {
            0
        } else {
            text.rfind(needle).unwrap()
        };
        let hit = start..start + needle.len();
        let (line, highlight) = clip(text, hit, px(available), px(width("…")), |i| {
            px(width(&text[..i]))
        });
        assert!(width(&line) <= available, "{line:?} exceeds {available}");
        assert!(needle.starts_with(&line[highlight.clone()]));
        (line, highlight)
    }

    #[test]
    fn keeps_complete_fitting_rows_and_marks_real_truncation() {
        let source = "River sediment and basin morphology";
        let (line, range) = preview(source, "River", width(source));
        assert_eq!(line, source);
        assert_eq!(&line[range], "River");
        let (line, range) = preview(source, "River", 19.);
        assert!(line.ends_with('…'));
        assert_eq!(&line[range], "River");
        let (line, range) = preview(source, "morphology", 17.);
        assert!(line.starts_with('…'));
        assert!(line.ends_with("morphology"));
        assert_eq!(&line[range], "morphology");
    }

    #[test]
    fn both_edges_preserve_the_measured_match_at_multibyte_boundaries() {
        let text = "WWWW 河流量分布 River流域🌊雨量年表 与历史断面图对照";
        let needle = "River流域🌊";
        let (line, range) = preview(text, needle, 18.);
        assert!(line.starts_with('…') && line.ends_with('…'));
        assert_eq!(&line[range], needle);
        for available in 5..85 {
            let (line, range) = preview(text, needle, available as f32);
            assert!(!range.is_empty());
            if available as f32 >= width(needle) + 2. * width("…") {
                assert_eq!(&line[range], needle);
            }
        }
    }

    #[test]
    fn handles_hidden_matches_and_a_match_longer_than_the_row() {
        let (line, range) = preview("context from a cropped match", "", 11.);
        assert!(range.is_empty() && line.ends_with('…'));
        let needle = "河流🌊泥沙沉积";
        let (line, range) = preview(needle, needle, 8.);
        assert_eq!(line, "河流🌊…");
        assert_eq!(&line[range], "河流🌊");
    }
}
