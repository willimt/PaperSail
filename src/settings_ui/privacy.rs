use super::*;
use std::path::Path;

fn confirm_removal(path: &Path, window: &mut Window, cx: &mut Context<Reader>) {
    let detail = crate::tr_format!(
        "{}\n\nPDF 和书签会保留。已打开的标签仍可续读。重新打开文件或恢复已关闭的标签，会将文件加回列表。",
        "{}\n\nThe PDF and bookmarks are kept. Open tabs keep their place. Opening the file again or restoring its closed tab adds it back to the list.",
        path.display()
    );
    let answer = window.prompt(
        PromptLevel::Warning,
        tr("从最近打开中移除？"),
        Some(&detail),
        &[
            PromptButton::cancel(tr("取消")),
            PromptButton::ok(tr("移除")),
        ],
        cx,
    );
    let path = path.to_path_buf();
    cx.spawn(async move |this, cx| {
        if let Ok(1) = answer.await {
            let _ = this.update(cx, |reader, cx| reader.remove_recent(&path, cx));
        }
    })
    .detach();
}

pub(super) fn section(
    reader: &Reader,
    colors: Colors,
    draft_summary: Option<(usize, u64)>,
    cx: &Context<Reader>,
) -> Div {
    let history = row(colors, "最近打开", "在本机保留最近打开的 20 份 PDF。").child(
        button_style("清除阅读记录", false, colors)
            .on_click(cx.listener(|reader, _, window, cx| reader.clear_history(window, cx))),
    );
    let mut content = div()
        .flex()
        .flex_col()
        .child(section_label("阅读历史", colors))
        .child(history);
    if reader.session.recent.is_empty() {
        content = content.child(
            div()
                .py_3()
                .text_sm()
                .text_color(rgb(colors.muted))
                .child(tr("暂无阅读记录")),
        );
    }
    for (i, file) in reader.session.recent.iter().enumerate() {
        let path = file.path.clone();
        let full_path = path.display().to_string();
        let page = file
            .position
            .filter(|_| reader.prefs.remember_position)
            .map(|p| crate::tr_format!("第 {} 页", "Page {}", p.page.saturating_add(1)));
        let open = div()
            .id(("settings-recent", i))
            .tab_index(0)
            .flex_1()
            .min_w_0()
            .border_1()
            .border_color(gpui::transparent_black())
            .px_2()
            .py_2()
            .rounded_md()
            .cursor_pointer()
            .flex()
            .gap(px(if colors.compact { 6. } else { 12. }))
            .items_center()
            .hover(move |s| s.bg(rgb(colors.selected)))
            .focus(move |s| s.border_color(rgb(colors.accent)))
            .tooltip(move |_, cx| cx.new(|_| SettingsTip(full_path.clone(), colors)).into())
            .on_click(cx.listener(move |reader, _, window, cx| {
                reader.open_from_settings(path.clone(), window, cx)
            }))
            .when(!colors.compact, |d| {
                d.child(settings_icon("\u{e8a5}", colors.muted))
            })
            .child(crate::ui::file_details(
                &file.path,
                rgb(colors.muted).into(),
            ))
            .when_some(page, |d, page| {
                d.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(rgb(colors.muted))
                        .child(page),
                )
            });
        let remove = file.path.clone();
        content = content.child(div().flex().items_center().gap_1().child(open).child(
            icon_action(
                ("settings-remove-recent", i),
                "\u{e711}",
                "从最近打开中移除",
                colors,
                move |_, window, cx| confirm_removal(&remove, window, cx),
                cx,
            ),
        ));
    }
    let draft_detail = match draft_summary {
        Some((draft_count, draft_bytes)) => crate::tr_format!(
            "当前共有 {draft_count} 份本地草稿（{:.2} MiB），90 天未修改的旧草稿会自动清理。",
            "{draft_count} local draft files ({:.2} MiB). Drafts unmodified for 90 days are pruned automatically.",
            draft_bytes as f64 / 1_048_576.
        ),
        None => tr("正在统计离线批注草稿…").into(),
    };
    let path = data_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|error| error);
    content
        .child(section_label("本机存储与系统", colors))
        .child(
            row_with_detail(colors, "离线批注草稿", draft_detail).child(button(
                "清理残留草稿",
                false,
                colors,
                cx,
                |reader, cx| reader.request_draft_cleanup(cx),
            )),
        )
        .child(
            row(
                colors,
                "默认 PDF 应用",
                crate::association::settings_description(),
            )
            .child(button("设置默认应用", false, colors, cx, |r, cx| {
                match crate::association::register_and_open(cx) {
                    Ok(Some(notice)) => {
                        r.message = notice.into();
                        cx.notify();
                    }
                    Ok(None) => {}
                    Err(e) => {
                        r.message = crate::tr_format!(
                            "无法注册 PDF 打开方式：{e}",
                            "Could not register PaperSail for PDFs: {e}"
                        );
                        cx.notify();
                    }
                }
            })),
        )
        .child(row_with_detail(colors, "本机数据目录", path).child(button(
            "打开目录",
            false,
            colors,
            cx,
            |reader, cx| {
                let result = data_dir().and_then(|path| {
                    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
                    cx.open_with_system(&path);
                    Ok(())
                });
                if let Err(error) = result {
                    reader.message = error;
                    cx.notify();
                }
            },
        )))
        .child(row(colors, "离线阅读", "文档渲染和英文查词在本机完成。"))
}
