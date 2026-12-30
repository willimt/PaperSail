use super::*;
use crate::{
    ai::{self, TestResult, http::CancelToken},
    find_input::{FindInput, QueryChanged},
    ocr::OcrLanguageInfo,
    preferences::{AiOcrEngine, AiTargetLanguage, Preferences},
};
use gpui::{App, AppContext, Context, Entity, Focusable, Global, Window};
use sha2::{Digest, Sha256};
use std::sync::Arc;

struct AiSettingsCenter(Entity<AiSettingsState>);
impl Global for AiSettingsCenter {}

#[derive(Clone)]
enum TestStatus {
    Idle,
    Testing,
    Success(u128),
    Failed(String),
}

struct AiSettingsState {
    base_url: Entity<FindInput>,
    api_key: Entity<FindInput>,
    model: Entity<FindInput>,
    vision_model: Entity<FindInput>,
    system_prompt: Entity<FindInput>,
    show_key: bool,
    saved_base_url: String,
    saved_model: String,
    saved_vision_model: String,
    saved_prompt: String,
    saved_key_hash: [u8; 32],
    saved_key_present: bool,
    ocr_languages: Option<Vec<OcrLanguageInfo>>,
    ocr_languages_loading: bool,
    test_status: TestStatus,
    test_cancel: Option<Arc<CancelToken>>,
    test_generation: u64,
    status_notice: Option<String>,
}

fn hash_key(key: &str) -> [u8; 32] {
    Sha256::digest(key.trim().as_bytes()).into()
}

pub(crate) fn init(prefs: &Preferences, cx: &mut App) {
    let initial_key = ai::load_api_key().unwrap_or_default();
    let saved_key_hash = hash_key(&initial_key);
    let saved_key_present = !initial_key.trim().is_empty() || ai::has_api_key();
    let base_url_val = prefs.ai.base_url.clone();
    let model_val = prefs.ai.model.clone();
    let vision_model_val = prefs.ai.vision_model.clone();
    let prompt_val = prefs.ai.system_prompt.clone();

    let state = cx.new(|cx: &mut Context<AiSettingsState>| {
        let base_url = cx.new(|cx| {
            FindInput::field(base_url_val.clone(), "https://api.openai.com/v1", false, cx)
        });
        let api_key = cx.new(|cx| {
            FindInput::field(initial_key, "输入 API Key（本地 Ollama 可留空）", true, cx)
        });
        let model = cx.new(|cx| {
            FindInput::field(
                model_val.clone(),
                "gpt-4o-mini / deepseek-chat / qwen2.5:7b",
                false,
                cx,
            )
        });
        let vision_model = cx.new(|cx| {
            FindInput::field(
                vision_model_val.clone(),
                "留空则复用上方模型（如 gpt-4o-mini / qwen2.5vl）",
                false,
                cx,
            )
        });
        let system_prompt = cx.new(|cx| {
            FindInput::multiline(
                prompt_val.clone(),
                "留空则使用内置学术与技术文档翻译提示词…",
                cx,
            )
        });

        for entity in [&base_url, &api_key, &model, &vision_model, &system_prompt] {
            cx.subscribe(entity, |s, _, _: &QueryChanged, cx| {
                s.status_notice = None;
                if !matches!(s.test_status, TestStatus::Testing) {
                    s.test_status = TestStatus::Idle;
                }
                cx.notify();
            })
            .detach();
        }

        AiSettingsState {
            base_url,
            api_key,
            model,
            vision_model,
            system_prompt,
            show_key: false,
            saved_base_url: base_url_val,
            saved_model: model_val,
            saved_vision_model: vision_model_val,
            saved_prompt: prompt_val,
            saved_key_hash,
            saved_key_present,
            ocr_languages: None,
            ocr_languages_loading: false,
            test_status: TestStatus::Idle,
            test_cancel: None,
            test_generation: 0,
            status_notice: None,
        }
    });
    cx.set_global(AiSettingsCenter(state));
}

pub(crate) fn observe(cx: &mut Context<Reader>) {
    let entity = cx.global::<AiSettingsCenter>().0.clone();
    cx.observe(&entity, |_, _, cx| cx.notify()).detach();
}

