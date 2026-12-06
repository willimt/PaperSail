use super::{Api, Graphic, Kind, OwnedHandle, Raw, TextLayout, Vertex, page_point};
use crate::pdf::{PdfDocument, links::project, notes::string_value};

use std::ffi::CStr;

const CURRENT_KEYS: (&CStr, &CStr) = (c"PaperSailTextLayout1", c"PaperSailFontFamily");
const LEGACY_KEYS: (&CStr, &CStr) = (c"FolioFerryTextLayout1", c"FolioFerryFontFamily");
const SHARED_KEYS_VERSION: &CStr = c"PaperSailSharedTextKeys";

fn annotation(api: &Api, page: Raw, index: usize) -> Option<OwnedHandle> {
    let raw = unsafe { (api.FPDFPage_GetAnnot)(page, i32::try_from(index).ok()?) };
    (!raw.is_null()).then(|| OwnedHandle {
        raw,
        close: api.FPDFPage_CloseAnnot,
    })
}

fn get_appearance(api: &Api, annot: Raw) -> Option<String> {
    let bytes = unsafe { (api.FPDFAnnot_GetAP)(annot, 0, std::ptr::null_mut(), 0) };
    if !(4..=16 * 1024 * 1024).contains(&bytes) || bytes % 2 != 0 {
        return None;
    }
    let mut buffer = vec![0u16; bytes as usize / 2];
    let used = unsafe { (api.FPDFAnnot_GetAP)(annot, 0, buffer.as_mut_ptr(), bytes) };
    if used != bytes || buffer.pop() != Some(0) {
        return None;
    }
    String::from_utf16(&buffer).ok()
}

// Earlier releases wrote these closed glyph contours without an ownership tag.
// Only accept our exact path grammar and matching annotation rectangle. This
// leaves standard FreeText, rich text, and customized appearances to PDFium.
const EDGE_EPS: f32 = 2.0 / 65536.0;

fn clamp_unit_edge(v: f32) -> Option<f32> {
    ((-EDGE_EPS)..=(1.0 + EDGE_EPS))
        .contains(&v)
        .then(|| v.clamp(0.0, 1.0))
}

fn clamp_unit_point([x, y]: [f32; 2]) -> Option<[f32; 2]> {
    Some([clamp_unit_edge(x)?, clamp_unit_edge(y)?])
}

fn contours(api: &Api, page: Raw, annot: Raw) -> Option<(Vec<Vec<Vertex>>, [u8; 3], f32)> {
    let appearance = get_appearance(api, annot)?;
    let (header, body) = appearance.split_once('\n')?;
    let mut tokens = header.split_whitespace();
    if tokens.next()? != "q" {
        return None;
    }
    let mut rgb = [0.; 3];
    for channel in &mut rgb {
        *channel = tokens.next()?.parse::<f32>().ok()?;
        if !(0.0..=1.).contains(channel) {
            return None;
        }
    }
    let [r, g, b] = rgb;
    let weight = header
        .split_ascii_whitespace()
        .nth(9)?
        .parse::<f32>()
        .ok()?;
    if !(0.0..=100.).contains(&weight)
        || header
            != format!("q {r:.4} {g:.4} {b:.4} RG {r:.4} {g:.4} {b:.4} rg {weight:.3} w 1 J 1 j")
    {
        return None;
    }
    let body = body.strip_suffix("f*\nQ")?;
    let mut paths = Vec::new();
    let mut stroke = Vec::new();
    let mut bounds = [f32::MAX, f32::MIN, f32::MIN, f32::MAX];
    for line in body.lines() {
        if line == "h" {
            if stroke.len() < 2 {
                return None;
            }
            paths.push(std::mem::take(&mut stroke));
            continue;
        }
        let mut tokens = line.split_ascii_whitespace();
        let x = tokens.next()?.parse::<f32>().ok()?;
        let y = tokens.next()?.parse::<f32>().ok()?;
        let op = tokens.next()?;
        if op != if stroke.is_empty() { "m" } else { "l" } || tokens.next().is_some() {
            return None;
        }
        let v = project(api, page, x, y).and_then(clamp_unit_point)?;
        bounds = [
            bounds[0].min(x),
            bounds[1].max(y),
            bounds[2].max(x),
            bounds[3].min(y),
        ];
        stroke.push(v);
    }
    let mut rect = [0.; 4];
    if paths.is_empty()
        || !stroke.is_empty()
        || unsafe { (api.FPDFAnnot_GetRect)(annot, &mut rect) } == 0
    {
        return None;
    }
    let [l, t, r, b] = bounds;
    if !rect
        .into_iter()
        .zip([l - weight, t + weight, r + weight, b - weight])
        .all(|(a, b)| (a - b).abs() < 0.05)
    {
        return None;
    }
    Some((paths, rgb.map(|v| (v * 255.).round() as u8), weight))
}

