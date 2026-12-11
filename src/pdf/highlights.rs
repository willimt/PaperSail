use super::notes::{self, Note, NoteTextEdit};
use super::{Api, OwnedHandle, PdfDocument, Raw, SearchRect, page_point};
use crate::i18n::tr;
use same_file::Handle;
use std::ffi::{c_int, c_void};
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::ptr;
use tempfile::NamedTempFile;

mod embedded;
pub(crate) use embedded::{EmbeddedMark, MarkEdit};

pub(crate) const HIGHLIGHT_ALPHA: u8 = 80;

#[derive(Default)]
pub(crate) struct MarkupSlice<'a> {
    pub(crate) highlights: &'a [Highlight],
    pub(crate) notes: &'a [Note],
    pub(crate) edits: &'a [NoteTextEdit],
    pub(crate) graphics: &'a [super::graphics::Graphic],
    pub(crate) mark_edits: &'a [MarkEdit],
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub(crate) struct Highlight {
    pub style: TextStyle,
    pub pages: Vec<(usize, Vec<SearchRect>)>,
    pub color: [u8; 3],
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum TextStyle {
    #[default]
    Highlight,
    Underline,
    Squiggly,
    Strike,
}

impl TextStyle {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Highlight => "高亮",
            Self::Underline => "下划线",
            Self::Squiggly => "波浪线",
            Self::Strike => "删除线",
        }
    }
}

/// Geometry in PDF points. The origin is the top left of the ink rectangle,
/// with y increasing down the displayed page.
pub(crate) struct TextStroke {
    pub y: f32,
    pub weight: f32,
    pub amplitude: f32,
    half_waves: usize,
    width: f32,
}

impl TextStroke {
    pub fn new(style: TextStyle, width: f32, height: f32) -> Self {
        let weight = (height * 0.052).clamp(0.35, 1.35);
        let gap = (height * 0.09).clamp(0.45, 2.2);
        let (amplitude, half_waves) = if style == TextStyle::Squiggly {
            let wavelength = (height * 0.65).clamp(3.2, 13.);
            let waves = (width / wavelength).round().clamp(1., 4096.) as usize;
            (
                (height * 0.065).clamp(0.28, 1.45).min(width * 0.12),
                waves * 2,
            )
        } else {
            (0., 0)
        };
        let y = if style == TextStyle::Strike {
            height * 0.5
        } else {
            height + gap + weight * 0.5 + amplitude
        };
        Self {
            y,
            weight,
            amplitude,
            half_waves,
            width,
        }
    }

    /// Cubic half-waves meet at a common tangent. Both ends stay exactly
    /// within the selected run, including for a single punctuation mark.
    pub fn curves(&self) -> impl Iterator<Item = [[f32; 2]; 3]> + '_ {
        (0..self.half_waves).map(|i| {
            let dx = self.width / self.half_waves as f32;
            let x = i as f32 * dx;
            let peak = if i % 2 == 0 {
                self.amplitude
            } else {
                -self.amplitude
            };
            let control_y = self.y + peak * 4. / 3.;
            [
                [x + dx / 3., control_y],
                [x + 2. * dx / 3., control_y],
                [(i + 1) as f32 * dx, self.y],
            ]
        })
    }
}

// FPDF_FILEWRITE is the first two members. PDFium calls WriteBlock synchronously
// and borrows this structure only for the duration of FPDF_SaveAsCopy().
#[repr(C)]
pub(super) struct PdfWriter<'a> {
    version: c_int,
    write_block: unsafe extern "C" fn(*mut Self, *const c_void, u32) -> c_int,
    file: &'a mut File,
    error: Option<io::Error>,
}

unsafe extern "C" fn write_block(
    writer: *mut PdfWriter<'_>,
    bytes: *const c_void,
    len: u32,
) -> c_int {
    if len == 0 {
        return 1;
    }
    let writer = unsafe { &mut *writer };
    if writer.error.is_some() || bytes.is_null() {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(bytes.cast::<u8>(), len as usize) };
    match writer.file.write_all(bytes) {
        Ok(()) => 1,
        Err(e) => {
            writer.error = Some(e);
            0
        }
    }
}

