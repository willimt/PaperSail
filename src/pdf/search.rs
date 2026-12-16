use super::{Api, OwnedHandle, PdfDocument, Raw};
use crate::i18n::tr;
use std::ops::Range;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub(crate) struct SearchRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct SearchHit {
    pub rects: Vec<SearchRect>,
    pub excerpt: String,
    /// Byte range of this occurrence in the normalized, visible excerpt.
    pub highlight: Range<usize>,
}

/// PDFium's FS_RECTF in unrotated PDF user space.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct PageBounds {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) right: f32,
    pub(super) bottom: f32,
}

impl PageBounds {
    pub(super) fn glyph_box(&self, api: &Api, text: Raw, index: i32) -> Option<[f64; 4]> {
        let (mut l, mut r, mut b, mut t) = (0., 0., 0., 0.);
        let ok = unsafe { (api.FPDFText_GetCharBox)(text, index, &mut l, &mut r, &mut b, &mut t) };
        if ok == 0 || ![l, r, b, t].iter().all(|v| v.is_finite()) {
            return None;
        }
        let clipped = [
            l.max(self.left.into()),
            r.min(self.right.into()),
            b.max(self.bottom.into()),
            t.min(self.top.into()),
        ];
        (clipped[0] <= clipped[1] && clipped[2] <= clipped[3]).then_some(clipped)
    }
}

#[derive(Default, Debug)]
pub(crate) struct PageMatches {
    pub hits: Vec<SearchHit>,
    /// At least one more hit with visible geometry exists on this page.
    pub truncated: bool,
}

pub(crate) const MAX_SEARCH_HITS: usize = 5000;

#[derive(Clone, Copy, Default)]
pub(crate) struct SearchOptions {
    pub match_case: bool,
    pub whole_word: bool,
}

pub(crate) type SearchBatch = Vec<(usize, Result<PageMatches, String>)>;

impl PdfDocument {
    pub(crate) fn search_page(
        &self,
        index: usize,
        query: &str,
        options: SearchOptions,
        limit: usize,
        canceled: impl Fn() -> bool,
    ) -> Result<PageMatches, String> {
        if query.trim().is_empty() {
            return Ok(PageMatches::default());
        }
        if query.contains('\0') {
            return Err(tr("查找文字包含无效字符").into());
        }
        let query_utf16: Vec<_> = query.encode_utf16().chain(Some(0)).collect();
        self.search_page_utf16(index, &query_utf16, options, limit, &canceled)
    }