pub(super) fn read(
    api: &Api,
    page: Raw,
    annot: Raw,
    page_number: usize,
    index: usize,
) -> Option<Graphic> {
    if unsafe { (api.FPDFAnnot_GetSubtype)(annot) } != 3
        || unsafe { (api.FPDFAnnot_GetFlags)(annot) } & !4 != 0
    {
        return None;
    }
    let caption = string_value(api, annot, c"Contents", 32768)?;
    if caption.trim().is_empty() {
        return None;
    }
    let (paths, color, weight) = contours(api, page, annot)?;
    // FolioFerry edits only its own keys. Earlier PaperSail builds did the reverse.
    let [primary, fallback] =
        if string_value(api, annot, SHARED_KEYS_VERSION, 1).as_deref() == Some("1") {
            [LEGACY_KEYS, CURRENT_KEYS]
        } else {
            [CURRENT_KEYS, LEGACY_KEYS]
        };
    let mut layout = string_value(api, annot, primary.0, 512)?;
    if layout.is_empty() {
        layout = string_value(api, annot, fallback.0, 512)?;
    }
    let text_layout = if layout.is_empty() || layout == "null" {
        None
    } else {
        let [x1, y1, x2, y2, font_size]: [f32; 5] = serde_json::from_str(&layout).ok()?;
        let a = project(api, page, x1, y1).and_then(clamp_unit_point)?;
        let b = project(api, page, x2, y2).and_then(clamp_unit_point)?;
        let bounds = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ];
        if bounds[0] >= bounds[2]
            || bounds[1] >= bounds[3]
            || !font_size.is_finite()
            || font_size <= 0.
        {
            return None;
        }
        let family = string_value(api, annot, primary.1, 128)
            .filter(|name| !name.is_empty())
            .or_else(|| string_value(api, annot, fallback.1, 128))
            .filter(|name| !name.is_empty() && !name.chars().any(char::is_control))
            .unwrap_or_else(super::default_text_family);
        Some(TextLayout {
            bounds,
            font_size,
            family,
        })
    };
    Some(Graphic {
        page: page_number,
        kind: Kind::Text,
        color,
        weight,
        paths,
        image: None,
        caption: Some(caption),
        source_index: Some(index),
        text_layout,
    })
}

pub(super) fn write_layout(
    api: &Api,
    page: Raw,
    annot: Raw,
    layout: Option<&TextLayout>,
) -> Result<(), String> {
    let value = if let Some(layout) = layout {
        let [l, t, r, b] = layout.bounds;
        if !layout.bounds.iter().all(|v| (0.0..=1.).contains(v))
            || l >= r
            || t >= b
            || !layout.font_size.is_finite()
            || layout.font_size <= 0.
        {
            return Err(crate::tr_format!(
                "文本框布局无效。",
                "Invalid text box layout."
            ));
        }
        let name: Vec<u16> = layout.family.encode_utf16().chain(Some(0)).collect();
        if ![CURRENT_KEYS, LEGACY_KEYS]
            .into_iter()
            .all(|(_, family)| unsafe {
                (api.FPDFAnnot_SetStringValue)(annot, family.as_ptr(), name.as_ptr()) != 0
            })
        {
            return Err(crate::tr_format!(
                "无法保存文本框字体。",
                "Could not save the text box font."
            ));
        }
        let a = page_point(api, page, l.into(), t.into())?;
        let b = page_point(api, page, r.into(), b.into())?;
        serde_json::to_string(&[a.0, a.1, b.0, b.1, f64::from(layout.font_size)])
            .map_err(|e| e.to_string())?
    } else {
        "null".into()
    };
    let wide: Vec<_> = value.encode_utf16().chain(Some(0)).collect();
    let ok = unsafe {
        [CURRENT_KEYS, LEGACY_KEYS].into_iter().all(|(layout, _)| {
            (api.FPDFAnnot_SetStringValue)(annot, layout.as_ptr(), wide.as_ptr()) != 0
        }) && (api.FPDFAnnot_SetStringValue)(
            annot,
            SHARED_KEYS_VERSION.as_ptr(),
            [49u16, 0].as_ptr(),
        ) != 0
    };
    if !ok {
        return Err(crate::tr_format!(
            "无法保存文本框布局。",
            "Could not save the text box layout."
        ));
    }
    Ok(())
}