pub(super) fn save_document(
    api: &Api,
    document: Raw,
    file: &mut File,
    incremental: bool,
) -> Result<(), String> {
    let mut writer = PdfWriter {
        version: 1,
        write_block,
        file,
        error: None,
    };
    let ok = unsafe { (api.FPDF_SaveAsCopy)(document, &mut writer, u32::from(incremental)) };
    if let Some(error) = writer.error {
        return Err(crate::tr_format!(
            "写入 PDF 失败：{error}",
            "Could not write the PDF: {error}"
        ));
    }
    if ok == 0 {
        return Err(tr("无法写入 PDF 副本").into());
    }
    Ok(())
}

fn destination(path: &Path) -> Result<Option<Handle>, String> {
    match Handle::from_path(path) {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(crate::tr_format!(
            "无法检查目标文件：{e}",
            "Could not inspect the destination file: {e}"
        )),
    }
}

impl PdfDocument {
    #[cfg(test)]
    pub(crate) fn export_annotations<'a>(
        &self,
        path: &Path,
        highlights: &[Highlight],
        notes: &[Note],
        edits: &[NoteTextEdit],
        open_documents: impl Iterator<Item = &'a PdfDocument>,
    ) -> Result<(), String> {
        self.export_markup(
            path,
            MarkupSlice {
                highlights,
                notes,
                edits,
                ..Default::default()
            },
            open_documents,
        )
    }
    pub(crate) fn export_markup<'a>(
        &self,
        path: &Path,
        markup: MarkupSlice<'_>,
        open_documents: impl Iterator<Item = &'a PdfDocument>,
    ) -> Result<(), String> {
        let MarkupSlice {
            highlights,
            notes,
            edits,
            graphics,
            mark_edits,
        } = markup;
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let original_target = destination(&path)?;
        for doc in open_documents {
            if crate::session::same_path(&path, &doc.path) {
                return Err(tr("请选择其他文件名，当前打开的 PDF 不能被覆盖").into());
            }
            if let Some(target) = &original_target {
                let source = doc
                    ._memory
                    ._file
                    .try_clone()
                    .and_then(Handle::from_file)
                    .map_err(|e| {
                        crate::tr_format!(
                            "无法检查源文件：{e}",
                            "Could not inspect the source file: {e}"
                        )
                    })?;
                if source == *target {
                    return Err(tr("目标与已打开的 PDF 指向同一文件，请选择其他文件名").into());
                }
            }
        }
        let parent = path.parent().ok_or(tr("目标文件路径无效"))?;
        let mut staged = NamedTempFile::new_in(parent).map_err(|e| {
            crate::tr_format!(
                "无法创建临时文件：{e}",
                "Could not create a temporary file: {e}"
            )
        })?;
        if highlights.is_empty()
            && notes.is_empty()
            && edits.is_empty()
            && graphics.is_empty()
            && mark_edits.is_empty()
        {
            let source = unsafe {
                std::slice::from_raw_parts(
                    self._memory.start.as_ptr().cast::<u8>(),
                    self._memory.len,
                )
            };
            staged.write_all(source).map_err(|e| {
                crate::tr_format!("写入 PDF 失败：{e}", "Could not write the PDF: {e}")
            })?;
        } else {
            if !self.can_annotate() {
                return Err(tr("此 PDF 的权限禁止添加批注").into());
            }
            self.write_annotation_copy(
                staged.as_file_mut(),
                highlights,
                notes,
                edits,
                graphics,
                mark_edits,
            )?;
        }
        staged
            .as_file()
            .sync_all()
            .map_err(|e| crate::tr_format!("写入 PDF 失败：{e}", "Could not write the PDF: {e}"))?;
        if original_target != destination(&path)? {
            return Err(tr("保存期间目标文件已变化，请重新选择文件名").into());
        }
        let overwrite = original_target.is_some();
        drop(original_target);
        let result = if overwrite {
            staged.persist(&path)
        } else {
            staged.persist_noclobber(&path)
        };
        result.map(|_| ()).map_err(|e| {
            crate::tr_format!(
                "无法保存到 {}：{}",
                "Could not save to {}: {}",
                path.display(),
                e.error
            )
        })
    }

    fn write_annotation_copy(
        &self,
        file: &mut File,
        highlights: &[Highlight],
        notes: &[Note],
        edits: &[NoteTextEdit],
        graphics: &[super::graphics::Graphic],
        mark_edits: &[MarkEdit],
    ) -> Result<(), String> {
        let api = &self.runtime.api;
        // The source might already have been renamed. Use the retained immutable
        // mapping, exactly as read by the live tab, and a separate PDFium document.
        let raw = unsafe {
            (api.FPDF_LoadMemDocument64)(
                self._memory.start.as_ptr(),
                self._memory.len,
                self.password.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
            )
        };
        if raw.is_null() {
            return Err(tr("无法创建用于另存的 PDF 副本").into());
        }
        let copy = OwnedHandle {
            raw,
            close: api.FPDF_CloseDocument,
        };
        let page = |index: usize| {
            if index >= self.count {
                return Err(tr("批注页码超出范围").to_owned());
            }
            let raw = unsafe { (api.FPDF_LoadPage)(copy.raw, index as i32) };
            if raw.is_null() {
                return Err(crate::tr_format!(
                    "无法加载批注所在的第 {} 页",
                    "Could not load page {} for annotation",
                    index + 1
                ));
            }
            Ok(OwnedHandle {
                raw,
                close: api.FPDF_ClosePage,
            })
        };
        // Source indices refer to the original /Annots array on each page.
        for edit in edits {
            let target = page(edit.page)?;
            notes::update_note(api, target.raw, edit)?;
        }
        for graphic in graphics.iter().filter(|g| g.source_index.is_some()) {
            let target = page(graphic.page)?;
            super::graphics::write(api, copy.raw, target.raw, graphic)?;
        }
        // Update source objects first. Remove marks in reverse index order
        // before appending any new annotations.
        let mut changes: Vec<_> = mark_edits.iter().collect();
        changes.sort_by_key(|e| (e.page, std::cmp::Reverse(e.index)));
        for group in changes.chunk_by(|a, b| a.page == b.page) {
            if group.windows(2).any(|pair| pair[0].index == pair[1].index) {
                return Err(crate::tr_format!(
                    "同一批注有多个修改。",
                    "Duplicate changes for the same annotation."
                ));
            }
            let target = page(group[0].page)?;
            for change in group {
                embedded::apply(api, target.raw, change)?;
            }
        }
        for highlight in highlights {
            if highlight.pages.is_empty() {
                return Err(tr("高亮缺少页面").into());
            }
            for (index, rects) in &highlight.pages {
                let page = page(*index)?;
                write_annotation(api, page.raw, rects, highlight.color, highlight.style)?;
            }
        }
        for note in notes {
            let target = page(note.page)?;
            notes::write_note(api, target.raw, self.page_size(note.page)?, note)?;
        }
        for mark in graphics.iter().filter(|g| g.source_index.is_none()) {
            let target = page(mark.page)?;
            super::graphics::write(api, copy.raw, target.raw, mark)?;
        }
        let mut writer = PdfWriter {
            version: 1,
            write_block,
            file,
            error: None,
        };
        // FPDF_INCREMENTAL retains the source revision and its security handler.
        let saved = unsafe { (api.FPDF_SaveAsCopy)(copy.raw, &mut writer, 1) };
        if let Some(e) = writer.error {
            return Err(crate::tr_format!(
                "写入 PDF 失败：{e}",
                "Could not write the PDF: {e}"
            ));
        }
        if saved == 0 {
            return Err(tr("PDF 引擎未能保存批注").into());
        }
        Ok(())
    }
}

