use super::*;
use crate::i18n::tr;

impl Reader {
    fn document_button(
        &self,
        id: &'static str,
        label: &'static str,
        c: Colors,
        f: fn(&mut Self, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.button(
            id,
            label,
            c,
            false,
            move |r, w, cx| {
                w.focus(&r.focus);
                f(r, w, cx);
            },
            cx,
        )
        .justify_start()
        .flex_none()
    }

    fn document_action(
        &self,
        (id, glyph, title): (&'static str, &'static str, &'static str),
        c: Colors,
        invoke: fn(&mut Self, &mut Window, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .tab_index(0)
            .flex_none()
            .h(px(31.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(6.))
            .focus(move |d| d.bg(c.selection_background(0.14)))
            .hover(move |d| d.bg(c.canvas))
            .cursor_pointer()
            .child(crate::icons::icon_colored(glyph, 13., c.muted))
            .child(div().flex_1().child(title))
            .child(
                div()
                    .text_size(gpui::rems(11. / 16.))
                    .text_color(c.muted)
                    .child("›"),
            )
            .on_click(cx.listener(move |r, _, w, cx| {
                // Subpages replace the clicked row; keep a live keyboard target.
                w.focus(&r.focus);
                invoke(r, w, cx);
            }))
    }

    fn document_actions(
        &self,
        body: Stateful<Div>,
        c: Colors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        body.child(self.document_action(
            ("tool-properties", "\u{e946}", tr("文档属性")),
            c,
            Self::show_properties,
            cx,
        ))
        .child(self.document_action(
            ("tool-organize", "\u{e8b7}", tr("整理页面")),
            c,
            Self::organize,
            cx,
        ))
        .child(self.document_action(
            ("tool-snapshot", "\u{e722}", tr("区域截图")),
            c,
            Self::start_snapshot,
            cx,
        ))
        .child(self.document_action(
            ("tool-markdown", "\u{e8a5}", tr("从 Markdown 生成 PDF…")),
            c,
            |r, _, cx| {
                r.dismiss_doc_tools();
                r.open_markdown(Vec::new(), cx);
            },
            cx,
        ))
        .child(self.document_action(
            ("tool-print", "\u{e749}", tr("打印")),
            c,
            |r, _, cx| {
                r.tools.panel = Panel::Print;
                cx.notify();
            },
            cx,
        ))
    }

    fn organize_page(
        &self,
        mut body: Stateful<Div>,
        c: Colors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let button = |id, label, f| self.document_button(id, label, c, f, cx);
        body = body
            .child(tr("输出页序"))
            .child(div().text_xs().text_color(c.muted).child(tr(
                "用逗号分隔页码或范围，如 3,1-2,6-4。省略的页将从副本中移除。",
            )));
        if let Some(input) = &self.tools.range {
            body = body.child(
                div()
                    .h(px(30.))
                    .px_2()
                    .rounded_sm()
                    .bg(c.panel)
                    .border_1()
                    .border_color(c.line)
                    .child(input.clone()),
            );
        }
        let mut rotation = div().flex().flex_wrap().gap_1();
        for (n, (id, label)) in [
            ("rotate-0", tr("原方向")),
            ("rotate-90", "90°"),
            ("rotate-180", "180°"),
            ("rotate-270", "270°"),
        ]
        .into_iter()
        .enumerate()
        {
            rotation = rotation.child(self.button(
                id,
                label,
                c,
                self.tools.rotation == n as i32,
                move |r, _, cx| {
                    r.tools.rotation = n as i32;
                    cx.notify();
                },
                cx,
            ));
        }
        body = body
            .child(div().text_xs().text_color(c.muted).child(tr("顺时针旋转")))
            .child(rotation);
        body = body.child(button(
            "page-append",
            tr("追加其他 PDF…"),
            Self::pick_append,
        ));
        for p in &self.tools.append {
            body = body.child(
                div().text_xs().child(
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ),
            );
        }
        if !self.tools.append.is_empty() {
            body = body.child(button(
                "clear-append",
                tr("清空追加列表"),
                |r, _, cx| {
                    r.tools.append.clear();
                    cx.notify();
                },
            ));
        }
        body = body
            .child(
                div()
                    .text_xs()
                    .text_color(c.muted)
                    .child(tr("整理结果另存为 PDF 副本。")),
            )
            .child(button(
                "save-organize",
                tr("保存整理副本…"),
                Self::save_organized_copy,
            ))
            .child(button(
                "split-per-page",
                tr("逐页拆分到目录…"),
                Self::split_pages,
            ));
        body
    }

    fn print_page(&self, mut body: Stateful<Div>, c: Colors, cx: &Context<Self>) -> Stateful<Div> {
        let mut scale = div().flex().gap_1();
        for (id, label, actual) in [
            ("print-fit", tr("适合纸张"), false),
            ("print-actual", tr("原始尺寸"), true),
        ] {
            scale = scale.child(self.button(
                id,
                label,
                c,
                self.tools.actual == actual,
                move |r, _, cx| {
                    r.tools.actual = actual;
                    cx.notify();
                },
                cx,
            ));
        }
        body = body
            .child(div().text_xs().text_color(c.muted).child(tr("页面缩放")))
            .child(scale)
            .child(
                self.button(
                    "print-annots",
                    if self.tools.hide_annots {
                        tr("□   打印批注")
                    } else {
                        tr("✓   打印批注")
                    },
                    c,
                    !self.tools.hide_annots,
                    |r, _, cx| {
                        r.tools.hide_annots = !r.tools.hide_annots;
                        cx.notify();
                    },
                    cx,
                )
                .justify_start(),
            )
            .child(self.button(
                "show-printer",
                tr("选择打印机…"),
                c,
                true,
                Self::print_document,
                cx,
            ));
        body
    }

    pub(in crate::ui) fn doc_tools_panel(
        &self,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if !self.tools.visible {
            return None;
        }
        let at_root = self.tools.panel == Panel::Actions;
        let bounds = window.viewport_size();
        let width = (f32::from(bounds.width) - 16.)
            .min(if at_root { 268. } else { 386. })
            .max(1.);
        let anchor = self.anchors.tools.get();
        let left = if self.focus_mode || anchor.size.width == px(0.) {
            f32::from(bounds.width) - width - 8.
        } else {
            f32::from(anchor.right()) - width
        }
        .clamp(8., (f32::from(bounds.width) - width - 8.).max(8.));
        let top = if self.focus_mode {
            self.title_bar_height() + 8.
        } else {
            f32::from(anchor.bottom()).max(header::HEIGHT) + 4.
        };
        let button = |id, label, f| self.document_button(id, label, c, f, cx);
        let mut body = div()
            .id("tools-scroll")
            .overflow_y_scroll()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(if at_root { 1. } else { 8. }))
            .p(px(if at_root { 5. } else { 12. }))
            .max_h(px((f32::from(bounds.height) - top - 112.).max(72.)));
        if self.tools.busy || self.saving_annotations() {
            body = body.child(tr("正在处理…"));
            if self.tools.task.is_some() {
                body = body.child(button(
                    "cancel-document-tool",
                    tr("取消操作"),
                    |r, _, cx| r.cancel_document_tool(cx),
                ));
            }
        } else {
            match self.tools.panel {
                Panel::Actions => {
                    body = self.document_actions(body, c, cx);
                }
                Panel::Properties => {
                    body = body.child(self.property_rows(c)).child(button(
                        "copy-document-path",
                        tr("复制文件路径"),
                        |r, _, cx| {
                            if let Some(path) = &r.path {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    path.display().to_string(),
                                ));
                                r.tools.status = tr("已复制文件路径").into();
                                cx.notify();
                            }
                        },
                    ));
                }
                Panel::Print => {
                    body = self.print_page(body, c, cx);
                }
                Panel::Organize => {
                    body = self.organize_page(body, c, cx);
                }
            }
        }
        let status = if self.tools.busy {
            ""
        } else {
            &self.tools.status
        };
        let title = match self.tools.panel {
            Panel::Actions => tr("文档工具"),
            Panel::Organize => tr("整理页面"),
            Panel::Properties => tr("文档属性"),
            Panel::Print => tr("打印"),
        };
        Some(
            c.popup()
                .absolute()
                .top(px(top))
                .left(px(left))
                .w(px(width))
                .text_size(gpui::rems(13. / 16.))
                .text_color(c.ink)
                .shadow_lg()
                .occlude()
                .flex()
                .flex_col()
                .on_mouse_down_out(cx.listener(|r, e: &MouseDownEvent, w, cx| {
                    if r.focus_mode || !r.anchors.tools.get().contains(&e.position) {
                        r.close_doc_tools(w, cx);
                    }
                }))
                .child(
                    div()
                        .h(px(38.))
                        .flex_none()
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_1()
                        .border_b_1()
                        .border_color(c.hairline())
                        .when(!at_root && !self.tools.busy, |d| {
                            d.child(self.header_button(
                                ("tools-back", "\u{e72b}", tr("返回文档工具")),
                                None,
                                false,
                                c,
                                Self::open_doc_tools,
                                cx,
                            ))
                        })
                        .child(
                            div()
                                .pl_1()
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(self.header_button(
                            ("close-doc-tools", "\u{e711}", tr("关闭（Esc）")),
                            None,
                            false,
                            c,
                            Self::close_doc_tools,
                            cx,
                        )),
                )
                .child(body)
                .when(!status.is_empty(), |d| {
                    d.child(
                        div()
                            .px_3()
                            .py_2()
                            .border_t_1()
                            .border_color(c.line)
                            .text_xs()
                            .text_color(c.muted)
                            .child(status.to_owned()),
                    )
                }),
        )
    }
}