impl PdfDocument {
    pub(in crate::pdf) fn editable_text_boxes(
        &self,
        page: Raw,
        page_number: usize,
    ) -> Vec<Graphic> {
        if !self.can_annotate() {
            return Vec::new();
        }
        let api = &self.runtime.api;
        (0..unsafe { (api.FPDFPage_GetAnnotCount)(page) })
            .filter_map(|i| {
                let handle = annotation(api, page, i as usize)?;
                read(api, page, handle.raw, page_number, i as usize)
            })
            .collect()
    }
    pub(in crate::pdf) fn hide_requested_annotations(
        &self,
        page: Raw,
        index: usize,
        requested: &[usize],
        parsed: Option<(&[Graphic], &[crate::pdf::highlights::EmbeddedMark])>,
    ) -> Result<Option<HiddenAnnotations<'_>>, String> {
        if requested.is_empty() {
            return Ok(None);
        }
        let mut cache = self.editable_annotation_indices.borrow_mut();
        let eligible = match cache.iter().find(|(p, _)| *p == index) {
            Some((_, indices)) => indices.clone(),
            None => {
                let owned;
                let (boxes, marks) = match parsed {
                    Some(parsed) => parsed,
                    None => {
                        owned = (self.editable_text_boxes(page, index), self.page_marks(page));
                        (&owned.0[..], &owned.1[..])
                    }
                };
                let mut indices: Vec<_> = boxes
                    .iter()
                    .filter_map(|g| g.source_index)
                    .chain(marks.iter().filter(|m| m.editable).map(|m| m.index))
                    .collect();
                indices.sort_unstable();
                let indices = std::rc::Rc::<[usize]>::from(indices);
                cache.push_front((index, indices.clone()));
                cache.truncate(32);
                indices
            }
        };
        if requested.iter().any(|i| eligible.binary_search(i).is_err()) {
            return Err(crate::tr_format!(
                "第 {} 页的原批注无法编辑。",
                "The original annotation on page {} cannot be edited.",
                index + 1
            ));
        }
        let mut selected = requested.to_vec();
        selected.sort_unstable();
        selected.dedup();
        hide_annotations(&self.runtime.api, page, &selected).map(Some)
    }
}

pub(in crate::pdf) struct HiddenAnnotations<'a> {
    api: &'a Api,
    annotations: Vec<(OwnedHandle, i32)>,
}
impl Drop for HiddenAnnotations<'_> {
    fn drop(&mut self) {
        for (annot, flags) in &self.annotations {
            unsafe {
                (self.api.FPDFAnnot_SetFlags)(annot.raw, *flags);
            }
        }
    }
}
fn hide_annotations<'a>(
    api: &'a Api,
    page: Raw,
    indices: &[usize],
) -> Result<HiddenAnnotations<'a>, String> {
    let mut hidden = HiddenAnnotations {
        api,
        annotations: Vec::with_capacity(indices.len()),
    };
    for &index in indices {
        let err = || crate::tr_format!("无法绘制批注。", "Could not render the annotation.");
        let annot = annotation(api, page, index).ok_or_else(err)?;
        let flags = unsafe { (api.FPDFAnnot_GetFlags)(annot.raw) };
        if unsafe { (api.FPDFAnnot_SetFlags)(annot.raw, flags | 2) } == 0 {
            return Err(err());
        }
        hidden.annotations.push((annot, flags));
    }
    Ok(hidden)
}
