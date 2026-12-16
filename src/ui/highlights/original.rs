use super::*;
use crate::i18n::tr;

impl Reader {
    pub(in crate::ui) fn save_original(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening || self.unlock.is_some() {
            return;
        }
        if self.draft_recovery_blocked() {
            self.annotations.save_error = Some(crate::tr_format!(
                "原批注草稿未能恢复，写回会使它失效。请将当前修改另存为副本。",
                "The original draft could not be restored. Save a copy to keep that draft recoverable."
            ));
            cx.notify();
            return;
        }
        if self.tools.export.is_some() {
            self.message = tr("请在当前导出完成后保存到原文件。").into();
            cx.notify();
            return;
        }
        if self.saving_annotations()
            || !self.apply_annotation_drafts(cx)
            || !self.has_edits_to_save()
        {
            return;
        }
        let Some(source) = self.path.clone() else {
            return;
        };
        let prompt = w.prompt(
            PromptLevel::Warning,
            tr("保存到原文件？"),
            Some(&crate::tr_format!(
                "将当前修改写入 {}。",
                "Write your changes to {}.",
                source.display()
            )),
            &[
                PromptButton::ok(tr("保存到原文件")),
                PromptButton::cancel(tr("取消")),
            ],
            cx,
        );
        self.annotations.saving = Some(SaveTarget::Original);
        self.annotations.save_error = None;
        self.message.clear();
        self.next_id += 1;
        let next_id = self.next_id;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result: Result<Option<_>, String> = async {
                if prompt.await.ok() != Some(0) {
                    return Ok(None);
                }
                let dir = tempfile::Builder::new()
                    .prefix(".papersail-save-")
                    .tempdir_in(source.parent().ok_or(tr("原文件路径无效"))?)
                    .map_err(|e| {
                        crate::tr_format!(
                            "无法在原文件目录创建工作副本：{e}",
                            "Could not create a working copy in the original folder: {e}"
                        )
                    })?;
                let stage = dir.path().join("new.pdf");
                let export = this
                    .update(cx, |r, cx| {
                        let (marks, notes, edits) = r.annotations.snapshot();
                        r.export_with_forms(
                            stage,
                            marks,
                            notes,
                            edits,
                            r.annotations.graphics().cloned().collect(),
                            cx,
                        )
                    })
                    .map_err(|e| e.to_string())?;
                export.await.map_err(|_| tr("PDF 工作线程已停止"))??;
                let replace = this
                    .update(cx, |r, _| {
                        r.worker.commit_original(r.document_id, next_id, dir)
                    })
                    .map_err(|e| e.to_string())?;
                let committed = replace.await.map_err(|_| tr("PDF 工作线程已停止"))??;
                let next_draft = match committed.0 {
                    Some(key) => {
                        cx.background_executor()
                            .spawn(async move { draft::LoadedDraft::load(key) })
                            .await
                    }
                    None => None,
                };
                Ok(Some((committed.1, next_draft)))
            }
            .await;
            let _ = this.update_in(cx, |r, w, cx| {
                r.annotations.saving = None;
                match result {
                    Ok(Some((properties, next_draft))) => {
                        let old_store = r.markup.recovery.clone();
                        let cleanup = r.clear_markup_draft();
                        if cleanup.is_err() {
                            r.retain_pending_draft_cleanup(old_store);
                        }
                        r.document_id = next_id;
                        r.end_snapshot();
                        r.properties = properties;
                        r.reset_images(Some(w), cx);
                        r.release_thumbnails(w, cx);
                        r.cancel_page_interaction();
                        r.annotations = Default::default();
                        r.notes = Default::default();
                        r.tools = Default::default();
                        r.selection = Default::default();
                        r.dismiss_search(cx);
                        r.message.clear();
                        r.markup.reset_summary();
                        r.restore_markup_draft(next_draft, cx);
                        if r.annotations_sidebar_open() {
                            r.load_summary(cx);
                        }
                        let mut message = tr("已保存到原文件。").to_owned();
                        if let Err(error) = cleanup {
                            message.push(' ');
                            message.push_str(&error);
                        }
                        if !r.message.is_empty() {
                            message.push(' ');
                            message.push_str(&r.message);
                        }
                        r.message = message;
                        cx.emit(TabRequest::AnnotationsChanged(r.annotations_dirty()));
                    }
                    Ok(None) => {}
                    Err(e) => r.annotations.save_error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
