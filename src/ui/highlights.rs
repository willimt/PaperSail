use super::*;
use crate::i18n::tr;
use crate::pdf::{
    highlights::{HIGHLIGHT_ALPHA, Highlight, TextStroke, TextStyle},
    notes::Note,
    selection::SelectedRun,
};
use futures_channel::oneshot;
use std::path::Path;

pub(in crate::ui) mod draft;
mod history;
mod marks;
mod original;
pub(super) use history::MarkId;
pub(super) use history::{AnnotationEditor, TextBoxId};

#[derive(Clone, Copy)]
enum SaveTarget {
    Original,
    Copy,
}

fn paint_mark_run(
    [top_left, top_right, bottom_left, bottom_right]: [Point<Pixels>; 4],
    scale: Pixels,
    style: TextStyle,
    tint: Rgba,
    selected: bool,
    paint: bool,
    window: &mut Window,
) {
    let length = |v: Point<Pixels>| (v.x / scale).hypot(v.y / scale);
    let width = length(bottom_right - bottom_left);
    let height = length(bottom_left - top_left);
    if width <= 0. || height <= 0. {
        return;
    }
    // Interpolate along the actual top and bottom edges. Their slopes
    // can differ in annotations produced by other PDF editors.
    let project = |[x, y]: [f32; 2]| {
        let top = top_left + (top_right - top_left) * (x / width);
        let bottom = bottom_left + (bottom_right - bottom_left) * (x / width);
        top + (bottom - top) * (y / height)
    };
    let polygon = |mut path: PathBuilder, corners: [Point<Pixels>; 4]| {
        let [a, b, c, d] = corners;
        path.move_to(a);
        path.line_to(b);
        path.line_to(d);
        path.line_to(c);
        path.close();
        path.build()
    };
    let stroke = TextStroke::new(style, width, height);
    if paint {
        let path = if style == TextStyle::Highlight {
            polygon(
                PathBuilder::fill(),
                [top_left, top_right, bottom_left, bottom_right],
            )
        } else {
            let mut path = PathBuilder::stroke(scale * stroke.weight);
            path.move_to(project([0., stroke.y]));
            if style == TextStyle::Squiggly {
                for curve in stroke.curves() {
                    let [a, b, end] = curve.map(project);
                    path.cubic_bezier_to(end, a, b);
                }
            } else {
                path.line_to(project([width, stroke.y]));
            }
            path.build()
        };
        if let Ok(path) = path {
            window.paint_path(path, tint);
        }
    }
    if selected {
        let pad = px(1.5) / scale;
        let bottom = if matches!(style, TextStyle::Underline | TextStyle::Squiggly) {
            stroke.y + stroke.amplitude + stroke.weight * 0.5
        } else {
            height
        };
        let corners = [
            [-pad, -pad],
            [width + pad, -pad],
            [-pad, bottom + pad],
            [width + pad, bottom + pad],
        ];
        if let Ok(path) = polygon(PathBuilder::stroke(px(1.)), corners.map(project)) {
            window.paint_path(path, rgb(0x337eb2));
        }
    }
}

impl Reader {
    pub(super) fn export_working_copy(
        &mut self,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Result<(), String>> {
        if !self.apply_annotation_drafts(cx) {
            let (tx, rx) = oneshot::channel();
            let _ = tx.send(Err(tr("请检查批注内容后重试").into()));
            return rx;
        }
        let (highlights, notes, edits) = self.annotations.snapshot();
        self.export_with_forms(
            path,
            highlights,
            notes,
            edits,
            self.annotations.graphics().cloned().collect(),
            cx,
        )
    }
    pub(super) fn annotations_dirty(&self) -> bool {
        self.annotations.dirty()
            || self.text_box_dirty()
            || self.note_draft_dirty()
            || self.forms_dirty()
    }

    pub(super) fn has_edits_to_save(&self) -> bool {
        self.annotations_dirty() || self.annotations.has_annotations() || self.has_form_changes()
    }

    pub(super) fn saving_annotations(&self) -> bool {
        self.annotations.saving.is_some()
    }

    pub(super) fn saving_status(&self) -> Option<&'static str> {
        self.annotations.saving.map(|target| match target {
            SaveTarget::Original => tr("正在保存到原文件…"),
            SaveTarget::Copy => tr("正在保存批注副本…"),
        })
    }

