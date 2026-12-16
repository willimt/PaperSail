use super::*;
use crate::i18n::tr;
use crate::pdf::RasterRegion;

const TILE: u32 = 1024;
// A cropped 4K viewport can intersect 5 x 4 full tiles (80 MiB) even on
// one page. Keep only the visible working set, up to 32 full tiles per pane.
const MAX_VISIBLE_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) struct Tile {
    page: usize,
    area: RasterRegion,
    sample_step: u32,
}

impl Tile {
    fn render_region(self) -> RasterRegion {
        let area = self.area;
        let step = self.sample_step;
        if step == 1 {
            return area;
        }
        // Grid origins are multiples of TILE, so every power-of-two step
        // through TILE is exact. Only the last tile may have a partial edge.
        RasterRegion {
            page_width: area.page_width.div_ceil(step),
            page_height: area.page_height.div_ceil(step),
            x: area.x / step,
            y: area.y / step,
            width: area.width.div_ceil(step),
            height: area.height.div_ceil(step),
        }
    }

    fn bytes(self) -> usize {
        let region = self.render_region();
        region.width as usize * region.height as usize * 4
    }
}

/// Map the intersection with the viewport into the page's physical pixel grid.
pub(super) fn visible_tiles(
    page: usize,
    device: (u32, u32),
    sheet: Size<f32>,
    origin: Point<f32>,
    viewport: Size<f32>,
    out: &mut Vec<Tile>,
) {
    let (w, h) = device;
    fn range(start: f32, end: f32, extent: f32, pixels: u32) -> Range<u32> {
        let start = start.clamp(0., extent);
        let end = end.clamp(0., extent);
        if end <= start {
            return 0..0;
        }
        let factor = f64::from(pixels) / f64::from(extent);
        let a = (f64::from(start) * factor).floor() as u32;
        let b = ((f64::from(end) * factor).ceil() as u32).min(pixels);
        a / TILE..b.div_ceil(TILE)
    }
    let xs = range(-origin.x, viewport.width - origin.x, sheet.width, w);
    let ys = range(-origin.y, viewport.height - origin.y, sheet.height, h);
    for row in ys {
        for col in xs.clone() {
            let (x, y) = (col * TILE, row * TILE);
            out.push(Tile {
                page,
                sample_step: 1,
                area: RasterRegion {
                    page_width: w,
                    page_height: h,
                    x,
                    y,
                    width: TILE.min(w - x),
                    height: TILE.min(h - y),
                },
            });
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Pane {
    Document,
    Reference,
}

// Choose a stable set *before* both eviction and scheduling. Evicting a
// visible tile to load another would trigger endless work at a fixed scroll
// offset. A document has a preview behind the tiles, so excess detail can
// be skipped in reading order. The reference pane has no preview and must
// instead reduce its sampling rate uniformly to preserve full coverage.
fn planned_tiles(pane: Pane, mut visible: Vec<Tile>) -> Vec<Tile> {
    if matches!(pane, Pane::Reference) {
        while visible.first().is_some_and(|t| t.sample_step < TILE)
            && visible
                .iter()
                .try_fold(MAX_VISIBLE_BYTES, |left, t| left.checked_sub(t.bytes()))
                .is_none()
        {
            for tile in &mut visible {
                tile.sample_step *= 2;
            }
        }
    }
    let mut left = MAX_VISIBLE_BYTES;
    visible.retain(|tile| {
        if let Some(remaining) = left.checked_sub(tile.bytes()) {
            left = remaining;
            true
        } else {
            false
        }
    });
    visible
}

type FallbackTiles = (usize, Vec<(Tile, Arc<RenderImage>)>);

#[derive(Default)]
pub(super) struct TileCache {
    images: HashMap<Tile, Arc<RenderImage>>,
    fallback: Option<FallbackTiles>,
    failed: HashSet<Tile>,
    pending: Option<(Tile, Task<()>)>,
}

impl TileCache {
    fn next_tile(&self, planned: &[Tile]) -> Option<Tile> {
        planned
            .iter()
            .copied()
            .find(|t| !self.images.contains_key(t) && !self.failed.contains(t))
    }

    pub(super) fn empty_label(&self) -> Option<&'static str> {
        (self.images.is_empty() && self.fallback.is_none()).then(|| {
            if self.failed.is_empty() {
                tr("正在载入")
            } else {
                tr("页面无法显示")
            }
        })
    }

    fn drop_fallback(&mut self, window: Option<&mut Window>, cx: &mut Context<Reader>) {
        if let Some((_, old)) = self.fallback.take() {
            if let Some(window) = window {
                for (_, img) in old {
                    cx.drop_image(img, Some(window));
                }
            } else if !old.is_empty() {
                cx.defer(move |cx| {
                    for (_, img) in old {
                        cx.drop_image(img, None);
                    }
                });
            }
        }
    }

    pub(super) fn invalidate_page(&mut self, page: usize, cx: &mut Context<Reader>) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(tile, _)| tile.page == page)
        {
            self.pending = None;
        }
        if self.fallback.as_ref().is_some_and(|(p, _)| *p == page) {
            self.drop_fallback(None, cx);
        }
        self.failed.retain(|tile| tile.page != page);
        self.images.retain(|tile, image| {
            if tile.page == page {
                cx.drop_image(image.clone(), None);
                false
            } else {
                true
            }
        });
    }

    pub fn clear(&mut self, window: Option<&mut Window>, cx: &mut Context<Reader>) {
        self.pending = None;
        self.failed.clear();
        if let Some(window) = window {
            self.drop_fallback(Some(window), cx);
            for (_, img) in self.images.drain() {
                cx.drop_image(img, Some(window));
            }
        } else {
            self.drop_fallback(None, cx);
            if !self.images.is_empty() {
                // A preferences notification can arrive inside the reader's window
                // update. GPUI excludes that window from App::drop_image(None)
                // until the update returns.
                let images = std::mem::take(&mut self.images);
                cx.defer(move |cx| {
                    for image in images.into_values() {
                        cx.drop_image(image, None);
                    }
                });
            }
        }
    }

    pub fn layer(&self, page: usize) -> Option<impl IntoElement + use<>> {
        let tiles: Vec<_> = self
            .images
            .iter()
            .filter(|(tile, _)| tile.page == page)
            .map(|(tile, image)| (tile.area, image.clone()))
            .collect();
        let fallback: Vec<_> = self
            .fallback
            .as_ref()
            .filter(|(p, _)| *p == page)
            .map(|(_, list)| {
                list.iter()
                    .map(|(tile, img)| (tile.area, img.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if tiles.is_empty() && fallback.is_empty() {
            return None;
        }
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let scale = window.scale_factor();
                    for (area, image) in fallback {
                        let pw = area.page_width.max(1) as f32;
                        let ph = area.page_height.max(1) as f32;
                        let target = Bounds::new(
                            point(
                                bounds.origin.x + bounds.size.width * (area.x as f32 / pw),
                                bounds.origin.y + bounds.size.height * (area.y as f32 / ph),
                            ),
                            size(
                                bounds.size.width * (area.width as f32 / pw),
                                bounds.size.height * (area.height as f32 / ph),
                            ),
                        );
                        let _ = window.paint_image(target, Default::default(), image, 0, false);
                    }
                    for (area, image) in tiles {
                        let target = raster_bounds(
                            bounds.origin,
                            point(area.x, area.y),
                            size(area.width, area.height),
                            scale,
                        );
                        let _ = window.paint_image(target, Default::default(), image, 0, false);
                    }
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }
}

impl Reader {
    pub(super) fn prepare_tiles(
        &mut self,
        layout_view: Viewport,
        fit_height: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offset = self.scroll.offset();
        let pan =
            (-f32::from(offset.x)).clamp(0., (self.layout.width - self.viewport_width).max(0.));
        let y =
            (-f32::from(offset.y)).clamp(0., (self.layout.height - self.viewport_height).max(0.));
        let mut visible = Vec::new();
        for i in self.visible.clone() {
            let size_pt = self.sizes[i];
            let page_view =
                self.layout.sheets[i]
                    .margins
                    .page_view(size_pt, layout_view, fit_height);
            // Composite detail only over a preview with the same embedded
            // annotations. During a mask change, drop all old tiles before
            // displaying the replacement preview and its vector overlays.
            if page_view.needs_tiles(size_pt)
                && self
                    .cache
                    .get(&i)
                    .is_some_and(|r| r.hidden_text_boxes == self.hidden_text_boxes(i))
            {
                let sheet = self.layout.sheets[i];
                let origin = point(sheet.screen_left(self.viewport_width, pan), sheet.top - y);
                // The clip window hides the margins of the enlarged sheet.
                // They must not evict tiles covering the actual page content.
                let x = (origin.x + sheet.inset_x()).max(0.);
                let top = (origin.y + sheet.inset_y()).max(0.);
                let right =
                    (origin.x + sheet.inset_x() + sheet.visible_width()).min(self.viewport_width);
                let bottom =
                    (origin.y + sheet.inset_y() + sheet.visible_height()).min(self.viewport_height);
                if x >= right || top >= bottom {
                    continue;
                }
                visible_tiles(
                    i,
                    page_view.device_size(size_pt),
                    size(sheet.width, sheet.height),
                    point(origin.x - x, origin.y - top),
                    size(right - x, bottom - top),
                    &mut visible,
                );
            }
        }
        self.request_visible_tiles(Pane::Document, visible, window, cx);
    }

    fn pane_tiles(&mut self, pane: Pane) -> Option<&mut TileCache> {
        match pane {
            Pane::Document => Some(&mut self.tiles),
            Pane::Reference => self.reference.as_mut().map(|r| &mut r.tiles),
        }
    }

    pub(super) fn request_visible_tiles(
        &mut self,
        pane: Pane,
        visible: Vec<Tile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(cache) = self.pane_tiles(pane) else {
            return;
        };
        let visible = planned_tiles(pane, visible);
        let keep_fallback_page = matches!(pane, Pane::Reference)
            .then(|| visible.first().map(|t| t.page))
            .flatten();
        if let Some((fb_page, _)) = &cache.fallback
            && Some(*fb_page) != keep_fallback_page
        {
            cache.drop_fallback(Some(window), cx);
        }
        let mut evicted_for_zoom = Vec::new();
        cache.images.retain(|tile, image| {
            if visible.contains(tile) {
                return true;
            }
            if keep_fallback_page == Some(tile.page)
                && visible.iter().any(|v| {
                    v.sample_step != tile.sample_step
                        || (v.area.page_width, v.area.page_height)
                            != (tile.area.page_width, tile.area.page_height)
                })
            {
                evicted_for_zoom.push((*tile, image.clone()));
            } else {
                cx.drop_image(image.clone(), Some(window));
            }
            false
        });
        if !evicted_for_zoom.is_empty()
            && let Some(page) = keep_fallback_page
        {
            cache.drop_fallback(Some(window), cx);
            cache.fallback = Some((page, evicted_for_zoom));
        }
        cache.failed.retain(|tile| visible.contains(tile));
        if let Some((tile, _)) = &cache.pending
            && visible.contains(tile)
        {
            return;
        }
        cache.pending = None;
        let Some(tile) = cache.next_tile(&visible) else {
            cache.drop_fallback(Some(window), cx);
            return;
        };
        let hidden = match pane {
            Pane::Document => self.hidden_text_boxes(tile.page),
            Pane::Reference => Vec::new(),
        };
        let document = self.document_id;
        let region = tile.render_region();
        let reply = self.worker.render_tile(
            document,
            tile.page,
            region,
            self.prefs.enhance_text,
            self.prefs.lcd_text,
            hidden.clone(),
        );
        let task = cx.spawn(async move |this, cx| {
            let result = reply
                .await
                .unwrap_or_else(|_| Err(tr("PDF 工作线程已停止。").into()))
                .and_then(|bytes| Raster::make_image(region.width, region.height, bytes));
            let _ = this.update(cx, |r, cx| {
                if document != r.document_id
                    || !r.pane_tiles(pane).is_some_and(|cache| {
                        cache
                            .pending
                            .as_ref()
                            .is_some_and(|(pending, _)| *pending == tile)
                    })
                {
                    return;
                }
                let stale = matches!(pane, Pane::Document)
                    && (r.hidden_text_boxes(tile.page) != hidden
                        || r.cache
                            .get(&tile.page)
                            .is_none_or(|preview| preview.hidden_text_boxes != hidden));
                let cache = r.pane_tiles(pane).unwrap();
                cache.pending = None;
                if stale {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(img) => {
                        cache.images.insert(tile, img);
                    }
                    Err(e) => {
                        cache.failed.insert(tile);
                        r.message = crate::tr_format!(
                            "高清区域渲染失败：{e}",
                            "Could not render the high-resolution region: {e}"
                        );
                    }
                }
                cx.notify();
            });
        });
        self.pane_tiles(pane).unwrap().pending = Some((tile, task));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Layout, MAX_VISIBLE_BYTES, Pane, Raster, TILE, Tile, TileCache, Viewport, Zoom,
        planned_tiles, point, px, raster_bounds, size, viewport::Margins, visible_tiles,
    };

    fn check_stationary(pane: Pane, visible: &[Tile], expected: &[Tile]) {
        let mut cache = TileCache::default();
        // Only image identity matters for scheduling. Avoid allocating a
        // monitor's worth of pixels in this test.
        let image = Raster::make_image(1, 1, vec![0; 4]).unwrap();
        for tile in expected {
            let planned = planned_tiles(pane, visible.to_vec());
            cache.images.retain(|t, _| planned.contains(t));
            assert_eq!(cache.next_tile(&planned), Some(*tile));
            cache.images.insert(*tile, image.clone());
        }
        let idle = planned_tiles(pane, visible.to_vec());
        assert_eq!(idle, expected);
        assert_eq!(cache.next_tile(&idle), None);
        assert!(idle.iter().map(|t| t.bytes()).sum::<usize>() <= MAX_VISIBLE_BYTES);
    }

    #[test]
    fn cropped_4k_view_finishes_all_twenty_native_tiles_and_goes_idle() {
        let view = Viewport {
            zoom: Zoom::FitWidth {
                previous_percent: 100,
            },
            available_width: 3840. - 44.,
            scale: 1.,
        };
        let margins = Margins {
            left: 0.15,
            right: 0.15,
            top: 0.13,
            bottom: 0.13,
        };
        let a4 = (595., 842.);
        let page = margins.page_view(a4, view, None);
        let (w, h) = page.display_size(a4);
        let mut visible = Vec::new();
        visible_tiles(
            0,
            page.device_size(a4),
            size(w, h),
            point(-margins.left * w, -margins.top * h),
            size(view.available_width, 2160. - 22.),
            &mut visible,
        );
        assert_eq!(visible.len(), 20);
        assert_eq!(visible.iter().map(|t| t.bytes()).sum::<usize>(), 80 << 20);
        assert!(visible.iter().all(|t| t.render_region() == t.area));
        check_stationary(Pane::Document, &visible, &visible);
        check_stationary(Pane::Reference, &visible, &visible);
    }

    #[test]
    fn partial_edge_tiles_are_charged_at_their_actual_size() {
        let mut visible = Vec::new();
        visible_tiles(
            0,
            (6177, 4460),
            size(6177., 4460.),
            point(0., 0.),
            size(6177., 4460.),
            &mut visible,
        );
        assert_eq!(visible.len(), 35);
        assert_eq!(
            visible.iter().map(|t| t.bytes()).sum::<usize>(),
            6177 * 4460 * 4
        );
        check_stationary(Pane::Document, &visible, &visible);
        check_stationary(Pane::Reference, &visible, &visible);
    }

    #[test]
    fn oversized_document_uses_a_stable_subset_and_replans_after_a_pan() {
        let tiles = |pan: f32| {
            let mut visible = Vec::new();
            visible_tiles(
                3,
                (16384, 8192),
                size(16384., 8192.),
                point(-pan, 0.),
                size(7680., 4320.),
                &mut visible,
            );
            visible
        };
        let visible = tiles(0.);
        let native_count = MAX_VISIBLE_BYTES / (TILE * TILE * 4) as usize;
        assert!(visible.len() > native_count);
        check_stationary(Pane::Document, &visible, &visible[..native_count]);
        let shifted = tiles(8192.);
        assert!(shifted.iter().all(|t| !visible.contains(t)));
        check_stationary(Pane::Document, &shifted, &shifted[..native_count]);
    }

    #[test]
    fn oversized_reference_keeps_the_entire_sheet_including_odd_edges() {
        let mut visible = Vec::new();
        visible_tiles(
            1,
            (16385, 9001),
            size(16385., 9001.),
            point(0., 0.),
            size(16385., 9001.),
            &mut visible,
        );
        let planned = planned_tiles(Pane::Reference, visible.clone());
        assert_eq!(planned.len(), visible.len());
        for (tile, original) in planned.iter().zip(&visible) {
            assert_eq!(tile.area, original.area);
            assert_eq!(tile.sample_step, 4);
            let r = tile.render_region();
            assert_eq!(r.x * 4, tile.area.x);
            assert_eq!(r.y * 4, tile.area.y);
            assert_eq!(r.x + r.width, (tile.area.x + tile.area.width).div_ceil(4));
            assert_eq!(r.y + r.height, (tile.area.y + tile.area.height).div_ceil(4));
        }
        let edge = planned.last().unwrap().render_region();
        assert_eq!(edge.x + edge.width, edge.page_width);
        assert_eq!(edge.y + edge.height, edge.page_height);
        check_stationary(Pane::Reference, &visible, &planned);
    }

    #[test]
    fn pages_and_tiles_fill_the_same_device_grid_at_fractional_dpi() {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
            for x in [-802.6, -0.49, 0.5, 74.33] {
                let origin = point(px(x), px(23.7));
                let device = size(1587, 2245);
                let actual = |offset, extent| {
                    let bounds = raster_bounds(origin, offset, extent, scale);
                    // Match GPUI's final sprite rounding before linear sampling.
                    (
                        bounds.origin.map(|v| (f32::from(v) * scale).floor() as i32),
                        bounds.size.map(|v| (f32::from(v) * scale).ceil() as u32),
                    )
                };
                let (page, extent) = actual(point(0, 0), device);
                assert_eq!(extent, device);
                assert_eq!(page.x, (x * scale).round() as i32);
                let (left, first_size) = actual(point(0, TILE), size(TILE, TILE));
                let (right, last_size) = actual(point(TILE, TILE), size(device.width - TILE, TILE));
                assert_eq!(left.x + first_size.width as i32, right.x);
                assert_eq!(
                    right.x + last_size.width as i32,
                    page.x + device.width as i32
                );
                assert_eq!(right.y, page.y + TILE as i32);
            }
        }
    }

    #[test]
    fn only_visible_device_tiles_are_requested_at_400_percent() {
        let view = Viewport {
            zoom: Zoom::Percent(400),
            available_width: 900.,
            scale: 2.,
        };
        let a4 = (595., 842.);
        let layout = Layout::new(&[a4], view, 900.);
        let sheet = layout.sheets[0];
        let device = view.device_size(a4);
        let display = size(sheet.width, sheet.height);
        assert!(view.needs_tiles(a4));
        assert_eq!(device, (6347, 8981));
        let mut visible = Vec::new();
        visible_tiles(
            0,
            device,
            display,
            point(-2000., -3000.),
            size(900., 640.),
            &mut visible,
        );
        assert_eq!(visible.len(), 9);
        assert!(visible.iter().all(|t| t.area.width <= TILE
            && t.area.height <= TILE
            && t.area.x >= 3 * TILE
            && t.area.y >= 5 * TILE));
        visible.clear();
        visible_tiles(
            0,
            device,
            display,
            point(905., 0.),
            size(900., 640.),
            &mut visible,
        );
        assert!(visible.is_empty());
        visible_tiles(
            0,
            device,
            display,
            point(1. - sheet.width, 1. - sheet.height),
            size(900., 640.),
            &mut visible,
        );
        let last = visible[0].area;
        assert_eq!((last.x + last.width, last.y + last.height), device);
        assert!(
            !Viewport {
                scale: 1.,
                zoom: Zoom::Percent(100),
                ..view
            }
            .needs_tiles(a4)
        );
    }
}