pub(crate) fn sync_from_preferences(prefs: &Preferences, cx: &mut App) {
    let Some(center) = cx.try_global::<AiSettingsCenter>().map(|g| g.0.clone()) else {
        return;
    };
    center.update(cx, |s, cx| {
        let sync_field =
            |entity: &Entity<FindInput>, saved: &mut String, latest: &str, cx: &mut App| {
                let dirty = entity.read(cx).value().trim() != saved.trim();
                if !dirty && saved != latest {
                    entity.update(cx, |input, cx| input.set_value(latest, cx));
                }
                if saved != latest {
                    *saved = latest.to_owned();
                }
            };
        sync_field(&s.base_url, &mut s.saved_base_url, &prefs.ai.base_url, cx);
        sync_field(&s.model, &mut s.saved_model, &prefs.ai.model, cx);
        sync_field(
            &s.vision_model,
            &mut s.saved_vision_model,
            &prefs.ai.vision_model,
            cx,
        );
        sync_field(
            &s.system_prompt,
            &mut s.saved_prompt,
            &prefs.ai.system_prompt,
            cx,
        );
    });
}

pub(super) fn ensure_ocr_languages(cx: &mut App) {
    let Some(center) = cx.try_global::<AiSettingsCenter>().map(|g| g.0.clone()) else {
        return;
    };
    center.update(cx, |st, cx| st.ensure_ocr_languages(cx));
}

pub(super) fn is_composing(window: &Window, cx: &App) -> bool {
    let Some(center) = cx.try_global::<AiSettingsCenter>() else {
        return false;
    };
    let s = center.0.read(cx);
    [
        &s.base_url,
        &s.api_key,
        &s.model,
        &s.vision_model,
        &s.system_prompt,
    ]
    .into_iter()
    .any(|entity| {
        let input = entity.read(cx);
        input.focus_handle(cx).is_focused(window) && input.is_composing()
    })
}

pub(super) fn is_input_focused(window: &Window, cx: &App) -> bool {
    let Some(center) = cx.try_global::<AiSettingsCenter>() else {
        return false;
    };
    let s = center.0.read(cx);
    [
        &s.base_url,
        &s.api_key,
        &s.model,
        &s.vision_model,
        &s.system_prompt,
    ]
    .into_iter()
    .any(|entity| entity.focus_handle(cx).is_focused(window))
}

pub(super) fn flush_on_close(reader: &Entity<Reader>, cx: &mut App) {
    let Some(state) = cx.try_global::<AiSettingsCenter>().map(|g| g.0.clone()) else {
        return;
    };
    state.update(cx, |s, cx| {
        if s.has_unsaved_changes(cx) {
            let _ = s.save_inputs(reader, false, cx);
        }
    });
}

pub(super) fn reset_defaults(reader: &mut Reader, cx: &mut Context<Reader>) {
    reader.set_preference(cx, |p| {
        let defaults = Preferences::default().ai;
        p.ai.target_language = defaults.target_language;
        p.ai.system_prompt = defaults.system_prompt;
        p.ai.selection_toolbar = defaults.selection_toolbar;
        p.ai.open_in_sidebar = defaults.open_in_sidebar;
        p.ai.ocr_engine = defaults.ocr_engine;
        p.ai.ocr_language = defaults.ocr_language;
        p.ai.vision_model = defaults.vision_model;
        p.ai.timeout_secs = defaults.timeout_secs;
    });
    if let Some(state) = cx.try_global::<AiSettingsCenter>().map(|g| g.0.clone()) {
        state.update(cx, |s, cx| {
            s.vision_model
                .update(cx, |input, cx| input.set_value("", cx));
            s.saved_vision_model.clear();
            s.system_prompt
                .update(cx, |input, cx| input.set_value("", cx));
            s.saved_prompt.clear();
            s.status_notice = None;
            cx.notify();
        });
    }
}

impl AiSettingsState {
    fn is_key_dirty(&self, cx: &App) -> bool {
        hash_key(self.api_key.read(cx).value()) != self.saved_key_hash
    }

