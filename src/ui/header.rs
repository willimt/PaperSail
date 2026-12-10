use super::{Colors, Reader, tabs::HeaderTip, window_chrome};
use crate::i18n::tr;
use crate::shortcuts::ShortcutAction;
use gpui::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

pub(super) const HEIGHT: f32 = 34.;

pub(super) fn symbol(glyph: &'static str, size: f32, color: Hsla) -> Div {
    div()
        .flex_none()
        .font_family("Segoe MDL2 Assets")
        .text_size(gpui::rems(size / 16.))
        .text_color(color)
        .child(glyph)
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
    div().flex_none().w(px(1.)).h(px(14.)).mx(px(3.)).bg(c.line)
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
            .h(px(26.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .text_color(if active { c.accent } else { c.muted })
            .when(active, |d| d.bg(c.selection_background(0.13)))
            .tab_index(0)
            .focus(move |d| d.border_color(c.accent))
            .hover(move |d| {
                if active {
                    d.bg(c.selection_background(0.18))
                } else {
                    d.bg(c.muted.opacity(0.12)).text_color(c.ink)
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
            .child(
                div()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(gpui::rems(13. / 16.))
                    .child(glyph),
            )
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
            .w(px(25.))
            .h(px(24.))
            .font_family("Segoe MDL2 Assets")
            .text_size(gpui::rems(10. / 16.))
            .child(SharedString::new_static(glyph))
        };
        div()
            .flex()
            .items_center()
            .flex_none()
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
                .w(px(44.))
                .h(px(24.))
                .text_size(gpui::rems(12. / 16.))
                .text_color(c.ink)
                .child(format!("{}%", self.percent())),
            )
            .child(step(
                "plus",
                "\u{e710}",
                self.prefs
                    .shortcuts
                    .format_tip("放大", "Zoom in", ShortcutAction::ZoomIn),
                25,
            ))
    }

    pub(super) fn sidebar_header_width(&self, window: &Window) -> f32 {
        let width = f32::from(window.viewport_size().width);
        if width >= 820. && self.count > 0 && (self.pages_open || self.search.results_open) {
            self.sidebar_width(window)
        } else {
            0.
        }
    }

    pub(super) fn sidebar_header(&self, c: Colors, width: f32) -> Div {
        if width <= 0. {
            return div().flex_none();
        }
        div()
            .flex()
            .flex_none()
            .w(px(width))
            .h_full()
            .items_center()
            .pl(px(12.))
            .border_r_1()
            .border_b_1()
            .border_color(c.line)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(c.muted)
                    .child(tr("文档导航")),
            )
    }

    pub(super) fn title_bar(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
        let mut left = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .pl(px(5.))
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
                    self.palette.open,
                    c,
                    Self::open_palette,
                    cx,
                ),
            ))
            .child(img(self.icon.clone()).size(px(15.)).mx(px(6.)).flex_none())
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
                None,
                false,
                c,
                |r, w, cx| r.pick(w, cx),
                cx,
            ));
        if !self.session.recent.is_empty() {
            left = left.child(anchored_button(
                self.anchors.recent.clone(),
                self.header_button(
                    ("recent", "\u{e81c}", tr("最近打开的文档")),
                    None,
                    self.recent_open,
                    c,
                    Self::toggle_recent,
                    cx,
                ),
            ));
        }
        let mut actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .pr(px(8.));
        if self.count > 0 {
            actions = actions
                .child(anchored_button(
                    self.anchors.reading_mode.clone(),
                    self.header_button(
                        ("reading-modes", "\u{e8f1}", tr("阅读模式")),
                        None,
                        self.reading_mode_cursor.is_some(),
                        c,
                        Self::toggle_reading_modes,
                        cx,
                    ),
                ))
                .child(self.header_button(
                    (
                        "pin-reference",
                        "\u{e718}",
                        if self.reference.is_some() {
                            tr("关闭参考页")
                        } else {
                            tr("固定当前页为参考页")
                        },
                    ),
                    None,
                    self.reference.is_some(),
                    c,
                    Self::toggle_reference,
                    cx,
                ))
                .child(divider(c))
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
                .child(divider(c))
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
                .child(divider(c));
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
            .border_color(c.line)
            .child(left)
            .child(window_chrome::drag_region())
            .child(actions)
            .child(window_chrome::caption_controls(c, window, cx))
    }
}
