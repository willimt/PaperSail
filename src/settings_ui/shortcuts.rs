use super::{Colors, SettingsCategory, button_style, settings_icon};
use crate::{
    i18n::{Language, tr},
    shortcuts::{KeyChord, ShortcutAction, ShortcutOverrides},
    ui::Reader,
};
use gpui::{
    Context, Div, Entity, FocusHandle, FontWeight, SharedString, Window, div, prelude::*, px,
    relative, rems, rgb,
};

mod catalog;
use catalog::{Binding, Entry, GROUPS, Group};

pub(super) const CATEGORY: SettingsCategory = SettingsCategory {
    label: "快捷键",
    icon: "\u{e765}",
    keywords: "键盘 按键 热键 自定义 改键 keyboard shortcut shortcuts hotkey hotkeys keybindings customize rebind",
};

pub(super) struct ConflictPrompt {
    pub action: ShortcutAction,
    pub pending: Vec<KeyChord>,
    pub conflicts: Vec<(ShortcutAction, KeyChord)>,
}

#[derive(Default)]
pub(super) struct ShortcutEditor {
    pub recording: Option<ShortcutAction>,
    pub conflict: Option<ConflictPrompt>,
    pub notice: Option<(ShortcutAction, &'static str)>,
}

impl ShortcutEditor {
    pub fn start_recording(&mut self, action: ShortcutAction, cx: &mut Context<Self>) {
        self.recording = Some(action);
        self.conflict = None;
        self.notice = None;
        cx.notify();
    }

    pub fn toggle_recording(&mut self, action: ShortcutAction, cx: &mut Context<Self>) {
        if self.recording == Some(action) {
            self.cancel(cx);
        } else {
            self.start_recording(action, cx);
        }
    }

    pub fn set_conflict(&mut self, conflict: ConflictPrompt, cx: &mut Context<Self>) {
        self.recording = None;
        self.conflict = Some(conflict);
        self.notice = None;
        cx.notify();
    }

    pub fn set_notice(
        &mut self,
        action: ShortcutAction,
        message: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.conflict = None;
        if message.is_empty() {
            self.recording = None;
            self.notice = None;
        } else {
            self.recording = Some(action);
            self.notice = Some((action, message));
        }
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.recording.take().is_some()
            || self.conflict.take().is_some()
            || self.notice.take().is_some();
        if had {
            cx.notify();
        }
        had
    }

    pub fn has_conflict(&self) -> bool {
        self.conflict.is_some()
    }
}

struct ShortcutTip(String, Colors);

impl Render for ShortcutTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded(px(4.))
            .bg(rgb(self.1.paper))
            .border_1()
            .border_color(rgb(self.1.line))
            .px_2()
            .py_1()
            .shadow_sm()
            .text_color(rgb(self.1.text))
            .text_size(rems(12. / 16.))
            .child(self.0.clone())
    }
}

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
        "pgup" | "pageup" => "page up",
        "pgdn" | "pagedown" => "page down",
        "del" => "delete",
        "return" => "enter",
        "escape" => "esc",
        _ => key,
    };
    // Keep partial names searchable while typing, but never turn F1 into F10 or S into Shift.
    let complete = key.chars().count() == 1
        || matches!(
            key,
            "home"
                | "end"
                | "enter"
                | "esc"
                | "tab"
                | "delete"
                | "space"
                | "wheel"
                | "page up"
                | "page down"
        )
        || is_function_key(key);
    SearchTerm::Binding {
        keys: format!("{modifiers}+{key}"),
        complete,
    }
}

