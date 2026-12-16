use super::{Api, OwnedHandle, Raw, page_point};
use crate::i18n::tr;
use std::{fmt::Write as _, sync::Arc};

pub(crate) mod freehand;
mod text_box;

pub type Vertex = [f32; 2];

#[derive(Clone)]
pub struct Listing {
    pub page: usize,
    pub index: usize,
    pub y: Option<f32>,
    pub label: &'static str,
    pub text: String,
}

pub(crate) fn draft_key_for_path(path: &std::path::Path) -> Option<String> {
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::File::options()
            .read(true)
            .share_mode(0x1 | 0x4)
            .open(path)
            .ok()?
    };
    #[cfg(not(windows))]
    let file = std::fs::File::open(path).ok()?;
    draft_key_from_file(path, &file, None)
}

pub(super) fn draft_key_from_file(
    path: &std::path::Path,
    file: &std::fs::File,
    mapped: Option<&[u8]>,
) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Seek, SeekFrom};
    let mut hash = Sha256::new();
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    {
        use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
        for c in canonical.as_os_str().encode_wide() {
            hash.update(c.to_le_bytes());
        }
        for value in [
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
            info.nFileSizeHigh,
            info.nFileSizeLow,
            info.ftLastWriteTime.dwHighDateTime,
            info.ftLastWriteTime.dwLowDateTime,
        ] {
            hash.update(value.to_le_bytes());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
        let meta = file.metadata().ok()?;
        hash.update(canonical.as_os_str().as_bytes());
        for value in [
            meta.dev(),
            meta.ino(),
            meta.size(),
            meta.mtime() as u64,
            meta.mtime_nsec() as u64,
        ] {
            hash.update(value.to_le_bytes());
        }
    }
    if let Some(bytes) = mapped {
        hash.update(&bytes[..bytes.len().min(65536)]);
        hash.update(&bytes[bytes.len().saturating_sub(65536)..]);
    } else {
        let mut reader = file.try_clone().ok()?;
        let len = reader.metadata().ok()?.len() as usize;
        let head_len = len.min(65536);
        let mut buf = vec![0u8; head_len];
        reader.seek(SeekFrom::Start(0)).ok()?;
        reader.read_exact(&mut buf).ok()?;
        hash.update(&buf);
        let tail_start = len.saturating_sub(65536);
        let tail_len = len - tail_start;
        if tail_len > 0 {
            buf.resize(tail_len, 0);
            reader.seek(SeekFrom::Start(tail_start as u64)).ok()?;
            reader.read_exact(&mut buf).ok()?;
            hash.update(&buf);
        }
    }
    Some(format!("{:x}", hash.finalize()))
}

impl super::PdfDocument {
    pub fn draft_key(&self) -> Option<String> {
        let bytes = unsafe {
            std::slice::from_raw_parts(self._memory.start.as_ptr().cast::<u8>(), self._memory.len)
        };
        draft_key_from_file(&self.path, &self._memory._file, Some(bytes))
    }
    pub fn annotation_listing(&self, index: usize) -> Result<Vec<Listing>, String> {
        let p = self.page(index)?;
        let api = &self.runtime.api;
        let mut rows = Vec::new();
        for i in 0..unsafe { (api.FPDFPage_GetAnnotCount)(p.raw) } {
            let raw = unsafe { (api.FPDFPage_GetAnnot)(p.raw, i) };
            if raw.is_null() {
                continue;
            }
            let a = OwnedHandle {
                raw,
                close: api.FPDFPage_CloseAnnot,
            };
            let flags = unsafe { (api.FPDFAnnot_GetFlags)(a.raw) };
            if flags < 0 || flags & (2 | 32) != 0 {
                continue;
            }
            let label = match unsafe { (api.FPDFAnnot_GetSubtype)(a.raw) } {
                1 => "便签",
                3 => "文本框",
                4 => "直线",
                5 => "矩形",
                6 => "椭圆",
                7 => "多边形",
                8 => "折线",
                9 => "高亮",
                10 => "下划线",
                11 => "波浪线",
                12 => "删除线",
                13 => "图章",
                15 => "笔迹",
                _ => continue,
            };
            let text =
                super::notes::string_value(api, a.raw, c"Contents", 32_768).unwrap_or_default();
            let y = annotation_top(api, p.raw, a.raw);
            rows.push(Listing {
                page: index,
                index: i as usize,
                y,
                label,
                text,
            });
        }
        Ok(rows)
    }
}

