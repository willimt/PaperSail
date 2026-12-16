//! Non-destructive, per-page white margin removal. Measure existing previews
//! off the UI thread. The detector never asks PDFium to rasterize a second copy.
use super::*;
use crate::pdf::SearchRect;
use viewport::Margins;

const MIN_EDGE: usize = 128;

/// A sparse cache avoids scanning an entire document when the switch is on.
/// A measured blank page has an entry with all margins set to zero.
#[derive(Default)]
pub(super) struct AutoCrop {
    pub(super) enabled: bool,
    active: bool,
    document: u64,
    measured: HashMap<usize, Measurement>,
    last_hit_page: Option<usize>,
    pending: Option<Task<()>>,
    ready: Option<(usize, Margins)>,
    restore_zoom: Option<Zoom>,
}

struct Measurement {
    source: Margins,
    display: Margins,
    annotated: Option<(u64, Margins)>,
}

impl Measurement {
    fn new(source: Margins) -> Self {
        Self {
            source,
            display: Margins::default(),
            annotated: None,
        }
    }

    fn update(
        &mut self,
        revision: u64,
        annotations: impl FnOnce(&mut Margins),
        search_hit: &[SearchRect],
    ) -> bool {
        let mut display = match self.annotated {
            Some((saved, margins)) if saved == revision => margins,
            _ => {
                let mut margins = self.source;
                annotations(&mut margins);
                self.annotated = Some((revision, margins));
                margins
            }
        };
        // An OCR match can lie outside the visible ink. Keep the extra area
        // only while this hit is selected, without modifying the cached crop.
        for rect in search_hit {
            display.include_rect(*rect);
        }
        let changed = self.display != display;
        self.display = display;
        changed
    }
}

impl AutoCrop {
    pub(super) fn margins(&self, index: usize) -> Margins {
        if self.active
            && let Some(measured) = self.measured.get(&index)
        {
            measured.display
        } else {
            Margins::default()
        }
    }
}

impl Margins {
    // Also include areas which may be invisible in the underlying bitmap,
    // e.g. link hotspots, editable text boxes, recovered drafts and OCR text.
    fn include(&mut self, x: f32, y: f32) {
        const PAD: f32 = 0.012;
        self.left = self.left.min((x - PAD).max(0.));
        self.top = self.top.min((y - PAD).max(0.));
        self.right = self.right.min((1. - x - PAD).max(0.));
        self.bottom = self.bottom.min((1. - y - PAD).max(0.));
    }

    fn include_rect(&mut self, rect: SearchRect) {
        self.include(rect.left, rect.top);
        self.include(rect.right, rect.bottom);
    }

    fn include_graphic(&mut self, graphic: &crate::pdf::graphics::Graphic) {
        for &[x, y] in graphic.paths.iter().flatten() {
            self.include(x, y);
        }
    }

    fn include_embedded(&mut self, raster: &Raster) {
        for region in raster.links.iter().flat_map(|link| &link.regions) {
            self.include(region.left, region.top);
            self.include(region.right, region.bottom);
        }
        for note in &raster.notes {
            self.include_rect(note.rect);
        }
        for mark in &raster.marks {
            for rect in &mark.rects {
                self.include_rect(*rect);
            }
        }
        for graphic in &raster.text_boxes {
            self.include_graphic(graphic);
        }
    }
}

impl Reader {
    pub(super) fn toggle_auto_crop(&mut self, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening || self.snapshot.is_some() {
            return;
        }
        self.cancel_page_interaction();
        self.wheel_anchor = None;
        self.auto_crop.enabled = !self.auto_crop.enabled;
        if self.auto_crop.enabled && !self.zoom.is_fit_width() {
            self.auto_crop.restore_zoom = Some(self.zoom);
            self.set_zoom(self.zoom.toggle_fit_width(), false, cx);
        } else if !self.auto_crop.enabled
            && let Some(previous) = self.auto_crop.restore_zoom.take()
            && self.zoom == previous.toggle_fit_width()
            && !self.fit_page
        {
            self.set_zoom(previous, false, cx);
        }
        cx.notify();
    }