    pub(crate) fn search_batch(
        &self,
        start_page: usize,
        max_pages: usize,
        query: &str,
        options: SearchOptions,
        mut limit: usize,
        canceled: impl Fn() -> bool,
    ) -> Result<SearchBatch, String> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        if query.contains('\0') {
            return Err(tr("查找文字包含无效字符").into());
        }
        let query_utf16: Vec<_> = query.encode_utf16().chain(Some(0)).collect();
        let end = start_page.saturating_add(max_pages).min(self.count);
        let mut results = Vec::new();
        for page in start_page..end {
            if canceled() {
                break;
            }
            let outcome = self.search_page_utf16(page, &query_utf16, options, limit, &canceled);
            let mut stop = false;
            if let Ok(ref m) = outcome {
                limit = limit.saturating_sub(m.hits.len());
                if !m.hits.is_empty() || (limit == 0 && m.truncated) {
                    stop = true;
                }
            }
            results.push((page, outcome));
            if stop {
                break;
            }
        }
        Ok(results)
    }

    fn search_page_utf16(
        &self,
        index: usize,
        query: &[u16],
        options: SearchOptions,
        limit: usize,
        canceled: &impl Fn() -> bool,
    ) -> Result<PageMatches, String> {
        let mut matches = PageMatches::default();
        let limit = limit.min(MAX_SEARCH_HITS);
        let page = self.page(index)?;
        let text = self.text_page(&page)?;
        let api = &self.runtime.api;
        let mut bounds = PageBounds::default();
        if unsafe { (api.FPDF_GetPageBoundingBox)(page.raw, &mut bounds) } == 0 {
            return Err(tr("无法读取页面裁剪范围").into());
        }
        let chars = unsafe { (api.FPDFText_CountChars)(text.raw) };
        if chars < 0 {
            return Err(tr("无法读取 PDF 文字层").into());
        }
        // FPDF_MATCHCASE and FPDF_MATCHWHOLEWORD from fpdf_text.h.
        let flags = u32::from(options.match_case) | (u32::from(options.whole_word) << 1);
        let raw = unsafe { (api.FPDFText_FindStart)(text.raw, query.as_ptr(), flags, 0) };
        if raw.is_null() {
            return Err(tr("无法开始 PDF 文字查找").into());
        }
        let search = OwnedHandle {
            raw,
            close: api.FPDFText_FindClose,
        };
        // Nearby hits share most of their preview. Keep just the recent glyphs
        // on this page, indexed by PDFium character index (including surrogates).
        const CACHE_SIZE: usize = 128;
        let mut glyphs = [(-1, 0u32); CACHE_SIZE];
        let mut visible_unicode = |i: i32| {
            let slot = &mut glyphs[i as usize % CACHE_SIZE];
            if slot.0 != i {
                let value = unsafe { (api.FPDFText_GetUnicode)(text.raw, i) };
                let visible = value != 0
                    && (char::from_u32(value).is_some_and(char::is_whitespace)
                        || bounds.glyph_box(api, text.raw, i).is_some());
                *slot = (i, if visible { value } else { 0 });
            }
            slot.1
        };
        let mut preview_units = Vec::new();
        while !canceled() && unsafe { (api.FPDFText_FindNext)(search.raw) } != 0 {
            let start = unsafe { (api.FPDFText_GetSchResultIndex)(search.raw) };
            let len = unsafe { (api.FPDFText_GetSchCount)(search.raw) };
            if start < 0 || len <= 0 {
                return Err(tr("PDF 返回了无效的文字范围").into());
            }
            let count = unsafe { (api.FPDFText_CountRects)(text.raw, start, len) };
            if count < 0 {
                return Err(tr("无法定位 PDF 查找结果").into());
            }
            let mut rects = Vec::new();
            for rect_index in 0..count {
                if let Some(rect) = visible_rect(api, page.raw, text.raw, rect_index)? {
                    if matches.hits.len() == limit {
                        matches.truncated = true;
                        return Ok(matches);
                    }
                    rects.push(rect);
                }
            }
            if !rects.is_empty() {
                let (excerpt, highlight) =
                    excerpt(&mut visible_unicode, chars, start, len, &mut preview_units);
                matches.hits.push(SearchHit {
                    rects,
                    excerpt,
                    highlight,
                });
            }
        }
        Ok(matches)
    }
}

fn excerpt(
    visible_unicode: &mut impl FnMut(i32) -> u32,
    chars: i32,
    start: i32,
    len: i32,
    units: &mut Vec<u16>,
) -> (String, Range<usize>) {
    const LEADING: i32 = 13;
    const TRAILING: i32 = 30;
    const MATCH_PREVIEW: i32 = 42;
    let first = (start - LEADING).max(0);
    let match_end = start.saturating_add(len).min(chars);
    let preview_end = start.saturating_add(MATCH_PREVIEW).min(match_end);
    let end = match_end.saturating_add(TRAILING).min(chars);
    let mut line_ended = false;
    let mut matched_units = 0..0;
    units.clear();
    if first > 0 {
        units.push('…' as u16);
    }
    // Preserve PDFium character indices, including generated line breaks. Skip
    // glyphs outside the crop box even when they neighbor a visible match.
    for i in (first..preview_end).chain(match_end..end) {
        if i == start {
            matched_units = units.len()..units.len();
        }
        if i == match_end && preview_end < match_end {
            units.push('…' as u16);
        }
        let value = visible_unicode(i);
        // A short preceding heading can otherwise push the actual match off the result row.
        if matches!(value, 10 | 13 | 0x2028 | 0x2029) {
            if i < start {
                units.clear();
                continue;
            }
            if i >= match_end {
                line_ended = true;
                break;
            }
        }
        if value == 0 {
            continue;
        }
        if let Ok(unit) = u16::try_from(value) {
            units.push(unit);
        } else if let Some(ch) = char::from_u32(value) {
            units.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
        }
        if i >= start && i < preview_end {
            matched_units.end = units.len();
        }
    }
    if (!line_ended && end < chars) || (preview_end < match_end && match_end == end) {
        units.push('…' as u16);
    }
    let mut snippet = String::with_capacity(units.len());
    let mut pending_space = false;
    let mut highlight = 0..0;
    // Use PDFium's occurrence, even for repeated words, case folding and
    // generated line breaks. Only expose UTF-8 boundaries to the UI.
    for (span, matched) in [
        (&units[..matched_units.start], false),
        (&units[matched_units.clone()], true),
        (&units[matched_units.end..], false),
    ] {
        for ch in char::decode_utf16(span.iter().copied()).flatten() {
            if ch.is_whitespace() {
                pending_space = !snippet.is_empty();
                continue;
            }
            if pending_space {
                snippet.push(' ');
                pending_space = false;
            }
            if matched && highlight.is_empty() {
                highlight.start = snippet.len();
            }
            snippet.push(ch);
            if matched {
                highlight.end = snippet.len();
            }
        }
    }
    (snippet, highlight)
}

