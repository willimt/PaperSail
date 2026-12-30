use super::*;
use crate::i18n::tr;
use std::{fs, io::Cursor};

impl Reader {
    pub(crate) fn signature_pad(&self, cx: &Context<Self>) -> Stateful<Div> {
        let area = self.markup.pad_bounds.clone();
        let reader = cx.entity();
        div()
            .id("signature-pad")
            .w_full()
            .max_w(px(440.))
            .h(px(98.))
            .rounded(px(6.))
            .flex_none()
            .border_1()
            .border_color(rgb(0xb8bdc4))
            .bg(white())
            .cursor(CursorStyle::Crosshair)
            .child(
                canvas(
                    move |b, _, _| area.set(b),
                    move |b, _, w, cx| {
                        let r = reader.read(cx);
                        paint_paths(
                            &r.markup.sample,
                            b,
                            r.ink_color(),
                            if r.prefs.thick_pen { 2.8 } else { 1.4 },
                            Kind::Signature,
                            w,
                        );
                    },
                )
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|r, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    r.markup.drawing_pad = true;
                    let p = r.pad_vertex(e.position);
                    r.markup.sample.push(vec![p]);
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(|r, e: &MouseMoveEvent, _, cx| {
                if r.markup.drawing_pad {
                    if e.pressed_button == Some(MouseButton::Left) {
                        r.markup_move(e.position, cx);
                    } else {
                        r.markup.drawing_pad = false;
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|r, e: &MouseUpEvent, _, cx| {
                    if r.markup.drawing_pad {
                        r.markup_up(e.position, cx);
                        cx.stop_propagation();
                    }
                }),
            )
    }
    fn signature_data(&self) -> Result<TemplateData, String> {
        let b = self.markup.pad_bounds.get();
        let dims = [f32::from(b.size.width), f32::from(b.size.height)];
        let mut strokes = self.markup.sample.clone();
        strokes.retain(|s| s.len() > 1);
        for path in &mut strokes {
            for v in path {
                v[0] *= dims[0];
                v[1] *= dims[1];
            }
        }
        normalize(strokes).ok_or_else(|| tr("请先在签名框内书写。").into())
    }
    pub(crate) fn has_saved_signature(&self) -> bool {
        signature_path(self.prefs.signature_slot).is_ok_and(|p| p.is_file())
    }
    pub(crate) fn clear_signature_pad(&mut self, cx: &mut Context<Self>) {
        self.markup.sample.clear();
        cx.notify();
    }
    pub(crate) fn store_signature(&mut self, cx: &mut Context<Self>) {
        let result = self.signature_data().and_then(|data| {
            let path = signature_path(self.prefs.signature_slot)?;
            fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
            crate::preferences::write_atomic(
                &path,
                &serde_json::to_vec(&data).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())
        });
        self.message = result
            .err()
            .unwrap_or_else(|| tr("常用签名已保存到本机。").into());
        cx.notify();
    }
    pub(crate) fn remove_signature(&mut self, cx: &mut Context<Self>) {
        let result =
            signature_path(self.prefs.signature_slot).and_then(|p| match fs::remove_file(p) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            });
        self.markup.sample.clear();
        self.message = result
            .err()
            .unwrap_or_else(|| tr("已移除常用签名。").into());
        cx.notify();
    }
    pub(crate) fn preview_signature(&mut self, cx: &mut Context<Self>) {
        self.markup.sample.clear();
        if let Ok(data) = self.read_signature() {
            let b = self.markup.pad_bounds.get();
            let aspect = (f32::from(b.size.width) / f32::from(b.size.height).max(1.)).max(1.);
            let w = (data.aspect / aspect).min(1.) * 0.8;
            let h = (aspect / data.aspect).min(1.) * 0.8;
            self.markup.sample = data
                .paths
                .into_iter()
                .map(|path| {
                    path.into_iter()
                        .map(|[x, y]| [(1. - w) * 0.5 + w * x, (1. - h) * 0.5 + h * y])
                        .collect()
                })
                .collect();
        }
        cx.notify();
    }
    pub(super) fn use_signature(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let data = match self.signature_data() {
            Ok(d) => d,
            Err(e) => {
                self.message = e;
                cx.notify();
                return;
            }
        };
        self.markup.template = Some(Template {
            data,
            picture: None,
        });
        self.select_draw(Kind::Signature, w, cx);
    }
    fn read_signature(&self) -> Result<TemplateData, String> {
        let bytes = fs::read(signature_path(self.prefs.signature_slot)?)
            .map_err(|_| tr("尚未保存常用签名。").to_owned())?;
        match serde_json::from_slice::<TemplateData>(&bytes) {
            Ok(data)
                if data.aspect.is_finite()
                    && data.aspect > 0.
                    && data.paths.iter().any(|p| p.len() > 1)
                    && data
                        .paths
                        .iter()
                        .flatten()
                        .flatten()
                        .all(|n| (0.0..=1.).contains(n)) =>
            {
                Ok(data)
            }
            _ => Err(tr("签名数据损坏。").into()),
        }
    }
    pub(super) fn load_signature(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        match self.read_signature() {
            Ok(data) => {
                self.markup.template = Some(Template {
                    data,
                    picture: None,
                });
                self.select_draw(Kind::Signature, w, cx);
            }
            Err(e) => {
                self.message = e;
                cx.notify();
            }
        }
    }
    pub(super) fn import_stamp(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("选择 PNG 或 JPEG 签名图像").into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            let Some(path) = picked
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|p| p.into_iter().next())
            else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { load_picture(path) })
                .await;
            let _ = this.update_in(cx, |r, w, cx| match result {
                Ok(pic) => {
                    let pic = Arc::new(pic);
                    r.markup.cache_image(&pic);
                    let data = TemplateData {
                        paths: vec![vec![[0., 0.], [1., 1.]]],
                        aspect: pic.width as f32 / pic.height as f32,
                    };
                    r.markup.template = Some(Template {
                        data,
                        picture: Some(pic),
                    });
                    r.select_draw(Kind::Stamp, w, cx);
                }
                Err(e) => {
                    r.message = e;
                    cx.notify()
                }
            });
        })
        .detach();
    }
}
impl Reader {
    pub(in crate::ui) fn annotations_sidebar_open(&self) -> bool {
        !self.focus_mode
            && self.sidebar_open()
            && !self.search.results_open
            && self.outline.tab == outline_panel::NavigationTab::Annotations
            && self.count > 0
    }

