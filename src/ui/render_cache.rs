use super::*;

pub(super) struct Raster {
    pub(super) label: String,
    pub(super) image: Arc<RenderImage>,
    pub(super) enhanced_text: bool,
    pub(super) lcd_text: bool,
    pub(super) links: Rc<[PageLink]>,
    pub(super) notes: Vec<crate::pdf::notes::EmbeddedNote>,
    pub(super) marks: Vec<crate::pdf::highlights::EmbeddedMark>,
    pub(super) text_boxes: Vec<crate::pdf::graphics::Graphic>,
    pub(super) hidden_text_boxes: Vec<usize>,
    pub(super) bytes: usize,
}

// GPUI's image painter floors the device origin and ceils the device extent.
// Use points inside those rounding intervals so fractional DPI round trips do
// not stretch a bitmap by a pixel or open seams between adjacent tiles.
pub(super) fn raster_bounds(
    origin: Point<Pixels>,
    offset: Point<u32>,
    extent: Size<u32>,
    scale: f32,
) -> Bounds<Pixels> {
    let position = |v: Pixels, offset: u32| {
        px(((f32::from(v) * scale).round() + offset as f32 + 0.25) / scale)
    };
    Bounds::new(
        point(position(origin.x, offset.x), position(origin.y, offset.y)),
        extent.map(|v| px((v as f32 - 0.25) / scale)),
    )
}

pub(super) fn raster_layer(image: Arc<RenderImage>, display_size: Size<f32>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let scale = window.scale_factor();
            let extent = display_size.map(|v| (v * scale).round().max(1.) as u32);
            let target = raster_bounds(bounds.origin, point(0, 0), extent, scale);
            let _ = window.paint_image(target, Default::default(), image, 0, false);
        },
    )
    .size_full()
}

impl Raster {
    pub(super) fn make_image(
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    ) -> Result<Arc<RenderImage>, String> {
        // PDFium and GPUI both use BGRA. RgbaImage is GPUI's byte container.
        let buffer = image::RgbaImage::from_raw(width, height, bgra)
            .ok_or_else(|| tr("页面像素数据不完整。").to_string())?;
        Ok(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
    }

    pub(super) fn new(page: Page, hidden_text_boxes: Vec<usize>) -> Result<Self, String> {
        let bitmap = page.bitmap;
        let bytes = bitmap.bgra.len()
            + bitmap
                .marks
                .iter()
                .map(|m| {
                    size_of_val(m)
                        + m.rects.capacity() * size_of::<crate::pdf::SearchRect>()
                        + m.quads.capacity() * size_of::<[[f32; 2]; 4]>()
                })
                .sum::<usize>()
            + bitmap
                .text_boxes
                .iter()
                .map(|g| {
                    size_of_val(g)
                        + g.caption.as_ref().map_or(0, String::capacity)
                        + g.paths.capacity() * size_of::<Vec<crate::pdf::graphics::Vertex>>()
                        + g.paths
                            .iter()
                            .map(|path| path.capacity() * size_of::<crate::pdf::graphics::Vertex>())
                            .sum::<usize>()
                })
                .sum::<usize>();
        Ok(Self {
            label: bitmap.label,
            image: Self::make_image(bitmap.width, bitmap.height, bitmap.bgra)?,
            enhanced_text: page.enhanced_text,
            lcd_text: page.lcd_text,
            links: bitmap.links.into(),
            notes: bitmap.notes,
            marks: bitmap.marks,
            text_boxes: bitmap.text_boxes,
            hidden_text_boxes,
            bytes,
        })
    }
}

impl Reader {
    pub(super) fn cancel_renders(
        &mut self,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.clear_link_preview(window.as_deref_mut(), cx);
        if let Some(reference) = &mut self.reference {
            reference.tiles.clear(window.as_deref_mut(), cx);
        }
        self.tiles.clear(window, cx);
        self.generation += 1;
        self.render_task = None;
        self.failed.clear();
    }

    /// A parked reader can discard PDF previews and tiles. Its active stamps
    /// are independent overlays and must remain visible when the tab returns.
    pub(super) fn clear_page_images(
        &mut self,
        mut window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self.cancel_renders(window.as_deref_mut(), cx);
        for (_, old) in self.cache.drain() {
            cx.drop_image(old.image, window.as_deref_mut());
        }
    }