fn search_terms(query: &str) -> Vec<SearchTerm> {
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

fn fixed_keys(keys: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(target_os = "macos") && keys.contains("Ctrl+") {
        keys.replace("Ctrl+", "Cmd+").into()
    } else {
        keys.into()
    }
}

fn entry_keys(entry: &Entry, shortcuts: &ShortcutOverrides) -> String {
    match entry.binding {
        Binding::Custom(action) | Binding::Follow(action) => shortcuts.display_joined(action),
        Binding::Fixed(keys) => fixed_keys(keys).into_owned(),
    }
}

fn matches(
    terms: &[SearchTerm],
    group: &Group,
    entry: &Entry,
    shortcuts: &ShortcutOverrides,
) -> bool {
    if terms.is_empty() {
        return true;
    }
    let names = format!(
        "{} {} {} {}",
        group.title, group.english, entry.action, entry.english
    )
    .to_lowercase();
    let raw_keys = entry_keys(entry, shortcuts);
    let keys = raw_keys.to_lowercase().replace('−', "-");
    let unassigned = matches!(entry.binding, Binding::Custom(_)) && raw_keys.is_empty();
    terms.iter().all(|term| match term {
        SearchTerm::Text(text) => {
            names.contains(text)
                || keys.contains(text)
                || (unassigned && ("未设置".contains(text) || "unassigned".contains(text)))
        }
        SearchTerm::Binding {
            keys: chord,
            complete,
        } => keys
            .split(" / ")
            .any(|binding| binding == chord || (!complete && binding.starts_with(chord))),
    })
}

pub(super) fn has_match(query: &str, shortcuts: &ShortcutOverrides) -> bool {
    let terms = effective_terms(query, shortcuts);
    GROUPS.iter().any(|group| {
        group
            .entries
            .iter()
            .any(|entry| matches(&terms, group, entry, shortcuts))
    })
}

fn effective_terms(query: &str, shortcuts: &ShortcutOverrides) -> Vec<SearchTerm> {
    let terms = search_terms(query);
    if !terms.is_empty()
        && CATEGORY.matches(&query.to_lowercase())
        && !GROUPS.iter().any(|group| {
            group
                .entries
                .iter()
                .any(|entry| matches(&terms, group, entry, shortcuts))
        })
    {
        return Vec::new();
    }
    terms
}

fn keycap(label: SharedString, customized: bool, colors: Colors) -> Div {
    div()
        .flex_none()
        .whitespace_nowrap()
        .px(px(6.))
        .py(px(1.))
        .border_1()
        .border_color(rgb(if customized {
            colors.accent
        } else {
            colors.line
        }))
        .rounded(px(4.))
        .bg(rgb(if customized {
            colors.selected
        } else {
            colors.panel
        }))
        .text_size(rems(12. / 16.))
        .child(label)
}

fn icon_action(
    id: (&'static str, usize),
    glyph: &'static str,
    tip: &'static str,
    colors: Colors,
    on_click: impl Fn(&mut Reader, &mut Window, &mut Context<Reader>) + 'static,
    cx: &Context<Reader>,
) -> gpui::Stateful<Div> {
    let tip = tr(tip).to_owned();
    div()
        .id(id)
        .tab_index(0)
        .flex_none()
        .size(px(24.))
        .rounded(px(4.))
        .border_1()
        .border_color(gpui::transparent_black())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(colors.selected)).border_color(rgb(colors.line)))
        .focus(move |s| s.border_color(rgb(colors.accent)))
        .tooltip(move |_, cx| cx.new(|_| ShortcutTip(tip.clone(), colors)).into())
        .on_click(cx.listener(move |reader, _, window, cx| on_click(reader, window, cx)))
        .child(settings_icon(glyph, colors.muted))
}

fn render_static_bindings(keys: &str, language: Language, colors: Colors) -> Div {
    let keys = fixed_keys(keys);
    let english = language.is_english();
    div().flex().flex_wrap().justify_end().gap(px(4.)).children(
        keys.split(" / ").filter(|k| !k.is_empty()).map(|key| {
            let label = if !english && key == "Middle click" {
                SharedString::new_static("鼠标中键")
            } else if !english && key.contains("Wheel") {
                SharedString::from(key.replace("Wheel", "滚轮"))
            } else {
                SharedString::from(key.to_owned())
            };
            keycap(label, false, colors)
        }),
    )
}