fn annotation_top(api: &Api, page: Raw, annot: Raw) -> Option<f32> {
    let mut bounds = [0.; 4];
    if unsafe { (api.FPDFAnnot_GetRect)(annot, &mut bounds) } == 0 {
        return None;
    }
    let [x1, y1, x2, y2] = bounds;
    let (x1, y1, x2, y2) = (x1.min(x2), y1.max(y2), x1.max(x2), y1.min(y2));
    let flags = unsafe { (api.FPDFAnnot_GetFlags)(annot) };
    let (x2, y2) = if flags & 16 != 0 {
        let (dx, dy) = (x2 - x1, y2 - y1);
        match unsafe { (api.FPDFPage_GetRotation)(page) } {
            1 => (x1 - dy, y1 + dx),
            2 => (x1 - dx, y1 - dy),
            3 => (x1 + dy, y1 - dx),
            _ => (x2, y2),
        }
    } else {
        (x2, y2)
    };
    let [_, dy1] = super::links::project(api, page, x1, y1)?;
    let [_, dy2] = super::links::project(api, page, x2, y2)?;
    Some(dy1.min(dy2).clamp(0., 1.))
}
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Ink,
    Signature,
    Rectangle,
    Ellipse,
    Arrow,
    Stamp,
    Text,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ink => "画笔",
            Self::Signature => "手写签名",
            Self::Rectangle => "矩形",
            Self::Ellipse => "椭圆",
            Self::Arrow => "箭头",
            Self::Stamp => "图片签名",
            Self::Text => "文本框",
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Picture {
    #[serde(skip, default = "Picture::next_id")]
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub png: Vec<u8>,
}
impl Picture {
    fn next_id() -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn from_image(img: image::DynamicImage, png: Vec<u8>) -> Self {
        let (width, height) = (img.width(), img.height());
        let mut bgra = img.into_rgba8().into_raw();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Self {
            id: Self::next_id(),
            width,
            height,
            bgra,
            png,
        }
    }
    pub(crate) fn from_draft_png(png: Vec<u8>) -> Result<Self, String> {
        let mut reader =
            image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        reader.limits(limits);
        let decoded = reader.decode().map_err(|e| {
            crate::tr_format!(
                "无法读取草稿图片：{e}",
                "Could not read the draft image: {e}"
            )
        })?;
        Ok(Self::from_image(decoded, png))
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct Graphic {
    pub page: usize,
    pub kind: Kind,
    pub color: [u8; 3],
    pub weight: f32,
    /// Normalized displayed-page coordinates. An image uses its top-left and bottom-right corners.
    pub paths: Vec<Vec<Vertex>>,
    pub image: Option<Arc<Picture>>,
    pub caption: Option<String>,
    /// An existing annotation on this page replaced by this graphic when saving.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_layout: Option<TextLayout>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct TextLayout {
    /// Left, top, right and bottom in displayed-page coordinates.
    pub bounds: [f32; 4],
    pub font_size: f32,
    #[serde(default = "default_text_family")]
    pub family: String,
}

pub(crate) const DEFAULT_TEXT_FAMILY: &str = "Microsoft YaHei";
fn default_text_family() -> String {
    DEFAULT_TEXT_FAMILY.into()
}

pub(super) fn write(api: &Api, doc: Raw, page: Raw, g: &Graphic) -> Result<(), String> {
    let mut paths = Vec::new();
    let mut bounds = [f32::MAX, f32::MIN, f32::MIN, f32::MAX];
    for stroke in &g.paths {
        if stroke.len() < 2 {
            return Err(tr("批注笔迹为空").into());
        }
        let mut path = Vec::with_capacity(stroke.len());
        for &[x, y] in stroke {
            if !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y) {
                return Err(tr("批注坐标超出页面").into());
            }
            let (x, y) = page_point(api, page, x.into(), y.into())?;
            let v = [x as f32, y as f32];
            bounds = [
                bounds[0].min(v[0]),
                bounds[1].max(v[1]),
                bounds[2].max(v[0]),
                bounds[3].min(v[1]),
            ];
            path.push(v);
        }
        paths.push(path);
    }
    if paths.is_empty() {
        return Err(tr("没有可写入的批注").into());
    }
    let subtype = match g.kind {
        Kind::Rectangle => 5,
        Kind::Ellipse => 6,
        Kind::Stamp => 13,
        Kind::Text => 3,
        _ => 15,
    };
    let raw = if let Some(index) = g.source_index {
        if g.kind != Kind::Text {
            return Err(tr("批注索引无效").into());
        }
        unsafe {
            (api.FPDFPage_GetAnnot)(page, i32::try_from(index).map_err(|_| tr("批注索引无效"))?)
        }
    } else {
        unsafe { (api.FPDFPage_CreateAnnot)(page, subtype) }
    };
    if raw.is_null() {
        return Err(tr("PDF 引擎未能创建批注").into());
    }
    let a = OwnedHandle {
        raw,
        close: api.FPDFPage_CloseAnnot,
    };
    if let Some(index) = g.source_index
        && (text_box::read(api, page, a.raw, g.page, index).is_none()
            || unsafe { (api.FPDFAnnot_SetAP)(a.raw, 0, std::ptr::null()) } == 0)
    {
        return Err(crate::tr_format!(
            "无法修改原文本框。",
            "Could not modify the original text box."
        ));
    }
    let [r, bg, b] = g.color.map(u32::from);
    if subtype != 13 {
        let pad = g.weight;
        bounds = [
            bounds[0] - pad,
            bounds[1] + pad,
            bounds[2] + pad,
            bounds[3] - pad,
        ];
    }
    if unsafe {
        (g.source_index.is_none() && (api.FPDFAnnot_SetFlags)(a.raw, 4) == 0)
            || (api.FPDFAnnot_SetRect)(a.raw, &bounds) == 0
            || (api.FPDFAnnot_SetColor)(a.raw, 0, r, bg, b, 255) == 0
    } {
        return Err(tr("无法设置批注属性").into());
    }
    let title: Vec<u16> = g
        .caption
        .as_deref()
        .unwrap_or_else(|| tr(g.kind.label()))
        .encode_utf16()
        .chain(Some(0))
        .collect();
    if unsafe { (api.FPDFAnnot_SetStringValue)(a.raw, c"Contents".as_ptr(), title.as_ptr()) } == 0 {
        return Err(tr("无法写入批注说明").into());
    }
    if g.kind == Kind::Text && (g.text_layout.is_some() || g.source_index.is_some()) {
        text_box::write_layout(api, page, a.raw, g.text_layout.as_ref())?;
    }
    if let Some(picture) = &g.image {
        let stroke = &g.paths[0];
        let (&[left, top], &[right, bottom]) = (stroke.first().unwrap(), stroke.last().unwrap());
        let project = |x: f32, y: f32| page_point(api, page, x.into(), y.into());
        let (x, y) = project(left, bottom)?;
        let (u, v) = project(right, bottom)?;
        let (s, t) = project(left, top)?;
        let matrix = [
            (u - x) as f32,
            (v - y) as f32,
            (s - x) as f32,
            (t - y) as f32,
            x as f32,
            y as f32,
        ];
        let w = picture.width as i32;
        let h = picture.height as i32;
        if w <= 0 || h <= 0 || picture.bgra.len() != w as usize * h as usize * 4 {
            return Err(tr("签名图像无效").into());
        }
        let raw =
            unsafe { (api.FPDFBitmap_CreateEx)(w, h, 4, picture.bgra.as_ptr() as Raw, w * 4) };
        if raw.is_null() {
            return Err(tr("无法创建签名位图").into());
        }
        let bitmap = OwnedHandle {
            raw,
            close: api.FPDFBitmap_Destroy,
        };
        let raw = unsafe { (api.FPDFPageObj_NewImageObj)(doc) };
        if raw.is_null() {
            return Err(tr("无法创建签名图像").into());
        }
        let obj = OwnedHandle {
            raw,
            close: api.FPDFPageObj_Destroy,
        };
        let inserted = unsafe {
            (api.FPDFImageObj_SetBitmap)(std::ptr::null_mut(), 0, obj.raw, bitmap.raw) != 0
                && (api.FPDFPageObj_SetMatrix)(obj.raw, &matrix) != 0
                && (api.FPDFAnnot_AppendObject)(a.raw, obj.raw) != 0
        };
        if !inserted {
            return Err(tr("无法嵌入签名图像").into());
        }
        std::mem::forget(obj); // Annotation owns the image after AppendObject.
        return Ok(());
    }
    let [r, green, b] = g.color.map(|v| f32::from(v) / 255.);
    let mut appearance = format!(
        "q {r:.4} {green:.4} {b:.4} RG {r:.4} {green:.4} {b:.4} rg {:.3} w 1 J 1 j\n",
        g.weight
    );
    for path in &paths {
        if subtype == 15
            && unsafe { (api.FPDFAnnot_AddInkStroke)(a.raw, path.as_ptr(), path.len()) } < 0
        {
            return Err(tr("无法保存笔迹坐标").into());
        }
        if matches!(g.kind, Kind::Ink | Kind::Signature) {
            let [x, y] = path[0];
            writeln!(appearance, "{x:.4} {y:.4} m").unwrap();
            freehand::segments(path[0], path[1..].iter().copied(), g.weight, |segment| {
                match segment {
                    freehand::Segment::Line([x, y]) => writeln!(appearance, "{x:.4} {y:.4} l"),
                    freehand::Segment::Cubic([a, b], [c, d], [x, y]) => {
                        writeln!(appearance, "{a:.4} {b:.4} {c:.4} {d:.4} {x:.4} {y:.4} c")
                    }
                }
                .unwrap()
            });
            appearance.push_str("S\n");
            continue;
        }
        for (i, [x, y]) in path.iter().enumerate() {
            writeln!(
                appearance,
                "{x:.4} {y:.4} {}",
                if i == 0 { "m" } else { "l" }
            )
            .unwrap();
        }
        appearance.push_str(match g.kind {
            Kind::Text => "h\n",
            Kind::Rectangle | Kind::Ellipse => "h S\n",
            _ => "S\n",
        });
    }
    if g.kind == Kind::Text {
        appearance.push_str("f*\n");
    }
    appearance.push('Q');
    let wide: Vec<u16> = appearance.encode_utf16().chain(Some(0)).collect();
    if unsafe { (api.FPDFAnnot_SetAP)(a.raw, 0, wide.as_ptr()) } == 0 {
        return Err(tr("无法写入批注外观").into());
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn check_export(engine: &super::PdfEngine, doc: &super::PdfDocument) {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("签名.pdf");
    let image = Arc::new(Picture {
        id: Picture::next_id(),
        width: 2,
        height: 2,
        bgra: vec![0, 0, 250, 255, 0, 0, 0, 0, 0, 0, 250, 255, 0, 0, 0, 0],
        png: vec![],
    });
    let mut graphics = vec![];
    for page in 0..2 {
        for (i, kind) in [
            Kind::Ink,
            Kind::Signature,
            Kind::Rectangle,
            Kind::Ellipse,
            Kind::Arrow,
            Kind::Text,
            Kind::Stamp,
        ]
        .into_iter()
        .enumerate()
        {
            let x = 0.05 + 0.13 * i as f32;
            let y = 0.8;
            let paths = if kind == Kind::Stamp {
                vec![vec![[x, y], [x + 0.09, y + 0.1]]]
            } else {
                vec![vec![[x, y], [x + 0.09, y + 0.1], [x, y + 0.1], [x, y]]]
            };
            graphics.push(Graphic {
                source_index: None,
                text_layout: None,
                page,
                kind,
                paths,
                color: [170, 20, 50],
                weight: 1.6,
                image: (kind == Kind::Stamp).then(|| image.clone()),
                caption: (kind == Kind::Text).then(|| "图例".to_owned()),
            });
        }
    }
    for page in 0..2 {
        // A later, partially opaque annotation overlaps part of the text box.
        let mut cover = graphics
            .iter()
            .find(|g| g.page == page && g.kind == Kind::Stamp)
            .unwrap()
            .clone();
        cover.paths = vec![vec![[0.71, 0.86], [0.77, 0.89]]];
        graphics.push(cover);
        let mut other = graphics
            .iter()
            .find(|g| g.page == page && g.kind == Kind::Text)
            .unwrap()
            .clone();
        for point in other.paths.iter_mut().flatten() {
            point[1] -= 0.3;
        }
        other.caption = Some("另一处文字".into());
        graphics.push(other);
    }
    use super::SearchRect;
    use super::highlights::{Highlight, TextStyle};
    let marks =
        [TextStyle::Underline, TextStyle::Squiggly, TextStyle::Strike].map(|style| Highlight {
            pages: vec![(
                0,
                vec![SearchRect {
                    left: 0.2,
                    top: 0.1,
                    right: 0.6,
                    bottom: 0.15,
                }],
            )],
            style,
            color: [170, 20, 50],
        });
    doc.export_markup(
        &target,
        super::highlights::MarkupSlice {
            highlights: &marks,
            graphics: &graphics,
            ..Default::default()
        },
        std::iter::once(doc),
    )
    .unwrap();
    let output = engine.open(&target, None).unwrap();
    for page in 0..2 {
        let rows = output.annotation_listing(page).unwrap();
        assert!(rows.iter().any(|r| r.text == "图例" && r.label == "文本框"));
        for t in ["画笔", "手写签名", "图片签名", "箭头"] {
            assert!(rows.iter().any(|r| r.text == t));
        }
        if page == 0 {
            for t in ["下划线", "波浪线", "删除线"] {
                assert!(rows.iter().any(|r| r.label == t));
            }
        }
        let clean = doc.render(page, 500).unwrap();
        let render = output.render(page, 500).unwrap();
        let size = (render.width, render.height);
        let untouched = output
            .render_for_screen(page, size, false, false, &[])
            .unwrap();
        assert_eq!(
            untouched.text_boxes.len(),
            2,
            "recognize older, unmarked text boxes"
        );
        assert!(
            untouched.bgra == render.bgra,
            "preserve the original stacking order"
        );
        assert!(output.render_thumbnail(page, size).unwrap().bgra == render.bgra);
        let mut edited = untouched.text_boxes.into_iter().next().unwrap();
        let source_index = edited.source_index;
        let mask = [source_index.unwrap()];
        let screen = output
            .render_for_screen(page, size, false, false, &mask)
            .unwrap();
        let second = screen.text_boxes[1].source_index.unwrap();
        let both = output
            .render_for_screen(page, size, false, false, &[mask[0], second])
            .unwrap();
        assert!(
            both.bgra != screen.bgra,
            "the unedited box must stay in the native layer"
        );
        let stamp = rows.iter().find(|r| r.label == "图章").unwrap().index;
        assert!(
            output
                .render_for_screen(page, size, false, false, &[mask[0], stamp])
                .is_err()
        );
        assert!(
            output
                .render_for_screen(page, size, false, false, &[usize::MAX])
                .is_err()
        );
        let duplicate_mask = [mask[0], mask[0]];
        let guarded = output
            .render_for_screen(page, size, false, false, &duplicate_mask)
            .unwrap();
        assert!(
            guarded.bgra == screen.bgra,
            "only editable text boxes may be masked"
        );
        assert!(
            screen.bgra != render.bgra,
            "glyph outlines are painted separately in the editor"
        );
        edited.caption = Some("修改后的文字\nLine two".into());
        edited.text_layout = Some(TextLayout {
            bounds: [0.20, 0.45, 0.48, 0.63],
            font_size: 14.,
            family: "Consolas".into(),
        });
        for p in edited.paths.iter_mut().flatten() {
            p[0] -= 0.50;
            p[1] -= 0.30;
        }
        let modified = dir.path().join(format!("edited-{page}.pdf"));
        output
            .export_markup(
                &modified,
                super::highlights::MarkupSlice {
                    graphics: &[edited],
                    ..Default::default()
                },
                std::iter::once(&output),
            )
            .unwrap();
        let reopened = engine.open(&modified, None).unwrap();
        let listing = reopened.annotation_listing(page).unwrap();
        assert_eq!(listing.len(), rows.len());
        assert_eq!(listing.iter().filter(|r| r.label == "文本框").count(), 2);
        assert!(listing.iter().any(|r| r.text == "另一处文字"));
        assert!(!listing.iter().any(|r| r.text == "图例"));
        let native = reopened
            .render_thumbnail(page, (render.width, render.height))
            .unwrap();
        assert!(native.bgra != render.bgra);
        let reread = reopened
            .render_for_screen(page, size, false, false, &mask)
            .unwrap();
        assert!(
            reread.bgra == screen.bgra,
            "no duplicate or ghost remains after moving"
        );
        let restored = &reread.text_boxes[0];
        assert_eq!(restored.source_index, source_index);
        assert_eq!(restored.caption.as_deref(), Some("修改后的文字\nLine two"));
        let layout = restored.text_layout.as_ref().unwrap();
        assert_eq!(layout.font_size, 14.);
        assert_eq!(layout.family, "Consolas");
        for (got, expected) in layout.bounds.into_iter().zip([0.20, 0.45, 0.48, 0.63]) {
            assert!(
                (got - expected).abs() < 0.0001,
                "rotated or cropped bounds drifted"
            );
        }
        // Flush-edge text boxes (0.0 / 1.0) must remain editable across 4-decimal rounding.
        let edge_box = Graphic {
            page,
            kind: Kind::Text,
            color: [10, 20, 30],
            weight: 1.0,
            paths: vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.2], [0.0, 0.2]]],
            image: None,
            caption: Some("Edge".into()),
            source_index: None,
            text_layout: Some(TextLayout {
                bounds: [0.0, 0.0, 1.0, 0.2],
                font_size: 12.,
                family: "Consolas".into(),
            }),
        };
        let edge_file = dir.path().join(format!("edge-{page}.pdf"));
        reopened
            .export_markup(
                &edge_file,
                super::highlights::MarkupSlice {
                    graphics: &[edge_box],
                    ..Default::default()
                },
                std::iter::once(&reopened),
            )
            .unwrap();
        let edge_doc = engine.open(&edge_file, None).unwrap();
        let edge_screen = edge_doc
            .render_for_screen(page, size, false, false, &[])
            .unwrap();
        assert!(
            edge_screen
                .text_boxes
                .iter()
                .any(|g| g.caption.as_deref() == Some("Edge")),
            "flush page-edge text box on page {page} lost editability"
        );
        let region = super::RasterRegion {
            page_width: render.width,
            page_height: render.height,
            x: 0,
            y: 0,
            width: render.width,
            height: render.height,
        };
        assert!(
            reopened
                .render_tile(page, region, false, false, &mask)
                .unwrap()
                == reread.bgra
        );
        assert!(
            reopened
                .render_tile(page, region, false, false, &[])
                .unwrap()
                == native.bgra
        );
        let api = &reopened.runtime.api;
        let pdf_page = reopened.page(page).unwrap();
        let index = source_index.unwrap();
        let raw = unsafe { (api.FPDFPage_GetAnnot)(pdf_page.raw, index as i32) };
        assert!(!raw.is_null());
        let annot = OwnedHandle {
            raw,
            close: api.FPDFPage_CloseAnnot,
        };
        let get = |key| super::notes::string_value(api, annot.raw, key, 512).unwrap();
        let set = |key, value: &str| super::notes::set_test_string(api, annot.raw, key, value);
        let read_layout = || {
            text_box::read(api, pdf_page.raw, annot.raw, page, index)
                .unwrap()
                .text_layout
                .unwrap()
        };
        let current = c"PaperSailTextLayout1";
        let legacy = c"FolioFerryTextLayout1";
        let family = c"PaperSailFontFamily";
        let old_family = c"FolioFerryFontFamily";
        let original = get(current);
        assert_eq!(get(legacy), original);
        assert_eq!(get(old_family), "Consolas");
        assert_eq!(get(family), "Consolas");

        // Reproduce FolioFerry 1.5's in-place writes, then reopen the actual saved PDF.
        let mut revised: [f64; 5] = serde_json::from_str(&get(legacy)).unwrap();
        revised[4] = 22.;
        set(legacy, &serde_json::to_string(&revised).unwrap());
        set(old_family, "Arial");
        set(c"Contents", "Revised by FolioFerry");
        let old_copy = dir.path().join(format!("folioferry-text-{page}.pdf"));
        super::highlights::save_document(
            api,
            reopened.handle.raw,
            &mut std::fs::File::create(&old_copy).unwrap(),
            true,
        )
        .unwrap();
        let roundtrip = engine.open(&old_copy, None).unwrap();
        let screen = roundtrip
            .render_for_screen(page, size, false, false, &mask)
            .unwrap();
        let edited = screen
            .text_boxes
            .iter()
            .find(|g| g.source_index == Some(index))
            .unwrap();
        assert_eq!(edited.caption.as_deref(), Some("Revised by FolioFerry"));
        let from_old = edited.text_layout.as_ref().unwrap();
        assert_eq!(from_old.font_size, 22.);
        assert_eq!(from_old.family, "Arial");
        assert_eq!(from_old.bounds, layout.bounds);

        // Earlier single-key writers could leave a stale legacy value behind.
        set(c"PaperSailSharedTextKeys", "");
        assert_eq!(read_layout(), *layout);
        set(legacy, "");
        set(old_family, "");
        assert_eq!(read_layout(), *layout);
        set(legacy, &original);
        set(old_family, "Consolas");
        set(current, "");
        set(family, "");
        assert_eq!(read_layout(), *layout);

        // Locked annotations and third-party FreeText must stay in the native layer.
        assert_ne!(unsafe { (api.FPDFAnnot_SetFlags)(annot.raw, 4 | 128) }, 0);
        assert!(text_box::read(api, pdf_page.raw, annot.raw, page, index).is_none());
        assert_ne!(unsafe { (api.FPDFAnnot_SetFlags)(annot.raw, 4) }, 0);
        let foreign: Vec<u16> = "q BT (External) Tj ET Q"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        assert_ne!(
            unsafe { (api.FPDFAnnot_SetAP)(annot.raw, 0, foreign.as_ptr()) },
            0
        );
        assert!(text_box::read(api, pdf_page.raw, annot.raw, page, index).is_none());
        for i in 0..7 {
            let x = 0.05 + 0.13 * i as f32;
            let sample = |col: f32| {
                let ix = ((col * render.width as f32) as usize
                    + ((0.85 * render.height as f32) as usize) * render.width as usize)
                    * 4;
                &render.bgra[ix..ix + 4]
            };
            if i == 6 {
                assert!(
                    sample(x + 0.018)[2] > 180 && sample(x + 0.018)[0] < 50,
                    "page {page} stamp pixels {:?}",
                    sample(x + 0.018)
                );
                assert!(
                    sample(x + 0.073)[0] > 200,
                    "PNG alpha mask lost: {:?}",
                    sample(x + 0.073)
                );
            }
            let mut changed = 0;
            for row in
                ((0.78 * render.height as f32) as usize)..((0.92 * render.height as f32) as usize)
            {
                for col in ((x * render.width as f32) as usize)
                    ..(((x + 0.1) * render.width as f32) as usize)
                {
                    let n = (row * render.width as usize + col) * 4;
                    if render.bgra[n..n + 3] != clean.bgra[n..n + 3] {
                        changed += 1;
                    }
                }
            }
            assert!(changed > 5, "page {page}, missing graphic {i}");
        }
    }
}
