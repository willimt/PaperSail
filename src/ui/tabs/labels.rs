//! Keep ordinary tabs short. When a filename repeats, use just enough of
//! each parent directory to distinguish the copies without exposing full paths.
use super::{file_label, tab_label};
use gpui::SharedString;
use std::collections::HashMap;
use std::path::{Component, MAIN_SEPARATOR_STR, Path};
use unicode_segmentation::UnicodeSegmentation;

#[derive(PartialEq)]
pub(super) struct StripName {
    pub(super) text: SharedString,
    hint_at: Option<usize>,
}

impl StripName {
    pub(super) fn fit(&self, width: f32, mut measure: impl FnMut(&str) -> f32) -> SharedString {
        let Some(at) = self.hint_at else {
            return tab_label(&self.text, width, measure);
        };
        if measure(&self.text) <= width {
            return self.text.clone();
        }
        // The folder is the useful part when two files have the same title.
        // Keep it intact if there is room for at least one title grapheme.
        let (title, hint) = self.text.split_at(at);
        let mut best = None;
        for (end, _) in title.grapheme_indices(true).skip(1) {
            let candidate = format!("{}…{hint}", &title[..end]);
            if measure(&candidate) > width {
                break;
            }
            best = Some(candidate.into());
        }
        best.unwrap_or_else(|| tab_label(&self.text, width, measure))
    }
}

pub(super) fn strip_names<'a>(paths: impl Iterator<Item = &'a Path>) -> Vec<StripName> {
    let mut names = Vec::with_capacity(paths.size_hint().0);
    let mut by_name = HashMap::<String, Vec<_>>::new();
    for path in paths {
        let name = file_label(path);
        by_name
            .entry(name.to_lowercase())
            .or_default()
            .push((names.len(), path));
        names.push(StripName {
            text: name.into(),
            hint_at: None,
        });
    }
    for group in by_name.values().filter(|group| group.len() > 1) {
        let mut folders: Vec<_> = group
            .iter()
            .map(|&(index, path)| {
                let parts: Vec<_> = path
                    .components()
                    .rev()
                    .skip(1)
                    .filter(|part| !matches!(part, Component::RootDir))
                    .map(|part| file_label(Path::new(part.as_os_str())))
                    .collect();
                (parts, index)
            })
            .collect();
        folders.sort_unstable();
        // In a list sorted leaf-first, only the neighbors can share the
        // longest suffix. Skip folders common to the entire set, e.g. "out"
        // in "Spring/out/report.pdf" and "Autumn/out/report.pdf".
        let common = |a: usize, b: usize| {
            folders[a]
                .0
                .iter()
                .zip(&folders[b].0)
                .take_while(|(l, r)| l == r)
                .count()
        };
        let last = folders.len() - 1;
        // Two names can differ only in case on a case-sensitive volume.
        if folders[0].0 == folders[last].0 {
            continue;
        }
        let skip = common(0, last);
        for (i, (parts, index)) in folders.iter().enumerate() {
            let left = if i == 0 { 0 } else { common(i, i - 1) };
            let right = if i == last { 0 } else { common(i, i + 1) };
            let end = (1 + left.max(right)).min(parts.len());
            let hint = if skip == end {
                MAIN_SEPARATOR_STR.to_owned()
            } else {
                parts[skip..end]
                    .iter()
                    .rev()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(MAIN_SEPARATOR_STR)
            };
            let label = &mut names[*index];
            let title = label
                .text
                .rsplit_once('.')
                .filter(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case("pdf"))
                .map_or(label.text.as_ref(), |(stem, _)| stem);
            label.hint_at = Some(title.len());
            label.text = format!("{title} · {hint}").into();
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(files: &[&str]) -> Vec<String> {
        strip_names(files.iter().map(Path::new))
            .into_iter()
            .map(|label| label.text.to_string())
            .collect()
    }

    #[test]
    fn only_duplicates_get_hints_and_closing_a_copy_restores_the_original_title() {
        let paths = ["work/初稿/预算.pdf", "work/brief.pdf", "work/定稿/预算.PDF"];
        assert_eq!(labels(&paths), ["预算 · 初稿", "brief.pdf", "预算 · 定稿"]);
        assert_eq!(labels(&paths[..2]), ["预算.pdf", "brief.pdf"]);
        assert_eq!(
            labels(&[paths[2], paths[0]]),
            ["预算 · 定稿", "预算 · 初稿"]
        );
    }

    #[test]
    fn skip_shared_directories_and_use_more_than_one_level_only_when_needed() {
        let paths = [
            "2024/May/out/log.pdf",
            "2025/May/out/log.pdf",
            "2025/June/out/log.pdf",
        ];
        assert_eq!(
            labels(&paths),
            [
                format!("log · 2024{MAIN_SEPARATOR_STR}May"),
                format!("log · 2025{MAIN_SEPARATOR_STR}May"),
                "log · June".to_owned(),
            ]
        );
        assert_eq!(labels(&paths[..2]), ["log · 2024", "log · 2025"]);
    }

    #[test]
    fn files_near_root_and_non_printing_characters_have_single_line_labels() {
        let names = labels(&["note.pdf", "folder/note.pdf", "a\nb/note.pdf"]);
        assert_eq!(names[0], format!("note · {MAIN_SEPARATOR_STR}"));
        assert_eq!(names[1], "note · folder");
        assert_eq!(names[2], "note · a b");
        assert_eq!(
            labels(&["a/report.pdf", "a/Report.pdf"]),
            ["report.pdf", "Report.pdf"]
        );
    }

    #[test]
    fn a_partial_title_keeps_the_whole_hint_and_never_splits_a_grapheme() {
        let paths = [
            "Design/👩‍🔬e\u{301}实验记录.pdf",
            "Studio/👩‍🔬e\u{301}实验记录.pdf",
        ];
        let measure = |s: &str| s.graphemes(true).count() as f32;
        let names = strip_names(paths.iter().map(Path::new));
        assert_eq!(names[0].fit(12., measure).as_ref(), "👩‍🔬e\u{301}… · Design");
        assert_eq!(names[1].fit(12., measure).as_ref(), "👩‍🔬e\u{301}… · Studio");
        for max in 1..30 {
            assert!(measure(&names[0].fit(max as f32, measure)) <= max as f32);
        }
    }
}