    pub(super) fn prepare_crop(&mut self, cx: &mut Context<Self>) {
        if self.auto_crop.document != self.document_id {
            self.layout_dirty |= self.auto_crop.active;
            self.auto_crop = AutoCrop {
                enabled: self.auto_crop.enabled,
                document: self.document_id,
                ..Default::default()
            };
        }
        // Drawing, text-box editing and note placement need access to the
        // original margins. Restore the cropped view when the tool closes.
        let active = self.auto_crop.enabled
            && self.markup_hint().is_none()
            && !self.text_box_open()
            && !self.notes.has_active_draft()
            && !self.notes.placing;
        if self.auto_crop.active != active {
            self.auto_crop.active = active;
            self.layout_dirty = true;
        }
        if !active
            || self.snapshot.is_some()
            || self.selection.pressed()
            || self.scrollbar_drag.is_some()
            || self.wheel_anchor.is_some()
        {
            return;
        }
        if let Some((index, mut source)) = self.auto_crop.ready.take() {
            // If this page has already been evicted, discard its measurement.
            // Its embedded annotation metadata is no longer available.
            if let Some(raster) = self.cache.get(&index) {
                source.include_embedded(raster);
                self.auto_crop
                    .measured
                    .insert(index, Measurement::new(source));
            }
        }
        let revision = self.annotations.revision();
        // A measured page can outlive its preview. Search needs both the
        // previous and new page adjusted before computing the scroll position.
        let hit_page = self
            .search
            .hits
            .get(self.search.selected)
            .filter(|_| self.search.visible)
            .map(|(page, _)| *page);
        let previous = std::mem::replace(&mut self.auto_crop.last_hit_page, hit_page);
        let missing = [previous.filter(|p| Some(*p) != hit_page), hit_page]
            .into_iter()
            .flatten()
            .filter(|i| !self.cache.contains_key(i));
        for index in self.cache.keys().copied().chain(missing) {
            let Some(measured) = self.auto_crop.measured.get_mut(&index) else {
                continue;
            };
            let selected = self
                .search
                .hits
                .get(self.search.selected)
                .filter(|(page, _)| self.search.visible && *page == index)
                .map_or(&[][..], |(_, hit)| hit.rects.as_slice());
            self.layout_dirty |= measured.update(
                revision,
                |display| {
                    for (_, note) in self.annotations.notes_on_page(index) {
                        display.include_rect(note.rect(self.sizes[index]));
                    }
                    for graphic in self.annotations.graphics_on_page(index) {
                        display.include_graphic(graphic);
                    }
                    for (mark, offset, _) in self.annotations.highlights_on_page(index) {
                        for rect in &mark.pages[offset].1 {
                            display.include_rect(*rect);
                        }
                    }
                },
                selected,
            );
        }
        if self.auto_crop.pending.is_some() {
            return;
        }
        let Some((&index, raster)) = self
            .cache
            .iter()
            .filter(|(index, r)| {
                let size = r.image.size(0);
                !self.auto_crop.measured.contains_key(index)
                    && u32::from(size.width).min(u32::from(size.height)) >= MIN_EDGE as u32
            })
            .min_by_key(|(index, _)| (!self.visible.contains(index), index.abs_diff(self.page)))
        else {
            return;
        };

        let image = raster.image.clone();
        let document = self.document_id;
        self.auto_crop.pending = Some(cx.spawn(async move |this, cx| {
            let margins = cx
                .background_executor()
                .spawn(async move {
                    let dimensions = image.size(0);
                    let width = u32::from(dimensions.width) as usize;
                    let height = u32::from(dimensions.height) as usize;
                    detect(image.as_bytes(0).unwrap_or_default(), width, height)
                })
                .await;
            let _ = this.update(cx, |reader, cx| {
                if reader.document_id == document {
                    reader.auto_crop.ready = Some((index, margins));
                    reader.auto_crop.pending = None;
                    cx.notify();
                }
            });
        }));
    }
}

/// Estimate the paper tone and keep every 4×4 cell with several non-paper
/// pixels. A single scanner speck should not defeat an otherwise clear edge.
/// We prefer leaving whitespace over cropping a narrow rule or a page number.
fn detect(bgra: &[u8], width: usize, height: usize) -> Margins {
    if width.min(height) < MIN_EDGE
        || width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(bgra.len())
    {
        return Margins::default();
    }
    let tone = |p: &[u8]| p[0].min(p[1]).min(p[2]);
    let mut samples = [0u8; 256];
    for (i, sample) in samples.iter_mut().enumerate() {
        let x = (i % 16 * 2 + 1) * width / 32;
        let y = (i / 16 * 2 + 1) * height / 32;
        *sample = tone(&bgra[4 * (y * width + x)..]);
    }
    let white = *samples.select_nth_unstable(230).1;
    if white < 218 {
        return Margins::default();
    }
    let threshold = white - if white >= 250 { 12 } else { 20 };
    const CELL: usize = 4;
    let mut counts = vec![0u8; width.div_ceil(CELL)];
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    let mut ink = 0;
    for (row, pixels) in bgra.chunks(width * CELL * 4).enumerate() {
        counts.fill(0);
        for line in pixels.chunks(width * 4) {
            for (x, pixel) in line.as_chunks::<4>().0.iter().enumerate() {
                if tone(pixel) < threshold {
                    counts[x / CELL] += 1;
                }
            }
        }
        for (col, &count) in counts.iter().enumerate() {
            if count >= 3 {
                ink += 1;
                left = left.min(col * CELL);
                right = right.max((col + 1) * CELL);
                top = top.min(row * CELL);
                bottom = bottom.max((row + 1) * CELL);
            }
        }
    }
    if ink < 8 || (right - left < width / 5 && bottom - top < height / 5) {
        return Margins::default();
    }
    // Bound magnification on sparse chapter openers and leave a small safety
    // band for antialiased strokes, descenders and rounded device coordinates.
    let padding = (width.min(height) / 55).max(CELL);
    let edge = |space: usize, extent: usize| {
        let trim = space.saturating_sub(padding) as f32 / extent as f32;
        if trim < 0.01 { 0. } else { trim.min(0.2) }
    };
    Margins {
        left: edge(left, width),
        top: edge(top, height),
        right: edge(width.saturating_sub(right), width),
        bottom: edge(height.saturating_sub(bottom), height),
    }
}