pub(super) fn page(
    query: &str,
    reader: &Reader,
    editor: &Entity<ShortcutEditor>,
    settings_focus: &FocusHandle,
    colors: Colors,
    cx: &Context<Reader>,
) -> Div {
    let shortcuts = &reader.prefs.shortcuts;
    let language = reader.prefs.language;
    let terms = effective_terms(query, shortcuts);
    let english = language.is_english();
    let editor_state = editor.read(cx);

    let mut header = div()
        .pt(px(14.))
        .pb(px(4.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(rems(12. / 16.))
                .text_color(rgb(colors.muted))
                .child(tr(
                    "点击快捷键可重新录制，按 Esc 取消。部分系统及导航按键不可修改。",
                )),
        );
    if !shortcuts.is_empty() {
        let editor_reset_all = editor.clone();
        header = header.child(
            button_style("全部恢复默认", false, colors)
                .h(px(24.))
                .px(px(8.))
                .on_click(cx.listener(move |reader, _, _, cx| {
                    reader.set_preference(cx, |p| p.shortcuts.reset_all());
                    editor_reset_all.update(cx, |e, cx| e.cancel(cx));
                })),
        );
    }

    let mut page = div()
        .max_w(px(760.))
        .mx_auto()
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(header);

    for group in GROUPS {
        let mut rows = group
            .entries
            .iter()
            .filter(|entry| matches(&terms, group, entry, shortcuts))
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
                let label = if english { entry.english } else { entry.action };
                let actions = div().flex_1().min_w_0().child(label);
                match entry.binding {
                    Binding::Fixed(keys) => div()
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
                        .child(
                            div()
                                .max_w(relative(0.54))
                                .child(render_static_bindings(keys, language, colors)),
                        )
                        .into_any_element(),
                    Binding::Follow(target) => {
                        let keys = shortcuts.display_joined(target);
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
                            .child(div().max_w(relative(0.54)).child(if keys.is_empty() {
                                div()
                                    .text_size(rems(12. / 16.))
                                    .text_color(rgb(colors.muted))
                                    .child(tr("未设置"))
                            } else {
                                render_static_bindings(&keys, language, colors)
                            }))
                            .into_any_element()
                    }
                    Binding::Custom(action) => {
                        let current_bindings = shortcuts.bindings(action);
                        let is_customized = shortcuts.is_customized(action);
                        let is_recording = editor_state.recording == Some(action);
                        let editor_bind = editor.clone();
                        let focus_bind = settings_focus.clone();

                        let bind_button = div()
                            .id(("shortcut-bind", action as usize))
                            .tab_index(0)
                            .cursor_pointer()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgb(if is_recording {
                                colors.accent
                            } else {
                                colors.paper
                            }))
                            .when(is_recording, |d| d.bg(rgb(colors.selected)))
                            .px(px(4.))
                            .py(px(2.))
                            .hover(move |s| {
                                s.bg(rgb(colors.selected))
                                    .border_color(rgb(if is_recording {
                                        colors.accent
                                    } else {
                                        colors.line
                                    }))
                            })
                            .focus(move |s| s.border_color(rgb(colors.accent)))
                            .on_click(cx.listener(move |_, _, window, cx| {
                                editor_bind.update(cx, |e, cx| e.toggle_recording(action, cx));
                                window.focus(&focus_bind);
                            }))
                            .child(if is_recording {
                                div()
                                    .px(px(4.))
                                    .text_size(rems(12. / 16.))
                                    .text_color(rgb(colors.accent))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(tr("按下快捷键…"))
                            } else if current_bindings.is_empty() {
                                div()
                                    .px(px(4.))
                                    .text_size(rems(12. / 16.))
                                    .text_color(rgb(colors.muted))
                                    .child(tr("未设置"))
                            } else {
                                div().flex().flex_wrap().justify_end().gap(px(4.)).children(
                                    current_bindings.iter().map(|chord| {
                                        keycap(
                                            SharedString::from(chord.display()),
                                            is_customized,
                                            colors,
                                        )
                                    }),
                                )
                            });

                        let mut right = div()
                            .max_w(relative(0.58))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(4.))
                            .child(bind_button);

                        if !current_bindings.is_empty() && !is_recording {
                            let editor_clear = editor.clone();
                            right = right.child(icon_action(
                                ("shortcut-clear", action as usize),
                                "\u{e711}",
                                "清除快捷键",
                                colors,
                                move |reader, _, cx| {
                                    reader.set_preference(cx, |p| p.shortcuts.clear(action));
                                    editor_clear.update(cx, |e, cx| e.cancel(cx));
                                },
                                cx,
                            ));
                        }
                        if is_customized {
                            let editor_reset = editor.clone();
                            right = right.child(icon_action(
                                ("shortcut-reset", action as usize),
                                "\u{e7a7}",
                                "恢复默认",
                                colors,
                                move |reader, _, cx| {
                                    let defaults = action.defaults();
                                    let conflicts =
                                        reader.prefs.shortcuts.find_conflicts(action, &defaults);
                                    if conflicts.is_empty() {
                                        reader.set_preference(cx, |p| p.shortcuts.reset(action));
                                        editor_reset.update(cx, |e, cx| e.cancel(cx));
                                    } else {
                                        editor_reset.update(cx, |e, cx| {
                                            e.set_conflict(
                                                ConflictPrompt {
                                                    action,
                                                    pending: defaults,
                                                    conflicts,
                                                },
                                                cx,
                                            );
                                        });
                                    }
                                },
                                cx,
                            ));
                        }

                        let mut row = div()
                            .w_full()
                            .flex_none()
                            .border_b_1()
                            .border_color(rgb(colors.line))
                            .child(
                                div()
                                    .min_h(px(34.))
                                    .py(px(5.))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.))
                                    .text_size(rems(13. / 16.))
                                    .child(actions)
                                    .child(right),
                            );

                        if let Some(conflict) = editor_state
                            .conflict
                            .as_ref()
                            .filter(|c| c.action == action)
                        {
                            let summary = conflict
                                .conflicts
                                .iter()
                                .map(|(other, chord)| {
                                    if english {
                                        format!("{} ({})", chord.display(), other.label())
                                    } else {
                                        format!("{}（{}）", chord.display(), other.label())
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join(if english { ", " } else { "、" });
                            let message = crate::tr_format!(
                                "与现有快捷键冲突：{summary}。是否替换？",
                                "Conflicts with existing shortcut: {summary}. Replace it?"
                            );
                            let pending = conflict.pending.clone();
                            let editor_replace = editor.clone();
                            let editor_cancel = editor.clone();
                            row = row.child(
                                div()
                                    .mb(px(8.))
                                    .px(px(10.))
                                    .py(px(7.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(rgb(colors.accent))
                                    .bg(rgb(colors.selected))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(rems(12. / 16.))
                                            .text_color(rgb(colors.text))
                                            .child(message),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                button_style("替换", true, colors)
                                                    .h(px(24.))
                                                    .px(px(8.))
                                                    .on_click(cx.listener(
                                                        move |reader, _, _, cx| {
                                                            let chords = pending.clone();
                                                            reader.set_preference(cx, |p| {
                                                                p.shortcuts.replace_bindings(
                                                                    action, chords,
                                                                );
                                                            });
                                                            editor_replace
                                                                .update(cx, |e, cx| e.cancel(cx));
                                                        },
                                                    )),
                                            )
                                            .child(
                                                button_style("取消", false, colors)
                                                    .h(px(24.))
                                                    .px(px(8.))
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        editor_cancel
                                                            .update(cx, |e, cx| e.cancel(cx));
                                                    })),
                                            ),
                                    ),
                            );
                        } else if let Some((notice_action, message)) = editor_state.notice
                            && notice_action == action
                        {
                            row = row.child(
                                div()
                                    .pb(px(7.))
                                    .text_size(rems(12. / 16.))
                                    .text_color(rgb(colors.accent))
                                    .child(message),
                            );
                        }

                        row.into_any_element()
                    }
                }
            }));
    }
    page
}

