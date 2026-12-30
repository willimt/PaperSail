use super::{
    MarkdownWindow, ThemeColors, level_color, open_with_system_path, section_hdr, ui_button,
};
use crate::i18n::tr;
use crate::md2typst::{DiagnosticSeverity, EventLevel, StageEvent, StageKind};
use gpui::{ClipboardItem, Context, Div, div, prelude::*, px, rgb};
use std::fmt::Write;

fn stage_label(stage: StageKind) -> &'static str {
    match stage {
        StageKind::Inspect => "inspect",
        StageKind::Markdown => "markdown",
        StageKind::Mermaid => "mermaid",
        StageKind::Template => "template",
        StageKind::Typst => "typst",
        StageKind::Done => "done",
        StageKind::Cancelled => "cancelled",
        StageKind::Error => "error",
    }
}

fn log_text(events: &[StageEvent]) -> String {
    let mut text = String::new();
    let mut previous = None;
    for evt in events {
        if previous != Some(&evt.file_path) {
            previous = Some(&evt.file_path);
            let _ = writeln!(text, "{}", evt.file_path.display());
        }
        let _ = writeln!(
            text,
            "[{}] {:?}  {}",
            stage_label(evt.stage),
            evt.level,
            evt.message
        );
    }
    text
}

fn empty_log_hint(files: usize, converting: bool) -> &'static str {
    if converting {
        return "正在转换，日志将在这里显示。";
    }
    match files {
        0 => "添加 Markdown 文件并转换后，可在这里查看日志。",
        1 => "点击下方「转换当前」后，可在这里查看日志。",
        _ => "暂无日志。点击下方「转换当前」或「全部转换」开始生成。",
    }
}

pub(super) fn render(win: &MarkdownWindow, c: ThemeColors, cx: &Context<MarkdownWindow>) -> Div {
    let mut root = div().flex().flex_col().gap(px(10.));

    let displayed_result = win
        .queue
        .get(win.selected)
        .filter(|_| !win.batch.as_ref().is_some_and(|b| b.pending(win.selected)))
        .and_then(|q| q.last_result.as_ref());
    if let Some(res) = displayed_result {
        let mut quick = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .pt(px(12.));
        if let Some(pdf) = res.pdf_path.clone() {
            let dir = pdf.parent().map(|p| p.to_path_buf());
            quick = quick.child(
                ui_button("log-open-pdf", tr("在 PaperSail 打开 PDF"), true, c)
                    .tooltip(win.path_tip(&pdf))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        w.reader
                            .update(cx, |r, cx| r.open_or_reload_pdf(pdf.clone(), cx));
                    })),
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
        root = root.child(quick).child(section_hdr("当前文件诊断", c));
        root = diagnostics(root, &res.diagnostics, c);
    } else if !win.logs.is_empty() {
        root = root.child(
            div()
                .pt(px(12.))
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(c.muted))
                .child(tr("当前文件暂无转换结果。")),
        );
    }

    root =
        root.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(px(8.))
                .child(section_hdr("本次转换日志", c))
                .when(!win.logs.is_empty(), |d| {
                    d.child(ui_button("md-copy-log", tr("复制日志"), false, c).on_click(
                        cx.listener(|w, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(log_text(&w.logs)));
                            w.status_message = tr("转换日志已复制。").into();
                            cx.notify();
                        }),
                    ))
                }),
        );

    if win.logs.is_empty() {
        root = root.child(
            div()
                .p(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(c.line))
                .bg(rgb(c.panel))
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(c.muted))
                .flex()
                .items_center()
                .gap(px(12.))
                .line_height(gpui::relative(1.45))
                .child(crate::icons::icon_colored(
                    "\u{e8fd}",
                    16.,
                    rgb(c.muted).into(),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(tr(empty_log_hint(win.queue.len(), win.batch.is_some()))),
                ),
        );
    } else {
        let mut box_div = div()
            .p(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(c.line))
            .bg(rgb(c.panel))
            .flex()
            .flex_col()
            .gap(px(7.))
            .line_height(gpui::relative(1.4));
        let mut previous_path = None;
        for evt in &win.logs {
            if previous_path != Some(&evt.file_path) {
                previous_path = Some(&evt.file_path);
                box_div = box_div.child(
                    div()
                        .text_size(gpui::rems(12. / 16.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(c.accent))
                        .child(evt.file_path.display().to_string()),
                );
            }
            let stage = stage_label(evt.stage);
            box_div = box_div.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .text_size(gpui::rems(12. / 16.))
                    .child(
                        div()
                            .w(gpui::rems(5.5))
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

    root
}

fn diagnostics(mut root: Div, items: &[crate::md2typst::DiagnosticItem], c: ThemeColors) -> Div {
    if items.is_empty() {
        root = root.child(
            div()
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(c.muted))
                .child(tr("暂无诊断告警。")),
        );
    } else {
        for diag in items {
            let sev_color = match diag.severity {
                DiagnosticSeverity::Error => level_color(EventLevel::Error, c),
                DiagnosticSeverity::Warning => level_color(EventLevel::Warn, c),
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
                    .rounded(px(8.))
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

#[cfg(test)]
mod tests {
    use super::empty_log_hint;

    #[test]
    fn empty_logs_only_suggest_available_actions() {
        assert!(empty_log_hint(0, false).starts_with("添加 Markdown"));
        let single = empty_log_hint(1, false);
        assert!(single.contains("转换当前") && !single.contains("全部转换"));
        assert!(empty_log_hint(2, false).contains("全部转换"));
        assert!(!empty_log_hint(2, true).contains("点击"));
    }
}