#[cfg(test)]
mod tests {
    use super::{AutoCrop, Margins, Measurement, SearchRect, detect};

    fn page(w: usize, h: usize, mut shade: impl FnMut(usize, usize) -> [u8; 3]) -> Margins {
        let mut pixels = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                pixels.extend(shade(x, y));
                pixels.push(255);
            }
        }
        detect(&pixels, w, h)
    }

    #[test]
    fn disabled_low_resolution_damaged_and_blank_pages_are_never_cropped() {
        assert_eq!(detect(&[], usize::MAX, 256), Margins::default());
        assert_eq!(detect(&[0; 4096], 256, 256), Margins::default());
        assert_eq!(page(127, 300, |_, _| [255; 3]), Margins::default());
        for paper in [0, 200, 255] {
            assert_eq!(page(301, 509, |_, _| [paper; 3]), Margins::default());
        }
        assert_eq!(
            page(253, 173, |x, y| if x < 16 && y < 16 {
                [0; 3]
            } else {
                [255; 3]
            }),
            Margins::default(),
        );
        let mut cache = AutoCrop::default();
        let display = Margins {
            left: 0.15,
            ..Default::default()
        };
        let mut measurement = Measurement::new(display);
        assert!(measurement.update(1, |_| {}, &[]));
        cache.measured.insert(0, measurement);
        assert_eq!(cache.margins(0), Margins::default());
        cache.active = true;
        assert_eq!(cache.margins(0), display);
        assert_eq!(cache.margins(1), Margins::default());
    }

    #[test]
    fn ocr_search_expansion_is_temporary_and_annotation_changes_are_reversible() {
        let source = Margins {
            left: 0.15,
            top: 0.18,
            ..Default::default()
        };
        let mut measurement = Measurement::new(source);
        let hit = SearchRect {
            left: 0.,
            top: 0.32,
            right: 0.2,
            bottom: 0.34,
        };
        assert!(!measurement.update(7, |m| m.include(0.5, 0.), &[hit]));
        assert_eq!(measurement.display, Margins::default());
        assert!(measurement.update(7, |_| panic!("unchanged annotations"), &[]));
        assert_eq!(measurement.display.left, source.left);
        assert_eq!(measurement.display.top, 0.);
        assert!(!measurement.update(7, |_| panic!("unchanged annotations"), &[]));
        assert!(measurement.update(8, |_| {}, &[]));
        assert_eq!(measurement.display, source);
    }

    #[test]
    fn asymmetric_scan_with_light_noise_and_single_dust_spots_retains_padding() {
        let scan = |x: usize, y: usize| {
            if (80..512).contains(&x) && (48..336).contains(&y) && y % 8 < 3 {
                [60; 3]
            } else if (x, y) == (10, 6) || (x, y) == (592, 394) {
                [0; 3]
            } else {
                [236 + ((x * 31 + y) % 9) as u8; 3]
            }
        };
        let normal = page(600, 400, scan);
        assert!((0.115..0.13).contains(&normal.left));
        assert!((0.09..0.11).contains(&normal.top));
        assert!((0.13..0.145).contains(&normal.right));
        assert!((0.14..0.16).contains(&normal.bottom));
        let rotated = page(400, 600, |x, y| scan(y, 399 - x));
        assert_eq!(rotated.left, normal.bottom);
        assert_eq!(rotated.right, normal.top);
        assert_eq!(rotated.top, normal.left);
        assert_eq!(rotated.bottom, normal.right);
    }

    #[test]
    fn colored_rules_faint_text_and_peripheral_marks_extend_the_content_box() {
        let margins = page(601, 403, |x, y| {
            if (120..480).contains(&x) && (100..275).contains(&y) {
                [0; 3]
            } else if x == 8 && (64..240).contains(&y) {
                [0, 250, 255]
            } else if (280..300).contains(&x) && (370..380).contains(&y) {
                [235; 3]
            } else {
                [255; 3]
            }
        });
        assert_eq!(margins.left, 0.);
        assert!(margins.right > 0.18);
        assert!((0.14..0.15).contains(&margins.top));
        assert!((0.03..0.05).contains(&margins.bottom));
        let mut updated = margins;
        updated.include_rect(SearchRect {
            left: 0.7,
            top: 0.,
            right: 0.96,
            bottom: 0.05,
        });
        assert_eq!(updated.left, 0.);
        assert_eq!(updated.top, 0.);
        assert!(updated.right > 0. && updated.right < 0.04);
        assert_eq!(updated.bottom, margins.bottom);
    }

    #[test]
    fn no_single_edge_loses_more_than_one_fifth_of_the_source_page() {
        let margins = page(600, 600, |x, y| {
            if (184..384).contains(&x) && (192..408).contains(&y) {
                [0; 3]
            } else {
                [255; 3]
            }
        });
        assert_eq!(
            [margins.left, margins.right, margins.top, margins.bottom],
            [0.2; 4]
        );
    }
}
