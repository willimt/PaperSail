use super::*;
use crate::i18n::tr;
use crate::pdf::RasterRegion;

const TILE: u32 = 1024;
const TILE_CACHE_BUDGET: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) struct Tile {
    page: usize,
    area: RasterRegion,
}

impl Tile {
    fn bytes(self) -> usize {
        self.area.width as usize * self.area.height as usize * 4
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

type FallbackTiles = (usize, Vec<(Tile, Arc<RenderImage>)>);

#[derive(Default)]
pub(super) struct TileCache {
    images: HashMap<Tile, Arc<RenderImage>>,
    total_bytes: usize,
    fallback: Option<FallbackTiles>,
    failed: HashSet<Tile>,
    pending: Option<(Tile, Task<()>)>,
}

impl TileCache {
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
                self.total_bytes = self.total_bytes.saturating_sub(tile.bytes());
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
        self.total_bytes = 0;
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
            cache.total_bytes = cache.total_bytes.saturating_sub(tile.bytes());
            if keep_fallback_page == Some(tile.page)
                && visible.iter().any(|v| {
                    (v.area.page_width, v.area.page_height)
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
        let next = visible
            .iter()
            .copied()
            .find(|t| !cache.images.contains_key(t) && !cache.failed.contains(t));
        let Some(tile) = next else {
            cache.drop_fallback(Some(window), cx);
            return;
        };
        while cache.total_bytes.saturating_add(tile.bytes()) > TILE_CACHE_BUDGET {
            let victim = cache
                .images
                .keys()
                .find(|k| !visible.contains(k))
                .or_else(|| cache.images.keys().find(|k| **k != tile))
                .copied();
            let Some(victim) = victim else {
                break;
            };
            if let Some(old) = cache.images.remove(&victim) {
                cache.total_bytes = cache.total_bytes.saturating_sub(victim.bytes());
                cx.drop_image(old, Some(window));
            }
        }
        let hidden = match pane {
            Pane::Document => self.hidden_text_boxes(tile.page),
            Pane::Reference => Vec::new(),
        };
        let document = self.document_id;
        let reply = self.worker.render_tile(
            document,
            tile.page,
            tile.area,
            self.prefs.enhance_text,
            self.prefs.lcd_text,
            hidden.clone(),
        );
        let task = cx.spawn(async move |this, cx| {
            let result = reply
                .await
                .unwrap_or_else(|_| Err(tr("PDF 工作线程已停止。").into()))
                .and_then(|bytes| Raster::make_image(tile.area.width, tile.area.height, bytes));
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
                        let replaced_bytes =
                            cache.images.insert(tile, img).map_or(0, |_| tile.bytes());
                        cache.total_bytes = cache.total_bytes + tile.bytes() - replaced_bytes;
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
    use super::{Layout, TILE, Viewport, Zoom, point, px, raster_bounds, size, visible_tiles};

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