    pub(super) fn save_error_banner(
        &self,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let detail = self.annotations.save_error.as_ref()?;
        let name = self.path.as_ref()?.file_name()?.to_string_lossy();
        let bottom = if self.focus_mode {
            12.
        } else {
            footer::HEIGHT + 12.
        };
        Some(
            c.popup()
                .absolute()
                .left(px(12.))
                .bottom(px(bottom))
                .w((window.rem_size() * 24.)
                    .clamp(px(440.), px(600.))
                    .min(window.viewport_size().width - px(24.)))
                .flex()
                .gap(px(8.))
                .p(px(12.))
                .occlude()
                .child(header::symbol("\u{e7ba}", 15., c.accent))
                .child(
                    div()
                        .id("save-error-text")
                        .min_w_0()
                        .flex_1()
                        .max_h(window.viewport_size().height * 0.35)
                        .overflow_y_scroll()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(crate::tr_format!(
                                    "未能保存《{name}》",
                                    "Could not save {name}"
                                )),
                        )
                        .child(div().text_color(c.muted).child(detail.clone())),
                )
                .child(self.header_button(
                    ("dismiss-save-error", "\u{e711}", tr("关闭")),
                    None,
                    false,
                    c,
                    |r, _, cx| {
                        r.annotations.save_error = None;
                        cx.notify();
                    },
                    cx,
                )),
        )
    }

    pub(super) fn can_step_annotation_history(&self, redo: bool) -> bool {
        !self.saving_annotations()
            && if redo {
                !self.text_box_dirty() && self.annotations.can_redo()
            } else {
                self.annotations.can_undo() || self.text_box_dirty()
            }
    }

    pub(super) fn add_highlight(
        &mut self,
        pages: Vec<(usize, Vec<SelectedRun>)>,
        style: crate::pdf::highlights::TextStyle,
        color: [u8; 3],
        cx: &mut Context<Self>,
    ) {
        let is_highlight = style == crate::pdf::highlights::TextStyle::Highlight;
        let pages = pages
            .into_iter()
            .map(|(page, runs)| {
                (
                    page,
                    runs.into_iter()
                        .map(|run| if is_highlight { run.band } else { run.ink })
                        .collect(),
                )
            })
            .collect();
        self.annotations.add_highlight(Highlight {
            style,
            pages,
            color,
        });
        self.notify_annotation_change(cx);
    }

    pub(super) fn change_note(
        &mut self,
        id: Option<u64>,
        note: Option<Note>,
        cx: &mut Context<Self>,
    ) {
        if self.saving_annotations() {
            return;
        }
        self.annotations.change_note(id, note);
        self.notify_annotation_change(cx);
    }

    pub(super) fn change_embedded_note(
        &mut self,
        page: usize,
        index: usize,
        original: &str,
        text: String,
        cx: &mut Context<Self>,
    ) {
        if self.saving_annotations() {
            return;
        }
        self.annotations
            .change_embedded_note(page, index, original, text);
        self.notify_annotation_change(cx);
    }

    pub(super) fn notify_annotation_change(&mut self, cx: &mut Context<Self>) {
        self.selection.error = None;
        self.message.clear();
        let dropped = self.markup.sync_images(&self.annotations);
        if !dropped.is_empty() {
            cx.defer(move |cx| {
                for img in dropped {
                    cx.drop_image(img, None);
                }
            });
        }
        cx.emit(TabRequest::AnnotationsChanged(self.annotations_dirty()));
        self.queue_draft(cx);
        cx.notify();
    }

    pub(super) fn step_annotation_history(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.saving_annotations() || !self.prepare_note_history(cx) {
            return;
        }
        if !redo && self.text_box_open() {
            if self.text_box_dirty() {
                if !self.commit_text_box(cx) {
                    self.discard_text_box(cx);
                    return;
                }
            } else {
                let had_input = self.text_box_has_text(cx);
                self.discard_text_box(cx);
                if had_input {
                    return;
                }
            }
        } else if !self.commit_text_box(cx) {
            return;
        }
        if self.annotations.step(redo) {
            self.clear_selected_mark();
            self.notify_annotation_change(cx);
        }
    }

    pub(super) fn annotation_layer(
        &self,
        page: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let reader = cx.entity();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let reader = reader.read(cx);
                for mark in reader.page_marks(page) {
                    let selected = reader
                        .annotations
                        .selected_mark
                        .is_some_and(|s| s.id == mark.id);
                    if !mark.paint && !selected {
                        continue;
                    }
                    let [r, g, b] = mark.color;
                    let tint = rgba(u32::from_be_bytes([r, g, b, mark.alpha]));
                    let scale = bounds.size.width / reader.sizes[page].0 as f32;
                    for (index, rect) in mark.rects.iter().enumerate() {
                        let quad = mark.quads.get(index).copied().unwrap_or([
                            [rect.left, rect.top],
                            [rect.right, rect.top],
                            [rect.left, rect.bottom],
                            [rect.right, rect.bottom],
                        ]);
                        let corners = quad.map(|[x, y]| {
                            bounds.origin + point(bounds.size.width * x, bounds.size.height * y)
                        });
                        if mark.quads.is_empty() && mark.style == TextStyle::Highlight && !selected
                        {
                            window.paint_quad(fill(
                                Bounds::from_corners(corners[0], corners[3]),
                                tint,
                            ));
                            continue;
                        }
                        paint_mark_run(
                            corners, scale, mark.style, tint, selected, mark.paint, window,
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    pub(super) fn annotation_controls(
        &self,
        mut footer: Div,
        colors: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> (Div, usize) {
        // Use icons when space is shared with navigation in a narrow window.
        let compact = window.viewport_size().width < px(420.) + window.rem_size() * 25.;
        let mut count = 0;
        let mut action =
            |id,
             label: &'static str,
             glyph: &'static str,
             tip: String,
             f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                count += 1;
                self.button(
                    id,
                    if compact { "" } else { label },
                    colors,
                    false,
                    move |r, window, cx| {
                        window.focus(&r.focus);
                        f(r, window, cx);
                    },
                    cx,
                )
                .flex_none()
                .h(px(26.))
                .px(px(8.))
                .when(compact, |d| {
                    d.w(px(footer::ACTION_WIDTH))
                        .px_0()
                        .child(crate::icons::icon(glyph, 13.))
                })
                .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(tip.clone(), colors)).into())
            };
        if let Some(selection) = self
            .selection
            .result
            .as_ref()
            .filter(|s| !s.text.is_empty())
        {
            if selection.can_copy {
                footer = footer.child(action(
                    "copy-selection",
                    tr("复制选区"),
                    "\u{e8c8}",
                    self.prefs.shortcuts.format_tip(
                        "复制选区",
                        "Copy selection",
                        crate::shortcuts::ShortcutAction::CopySelection,
                    ),
                    |r, _, cx| r.copy_selection(cx),
                ));
            }
            if selection.can_annotate && !self.saving_annotations() {
                footer = footer.child(action(
                    "mark-selection",
                    tr("高亮"),
                    "\u{e7e6}",
                    self.prefs.shortcuts.format_tip(
                        "添加高亮",
                        "Highlight selection",
                        crate::shortcuts::ShortcutAction::HighlightSelection,
                    ),
                    |r, _, cx| r.mark_selection(cx),
                ));
            }
        }
        if self.saving_annotations() {
            return (footer, count);
        }
        if self.can_step_annotation_history(false) {
            footer = footer.child(action(
                "undo-highlight",
                tr("撤销"),
                "\u{e7a7}",
                self.prefs.shortcuts.format_tip(
                    "撤销批注",
                    "Undo annotation",
                    crate::shortcuts::ShortcutAction::UndoAnnotation,
                ),
                |r, _, cx| r.step_annotation_history(false, cx),
            ));
        }
        if self.can_step_annotation_history(true) {
            footer = footer.child(action(
                "redo-highlight",
                tr("重做"),
                "\u{e7a6}",
                self.prefs.shortcuts.format_tip(
                    "重做批注",
                    "Redo annotation",
                    crate::shortcuts::ShortcutAction::RedoAnnotation,
                ),
                |r, _, cx| r.step_annotation_history(true, cx),
            ));
        }
        if self.annotations_dirty() || self.annotations.has_annotations() || self.has_form_changes()
        {
            footer = footer.child(action(
                "save-highlights",
                tr("保存副本"),
                "\u{e792}",
                self.prefs.shortcuts.format_tip(
                    "保存带批注的 PDF 副本",
                    "Save an annotated PDF copy",
                    crate::shortcuts::ShortcutAction::SaveAnnotatedCopy,
                ),
                |r, w, cx| {
                    r.save_annotations(w, cx);
                },
            ));
        }
        (footer, count)
    }

    pub(super) fn saved_copy_link(&self, colors: Colors, cx: &Context<Self>) -> Option<AnyElement> {
        if self.saving_annotations()
            || self.selected_mark_color().is_some()
            || self.annotations_dirty()
            || self.notes.placing
            || self.markup_hint().is_some()
            || self.page_entry.is_some()
            || self.print_notice.is_some()
            || !self.message.is_empty()
            || self.annotations.save_error.is_some()
            || self.selection.error.is_some()
        {
            return None;
        }
        let path = self.annotations.last_copy.clone()?;
        let label = crate::tr_format!(
            "已保存 · 打开副本 {}",
            "Saved · Open copy {}",
            path.file_name()?.to_string_lossy()
        );
        let location = path.display().to_string();
        Some(
            div()
                .id("open-highlight-copy")
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(colors.accent)
                .cursor_pointer()
                .tab_index(0)
                .hover(|style| style.underline())
                .focus(|style| style.underline())
                .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(location.clone(), colors)).into())
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(TabRequest::Open(vec![path.clone()]))),
                )
                .child(label)
                .into_any_element(),
        )
    }

    /// The close guard awaits the same save operation as the toolbar. Edits are
    /// paused through the dialog and export so its savepoint is unambiguous.
    pub(super) fn save_annotations(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<oneshot::Receiver<bool>> {
        if self.count == 0
            || self.opening
            || self.unlock.is_some()
            || self.saving_annotations()
            || !self.apply_annotation_drafts(cx)
        {
            return None;
        }
        // Applying a draft removes its editor. Restore the active reader's
        // keyboard focus before opening the native Save As dialog.
        if self
            .workspace
            .upgrade()
            .is_some_and(|ws| ws.read(cx).is_active_tab(cx.entity_id()))
        {
            window.focus(&self.focus);
        }
        let source = self.path.as_ref()?;
        let suffix = if self.has_edits_to_save() {
            tr("批注")
        } else {
            tr("副本")
        };
        let default = source.with_file_name(format!(
            "{}-{suffix}.pdf",
            source.file_stem()?.to_string_lossy()
        ));
        let suggested = self.annotations.last_copy.as_deref().unwrap_or(&default);
        let picker = cx.prompt_for_new_path(
            suggested.parent().unwrap_or(Path::new(".")),
            suggested.file_name().and_then(|s| s.to_str()),
        );
        let (done, result) = oneshot::channel();
        self.annotations.saving = Some(SaveTarget::Copy);
        self.annotations.save_error = None;
        self.selection.error = None;
        self.message.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome: Result<Option<PathBuf>, String> = async {
                let chosen = picker
                    .await
                    .map_err(|_| tr("保存对话框已断开").to_string())?
                    .map_err(|e| {
                        crate::tr_format!(
                            "无法打开保存对话框：{e}",
                            "Could not open the save dialog: {e}"
                        )
                    })?;
                let Some(path) = chosen else {
                    return Ok(None);
                };
                let path = pdf_destination(path)?;
                let export = this
                    .update(cx, |r, cx| {
                        let workspace = r.workspace.upgrade().ok_or(tr("阅读窗口已经关闭"))?;
                        if workspace
                            .read(cx)
                            .open_document_paths()
                            .iter()
                            .any(|p| crate::session::same_path(p, &path))
                        {
                            return Err(
                                tr("该 PDF 已在当前窗口打开，请为副本选择其他文件名。").to_string()
                            );
                        }
                        let (highlights, notes, edits) = r.annotations.snapshot();
                        Ok(r.export_with_forms(
                            path.clone(),
                            highlights,
                            notes,
                            edits,
                            r.annotations.graphics().cloned().collect(),
                            cx,
                        ))
                    })
                    .map_err(|e| e.to_string())??;
                export
                    .await
                    .map_err(|_| tr("PDF 工作线程已停止").to_string())??;
                Ok(Some(path))
            }
            .await;
            let _ = this.update(cx, |r, cx| {
                r.annotations.saving = None;
                let saved = match outcome {
                    Ok(Some(path)) => {
                        r.message.clear();
                        r.selection.error = None;
                        r.annotations.mark_saved();
                        r.mark_forms_saved();
                        r.annotations.last_copy = Some(path);
                        cx.emit(TabRequest::AnnotationsChanged(false));
                        match r.clear_markup_draft() {
                            Ok(()) => true,
                            Err(e) => {
                                r.message =
                                    crate::tr_format!("PDF 副本已保存。{e}", "PDF copy saved. {e}");
                                false
                            }
                        }
                    }
                    Ok(None) => false,
                    Err(e) => {
                        r.selection.error = None;
                        r.annotations.save_error = Some(e);
                        false
                    }
                };
                let _ = done.send(saved);
                cx.notify();
            });
        })
        .detach();
        Some(result)
    }
}

