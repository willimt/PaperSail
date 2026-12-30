use super::{
    MarkdownWindow, ThemeColors, action_button, level_color, option_button, preview, section_hdr,
    toggle_pill, ui_button,
};
use crate::i18n::tr;
use crate::md2typst::{EventLevel, TypstSource, pipeline::output_pdf_path};
use crate::preferences::{MarkdownOutputMode, MarkdownPreferences};
use crate::ui::file_labels;
use crate::ui::tabs::text_width;
use gpui::{Context, Div, Focusable, PathPromptOptions, div, prelude::*, px, rgb};
use std::path::PathBuf;

pub(super) fn render(
    win: &MarkdownWindow,
    md_prefs: &MarkdownPreferences,
    c: ThemeColors,
    window: &gpui::Window,
    cx: &Context<MarkdownWindow>,
) -> Div {
    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(preview::chooser(win, c, cx));
    let field_box = |label: &'static str, entity: &gpui::Entity<crate::find_input::FindInput>| {
        let focus = entity.focus_handle(cx);
        let active = focus.is_focused(window);
        let advanced = win.show_advanced_options
            && [
                &win.organization_input,
                &win.version_input,
                &win.status_input,
                &win.document_id_input,
                &win.margin_input,
            ]
            .contains(&entity);
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(
                div()
                    .text_size(crate::typography::LABEL)
                    .text_color(rgb(if active { c.accent } else { c.muted }))
                    .child(tr(label)),
            )
            .child(
                div()
                    .min_h(px(32.))
                    .py(px(5.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(if active { c.accent } else { c.line }))
                    .bg(rgb(if active || advanced { c.paper } else { c.panel }))
                    .cursor(gpui::CursorStyle::IBeam)
                    .on_mouse_down(gpui::MouseButton::Left, move |_, w, _| w.focus(&focus))
                    .text_size(gpui::rems(13. / 16.))
                    .flex()
                    .items_center()
                    .child(entity.clone()),
            )
    };

    if let Some(item) = win.queue.get(win.selected) {
        root = root.child(section_hdr(
            if win.queue.len() > 1 {
                "排版与元数据（当前文件）"
            } else {
                "排版与元数据"
            },
            c,
        ));
        root = root.child(
            div()
                .grid()
                .grid_cols(if c.compact { 1 } else { 2 })
                .gap(px(10.))
                .child(field_box("文档标题", &win.title_input))
                .child(field_box("副标题", &win.subtitle_input))
                .child(field_box("作者", &win.author_input))
                .child(field_box("日期", &win.date_input)),
        );

        let meta = &item.metadata;
        let name_width = text_width(
            window,
            &gpui::font(win.reader.read(cx).prefs.ui_font.clone()),
            window.rem_size() * (12. / 16.),
            &item.file_name,
        );
        let mut depth_row = div().flex().flex_wrap().items_center().gap(px(4.)).child(
            div()
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(c.muted))
                .mr(px(4.))
                .child(tr("目录深度")),
        );
        for d in 1u8..=4 {
            depth_row = depth_row.child(
                option_button(
                    ("toc-depth", d as usize),
                    d.to_string(),
                    meta.toc_depth == d,
                    c,
                )
                .on_click(cx.listener(move |w, _, _, cx| {
                    if let Some(q) = w.queue.get_mut(w.selected) {
                        q.metadata.toc_depth = d;
                        q.layout_overrides.toc_depth = true;
                    }
                    cx.notify();
                })),
            );
        }

        root = root.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .pt(px(4.))
                .child(
                    toggle_pill("meta-cover", "显示封面", meta.show_cover, c).on_click(
                        cx.listener(|w, _, _, cx| {
                            if let Some(q) = w.queue.get_mut(w.selected) {
                                q.metadata.show_cover = !q.metadata.show_cover;
                                q.layout_overrides.show_cover = true;
                            }
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    toggle_pill("meta-toc", "生成目录", meta.show_toc, c).on_click(cx.listener(
                        |w, _, _, cx| {
                            if let Some(q) = w.queue.get_mut(w.selected) {
                                q.metadata.show_toc = !q.metadata.show_toc;
                                q.layout_overrides.show_toc = true;
                            }
                            cx.notify();
                        },
                    )),
                )
                .child(
                    toggle_pill("meta-shift", "标题自动上提一级", meta.shift_headings, c).on_click(
                        cx.listener(|w, _, _, cx| {
                            if let Some(q) = w.queue.get_mut(w.selected) {
                                q.metadata.shift_headings = !q.metadata.shift_headings;
                                q.layout_overrides.shift_headings = true;
                            }
                            cx.notify();
                        }),
                    ),
                )
                .when(meta.show_toc, |d| d.child(depth_row))
                .child(
                    action_button(
                        "meta-save-fm",
                        tr(if item.write_pending.is_some() {
                            "正在写回…"
                        } else {
                            "写回 Frontmatter"
                        }),
                        false,
                        item.write_pending.is_none(),
                        c,
                    )
                    .gap(px(6.))
                    .max_w(gpui::relative(1.))
                    .child(
                        file_labels::title(item.file_name.clone(), 12.)
                            .w(px(name_width.ceil() + 1.).min(window.rem_size() * 14.))
                            .min_w_0(),
                    )
                    .tooltip(win.path_tip(&item.path))
                    .when(item.write_pending.is_none(), |d| {
                        d.on_click(cx.listener(|w, _, _, cx| w.write_back_frontmatter(cx)))
                    }),
                ),
        );
        let is_compact = meta.compact == Some(true);
        let is_spacious = !is_compact && meta.layout.spacious;
        let is_standard = !is_compact && !is_spacious;
        let is_mono = meta.layout.monochrome;
        let is_color_print = !is_mono && meta.print_friendly == Some(true);
        let is_screen_color = !is_mono && !is_color_print;
        let cur_paper = meta.paper.clone();
        let cur_chapter_break = meta.chapter_break;
        let cur_header = meta.layout.header.clone();
        let cur_num_figs = meta.layout.number_figures;
        let cur_duplex = meta.layout.duplex;
        let cur_wrap_code = meta.layout.wrap_code.unwrap_or(true);
        let cur_line_numbers = meta.layout.line_numbers;
        let cur_code_lang = meta.layout.code_language.unwrap_or(true);

        let opt_group = |label: &'static str, buttons: Vec<gpui::Stateful<Div>>| {
            let mut row = div().flex().flex_wrap().items_center().gap(px(6.)).child(
                div()
                    .when(c.compact, |d| d.w_full())
                    .when(!c.compact, |d| d.w(px(84.).max(window.rem_size() * 5.)))
                    .flex_none()
                    .text_size(gpui::rems(12. / 16.))
                    .text_color(rgb(c.muted))
                    .child(tr(label)),
            );
            for btn in buttons {
                row = row.child(btn);
            }
            row
        };

        root =
            root.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(if c.compact { 12. } else { 8. }))
                    .pt(px(8.))
                    .child(opt_group(
                        "排版密度",
                        vec![
                            option_button("density-compact", tr("紧凑"), is_compact, c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.compact = Some(true);
                                        q.metadata.layout.spacious = false;
                                    }
                                    cx.notify();
                                }),
                            ),
                            option_button("density-standard", tr("标准"), is_standard, c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.compact = Some(false);
                                        q.metadata.layout.spacious = false;
                                    }
                                    cx.notify();
                                }),
                            ),
                            option_button("density-spacious", tr("宽松"), is_spacious, c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.compact = Some(false);
                                        q.metadata.layout.spacious = true;
                                    }
                                    cx.notify();
                                }),
                            ),
                        ],
                    ))
                    .child(opt_group(
                        "色彩模式",
                        vec![
                            option_button("color-screen", tr("屏幕彩色"), is_screen_color, c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.print_friendly = Some(false);
                                        q.metadata.layout.monochrome = false;
                                    }
                                    cx.notify();
                                })),
                            option_button("color-print", tr("彩色打印"), is_color_print, c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.print_friendly = Some(true);
                                        q.metadata.layout.monochrome = false;
                                    }
                                    cx.notify();
                                })),
                            option_button("color-mono", tr("黑白灰度"), is_mono, c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.print_friendly = Some(true);
                                        q.metadata.layout.monochrome = true;
                                    }
                                    cx.notify();
                                }),
                            ),
                        ],
                    ))
                    .child(opt_group(
                        "纸张规格",
                        vec![
                            option_button("paper-auto", tr("自动"), cur_paper.is_empty(), c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.paper.clear();
                                    }
                                    cx.notify();
                                })),
                            option_button("paper-a4", "A4", cur_paper == "a4", c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.paper = "a4".into();
                                    }
                                    cx.notify();
                                }),
                            ),
                            option_button("paper-a5", "A5", cur_paper == "a5", c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.paper = "a5".into();
                                    }
                                    cx.notify();
                                }),
                            ),
                            option_button("paper-letter", "Letter", cur_paper == "us-letter", c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.paper = "us-letter".into();
                                    }
                                    cx.notify();
                                })),
                        ],
                    ))
                    .child(
                        div().flex().pt(px(2.)).child(
                            ui_button(
                                "meta-toggle-adv",
                                if win.show_advanced_options {
                                    tr("收起更多排版与文档项 ▾")
                                } else {
                                    tr("展开更多排版与文档项 ▸")
                                },
                                false,
                                c,
                            )
                            .on_click(cx.listener(|w, _, _, cx| {
                                w.show_advanced_options = !w.show_advanced_options;
                                cx.notify();
                            })),
                        ),
                    ),
            );

        if win.show_advanced_options {
            root = root.child(
                div()
                    .p(px(12.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(c.line))
                    .bg(rgb(c.panel))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .grid()
                            .grid_cols(if c.compact { 1 } else { 2 })
                            .gap(px(10.))
                            .child(field_box("单位 / 组织", &win.organization_input))
                            .child(field_box("版本", &win.version_input))
                            .child(field_box("状态", &win.status_input))
                            .child(field_box("文档编号", &win.document_id_input)),
                    )
                    .child(
                        div()
                            .id("md-margin-field")
                            .anchor_scroll(Some(win.margin_anchor.clone()))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(field_box("页边距", &win.margin_input))
                            .when(item.invalid_margin.is_some(), |d| {
                                d.child(
                                    div()
                                        .text_size(gpui::rems(12. / 16.))
                                        .text_color(rgb(level_color(EventLevel::Error, c)))
                                        .child(tr("请输入 1 至 4 个带单位的长度，如 2cm 24mm。留空沿用模板。")),
                                )
                            }),
                    )
                    .child(opt_group(
                        "章节分页",
                        vec![
                            option_button("ch-auto", tr("自动"), cur_chapter_break.is_none(), c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.chapter_break = None;
                                    }
                                    cx.notify();
                                })),
                            option_button("ch-new", tr("每章换页"), cur_chapter_break == Some(true), c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.chapter_break = Some(true);
                                    }
                                    cx.notify();
                                })),
                            option_button(
                                "ch-flow",
                                tr("连续排版"),
                                cur_chapter_break == Some(false),
                                c,
                            )
                            .on_click(cx.listener(|w, _, _, cx| {
                                if let Some(q) = w.queue.get_mut(w.selected) {
                                    q.metadata.chapter_break = Some(false);
                                }
                                cx.notify();
                            })),
                        ],
                    ))
                    .child(opt_group(
                        "页眉内容",
                        vec![
                            option_button(
                                "hdr-auto",
                                tr("自动"),
                                cur_header.is_empty() || cur_header == "auto",
                                c,
                            )
                            .on_click(cx.listener(|w, _, _, cx| {
                                if let Some(q) = w.queue.get_mut(w.selected) {
                                    q.metadata.layout.header = "auto".into();
                                }
                                cx.notify();
                            })),
                            option_button("hdr-title", tr("标题"), cur_header == "title", c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.layout.header = "title".into();
                                    }
                                    cx.notify();
                                }),
                            ),
                            option_button("hdr-chapter", tr("章节"), cur_header == "chapter", c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.layout.header = "chapter".into();
                                    }
                                    cx.notify();
                                })),
                            option_button("hdr-date", tr("日期"), cur_header == "date", c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.layout.header = "date".into();
                                    }
                                    cx.notify();
                                }),
                            ),
                            option_button("hdr-none", tr("关闭"), cur_header == "none", c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.layout.header = "none".into();
                                    }
                                    cx.notify();
                                }),
                            ),
                        ],
                    ))
                    .child(opt_group(
                        "图表编号",
                        vec![
                            option_button("fig-auto", tr("自动"), cur_num_figs.is_none(), c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.layout.number_figures = None;
                                    }
                                    cx.notify();
                                }),
                            ),
                            option_button("fig-on", tr("开启"), cur_num_figs == Some(true), c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.layout.number_figures = Some(true);
                                    }
                                    cx.notify();
                                })),
                            option_button("fig-off", tr("关闭"), cur_num_figs == Some(false), c)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    if let Some(q) = w.queue.get_mut(w.selected) {
                                        q.metadata.layout.number_figures = Some(false);
                                    }
                                    cx.notify();
                                })),
                        ],
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                toggle_pill("opt-duplex", "双面装订留白", cur_duplex, c).on_click(
                                    cx.listener(|w, _, _, cx| {
                                        if let Some(q) = w.queue.get_mut(w.selected) {
                                            q.metadata.layout.duplex = !q.metadata.layout.duplex;
                                        }
                                        cx.notify();
                                    }),
                                ),
                            )
                            .child(
                                toggle_pill("opt-wrap-code", "代码自动折行", cur_wrap_code, c)
                                    .on_click(cx.listener(|w, _, _, cx| {
                                        if let Some(q) = w.queue.get_mut(w.selected) {
                                            let cur = q.metadata.layout.wrap_code.unwrap_or(true);
                                            q.metadata.layout.wrap_code = Some(!cur);
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                toggle_pill("opt-line-nums", "代码显示行号", cur_line_numbers, c)
                                    .on_click(cx.listener(|w, _, _, cx| {
                                        if let Some(q) = w.queue.get_mut(w.selected) {
                                            q.metadata.layout.line_numbers =
                                                !q.metadata.layout.line_numbers;
                                        }
                                        cx.notify();
                                    })),
                            )
                            .child(
                                toggle_pill("opt-code-lang", "代码显示语言", cur_code_lang, c)
                                    .on_click(cx.listener(|w, _, _, cx| {
                                        if let Some(q) = w.queue.get_mut(w.selected) {
                                            let cur =
                                                q.metadata.layout.code_language.unwrap_or(true);
                                            q.metadata.layout.code_language = Some(!cur);
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
    }

    // Output settings
    root = root.child(section_hdr("输出设置", c));
    let same_dir = md_prefs.output_mode == MarkdownOutputMode::SameDir;
    let custom_dir_display = if md_prefs.custom_output_dir.trim().is_empty() {
        tr("未选择").to_string()
    } else {
        md_prefs.custom_output_dir.clone()
    };

    root = root
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(gpui::rems(12. / 16.))
                        .text_color(rgb(c.muted))
                        .child(tr("输出位置")),
                )
                .child(
                    option_button("out-same", tr("与源文件同目录"), same_dir, c).on_click(
                        cx.listener(|w, _, _, cx| {
                            w.update_md_prefs(cx, |p| p.output_mode = MarkdownOutputMode::SameDir);
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    option_button("out-custom", tr("自定义目录"), !same_dir, c).on_click(
                        cx.listener(|w, _, _, cx| {
                            w.update_md_prefs(cx, |p| {
                                p.output_mode = MarkdownOutputMode::CustomDir
                            });
                            cx.notify();
                        }),
                    ),
                )
                .when(!same_dir, |d| {
                    d.child(
                        ui_button("out-browse", tr("选择文件夹…"), false, c).on_click(cx.listener(
                            |_, _, _, cx| {
                                let prompt = cx.prompt_for_paths(PathPromptOptions {
                                    files: false,
                                    directories: true,
                                    multiple: false,
                                    prompt: Some(tr("选择输出文件夹").into()),
                                });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = prompt.await
                                        && let Some(dir) = paths.into_iter().next()
                                    {
                                        let _ = this.update(cx, |win, cx| {
                                            win.update_md_prefs(cx, |p| {
                                                p.output_mode = MarkdownOutputMode::CustomDir;
                                                p.custom_output_dir = dir.display().to_string();
                                            });
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            },
                        )),
                    )
                    .when(win.queue.is_empty(), |d| {
                        d.child(file_labels::path_line(custom_dir_display).text_color(rgb(c.muted)))
                    })
                }),
        )
        .when_some(win.queue.get(win.selected), |d, item| {
            let destination = output_pdf_path(
                &item.path,
                md_prefs.output_mode,
                &md_prefs.custom_output_dir,
            );
            let (text, tooltip, color) = match destination {
                Ok(pdf) => {
                    let path = pdf.display().to_string();
                    let tip = format!("{path}\n{}", tr("若文件已存在，转换成功后将替换该 PDF。"));
                    (path, tip, c.muted)
                }
                Err(e) => (e.clone(), e, level_color(EventLevel::Warn, c)),
            };
            d.child(
                div()
                    .id("md-output-preview")
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(gpui::rems(11. / 16.))
                    .text_color(rgb(color))
                    .tooltip(win.text_tip(tooltip))
                    .child(div().flex_none().child(tr("输出文件")))
                    .child(file_labels::path_line(text).min_w_0().flex_1()),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    toggle_pill(
                        "opt-keep-typ",
                        "保留 .typ 与资源目录",
                        md_prefs.keep_typst,
                        c,
                    )
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.update_md_prefs(cx, |p| p.keep_typst = !p.keep_typst);
                        cx.notify();
                    })),
                )
                .child(
                    toggle_pill(
                        "opt-open-after",
                        "完成后在 PaperSail 打开",
                        md_prefs.open_after_convert,
                        c,
                    )
                    .on_click(cx.listener(|w, _, _, cx| {
                        w.update_md_prefs(cx, |p| p.open_after_convert = !p.open_after_convert);
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(gpui::rems(12. / 16.))
                                .text_color(rgb(c.muted))
                                .child(tr("Mermaid 清晰度")),
                        )
                        .child(
                            option_button("mmd-2x", "2x", md_prefs.mermaid_scale <= 2, c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    w.update_md_prefs(cx, |p| p.mermaid_scale = 2);
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            option_button("mmd-3x", "3x", md_prefs.mermaid_scale >= 3, c).on_click(
                                cx.listener(|w, _, _, cx| {
                                    w.update_md_prefs(cx, |p| p.mermaid_scale = 3);
                                    cx.notify();
                                }),
                            ),
                        ),
                ),
        );

    // Typst Engine status
    root = root.child(section_hdr("Typst 引擎", c));
    let status_text = if win.downloading_typst {
        match win.download_progress {
            Some((got, Some(total))) if total > 0 => format!(
                "{} {:.1} / {:.1} MiB",
                tr("正在下载 Typst…"),
                got as f64 / 1_048_576.0,
                total as f64 / 1_048_576.0
            ),
            Some((got, _)) => format!(
                "{} {:.1} MiB",
                tr("正在下载 Typst…"),
                got as f64 / 1_048_576.0
            ),
            None => tr("正在下载 Typst…").into(),
        }
    } else if win.checking_typst {
        tr("正在检测 Typst…").into()
    } else if win.typst_status.available {
        let src_tag = match win.typst_status.source {
            TypstSource::Configured => "Custom",
            TypstSource::PortableTools => "tools/",
            TypstSource::DataTools => "AppData",
            TypstSource::Path => "PATH",
            TypstSource::None => "",
        };
        format!("● {} ({})", win.typst_status.version, src_tag)
    } else {
        win.typst_status.error.clone().unwrap_or_else(|| {
            tr({
                #[cfg(windows)]
                {
                    "未检测到 typst.exe"
                }
                #[cfg(not(windows))]
                {
                    "未检测到 typst"
                }
            })
            .into()
        })
    };

    let show_path = win.typst_status.available && !win.downloading_typst && !win.checking_typst;
    let status_tip = if show_path {
        format!("{status_text}\n{}", win.typst_status.path)
    } else {
        status_text.clone()
    };
    root.child(
        div()
            .p(px(10.))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(c.line))
            .bg(rgb(c.panel))
            .flex()
            .items_center()
            .when(c.compact, |d| d.flex_col().items_start())
            .justify_between()
            .gap(px(10.))
            .child(
                div()
                    .id("md-typst-status")
                    .when(!c.compact, |d| d.flex_1())
                    .when(c.compact, |d| d.w_full())
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .line_height(gpui::relative(1.35))
                    .text_size(gpui::rems(12. / 16.))
                    .tooltip(win.text_tip(status_tip))
                    .text_color(rgb(if win.checking_typst || win.downloading_typst {
                        c.muted
                    } else if win.typst_status.available {
                        level_color(EventLevel::Success, c)
                    } else {
                        level_color(EventLevel::Warn, c)
                    }))
                    .child(div().line_clamp(4).child(status_text))
                    .when(show_path, |d| {
                        d.child(
                            file_labels::path_line(win.typst_status.path.clone())
                                .text_color(rgb(c.muted)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .when(
                        !win.checking_typst
                            && !win.typst_status.available
                            && !win.downloading_typst,
                        |d| {
                            d.child(
                                ui_button("typst-download", tr("自动下载 Typst"), true, c)
                                    .on_click(
                                        cx.listener(|w, _, _, cx| w.start_download_typst(cx)),
                                    ),
                            )
                        },
                    )
                    .child(
                        ui_button("typst-browse", tr("手动指定…"), false, c).on_click(cx.listener(
                            |_, _, _, cx| {
                                let prompt = cx.prompt_for_paths(PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: false,
                                    prompt: Some(
                                        tr({
                                            #[cfg(windows)]
                                            {
                                                "选择 typst.exe"
                                            }
                                            #[cfg(not(windows))]
                                            {
                                                "选择 typst"
                                            }
                                        })
                                        .into(),
                                    ),
                                });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = prompt.await
                                        && let Some(bin) = paths.into_iter().next()
                                    {
                                        let _ = this.update(cx, |win, cx| {
                                            let path_str =
                                                PathBuf::from(&bin).display().to_string();
                                            win.update_md_prefs(cx, |p| p.typst_path = path_str);
                                            win.refresh_typst_status(cx);
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            },
                        )),
                    ),
            ),
    )
}
