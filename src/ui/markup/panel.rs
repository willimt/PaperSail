use super::*;
use crate::i18n::tr;

fn drawing_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Ink => "\u{e76d}",
        Kind::Rectangle => "\u{e739}",
        Kind::Ellipse => "\u{ea3a}",
        Kind::Arrow => "\u{e72a}",
        Kind::Text => "\u{e8d2}",
        Kind::Signature => "\u{edfb}",
        Kind::Stamp => "\u{eb9f}",
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(4.)).min_w_0()
}

fn section(title: &'static str, c: Colors) -> Div {
    div().flex().flex_col().gap(px(6.)).child(
        div()
            .text_size(gpui::rems(11. / 16.))
            .text_color(c.muted)
            .child(title),
    )
}

impl Reader {
    pub(in crate::ui) fn markup_panel(
        &self,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !self.markup.panel && self.markup.mode.is_none() {
            return None;
        }
        let inset = self.reference_toolbar_height(w) + 6.;
        let top = self.content_top() + inset;
        let surface = c
            .popup()
            .absolute()
            .right(px(8.))
            .top(px(top))
            .flex()
            .flex_col()
            .shadow_md()
            .text_color(c.ink)
            .occlude();
        if !self.markup.panel {
            let mode = self.markup.mode?;
            let mut strip = row().p(px(4.)).child(
                row()
                    .px(px(5.))
                    .text_color(c.accent)
                    .child(
                        div()
                            .font_family("Segoe MDL2 Assets")
                            .child(drawing_icon(mode)),
                    )
                    .child(
                        div()
                            .text_size(gpui::rems(12. / 16.))
                            .child(tr(mode.label())),
                    ),
            );
            if !matches!(mode, Kind::Stamp | Kind::Text) {
                strip = strip.child(self.pen_style(c, cx));
            }
            strip = strip
                .child(div().ml(px(3.)).h(px(16.)).w(px(1.)).bg(c.line))
                .child(self.header_button(
                    ("finish-drawing", "\u{e73e}", tr("结束绘制（Esc）")),
                    Some(tr("完成")),
                    false,
                    c,
                    |r, w, cx| {
                        if !r.commit_text_box(cx) {
                            return;
                        }
                        r.stop_drawing();
                        w.focus(&r.focus);
                        cx.notify();
                    },
                    cx,
                ));
            return Some(surface.child(strip));
        }
        let mut tabs = row()
            .h(px(39.))
            .px(px(8.))
            .flex_none()
            .border_b_1()
            .border_color(c.line);
        for (id, label, summary) in [
            ("markup-tools-tab", tr("批注工具"), false),
            ("summary-tab", tr("批注列表"), true),
        ] {
            let active = self.markup.summary == summary;
            tabs = tabs.child(
                div()
                    .id(id)
                    .tab_index(0)
                    .h_full()
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .text_size(gpui::rems(13. / 16.))
                    .text_color(if active { c.ink } else { c.muted })
                    .border_b_2()
                    .border_color(if active {
                        c.accent
                    } else {
                        transparent_black()
                    })
                    .hover(move |s| s.text_color(c.ink))
                    .focus(move |s| s.bg(c.canvas))
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(move |r, _, w, cx| {
                        r.markup.summary = summary;
                        if summary {
                            r.load_summary(cx);
                        }
                        w.focus(&r.focus);
                        cx.notify();
                    })),
            );
        }
        tabs = tabs.child(div().flex_1()).child(self.header_button(
            ("close-ink-panel", "\u{e711}", tr("关闭批注工具（Esc）")),
            None,
            false,
            c,
            |r, w, cx| {
                r.markup.close_panel();
                w.focus(&r.focus);
                cx.notify();
            },
            cx,
        ));
        // Exclude the header, borders and bottom margin from the scrollable area.
        let limit =
            (w.viewport_size().height - px(self.chrome_height() + inset + 49.)).max(px(72.));
        let body = if self.markup.summary {
            self.summary_body(c, limit, cx)
        } else {
            div()
                .id("markup-scroll")
                .max_h(limit)
                .overflow_y_scroll()
                .child(self.markup_tools(c, w, cx))
        };
        Some(
            surface
                .w(px(if crate::i18n::language().is_english() {
                    392.
                } else {
                    324.
                })
                .min(w.viewport_size().width - px(16.)))
                .child(tabs)
                .on_mouse_down_out(cx.listener(|r, event: &MouseDownEvent, w, cx| {
                    if r.focus_mode || !r.anchors.markup.get().contains(&event.position) {
                        r.markup.close_panel();
                        w.focus(&r.focus);
                        cx.notify();
                    }
                }))
                .child(body),
        )
    }

    fn pen_style(&self, c: Colors, cx: &Context<Self>) -> Div {
        let mut styles = row().gap(px(2.));
        for (i, [r, g, b]) in INKS.into_iter().enumerate() {
            let selected = self.prefs.pen_color == i;
            let label = [tr("墨黑"), tr("朱红"), tr("靛蓝"), tr("松绿")][i];
            styles = styles.child(
                div()
                    .id(("ink-color", i))
                    .tab_index(0)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(23.))
                    .rounded_full()
                    .border_1()
                    .border_color(if selected {
                        c.accent
                    } else {
                        transparent_black()
                    })
                    .hover(move |s| s.bg(c.canvas))
                    .focus(move |s| s.bg(c.canvas).border_color(c.accent))
                    .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(label.into(), c)).into())
                    .child(
                        div()
                            .size(px(15.))
                            .rounded_full()
                            .bg(rgb(u32::from_be_bytes([0, r, g, b])))
                            .border_1()
                            .border_color(c.ink.opacity(0.20)),
                    )
                    .on_click(
                        cx.listener(move |r, _, _, cx| r.set_preference(cx, |p| p.pen_color = i)),
                    ),
            );
        }
        let mut weights = row()
            .gap(px(1.))
            .ml(px(4.))
            .p(px(2.))
            .rounded_sm()
            .bg(c.panel);
        for (id, thick, label, height) in [
            ("thin-pen", false, tr("细线 · 1.4 pt"), 1.4),
            ("thick-pen", true, tr("粗线 · 2.8 pt"), 2.8),
        ] {
            weights = weights.child(
                div()
                    .id(id)
                    .tab_index(0)
                    .w(px(26.))
                    .h(px(20.))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .border_1()
                    .border_color(transparent_black())
                    .when(self.prefs.thick_pen == thick, |s| {
                        s.bg(c.paper).border_color(c.line)
                    })
                    .hover(move |s| s.bg(c.canvas))
                    .focus(move |s| s.border_color(c.accent))
                    .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(label.into(), c)).into())
                    .child(div().w(px(14.)).h(px(height)).bg(c.ink).rounded_full())
                    .on_click(cx.listener(move |r, _, _, cx| {
                        r.set_preference(cx, |p| p.thick_pen = thick)
                    })),
            );
        }
        styles.child(weights)
    }

    fn markup_tools(&self, c: Colors, w: &Window, cx: &Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(12.)).p(px(12.));
        if !self.can_annotate {
            return body.child(
                div()
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(c.muted)
                    .child(tr("此文档的权限仅允许查看批注。")),
            );
        }
        let mut shapes = row().flex_wrap().gap(px(3.));
        for (id, kind) in [
            ("draw-ink", Kind::Ink),
            ("draw-rect", Kind::Rectangle),
            ("draw-ellipse", Kind::Ellipse),
            ("draw-arrow", Kind::Arrow),
        ] {
            shapes = shapes.child(
                self.header_button(
                    (id, drawing_icon(kind), tr(kind.label())),
                    Some(tr(kind.label())),
                    false,
                    c,
                    move |r, w, cx| r.select_draw(kind, w, cx),
                    cx,
                )
                .flex_auto()
                .when(w.rem_size() > px(18.), |d| d.min_w(relative(0.45)))
                .h(px(30.))
                .min_h(rems(1.3))
                .bg(c.panel),
            );
        }
        body = body.child(section(tr("绘图"), c).child(shapes)).child(
            row()
                .justify_between()
                .child(
                    div()
                        .text_size(gpui::rems(12. / 16.))
                        .text_color(c.muted)
                        .child(tr("笔触")),
                )
                .child(self.pen_style(c, cx)),
        );
        if self.has_selection() {
            let mut formats = row().flex_wrap();
            for (id, glyph, label, style) in [
                (
                    "line-highlight",
                    "\u{e7e6}",
                    tr("高亮"),
                    TextStyle::Highlight,
                ),
                (
                    "line-underline",
                    "\u{e8dc}",
                    tr("下划线"),
                    TextStyle::Underline,
                ),
                ("line-strike", "\u{ede0}", tr("删除线"), TextStyle::Strike),
            ] {
                formats = formats.child(
                    self.header_button(
                        (id, glyph, label),
                        Some(label),
                        false,
                        c,
                        move |r, w, cx| {
                            r.mark_selection_with(style, cx);
                            r.markup.close_panel();
                            w.focus(&r.focus);
                            cx.notify();
                        },
                        cx,
                    )
                    .flex_auto()
                    .min_h(rems(1.3)),
                );
            }
            body = body.child(section(tr("所选文字"), c).child(formats));
        }
        let inserts = row()
            .flex_wrap()
            .child(
                self.header_button(
                    ("add-tool-note", "\u{e70b}", tr("在页面上添加便签")),
                    Some(tr("便签")),
                    false,
                    c,
                    Self::toggle_note_tool,
                    cx,
                )
                .flex_auto()
                .min_h(rems(1.3))
                .bg(c.panel),
            )
            .child(
                self.header_button(
                    ("free-text", drawing_icon(Kind::Text), tr("插入文本框")),
                    Some(tr("文本框")),
                    self.markup.mode == Some(Kind::Text),
                    c,
                    Self::select_text_box_tool,
                    cx,
                )
                .flex_auto()
                .min_h(rems(1.3))
                .bg(c.panel),
            );
        body = body
            .child(div().h(px(1.)).bg(c.line))
            .child(section(tr("插入"), c).child(inserts));
        let signatures = row()
            .flex_wrap()
            .child(
                self.header_button(
                    ("draw-sign", drawing_icon(Kind::Signature), tr("手写签名")),
                    Some(tr("手写签名")),
                    self.markup.pad,
                    c,
                    |r, w, cx| {
                        r.markup.pad = !r.markup.pad;
                        w.focus(&r.focus);
                        cx.notify();
                    },
                    cx,
                )
                .flex_auto()
                .min_h(rems(1.3))
                .bg(c.panel),
            )
            .child(
                self.header_button(
                    (
                        "import-sign",
                        drawing_icon(Kind::Stamp),
                        tr("导入 PNG 或 JPEG 签名"),
                    ),
                    Some(tr("图片签名")),
                    false,
                    c,
                    Self::import_stamp,
                    cx,
                )
                .flex_auto()
                .min_h(rems(1.3))
                .bg(c.panel),
            );
        body = body.child(section(tr("签名"), c).child(signatures));
        if self.markup.pad {
            body = body.child(self.signature_pad(cx)).child(
                row()
                    .flex_wrap()
                    .gap(px(2.))
                    .child(
                        self.button(
                            "sign-clear",
                            tr("清空"),
                            c,
                            false,
                            |r, _, cx| r.clear_signature_pad(cx),
                            cx,
                        )
                        .px(px(5.)),
                    )
                    .child(
                        self.button(
                            "sign-store",
                            tr("存为常用"),
                            c,
                            false,
                            |r, _, cx| r.store_signature(cx),
                            cx,
                        )
                        .px(px(5.)),
                    )
                    .child(
                        self.button(
                            "sign-load",
                            tr("使用常用"),
                            c,
                            false,
                            Self::load_signature,
                            cx,
                        )
                        .px(px(5.)),
                    )
                    .child(div().flex_1())
                    .child(
                        self.button(
                            "sign-place",
                            tr("放置签名"),
                            c,
                            true,
                            Self::use_signature,
                            cx,
                        )
                        .px(px(7.)),
                    ),
            );
        }
        body
    }

    fn summary_body(&self, c: Colors, limit: Pixels, cx: &Context<Self>) -> Stateful<Div> {
        let rows = self.summary_rows();
        let pages = rows.len().div_ceil(64);
        let index = self.markup.summary_page.min(pages.saturating_sub(1));
        let mut filters = row().flex_none().p(px(3.)).bg(c.panel).rounded_md();
        for (i, (id, label)) in [
            ("sum-all", tr("全部")),
            ("sum-marks", tr("标记")),
            ("sum-notes", tr("便签")),
            ("sum-graphics", tr("图文")),
        ]
        .into_iter()
        .enumerate()
        {
            let active = self.markup.filter == i as u8;
            filters = filters.child(
                self.button(
                    id,
                    label,
                    c,
                    active,
                    move |r, _, cx| {
                        r.markup.filter = i as u8;
                        r.markup.summary_page = 0;
                        cx.notify();
                    },
                    cx,
                )
                .flex_auto()
                .px(px(4.))
                .h(px(24.))
                .min_h(rems(1.3))
                .when(active, |s| s.bg(c.paper)),
            );
        }
        // On very short windows allow the entire panel to scroll. Otherwise
        // keep filters, pagination and export visible while reading the list.
        let pin = limit >= px(160.);
        let mut body = div()
            .id(("summary-rows", index * 4 + usize::from(self.markup.filter)))
            .flex()
            .flex_col()
            .gap(px(4.))
            .when(pin, |list| list.min_h_0().overflow_y_scroll())
            .when(!pin, |list| list.flex_none());
        if let Some(error) = &self.markup.summary_error {
            body = body
                .child(
                    div()
                        .p(px(6.))
                        .text_size(gpui::rems(12. / 16.))
                        .text_color(c.muted)
                        .child(error.clone()),
                )
                .child(self.button(
                    "summary-retry",
                    tr("重试"),
                    c,
                    false,
                    |r, _, cx| {
                        r.load_summary(cx);
                        cx.notify();
                    },
                    cx,
                ));
        } else if rows.is_empty() && !self.markup.loading {
            body = body.child(
                div()
                    .py(px(18.))
                    .text_size(gpui::rems(12. / 16.))
                    .text_center()
                    .text_color(c.muted)
                    .child(tr("没有匹配的批注")),
            );
        }
        for (i, (page, text)) in rows.iter().enumerate().skip(index * 64).take(64) {
            let page = *page;
            body = body.child(
                row()
                    .id(("summary-item", i))
                    .tab_index(0)
                    .flex_none()
                    .h(px(27.))
                    .min_h(rems(1.3))
                    .px(px(6.))
                    .cursor_pointer()
                    .rounded_sm()
                    .hover(move |s| s.bg(c.panel))
                    .focus(move |s| s.bg(c.canvas))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .text_size(gpui::rems(12. / 16.))
                            .child(text.clone()),
                    )
                    .child(
                        div()
                            .text_size(gpui::rems(11. / 16.))
                            .text_color(c.muted)
                            .child(crate::tr_format!("第 {} 页", "Page {}", page + 1)),
                    )
                    .on_click(cx.listener(move |r, _, w, cx| {
                        r.markup.close_panel();
                        r.go_to(page, cx);
                        w.focus(&r.focus);
                        cx.notify();
                    })),
            );
        }
        let mut footer = row()
            .flex_none()
            .pt(px(6.))
            .border_t_1()
            .border_color(c.line);
        if pages > 1 {
            if index > 0 {
                footer = footer.child(self.header_button(
                    ("summary-prev", "\u{e76b}", tr("上一组")),
                    None,
                    false,
                    c,
                    move |r, _, cx| {
                        r.markup.summary_page = index - 1;
                        cx.notify();
                    },
                    cx,
                ));
            }
            footer = footer.child(format!("{}/{}", index + 1, pages));
            if index + 1 < pages {
                footer = footer.child(self.header_button(
                    ("summary-next", "\u{e76c}", tr("下一组")),
                    None,
                    false,
                    c,
                    move |r, _, cx| {
                        r.markup.summary_page = index + 1;
                        cx.notify();
                    },
                    cx,
                ));
            }
        } else {
            let label = if self.markup.loading {
                crate::tr_format!(
                    "正在读取  {} / {}",
                    "Reading  {} / {}",
                    self.markup.scanned,
                    self.count
                )
            } else {
                crate::tr_format!("{} 条批注", "Annotations: {}", rows.len())
            };
            footer = footer.child(
                div()
                    .text_size(gpui::rems(11. / 16.))
                    .text_color(c.muted)
                    .child(label),
            );
        }
        footer = footer.child(div().flex_1());
        if self.markup.scanned == self.count && !rows.is_empty() {
            footer = footer.child(self.header_button(
                ("summary-save", "\u{e74e}", tr("导出当前列表为文本")),
                Some(tr("导出摘要")),
                false,
                c,
                |r, _, cx| r.export_summary(cx),
                cx,
            ));
        }
        div()
            .id("summary-scroll")
            .max_h(limit)
            .when(!pin, |d| d.overflow_y_scroll())
            .flex()
            .flex_col()
            .p(px(9.))
            .gap(px(4.))
            .child(filters)
            .child(body)
            .child(footer)
    }
}