fn write_annotation(
    api: &Api,
    page: Raw,
    rects: &[SearchRect],
    color: [u8; 3],
    style: TextStyle,
) -> Result<(), String> {
    if rects.is_empty() {
        return Err(tr("高亮缺少选区").into());
    }
    let subtype = match style {
        TextStyle::Highlight => 9,
        TextStyle::Underline => 10,
        TextStyle::Squiggly => 11,
        TextStyle::Strike => 12,
    };
    let raw = unsafe { (api.FPDFPage_CreateAnnot)(page, subtype) };
    if raw.is_null() {
        return Err(tr("无法创建高亮批注").into());
    }
    let annot = OwnedHandle {
        raw,
        close: api.FPDFPage_CloseAnnot,
    };
    set_mark_appearance(api, page, annot.raw, rects, color, style, true)
}

pub(super) fn set_mark_appearance(
    api: &Api,
    page: Raw,
    annot: Raw,
    rects: &[SearchRect],
    color: [u8; 3],
    style: TextStyle,
    creating: bool,
) -> Result<(), String> {
    if rects.is_empty() {
        return Err(tr("高亮缺少选区").into());
    }
    let [r, g, b] = color.map(|v| f32::from(v) / 255.);
    let mut appearance = format!("q /GS gs {r:.5} {g:.5} {b:.5} rg\n");
    let mut bounds = [f32::MAX, f32::MIN, f32::MIN, f32::MAX];
    // Older single-range annotations sometimes only carry /Rect. Preserve
    // the original text range before the new stroke enlarges that rectangle.
    let add_quads = creating || unsafe { (api.FPDFAnnot_CountAttachmentPoints)(annot) } == 0;
    for (index, rect) in rects.iter().enumerate() {
        if !(0.0 <= rect.left
            && rect.left < rect.right
            && rect.right <= 1.0
            && 0.0 <= rect.top
            && rect.top < rect.bottom
            && rect.bottom <= 1.0)
        {
            return Err(tr("高亮选区坐标无效").into());
        }
        let (x1, y1) = page_point(api, page, rect.left.into(), rect.top.into())?;
        let (lx, ly) = page_point(api, page, rect.left.into(), rect.bottom.into())?;
        let (x2, y2) = page_point(api, page, rect.right.into(), rect.bottom.into())?;
        let quad = [[x1, y1], [x1 + x2 - lx, y1 + y2 - ly], [lx, ly], [x2, y2]];
        let [[x1, y1], [rx, ry], [lx, ly], [x2, y2]] = if creating {
            quad
        } else {
            embedded::source_quad(api, annot, index).unwrap_or(quad)
        };
        let (wx, wy) = (x2 - lx, y2 - ly);
        let (hx, hy) = (lx - x1, ly - y1);
        let width = wx.hypot(wy);
        let height = hx.hypot(hy);
        let (left, top, right, bottom) = (
            x1.min(rx).min(lx).min(x2) as f32,
            y1.max(ry).max(ly).max(y2) as f32,
            x1.max(rx).max(lx).max(x2) as f32,
            y1.min(ry).min(ly).min(y2) as f32,
        );
        if left >= right || bottom >= top || width <= 0. || height <= 0. {
            return Err(tr("高亮选区面积为零").into());
        }
        bounds = [
            bounds[0].min(left),
            bounds[1].max(top),
            bounds[2].max(right),
            bounds[3].min(bottom),
        ];
        // Z order in reading direction, including rotated pages. Keep the
        // attachment points on the glyphs even when the stroke is below them.
        let quad = [x1, y1, rx, ry, lx, ly, x2, y2].map(|v| v as f32);
        if add_quads && unsafe { (api.FPDFAnnot_AppendAttachmentPoints)(annot, &quad) } == 0 {
            return Err(tr("无法保存高亮四边形").into());
        }
        if style != TextStyle::Highlight {
            let stroke = TextStroke::new(style, width as f32, height as f32);
            let project = |[x, y]: [f32; 2]| {
                let u = f64::from(x) / width;
                let v = f64::from(y) / height;
                let top = (x1 + (rx - x1) * u, y1 + (ry - y1) * u);
                let bottom = (lx + wx * u, ly + wy * u);
                (
                    top.0 + (bottom.0 - top.0) * v,
                    top.1 + (bottom.1 - top.1) * v,
                )
            };
            let (ax, ay) = project([0., stroke.y]);
            let weight = stroke.weight;
            writeln!(
                appearance,
                "{r:.5} {g:.5} {b:.5} RG {weight:.5} w {ax:.5} {ay:.5} m"
            )
            .unwrap();
            if style == TextStyle::Squiggly {
                for curve in stroke.curves() {
                    let [(cx, cy), (dx, dy), (ex, ey)] = curve.map(project);
                    writeln!(
                        appearance,
                        "{cx:.5} {cy:.5} {dx:.5} {dy:.5} {ex:.5} {ey:.5} c"
                    )
                    .unwrap();
                }
            } else {
                let (bx, by) = project([width as f32, stroke.y]);
                writeln!(appearance, "{bx:.5} {by:.5} l").unwrap();
            }
            appearance.push_str("S\n");
            // SetAP clips at /Rect. Include the full stroke outside the ink
            // rectangle and the half-width of its angled ends.
            for x in [-weight * 0.5, width as f32 + weight * 0.5] {
                for y in [
                    stroke.y - stroke.amplitude - weight * 0.5,
                    stroke.y + stroke.amplitude + weight * 0.5,
                ] {
                    let (px, py) = project([x, y]);
                    bounds[0] = bounds[0].min(px as f32);
                    bounds[1] = bounds[1].max(py as f32);
                    bounds[2] = bounds[2].max(px as f32);
                    bounds[3] = bounds[3].min(py as f32);
                }
            }
        } else {
            writeln!(
                appearance,
                "{x1:.5} {y1:.5} m {rx:.5} {ry:.5} l {x2:.5} {y2:.5} l {lx:.5} {ly:.5} l h"
            )
            .unwrap();
        }
    }
    appearance.push_str("f Q");
    let wide: Vec<u16> = appearance.encode_utf16().chain(Some(0)).collect();
    let [r, g, b] = color.map(u32::from);
    // A source can carry opacity in /CA or its appearance's graphics state.
    let alpha = if creating {
        if style == TextStyle::Highlight {
            u32::from(HIGHLIGHT_ALPHA)
        } else {
            255
        }
    } else {
        u32::from(embedded::rgba(api, annot, style).1)
    };
    // SetAP uses the final Rect for its BBox and creates the /GS opacity resource from /CA.
    let ok = unsafe {
        (if creating {
            (api.FPDFAnnot_SetFlags)(annot, 4) != 0 // FPDF_ANNOT_FLAG_PRINT
        } else {
            (api.FPDFAnnot_SetAP)(annot, 0, ptr::null()) != 0
        }) && (api.FPDFAnnot_SetRect)(annot, &bounds) != 0
            && (api.FPDFAnnot_SetColor)(annot, 0, r, g, b, alpha) != 0
            && (api.FPDFAnnot_SetAP)(annot, 0, wide.as_ptr()) != 0
    };
    if !ok {
        return Err(tr("无法写入高亮批注外观").into());
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn check_export(engine: &super::PdfEngine, doc: &PdfDocument, source: &Path) {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("批注.pdf");
    let alias = dir.path().join("source-alias.pdf");
    std::fs::hard_link(source, &alias).unwrap();
    let original = std::fs::read(source).unwrap();
    doc.export_annotations(&output, &[], &[], &[], std::iter::once(doc))
        .unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), original);
    let pages = [(0, "sediment basin"), (1, "River River")].map(|(page, query)| {
        let mut hits = doc
            .search_page(page, query, Default::default(), 8, || false)
            .unwrap()
            .hits;
        (page, hits.remove(0).rects)
    });
    let highlight = Highlight {
        style: Default::default(),
        pages: pages.into(),
        color: [255, 195, 70],
    };
    let marks = std::slice::from_ref(&highlight);
    for target in [source, &alias] {
        assert!(
            doc.export_annotations(target, marks, &[], &[], std::iter::once(doc))
                .is_err()
        );
    }
    doc.export_annotations(&output, marks, &[], &[], std::iter::once(doc))
        .unwrap();
    let first_copy = std::fs::read(&output).unwrap();
    let invalid = Highlight {
        style: Default::default(),
        pages: vec![(12, vec![])],
        color: highlight.color,
    };
    assert!(
        doc.export_annotations(&output, &[invalid], &[], &[], std::iter::once(doc))
            .is_err()
    );
    assert_eq!(std::fs::read(&output).unwrap(), first_copy);
    // Repeat export over an approved destination, starting from the original revision each time.
    doc.export_annotations(&output, marks, &[], &[], std::iter::once(doc))
        .unwrap();
    let saved = engine.open(&output, None).unwrap();
    super::links::check_fixture_links(&saved);
    assert_eq!(saved.outline().entries.len(), doc.outline().entries.len());
    let read_only = engine.open(source, None).unwrap();
    for (page_index, rects) in &highlight.pages {
        let first = rects[0];
        let bounds = [first.left, first.top, first.right, first.bottom];
        let original = doc.snapshot(None, *page_index, bounds, 150).unwrap();
        let edited = doc
            .snapshot(Some(&output), *page_index, bounds, 150)
            .unwrap();
        assert_ne!(original.bgra, edited.bgra);
        assert_eq!(
            edited.bgra,
            saved.snapshot(None, *page_index, bounds, 150).unwrap().bgra
        );
        let clean = read_only.render(*page_index, 400).unwrap();
        assert_eq!(doc.render(*page_index, 400).unwrap().bgra, clean.bgra);
        let marked = saved.render(*page_index, 400).unwrap();
        let mut changed_by_rect = vec![0; rects.len()];
        let mut outside = 0;
        for (i, (a, b)) in clean
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .zip(marked.bgra.as_chunks::<4>().0.iter())
            .enumerate()
        {
            if a == b {
                continue;
            }
            let x = (i % clean.width as usize) as f32 + 0.5;
            let y = (i / clean.width as usize) as f32 + 0.5;
            let found = rects.iter().position(|rect| {
                let (w, h) = (clean.width as f32, clean.height as f32);
                x >= rect.left * w - 1.
                    && x <= rect.right * w + 1.
                    && y >= rect.top * h - 1.
                    && y <= rect.bottom * h + 1.
            });
            if let Some(index) = found {
                if a[0] == 255 && b[2] > b[1] && b[1] > b[0] && b[0] > 90 {
                    changed_by_rect[index] += 1;
                }
            } else {
                outside += 1;
            }
        }
        assert!(
            changed_by_rect.iter().all(|n| *n > 15),
            "page {page_index}: {changed_by_rect:?}"
        );
        assert_eq!(outside, 0, "appearance leaked beyond text bounds");
    }
    drop(saved);
    // Render below a known ink rectangle on upright and rotated crop boxes.
    // The appearance stream and its /Rect must retain the gap and wave crests.
    let ink = SearchRect {
        left: 0.20,
        right: 0.75,
        top: 0.70,
        bottom: 0.76,
    };
    for style in [TextStyle::Underline, TextStyle::Squiggly] {
        let lines = [Highlight {
            style,
            pages: vec![(0, vec![ink]), (1, vec![ink])],
            color: [20, 45, 230],
        }];
        doc.export_annotations(&output, &lines, &[], &[], std::iter::once(doc))
            .unwrap();
        let saved = engine.open(&output, None).unwrap();
        for page in 0..2 {
            let (w, h) = doc.page_size(page).unwrap();
            let render = saved.render(page, (w * 6.) as u32).unwrap();
            let clean = doc.render(page, render.width).unwrap();
            let stroke = TextStroke::new(
                style,
                (ink.right - ink.left) * w as f32,
                (ink.bottom - ink.top) * h as f32,
            );
            let y0 = ink.top * render.height as f32;
            let top = y0 + (stroke.y - stroke.amplitude - stroke.weight * 0.5) * 6.;
            let bottom = y0 + (stroke.y + stroke.amplitude + stroke.weight * 0.5) * 6.;
            let mut extents = [f32::MAX, f32::MIN];
            for (i, (p, original)) in render
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .zip(clean.bgra.as_chunks::<4>().0.iter())
                .enumerate()
            {
                let x = (i % render.width as usize) as f32 / render.width as f32;
                let y = (i / render.width as usize) as f32 + 0.5;
                if p != original
                    && x > ink.left
                    && x < ink.right
                    && (p[0] as i32) - (p[2] as i32) > 130
                {
                    extents = [extents[0].min(y), extents[1].max(y)];
                }
            }
            assert!(extents[0] > ink.bottom * render.height as f32);
            assert!(
                (extents[0] - top).abs() <= 2. && (extents[1] - bottom).abs() <= 2.,
                "{style:?} page {page}: {extents:?} vs {top}..{bottom}"
            );
        }
    }
    // Two independent operations on the same page must both survive reloading its handle.
    let margin = Highlight {
        style: Default::default(),
        pages: vec![(
            0,
            vec![SearchRect {
                left: 0.85,
                top: 0.85,
                right: 0.95,
                bottom: 0.95,
            }],
        )],
        color: [30, 200, 100],
    };
    doc.export_annotations(
        &output,
        &[highlight, margin],
        &[],
        &[],
        std::iter::once(doc),
    )
    .unwrap();
    let two = engine.open(&output, None).unwrap();
    let combined = two.render(0, 200).unwrap();
    let marks = &combined.marks;
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[1].color, [30, 200, 100]);
    let ids = [marks[0].index, marks[1].index];
    let hidden = two
        .render_for_screen(0, (combined.width, combined.height), false, false, &ids)
        .unwrap();
    assert_eq!(hidden.marks.len(), 2);
    assert!(hidden.bgra == doc.render(0, 200).unwrap().bgra);
    let changed = dir.path().join("edited-marks.pdf");
    let color = [36, 73, 220];
    let edits = [
        MarkEdit {
            page: 0,
            index: ids[0],
            color: None,
        },
        MarkEdit {
            page: 0,
            index: ids[1],
            color: Some(color),
        },
    ];
    two.export_markup(
        &changed,
        MarkupSlice {
            mark_edits: &edits,
            ..Default::default()
        },
        std::iter::once(&two),
    )
    .unwrap();
    let changed = engine.open(&changed, None).unwrap();
    let result = changed.render(0, 200).unwrap();
    assert_eq!(result.marks.len(), 1);
    assert_eq!(result.marks[0].color, color);
    assert!(result.bgra != combined.bgra);
    assert_eq!(changed.render(1, 200).unwrap().marks.len(), 1);
    super::links::check_fixture_links(&changed);
    let offset = (90 * 200 + 180) * 4;
    let pixel = &combined.bgra[offset..offset + 4];
    assert!(pixel[1] > pixel[0] && pixel[0] > pixel[2]);
    // The earlier amber operation is still present alongside the green operation.
    assert!(
        combined
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[2] > p[1] && p[1] > p[0])
    );
    drop(two);
    doc.export_annotations(&output, &[], &[], &[], std::iter::once(doc))
        .unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), original);
    assert_eq!(std::fs::read(source).unwrap(), original);

    // One AES-128 blank page with distinct reader/owner passwords and
    // annotation permission cleared. Reopening the saved revision verifies
    // that both the password and the permission dictionary survived.
    let encrypted = dir.path().join("protected.pdf");
    std::fs::write(
        &encrypted,
        include_bytes!("fixtures/highlight-permissions.pdf"),
    )
    .unwrap();
    let restricted = engine.open(&encrypted, Some("reader")).unwrap();
    let owner = engine.open(&encrypted, Some("owner")).unwrap();
    let mark = Highlight {
        style: Default::default(),
        pages: vec![(
            0,
            vec![SearchRect {
                left: 0.1,
                top: 0.2,
                right: 0.6,
                bottom: 0.3,
            }],
        )],
        color: [255, 195, 70],
    };
    let target = dir.path().join("annotated-protected.pdf");
    let marks = std::slice::from_ref(&mark);
    let notes = [Note {
        page: 0,
        x: 0.72,
        y: 0.65,
        text: "加密测试".into(),
    }];
    let denied =
        restricted.export_annotations(&target, marks, &notes, &[], std::iter::once(&restricted));
    assert!(denied.unwrap_err().contains("权限") && !target.exists());
    owner
        .export_annotations(&target, marks, &notes, &[], std::iter::once(&owner))
        .unwrap();
    assert!(engine.open(&target, None).is_err());
    let restricted_copy = engine.open(&target, Some("reader")).unwrap();
    assert!(!restricted_copy.can_annotate());
    let rendered = restricted_copy.render(0, 100).unwrap();
    assert_eq!(rendered.notes.len(), 1);
    assert_eq!(rendered.notes[0].text, notes[0].text);
    assert!(!rendered.notes[0].editable);
    let pixel = &rendered.bgra[(25 * 100 + 35) * 4..][..4];
    assert!(pixel[0] < pixel[1] && pixel[1] < pixel[2]);
    let writable_copy = engine.open(&target, Some("owner")).unwrap();
    assert!(writable_copy.render(0, 100).unwrap().notes[0].editable);
    embedded::check_slanted_highlight(engine, source, dir.path());
}
