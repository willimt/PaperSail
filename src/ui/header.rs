use super::{
    Colors, Reader, TabRequest,
    reading_modes::ViewMenu,
    tabs::{HeaderTip, text_width},
    window_chrome,
};
use crate::i18n::tr;
use crate::settings_ui::updates::{self, HeaderUpdateHint};
use crate::shortcuts::ShortcutAction;
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

pub(super) const HEIGHT: f32 = 38.;
const BUTTON: f32 = 28.;
const GAP: f32 = 4.;
const LOGO_WIDTH: f32 = 25.;
const TIGHT_GAP: f32 = 2.;
const DRAG_WIDTH: f32 = 40.;

struct TitleLayout {
    gap: f32,
    dividers: bool,
    logo: bool,
    update_icon: bool,
}

impl TitleLayout {
    fn new(width: f32, document: bool, recent: bool, update: bool) -> Self {
        // Menu, open, settings, optional quick open, sidebar and seven document tools.
        let buttons = 3. + if recent { 1. } else { 0. } + if document { 8. } else { 0. };
        let gaps = buttons - 2.; // one row on each side of the drag region
        let fixed = 6. + buttons * BUTTON + 8. + DRAG_WIDTH;
        let tight = fixed + gaps * TIGHT_GAP;
        let update_icon = update && tight + TIGHT_GAP + BUTTON <= width;
        let spaced = fixed + gaps * GAP + if update_icon { BUTTON + GAP } else { 0. };
        let divided = spaced + (9. + GAP) * if document { 3. } else { 1. };
        let branded = divided + LOGO_WIDTH + GAP;
        Self {
            gap: if width >= spaced { GAP } else { TIGHT_GAP },
            dividers: width >= divided,
            logo: width >= branded,
            update_icon,
        }
    }
}

fn update_message(hint: HeaderUpdateHint) -> (&'static str, String) {
    match hint {
        HeaderUpdateHint::Available { version } => (
            "\u{e72c}",
            crate::tr_format!(
                "发现新版本 v{version}，点击查看更新说明",
                "Version v{version} is available. Click to view release notes."
            ),
        ),
        HeaderUpdateHint::Prepared { version } => (
            "\u{e73e}",
            crate::tr_format!(
                "新版本 v{version} 已就绪，点击打开“更新与关于”",
                "Version v{version} is ready. Click to open Updates & About."
            ),
        ),
    }
}

pub(super) fn symbol(glyph: &'static str, size: f32, color: Hsla) -> Div {
    crate::icons::icon_colored(glyph, size, color)
}

fn anchored_button(bounds: Rc<Cell<Bounds<Pixels>>>, button: Stateful<Div>) -> Div {
    div()
        .flex_none()
        .on_children_prepainted(move |children, _, _| {
            if let Some(rect) = children.first() {
                bounds.set(*rect);
            }
        })
        .child(button)
}

pub(super) fn divider(c: Colors) -> Div {
    div()
        .flex_none()
        .w(px(1.))
        .h(px(16.))
        .mx(px(4.))
        .bg(c.line.opacity(0.85))
}

