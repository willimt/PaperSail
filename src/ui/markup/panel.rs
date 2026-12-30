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
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(crate::typography::LABEL)
            .text_color(c.muted)
            .child(title),
    )
}

fn single_line_preview(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for segment in text.split(['\r', '\n']) {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        for ch in segment.chars() {
            if ch == '\t' || ch.is_control() {
                out.push(' ');
            } else {
                out.push(ch);
            }
        }
    }
    out
}

struct SummaryTip(String, Colors);

impl Render for SummaryTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.1.tooltip().max_w(px(360.)).child(self.0.clone())
    }
}

fn tooltip_preview(text: &str) -> String {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let mut preview: String = chars.by_ref().take(600).collect();
    if chars.next().is_some() {
        preview.push('…');
    }
    preview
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
            .text_color(c.ink)
            .occlude();
        if !self.markup.panel {
            let mode = self.markup.mode?;
            let mut strip = row().p(px(4.)).child(
                row()
                    .px(px(5.))
                    .text_color(c.accent)
                    .child(crate::icons::icon(drawing_icon(mode), 13.))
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
                            if let Some(focus) = r.text_box_focus(cx) {
                                w.focus(&focus);
                            }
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
        let header = row()
            .h(px(40.))
            .px(px(10.))
            .flex_none()
            .border_b_1()
            .border_color(c.hairline())
            .child(
                div()
                    .px(px(6.))
                    .text_size(gpui::rems(13. / 16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.ink)
                    .child(tr("批注工具")),
            )
            .child(div().flex_1())
            .child(self.header_button(
                (
                    "open-annotations-sidebar",
                    "\u{e8fd}",
                    tr("在侧边栏打开批注列表"),
                ),
                Some(tr("批注列表")),
                false,
                c,
                |r, w, cx| {
                    r.show_annotations(cx);
                    w.focus(&r.focus);
                },
                cx,
            ))
            .child(self.header_button(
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
        let width = (w.rem_size() * 16.)
            .max(px(if crate::i18n::language().is_english() {
                392.
            } else {
                324.
            }))
            .min(w.viewport_size().width - px(16.));
        let body = div()
            .id("markup-scroll")
            .max_h((w.viewport_size().height - px(top + 50.)).max(px(72.)))
            .child(self.markup_tools(c, width, w, cx));
        Some(
            surface
                .w(width)
                .child(header)
                .on_mouse_down_out(cx.listener(|r, event: &MouseDownEvent, w, cx| {
                    if r.focus_mode || !r.anchors.markup.get().contains(&event.position) {
                        r.markup.close_panel();
                        w.focus(&r.focus);
                        cx.notify();
                    }
                }))
                .child(ScrollBar::auto_height(
                    "markup-scrollbar",
                    &self.markup.panel_scroll,
                    c.muted,
                    body,
                )),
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

    fn markup_tools(&self, c: Colors, width: Pixels, w: &Window, cx: &Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(12.)).p(px(14.));
        if !self.can_annotate {
            return body.child(
                div()
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(c.muted)
                    .child(tr("此文档的权限仅允许查看批注。")),
            );
        }
        let mut shapes = row().flex_wrap().gap(px(4.));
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
                    Some(tr("手写签名板")),
                    self.markup.pad,
                    c,
                    |r, w, cx| {
                        r.markup.pad = !r.markup.pad;
                        if r.markup.pad {
                            r.markup.panel_scroll.scroll_to_bottom();
                        }
                        w.focus(&r.focus);
                        cx.notify();
                    },
                    cx,
                )
                .flex_auto()
                .min_h(rems(1.3))
                .bg(if self.markup.pad { c.selected } else { c.panel }),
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
            // The canvas has no intrinsic width in this scrolling flex column.
            // Subtract both panel borders and the padding on each side.
            body = body.child(self.signature_pad(cx).w(width - px(30.))).child(
                row()
                    .flex_wrap()
                    .gap(px(6.))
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

    pub(in crate::ui) fn annotations_list(
        &self,
        c: Colors,
        width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let rows = Arc::new(self.summary_rows());
        let available = width - 17.; // Sidebar padding and divider.
        let mut medium = font(self.prefs.ui_font.clone());
        medium.weight = FontWeight::MEDIUM;
        let measure = |text: &str, size: f32| {
            tabs::text_width(window, &medium, window.rem_size() * (size / 16.), text).ceil()
        };
        let actions = [
            ("sum-all", tr("全部")),
            ("sum-marks", tr("标记")),
            ("sum-notes", tr("便签")),
            ("sum-graphics", tr("图文")),
        ];
        // Keep short and long translations on one row when possible. At large
        // sizes a two-by-two layout lets both languages retain whole labels.
        let stacked = actions
            .iter()
            .map(|(_, label)| measure(label, 11.) + 8.)
            .sum::<f32>()
            + 10.
            > available;
        let mut filters = row()
            .w_full()
            .flex_none()
            .flex_wrap()
            .p(px(2.))
            .gap(px(2.))
            .bg(c.canvas)
            .rounded(px(7.));
        for (i, (id, label)) in actions.into_iter().enumerate() {
            let active = self.markup.filter == i as u8;
            filters = filters.child(
                self.button(
                    id,
                    label,
                    c,
                    active,
                    move |r, _, cx| {
                        r.markup.filter = i as u8;
                        r.markup
                            .summary_scroll
                            .scroll_to_item(0, ScrollStrategy::Top);
                        cx.notify();
                    },
                    cx,
                )
                .flex_grow()
                .when(stacked, |s| s.w(relative(0.48)))
                .px(px(3.))
                .h(px(24.).max(window.rem_size() + px(2.)))
                .rounded(px(5.))
                .text_size(gpui::rems(11. / 16.))
                .when(active, |s| {
                    s.bg(c.paper)
                        .border_1()
                        .border_color(c.line.opacity(0.55))
                        .shadow_sm()
                        .text_color(c.ink)
                        .font_weight(FontWeight::MEDIUM)
                }),
            );
        }

        let content: AnyElement = if let Some(error) = &self.markup.summary_error {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(6.))
                .child(
                    div()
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
                ))
                .into_any_element()
        } else if rows.is_empty() {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .px_4()
                .text_center()
                .child(crate::icons::icon_colored(
                    "\u{e70f}",
                    20.,
                    c.muted.opacity(0.45),
                ))
                .child(
                    div()
                        .text_size(gpui::rems(12. / 16.))
                        .text_color(c.muted)
                        .child(if self.markup.loading {
                            tr("正在读取…")
                        } else {
                            tr("没有匹配的批注")
                        }),
                )
                .into_any_element()
        } else {
            let list_rows = Arc::clone(&rows);
            let list = uniform_list(
                "annotations-list",
                rows.len(),
                cx.processor(move |_r, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|i| list_rows.get(i).map(|entry| (i, entry)))
                        .map(|(i, entry)| {
                            let page = entry.page;
                            let y = entry.y;
                            let tip = tooltip_preview(&entry.export_text());
                            let preview = if entry.text.trim().is_empty()
                                || entry.text.trim() == entry.label
                            {
                                tr(entry.label).to_owned()
                            } else {
                                single_line_preview(&entry.text)
                            };
                            let (glyph, icon_color) = match entry.group {
                                1 => ("\u{e7e6}", c.accent),
                                2 => ("\u{e70b}", c.accent),
                                _ => ("\u{e70f}", c.muted),
                            };
                            row()
                                .id(("summary-item", i))
                                .tab_index(0)
                                .gap(px(7.))
                                .w_full()
                                .h(px(32.))
                                .min_h(rems(1.55))
                                .border_1()
                                .border_color(transparent_black())
                                .px(px(6.))
                                .overflow_hidden()
                                .cursor_pointer()
                                .rounded(px(6.))
                                .hover(move |s| s.bg(c.muted.opacity(0.08)))
                                .focus(move |s| s.bg(c.selected).border_color(c.accent))
                                .tooltip(move |_, cx| cx.new(|_| SummaryTip(tip.clone(), c)).into())
                                .child(crate::icons::icon_colored(glyph, 11., icon_color))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .child(file_labels::excerpt(preview, 12.)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .whitespace_nowrap()
                                        .text_size(gpui::rems(11. / 16.))
                                        .text_color(c.muted)
                                        .child(crate::tr_format!("第 {} 页", "Page {}", page + 1)),
                                )
                                .on_click(cx.listener(move |r, _, w, cx| {
                                    r.finish_sidebar_jump(w);
                                    r.go_to_at(page, y, cx);
                                }))
                        })
                        .collect()
                }),
            );
            ScrollBar::list(
                "annotations-scrollbar",
                &self.markup.summary_scroll,
                c.muted,
                list,
            )
            .into_any_element()
        };

        let status = if self.markup.loading {
            crate::tr_format!(
                "正在读取  {} / {}",
                "Reading  {} / {}",
                self.markup.scanned,
                self.count
            )
        } else {
            crate::tr_format!("{} 条批注", "Annotations: {}", rows.len())
        };
        let show_export_label =
            measure(&status, 11.) + measure(tr("导出摘要"), 12.) + 50. <= available;
        let mut footer = row()
            .flex_none()
            .py(px(6.))
            .border_t_1()
            .border_color(c.hairline())
            .child(
                div()
                    .text_size(gpui::rems(11. / 16.))
                    .text_color(c.muted)
                    .child(status),
            )
            .child(div().flex_1());
        if self.markup.scanned == self.count && !rows.is_empty() {
            footer = footer.child(self.header_button(
                ("summary-save", "\u{e74e}", tr("导出当前列表为文本")),
                show_export_label.then(|| tr("导出摘要")),
                false,
                c,
                |r, _, cx| r.export_summary(cx),
                cx,
            ));
        }

        div()
            .w_full()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .pt(px(2.))
            .gap(px(6.))
            .child(filters)
            .child(content)
            .child(footer)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{single_line_preview, tooltip_preview};

    #[test]
    fn single_line_preview_keeps_single_line_intact() {
        assert_eq!(single_line_preview("便签  单行内容"), "便签  单行内容");
    }

    #[test]
    fn single_line_preview_collapses_newlines_and_blank_lines() {
        let input = "便签  1. 全局禁用中断 (DINT 或 SETC INTM)\r\n2. 清除该中断的 PIEIER 位。\n\n3. 等待 5 个周期\r4. 清除 CPU IFR 位。";
        assert_eq!(
            single_line_preview(input),
            "便签  1. 全局禁用中断 (DINT 或 SETC INTM) 2. 清除该中断的 PIEIER 位。 3. 等待 5 个周期 4. 清除 CPU IFR 位。"
        );
    }

    #[test]
    fn single_line_preview_normalizes_tabs_and_controls() {
        let input = "\t第一行\t项\x07\n  \n\t第二行";
        assert_eq!(single_line_preview(input), "第一行 项  第二行");
    }

    #[test]
    fn tooltip_preview_trims_and_caps_long_text() {
        assert_eq!(tooltip_preview("  多行\n内容  "), "多行\n内容");
        let long = "a".repeat(605);
        let truncated = tooltip_preview(&long);
        assert_eq!(truncated.chars().count(), 601);
        assert!(truncated.ends_with('…'));
    }
}