pub(super) fn visible_rect(
    api: &Api,
    page: Raw,
    text: Raw,
    index: i32,
) -> Result<Option<SearchRect>, String> {
    match text_bounds(api, text, index)? {
        Some(bounds) => project_rect(api, page, bounds),
        None => Ok(None),
    }
}

pub(super) fn text_bounds(api: &Api, text: Raw, index: i32) -> Result<Option<PageBounds>, String> {
    let (mut left, mut top, mut right, mut bottom) = (0., 0., 0., 0.);
    let ok = unsafe {
        (api.FPDFText_GetRect)(text, index, &mut left, &mut top, &mut right, &mut bottom)
    };
    if ok == 0 {
        return Err(tr("无法读取文字区域的位置").into());
    }
    if ![left, top, right, bottom].iter().all(|v| v.is_finite()) {
        return Ok(None);
    }
    Ok((right != left && top != bottom).then_some(PageBounds {
        left: left.min(right) as f32,
        top: top.max(bottom) as f32,
        right: right.max(left) as f32,
        bottom: bottom.min(top) as f32,
    }))
}

pub(super) fn project_rect(
    api: &Api,
    page: Raw,
    bounds: PageBounds,
) -> Result<Option<SearchRect>, String> {
    // PageToDevice applies the same crop and page rotation as RenderPageBitmap.
    // For the four PDF page rotations, opposite corners suffice to recover both extrema.
    const GRID: i32 = 1 << 16;
    let project = |x, y| -> Result<(f32, f32), String> {
        let (mut dx, mut dy) = (0, 0);
        if unsafe { (api.FPDF_PageToDevice)(page, 0, 0, GRID, GRID, 0, x, y, &mut dx, &mut dy) }
            == 0
        {
            return Err(tr("无法换算文字区域的页面坐标").into());
        }
        Ok((
            dx.clamp(0, GRID) as f32 / GRID as f32,
            dy.clamp(0, GRID) as f32 / GRID as f32,
        ))
    };
    let (x0, y0) = project(bounds.left.into(), bounds.top.into())?;
    let (x1, y1) = project(bounds.right.into(), bounds.bottom.into())?;
    Ok((x0 != x1 && y0 != y1).then_some(SearchRect {
        left: x0.min(x1),
        top: y0.min(y1),
        right: x0.max(x1),
        bottom: y0.max(y1),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(text: &str, needle: &str) -> (String, Range<usize>) {
        let start = text.rfind(needle).unwrap();
        let index = text[..start].encode_utf16().count() as i32;
        let len = needle.encode_utf16().count() as i32;
        let units: Vec<_> = text.encode_utf16().collect();
        excerpt(
            &mut |i| units[i as usize].into(),
            units.len() as i32,
            index,
            len,
            &mut Vec::new(),
        )
    }

    #[test]
    fn highlights_the_exact_occurrence_after_normalizing_pdf_text() {
        let (text, range) = preview(
            "Title\r\n河🌊  River  River\r\n  流域 and more\r\nNext",
            "River\r\n  流域",
        );
        assert_eq!(text, "河🌊 River River 流域 and more");
        assert_eq!(&text[..range.start], "河🌊 River ");
        assert_eq!(&text[range], "River 流域");
    }

    #[test]
    fn omits_truncated_surrogates_and_ellipses_from_the_match() {
        let needle = format!("{}🌊🌊", "河".repeat(41));
        let text = format!("{}🌊abcdefghijkl{needle} tail", "x".repeat(20));
        let (text, range) = preview(&text, &needle);
        assert!(text.starts_with("…abcdefghijkl"));
        assert!(text.ends_with("… tail"));
        assert_eq!(&text[range], "河".repeat(41));
    }

    #[test]
    fn hidden_glyphs_cannot_shift_highlighting_into_context() {
        let (text, range) = preview("abc\0\0def", "\0\0");
        assert_eq!(text, "abcdef");
        assert!(range.is_empty());
        let (text, range) = preview("abc\0\0河\0川def", "\0河\0川");
        assert_eq!(&text[range], "河川");
    }
}
