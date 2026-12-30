use super::*;
use crate::i18n::tr;
pub(super) use crate::pdf::doc_tools::forms::edits::FormEdit;
use crate::{
    find_input::FindInput,
    pdf::OutputTarget,
    pdf::doc_tools::{Job, forms::edits::FormEdits, page_range},
};
use std::path::Path;

mod panel;

#[derive(Default)]
pub(super) struct DocumentTools {
    pub(super) visible: bool,
    busy: bool,
    print_dialog_active: bool,
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    task: Option<Task<()>>,
    pub(super) export: Option<Rc<()>>,
    panel: Panel,
    scroll: ScrollHandle,
    pub(super) range: Option<Entity<FindInput>>,
    rotation: i32,
    append: Vec<PathBuf>,
    actual: bool,
    hide_annots: bool,
    edits: FormEdits,
    saved: FormEdits,
    pub(super) status: String,
}
#[derive(Default, PartialEq)]
enum Panel {
    #[default]
    Actions,
    Properties,
    Print,
    Organize,
}

pub(super) fn working_directory() -> Result<tempfile::TempDir, String> {
    // A portable installation can run under a Windows profile with a stale TEMP.
    // Keep working copies in a unique, automatically removed profile directory.
    let profile = crate::preferences::data_dir().and_then(|p| {
        std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
        tempfile::Builder::new()
            .prefix("working-")
            .tempdir_in(p)
            .map_err(|e| e.to_string())
    });
    profile.or_else(|profile_error| {
        tempfile::tempdir().map_err(|e| {
            crate::tr_format!(
                "无法创建工作副本目录：{profile_error}；{e}",
                "Could not create a working folder: {profile_error}; {e}"
            )
        })
    })
}
impl Reader {
    pub(super) fn cancel_document_tool(&mut self, cx: &mut Context<Self>) {
        if let Some(flag) = self.tools.cancel.take() {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.tools.task = None;
        self.tools.export = None;
        self.tools.busy = false;
        self.tools.status = tr("已取消操作").into();
        self.message = self.tools.status.clone();
        cx.notify();
    }

    pub(super) fn forms_dirty(&self) -> bool {
        self.tools.edits != self.tools.saved
    }

    pub(super) fn has_form_changes(&self) -> bool {
        !self.tools.edits.is_empty()
    }

    pub(super) fn tools_busy(&self) -> bool {
        self.tools.busy || self.tools.print_dialog_active || self.tools.export.is_some()
    }
    pub(super) fn mark_forms_saved(&mut self) {
        self.tools.saved = self.tools.edits.clone();
    }
    pub(super) fn form_draft_snapshot(&self) -> (Vec<(usize, i32, String)>, Vec<FormEdit>) {
        (
            self.tools.edits.legacy.clone(),
            self.tools.edits.logical.values().cloned().collect(),
        )
    }
    pub(super) fn restore_form_draft(
        &mut self,
        legacy: Vec<(usize, i32, String)>,
        changes: Vec<FormEdit>,
    ) {
        self.tools.edits = FormEdits::restore(self.count, legacy, changes);
        self.tools.saved = FormEdits::default();
    }

    pub(super) fn export_with_forms(
        &self,
        path: PathBuf,
        highlights: Vec<crate::pdf::highlights::Highlight>,
        notes: Vec<crate::pdf::notes::Note>,
        edits: Vec<crate::pdf::notes::NoteTextEdit>,
        graphics: Vec<crate::pdf::graphics::Graphic>,
        cx: &mut Context<Self>,
    ) -> futures_channel::oneshot::Receiver<Result<(), String>> {
        let mark_edits = self.annotations.mark_edits();
        if !self.has_form_changes() {
            return self.worker.export_markup(
                self.document_id,
                path,
                crate::reader::MarkupBatch {
                    highlights,
                    notes,
                    edits,
                    graphics,
                    mark_edits,
                },
            );
        }
        let (tx, rx) = futures_channel::oneshot::channel();
        let output = match OutputTarget::capture(&path) {
            Ok(output) => output,
            Err(error) => {
                let _ = tx.send(Err(error));
                return rx;
            }
        };
        let tmp = match working_directory() {
            Ok(d) => d,
            Err(e) => {
                let _ = tx.send(Err(e.to_string()));
                return rx;
            }
        };
        let staged = tmp.path().join("annotated.pdf");
        let mut updates = self.tools.edits.updates();
        // The staged PDF has already removed these /Annots entries when the
        // form worker resolves its widget indices.
        let mut removed = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for change in &mark_edits {
            if change.color.is_none() {
                removed.entry(change.page).or_default().push(change.index);
            }
        }
        for indices in removed.values_mut() {
            indices.sort_unstable();
        }
        for (page, widgets) in &mut updates {
            if let Some(indices) = removed.get(page) {
                for (index, _) in widgets {
                    *index -= indices.partition_point(|&i| i < *index as usize) as i32;
                }
            }
        }
        let pending = self.worker.export_markup(
            self.document_id,
            staged.clone(),
            crate::reader::MarkupBatch {
                highlights,
                notes,
                edits,
                graphics,
                mark_edits,
            },
        );
        let doc_id = self.document_id;
        cx.spawn(async move |this, cx| {
            let _tmp = tmp;
            let result = async {
                pending.await.map_err(|_| tr("文档已关闭").to_owned())??;
                let task = this
                    .update(cx, |r, _| {
                        (r.document_id == doc_id).then(|| {
                            r.worker.document_tool(
                                r.document_id,
                                Some(staged),
                                Job::Fill { updates, output },
                            )
                        })
                    })
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| tr("文档已切换").to_owned())?;
                task.await.map_err(|_| tr("文档工具已停止").to_owned())??;
                Ok(())
            }
            .await;
            let _ = tx.send(result);
        })
        .detach();
        rx
    }
    pub(super) fn prepare_tool_panel(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.prepare_reader_overlay(cx) {
            return false;
        }
        self.stop_drawing();
        true
    }