#[cfg(test)]
mod tests {
    use super::{GROUPS, SearchTerm, has_match, matches, search_terms};
    use crate::shortcuts::{KeyChord, ShortcutAction, ShortcutOverrides};

    #[test]
    fn settings_search_finds_actions_and_complete_key_chords() {
        let shortcuts = &ShortcutOverrides::default();
        let (reopen_query, snap_save_query, save_term, expected_save) = if cfg!(target_os = "macos")
        {
            ("keyboard cmd ＋ shift ＋ t", "截图 cmd+s", "cmd+s", "Cmd+S")
        } else {
            (
                "keyboard ctrl ＋ shift ＋ t",
                "截图 ctrl+s",
                "ctrl+s",
                "Ctrl+S",
            )
        };
        for query in [
            "快捷键",
            "keyboard shortcuts",
            "恢复",
            reopen_query,
            snap_save_query,
            if cfg!(target_os = "macos") {
                "Cmd+滚轮"
            } else {
                "Ctrl+滚轮"
            },
            "鼠标中键",
            if cfg!(target_os = "macos") {
                "Markdown Cmd+Shift+Enter"
            } else {
                "Markdown Ctrl+Shift+Enter"
            },
            if cfg!(target_os = "macos") {
                "目录 Cmd+Shift+O"
            } else {
                "目录 Ctrl+Shift+O"
            },
            if cfg!(target_os = "macos") {
                "最近 Cmd+K"
            } else {
                "最近 Ctrl+K"
            },
            if cfg!(target_os = "macos") {
                "PDF Cmd+Shift+F"
            } else {
                "PDF Ctrl+Shift+F"
            },
            "cut",
            "key",
        ] {
            assert!(has_match(query, shortcuts), "{query}");
        }
        assert!(
            search_terms("cut")
                .iter()
                .all(|t| matches!(t, SearchTerm::Text(s) if s == "cut"))
        );
        assert!(has_match("cut", shortcuts));
        let mut custom = shortcuts.clone();
        custom.set_bindings(
            ShortcutAction::NextTab,
            vec![KeyChord::parse("Ctrl+PageDown").unwrap()],
        );
        assert!(has_match("Ctrl+PgDn", &custom));
        let terms = &search_terms(save_term);
        let results: Vec<_> = GROUPS
            .iter()
            .flat_map(|group| {
                group
                    .entries
                    .iter()
                    .filter(move |e| matches(terms, group, e, shortcuts))
                    .map(move |e| super::entry_keys(e, shortcuts))
            })
            .collect();
        assert!(results.len() >= 2); // Saving a document and saving a screenshot.
        assert!(
            results
                .iter()
                .all(|keys| keys.split(" / ").any(|binding| binding == expected_save))
        );
        assert!(!has_match("Ctrl+Shift+Q", shortcuts));
    }

