use super::{
    MarkdownWindow, ThemeColors, level_color, open_with_system_path, section_hdr, ui_button,
};
use crate::i18n::tr;
use crate::md2typst::{DiagnosticSeverity, StageKind};
use gpui::{Context, Div, div, prelude::*, px, rgb};

pub(super) fn render(win: &MarkdownWindow, c: ThemeColors, cx: &Context<MarkdownWindow>) -> Div {
    let mut root = div().flex().flex_col().gap(px(10.));

    let displayed_result = win
        .queue
        .get(win.selected)
        .and_then(|q| q.last_result.as_ref())
        .or(win.last_result.as_ref());
    if let Some(res) = displayed_result {
        let mut quick = div().flex().flex_wrap().gap(px(8.)).items_center();
        if let Some(pdf) = res.pdf_path.clone() {
            let dir = pdf.parent().map(|p| p.to_path_buf());
            quick = quick.child(
                ui_button("log-open-pdf", tr("在 PaperSail 打开 PDF"), true, c).on_click(
                    cx.listener(move |w, _, _, cx| {
                        w.reader
                            .update(cx, |r, cx| r.open_or_reload_pdf(pdf.clone(), cx));
                    }),
                ),
            );
            if let Some(out_dir) = dir {
                quick = quick.child(
                    ui_button("log-open-dir", tr("打开输出目录"), false, c).on_click(cx.listener(
                        move |_, _, _, cx| {
                            open_with_system_path(&out_dir, cx);
                        },
                    )),
                );
            }
        }
        if let Some(typ) = res.typ_path.clone() {
            quick = quick.child(
                ui_button("log-open-typ", tr("打开 .typ"), false, c).on_click(cx.listener(
                    move |_, _, _, cx| {
                        open_with_system_path(&typ, cx);
                    },
                )),
            );
        }
        root = root.child(quick);
    }

    root = root.child(section_hdr("日志与诊断", c));

    if win.logs.is_empty() {
        root = root.child(
            div()
                .p(px(12.))
                .rounded(px(5.))
                .border_1()
                .border_color(rgb(c.line))
                .bg(rgb(c.panel))
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(c.muted))
                .child(tr("暂无日志。点击下方「转换当前」或「全部转换」开始生成。")),
        );
    } else {
        let mut box_div = div()
            .p(px(10.))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(c.line))
            .bg(rgb(c.panel))
            .flex()
            .flex_col()
            .gap(px(4.));
        for evt in &win.logs {
            let stage = match evt.stage {
                StageKind::Inspect => "inspect",
                StageKind::Markdown => "markdown",
                StageKind::Mermaid => "mermaid",
                StageKind::Template => "template",
                StageKind::Typst => "typst",
                StageKind::Done => "done",
                StageKind::Error => "error",
            };
            box_div = box_div.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .text_size(gpui::rems(12. / 16.))
                    .child(
                        div()
                            .w(px(76.))
                            .flex_none()
                            .whitespace_nowrap()
                            .text_color(rgb(level_color(evt.level, c)))
                            .child(format!("[{stage}]")),
                    )
                    .child(div().flex_1().min_w_0().child(evt.message.clone())),
            );
        }
        root = root.child(box_div);
    }

    root = root.child(section_hdr("诊断信息", c));
    if win.diagnostics.is_empty() {
        root = root.child(
            div()
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(c.muted))
                .child(tr("暂无诊断告警。")),
        );
    } else {
        for diag in &win.diagnostics {
            let sev_color = match diag.severity {
                DiagnosticSeverity::Error => 0xc62828,
                DiagnosticSeverity::Warning => 0xb45309,
            };
            let sev_label = match diag.severity {
                DiagnosticSeverity::Error => "ERROR",
                DiagnosticSeverity::Warning => "WARN",
            };
            let loc = match (&diag.file, diag.line, diag.column) {
                (Some(f), Some(l), Some(col)) => Some(format!("{f}:{l}:{col}")),
                _ => None,
            };
            root = root.child(
                div()
                    .p(px(10.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(rgb(c.line))
                    .bg(rgb(c.panel))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .text_size(gpui::rems(12. / 16.))
                            .child(div().text_color(rgb(sev_color)).child(sev_label))
                            .child(div().flex_1().child(diag.message.clone())),
                    )
                    .when_some(loc, |d, loc_str| {
                        d.child(
                            div()
                                .text_size(gpui::rems(11. / 16.))
                                .text_color(rgb(c.muted))
                                .child(loc_str),
                        )
                    })
                    .when_some(diag.hint.clone(), |d, hint| {
                        d.child(
                            div()
                                .text_size(gpui::rems(11. / 16.))
                                .text_color(rgb(c.muted))
                                .child(format!("hint: {hint}")),
                        )
                    }),
            );
        }
    }

    root
}