    fn has_unsaved_changes(&self, cx: &App) -> bool {
        self.is_key_dirty(cx)
            || self.base_url.read(cx).value().trim() != self.saved_base_url.trim()
            || self.model.read(cx).value().trim() != self.saved_model.trim()
            || self.vision_model.read(cx).value().trim() != self.saved_vision_model.trim()
            || self.system_prompt.read(cx).value().trim() != self.saved_prompt.trim()
    }

    fn save_inputs(
        &mut self,
        reader: &Entity<Reader>,
        announce: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let base_url = self.base_url.read(cx).value().trim().to_owned();
        let model = self.model.read(cx).value().trim().to_owned();
        let vision_model = self.vision_model.read(cx).value().trim().to_owned();
        let prompt = self.system_prompt.read(cx).value().trim().to_owned();
        let key_value = self.api_key.read(cx).value().trim().to_owned();

        if self.is_key_dirty(cx) {
            ai::http::validate_api_key_header(&key_value)?;
            ai::save_api_key(&key_value)?;
            self.saved_key_hash = hash_key(&key_value);
            self.saved_key_present = !key_value.is_empty();
        }
        reader.update(cx, |r, cx| {
            r.try_set_preference(cx, |p| {
                p.ai.base_url = base_url.clone();
                p.ai.model = model.clone();
                p.ai.vision_model = vision_model.clone();
                p.ai.system_prompt = prompt.clone();
            })
        })?;
        self.saved_base_url = base_url;
        self.saved_model = model;
        self.saved_vision_model = vision_model;
        self.saved_prompt = prompt;
        if announce {
            self.status_notice = Some(tr("AI 配置已保存。").into());
        }
        cx.notify();
        Ok(())
    }

    fn apply_preset(&mut self, preset: ai::ProviderPreset, cx: &mut Context<Self>) {
        self.base_url
            .update(cx, |input, cx| input.set_value(preset.base_url, cx));
        self.model
            .update(cx, |input, cx| input.set_value(preset.model, cx));
        self.status_notice = None;
        if !matches!(self.test_status, TestStatus::Testing) {
            self.test_status = TestStatus::Idle;
        }
        cx.notify();
    }

    fn toggle_key_visibility(&mut self, cx: &mut Context<Self>) {
        self.show_key = !self.show_key;
        let secret = !self.show_key;
        self.api_key
            .update(cx, |input, cx| input.set_secret(secret, cx));
        cx.notify();
    }

    fn clear_key(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = ai::clear_api_key() {
            self.status_notice = Some(crate::tr_format!(
                "无法清除 API 密钥：{err}",
                "Could not clear the API key: {err}"
            ));
            cx.notify();
            return;
        }
        self.api_key.update(cx, |input, cx| input.clear(cx));
        self.saved_key_hash = hash_key("");
        self.saved_key_present = false;
        self.status_notice = Some(tr("已清除本机保存的 API 密钥。").into());
        cx.notify();
    }

