use super::search::{PageBounds, SearchRect, project_rect, text_bounds};
use super::{Api, OwnedHandle, PdfDocument, dictionary_spelling, english_word_range};
use crate::i18n::tr;
use std::{ops::Range, rc::Rc};

mod bands;
use bands::Run;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextPoint {
    pub page: usize,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SelectionQuery {
    Range { anchor: TextPoint, focus: TextPoint },
    Word(TextPoint),
}

#[derive(Debug, Default)]
pub(crate) struct TextSelection {
    pub text: String,
    pub pages: Vec<(usize, Vec<SelectedRun>)>,
    pub dictionary_word: Option<String>,
    pub can_copy: bool,
    pub can_annotate: bool,
}

impl TextSelection {
    pub(crate) fn lookup_term(&self) -> Option<String> {
        let text = dictionary_spelling(self.text.trim());
        crate::dictionary::lookup_term(&text).or_else(|| {
            (text.chars().take(129).count() <= 128 && text.chars().any(char::is_alphanumeric))
                .then_some(text)
        })
    }

    pub(crate) fn contains(&self, p: TextPoint) -> bool {
        self.pages
            .binary_search_by_key(&p.page, |(page, _)| *page)
            .is_ok_and(|i| {
                self.pages[i].1.iter().any(|run| {
                    let rect = run.band;
                    (rect.left..=rect.right).contains(&(p.x as f32))
                        && (rect.top..=rect.bottom).contains(&(p.y as f32))
                })
            })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SelectedRun {
    pub ink: SearchRect,
    pub band: SearchRect,
}

// The text handle must be closed before its corresponding page.
pub(super) struct SelectionPage {
    text: OwnedHandle,
    page: OwnedHandle,
    index: usize,
    count: i32,
    crop: PageBounds,
}

const MAX_PAGES: usize = 128;
const MAX_CHARS: usize = 500_000;

impl PdfDocument {
    fn selection_page(&self, index: usize) -> Result<Rc<SelectionPage>, String> {
        let mut cached = self.selection_pages.borrow_mut();
        if let Some(pos) = cached.iter().position(|p| p.index == index) {
            let entry = cached.remove(pos).unwrap();
            cached.push_front(entry.clone());
            return Ok(entry);
        }
        let page = self.page(index)?;
        let text = self.text_page(&page)?;
        let api = &self.runtime.api;
        let count = unsafe { (api.FPDFText_CountChars)(text.raw) };
        let mut crop = PageBounds::default();
        if count < 0 || unsafe { (api.FPDF_GetPageBoundingBox)(page.raw, &mut crop) } == 0 {
            return Err(tr("无法读取页面文字或裁剪范围").into());
        }
        let entry = Rc::new(SelectionPage {
            text,
            page,
            index,
            count,
            crop,
        });
        cached.truncate(7);
        cached.push_front(entry.clone());
        Ok(entry)
    }

    pub(crate) fn select_text(
        &self,
        query: SelectionQuery,
        canceled: impl Fn() -> bool,
    ) -> Result<TextSelection, String> {
        let api = &self.runtime.api;
        // PDF permission bit 5 (1-based) permits copying document contents.
        let permissions = unsafe { (api.FPDF_GetDocPermissions)(self.handle.raw) };
        let mut selection = TextSelection {
            can_copy: permissions & 0x10 != 0,
            can_annotate: permissions & 0x20 != 0,
            ..Default::default()
        };
        let (anchor, focus) = match query {
            SelectionQuery::Word(p) => (p, p),
            SelectionQuery::Range { anchor, focus } => (anchor, focus),
        };
        let first = anchor.page.min(focus.page);
        let last = anchor.page.max(focus.page);
        if last >= self.count {
            return Err(tr("选择的页码超出范围").into());
        }
        if last - first >= MAX_PAGES {
            return Err(crate::tr_format!(
                "一次最多选择 {MAX_PAGES} 页，请缩小选区后复制",
                "Select up to {MAX_PAGES} pages at a time to copy text"
            ));
        }
        let anchor_page = self.selection_page(anchor.page)?;
        let Some(start) = anchor_page.hit(api, anchor, 3.)? else {
            return Ok(selection);
        };
        let mut english_word = false;
        let (start, end) = match query {
            SelectionQuery::Word(_) => {
                let at = |i| char::from_u32(anchor_page.unicode(api, i)).unwrap_or('\0');
                if let Some(range) = english_word_range(start, anchor_page.count, at) {
                    english_word = true;
                    (range.start, range.end - 1)
                } else if at(start).is_whitespace() || anchor_page.unicode(api, start) == 0 {
                    return Ok(selection);
                } else {
                    (start, start)
                }
            }
            SelectionQuery::Range { .. } => {
                let focus_page = self.selection_page(focus.page)?;
                let hit = match focus_page.hit(api, focus, 3.)? {
                    Some(hit) => Some(hit),
                    None => focus_page.nearest(api, focus, &canceled)?,
                };
                let end = hit.unwrap_or(0);
                if (anchor.page, start) <= (focus.page, end) {
                    (start, end)
                } else {
                    (end, start)
                }
            }
        };
        let mut selected_chars = 0;
        for index in first..=last {
            if canceled() {
                return Err(tr("已取消文字选择").into());
            }
            let page = self.selection_page(index)?;
            let mut low = if index == first { start } else { 0 };
            let mut high = if index == last {
                (end + 1).min(page.count)
            } else {
                page.count
            };
            if low >= high {
                continue;
            }
            // Some ToUnicode maps represent a single glyph with two indices.
            // Keep both surrogate units even when the hit lands on only one.
            if low > 0
                && matches!(page.unicode(api, low), 0xdc00..=0xdfff)
                && matches!(page.unicode(api, low - 1), 0xd800..=0xdbff)
            {
                low -= 1;
            }
            if high < page.count
                && matches!(page.unicode(api, high - 1), 0xd800..=0xdbff)
                && matches!(page.unicode(api, high), 0xdc00..=0xdfff)
            {
                high += 1;
            }
            selected_chars += (high - low) as usize;
            if selected_chars > MAX_CHARS {
                return Err(tr("一次最多选择 50 万个字符，请缩小选区后复制").into());
            }
            let rect_count = unsafe { (api.FPDFText_CountRects)(page.text.raw, low, high - low) };
            if rect_count < 0 {
                return Err(tr("无法定位选中文字").into());
            }
            let mut runs = Vec::new();
            for ri in 0..rect_count {
                if ri % 1024 == 0 && canceled() {
                    return Err(tr("已取消文字选择").into());
                }
                if let Some(bounds) = text_bounds(api, page.text.raw, ri)?
                    && let Some(ink) = project_rect(api, page.page.raw, bounds)?
                {
                    runs.push(Run::new(bounds, ink));
                }
            }
            if !runs.is_empty() {
                let text = page.extract(api, low..high, &mut runs, &canceled)?;
                let text = text.trim_matches(['\r', '\n']);
                if !text.is_empty() {
                    if !selection.text.is_empty() {
                        selection.text.push_str("\r\n");
                    }
                    selection.text.push_str(text);
                    let unified = bands::unify_line_bands(&runs, &canceled)?;
                    let mut rects = Vec::with_capacity(runs.len());
                    for (i, (run, bounds)) in runs.iter().zip(unified).enumerate() {
                        if i % 1024 == 0 && canceled() {
                            return Err(tr("已取消文字选择").into());
                        }
                        let band = project_rect(api, page.page.raw, bounds)?.unwrap_or(run.ink);
                        rects.push(SelectedRun { ink: run.ink, band });
                    }
                    selection.pages.push((index, rects));
                }
            }
        }
        if english_word && !selection.text.is_empty() {
            selection.dictionary_word = Some(dictionary_spelling(&selection.text));
        }
        Ok(selection)
    }
}

impl SelectionPage {
    fn unicode(&self, api: &Api, index: i32) -> u32 {
        unsafe { (api.FPDFText_GetUnicode)(self.text.raw, index) }
    }

    fn hit(&self, api: &Api, point: TextPoint, tolerance: f64) -> Result<Option<i32>, String> {
        let (x, y) = super::page_point(api, self.page.raw, point.x, point.y)?;
        let hit =
            unsafe { (api.FPDFText_GetCharIndexAtPos)(self.text.raw, x, y, tolerance, tolerance) };
        Ok(((0..self.count).contains(&hit)
            && self.crop.glyph_box(api, self.text.raw, hit).is_some())
        .then_some(hit))
    }

    // A drag ending in the margin should snap to text on the nearest line.
    // Only use this fallback on the moving end; starting on empty paper selects nothing.
    fn nearest(
        &self,
        api: &Api,
        point: TextPoint,
        canceled: &impl Fn() -> bool,
    ) -> Result<Option<i32>, String> {
        let (x, y) = super::page_point(api, self.page.raw, point.x, point.y)?;
        let mut closest = None;
        let mut best = f64::INFINITY;
        for i in 0..self.count {
            if i % 1024 == 0 && canceled() {
                return Err(tr("已取消文字选择").into());
            }
            let Some([l, r, b, t]) = self.crop.glyph_box(api, self.text.raw, i) else {
                continue;
            };
            if l >= r || b >= t {
                continue;
            }
            let dx = x - x.clamp(l, r);
            let dy = y - y.clamp(b, t);
            let distance = dx * dx + dy * dy;
            if distance < best {
                closest = Some(i);
                best = distance;
            }
        }
        Ok(closest)
    }

    fn extract(
        &self,
        api: &Api,
        range: Range<i32>,
        runs: &mut [Run],
        canceled: &impl Fn() -> bool,
    ) -> Result<String, String> {
        let mut units = Vec::with_capacity(range.len());
        let mut next_run = 0usize;
        for i in range {
            if i % 1024 == 0 && canceled() {
                return Err(tr("已取消文字选择").into());
            }
            let value = self.unicode(api, i);
            if value == 0 {
                continue;
            }
            if !char::from_u32(value).is_some_and(char::is_whitespace) {
                let Some(glyph) = self.crop.glyph_box(api, self.text.raw, i) else {
                    continue;
                };
                // PDFium returns runs in text order. Advance past any unmatched runs so
                // a single non-overlapping run cannot stall font sampling for the page.
                if let Some(offset) = runs[next_run..]
                    .iter()
                    .position(|run| run.contains_glyph(glyph))
                {
                    let idx = next_run + offset;
                    runs[idx].sample_font(api, self.text.raw, i);
                    next_run = idx + 1;
                }
            }
            // Depending on the font map, a supplementary character can arrive as
            // two adjacent UTF-16 units or one Unicode scalar.
            if let Ok(unit) = u16::try_from(value) {
                units.push(unit);
            } else if let Some(ch) = char::from_u32(value) {
                units.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
            }
        }
        Ok(String::from_utf16_lossy(&units))
    }
}

#[cfg(test)]
pub(super) fn check_fixture_selection(doc: &PdfDocument) {
    let api = &doc.runtime.api;
    let point_at = |page_index: usize, needle: &str, offset: usize| {
        let page = doc.selection_page(page_index).unwrap();
        let chars: Vec<u32> = (0..page.count).map(|i| page.unicode(api, i)).collect();
        let scalar: Vec<_> = needle.chars().map(u32::from).collect();
        let units: Vec<_> = needle.encode_utf16().map(u32::from).collect();
        let start = [scalar, units]
            .into_iter()
            .find_map(|seq| chars.windows(seq.len()).position(|s| s == seq))
            .unwrap();
        let [l, r, b, t] = page
            .crop
            .glyph_box(api, page.text.raw, (start + offset) as i32)
            .unwrap();
        let (mut x, mut y) = (0, 0);
        assert_ne!(
            unsafe {
                (api.FPDF_PageToDevice)(
                    page.page.raw,
                    0,
                    0,
                    65536,
                    65536,
                    0,
                    (l + r) / 2.,
                    (t + b) / 2.,
                    &mut x,
                    &mut y,
                )
            },
            0
        );
        TextPoint {
            page: page_index,
            x: f64::from(x) / 65536.,
            y: f64::from(y) / 65536.,
        }
    };
    let select = |a, b| {
        doc.select_text(
            SelectionQuery::Range {
                anchor: a,
                focus: b,
            },
            || false,
        )
        .unwrap()
    };
    let assert_same_selection = |a: &TextSelection, b: &TextSelection| {
        assert_eq!(a.text, b.text);
        assert_eq!(a.pages.len(), b.pages.len());
        for ((page, runs), (other_page, other_runs)) in a.pages.iter().zip(&b.pages) {
            assert_eq!(page, other_page);
            assert!(
                runs.iter()
                    .map(|r| (r.ink, r.band))
                    .eq(other_runs.iter().map(|r| (r.ink, r.band)))
            );
        }
    };
    let contains = |rect: SearchRect, p: TextPoint| {
        (rect.left..=rect.right).contains(&(p.x as f32))
            && (rect.top..=rect.bottom).contains(&(p.y as f32))
    };
    let a = point_at(0, "River sediment", 0);
    let b = point_at(0, "basin River", 4);
    let multiline = select(a, b);
    assert_eq!(
        multiline.text.split_whitespace().collect::<Vec<_>>(),
        ["River", "sediment", "basin"]
    );
    assert_eq!(multiline.pages.len(), 1);
    assert!(multiline.pages[0].1.len() >= 2);
    assert!(
        multiline
            .lookup_term()
            .unwrap()
            .eq_ignore_ascii_case("river sediment basin")
    );
    assert!(multiline.contains(a) && multiline.contains(b));
    assert!(!multiline.contains(TextPoint { page: 1, ..a }));
    assert_same_selection(&multiline, &select(b, a));
    let runs = &multiline.pages[0].1;
    let upper = runs.iter().find(|run| contains(run.ink, a)).unwrap();
    let lower = runs.iter().find(|run| contains(run.ink, b)).unwrap();
    assert!(upper.band.bottom < lower.band.top);

    let chinese = select(point_at(0, "泥沙", 0), point_at(0, "泥沙", 1));
    assert_eq!(chinese.text, "泥沙");
    assert_eq!(chinese.lookup_term().as_deref(), Some("泥沙"));
    assert!(chinese.can_copy);
    assert!(chinese.can_annotate);
    for run in &chinese.pages[0].1 {
        assert!(run.band.top < run.ink.top && run.band.bottom > run.ink.bottom);
        assert!(run.band.left <= run.ink.left && run.band.right >= run.ink.right);
    }
    let symbol = point_at(0, "🚀", 0);
    assert_eq!(
        doc.select_text(SelectionQuery::Word(symbol), || false)
            .unwrap()
            .text,
        "🚀"
    );
    let rotated = point_at(1, "sediment", 3);
    let word = doc
        .select_text(SelectionQuery::Word(rotated), || false)
        .unwrap();
    assert_eq!(word.text, "sediment");
    assert_eq!(word.dictionary_word.as_deref(), Some("sediment"));
    assert!(word.pages[0].1.iter().any(|r| contains(r.band, rotated)));
    let upright = doc
        .select_text(SelectionQuery::Word(point_at(0, "sediment", 3)), || false)
        .unwrap();
    assert_eq!(upright.pages[0].1.len(), word.pages[0].1.len());
    for (upright, rotated) in upright.pages[0].1.iter().zip(&word.pages[0].1) {
        assert!(upright.band.top < upright.ink.top && upright.band.bottom > upright.ink.bottom);
        for (a, b) in [(upright.ink, rotated.ink), (upright.band, rotated.band)] {
            // The two pages share a CropBox and text stream. One clockwise
            // quarter turn maps (x, y) to (1 - y, x) in display coordinates.
            let expected = [1. - a.bottom, a.left, 1. - a.top, a.right];
            let observed = [b.left, b.top, b.right, b.bottom];
            for (x, y) in expected.into_iter().zip(observed) {
                assert!((x - y).abs() <= 2. / 65536., "{a:?} rotated to {b:?}");
            }
        }
    }
    let forward = select(a, rotated);
    assert_eq!(
        forward.pages.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        [0, 1]
    );
    assert!(!forward.text.contains("outside"));
    assert_same_selection(&forward, &select(rotated, a));
    assert!(
        doc.select_text(
            SelectionQuery::Range {
                anchor: a,
                focus: b
            },
            || true
        )
        .is_err()
    );
}
