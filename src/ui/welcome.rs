use super::*;
use crate::i18n::tr;
use crate::session::RecentFile;

const RECENT_PREVIEW_COUNT: usize = 5;

// Let the ancestor path shrink first so adjacent files from different
// directories remain distinguishable even in the narrow recent menu.
fn recent_directory(path: &std::path::Path) -> (String, String) {
    let Some(parent) = path.parent() else {
        return Default::default();
    };
    let directory = parent.to_string_lossy();
    match directory.rfind(['\\', '/']) {
        Some(i) if i + 1 < directory.len() => (directory[..i].into(), directory[i..].into()),
        _ => (String::new(), directory.into_owned()),
    }
}

pub(super) fn directory_line(path: &std::path::Path, c: Colors) -> Option<Div> {
    let (prefix, folder) = recent_directory(path);
    if folder.is_empty() {
        return None;
    }
    Some(
        div()
            .w_full()
            .flex()
            .text_color(c.muted)
            .text_size(rems(11. / 16.))
            .child(div().min_w_0().line_clamp(1).text_ellipsis().child(prefix))
            .child(
                div()
                    .flex_none()
                    .max_w(relative(1.))
                    .line_clamp(1)
                    .text_ellipsis()
                    .child(folder),
            ),
    )
}

pub(super) fn file_details(path: &std::path::Path, c: Colors) -> Div {
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .line_height(relative(1.3))
        .child(
            div()
                .w_full()
                .line_clamp(1)
                .text_ellipsis()
                .text_size(rems(13. / 16.))
                .font_weight(FontWeight::MEDIUM)
                .child(name),
        )
        .children(directory_line(path, c))
}

fn progress(position: ReadingPosition) -> (String, Option<f32>) {
    let page = position.page.saturating_add(1);
    if let Some(total) = position.page_count.filter(|&n| n > position.page) {
        (
            format!("{page} / {total}"),
            Some(page as f32 / total as f32),
        )
    } else {
        (crate::tr_format!("第 {page} 页", "Page {page}"), None)
    }
}