    pub(super) fn reset_images(&mut self, mut window: Option<&mut Window>, cx: &mut Context<Self>) {
        self.clear_page_images(window.as_deref_mut(), cx);
        self.markup.clear_images(window, cx);
    }

    pub(super) fn prepare_rasters(
        &mut self,
        layout_view: Viewport,
        fit_height: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visible = self.visible.clone();
        let nearby = visible.start.saturating_sub(1)..(visible.end + 1).min(self.count);
        let sizes = &self.sizes;
        let enhance_text = self.prefs.enhance_text;
        let lcd_text = self.prefs.lcd_text;
        let page_view = |index: usize| {
            self.layout.sheets[index]
                .margins
                .page_view(sizes[index], layout_view, fit_height)
        };
        let is_current = |index: usize, raster: &Raster| {
            let actual = raster.image.size(0);
            raster.enhanced_text == enhance_text
                && raster.lcd_text == lcd_text
                && (u32::from(actual.width), u32::from(actual.height))
                    == page_view(index).raster_size(sizes[index])
        };
        self.cache.retain(|i, raster| {
            if visible.contains(i) || (nearby.contains(i) && is_current(*i, raster)) {
                return true;
            }
            cx.drop_image(raster.image.clone(), Some(window));
            false
        });
        if !self.failed.is_empty() {
            let mut failed = std::mem::take(&mut self.failed);
            failed.retain(|i, hidden| nearby.contains(i) && self.hidden_text_boxes(*i) == *hidden);
            self.failed = failed;
        }
        // Keep the actual viewport resident. Preload one neighboring page in
        // either direction only while the extra textures fit the cache budget.
        let cached_bytes = self.cache.values().map(|r| r.bytes).sum::<usize>();
        let next = visible
            .clone()
            .chain(nearby.clone().filter(|i| !visible.contains(i)))
            .find_map(|i| {
                let hidden = self.hidden_text_boxes(i);
                if self.cache.get(&i).is_some_and(|raster| {
                    is_current(i, raster) && raster.hidden_text_boxes == hidden
                }) || self.failed.contains_key(&i)
                {
                    return None;
                }
                if visible.contains(&i) {
                    return Some((i, hidden));
                }
                let (w, h) = page_view(i).raster_size(sizes[i]);
                let bytes = w as usize * h as usize * 4;
                (cached_bytes.saturating_add(bytes) <= 64 * 1024 * 1024).then_some((i, hidden))
            });
        if let Some((i, in_flight_prefetch, in_flight_hidden, _)) = &self.render_task {
            let next_is_visible = next.as_ref().is_some_and(|(idx, _)| visible.contains(idx));
            let stale_hidden = self.hidden_text_boxes(*i) != *in_flight_hidden;
            if nearby.contains(i) && !stale_hidden && !(*in_flight_prefetch && next_is_visible) {
                return;
            }
            self.generation += 1;
            self.render_task = None;
        }
        let Some((index, hidden)) = next else {
            return;
        };
        let prefetch = !visible.contains(&index);
        let result = self.worker.render(
            self.document_id,
            index,
            page_view(index),
            enhance_text,
            lcd_text,
            hidden.clone(),
            prefetch,
        );
        let generation = self.generation;
        let hidden_key = hidden.clone();
        let task = cx.spawn(async move |this, cx| {
            let page = result
                .await
                .unwrap_or_else(|_| Err(tr("PDF 工作线程已停止。").into()));
            let _ = this.update(cx, |r, cx| {
                if r.generation != generation {
                    return;
                }
                r.render_task = None;
                if r.hidden_text_boxes(index) != hidden {
                    cx.notify();
                    return;
                }
                let first_preview = r.cache.is_empty() && r.failed.is_empty();
                match page.and_then(|page| Raster::new(page, hidden.clone())) {
                    Ok(raster) => {
                        r.failed.remove(&index);
                        if r.cache
                            .get(&index)
                            .is_some_and(|old| old.hidden_text_boxes != raster.hidden_text_boxes)
                        {
                            r.tiles.invalidate_page(index, cx);
                        }
                        if let Some(old) = r.cache.insert(index, raster) {
                            cx.drop_image(old.image, None);
                        }
                    }
                    Err(e) => {
                        r.message = e;
                        r.failed.insert(index, hidden);
                    }
                }
                if first_preview {
                    cx.emit(TabRequest::ContinueOpening);
                }
                cx.notify();
            });
        });
        self.render_task = Some((index, prefetch, hidden_key, task));
    }
}