    #[test]
    fn complete_key_names_keep_their_modifiers_and_accept_keyboard_labels() {
        let shortcuts = ShortcutOverrides::default();
        let bindings = |query: &str| {
            let terms = search_terms(query);
            let mut found = Vec::new();
            for group in GROUPS {
                for entry in group.entries {
                    if matches(&terms, group, entry, &shortcuts) {
                        found.push(super::entry_keys(entry, &shortcuts));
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
        assert!(!shift_tab.contains(&"Ctrl+Shift+Tab".to_owned()));
        assert!(bindings("Shift+F1").is_empty());
        assert!(bindings("F1").is_empty());
        assert!(bindings("F11").contains(&"F11".to_owned()));
        assert_eq!(bindings("Alt + Left"), bindings("Alt+←"));
        assert!(bindings("Alt + Left").contains(&"Alt+←".to_owned()));
        assert!(bindings("PgDn").contains(&"Page Down".to_owned()));
        assert_eq!(bindings("Ctrl+Shift+PgUp"), ["Ctrl+Shift+Page Up"]);
        assert_eq!(bindings("Ctrl+Shift+PgDn"), ["Ctrl+Shift+Page Down"]);
    }

    #[test]
    fn search_reflects_custom_rebound_and_cleared_shortcuts() {
        let mut shortcuts = ShortcutOverrides::default();
        shortcuts.set_bindings(
            ShortcutAction::OpenPdf,
            vec![KeyChord::parse("Ctrl+Shift+Q").unwrap()],
        );
        shortcuts.clear(ShortcutAction::CloseTab);

        assert!(has_match("Ctrl+Shift+Q", &shortcuts));
        let open_binding = if cfg!(target_os = "macos") {
            "Cmd+O"
        } else {
            "Ctrl+O"
        };
        // The converter still uses its own fixed Ctrl+O.
        assert!(!has_match(&format!("打开 PDF {open_binding}"), &shortcuts));
        assert!(has_match("未设置", &shortcuts));
        assert!(has_match("unassigned", &shortcuts));
    }
}
