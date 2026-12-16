use super::*;
use crate::dictionary::Dictionary;

#[derive(Default)]
enum PackStatus {
    #[default]
    Unloaded,
    Loading,
    Ready,
    Failed(String),
}

#[derive(Default)]
enum CustomStatus {
    #[default]
    Unloaded,
    Loading,
    Ready,
    Importing,
}

#[derive(Default)]
pub(crate) struct LookupState {
    pub(crate) dictionary: Dictionary,
    status: PackStatus,
    custom: CustomStatus,
    custom_message: String,
}

impl LookupState {
    pub(crate) fn missing_word_hint(&self) -> &'static str {
        match self.status {
            PackStatus::Loading => tr("正在读取本地词库…"),
            PackStatus::Failed(_) => tr("内置词库尚未就绪，可在「词典与查词」设置中重试。"),
            _ => tr("本地词典暂无释义"),
        }
    }

    pub(crate) fn ensure_loaded(&mut self, cx: &mut Context<Self>) {
        self.load_custom(cx);
        if matches!(self.status, PackStatus::Unloaded) {
            self.start(cx);
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if matches!(self.status, PackStatus::Loading | PackStatus::Ready) {
            return;
        }
        self.status = PackStatus::Loading;
        cx.notify();
        cx.spawn(async |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { Dictionary::load_bundled() })
                .await;
            let _ = this.update(cx, |state, cx| {
                match result {
                    Ok(entries) => {
                        state.dictionary.bundled = entries;
                        state.status = PackStatus::Ready;
                    }
                    Err(error) => state.status = PackStatus::Failed(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn custom_unloaded(&self) -> bool {
        matches!(self.custom, CustomStatus::Unloaded)
    }

    pub(super) fn load_custom(&mut self, cx: &mut Context<Self>) {
        if !self.custom_unloaded() {
            return;
        }
        self.custom = CustomStatus::Loading;
        cx.spawn(async |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { Dictionary::load() })
                .await;
            let _ = this.update(cx, |state, cx| {
                state.custom = CustomStatus::Ready;
                match result {
                    Ok(dictionary) => state.dictionary.replace_custom(dictionary),
                    Err(error) => state.custom_message = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn import_custom(&mut self, folder: bool, cx: &mut Context<Self>) {
        if !matches!(self.custom, CustomStatus::Ready) {
            return;
        }
        self.custom = CustomStatus::Importing;
        self.custom_message.clear();
        cx.notify();
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(
                tr(if folder {
                    "导入词典目录"
                } else {
                    "导入词表"
                })
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            let outcome: Result<Option<Dictionary>, String> = async {
                let paths = selection
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                let Some(path) = paths.and_then(|mut p| p.pop()) else {
                    return Ok(None);
                };
                cx.background_executor()
                    .spawn(async move {
                        let mut dictionary = Dictionary::default();
                        dictionary.import_custom(&path)?;
                        Ok(Some(dictionary))
                    })
                    .await
            }
            .await;
            let _ = this.update(cx, |state, cx| {
                state.custom = CustomStatus::Ready;
                match outcome {
                    Ok(Some(dictionary)) => state.dictionary.replace_custom(dictionary),
                    Err(error) => state.custom_message = error,
                    Ok(None) => (),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_custom(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.custom, CustomStatus::Ready) {
            return;
        }
        self.custom = CustomStatus::Loading;
        self.custom_message.clear();
        cx.notify();
        cx.spawn(async |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async { Dictionary::remove_custom_files() })
                .await;
            let _ = this.update(cx, |state, cx| {
                state.custom = CustomStatus::Ready;
                match outcome {
                    Ok(()) => state.dictionary.clear_custom(),
                    Err(error) => state.custom_message = error,
                }
                cx.notify();
            });
        })
        .detach();
    }
}

pub(super) fn section(colors: Colors, reader: &Reader, cx: &Context<Reader>) -> Div {
    let state = reader.dictionary.read(cx);
    let pack_hint = match &state.status {
        PackStatus::Unloaded => crate::tr_format!(
            "内置英汉词典和汉语词典，首次查词时离线加载。",
            "The built-in English–Chinese and Chinese dictionaries load offline on first lookup."
        ),
        PackStatus::Loading => tr("正在加载本地词库…").into(),
        PackStatus::Ready => crate::tr_format!(
            "词库已就绪，可离线查询 {} 个词条。",
            "Ready for offline lookup with {} entries.",
            state.dictionary.bundled.len()
        ),
        PackStatus::Failed(message) => {
            crate::tr_format!("词库未就绪：{message}", "Dictionary unavailable: {message}")
        }
    };
    let pack = row_with_detail(colors, "内置文字词典", pack_hint).when(
        matches!(state.status, PackStatus::Failed(_)),
        |r| {
            r.child(button("重试", false, colors, cx, |r, cx| {
                r.dictionary.update(cx, |state, cx| state.start(cx))
            }))
        },
    );
    let lookup_key = reader
        .prefs
        .shortcuts
        .display_primary(crate::shortcuts::ShortcutAction::LookupSelection);
    let lookup_hint = if lookup_key.is_empty() {
        tr("也可选中单词或短语，右键查词。").to_owned()
    } else {
        crate::tr_format!(
            "也可选中单词或短语，右键查词或按 {lookup_key}。",
            "You can also select a word or phrase and right-click to look it up, or press {lookup_key}."
        )
    };
    let panel = div()
        .flex()
        .flex_col()
        .child(section_label("划词与词条", colors))
        .child(super::toggle_with_detail(
            colors,
            "双击英文单词查词",
            lookup_hint,
            reader.prefs.lookup_enabled,
            true,
            cx,
            |p, on| p.lookup_enabled = on,
        ))
        .child(toggle(
            colors,
            "匹配单词原形",
            "例如将 sediments 还原为 sediment。",
            reader.prefs.match_lemma,
            true,
            cx,
            |p, on| p.match_lemma = on,
        ))
        .child(toggle(
            colors,
            "显示音标",
            "在含有发音信息的词条旁显示音标。",
            reader.prefs.show_phonetic,
            true,
            cx,
            |p, on| p.show_phonetic = on,
        ));
    let custom_hint = match state.custom {
        CustomStatus::Loading => tr("正在读取自定义词表…").into(),
        CustomStatus::Importing => tr("正在导入自定义词表…").into(),
        _ if !state.custom_message.is_empty() => state.custom_message.clone(),
        _ => crate::tr_format!(
            "已导入 {} 个词头。可选择 UTF-8 TSV、Sumatra 的 .idx 或 .dat 文件，或导入整个词典目录。新词表将替换现有词表。",
            "{} lookup keys. Choose a UTF-8 TSV, a Sumatra .idx or .dat file, or a dictionary folder. Importing replaces the current list.",
            state.dictionary.custom_len()
        ),
    };
    let custom = row_with_detail(
        Colors {
            compact: true,
            ..colors
        },
        "自定义词表",
        custom_hint,
    )
    .when(matches!(state.custom, CustomStatus::Ready), |r| {
        r.child(
            div()
                .w_full()
                .flex_none()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(button("导入词表", false, colors, cx, |r, cx| {
                    r.dictionary
                        .update(cx, |state, cx| state.import_custom(false, cx))
                }))
                .child(button("导入词典目录", false, colors, cx, |r, cx| {
                    r.dictionary
                        .update(cx, |state, cx| state.import_custom(true, cx))
                }))
                .when(state.dictionary.custom_len() > 0, |d| {
                    d.child(button(
                        "移除自定义词表",
                        false,
                        colors,
                        cx,
                        |r, cx| r.dictionary.update(cx, |state, cx| state.remove_custom(cx)),
                    ))
                }),
        )
    });
    panel
        .child(section_label("本地词库", colors))
        .child(pack)
        .child(custom)
}