impl Reader {
    fn action_control(
        &self,
        id: &'static str,
        tip: impl Into<String>,
        c: Colors,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tip = tip.into();
        div()
            .id(id)
            .h(px(BUTTON))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .tab_index(0)
            .cursor_pointer()
            .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.clone(), c)).into())
            .on_click(cx.listener(move |r, event: &ClickEvent, w, cx| {
                if !event.is_keyboard() {
                    w.focus(&r.focus);
                }
                click(r, w, cx);
            }))
    }

    pub(super) fn header_control(
        &self,
        id: &'static str,
        tip: impl Into<String>,
        active: bool,
        c: Colors,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.action_control(id, tip, c, click, cx)
            .text_color(if active { c.accent } else { c.muted })
            .when(active, |d| d.bg(c.selected))
            .focus(move |d| d.border_color(c.accent))
            .active(move |d| d.bg(c.selected).text_color(c.accent).border_color(c.accent))
            .hover(move |d| {
                if active {
                    d.bg(c.selected).text_color(c.ink)
                } else {
                    d.bg(c.muted.opacity(0.10)).text_color(c.ink)
                }
            })
    }

    pub(super) fn primary_button(
        &self,
        (id, glyph, tip): (&'static str, &'static str, &'static str),
        label: &'static str,
        c: Colors,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.action_control(id, tip, c, click, cx)
            .bg(c.accent)
            .text_color(c.on_accent)
            .focus(move |d| d.border_color(c.on_accent))
            .hover(move |d| d.border_color(c.on_accent.opacity(0.6)))
            .px(px(9.))
            .gap(px(5.))
            .text_size(rems(12. / 16.))
            .whitespace_nowrap()
            .child(crate::icons::icon(glyph, 13.))
            .child(label)
    }

    pub(super) fn header_button(
        &self,
        (id, glyph, tip): (&'static str, &'static str, impl Into<String>),
        label: Option<&'static str>,
        active: bool,
        c: Colors,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.header_control(id, tip, active, c, click, cx)
            .gap(px(5.))
            .when(label.is_none(), |d| d.w(px(BUTTON)))
            .when(label.is_some(), |d| d.px(px(6.)))
            .child(crate::icons::icon(glyph, 13.))
            .when_some(label, |d, text| {
                d.child(
                    div()
                        .text_size(gpui::rems(12. / 16.))
                        .whitespace_nowrap()
                        .child(text),
                )
            })
    }

    pub(super) fn zoom_control(
        &self,
        c: Colors,
        narrow: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let label = format!("{}%", self.percent());
        let mut label_size = window.rem_size() * 0.75;
        if narrow {
            let width = text_width(
                window,
                &font(self.prefs.ui_font.clone()),
                label_size,
                &label,
            );
            let available = super::footer::ZOOM_LABEL_WIDTH - 8.;
            label_size *= (available / width.max(1.)).min(1.);
        }
        let step = |id, glyph, tip, delta| {
            self.header_control(
                id,
                tip,
                false,
                c,
                move |r, w, cx| r.resize_page(delta, w, cx),
                cx,
            )
            .w(px(22.))
            .h(px(20.))
            .rounded(px(5.))
            .child(crate::icons::icon(glyph, 10.))
        };
        div()
            .h(px(24.))
            .px(px(2.))
            .flex()
            .items_center()
            .flex_none()
            .rounded(px(7.))
            .bg(c.paper)
            .border_1()
            .border_color(c.line)
            .child(step(
                "minus",
                "\u{e738}",
                self.prefs
                    .shortcuts
                    .format_tip("缩小", "Zoom out", ShortcutAction::ZoomOut),
                -25,
            ))
            .child(
                self.header_control(
                    "zoom-percent",
                    self.prefs.shortcuts.format_tip(
                        "恢复 100%",
                        "Reset to 100%",
                        ShortcutAction::ResetZoom,
                    ),
                    false,
                    c,
                    |r, _, cx| r.reset_zoom(cx),
                    cx,
                )
                .min_w(px(42.))
                .px(px(3.))
                .h(px(20.))
                .rounded(px(5.))
                .whitespace_nowrap()
                .text_size(label_size)
                .text_color(c.ink)
                .child(label),
            )
            .child(anchored_button(
                self.anchors.zoom.clone(),
                self.header_control(
                    "zoom-menu",
                    tr("缩放选项"),
                    self.menu_open(ViewMenu::Zoom),
                    c,
                    |r, w, cx| r.toggle_view_menu(ViewMenu::Zoom, w, cx),
                    cx,
                )
                .w(px(18.))
                .h(px(20.))
                .rounded(px(5.))
                .child(crate::icons::icon("\u{e70e}", 9.)),
            ))
            .child(step(
                "plus",
                "\u{e710}",
                self.prefs
                    .shortcuts
                    .format_tip("放大", "Zoom in", ShortcutAction::ZoomIn),
                25,
            ))
    }

    pub(super) fn sidebar_header(
        &self,
        c: Colors,
        width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_none()
            .w(px(width))
            .h_full()
            .items_center()
            .pl(px(12.))
            .pr(px(6.))
            .gap(px(6.))
            .border_r_1()
            .border_color(c.hairline())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(gpui::rems(12. / 16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.ink)
                    .child(if self.search.results_open {
                        tr("查找结果")
                    } else if self.navigation_has_labels(width, window) {
                        tr("文档导航")
                    } else {
                        self.outline.tab.label()
                    }),
            )
            .when(self.search.results_open, |d| {
                d.child(self.header_button(
                    ("hide-find-results", "\u{e76b}", tr("收起查找结果")),
                    None,
                    false,
                    c,
                    Self::toggle_search_results,
                    cx,
                ))
            })
            .when(width >= 180. && !self.search.results_open, |d| {
                d.child(anchored_button(
                    self.anchors.chapters.clone(),
                    self.header_button(
                        (
                            "search-chapters",
                            "\u{e721}",
                            self.prefs.shortcuts.format_tip(
                                "搜索目录",
                                "Search outline",
                                ShortcutAction::SearchOutline,
                            ),
                        ),
                        None,
                        self.palette.mode == Some(super::commands::Mode::Chapters),
                        c,
                        Self::chapter_picker,
                        cx,
                    ),
                ))
            })
    }

    pub(super) fn tab_list_button(&self, open: bool, c: Colors, cx: &Context<Self>) -> Div {
        anchored_button(
            self.anchors.tab_list.clone(),
            self.header_control(
                "tab-list",
                tr("查看所有标签页"),
                open,
                c,
                |_, _, cx| cx.emit(TabRequest::ToggleTabList),
                cx,
            )
            .size(px(26.))
            .rounded(px(6.))
            .when(!open, |d| d.text_color(c.muted))
            .child(crate::icons::icon(
                if open { "\u{e70e}" } else { "\u{e70d}" },
                10.,
            )),
        )
    }

    pub(super) fn title_bar(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
        let document = self.count > 0;
        let recent = self.document_tab || !self.session.recent.is_empty();
        let update = updates::header_hint(cx).map(update_message);
        let traffic = window_chrome::traffic_light_width(window);
        let width = f32::from(window.viewport_size().width)
            - window_chrome::caption_width(window)
            - if traffic > 0. { traffic + GAP } else { 0. };
        let layout = TitleLayout::new(width, document, recent, update.is_some());
        let sidebar_open = self.sidebar_visible(window);
        let mut left = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(layout.gap))
            .pl(px(6.))
            .when_some(
                window_chrome::macos_traffic_light_spacer(window),
                |bar, spacer| bar.child(spacer),
            )
            .child(anchored_button(
                self.anchors.palette.clone(),
                self.header_button(
                    (
                        "workspace-menu",
                        "\u{e700}",
                        self.prefs.shortcuts.format_tip(
                            "命令面板",
                            "Command palette",
                            ShortcutAction::ToggleCommandPalette,
                        ),
                    ),
                    None,
                    self.palette.mode == Some(super::commands::Mode::Commands),
                    c,
                    Self::open_palette,
                    cx,
                ),
            ))
            .when(layout.logo, |bar| {
                bar.child(
                    img(self.icon.clone())
                        .size(px(LOGO_WIDTH - 8.))
                        .mx(px(4.))
                        .flex_none(),
                )
            })
            .when(document, |bar| {
                bar.child(self.header_button(
                    (
                        "pages",
                        "\u{e8a0}",
                        if sidebar_open {
                            self.prefs.shortcuts.format_tip(
                                "收起侧栏",
                                "Hide sidebar",
                                ShortcutAction::ToggleSidebar,
                            )
                        } else {
                            self.prefs.shortcuts.format_tip(
                                "展开文档导航侧栏",
                                "Show sidebar",
                                ShortcutAction::ToggleSidebar,
                            )
                        },
                    ),
                    None,
                    sidebar_open,
                    c,
                    Self::toggle_pages,
                    cx,
                ))
            })
            .when(layout.dividers, |bar| bar.child(divider(c)))
            .child(self.header_button(
                (
                    "open",
                    "\u{e8e5}",
                    self.prefs.shortcuts.format_tip(
                        "打开 PDF",
                        "Open PDF",
                        ShortcutAction::OpenPdf,
                    ),
                ),
                None,
                false,
                c,
                |r, w, cx| r.pick(w, cx),
                cx,
            ));
        if recent {
            left = left.child(anchored_button(
                self.anchors.recent.clone(),
                self.header_button(
                    (
                        "recent",
                        "\u{e81c}",
                        self.prefs.shortcuts.format_tip(
                            "快速打开文档",
                            "Quick open",
                            ShortcutAction::QuickOpen,
                        ),
                    ),
                    None,
                    self.palette.mode == Some(super::commands::Mode::Files),
                    c,
                    Self::quick_open,
                    cx,
                ),
            ));
        }
        let mut actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(layout.gap))
            .pr(px(8.));
        if document {
            actions = actions
                .child(anchored_button(
                    self.anchors.reading_mode.clone(),
                    self.header_button(
                        ("reading-modes", "\u{e8f1}", tr("阅读模式")),
                        None,
                        self.menu_open(ViewMenu::Reading),
                        c,
                        |r, w, cx| r.toggle_view_menu(ViewMenu::Reading, w, cx),
                        cx,
                    ),
                ))
                .child(self.header_button(
                    (
                        "pin-reference",
                        "\u{e718}",
                        if self.split.is_some() {
                            tr("关闭文档分栏")
                        } else if self.reference.is_some() {
                            tr("关闭参考页")
                        } else {
                            tr("固定当前页为参考页")
                        },
                    ),
                    None,
                    self.reference.is_some() || self.split.is_some(),
                    c,
                    Self::toggle_reference,
                    cx,
                ))
                .when(layout.dividers, |bar| bar.child(divider(c)))
                .child(anchored_button(
                    self.anchors.markup.clone(),
                    self.header_button(
                        ("annotation-tools", "\u{e70f}", tr("批注工具与签名")),
                        None,
                        self.markup_active(),
                        c,
                        |r, _, cx| r.toggle_markup(cx),
                        cx,
                    ),
                ))
                .child(self.header_button(
                    (
                        "add-note",
                        "\u{e70b}",
                        self.prefs.shortcuts.format_tip(
                            "添加便签",
                            "Add a note",
                            ShortcutAction::ToggleNoteMode,
                        ),
                    ),
                    None,
                    self.notes.placing,
                    c,
                    Self::toggle_note_tool,
                    cx,
                ))
                .child(self.header_button(
                    (
                        "snapshot",
                        "\u{e722}",
                        self.prefs.shortcuts.format_tip(
                            "区域截图与 OCR 翻译",
                            "Capture region, OCR & AI translate",
                            ShortcutAction::ToggleSnapshot,
                        ),
                    ),
                    None,
                    self.snapshot.is_some(),
                    c,
                    Self::toggle_snapshot,
                    cx,
                ))
                .child(
                    self.header_button(
                        (
                            "find",
                            "\u{e721}",
                            self.prefs
                                .shortcuts
                                .format_tip("查找", "Find", ShortcutAction::Find),
                        ),
                        None,
                        self.search.visible,
                        c,
                        |r, w, cx| {
                            if r.search.visible {
                                r.close_search(w, cx);
                            } else {
                                r.show_search(w, cx);
                            }
                        },
                        cx,
                    ),
                )
                .child(anchored_button(
                    self.anchors.tools.clone(),
                    self.header_button(
                        ("doc-tools", "\u{e90f}", tr("文档工具与属性")),
                        None,
                        self.doc_tools_visible(),
                        c,
                        Self::toggle_doc_tools,
                        cx,
                    ),
                ))
                .when(layout.dividers, |bar| bar.child(divider(c)));
        }
        let mut settings_tip =
            self.prefs
                .shortcuts
                .format_tip("设置", "Settings", ShortcutAction::OpenSettings);
        let folded = update.is_some() && !layout.update_icon;
        if let Some((glyph, tip)) = update {
            if folded {
                settings_tip.push_str(" · ");
                settings_tip.push_str(&tip);
            } else {
                actions = actions.child(self.header_button(
                    ("update-available", glyph, tip),
                    None,
                    true,
                    c,
                    |r, _, cx| r.open_settings(Some(crate::settings_ui::UPDATES_SECTION), cx),
                    cx,
                ));
            }
        }
        actions = actions.child(
            self.header_button(
                ("settings", "\u{e713}", settings_tip),
                None,
                false,
                c,
                move |r, _, cx| {
                    r.open_settings(folded.then_some(crate::settings_ui::UPDATES_SECTION), cx)
                },
                cx,
            )
            .when(folded, |button| {
                button.relative().child(
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .size(px(7.))
                        .rounded_full()
                        .border_1()
                        .border_color(c.chrome)
                        .bg(c.accent),
                )
            }),
        );
        div()
            .w_full()
            .h(px(HEIGHT))
            .flex()
            .flex_none()
            .items_center()
            .bg(if window.is_window_active() {
                c.chrome
            } else {
                c.panel
            })
            .border_b_1()
            .border_color(c.hairline())
            .child(left)
            .child(window_chrome::drag_region())
            .child(actions)
            .child(window_chrome::caption_controls(c, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{BUTTON, DRAG_WIDTH, GAP, TitleLayout};

    #[test]
    fn title_preserves_drag_region_with_every_tool_and_window_decoration() {
        for reserved in [138., 76. + GAP, 0.] {
            for width in 550..=1150 {
                for (document, recent) in [(true, true), (false, true), (false, false)] {
                    for update in [false, true] {
                        let available = width as f32 - reserved;
                        let layout = TitleLayout::new(available, document, recent, update);
                        let tools = if document {
                            12.
                        } else if recent {
                            4.
                        } else {
                            3.
                        };
                        let mut occupied = 6. + 8. + tools * BUTTON + (tools - 2.) * layout.gap;
                        if layout.dividers {
                            occupied += (if document { 3. } else { 1. }) * (9. + layout.gap);
                        }
                        if layout.logo {
                            occupied += super::LOGO_WIDTH + layout.gap;
                        }
                        if layout.update_icon {
                            assert!(update);
                            occupied += BUTTON + layout.gap;
                        }
                        assert!(available - occupied >= DRAG_WIDTH, "{width} - {reserved}");
                    }
                }
            }
        }
    }

    #[test]
    fn compact_title_folds_the_update_into_settings_and_restores_it_when_wide() {
        let layout = |width: f32, document| TitleLayout::new(width - 138., document, true, true);
        let small = layout(550., true);
        assert!(!small.update_icon && !small.logo && !small.dividers);
        assert!(layout(550., false).update_icon);
        assert!(layout(820., true).update_icon);
        let large = layout(1080., true);
        assert!(large.update_icon && large.logo && large.dividers);
    }
}
