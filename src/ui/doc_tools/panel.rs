use super::*;
use crate::i18n::tr;

type ToolHandler = fn(&mut Reader, &mut Window, &mut Context<Reader>);

// Size the popup from the same localized actions it renders.
const ACTIONS: [(&str, &str, &str, ToolHandler); 5] = [
    (
        "tool-properties",
        "\u{e946}",
        "文档属性",
        Reader::show_properties,
    ),
    ("tool-organize", "\u{e8b7}", "整理页面", Reader::organize),
    (
        "tool-snapshot",
        "\u{e722}",
        "区域截图",
        Reader::start_snapshot,
    ),
    (
        "tool-markdown",
        "\u{e8a5}",
        "从 Markdown 生成 PDF…",
        |r, _, cx| {
            r.dismiss_doc_tools();
            r.open_markdown(Vec::new(), cx);
        },
    ),
    ("tool-print", "\u{e749}", "打印", |r, _, cx| {
        r.tools.panel = Panel::Print;
        cx.notify();
    }),
];

// Reserve space for the leading icon, trailing chevron, gaps and scroll rail.
fn panel_width(view: f32, rem: f32, widest_action: Option<f32>) -> f32 {
    let desired = match widest_action {
        Some(text) => (text.ceil() + 96.).max(250.),
        None => (rem * 21.).clamp(386., 540.),
    };
    desired.min((view - 16.).max(1.))
}

impl Reader {
    fn document_button(
        &self,
        id: &'static str,
        label: &'static str,
        c: Colors,
        f: ToolHandler,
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
        invoke: ToolHandler,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .tab_index(0)
            .flex_none()
            .h(px(34.))
            .min_h(rems(1.45))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(6.))
            .border_1()
            .border_color(transparent_black())
            .focus(move |d| d.border_color(c.accent).bg(c.selected))
            .hover(move |d| d.bg(c.panel).text_color(c.accent))
            .active(move |d| d.bg(c.selected))
            .cursor_pointer()
            .child(crate::icons::icon_colored(glyph, 13., c.muted))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(crate::icons::icon_colored("\u{e76c}", 11., c.muted))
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
        body.children(ACTIONS.into_iter().map(|(id, icon, label, handler)| {
            self.document_action((id, icon, tr(label)), c, handler, cx)
        }))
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
        let mut scale = div().flex().flex_wrap().gap(px(4.));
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
        let widest = at_root.then(|| {
            let face = font(self.prefs.ui_font.clone());
            let size = window.rem_size() * crate::typography::BODY.0;
            ACTIONS
                .into_iter()
                .map(|(_, _, label, _)| tabs::text_width(window, &face, size, tr(label)))
                .fold(0., f32::max)
        });
        let width = panel_width(bounds.width.into(), window.rem_size().into(), widest);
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
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(if at_root { 2. } else { 10. }))
            .p(px(if at_root { 6. } else { 14. }))
            .max_h(px((f32::from(bounds.height) - top - 54.).max(72.)));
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
                        .h(px(40.))
                        .flex_none()
                        .px(px(8.))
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
                .child(ScrollBar::auto_height(
                    "tools-scrollbar",
                    &self.tools.scroll,
                    c.muted,
                    body.when(!status.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .pt(px(8.))
                                .border_t_1()
                                .border_color(c.hairline())
                                .text_size(crate::typography::LABEL)
                                .text_color(c.muted)
                                .child(status.to_owned()),
                        )
                    }),
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::panel_width;

    #[test]
    fn tools_keep_a_chevron_gutter_but_stay_inside_the_window() {
        assert_eq!(panel_width(1080., 16., Some(126.)), 250.);
        assert!(panel_width(550., 26., Some(208.)) >= 304.);
        for view in [550., 720., 1080.] {
            for text in [None, Some(400.), Some(1200.)] {
                assert!(panel_width(view, 26., text) <= view - 16.);
            }
        }
    }
}
