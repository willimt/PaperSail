use crate::i18n::tr;
use crate::pdf::snapshot::Snapshot;
use crate::ui::{Reader, doc_tools};
use futures_channel::oneshot;
use gpui::{Context, Window};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

mod clipboard;

fn encode_png<W: Write>(image: &mut Snapshot, dpi: u16, destination: W) -> Result<(), String> {
    for pixel in image.bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mut encoder = png::Encoder::new(destination, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let ppm = pixels_per_meter(dpi);
    encoder.set_pixel_dims(Some(png::PixelDimensions {
        xppu: ppm,
        yppu: ppm,
        unit: png::Unit::Meter,
    }));
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer
        .write_image_data(&image.bgra)
        .map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())
}

fn pixels_per_meter(dpi: u16) -> u32 {
    (f64::from(dpi) / 0.0254).round() as u32
}

struct Destination {
    path: PathBuf,
    replace: bool,
}

impl Destination {
    fn new(mut path: PathBuf) -> Result<Self, String> {
        let replace = if path.extension().is_none() {
            path.set_extension("png");
            if path.exists() {
                return Err(tr("补全扩展名后目标文件已存在，请在对话框中选择完整文件名。").into());
            }
            false
        } else if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("png"))
        {
            path.exists()
        } else {
            return Err(tr("请选择 .png 文件名。").into());
        };
        Ok(Self { path, replace })
    }
}

enum Output {
    File(tempfile::NamedTempFile, Destination),
    Clipboard {
        dib: Vec<u8>,
        png: Vec<u8>,
        rgba: Vec<u8>,
        width: u32,
        height: u32,
    },
}

impl Output {
    fn prepare(mut image: Snapshot, dpi: u16, dest: Option<Destination>) -> Result<Self, String> {
        if let Some(dest) = dest {
            let parent = dest.path.parent().ok_or(tr("输出目录无效"))?;
            let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
            encode_png(&mut image, dpi, temp.as_file_mut())?;
            temp.as_file().sync_all().map_err(|e| e.to_string())?;
            Ok(Self::File(temp, dest))
        } else {
            let width = image.width;
            let height = image.height;
            let dib = clipboard::dib(&image, pixels_per_meter(dpi));
            let mut png = Vec::new();
            encode_png(&mut image, dpi, &mut png)?;
            Ok(Self::Clipboard {
                dib,
                png,
                rgba: image.bgra,
                width,
                height,
            })
        }
    }
}

impl Reader {
    pub(in crate::ui) fn snapshot_image(
        &mut self,
        page: usize,
        bounds: [f32; 4],
        dpi: u16,
        cx: &mut Context<Self>,
    ) -> Result<oneshot::Receiver<Result<Snapshot, String>>, String> {
        let document = self.document_id;
        if !self.has_edits_to_save() {
            return Ok(self.worker.snapshot(document, None, page, bounds, dpi));
        }
        // The PDF worker can still be writing or reading the temporary file after
        // the user cancels the capture. Keep it alive until the worker is done.
        let directory = doc_tools::working_directory()?;
        let path = directory.path().join("working.pdf");
        let ready = self.export_working_copy(path.clone(), cx);
        let (send, receive) = oneshot::channel();
        cx.spawn(async move |reader, cx| {
            let result = async {
                ready.await.map_err(|_| tr("文档已关闭"))??;
                if send.is_canceled() {
                    return Err(tr("已取消操作").to_owned());
                }
                let image = reader
                    .update(cx, |r, _| {
                        r.worker.snapshot(document, Some(path), page, bounds, dpi)
                    })
                    .map_err(|e| e.to_string())?;
                image.await.map_err(|_| tr("PDF 工作线程已停止"))?
            }
            .await;
            drop(directory);
            let _ = send.send(result);
        })
        .detach();
        Ok(receive)
    }