    pub(super) fn prepare_reader_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        if (self.saving_annotations() && (self.note_draft_dirty() || self.text_box_dirty()))
            || !self.apply_annotation_drafts(cx)
        {
            return false;
        }
        self.notes = Default::default();
        self.palette.mode = None;
        self.markup.close_panel();
        self.end_snapshot();
        self.cancel_page_interaction();
        true
    }
    fn try_open_doc_tools(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.count == 0 || !self.prepare_tool_panel(cx) {
            return false;
        }
        if !self.tools.busy {
            self.tools.panel = Panel::Actions;
            self.tools.scroll.set_offset(Point::default());
            self.tools.status.clear();
        }
        self.tools.visible = true;
        w.focus(&self.focus);
        cx.notify();
        true
    }
    pub(super) fn open_doc_tools(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let _ = self.try_open_doc_tools(w, cx);
    }
    pub(super) fn doc_tools_visible(&self) -> bool {
        self.tools.visible
    }
    pub(super) fn toggle_doc_tools(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.tools.visible {
            self.close_doc_tools(w, cx);
        } else {
            self.open_doc_tools(w, cx);
        }
    }
    pub(super) fn dismiss_doc_tools(&mut self) {
        self.tools.visible = false;
    }
    pub(super) fn show_properties(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.path.is_some() && !self.tools.busy && self.try_open_doc_tools(w, cx) {
            self.tools.panel = Panel::Properties;
        }
    }
    fn close_doc_tools(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_doc_tools();
        w.focus(&self.focus);
        cx.notify();
    }
    pub(super) fn doc_tools_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &event.keystroke;
        if !self.tools.visible {
            return false;
        }
        if k.key == "escape" && !k.modifiers.control && !k.modifiers.platform {
            if self
                .tools
                .range
                .as_ref()
                .is_some_and(|i| i.focus_handle(cx).is_focused(w) && i.read(cx).is_composing())
            {
                return true;
            }
            self.close_doc_tools(w, cx);
            cx.stop_propagation();
            return true;
        }
        if k.key == "tab" && !k.modifiers.control && !k.modifiers.platform {
            if k.modifiers.shift {
                w.focus_prev();
            } else {
                w.focus_next();
            }
            w.prevent_default();
            cx.stop_propagation();
            return true;
        }
        let typing = self
            .tools
            .range
            .as_ref()
            .is_some_and(|i| i.focus_handle(cx).is_focused(w));
        if !typing && !k.modifiers.modified() && ScrollBar::scroll_key(&self.tools.scroll, &k.key) {
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        if typing
            && self
                .tools
                .range
                .as_ref()
                .is_some_and(|i| i.read(cx).is_composing())
        {
            return true;
        }
        if self.prefs.shortcuts.matches_in_context(
            crate::shortcuts::ShortcutAction::ToggleCommandPalette,
            k,
            typing,
        ) {
            if !event.is_held {
                self.open_palette(w, cx);
            }
            cx.stop_propagation();
            return true;
        }
        if self.prefs.shortcuts.matches_in_context(
            crate::shortcuts::ShortcutAction::Find,
            k,
            typing,
        ) {
            self.show_search(w, cx);
            cx.stop_propagation();
            return true;
        }
        // The text controls receive native character/IME input. Keep navigation
        // shortcuts from flipping the underlying PDF while the tool has focus.
        !self.prefs.shortcuts.matches_any_non_typing(
            k,
            &[
                crate::shortcuts::ShortcutAction::NextTab,
                crate::shortcuts::ShortcutAction::PrevTab,
                crate::shortcuts::ShortcutAction::CloseTab,
                crate::shortcuts::ShortcutAction::OpenPdf,
                crate::shortcuts::ShortcutAction::QuickOpen,
                crate::shortcuts::ShortcutAction::SaveAnnotatedCopy,
            ],
        )
    }
    pub(super) fn print_document(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_document_tool(cx) {
            return;
        }
        if self.properties.permissions & 4 == 0 {
            self.tool_error(tr("文档权限不允许打印").into(), cx);
            return;
        }
        #[cfg(windows)]
        {
            let doc_id = self.document_id;
            let count = self.count;
            let actual_size = self.tools.actual;
            let annotations = !self.tools.hide_annots;
            let title = self
                .path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "PaperSail".into());
            let (tx, rx) = futures_channel::oneshot::channel();
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            self.tools.cancel = Some(cancel.clone());
            self.tools.print_dialog_active = true;
            self.tools.busy = true;
            self.tools.status = tr("选择打印机…").into();
            self.message = self.tools.status.clone();
            cx.notify();
            std::thread::spawn(move || {
                let _ = tx.send(crate::pdf::doc_tools::print::choose_print(count));
            });
            self.tools.task = Some(cx.spawn(async move |this, cx| {
                let choice = rx.await;
                let _ = this.update(cx, |r, cx| {
                    r.tools.print_dialog_active = false;
                    r.tools.busy = false;
                    r.tools.task = None;
                    if r.document_id != doc_id || cancel.load(std::sync::atomic::Ordering::Relaxed)
                    {
                        cx.notify();
                        return;
                    }
                    match choice {
                        Ok(Ok(Some(prepared))) => {
                            r.run_print(prepared, actual_size, annotations, title, cx)
                        }
                        Ok(Ok(None)) => {
                            r.tools.cancel = None;
                            r.tools.status = tr("已取消打印").into();
                            r.message = r.tools.status.clone();
                            cx.notify();
                        }
                        Ok(Err(error)) => {
                            r.tools.cancel = None;
                            r.tool_error(error, cx);
                        }
                        Err(_) => {
                            r.tools.cancel = None;
                            r.tool_error(tr("文档工具已停止").into(), cx);
                        }
                    }
                });
            }));
        }
        #[cfg(not(windows))]
        {
            self.print_document_non_windows(cx);
        }
    }

    #[cfg(not(windows))]
    fn print_document_non_windows(&mut self, cx: &mut Context<Self>) {
        if !self.apply_annotation_drafts(cx) {
            return;
        }
        let Some(source_path) = self.path.clone() else {
            return;
        };
        let doc_id = self.document_id;
        let actual_size = self.tools.actual;
        let annotations = !self.tools.hide_annots;
        let title = source_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "PaperSail".into());
        let needs_snapshot = self.annotations.has_annotations() || self.has_form_changes();
        let dir = match working_directory() {
            Ok(d) => d,
            Err(e) => {
                self.tool_error(e, cx);
                return;
            }
        };
        let working_pdf = dir.path().join("working.pdf");
        let printable_pdf = dir.path().join("printable.pdf");
        let snapshot = needs_snapshot.then(|| self.export_working_copy(working_pdf.clone(), cx));
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.tools.cancel = Some(cancel);
        self.tools.export = Some(Rc::new(()));
        self.tools.busy = true;
        self.tools.status = tr("正在准备打印…").into();
        self.message = self.tools.status.clone();
        cx.notify();

        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let outcome: Result<Option<String>, String> = async {
                if let Some(snap) = snapshot {
                    snap.await.map_err(|_| tr("文档已关闭").to_owned())??;
                }
                let src = if needs_snapshot {
                    working_pdf
                } else {
                    source_path
                };
                let prep_src = src.clone();
                let prep_dst = printable_pdf.clone();
                cx.background_executor()
                    .spawn(async move {
                        crate::pdf::doc_tools::print::prepare_printable_pdf(
                            &prep_src,
                            annotations,
                            &prep_dst,
                        )
                    })
                    .await?;
                #[cfg(target_os = "macos")]
                {
                    cx.background_executor()
                        .spawn(async move {
                            crate::pdf::doc_tools::print::print_pdf_file(
                                &printable_pdf,
                                &title,
                                actual_size,
                            )
                        })
                        .await
                }
                #[cfg(target_os = "linux")]
                {
                    cx.background_executor()
                        .spawn(async move {
                            crate::pdf::doc_tools::print::print_pdf_file_async(
                                &printable_pdf,
                                &title,
                                actual_size,
                            )
                            .await
                        })
                        .await
                }
                #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                {
                    Err("Printing is not supported on this platform.".into())
                }
            }
            .await;
            drop(dir);
            let _ = this.update(cx, |r, cx| {
                if r.document_id == doc_id {
                    r.tools.busy = false;
                    r.tools.task = None;
                    r.tools.export = None;
                    r.tools.cancel = None;
                    r.tools.status = match outcome {
                        Ok(Some(msg)) => msg,
                        Ok(None) => tr("已取消打印").into(),
                        Err(err) => err,
                    };
                    r.message = r.tools.status.clone();
                    cx.notify();
                }
            });
        }));
    }

    #[cfg(windows)]
    fn run_print(
        &mut self,
        prepared: crate::pdf::doc_tools::print::PreparedPrint,
        actual_size: bool,
        annotations: bool,
        title: String,
        cx: &mut Context<Self>,
    ) {
        if !self.can_start_document_tool(cx) || !self.apply_annotation_drafts(cx) {
            return;
        }
        let doc_id = self.document_id;
        let needs_snapshot = self.annotations.has_annotations() || self.has_form_changes();
        let dir = if needs_snapshot {
            match working_directory() {
                Ok(d) => Some(d),
                Err(e) => {
                    self.tool_error(e, cx);
                    return;
                }
            }
        } else {
            None
        };
        let path = dir.as_ref().map(|d| d.path().join("working.pdf"));
        let snapshot = path.clone().map(|p| self.export_working_copy(p, cx));
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.tools.cancel = Some(cancel.clone());
        self.tools.export = Some(Rc::new(()));
        self.tools.busy = true;
        self.tools.status = tr("正在处理…").into();
        self.message = self.tools.status.clone();
        cx.notify();
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let outcome = async {
                if let Some(snapshot) = snapshot {
                    snapshot.await.map_err(|_| tr("文档已关闭").to_owned())??;
                }
                let sender = this
                    .update(cx, |r, _| {
                        (r.document_id == doc_id).then(|| r.worker.print_handle())
                    })
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| tr("文档已切换").to_owned())?;
                let (tx, rx) = futures_channel::oneshot::channel();
                std::thread::spawn(move || {
                    struct EndPrintGuard {
                        sender: crate::reader::PrintSender,
                        _dir: Option<tempfile::TempDir>,
                    }
                    impl Drop for EndPrintGuard {
                        fn drop(&mut self) {
                            // Release the worker's file/mapping handle before dropping _dir.
                            self.sender.end_print_blocking();
                        }
                    }
                    let guard = EndPrintGuard { sender, _dir: dir };
                    let res = crate::pdf::doc_tools::print::print_with_renderer(
                        prepared,
                        &title,
                        actual_size,
                        &|| cancel.load(std::sync::atomic::Ordering::Relaxed),
                        |page| {
                            guard.sender.render_page_blocking(
                                doc_id,
                                path.clone(),
                                page,
                                annotations,
                            )
                        },
                    );
                    drop(guard);
                    let _ = tx.send(res);
                });
                rx.await.map_err(|_| tr("文档工具已停止").to_owned())?
            }
            .await;
            let _ = this.update(cx, |r, cx| {
                if r.document_id == doc_id {
                    r.tools.busy = false;
                    r.tools.task = None;
                    r.tools.export = None;
                    r.tools.cancel = None;
                    r.tools.status = match outcome {
                        Ok(message) | Err(message) => message,
                    };
                    r.message = r.tools.status.clone();
                    cx.notify();
                }
            });
        }));
    }
    fn organize(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tools.visible = true;
        self.tools.panel = Panel::Organize;
        self.tools.scroll.set_offset(Point::default());
        self.tools.status.clear();
        if self.tools.range.is_none() {
            self.tools.range = Some(cx.new(|cx| {
                FindInput::field(format!("1-{}", self.count), "例如 3,1-2,6-4", false, cx)
            }));
        }
        if let Some(input) = &self.tools.range {
            w.focus(&input.focus_handle(cx));
        }
        cx.notify();
    }
    fn pick_append(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let doc_id = self.document_id;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(tr("追加 PDF").into()),
        });
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |r, cx| {
                if r.document_id != doc_id {
                    return;
                }
                match result {
                    Ok(Ok(Some(files))) => {
                        r.tools.append.extend(files);
                        r.tools.status.clear();
                    }
                    Ok(Ok(None)) => {}
                    _ => r.tool_error(tr("无法打开追加文件对话框").into(), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn split_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_document_tool(cx) {
            return;
        }
        let Some(range) = self.tools.range.as_ref() else {
            return;
        };
        let pages = match page_range(range.read(cx).value(), self.count) {
            Ok(p) => p,
            Err(e) => {
                self.tools.status = e;
                window.focus(&range.focus_handle(cx));
                cx.notify();
                return;
            }
        };
        let doc_id = self.document_id;
        let name = crate::tr_format!(
            "{}-拆分",
            "{}-split",
            self.path
                .as_ref()
                .and_then(|p| p.file_stem())
                .unwrap_or_default()
                .to_string_lossy()
        );
        window.focus(&self.focus);
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("选择新建拆分子目录的位置").into()),
        });
        self.tools.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |r, cx| {
                if r.document_id != doc_id {
                    return;
                }
                r.tools.busy = false;
                match result {
                    Ok(Ok(Some(folders))) => {
                        if let Some(parent) = folders.first() {
                            r.run_tool(
                                Job::Split {
                                    pages,
                                    folder: parent.join(name),
                                },
                                cx,
                            );
                        } else {
                            cx.notify();
                        }
                    }
                    Ok(Ok(None)) => cx.notify(),
                    _ => r.tool_error(tr("无法打开拆分目录选择对话框").into(), cx),
                }
            });
        })
        .detach();
    }
    fn save_organized_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_document_tool(cx) {
            return;
        }
        let Some(src) = self.path.as_ref() else {
            return;
        };
        let Some(range) = &self.tools.range else {
            return;
        };
        let pages = match page_range(range.read(cx).value(), self.count) {
            Ok(pages) => pages,
            Err(error) => {
                self.tools.status = error;
                window.focus(&range.focus_handle(cx));
                cx.notify();
                return;
            }
        };
        let doc_id = self.document_id;
        let rotation = self.tools.rotation;
        let append = self.tools.append.clone();
        let name = format!(
            "{}{}",
            src.file_stem().unwrap_or_default().to_string_lossy(),
            tr("-整理.pdf")
        );
        // The tool button leaves the focus tree when the export starts.
        window.focus(&self.focus);
        let picker = cx.prompt_for_new_path(src.parent().unwrap_or(Path::new(".")), Some(&name));
        self.tools.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = picker.await;
            let _ = this.update(cx, |r, cx| {
                if r.document_id != doc_id {
                    return;
                }
                r.tools.busy = false;
                let ext = "pdf";
                let path = match result {
                    Ok(Ok(Some(p))) => p,
                    Ok(Ok(None)) => {
                        cx.notify();
                        return;
                    }
                    _ => {
                        r.tool_error(tr("无法打开保存对话框").into(), cx);
                        return;
                    }
                };
                let job = (|| {
                    let mut path = path;
                    if path.extension().is_none() {
                        path.set_extension(ext);
                        if path.exists() {
                            return Err(tr(
                                "补全扩展名后目标文件已存在，请在对话框中选择完整文件名。",
                            )
                            .to_owned());
                        }
                    }
                    if !path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
                    {
                        return Err(crate::tr_format!(
                            "请选择 .{ext} 文件名",
                            "Use a file name ending in .{ext}"
                        ));
                    }
                    if let Some(workspace) = r.workspace.upgrade()
                        && workspace
                            .read(cx)
                            .open_document_paths()
                            .iter()
                            .any(|p| crate::session::same_path(p, &path))
                    {
                        return Err(tr("请选择其他文件名，当前打开的 PDF 不能被覆盖").to_owned());
                    }
                    Ok(Job::Assemble {
                        pages,
                        rotation,
                        append,
                        output: OutputTarget::capture(&path)?,
                    })
                })();
                match job {
                    Ok(j) => r.run_tool(j, cx),
                    Err(e) => r.tool_error(e, cx),
                }
            });
        })
        .detach();
    }
    fn tool_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.tools.status.clone_from(&message);
        self.message = message;
        cx.notify();
    }
    fn can_start_document_tool(&mut self, cx: &mut Context<Self>) -> bool {
        if self.saving_annotations() {
            self.message = tr("正在保存文档，请稍后再试。").into();
        } else if self.tools.busy || self.tools.print_dialog_active {
            self.message = tr("请等待当前文档操作完成。").into();
        } else {
            return self.count > 0;
        }
        cx.notify();
        false
    }
    fn run_tool(&mut self, job: Job, cx: &mut Context<Self>) {
        if !self.can_start_document_tool(cx) || !self.apply_annotation_drafts(cx) {
            return;
        }
        let doc_id = self.document_id;
        let needs_snapshot = self.annotations.has_annotations() || self.has_form_changes();
        let dir = if needs_snapshot {
            match working_directory() {
                Ok(d) => Some(d),
                Err(e) => {
                    self.tool_error(e, cx);
                    return;
                }
            }
        } else {
            None
        };
        let path = dir.as_ref().map(|d| d.path().join("working.pdf"));
        let snapshot = path.clone().map(|p| self.export_working_copy(p, cx));
        self.tools.export =
            matches!(job, Job::Split { .. } | Job::Assemble { .. }).then(|| Rc::new(()));
        self.tools.busy = true;
        self.tools.status = tr("正在处理…").into();
        self.message = self.tools.status.clone();
        cx.notify();
        self.tools.task = Some(cx.spawn(async move |this, cx| {
            let _dir = dir;
            let outcome = async {
                if let Some(snapshot) = snapshot {
                    snapshot.await.map_err(|_| tr("文档已关闭").to_owned())??;
                }
                let task = this
                    .update(cx, |r, _| {
                        (r.document_id == doc_id).then(|| r.worker.document_tool(doc_id, path, job))
                    })
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| tr("文档已切换").to_owned())?;
                task.await.map_err(|_| tr("文档工具已停止").to_owned())?
            }
            .await;
            let _ = this.update(cx, |r, cx| {
                if r.document_id == doc_id {
                    r.tools.busy = false;
                    r.tools.task = None;
                    r.tools.export = None;
                    r.tools.status = match outcome {
                        Ok(message) | Err(message) => message,
                    };
                    r.message = r.tools.status.clone();
                    cx.notify();
                }
            });
        }));
    }
}
