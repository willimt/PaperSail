use super::*;
use crate::i18n::tr;
use crate::session::RecentFile;

const RECENT_PREVIEW_COUNT: usize = 5;

struct WelcomeLayout {
    width: f32,
    compact: bool,
    short: bool,
    show_keys: bool,
    recent_count: usize,
}

impl WelcomeLayout {
    fn new(window_width: f32, height: f32, rem: f32) -> Self {
        let short = height < 600. || height < 26. * rem;
        let padding = if short { 14. } else { 26. };
        let width = (window_width - 2. * padding).min((46. * rem).clamp(680., 980.));
        let compact = width < (36. * rem).max(610.);
        let show_keys = width >= rem * 28.;
        // Reserve space for the title bar, actions and shortcuts.
        // The entire page still scrolls if a custom font wraps unexpectedly.
        let chrome = if short { 340. } else { 430. };
        let row = (3.25 * rem).max(48.);
        let recent_count = (((height - chrome) / row) as usize).clamp(1, RECENT_PREVIEW_COUNT);
        Self {
            width,
            compact,
            short,
            show_keys,
            recent_count,
        }
    }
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

pub(super) fn reading_progress(position: ReadingPosition, c: Colors) -> Div {
    let (label, fraction) = progress(position);
    div()
        .flex_none()
        .flex()
        .flex_col()
        .items_end()
        .min_w(rems(4.5))
        .gap(px(5.))
        .text_color(c.muted_on_selection())
        .font_weight(FontWeight::MEDIUM)
        .text_size(crate::typography::CAPTION)
        .child(label)
        .when_some(fraction, |d, amount| {
            d.child(
                div().w_full().h(px(4.)).rounded_full().bg(c.line).child(
                    div()
                        .w(relative(amount))
                        .min_w(px(2.))
                        .h_full()
                        .rounded_full()
                        .bg(c.accent),
                ),
            )
        })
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
                (0.21, 0.37, 0.025),
                (0.30, 0.25, 0.035),
                (0.37, 0.39, 0.019),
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
        .min_h(px(42.))
        .py(px(8.))
        .px(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded(px(9.))
        .border_1()
        .bg(if primary { c.accent } else { c.paper })
        .border_color(if primary { c.accent } else { c.line })
        .text_color(ink)
        .hover(move |d| {
            if primary {
                d.border_color(c.on_accent.opacity(0.65))
            } else {
                d.bg(c.selection_background(0.07)).border_color(c.accent)
            }
        })
        .focus(move |d| d.border_color(if primary { c.on_accent } else { c.accent }))
        .active(move |d| {
            if primary {
                d.border_color(c.on_accent)
            } else {
                d.bg(c.selected)
            }
        })
        .child(header::symbol(
            glyph,
            16.,
            if primary { ink } else { c.accent },
        ))
        .child(
            div()
                .min_w_0()
                .whitespace_nowrap()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label),
        )
        .when(!key.is_empty(), |d| {
            d.child(
                div()
                    .flex_none()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(ink.opacity(0.36))
                    .px(px(5.))
                    .text_size(crate::typography::CAPTION)
                    .text_color(ink)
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
        let rem = f32::from(window.rem_size());
        let recent = &self.session.recent;
        let layout = WelcomeLayout::new(f32::from(size.width), f32::from(size.height), rem);
        let compact = layout.compact;
        let short = layout.short;
        let reopen = self
            .workspace
            .upgrade()
            .is_some_and(|ws| ws.read(cx).can_reopen_tab());
        let open_key = self
            .prefs
            .shortcuts
            .display_primary(crate::shortcuts::ShortcutAction::OpenPdf);
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .when(compact, |d| d.w_full())
            .child(
                welcome_action(
                    "welcome-open",
                    "\u{e8e5}",
                    tr("打开 PDF"),
                    if layout.show_keys && open_key.chars().count() <= 10 {
                        open_key
                    } else {
                        String::new()
                    },
                    true,
                    c,
                )
                .when(compact, |d| d.flex_grow())
                .on_click(cx.listener(|r, _, w, cx| r.pick(w, cx))),
            )
            .child(
                welcome_action(
                    "welcome-markdown",
                    "\u{e8a5}",
                    if layout.width < rem * 23. {
                        "Markdown → PDF"
                    } else {
                        tr("从 Markdown 生成 PDF")
                    },
                    String::new(),
                    false,
                    c,
                )
                .when(compact, |d| d.flex_grow())
                .on_click(cx.listener(|r, _, _, cx| r.open_markdown(Vec::new(), cx))),
            );
        let picture_height = if compact {
            if short { 82. } else { 122. }
        } else if short {
            152.
        } else if recent.is_empty() {
            212.
        } else {
            174.
        };
        let boat = (picture_height * 0.87_f32).min(layout.width * 0.23);
        let picture = div()
            .absolute()
            .right_0()
            .bottom_0()
            .w(relative(if compact { 0.38 } else { 0.46 }))
            .h(px(picture_height))
            .child(
                div()
                    .absolute()
                    .top(relative(0.16))
                    .right(relative(0.12))
                    .size(px(boat * 0.32))
                    .rounded_full()
                    .bg(rgb(if c.dark { 0xe4ac6a } else { 0xffce89 })),
            )
            .child(water(c))
            .child(
                img(self.icon.clone())
                    .absolute()
                    .bottom(relative(0.04))
                    .right(relative(0.19))
                    .size(px(boat)),
            );
        let heading = div()
            .flex()
            .flex_col()
            .gap(px(if short { 4. } else { 8. }))
            .child(
                div()
                    .line_height(relative(1.12))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px((rem * 2.3).clamp(30., if short { 34. } else { 46. })))
                    .child("PaperSail"),
            )
            .child(
                div()
                    .text_color(c.muted_on_selection())
                    .line_height(relative(1.35))
                    .text_size(rems(12. / 16.))
                    .child(tr("可以将 PDF 或 Markdown 文件拖到这里")),
            );
        let cover = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .w_full()
            .overflow_hidden()
            .rounded(px(if short { 12. } else { 16. }))
            .bg(if c.custom_selection.is_some() {
                c.panel
            } else {
                c.paper
                    .blend(c.accent.opacity(if c.dark { 0.10 } else { 0.075 }))
            })
            .min_h(px(picture_height))
            .child(picture);
        let cover = if compact {
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(cover.child(heading.w(relative(0.65)).px(px(16.)).py(px(10.))))
                .child(actions)
        } else {
            cover.child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .pl(px(28.))
                    .py(px(16.))
                    .gap(px(if short { 14. } else { 20. }))
                    .child(heading)
                    .child(actions),
            )
        };
        let mut content = div()
            .flex_none()
            .w_full()
            .max_w(px(layout.width))
            .flex()
            .flex_col()
            .gap(px(if short { 10. } else { 20. }))
            .child(cover);
        if recent.is_empty() {
            content = content.child(
                div()
                    .id("welcome-guide")
                    .tab_index(0)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(if short { 6. } else { 10. }))
                    .rounded(px(9.))
                    .border_1()
                    .border_color(c.line)
                    .hover(move |d| d.bg(c.selection_background(0.06)).border_color(c.accent))
                    .focus(move |d| d.bg(c.selection_background(0.1)).border_color(c.accent))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(if short { 34. } else { 40. }))
                            .rounded(px(9.))
                            .bg(c.selection_background(0.10))
                            .child(header::symbol("\u{e736}", 17., c.accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(tr("打开上手练习")),
                            )
                            .child(
                                div()
                                    .text_color(c.muted_on_selection())
                                    .text_size(rems(12. / 16.))
                                    .child(tr("4 页 PDF · 练习查找、对照阅读和批注")),
                            ),
                    )
                    .child(header::symbol("\u{e72a}", 16., c.accent))
                    .on_click(
                        cx.listener(|r, _, _, cx| r.open_practice(practice::Practice::Guide, cx)),
                    ),
            );
        } else {
            let count = recent.len();
            let heading =
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .mb_1()
                    .child(
                        div()
                            .flex_1()
                            .text_size(crate::typography::HEADING)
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
                            .border_1()
                            .border_color(transparent_black())
                            .focus(move |d| d.bg(c.selected).border_color(c.accent))
                            .on_click(cx.listener(|r, _, w, cx| r.quick_open(w, cx)))
                            .child(header::symbol("\u{e721}", 12., c.accent))
                            .child(crate::tr_format!(
                                "搜索全部 ({count})",
                                "Search all ({count})"
                            ))
                            .when(layout.show_keys, |d| {
                                d.child(div().text_color(c.muted).text_size(rems(11. / 16.)).child(
                                    self.prefs.shortcuts.display_primary(
                                        crate::shortcuts::ShortcutAction::QuickOpen,
                                    ),
                                ))
                            }),
                    );
            content = content.child(
                div().flex().flex_col().child(heading).children(
                    recent
                        .iter()
                        .take(layout.recent_count)
                        .enumerate()
                        .map(|(i, entry)| self.recent_row(i, entry, layout.show_keys, c, cx)),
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
                .gap(px(7.))
                .px(px(5.))
                .py(px(3.))
                .border_1()
                .border_color(transparent_black())
                .rounded(px(6.))
                .text_color(c.muted)
                .text_size(rems(12. / 16.))
                .focus(move |d| d.bg(c.selected).text_color(c.ink).border_color(c.accent))
                .hover(move |d| d.bg(c.selection_background(0.08)).text_color(c.ink))
                .child(header::symbol(icon, 13., c.muted))
                .child(SharedString::new_static(label))
                .when(
                    layout.show_keys && !key.is_empty() && key.chars().count() <= 14,
                    |d| d.child(div().text_size(rems(11. / 16.)).child(key)),
                )
        };
        let tools = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_1()
            .border_t_1()
            .border_color(c.line)
            .pt(px(if short { 3. } else { 8. }))
            .when(reopen, |d| {
                d.child(
                    shortcut(
                        "welcome-reopen",
                        "\u{e7a7}",
                        tr(if layout.show_keys {
                            "恢复刚关闭的标签"
                        } else {
                            "恢复标签"
                        }),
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
                        tr(if layout.show_keys {
                            "命令面板"
                        } else {
                            "命令"
                        }),
                        self.prefs.shortcuts.display_primary(
                            crate::shortcuts::ShortcutAction::ToggleCommandPalette,
                        ),
                    )
                    .on_click(cx.listener(|r, _, w, cx| r.open_palette(w, cx))),
                )
            })
            .child(
                shortcut(
                    "welcome-shortcuts",
                    "\u{e765}",
                    tr(
                        if !layout.show_keys && crate::i18n::language().is_english() {
                            "快捷键列表"
                        } else {
                            "快捷键"
                        },
                    ),
                    String::new(),
                )
                .on_click(cx.listener(|r, _, _, cx| {
                    r.open_settings(Some(crate::settings_ui::SHORTCUTS_SECTION), cx)
                })),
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
            .p(px(if short { 14. } else { 26. }))
            .bg(c.paper)
            .drag_over::<ExternalPaths>(move |d, _, _, _| d.bg(c.selection_background(0.09)))
            .child(content.child(tools).my_auto())
            .into_any_element()
    }

    fn recent_row(
        &self,
        index: usize,
        entry: &RecentFile,
        wide: bool,
        c: Colors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let path = entry.path.clone();
        let full_path = path.display().to_string();
        let position = entry.position.filter(|_| self.prefs.remember_position);
        let resume = index == 0 && position.is_some_and(|p| p.page > 0 || p.y > 0.01);
        let reveal = path.clone();
        div()
            .id(("welcome-file", index))
            .flex_none()
            .min_h(rems(3.25))
            .border_1()
            .border_color(transparent_black())
            .py(px(7.))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(10.))
            .tab_index(0)
            .cursor_pointer()
            .rounded(px(9.))
            .when(resume, |s| s.bg(c.selection_background(0.07)))
            .hover(move |s| s.bg(c.selection_background(0.10)).border_color(c.line))
            .focus(move |s| s.bg(c.selected).border_color(c.accent))
            .active(move |s| s.bg(c.selected))
            .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(full_path.clone(), c)).into())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(rems(2.))
                    .max_w(px(42.))
                    .max_h(px(42.))
                    .rounded(px(8.))
                    .bg(if resume { c.accent } else { c.panel })
                    .child(header::symbol(
                        if resume { "\u{e736}" } else { "\u{e8a5}" },
                        15.,
                        if resume { c.on_accent } else { c.muted },
                    )),
            )
            .child(file_details(&path, c.muted_on_selection()))
            .when(resume && wide, |d| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(rems(11. / 16.))
                        .text_color(c.accent_on_selection())
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr("继续阅读")),
                )
            })
            .when_some(position, |el, p| el.child(reading_progress(p, c)))
            .child(
                div()
                    .id(("welcome-reveal", index))
                    .tab_index(0)
                    .size(px(30.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .text_color(c.muted)
                    .hover(move |d| d.bg(c.paper).text_color(c.accent))
                    .border_1()
                    .border_color(transparent_black())
                    .focus(move |d| d.border_color(c.accent))
                    .tooltip(move |_, cx| {
                        cx.new(|_| tabs::HeaderTip(tr("在文件夹中显示").into(), c))
                            .into()
                    })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cx.reveal_path(&reveal);
                    })
                    .child(crate::icons::icon("\u{e838}", 13.)),
            )
            .on_click(cx.listener(move |r, _, w, cx| r.open(path.clone(), w, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{ReadingPosition, WelcomeLayout, progress};

    #[test]
    fn launcher_reserves_space_for_actions_at_large_text_sizes() {
        let standard = WelcomeLayout::new(1080., 760., 16.);
        assert!(!standard.compact && !standard.short && standard.show_keys);
        assert_eq!(standard.recent_count, 5);
        let narrow = WelcomeLayout::new(610., 510., 23.);
        assert!(narrow.compact && narrow.short && !narrow.show_keys);
        assert_eq!(narrow.recent_count, 2);
        assert_eq!(WelcomeLayout::new(550., 400., 26.).recent_count, 1);
    }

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
}
