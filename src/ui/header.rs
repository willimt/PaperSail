use super::{Colors, Reader, TabRequest, reading_modes::ViewMenu, tabs::HeaderTip, window_chrome};
use crate::i18n::tr;
use crate::shortcuts::ShortcutAction;
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

pub(super) const HEIGHT: f32 = 38.;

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
        .h(px(14.))
        .mx(px(4.))
        .bg(c.line.opacity(0.55))
}

impl Reader {
    pub(super) fn header_control(
        &self,
        id: &'static str,
        tip: impl Into<String>,
        active: bool,
        c: Colors,
        click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tip = tip.into();
        div()
            .id(id)
            .h(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .text_color(if active { c.accent } else { c.muted })
            .when(active, |d| d.bg(c.selection_background(0.14)))
            .tab_index(0)
            .focus(move |d| d.border_color(c.accent))
            .hover(move |d| {
                if active {
                    d.bg(c.selection_background(0.20))
                } else {
                    d.bg(c.muted.opacity(0.10)).text_color(c.ink)
                }
            })
            .cursor_pointer()
            .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.clone(), c)).into())
            .on_click(cx.listener(move |r, event: &ClickEvent, w, cx| {
                if !event.is_keyboard() {
                    w.focus(&r.focus);
                }
                click(r, w, cx);
            }))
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
            .when(label.is_none(), |d| d.w(px(28.)))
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

    pub(super) fn zoom_control(&self, c: Colors, cx: &Context<Self>) -> Div {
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
            .bg(c.muted.opacity(0.08))
            .border_1()
            .border_color(c.line.opacity(0.45))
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
                .text_size(gpui::rems(12. / 16.))
                .text_color(c.ink)
                .child(format!("{}%", self.percent())),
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

    pub(super) fn sidebar_header(&self, c: Colors, width: f32, cx: &Context<Self>) -> Div {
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
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.muted)
                    .child(tr("文档导航")),
            )
            .when(width >= 180., |d| {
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
            .when(!open, |d| d.bg(c.muted.opacity(0.08)).text_color(c.ink))
            .child(crate::icons::icon(
                if open { "\u{e70e}" } else { "\u{e70d}" },
                10.,
            )),
        )
    }

    pub(super) fn title_bar(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
        let labels = window.viewport_size().width >= px(640.) + window.rem_size() * 14.;
        let sidebar_open = self.sidebar_visible(window);
        let mut left = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(3.))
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
            .child(img(self.icon.clone()).size(px(15.)).mx(px(4.)).flex_none())
            .when(self.count > 0, |bar| {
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
            .child(divider(c))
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
                labels.then(|| tr("打开 PDF")),
                false,
                c,
                |r, w, cx| r.pick(w, cx),
                cx,
            ));
        if self.document_tab || !self.session.recent.is_empty() {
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
            .gap(px(3.))
            .pr(px(8.));
        if self.count > 0 {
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
                .child(divider(c))
                .child(anchored_button(
                    self.anchors.markup.clone(),
                    self.header_button(
                        ("annotation-tools", "\u{e70f}", tr("批注工具与签名")),
                        labels.then(|| tr("批注")),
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
                        labels.then(|| tr("文档工具")),
                        self.doc_tools_visible(),
                        c,
                        Self::toggle_doc_tools,
                        cx,
                    ),
                ))
                .child(divider(c));
        }
        if let Some(hint) = crate::settings_ui::updates::header_hint(cx) {
            let (label, tip) = match hint {
                crate::settings_ui::updates::HeaderUpdateHint::Available { version } => (
                    format!("v{version}"),
                    crate::tr_format!(
                        "发现新版本 v{version}，点击查看更新说明",
                        "Version v{version} is available. Click to view release notes."
                    ),
                ),
                crate::settings_ui::updates::HeaderUpdateHint::Prepared { version } => (
                    tr("重启更新").to_owned(),
                    crate::tr_format!(
                        "新版本 v{version} 已准备就绪，点击前往重启",
                        "Version v{version} is ready. Click to restart."
                    ),
                ),
            };
            actions = actions.child(
                div()
                    .id("update-available-pill")
                    .h(px(22.))
                    .px(px(8.))
                    .mr(px(4.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .rounded(px(11.))
                    .bg(c.selection_background(0.14))
                    .text_color(c.accent)
                    .text_size(gpui::rems(11. / 16.))
                    .cursor_pointer()
                    .hover(move |d| d.bg(c.selection_background(0.22)))
                    .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.clone(), c)).into())
                    .on_click(cx.listener(|r, event: &ClickEvent, w, cx| {
                        if !event.is_keyboard() {
                            w.focus(&r.focus);
                        }
                        r.open_settings(Some(crate::settings_ui::UPDATES_SECTION), cx);
                    }))
                    .child(div().size(px(6.)).rounded_full().bg(c.accent))
                    .child(div().whitespace_nowrap().child(label)),
            );
        }
        actions =
            actions.child(self.header_button(
                (
                    "settings",
                    "\u{e713}",
                    self.prefs.shortcuts.format_tip(
                        "设置",
                        "Settings",
                        ShortcutAction::OpenSettings,
                    ),
                ),
                None,
                false,
                c,
                |r, _, cx| r.open_settings(None, cx),
                cx,
            ));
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