    fn ensure_ocr_languages(&mut self, cx: &mut Context<Self>) {
        if self.ocr_languages.is_some() || self.ocr_languages_loading {
            return;
        }
        self.ocr_languages_loading = true;
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send_blocking(crate::ocr::available_languages());
        });
        cx.spawn(async move |this, cx| {
            let list = rx.recv().await.unwrap_or_default();
            let _ = this.update(cx, |s, cx| {
                s.ocr_languages = Some(list);
                s.ocr_languages_loading = false;
                cx.notify();
            });
        })
        .detach();
    }

    fn run_test(&mut self, reader: &Entity<Reader>, cx: &mut Context<Self>) {
        if matches!(self.test_status, TestStatus::Testing) {
            return;
        }
        if let Err(err) = self.save_inputs(reader, false, cx) {
            self.test_status = TestStatus::Failed(err);
            cx.notify();
            return;
        }
        let base_url = self.saved_base_url.clone();
        let model = if self.saved_model.trim().is_empty() {
            self.saved_vision_model.clone()
        } else {
            self.saved_model.clone()
        };
        let api_key = self.api_key.read(cx).value().trim().to_owned();
        let timeout_secs = reader.read(cx).prefs.ai.timeout_secs;
        let cancel = Arc::new(CancelToken::new());
        let worker_cancel = cancel.clone();

        self.test_generation = self.test_generation.wrapping_add(1);
        let generation = self.test_generation;
        self.test_cancel = Some(cancel);
        self.test_status = TestStatus::Testing;
        self.status_notice = None;
        cx.notify();

        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let outcome =
                ai::test_connection(&base_url, &api_key, &model, timeout_secs, &worker_cancel);
            let _ = tx.send_blocking(outcome);
        });

        cx.spawn(async move |this, cx| {
            let outcome = rx
                .recv()
                .await
                .unwrap_or_else(|_| TestResult::Failed(tr("连接测试线程意外中止。").into()));
            let _ = this.update(cx, |s, cx| {
                if s.test_generation != generation {
                    return;
                }
                s.test_cancel = None;
                match outcome {
                    TestResult::Connected(ms) => s.test_status = TestStatus::Success(ms),
                    TestResult::Cancelled => {
                        s.test_status = TestStatus::Idle;
                        s.status_notice = Some(tr("已取消测试。").into());
                    }
                    TestResult::Failed(err) => s.test_status = TestStatus::Failed(err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel_test(&mut self, cx: &mut Context<Self>) {
        self.test_generation = self.test_generation.wrapping_add(1);
        if let Some(cancel) = self.test_cancel.take() {
            cancel.cancel();
        }
        self.test_status = TestStatus::Idle;
        self.status_notice = Some(tr("已取消测试。").into());
        cx.notify();
    }
}

fn input_box(entity: Entity<FindInput>, focused: bool, grow: bool, colors: Colors) -> Div {
    div()
        .when(grow, |d| d.flex_1())
        .when(!grow, |d| d.w_full())
        .min_w_0()
        .px(px(10.))
        .py(px(5.))
        .bg(rgb(if focused { colors.paper } else { colors.panel }))
        .border_1()
        .rounded(px(6.))
        .border_color(rgb(if focused { colors.accent } else { colors.line }))
        .text_size(gpui::rems(13. / 16.))
        .child(entity)
}

pub(super) fn section(
    reader: &Reader,
    colors: Colors,
    window: &Window,
    cx: &Context<Reader>,
) -> Div {
    let center = cx.global::<AiSettingsCenter>().0.clone();
    let s = center.read(cx);
    let dirty = s.has_unsaved_changes(cx);
    let testing = matches!(s.test_status, TestStatus::Testing);
    let has_key = !s.api_key.read(cx).value().trim().is_empty() || s.saved_key_present;
    let reader_entity = cx.entity();

    let url_focused = s.base_url.focus_handle(cx).is_focused(window);
    let key_focused = s.api_key.focus_handle(cx).is_focused(window);
    let model_focused = s.model.focus_handle(cx).is_focused(window);
    let vision_model_focused = s.vision_model.focus_handle(cx).is_focused(window);
    let prompt_focused = s.system_prompt.focus_handle(cx).is_focused(window);

    let mut presets_row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .pt(px(4.))
        .pb(px(10.))
        .child(
            div()
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(colors.muted))
                .child(tr("常用服务预设：")),
        );
    for preset in ai::PRESETS {
        let selected = s
            .base_url
            .read(cx)
            .value()
            .trim()
            .eq_ignore_ascii_case(preset.base_url);
        let center_preset = center.clone();
        presets_row = presets_row.child(button_style(preset.label, selected, colors).on_click(
            move |_, _, cx| {
                center_preset.update(cx, |st, cx| st.apply_preset(*preset, cx));
            },
        ));
    }

    let center_toggle = center.clone();
    let center_clear = center.clone();
    let center_save = center.clone();
    let center_save_bottom = center.clone();
    let center_test = center.clone();
    let reader_save = reader_entity.clone();
    let reader_save_bottom = reader_entity.clone();
    let reader_test = reader_entity.clone();

    let mut actions = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .pt(px(10.))
        .child(
            button_style("保存配置", dirty, colors).on_click(move |_, _, cx| {
                center_save.update(cx, |st, cx| {
                    if let Err(err) = st.save_inputs(&reader_save, true, cx) {
                        st.status_notice = Some(err);
                        cx.notify();
                    }
                });
            }),
        );
    if testing {
        let center_cancel = center.clone();
        actions = actions.child(button_style("取消测试", false, colors).on_click(
            move |_, _, cx| {
                center_cancel.update(cx, |st, cx| st.cancel_test(cx));
            },
        ));
    } else {
        actions = actions.child(button_style("测试连接", false, colors).on_click(
            move |_, _, cx| {
                center_test.update(cx, |st, cx| st.run_test(&reader_test, cx));
            },
        ));
    }

    let status_text = match &s.test_status {
        TestStatus::Testing => Some((tr("正在测试连接…").to_owned(), colors.muted)),
        TestStatus::Success(ms) => Some((
            crate::tr_format!(
                "连接成功（耗时 {ms} ms）。",
                "Connection succeeded ({ms} ms)."
            ),
            colors.accent,
        )),
        TestStatus::Failed(err) => Some((err.clone(), colors.text)),
        TestStatus::Idle => s.status_notice.clone().map(|msg| (msg, colors.muted)),
    };

    let mut lang_group = choice_group(colors);
    for lang in AiTargetLanguage::ALL {
        lang_group = lang_group.child(choice(
            lang.source_label(),
            reader.prefs.ai.target_language == lang,
            colors,
            cx,
            move |r, cx| r.set_preference(cx, |p| p.ai.target_language = lang),
        ));
    }

    let prompt_empty = s.system_prompt.read(cx).value().trim().is_empty();
    let center_reset_prompt = center.clone();
    let reader_reset_prompt = reader_entity.clone();

    let mut ocr_engine_group = choice_group(colors);
    for engine in AiOcrEngine::ALL {
        ocr_engine_group = ocr_engine_group.child(choice(
            engine.source_label(),
            reader.prefs.ai.ocr_engine == engine,
            colors,
            cx,
            move |r, cx| {
                r.set_preference(cx, |p| p.ai.ocr_engine = engine);
                if engine == AiOcrEngine::WindowsLocal {
                    ensure_ocr_languages(cx);
                }
            },
        ));
    }

    let mut ocr_section = div()
        .flex()
        .flex_col()
        .child(section_label("截图识别（OCR）", colors))
        .child(row(
            colors,
            "OCR 引擎",
            #[cfg(windows)]
            "「Windows 本地 OCR」纯离线识字；「AI 视觉模型」适合公式、表格与图表，需支持 image_url 的多模态模型。",
            #[cfg(target_os = "macos")]
            "「Apple Vision 本地 OCR」纯离线识字；「AI 视觉模型」适合公式、表格与图表，需支持 image_url 的多模态模型。",
            #[cfg(target_os = "linux")]
            "「Tesseract 本地 OCR」纯离线识字（需安装 tesseract）；「AI 视觉模型」适合公式、表格与图表，需支持 image_url 的多模态模型。",
        ).child(ocr_engine_group));

    if reader.prefs.ai.ocr_engine == AiOcrEngine::WindowsLocal {
        let mut lang_choices = choice_group(colors);
        lang_choices = lang_choices.child(choice(
            "自动（系统语言）",
            reader.prefs.ai.ocr_language.trim().is_empty(),
            colors,
            cx,
            |r, cx| r.set_preference(cx, |p| p.ai.ocr_language.clear()),
        ));
        if let Some(langs) = &s.ocr_languages {
            for info in langs {
                let tag = info.tag.clone();
                let active = reader.prefs.ai.ocr_language.eq_ignore_ascii_case(&tag);
                let click_tag = tag.clone();
                lang_choices = lang_choices.child(
                    div()
                        .id(SharedString::from(format!("ocr-lang-{tag}")))
                        .tab_index(0)
                        .h(px(23.))
                        .px(px(7.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .cursor_pointer()
                        .text_size(gpui::rems(12. / 16.))
                        .border_1()
                        .border_color(rgb(if active { colors.line } else { colors.panel }))
                        .bg(rgb(if active { colors.paper } else { colors.panel }))
                        .text_color(rgb(if active { colors.text } else { colors.muted }))
                        .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .hover(move |style| {
                            style
                                .bg(rgb(colors.selected))
                                .border_color(rgb(colors.line))
                        })
                        .focus(move |style| style.border_color(rgb(colors.accent)))
                        .on_click(cx.listener(move |r, _, _, cx| {
                            let value = click_tag.clone();
                            r.set_preference(cx, move |p| p.ai.ocr_language = value.clone());
                        }))
                        .child(info.display_name.clone()),
                );
            }
        }
        let empty_langs = s
            .ocr_languages
            .as_ref()
            .is_some_and(|langs| langs.is_empty());
        let loading_langs = s.ocr_languages.is_none();
        ocr_section = ocr_section.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .py(px(11.))
                .border_b_1()
                .border_color(rgb(colors.line))
                .child(
                    div()
                        .text_size(gpui::rems(13. / 16.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr("本地 OCR 语言")),
                )
                .child(lang_choices)
                .when(loading_langs, |d| {
                    d.child(
                        div()
                            .text_size(gpui::rems(12. / 16.))
                            .text_color(rgb(colors.muted))
                            .child(tr("正在检测系统 OCR 语言包…")),
                    )
                })
                .when(empty_langs, |d| {
                    d.child(
                        div()
                            .text_size(gpui::rems(12. / 16.))
                            .text_color(rgb(colors.muted))
                            .child(tr({
                                #[cfg(windows)]
                                {
                                    "当前系统未检测到 Windows OCR 语言包，请在系统「设置 → 时间和语言」安装语言包，或切换为「AI 视觉模型」。"
                                }
                                #[cfg(target_os = "macos")]
                                {
                                    "未能读取系统 Apple Vision OCR 语言列表，请检查系统语言设置，或切换为「AI 视觉模型」。"
                                }
                                #[cfg(target_os = "linux")]
                                {
                                    "未检测到 Tesseract OCR（或缺少语言包），请安装 tesseract-ocr 与 tesseract-ocr-chi-sim / tesseract-ocr-eng，或切换为「AI 视觉模型」。"
                                }
                            })),
                    )
                }),
        );
    } else {
        ocr_section = ocr_section.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .py(px(11.))
                .border_b_1()
                .border_color(rgb(colors.line))
                .child(
                    div()
                        .text_size(gpui::rems(13. / 16.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr("视觉模型名称（可选）")),
                )
                .child(input_box(
                    s.vision_model.clone(),
                    vision_model_focused,
                    false,
                    colors,
                ))
                .child(
                    div()
                        .text_size(gpui::rems(12. / 16.))
                        .text_color(rgb(colors.muted))
                        .child(tr(
                            "留空则复用上方的默认模型名称；若默认模型不支持识图，可在此单独指定多模态模型。",
                        )),
                ),
        );
    }

    div()
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(section_label("接口配置（OpenAI 兼容）", colors))
        .child(presets_row)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pb(px(12.))
                .border_b_1()
                .border_color(rgb(colors.line))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(gpui::rems(13. / 16.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(tr("接口 Base URL")),
                        )
                        .child(input_box(s.base_url.clone(), url_focused, false, colors)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(gpui::rems(13. / 16.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(tr("API 密钥")),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(input_box(s.api_key.clone(), key_focused, true, colors))
                                .child(
                                    button_style(
                                        if s.show_key { "隐藏" } else { "显示" },
                                        false,
                                        colors,
                                    )
                                    .on_click(move |_, _, cx| {
                                        center_toggle.update(cx, |st, cx| {
                                            st.toggle_key_visibility(cx)
                                        });
                                    }),
                                )
                                .when(has_key, |row| {
                                    row.child(button_style("清除密钥", false, colors).on_click(
                                        move |_, _, cx| {
                                            center_clear.update(cx, |st, cx| st.clear_key(cx));
                                        },
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .text_size(gpui::rems(12. / 16.))
                                .text_color(rgb(colors.muted))
                                .child(tr({
                                    #[cfg(windows)]
                                    {
                                        "密钥使用 Windows DPAPI 加密保存在本机，不会明文写入配置文件；本地 Ollama 等无需密钥的服务可留空。"
                                    }
                                    #[cfg(target_os = "macos")]
                                    {
                                        "密钥使用 macOS 钥匙串派生的本机加密密钥加密保存，不会明文写入配置文件；本地 Ollama 等无需密钥的服务可留空。"
                                    }
                                    #[cfg(all(unix, not(target_os = "macos")))]
                                    {
                                        "密钥使用本机安全密钥（Secret Service / 0600 密钥文件）加密保存，不会明文写入配置文件；本地 Ollama 等无需密钥的服务可留空。"
                                    }
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(gpui::rems(13. / 16.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(tr("模型名称")),
                        )
                        .child(input_box(s.model.clone(), model_focused, false, colors)),
                )
                .child(actions)
                .when_some(status_text, |d, (msg, color)| {
                    d.child(
                        div()
                            .text_size(gpui::rems(12. / 16.))
                            .text_color(rgb(color))
                            .child(msg),
                    )
                }),
        )
        .child(section_label("翻译偏好", colors))
        .child(
            row(
                colors,
                "默认目标语言",
                "「自动互译」会在检测到中文段落时译为英文，其余段落译为简体中文。",
            )
            .child(lang_group),
        )
        .child(toggle(
            colors,
            "划词后自动弹出快捷工具条",
            "拖选文本后在选区附近显示快捷按钮，可直接触发 AI 翻译、复制或高亮。",
            reader.prefs.ai.selection_toolbar,
            true,
            cx,
            |p, on| p.ai.selection_toolbar = on,
        ))
        .child(toggle(
            colors,
            "翻译结果默认在右侧边栏打开",
            "开启后，划词翻译与截图识别/翻译会直接停靠在右侧边栏，方便对照原文阅读。",
            reader.prefs.ai.open_in_sidebar,
            true,
            cx,
            |p, on| p.ai.open_in_sidebar = on,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .py(px(11.))
                .border_b_1()
                .border_color(rgb(colors.line))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(gpui::rems(13. / 16.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(tr("自定义系统提示词（可选）")),
                        )
                        .when(!prompt_empty, |hdr| {
                            hdr.child(button_style("恢复默认提示词", false, colors).on_click(
                                move |_, _, cx| {
                                    reader_reset_prompt.update(cx, |r, cx| {
                                        r.set_preference(cx, |p| p.ai.system_prompt.clear());
                                    });
                                    center_reset_prompt.update(cx, |st, cx| {
                                        st.system_prompt
                                            .update(cx, |input, cx| input.clear(cx));
                                        st.saved_prompt.clear();
                                        cx.notify();
                                    });
                                },
                            ))
                        }),
                )
                .child(
                    div()
                        .h(px(92.))
                        .px_2()
                        .py_1()
                        .bg(rgb(colors.panel))
                        .border_1()
                        .rounded(px(4.))
                        .border_color(rgb(if prompt_focused {
                            colors.accent
                        } else {
                            colors.line
                        }))
                        .text_size(gpui::rems(13. / 16.))
                        .child(s.system_prompt.clone()),
                ),
        )
        .child(ocr_section)
        .when(dirty, |d| {
            d.child(
                div()
                    .mt(px(10.))
                    .px_3()
                    .py_2()
                    .rounded(px(5.))
                    .bg(rgb(colors.panel))
                    .border_1()
                    .border_color(rgb(colors.line))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(gpui::rems(12. / 16.))
                            .text_color(rgb(colors.muted))
                            .child(tr("有未保存的文本修改（关闭窗口也会自动保存）")),
                    )
                    .child(
                        button_style_id("ai-save-bottom", "保存配置", true, colors).on_click(
                            move |_, _, cx| {
                            center_save_bottom.update(cx, |st, cx| {
                                if let Err(err) = st.save_inputs(&reader_save_bottom, true, cx) {
                                    st.status_notice = Some(err);
                                    cx.notify();
                                }
                            });
                        },
                    )),
            )
        })
        .child(
            div()
                .pt(px(12.))
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(colors.muted))
                .child(tr(
                    "隐私说明：PaperSail 不会主动上传文档内容；仅在你主动点击「AI 翻译」「截图识别/翻译」（使用 AI 视觉模型时）或「测试连接」时，才会将所选文本或截图发往上方配置的接口地址。",
                )),
        )
}
