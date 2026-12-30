use super::tabs;
use gpui::{prelude::*, *};
use std::path::{Path, is_separator};
use unicode_segmentation::UnicodeSegmentation;

// Fit the label after layout, when the width left by page counts and actions
// is known. GPUI 0.2.2's line_clamp + text_ellipsis can reuse an already
// shortened run during a second measurement and split a UTF-8 character.
fn fitted_line(
    size: f32,
    fit: impl FnOnce(f32, &mut dyn FnMut(&str) -> f32) -> SharedString + 'static,
) -> Div {
    div()
        .w_full()
        .overflow_hidden()
        .text_size(rems(size / 16.))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), w, cx| {
                    if bounds.size.width <= px(0.) {
                        return;
                    }
                    let style = w.text_style();
                    let size = style.font_size.to_pixels(w.rem_size());
                    let font = style.font();
                    let text = fit(f32::from(bounds.size.width.floor()), &mut |s| {
                        tabs::text_width(w, &font, size, s)
                    });
                    let run = style.to_run(text.len());
                    let line = w.text_system().shape_line(text, size, &[run], None);
                    let _ = line.paint(bounds.origin, bounds.size.height, w, cx);
                },
            )
            .w_full()
            .h(rems(1.3 * size / 16.)),
        )
}

// Prose previews need a visible end marker. A hard clip in the middle of
// a number can change the meaning of a note next to the page column.
fn excerpt_label(text: &str, width: f32, mut measure: impl FnMut(&str) -> f32) -> SharedString {
    if measure(text) <= width {
        return text.to_owned().into();
    }
    if measure("…") > width {
        return SharedString::default();
    }
    let starts: Vec<_> = text.grapheme_indices(true).map(|(i, _)| i).collect();
    let mut result = String::from("…");
    let (mut low, mut high) = (0, starts.len());
    while low + 1 < high {
        let mid = (low + high) / 2;
        let candidate = format!("{}…", text[..starts[mid]].trim_end());
        if measure(&candidate) <= width {
            low = mid;
            result = candidate;
        } else {
            high = mid;
        }
    }
    result.into()
}

pub(super) fn excerpt(text: String, size: f32) -> Div {
    fitted_line(size, move |width, measure| {
        excerpt_label(&text, width, measure)
    })
}

fn directory_label(
    directory: &str,
    width: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> SharedString {
    if measure(directory) <= width {
        return directory.to_owned().into();
    }
    // Keep whole folder names, starting at the leaf. When even the leaf
    // won't fit, use the tab strip's grapheme-aware middle ellipsis.
    let mut best = None;
    for (start, _) in directory.rmatch_indices(is_separator) {
        if start == 0 {
            break;
        }
        let candidate = format!("…{}", &directory[start..]);
        if measure(&candidate) > width {
            return best.unwrap_or_else(|| tabs::tab_label(&candidate, width, measure));
        }
        best = Some(candidate.into());
    }
    best.unwrap_or_else(|| tabs::tab_label(directory, width, measure))
}

pub(super) fn directory_line(path: &Path, muted: Hsla) -> Option<Div> {
    let directory = path.parent()?.display().to_string();
    if directory.is_empty() {
        return None;
    }
    Some(path_line(directory).text_color(muted))
}

pub(super) fn path_line(path: String) -> Div {
    let path = path.replace(['\r', '\n', '\t'], " ");
    fitted_line(11., move |width, measure| {
        directory_label(&path, width, measure)
    })
}

pub(super) fn title(mut text: String, size: f32) -> Div {
    if text.contains(['\r', '\n', '\t']) {
        text = text.replace(['\r', '\n', '\t'], " ");
    }
    fitted_line(size, move |width, measure| {
        tabs::tab_label(&text, width, measure)
    })
}

pub(crate) fn file_details(path: &Path, muted: Hsla) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(title(tabs::file_label(path), 13.).font_weight(FontWeight::SEMIBOLD))
        .children(directory_line(path, muted))
}

#[cfg(test)]
mod tests {
    use super::{directory_label, excerpt_label};
    use unicode_segmentation::UnicodeSegmentation;

    #[test]
    fn excerpts_mark_clipped_text_and_keep_graphemes_whole() {
        let fit = |s: &str, width| excerpt_label(s, width, |t| t.graphemes(true).count() as f32);
        assert_eq!(
            fit("14 pages in 20 minutes", 14.).as_ref(),
            "14 pages in 2…"
        );
        assert_eq!(fit("14 pages", 8.).as_ref(), "14 pages");
        assert_eq!(fit("14 pages", 4.).as_ref(), "14…");
        assert_eq!(fit("名e\u{301}👩‍💻备注", 4.).as_ref(), "名e\u{301}👩‍💻…");
        assert_eq!(fit("文", 0.).as_ref(), "");
    }

    #[test]
    fn directory_labels_preserve_roots_and_prefer_complete_folders() {
        let fit = |path: &str, width| directory_label(path, width, |s| s.chars().count() as f32);
        assert_eq!(fit("/", 4.).as_ref(), "/");
        assert_eq!(fit("/资料/项目一", 7.).as_ref(), "/资料/项目一");
        assert_eq!(fit("/资料/项目一", 6.).as_ref(), "…/项目一");
        assert_eq!(fit("/资料/项目一/补充", 8.).as_ref(), "…/项目一/补充");
        assert_eq!(
            fit("/docs/output/校对 v2.pdf", 12.).as_ref(),
            "…/校对 v2.pdf"
        );
        #[cfg(windows)]
        assert_eq!(
            fit(r"D:\Library\Reference\appendices", 13.).as_ref(),
            r"…\appendices"
        );
        let measure = |s: &str| s.graphemes(true).count() as f32;
        for width in 1..20 {
            let label = directory_label("folder/2026 年度回顾-e\u{301}", width as f32, measure);
            assert!(measure(&label) <= width as f32);
            assert!(!label.ends_with('e'));
        }
    }
}
