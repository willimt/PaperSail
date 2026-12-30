use super::{
    MarkdownWindow, ThemeColors, open_with_system_path, option_button, preview, ui_button,
};
use crate::i18n::tr;
use crate::md2typst::templates::TemplateManager;
use gpui::{
    Context, Div, FontWeight, PathPromptOptions, PromptButton, PromptLevel, SharedString, div,
    prelude::*, px, rgb,
};
use std::path::Path;

pub(super) fn render(win: &MarkdownWindow, c: ThemeColors, cx: &Context<MarkdownWindow>) -> Div {
    let mut root = div().flex().flex_col().gap(px(10.)).child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                ui_button("tpl-import-typ", tr("导入 .typ…"), false, c).on_click(cx.listener(
                    |_, _, _, cx| {
                        let prompt = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some(tr("选择 .typ 模板文件").into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = prompt.await
                                && let Some(path) = paths.into_iter().next()
                            {
                                let imported = cx
                                    .background_executor()
                                    .spawn(async move {
                                        TemplateManager::load_default()
                                            .and_then(|m| m.import_typ_file(&path))
                                    })
                                    .await;
                                let _ = this.update(cx, |win, cx| {
                                    match imported {
                                        Ok(tpl) => {
                                            win.refresh_templates();
                                            win.select_template(tpl.id, cx);
                                            win.status_message = tr("已导入自定义模板。").into();
                                        }
                                        Err(e) => win.status_message = e,
                                    }
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    },
                )),
            )
            .child(
                ui_button("tpl-import-zip", tr("导入 .zip…"), false, c).on_click(cx.listener(
                    |_, _, _, cx| {
                        let prompt = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some(tr("选择 .zip 模板包").into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = prompt.await
                                && let Some(path) = paths.into_iter().next()
                            {
                                let imported = cx
                                    .background_executor()
                                    .spawn(async move {
                                        TemplateManager::load_default()
                                            .and_then(|m| m.import_zip_bundle(&path))
                                    })
                                    .await;
                                let _ = this.update(cx, |win, cx| {
                                    match imported {
                                        Ok(tpl) => {
                                            win.refresh_templates();
                                            win.select_template(tpl.id, cx);
                                            win.status_message = tr("已导入自定义模板。").into();
                                        }
                                        Err(e) => win.status_message = e,
                                    }
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    },
                )),
            )
            .child(
                ui_button("tpl-open-dir", tr("打开模板目录"), false, c).on_click(cx.listener(
                    |_, _, _, cx| {
                        cx.spawn(async move |this, cx| {
                            let dir = cx
                                .background_executor()
                                .spawn(async move {
                                    TemplateManager::load_default()
                                        .map(|m| m.user_dir().to_path_buf())
                                })
                                .await;
                            let _ = this.update(cx, |win, cx| match dir {
                                Ok(dir) => open_with_system_path(&dir, cx),
                                Err(e) => {
                                    win.status_message = e;
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    },
                )),
            ),
    );

    for (idx, tpl) in win.templates.iter().enumerate() {
        let active = tpl.id == win.selected_template_id;
        let id = tpl.id.clone();
        let id_dup = tpl.id.clone();
        let id_exp = tpl.id.clone();
        let id_del = tpl.id.clone();
        let entry_path = tpl.dir_path.as_ref().map(|d| d.join(&tpl.entry));

        let badge = if tpl.builtin {
            tr("内置")
        } else {
            tr("自定义")
        };
        let mode = if tpl.has_placeholders {
            tr("占位符模板")
        } else {
            tr("兼容模式")
        };

        let mut tags_row = div()
            .flex()
            .flex_wrap()
            .gap(px(5.))
            .child(tag_chip(badge, true, c))
            .child(tag_chip(mode, false, c));
        for tag in tpl.display_tags() {
            tags_row = tags_row.child(tag_chip(tag.clone(), false, c));
        }

        let mut actions = div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .child(
                option_button(
                    ("tpl-use", idx),
                    if active {
                        tr("已选用")
                    } else {
                        tr("选用")
                    },
                    active,
                    c,
                )
                .on_click(cx.listener(move |w, _, _, cx| w.select_template(id.clone(), cx))),
            )
            .child(
                ui_button(("tpl-dup", idx), tr("复制"), false, c).on_click(cx.listener(
                    move |_, _, _, cx| {
                        let id = id_dup.clone();
                        cx.spawn(async move |this, cx| {
                            let duplicated = cx
                                .background_executor()
                                .spawn(async move {
                                    TemplateManager::load_default()
                                        .and_then(|m| m.duplicate_template(&id))
                                })
                                .await;
                            let _ = this.update(cx, |win, cx| {
                                match duplicated {
                                    Ok(copy) => {
                                        win.refresh_templates();
                                        win.select_template(copy.id, cx);
                                        win.status_message = tr("已复制为自定义模板。").into();
                                    }
                                    Err(e) => win.status_message = e,
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    },
                )),
            )
            .child(
                ui_button(("tpl-exp", idx), tr("导出 .zip"), false, c).on_click(cx.listener(
                    move |_, _, _, cx| {
                        let id_save = id_exp.clone();
                        let suggested = format!("{id_save}.zip");
                        let base_dir = crate::preferences::data_dir()
                            .unwrap_or_else(|_| Path::new(".").to_path_buf());
                        let picker = cx.prompt_for_new_path(&base_dir, Some(&suggested));
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(dest))) = picker.await {
                                let exported = cx
                                    .background_executor()
                                    .spawn(async move {
                                        TemplateManager::load_default()
                                            .and_then(|m| m.export_template_zip(&id_save, &dest))
                                    })
                                    .await;
                                let _ = this.update(cx, |win, cx| {
                                    match exported {
                                        Ok(()) => {
                                            win.status_message = tr("已将模板导出为压缩包。").into()
                                        }
                                        Err(e) => win.status_message = e,
                                    }
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    },
                )),
            );

        if let Some(typ_path) = entry_path {
            actions = actions.child(
                ui_button(("tpl-edit", idx), tr("打开 .typ"), false, c).on_click(cx.listener(
                    move |_, _, _, cx| {
                        open_with_system_path(&typ_path, cx);
                    },
                )),
            );
        }
        if !tpl.builtin && win.batch.is_none() {
            let question = crate::tr_format!(
                "删除模板「{}」？",
                "Delete template “{}”?",
                tpl.display_name()
            );
            actions = actions.child(ui_button(("tpl-del", idx), tr("删除"), false, c).on_click(
                cx.listener(move |_, _, window, cx| {
                    let answer = window.prompt(
                        PromptLevel::Warning,
                        &question,
                        Some(tr("同时删除模板目录中的所有文件，此操作无法撤销。")),
                        &[
                            PromptButton::cancel(tr("取消")),
                            PromptButton::ok(tr("删除")),
                        ],
                        cx,
                    );
                    let id = id_del.clone();
                    cx.spawn(async move |this, cx| {
                        if answer.await.ok() != Some(1) {
                            return;
                        }
                        let removed_id = id.clone();
                        let deleted = cx
                            .background_executor()
                            .spawn(async move {
                                TemplateManager::load_default().and_then(|m| m.delete_template(&id))
                            })
                            .await;
                        let _ = this.update(cx, |win, cx| {
                            match deleted {
                                Ok(()) => {
                                    let active = win.selected_template_id == removed_id;
                                    win.refresh_templates();
                                    if active {
                                        win.select_template(win.selected_template_id.clone(), cx);
                                    }
                                    win.status_message = tr("已删除自定义模板。").into();
                                }
                                Err(e) => win.status_message = e,
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }),
            ));
        }

        let desc = tpl.display_description().to_string();
        root = root.child(
            div()
                .p(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if active { c.accent } else { c.line }))
                .bg(rgb(if active { c.selected } else { c.panel }))
                .flex()
                .flex_col()
                .gap(px(8.))
                .line_height(gpui::relative(1.4))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .id(("tpl-sample", idx))
                                .tooltip(preview::tip(tpl, c))
                                .child(preview::thumbnail(tpl, 40., c)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_clamp(2)
                                .when(active, |d| d.text_color(rgb(c.accent)))
                                .text_size(crate::typography::BODY)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(tpl.display_name().to_string()),
                        )
                        .child(
                            div()
                                .max_w(gpui::relative(0.42))
                                .truncate()
                                .text_size(gpui::rems(11. / 16.))
                                .text_color(rgb(c.muted))
                                .child(format!("v{} · {}", tpl.version, tpl.display_author())),
                        ),
                )
                .when(!desc.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(gpui::rems(12. / 16.))
                            .text_color(rgb(c.muted))
                            .child(desc),
                    )
                })
                .child(tags_row)
                .child(actions),
        );
    }

    root
}

fn tag_chip(label: impl Into<SharedString>, accent: bool, c: ThemeColors) -> Div {
    div()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(if accent { c.accent } else { c.line }))
        .bg(rgb(c.paper))
        .text_size(gpui::rems(11. / 16.))
        .text_color(rgb(if accent { c.accent } else { c.muted }))
        .child(label.into())
}