    pub(in crate::ui) fn prepare_annotations_summary(&mut self, cx: &mut Context<Self>) {
        if self.annotations_sidebar_open() && self.markup.summary_error.is_none() {
            self.load_summary(cx);
        }
    }

    pub(in crate::ui) fn show_annotations(&mut self, cx: &mut Context<Self>) {
        if self.count == 0 {
            return;
        }
        self.cancel_page_interaction();
        self.cancel_bookmark_rename();
        self.markup.close_panel();
        self.workspace_sidebar.set_open_manual(true);
        self.outline.tab = outline_panel::NavigationTab::Annotations;
        self.search.results_open = false;
        self.load_summary(cx);
        cx.notify();
    }

    pub(in crate::ui) fn load_summary(&mut self, cx: &mut Context<Self>) {
        if self.markup.loading || self.markup.scanned == self.count {
            return;
        }
        self.markup.loading = true;
        self.markup.summary_error = None;
        let id = self.document_id;
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some(rx)) = this.update(cx, |r, _| {
                    (r.document_id == id
                        && r.annotations_sidebar_open()
                        && r.markup.scanned < r.count)
                        .then(|| r.worker.annotation_listing(id, r.markup.scanned))
                }) else {
                    break;
                };
                let result = rx
                    .await
                    .unwrap_or_else(|_| Err(tr("批注读取线程已停止。").into()));
                let more = this
                    .update(cx, |r, cx| {
                        if r.document_id != id {
                            return false;
                        }
                        let rows = match result {
                            Ok(rows) => rows,
                            Err(e) => {
                                r.markup.summary_error = Some(crate::tr_format!(
                                    "第 {} 页批注读取失败：{e}",
                                    "Could not read annotations on page {}: {e}",
                                    r.markup.scanned + 1
                                ));
                                return false;
                            }
                        };
                        r.markup.original_rows.extend(rows);
                        r.markup.scanned += 1;
                        if r.markup.scanned % 32 == 0 {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
            let _ = this.update(cx, |r, cx| {
                if r.document_id == id {
                    r.markup.loading = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn summary_rows(&self) -> Vec<SummaryRow> {
        let key: SummaryCacheKey = (
            self.annotations.revision(),
            self.markup.original_rows.len(),
            self.markup.scanned,
            self.markup.filter,
            crate::i18n::language(),
        );
        if let Some((cached_key, rows)) = &*self.markup.summary_cache.borrow()
            && *cached_key == key
        {
            return rows.clone();
        }
        let mut rows = vec![];
        let mut add = |page: usize, y: Option<f32>, label: &'static str, text: &str| {
            let group = match label {
                "高亮" | "下划线" | "删除线" | "波浪线" => 1,
                "便签" => 2,
                _ => 3,
            };
            if self.markup.filter == 0 || group == self.markup.filter {
                rows.push(SummaryRow {
                    page,
                    y,
                    group,
                    label,
                    text: text.to_owned(),
                });
            }
        };
        for entry in &self.markup.original_rows {
            if self
                .annotations
                .embedded_mark_removed(entry.page, entry.index)
            {
                continue;
            }
            if self
                .annotations
                .text_box(TextBoxId::Embedded {
                    page: entry.page,
                    index: entry.index,
                })
                .is_some()
            {
                continue;
            }
            add(
                entry.page,
                entry.y,
                entry.label,
                self.annotations
                    .embedded_text(entry.page, entry.index)
                    .unwrap_or(&entry.text),
            );
        }
        for (mark, _) in self.annotations.highlights() {
            for (page, rects) in &mark.pages {
                let y = rects.iter().map(|r| r.top).reduce(f32::min);
                add(*page, y, mark.style.label(), "");
            }
        }
        for note in self.annotations.notes() {
            add(note.page, Some(note.y), "便签", &note.text);
        }
        for g in self.annotations.graphics() {
            let y = g.paths.iter().flatten().map(|[_, y]| *y).reduce(f32::min);
            add(
                g.page,
                y,
                g.kind.label(),
                g.caption.as_deref().unwrap_or(""),
            );
        }
        rows.sort_by(|a, b| {
            a.page
                .cmp(&b.page)
                .then_with(|| a.y.unwrap_or(1.0).total_cmp(&b.y.unwrap_or(1.0)))
        });
        *self.markup.summary_cache.borrow_mut() = Some((key, rows.clone()));
        rows
    }
    pub(super) fn export_summary(&mut self, cx: &mut Context<Self>) {
        if self.markup.scanned != self.count {
            self.message = tr("请等批注列表读取完成。").into();
            cx.notify();
            return;
        }
        let Some(source) = self.path.as_ref() else {
            return;
        };
        let suggested = crate::tr_format!(
            "{}-批注.txt",
            "{}-annotations.txt",
            source.file_stem().unwrap_or_default().to_string_lossy()
        );
        let rx = cx.prompt_for_new_path(
            source.parent().unwrap_or(std::path::Path::new(".")),
            Some(&suggested),
        );
        let mut out = format!(
            "{}\r\n\r\n",
            source.file_name().unwrap_or_default().to_string_lossy()
        );
        for row in self.summary_rows() {
            let text = row.export_text();
            out.push_str(&crate::tr_format!(
                "第 {} 页    {text}\r\n",
                "Page {}    {text}\r\n",
                row.page + 1
            ));
        }
        cx.spawn(async move |this, cx| {
            let Some(path) = rx.await.ok().and_then(Result::ok).flatten() else {
                return;
            };
            let result = if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
            {
                let bytes = out.into_bytes();
                cx.background_executor()
                    .spawn(async move { crate::preferences::write_atomic(&path, &bytes) })
                    .await
                    .map(|_| tr("批注摘要已保存。").to_owned())
                    .unwrap_or_else(|e| e.to_string())
            } else {
                tr("请选择 .txt 文件名。").into()
            };
            let _ = this.update(cx, |r, cx| {
                r.message = result;
                cx.notify()
            });
        })
        .detach();
    }
}
pub(super) fn normalize(paths: Vec<Vec<Vertex>>) -> Option<TemplateData> {
    let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for [x, y] in paths.iter().flatten() {
        l = l.min(*x);
        r = r.max(*x);
        t = t.min(*y);
        b = b.max(*y);
    }
    if l > r || t > b {
        return None;
    }
    let w = (r - l).max(1.);
    let h = (b - t).max(1.);
    Some(TemplateData {
        aspect: w / h,
        paths: paths
            .into_iter()
            .map(|p| {
                p.into_iter()
                    .map(|[x, y]| [(x - l) / w, (y - t) / h])
                    .collect()
            })
            .collect(),
    })
}
fn signature_path(slot: usize) -> Result<PathBuf, String> {
    Ok(crate::preferences::data_dir()?.join(crate::preferences::SIGNATURE_FILES[slot.min(2)]))
}
fn load_picture(path: PathBuf) -> Result<Picture, String> {
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > 24 * 1024 * 1024 {
        return Err(tr("签名图像不能超过 24 MiB。").into());
    }
    let data = fs::read(path).map_err(|e| e.to_string())?;
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ) {
        return Err(tr("请选择 PNG 或 JPEG 图像。").into());
    }
    let mut limit = image::Limits::default();
    limit.max_image_width = Some(8192);
    limit.max_image_height = Some(8192);
    limit.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limit);
    let img = reader.decode().map_err(|e| e.to_string())?;
    let img = if img.width().max(img.height()) > 2048 {
        img.thumbnail(2048, 2048)
    } else {
        img
    };
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(Picture::from_image(img, png.into_inner()))
}
