use super::{Colors, SettingsCategory};
use crate::i18n::Language;
use gpui::{Div, FontWeight, SharedString, div, prelude::*, px, relative, rems, rgb};

mod catalog;
use catalog::{Entry, GROUPS, Group};

pub(super) const CATEGORY: SettingsCategory = SettingsCategory {
    label: "快捷键",
    icon: "\u{e765}",
    keywords: "键盘 按键 热键 keyboard shortcut shortcuts hotkey hotkeys keybindings",
};

enum SearchTerm {
    Text(String),
    Binding { keys: String, complete: bool },
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
}

fn search_term(term: &str) -> SearchTerm {
    let Some((modifiers, key)) = term.rsplit_once('+') else {
        if is_function_key(term) {
            return SearchTerm::Binding {
                keys: term.to_owned(),
                complete: true,
            };
        }
        let text = match term {
            "pgup" | "pageup" => "page up",
            "pgdn" | "pagedown" => "page down",
            "escape" => "esc",
            _ => term,
        };
        return SearchTerm::Text(text.to_owned());
    };
    let key = match key {
        "left" | "左" => "←",
        "right" | "右" => "→",
        "up" | "上" => "↑",
        "down" | "下" => "↓",
        "del" => "delete",
        "return" => "enter",
        "escape" => "esc",
        _ => key,
    };
    // Keep partial names searchable while typing, but never turn F1 into F10 or S into Shift.
    let complete = key.chars().count() == 1
        || matches!(
            key,
            "home" | "end" | "enter" | "esc" | "tab" | "delete" | "space" | "wheel"
        )
        || is_function_key(key);
    SearchTerm::Binding {
        keys: format!("{modifiers}+{key}"),
        complete,
    }
}

fn search_terms(query: &str) -> Vec<SearchTerm> {
    if CATEGORY.matches(query) {
        return Vec::new();
    }
    let normalized = query
        .to_lowercase()
        .replace('＋', "+")
        .replace('，', ",")
        .replace('−', "-")
        .replace("滚轮", "wheel");
    let chords = normalized
        .split('+')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("+");
    chords
        .split_whitespace()
        .filter(|term| {
            *term != CATEGORY.label
                && !CATEGORY
                    .keywords
                    .split_whitespace()
                    .any(|word| word == *term)
        })
        .map(search_term)
        .collect()
}

fn matches(terms: &[SearchTerm], group: &Group, entry: &Entry) -> bool {
    if terms.is_empty() {
        return true;
    }
    let names = format!(
        "{} {} {} {}",
        group.title, group.english, entry.action, entry.english
    )
    .to_lowercase();
    let keys = entry.keys.to_lowercase().replace('−', "-");
    terms.iter().all(|term| match term {
        SearchTerm::Text(text) => names.contains(text) || keys.contains(text),
        SearchTerm::Binding {
            keys: chord,
            complete,
        } => keys
            .split(" / ")
            .any(|binding| binding == chord || (!complete && binding.starts_with(chord))),
    })
}

pub(super) fn has_match(query: &str) -> bool {
    let terms = search_terms(query);
    GROUPS.iter().any(|group| {
        group
            .entries
            .iter()
            .any(|entry| matches(&terms, group, entry))
    })
}

pub(super) fn page(query: &str, language: Language, colors: Colors) -> Div {
    let terms = search_terms(query);
    let english = language.is_english();
    let mut page = div().max_w(px(760.)).mx_auto().w_full().flex().flex_col();
    for group in GROUPS {
        let mut rows = group
            .entries
            .iter()
            .filter(|entry| matches(&terms, group, entry))
            .peekable();
        if rows.peek().is_none() {
            continue;
        }
        page = page
            .child(
                div()
                    .pt(px(18.))
                    .pb(px(4.))
                    .text_size(rems(12. / 16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(colors.muted))
                    .child(if english { group.english } else { group.title }),
            )
            .children(rows.map(|entry| {
                let actions = div().flex_1().min_w_0().child(if english {
                    entry.english
                } else {
                    entry.action
                });
                let bindings = div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(4.))
                    .max_w(relative(0.54))
                    .children(entry.keys.split(" / ").map(|key| {
                        let label = if !english && key == "Middle click" {
                            SharedString::new_static("鼠标中键")
                        } else if !english && key.contains("Wheel") {
                            SharedString::from(key.replace("Wheel", "滚轮"))
                        } else {
                            SharedString::new_static(key)
                        };
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .px(px(6.))
                            .py(px(1.))
                            .border_1()
                            .border_color(rgb(colors.line))
                            .rounded(px(4.))
                            .bg(rgb(colors.panel))
                            .text_size(rems(12. / 16.))
                            .child(label)
                    }));
                div()
                    .w_full()
                    .flex_none()
                    .min_h(px(34.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(rgb(colors.line))
                    .text_size(rems(13. / 16.))
                    .child(actions)
                    .child(bindings)
            }));
    }
    page
}

#[cfg(test)]
mod tests {
    use super::{GROUPS, has_match, matches, search_terms};

    #[test]
    fn settings_search_finds_actions_and_complete_key_chords() {
        for query in [
            "快捷键",
            "keyboard shortcuts",
            "恢复",
            "keyboard ctrl ＋ shift ＋ t",
            "截图 ctrl+s",
            "Ctrl+滚轮",
            "鼠标中键",
            "Markdown Ctrl+Shift+Enter",
            "目录 Ctrl+Shift+O",
            "最近 Ctrl+K",
        ] {
            assert!(has_match(query), "{query}");
        }
        let terms = &search_terms("ctrl+s");
        let results: Vec<_> = GROUPS
            .iter()
            .flat_map(|group| {
                group
                    .entries
                    .iter()
                    .filter(move |e| matches(terms, group, e))
                    .map(|e| e.keys)
            })
            .collect();
        assert!(results.len() >= 2); // Saving a document and saving a screenshot.
        assert!(
            results
                .iter()
                .all(|keys| keys.split(" / ").any(|binding| binding == "Ctrl+S"))
        );
        assert!(!has_match("Ctrl+Shift+Q"));
    }

    #[test]
    fn complete_key_names_keep_their_modifiers_and_accept_keyboard_labels() {
        let bindings = |query: &str| {
            let terms = search_terms(query);
            let mut found = Vec::new();
            for group in GROUPS {
                for entry in group.entries {
                    if matches(&terms, group, entry) {
                        found.push(entry.keys);
                    }
                }
            }
            found
        };
        let shift_tab = bindings("Shift+Tab");
        assert!(
            shift_tab
                .iter()
                .any(|keys| keys.split(" / ").any(|k| k == "Shift+Tab"))
        );
        assert!(!shift_tab.contains(&"Ctrl+Shift+Tab"));
        assert!(bindings("Shift+F1").is_empty());
        assert!(bindings("F1").is_empty());
        assert!(bindings("F11").contains(&"F11"));
        assert_eq!(bindings("Alt + Left"), bindings("Alt+←"));
        assert!(bindings("Alt + Left").contains(&"Alt+←"));
        assert!(bindings("PgDn").contains(&"Page Down"));
    }
}