// Keep the illustration in theme colors, including user-defined palettes.
fn water(c: Colors) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let at = |x: f32, y: f32| {
                point(
                    bounds.left() + bounds.size.width * x,
                    bounds.top() + bounds.size.height * y,
                )
            };
            for (i, opacity) in [0.055, 0.08, 0.11].into_iter().enumerate() {
                let offset = i as f32 * 0.085;
                let mut swell = PathBuilder::fill();
                swell.move_to(at(0., 1.));
                swell.cubic_bezier_to(
                    at(0.53, 0.72 + offset),
                    at(0.24, 0.98),
                    at(0.36, 0.57 + offset),
                );
                swell.cubic_bezier_to(
                    at(1., 0.51 + offset),
                    at(0.72, 0.90 + offset),
                    at(0.84, 0.38 + offset),
                );
                swell.line_to(at(1., 0.9));
                swell.curve_to(at(0.96, 1.), at(1., 1.));
                swell.close();
                if let Ok(path) = swell.build() {
                    window.paint_path(path, c.accent.opacity(opacity));
                }
            }
            let mut birds = PathBuilder::stroke(px(1.25));
            for (x, y, span) in [
                (0.23, 0.36, 0.025),
                (0.33, 0.25, 0.035),
                (0.42, 0.41, 0.019),
            ] {
                birds.move_to(at(x - span, y));
                birds.curve_to(at(x, y + span), at(x - span * 0.25, y - span * 0.18));
                birds.curve_to(
                    at(x + span, y - span * 0.55),
                    at(x + span * 0.3, y - span * 0.67),
                );
            }
            if let Ok(path) = birds.build() {
                window.paint_path(path, c.accent.opacity(0.58));
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn welcome_action(
    id: &'static str,
    glyph: &'static str,
    label: &'static str,
    key: String,
    primary: bool,
    c: Colors,
) -> Stateful<Div> {
    let ink = if primary { c.on_accent } else { c.ink };
    div()
        .id(id)
        .tab_index(0)
        .cursor_pointer()
        .min_h(rems(2.9))
        .px_4()
        .flex()
        .items_center()
        .gap_3()
        .rounded(px(7.))
        .border_1()
        .bg(if primary { c.accent } else { c.paper })
        .border_color(if primary { c.accent } else { c.line })
        .text_color(ink)
        .hover(move |d| {
            if primary {
                d.opacity(0.9)
            } else {
                d.bg(c.selection_background(0.07)).border_color(c.accent)
            }
        })
        .focus(move |d| d.border_color(if primary { c.on_accent } else { c.accent }))
        .child(header::symbol(
            glyph,
            16.,
            if primary { ink } else { c.accent },
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .when(!key.is_empty(), |d| {
            d.child(
                div()
                    .flex_none()
                    .text_size(rems(11. / 16.))
                    .text_color(if primary { ink } else { c.muted })
                    .child(key),
            )
        })
}

impl Reader {
    pub(super) fn welcome_view(
        &self,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let size = window.viewport_size();
        let compact = size.width < window.rem_size() * 34. || size.width < px(610.);
        let short = size.height < px(550.);
        let recent = &self.session.recent;
        let reopen = self
            .workspace
            .upgrade()
            .is_some_and(|ws| ws.read(cx).can_reopen_tab());
        let hero = div()
            .relative()
            .w_full()
            .flex()
            .items_center()
            .min_h(if short { rems(4.5) } else { rems(7.) })
            .rounded(px(10.))
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .line_height(relative(1.2))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(if short { rems(1.7) } else { rems(2.1) })
                            .child("PaperSail"),
                    )
                    .child(
                        div()
                            .text_color(c.muted)
                            .text_size(rems(12. / 16.))
                            .child(tr("可以将 PDF 或 Markdown 文件拖到这里")),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(relative(if compact { 0.38 } else { 0.45 }))
                    .h(if short { rems(4.5) } else { rems(7.) })
                    .child(
                        div()
                            .absolute()
                            .top(relative(0.14))
                            .right(relative(0.10))
                            .size(if short { rems(1.4) } else { rems(2.1) })
                            .rounded_full()
                            .bg(rgb(if c.dark { 0xe9b578 } else { 0xffdb9e })),
                    )
                    .child(water(c))
                    .child(
                        img(self.icon.clone())
                            .absolute()
                            .bottom_0()
                            .right(relative(0.18))
                            .size(if short || compact {
                                rems(4.4)
                            } else {
                                rems(6.6)
                            })
                            .max_w(relative(0.42))
                            .max_h(if short { px(84.) } else { px(128.) }),
                    ),
            );
        let actions = div()
            .flex()
            .gap_3()
            .when(compact, |d| d.flex_col())
            .child(
                welcome_action(
                    "welcome-open",
                    "\u{e8e5}",
                    tr("打开 PDF 文档"),
                    self.prefs
                        .shortcuts
                        .display_primary(crate::shortcuts::ShortcutAction::OpenPdf),
                    true,
                    c,
                )
                .when(!compact, |d| d.flex_1().min_w_0())
                .on_click(cx.listener(|r, _, w, cx| r.pick(w, cx))),
            )
            .child(
                welcome_action(
                    "welcome-markdown",
                    "\u{e8a5}",
                    tr("从 Markdown 生成 PDF"),
                    "Typst".into(),
                    false,
                    c,
                )
                .when(!compact, |d| d.flex_1().min_w_0())
                .on_click(cx.listener(|r, _, _, cx| r.open_markdown(Vec::new(), cx))),
            );
        let mut content = div()
            .flex_none()
            .w_full()
            .max_w(rems(39.))
            .flex()
            .flex_col()
            .gap(if short { px(12.) } else { px(22.) })
            .child(hero)
            .child(actions);
        if !recent.is_empty() {
            let count = recent.len();
            let heading = div()
                .flex()
                .items_center()
                .gap_2()
                .mb_1()
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr("最近打开")),
                )
                .child(
                    div()
                        .id("welcome-recent-all")
                        .tab_index(0)
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_size(rems(12. / 16.))
                        .text_color(c.accent)
                        .hover(move |d| d.bg(c.selection_background(0.08)))
                        .focus(move |d| d.bg(c.selection_background(0.14)))
                        .on_click(cx.listener(|r, _, w, cx| r.quick_open(w, cx)))
                        .child(header::symbol("\u{e721}", 12., c.accent))
                        .child(crate::tr_format!(
                            "搜索全部 ({count})",
                            "Search all ({count})"
                        ))
                        .child(
                            div().text_color(c.muted).text_size(rems(11. / 16.)).child(
                                self.prefs
                                    .shortcuts
                                    .display_primary(crate::shortcuts::ShortcutAction::QuickOpen),
                            ),
                        ),
                );
            content = content.child(
                div().flex().flex_col().child(heading).children(
                    recent
                        .iter()
                        .take(if short { 3 } else { RECENT_PREVIEW_COUNT })
                        .enumerate()
                        .map(|(i, entry)| self.recent_row(i, entry, c, cx)),
                ),
            );
        }
        let shortcut = |id: &'static str, icon, label, key: String| {
            div()
                .id(id)
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .rounded_md()
                .text_color(c.muted)
                .text_size(rems(12. / 16.))
                .focus(move |d| d.bg(c.selection_background(0.13)).text_color(c.ink))
                .hover(move |d| d.bg(c.selection_background(0.08)).text_color(c.ink))
                .child(header::symbol(icon, 13., c.muted))
                .child(SharedString::new_static(label))
                .when(!compact && !key.is_empty(), |d| {
                    d.child(div().text_size(rems(11. / 16.)).child(key))
                })
        };
        let tools = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_1()
            .border_t_1()
            .border_color(c.line)
            .pt_2()
            .when(reopen, |d| {
                d.child(
                    shortcut(
                        "welcome-reopen",
                        "\u{e7a7}",
                        tr("恢复刚关闭的标签"),
                        self.prefs
                            .shortcuts
                            .display_primary(crate::shortcuts::ShortcutAction::ReopenClosedTab),
                    )
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(TabRequest::ReopenClosed))),
                )
            })
            .when(!reopen, |d| {
                d.child(
                    shortcut(
                        "welcome-commands",
                        "\u{e756}",
                        tr("命令面板"),
                        self.prefs.shortcuts.display_primary(
                            crate::shortcuts::ShortcutAction::ToggleCommandPalette,
                        ),
                    )
                    .on_click(cx.listener(|r, _, w, cx| r.open_palette(w, cx))),
                )
            })
            .child(
                shortcut("welcome-shortcuts", "\u{e765}", tr("快捷键"), String::new()).on_click(
                    cx.listener(|r, _, _, cx| {
                        r.open_settings(Some(crate::settings_ui::SHORTCUTS_SECTION), cx)
                    }),
                ),
            )
            .child(
                shortcut(
                    "welcome-settings",
                    "\u{e713}",
                    tr("设置"),
                    self.prefs
                        .shortcuts
                        .display_primary(crate::shortcuts::ShortcutAction::OpenSettings),
                )
                .on_click(cx.listener(|r, _, _, cx| r.open_settings(None, cx))),
            );
        div()
            .id("welcome-page")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .p(px(if short { 16. } else { 26. }))
            .bg(c.paper)
            .drag_over::<ExternalPaths>(move |d, _, _, _| d.bg(c.selection_background(0.09)))
            .child(content.child(tools).my_auto())
            .into_any_element()
    }

    fn recent_row(
        &self,
        index: usize,
        entry: &RecentFile,
        c: Colors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let path = entry.path.clone();
        let full_path = path.display().to_string();
        div()
            .id(("welcome-file", index))
            .flex_none()
            .min_h(rems(3.25))
            .py(px(7.))
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .tab_index(0)
            .cursor_pointer()
            .rounded(px(6.))
            .hover(move |s| s.bg(c.muted.opacity(0.08)))
            .focus(move |s| s.bg(c.selection_background(0.12)))
            .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(full_path.clone(), c)).into())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(rems(2.))
                    .rounded(px(6.))
                    .bg(c.selection_background(0.09))
                    .child(header::symbol("\u{e8a5}", 15., c.accent)),
            )
            .child(file_details(&path, c))
            .when_some(
                entry.position.filter(|_| self.prefs.remember_position),
                |el, p| {
                    let (label, fraction) = progress(p);
                    el.child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .items_end()
                            .gap_1()
                            .text_color(c.muted)
                            .text_size(rems(11. / 16.))
                            .child(label)
                            .when_some(fraction, |d, amount| {
                                d.child(
                                    div()
                                        .w(rems(4.5))
                                        .h(px(3.))
                                        .rounded_full()
                                        .bg(c.line)
                                        .child(
                                            div()
                                                .w(relative(amount))
                                                .min_w(px(2.))
                                                .h_full()
                                                .rounded_full()
                                                .bg(c.accent),
                                        ),
                                )
                            }),
                    )
                },
            )
            .on_click(cx.listener(move |r, _, w, cx| r.open(path.clone(), w, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{ReadingPosition, progress, recent_directory};
    use std::path::Path;

    #[test]
    fn only_valid_totals_produce_a_progress_bar() {
        let mut position = ReadingPosition {
            page: 3,
            ..Default::default()
        };
        for total in [None, Some(0), Some(3)] {
            position.page_count = total;
            assert_eq!(progress(position).1, None);
        }
        position.page_count = Some(8);
        assert_eq!(progress(position), ("4 / 8".to_owned(), Some(0.5)));
        position.page = usize::MAX;
        assert_eq!(progress(position).1, None);
    }

    #[test]
    fn recent_directory_keeps_the_last_folder_and_handles_roots() {
        for (file, prefix, folder) in [
            #[cfg(unix)]
            ("/资料/项目一/手册.pdf", "/资料", "/项目一"),
            #[cfg(unix)]
            ("/manual.pdf", "", "/"),
            #[cfg(windows)]
            (r"C:\资料\项目一\手册.pdf", r"C:\资料", r"\项目一"),
            #[cfg(windows)]
            (r"C:\手册.pdf", "", "C:\\"),
            ("manual.pdf", "", ""),
            ("design/manual.pdf", "", "design"),
        ] {
            assert_eq!(
                recent_directory(Path::new(file)),
                (prefix.into(), folder.into())
            );
        }
    }
}