fn pdf_destination(mut path: PathBuf) -> Result<PathBuf, String> {
    match path.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("pdf") => (),
        None => {
            path.set_extension("pdf");
            if path.try_exists().map_err(|e| e.to_string())? {
                return Err(
                    tr("补全 .pdf 后目标文件已存在，请在保存对话框中选择完整文件名。").into(),
                );
            }
        }
        Some(_) => return Err(tr("请使用 .pdf 文件扩展名保存副本。").into()),
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::AnnotationEditor;
    use crate::{
        pdf::graphics::{Graphic, Kind, Picture},
        ui::markup::MarkupTool,
    };
    use std::sync::Arc;

    fn stamp(rgba: [u8; 4]) -> Graphic {
        let image = image::RgbaImage::from_pixel(1, 1, image::Rgba(rgba));
        Graphic {
            page: 0,
            kind: Kind::Stamp,
            color: [0; 3],
            weight: 1.,
            paths: vec![vec![[0.1, 0.1], [0.3, 0.3]]],
            image: Some(Arc::new(Picture::from_image(image.into(), Vec::new()))),
            caption: None,
            source_index: None,
            text_layout: None,
        }
    }

    #[test]
    fn redo_restores_evicted_signature_pixels_from_history() {
        let mut editor = AnnotationEditor::default();
        let mut markup = MarkupTool::default();
        editor.add_graphic(stamp([1, 2, 3, 128]));
        editor.add_graphic(stamp([4, 5, 6, 255]));
        assert!(markup.sync_images(&editor).is_empty());

        for expected in [[6, 5, 4, 255], [3, 2, 1, 128]] {
            assert!(editor.step(false));
            let evicted = markup.sync_images(&editor);
            assert_eq!(evicted.len(), 1);
            assert_eq!(evicted[0].as_bytes(0).unwrap(), expected);
        }
        assert!(editor.step(true));
        assert!(markup.sync_images(&editor).is_empty());
        // A second undo releases the actual GPUI texture recreated by redo.
        assert!(editor.step(false));
        let evicted = markup.sync_images(&editor);
        assert_eq!(evicted.len(), 1);
        assert_eq!(evicted[0].as_bytes(0).unwrap(), [3, 2, 1, 128]);
    }

    #[test]
    fn repeated_signatures_share_a_texture_until_the_last_use_is_removed() {
        let mut editor = AnnotationEditor::default();
        let mut markup = MarkupTool::default();
        let signature = stamp([10, 20, 30, 255]);
        editor.add_graphic(signature.clone());
        editor.add_graphic(Graphic {
            page: 1,
            ..signature
        });
        assert!(markup.sync_images(&editor).is_empty());
        assert!(editor.step(false));
        assert!(markup.sync_images(&editor).is_empty());
        assert!(editor.step(false));
        assert_eq!(markup.sync_images(&editor).len(), 1);
    }
}