    pub(in crate::ui) fn output_snapshot(
        &mut self,
        page: usize,
        bounds: [f32; 4],
        dpi: u16,
        save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.snapshot_output.is_some() {
            return;
        }
        if self.properties.permissions & 0x10 == 0 {
            self.message = tr("此 PDF 的权限限制了区域截图。").into();
            cx.notify();
            return;
        }
        let Some(source) = self.path.as_ref() else {
            return;
        };
        let document = self.document_id;
        let picker = save.then(|| {
            let name = format!(
                "{}-p{}.png",
                source.file_stem().unwrap_or_default().to_string_lossy(),
                page + 1
            );
            cx.prompt_for_new_path(source.parent().unwrap_or(Path::new(".")), Some(&name))
        });
        self.message.clear();
        self.snapshot_output = Some(cx.spawn_in(window, async move |this, cx| {
            let result: Result<Option<String>, String> = async {
                let destination = if let Some(picker) = picker {
                    let Some(path) = picker
                        .await
                        .map_err(|_| tr("保存对话框已断开"))?
                        .map_err(|e| e.to_string())?
                    else {
                        return Ok(None);
                    };
                    Some(Destination::new(path)?)
                } else {
                    None
                };
                let reply = this
                    .update(cx, |r, cx| {
                        if r.document_id != document {
                            return Err(tr("文档已切换").to_owned());
                        }
                        r.snapshot_image(page, bounds, dpi, cx)
                    })
                    .map_err(|e| e.to_string())??;
                let image = reply.await.map_err(|_| tr("PDF 工作线程已停止"))??;
                let output = cx
                    .background_executor()
                    .spawn(async move { Output::prepare(image, dpi, destination) })
                    .await?;
                let message = this
                    .update_in(cx, |r, w, cx| -> Result<String, String> {
                        if r.document_id != document {
                            return Err(tr("文档已切换").into());
                        }
                        match output {
                            Output::File(temp, dest) => {
                                let workspace =
                                    r.workspace.upgrade().ok_or(tr("阅读窗口已经关闭"))?;
                                if workspace.read(cx).open_document_paths().iter().any(|p| {
                                    crate::session::same_path(p, &dest.path)
                                        || same_file::is_same_file(p, &dest.path).unwrap_or(false)
                                }) {
                                    return Err(tr(
                                        "该 PDF 已在当前窗口打开，请为副本选择其他文件名。",
                                    )
                                    .into());
                                }
                                if dest.replace {
                                    temp.persist(&dest.path)
                                } else {
                                    temp.persist_noclobber(&dest.path)
                                }
                                .map_err(|e| e.to_string())?;
                                Ok(crate::tr_format!(
                                    "截图已保存到 {}",
                                    "Snapshot saved to {}",
                                    dest.path.display()
                                ))
                            }
                            Output::Clipboard {
                                dib,
                                png,
                                rgba,
                                width,
                                height,
                            } => {
                                clipboard::write_image(w, cx, &dib, &png, &rgba, width, height)
                                    .map_err(|e| e.to_string())?;
                                Ok(tr("截图已复制到剪贴板。").into())
                            }
                        }
                    })
                    .map_err(|e| e.to_string())??;
                Ok(Some(message))
            }
            .await;
            let _ = this.update_in(cx, |r, window, cx| {
                let done = matches!(result, Ok(Some(_)));
                match result {
                    Ok(Some(message)) | Err(message) => r.message = message,
                    Ok(None) => {}
                }
                r.finish_snapshot_output(done, cx);
                if done {
                    window.focus(&r.focus);
                }
            });
        }));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Output, Snapshot};
    use std::io::Cursor;

    #[test]
    fn clipboard_formats_preserve_rgba_rows_and_print_resolution() {
        let image = Snapshot {
            width: 1,
            height: 2,
            bgra: vec![3, 2, 1, 255, 30, 20, 10, 255],
        };
        let Output::Clipboard { dib, png, .. } = Output::prepare(image, 300, None).unwrap() else {
            panic!()
        };
        assert_eq!(&dib[40..], &[30, 20, 10, 255, 3, 2, 1, 255]);
        assert_eq!(i32::from_le_bytes(dib[24..28].try_into().unwrap()), 11811);
        let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
        let dims = reader.info().pixel_dims.unwrap();
        assert_eq!(
            (dims.xppu, dims.yppu, dims.unit),
            (11811, 11811, png::Unit::Meter)
        );
        let mut decoded = [0; 8];
        let info = reader.next_frame(&mut decoded).unwrap();
        assert_eq!((info.width, info.height), (1, 2));
        assert_eq!(decoded, [1, 2, 3, 255, 10, 20, 30, 255]);
    }
}
