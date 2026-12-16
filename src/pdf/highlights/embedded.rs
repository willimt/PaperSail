use super::{Api, OwnedHandle, PdfDocument, Raw, SearchRect, TextStyle, set_mark_appearance};
use crate::pdf::links::project;

#[derive(Clone, Debug)]
pub(crate) struct EmbeddedMark {
    pub index: usize,
    pub style: TextStyle,
    pub rects: Vec<SearchRect>,
    /// Displayed page fractions, in reading order (top left/right, bottom left/right).
    pub quads: Vec<[[f32; 2]; 4]>,
    pub color: [u8; 3],
    pub alpha: u8,
    pub editable: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct MarkEdit {
    pub page: usize,
    pub index: usize,
    pub color: Option<[u8; 3]>,
}

fn annotation(api: &Api, page: Raw, index: usize) -> Option<OwnedHandle> {
    let raw = unsafe { (api.FPDFPage_GetAnnot)(page, index.try_into().ok()?) };
    (!raw.is_null()).then(|| OwnedHandle {
        raw,
        close: api.FPDFPage_CloseAnnot,
    })
}

fn style(api: &Api, annot: Raw) -> Option<TextStyle> {
    Some(match unsafe { (api.FPDFAnnot_GetSubtype)(annot) } {
        9 => TextStyle::Highlight,
        10 => TextStyle::Underline,
        11 => TextStyle::Squiggly,
        12 => TextStyle::Strike,
        _ => return None,
    })
}

fn writable(flags: i32) -> bool {
    // Invisible, Hidden, NoView, ReadOnly, Locked and LockedContents.
    flags >= 0 && flags & (1 | 2 | 32 | 64 | 128 | 512) == 0
}

pub(super) fn rgba(api: &Api, annot: Raw, style: TextStyle) -> ([u8; 3], u8) {
    let (mut r, mut g, mut b, mut a) = (0, 0, 0, 0);
    unsafe {
        if (api.FPDFAnnot_GetColor)(annot, 0, &mut r, &mut g, &mut b, &mut a) == 0 {
            // PDFium exposes a stored appearance's colors through its drawing objects.
            let obj = (api.FPDFAnnot_GetObject)(annot, 0);
            let get = if style == TextStyle::Highlight {
                api.FPDFPageObj_GetFillColor
            } else {
                api.FPDFPageObj_GetStrokeColor
            };
            if obj.is_null() || get(obj, &mut r, &mut g, &mut b, &mut a) == 0 {
                (r, g, b, a) = if style == TextStyle::Highlight {
                    (255, 255, 0, 255)
                } else {
                    (0, 0, 0, 255)
                };
            }
        }
    }
    let mut opacity = 1.;
    if unsafe { (api.FPDFAnnot_GetNumberValue)(annot, c"CA".as_ptr(), &mut opacity) } != 0 {
        a = (opacity.clamp(0., 1.) * 255.).round() as u32;
    }
    // Native highlights commonly use 100% opacity with Multiply blending.
    // Our PDF and screen appearances use normal blending: opaque paint here
    // would cover every glyph underneath the mark.
    if style == TextStyle::Highlight && a == 255 {
        a = u32::from(super::HIGHLIGHT_ALPHA);
    }
    ([r as u8, g as u8, b as u8], a as u8)
}

fn clipped_bounds(points: &[[f32; 2]]) -> Option<SearchRect> {
    let mut rect = SearchRect {
        left: 1.,
        top: 1.,
        right: 0.,
        bottom: 0.,
    };
    for &[x, y] in points {
        rect.left = rect.left.min(x.max(0.));
        rect.top = rect.top.min(y.max(0.));
        rect.right = rect.right.max(x.min(1.));
        rect.bottom = rect.bottom.max(y.min(1.));
    }
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}

fn quads(api: &Api, page: Raw, annot: Raw) -> Option<Vec<[[f32; 2]; 4]>> {
    let count = unsafe { (api.FPDFAnnot_CountAttachmentPoints)(annot) };
    if count == 0 {
        // Some writers only supply /Rect for a single text range.
        let mut bounds = [0.; 4];
        if unsafe { (api.FPDFAnnot_GetRect)(annot, &mut bounds) } == 0 {
            return None;
        }
        let [x1, y1, x2, y2] = bounds;
        let r = clipped_bounds(&[project(api, page, x1, y1)?, project(api, page, x2, y2)?])?;
        return Some(vec![[
            [r.left, r.top],
            [r.right, r.top],
            [r.left, r.bottom],
            [r.right, r.bottom],
        ]]);
    }
    if count > 65_536 {
        return None;
    }
    (0..count)
        .map(|i| {
            let mut projected = [[0.; 2]; 4];
            for ([x, y], p) in source_quad(api, annot, i)?.into_iter().zip(&mut projected) {
                *p = project(api, page, x as f32, y as f32)?;
            }
            Some(projected)
        })
        .collect()
}

/// Convert Acrobat Z order and ISO counterclockwise order into reading order
/// without flattening rotated or skewed text to its axis-aligned bounds.
pub(super) fn source_quad(api: &Api, annot: Raw, index: usize) -> Option<[[f64; 2]; 4]> {
    let mut quad = [0.; 8];
    if unsafe { (api.FPDFAnnot_GetAttachmentPoints)(annot, index, &mut quad) } == 0 {
        return None;
    }
    let [ax, ay, bx, by, cx, cy, dx, dy] = quad.map(f64::from);
    if (bx - ax) * (dx - cx) + (by - ay) * (dy - cy) >= 0. {
        Some([[ax, ay], [bx, by], [cx, cy], [dx, dy]])
    } else {
        Some([[dx, dy], [cx, cy], [ax, ay], [bx, by]])
    }
}

impl PdfDocument {
    pub(in crate::pdf) fn page_marks(&self, page: Raw) -> Vec<EmbeddedMark> {
        let api = &self.runtime.api;
        let writable_doc = self.can_annotate();
        let count = unsafe { (api.FPDFPage_GetAnnotCount)(page) }.max(0) as usize;
        (0..count)
            .filter_map(|index| {
                let a = annotation(api, page, index)?;
                let style = style(api, a.raw)?;
                let flags = unsafe { (api.FPDFAnnot_GetFlags)(a.raw) };
                if flags < 0 || flags & (1 | 2 | 32) != 0 {
                    return None;
                }
                let quads = quads(api, page, a.raw)?;
                let rects = quads
                    .iter()
                    .map(|q| clipped_bounds(q))
                    .collect::<Option<Vec<_>>>()?;
                let (color, alpha) = rgba(api, a.raw, style);
                Some(EmbeddedMark {
                    index,
                    style,
                    rects,
                    quads,
                    color,
                    alpha,
                    editable: writable_doc && writable(flags),
                })
            })
            .collect()
    }
}

pub(super) fn apply(api: &Api, page: Raw, edit: &MarkEdit) -> Result<(), String> {
    let invalid = || {
        crate::tr_format!(
            "原文字标记无法编辑。",
            "The original text mark cannot be edited."
        )
    };
    let a = annotation(api, page, edit.index).ok_or_else(invalid)?;
    let style = style(api, a.raw).ok_or_else(invalid)?;
    if !writable(unsafe { (api.FPDFAnnot_GetFlags)(a.raw) }) {
        return Err(invalid());
    }
    if let Some(color) = edit.color {
        let ranges = quads(api, page, a.raw)
            .and_then(|qs| {
                qs.iter()
                    .map(|q| clipped_bounds(q))
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(invalid)?;
        return set_mark_appearance(api, page, a.raw, &ranges, color, style, false);
    }
    drop(a);
    if unsafe { (api.FPDFPage_RemoveAnnot)(page, edit.index as i32) } == 0 {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn check_slanted_highlight(
    engine: &crate::pdf::PdfEngine,
    source: &std::path::Path,
    dir: &std::path::Path,
) {
    let input = dir.join("angled-source.pdf");
    let output = dir.join("angled-edited.pdf");
    let doc = engine.open(source, None).unwrap();
    let api = &doc.runtime.api;
    let page = doc.page(0).unwrap();
    // A third-party style, ISO-ordered inclined parallelogram with a comment.
    let quad = [85., 65., 145., 85., 141., 97., 81., 77.];
    let label: Vec<u16> = "Review me".encode_utf16().chain(Some(0)).collect();
    let annot = OwnedHandle {
        raw: unsafe { (api.FPDFPage_CreateAnnot)(page.raw, 9) },
        close: api.FPDFPage_CloseAnnot,
    };
    assert!(!annot.raw.is_null());
    unsafe {
        assert_ne!((api.FPDFAnnot_AppendAttachmentPoints)(annot.raw, &quad), 0);
        assert_ne!(
            (api.FPDFAnnot_SetRect)(annot.raw, &[81., 97., 145., 65.]),
            0
        );
        assert_ne!((api.FPDFAnnot_SetColor)(annot.raw, 0, 255, 128, 0, 255), 0);
        assert_eq!(
            rgba(api, annot.raw, TextStyle::Highlight).1,
            super::HIGHLIGHT_ALPHA
        );
        assert_ne!((api.FPDFAnnot_SetColor)(annot.raw, 0, 255, 128, 0, 110), 0);
        assert_ne!(
            (api.FPDFAnnot_SetStringValue)(annot.raw, c"Contents".as_ptr(), label.as_ptr()),
            0
        );
    }
    drop(annot);
    drop(page);
    super::save_document(
        api,
        doc.handle.raw,
        &mut std::fs::File::create(&input).unwrap(),
        false,
    )
    .unwrap();
    let before = engine.open(&input, None).unwrap();
    let raster = before.render(0, 400).unwrap();
    let edit = MarkEdit {
        page: 0,
        index: raster.marks[0].index,
        color: Some([38, 170, 232]),
    };
    before
        .export_markup(
            &output,
            super::MarkupSlice {
                mark_edits: std::slice::from_ref(&edit),
                ..Default::default()
            },
            std::iter::once(&before),
        )
        .unwrap();
    let after = engine.open(&output, None).unwrap();
    let page = after.page(0).unwrap();
    let a = annotation(api, page.raw, edit.index).unwrap();
    let mut reread = [0.; 8];
    let mut alpha = 0.;
    unsafe {
        assert_ne!(
            (api.FPDFAnnot_GetAttachmentPoints)(a.raw, 0, &mut reread),
            0
        );
        assert_ne!(
            (api.FPDFAnnot_GetNumberValue)(a.raw, c"CA".as_ptr(), &mut alpha),
            0
        );
    }
    assert_eq!(reread, quad);
    assert!((alpha - 110. / 255.).abs() < 0.01);
    assert_eq!(
        crate::pdf::notes::string_value(api, a.raw, c"Contents", 100).as_deref(),
        Some("Review me")
    );
    let marked = after.render(0, 400).unwrap();
    assert_eq!(marked.marks[0].color, edit.color.unwrap());
    assert_eq!(marked.marks[0].alpha, 110);
    assert_eq!(
        marked.marks[0].quads[0][0],
        project(api, page.raw, 81., 77.).unwrap()
    );
    let clean = doc
        .render_for_screen(
            0,
            (marked.width, marked.height),
            false,
            false,
            &[edit.index],
        )
        .unwrap();
    for (xy, painted) in [([113., 81.], true), ([86., 92.], false)] {
        let [x, y] = project(api, page.raw, xy[0], xy[1]).unwrap();
        let offset = ((y * marked.height as f32) as usize * marked.width as usize
            + (x * marked.width as f32) as usize)
            * 4;
        assert_eq!(
            marked.bgra[offset..offset + 3] != clean.bgra[offset..offset + 3],
            painted
        );
    }
}
