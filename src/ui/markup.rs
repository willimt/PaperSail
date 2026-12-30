use super::*;
use crate::find_input::FindInput;
use crate::i18n::tr;
use crate::pdf::{
    graphics::{Graphic, Kind, Picture, Vertex},
    highlights::TextStyle,
};
mod font;
mod lettering;
mod panel;
mod text_box;
use super::highlights::{AnnotationEditor, TextBoxId};
use text_box::PageTextEditor;
mod tools;

#[derive(Clone)]
pub(super) struct SummaryRow {
    pub(super) page: usize,
    pub(super) y: Option<f32>,
    pub(super) group: u8,
    pub(super) label: &'static str,
    pub(super) text: String,
}

impl SummaryRow {
    pub(super) fn export_text(&self) -> String {
        if self.text.is_empty() || self.text == self.label {
            tr(self.label).to_owned()
        } else {
            format!("{}  {}", tr(self.label), self.text)
        }
    }
}

type SummaryCacheKey = (u64, usize, usize, u8, crate::i18n::Language);
type SummaryCacheEntry = (SummaryCacheKey, Vec<SummaryRow>);
type VectorCacheKey = (
    usize,
    usize,
    usize,
    u64,
    Option<TextBoxId>,
    usize,
    u32,
    u32,
    u32,
);

pub(super) struct CachedMesh {
    buffers: Vec<lyon_tessellation::VertexBuffers<lyon_tessellation::math::Point, u16>>,
    color: Rgba,
}

#[derive(Default)]
pub(in crate::ui) struct MarkupTool {
    pub(in crate::ui) recovery: Option<super::highlights::draft::Store>,
    pub(in crate::ui) draft_cleanup_pending: bool,
    pub(in crate::ui) pending_cleanup_stores: Vec<super::highlights::draft::Store>,
    pub(in crate::ui) draft_task: Option<Task<()>>,
    panel: bool,
    panel_scroll: ScrollHandle,
    mode: Option<Kind>,
    page: usize,
    stroke: Vec<Vertex>,
    preview: Option<Graphic>,
    pad: bool,
    pad_bounds: Rc<Cell<Bounds<Pixels>>>,
    drawing_pad: bool,
    sample: Vec<Vec<Vertex>>,
    template: Option<Template>,
    images: HashMap<u64, Arc<RenderImage>>,
    summary_cache: std::cell::RefCell<Option<SummaryCacheEntry>>,
    vector_cache: std::cell::RefCell<Vec<(VectorCacheKey, Arc<Vec<CachedMesh>>)>>,
    text_editor: Option<PageTextEditor>,
    original_rows: Vec<crate::pdf::graphics::Listing>,
    scanned: usize,
    loading: bool,
    summary_error: Option<String>,
    filter: u8,
    summary_scroll: UniformListScrollHandle,
}

impl MarkupTool {
    pub(in crate::ui) fn has_active_text_editor(&self) -> bool {
        self.text_editor.is_some()
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct TemplateData {
    paths: Vec<Vec<Vertex>>,
    aspect: f32,
}
#[derive(Clone)]
struct Template {
    data: TemplateData,
    picture: Option<Arc<Picture>>,
}
pub(crate) const INKS: [[u8; 3]; 4] = [[35, 49, 67], [191, 61, 65], [43, 108, 170], [46, 130, 87]];
impl Reader {
    pub(in crate::ui) fn ink_color(&self) -> [u8; 3] {
        INKS[self.prefs.pen_color.min(3)]
    }
}
impl MarkupTool {
    pub(in crate::ui) fn reset_summary(&mut self) {
        self.original_rows.clear();
        self.scanned = 0;
        self.loading = false;
        self.summary_error = None;
        *self.summary_cache.borrow_mut() = None;
    }

    pub(in crate::ui) fn close_panel(&mut self) {
        self.panel = false;
        self.pad = false;
        self.drawing_pad = false;
    }
    pub(in crate::ui) fn cache_image(&mut self, pic: &Picture) {
        // The PDF export already owns the decoded BGRA pixels. Reuse them
        // instead of decoding a large PNG again on the UI thread during redo.
        if let std::collections::hash_map::Entry::Vacant(slot) = self.images.entry(pic.id)
            && let Ok(image) = Raster::make_image(pic.width, pic.height, pic.bgra.clone())
        {
            slot.insert(image);
        }
    }

    pub(in crate::ui) fn clear_images(
        &mut self,
        window: Option<&mut Window>,
        cx: &mut Context<Reader>,
    ) {
        self.vector_cache.borrow_mut().clear();
        if self.images.is_empty() {
            return;
        }
        if let Some(window) = window {
            for (_, img) in self.images.drain() {
                cx.drop_image(img, Some(window));
            }
        } else {
            let images = std::mem::take(&mut self.images);
            cx.defer(move |cx| {
                for img in images.into_values() {
                    cx.drop_image(img, None);
                }
            });
        }
    }

    /// Undo may evict the last use of a picture. Redo must recreate that
    /// texture even if there are no other active stamps left in the cache.
    pub(in crate::ui) fn sync_images(
        &mut self,
        editor: &AnnotationEditor,
    ) -> Vec<Arc<RenderImage>> {
        let mut keep = HashSet::new();
        for pic in editor.graphics().filter_map(|g| g.image.as_deref()) {
            if keep.insert(pic.id) {
                self.cache_image(pic);
            }
        }
        if let Some(pic) = self.template.as_ref().and_then(|t| t.picture.as_ref()) {
            keep.insert(pic.id);
        }
        let mut dropped = Vec::new();
        self.images.retain(|id, img| {
            if keep.contains(id) {
                true
            } else {
                dropped.push(img.clone());
                false
            }
        });
        dropped
    }
}

impl Reader {
    pub(super) fn markup_active(&self) -> bool {
        self.markup.panel || self.markup.mode.is_some() || self.text_box_open()
    }
    pub(super) fn stop_drawing(&mut self) {
        if self.markup_hint().is_some_and(|hint| hint == self.message) {
            self.message.clear();
        }
        self.markup.mode = None;
        self.markup.preview = None;
        self.markup.stroke.clear();
        self.markup.drawing_pad = false;
    }
    pub(super) fn toggle_markup(&mut self, cx: &mut Context<Self>) {
        if self.count == 0 {
            return;
        }
        if self.markup.panel {
            self.markup.close_panel();
            cx.notify();
            return;
        }
        if !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        self.markup.panel_scroll.set_offset(Point::default());
        self.markup.panel = true;
        cx.notify();
    }
    pub(super) fn markup_hint(&self) -> Option<&'static str> {
        self.markup.mode.map(|k| match k {
            Kind::Ink => tr("画笔 · 按住拖动，Esc 结束"),
            Kind::Text => tr("单击页面输入文字 · Esc 取消"),
            Kind::Signature | Kind::Stamp => tr("单击放置，或拖动调整大小 · Esc 取消"),
            _ => tr("拖动绘制图形 · Esc 结束"),
        })
    }
    pub(super) fn markup_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.text_box_open() {
            return self.text_box_key(event, w, cx);
        }
        if self.markup.panel
            && !event.keystroke.modifiers.modified()
            && ScrollBar::scroll_key(&self.markup.panel_scroll, &event.keystroke.key)
        {
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        if event.keystroke.key == "escape" && self.markup_active() {
            self.markup.close_panel();
            self.stop_drawing();
            w.focus(&self.focus);
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        false
    }
    fn select_draw(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving_annotations() || !self.can_annotate {
            self.message = if self.saving_annotations() {
                tr("正在保存批注，请稍候。")
            } else {
                tr("此 PDF 的权限限制了添加批注。")
            }
            .into();
            cx.notify();
            return;
        }
        if !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        self.selection = Default::default();
        self.markup.mode = Some(kind);
        self.message = self.markup_hint().unwrap_or_default().to_owned();
        w.focus(&self.focus);
        cx.notify();
    }
    pub(super) fn markup_down(
        &mut self,
        e: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.text_box_down(e, w, cx) {
            return true;
        }
        if self.markup.mode == Some(Kind::Text) {
            cx.stop_propagation();
            return true;
        }
        if self.markup.mode.is_none() || self.saving_annotations() {
            return false;
        }
        if let Some(pos) = self.text_point(e.position, false) {
            self.markup.page = pos.page;
            self.markup.stroke = vec![[pos.x as f32, pos.y as f32]];
            self.markup.preview = self.shape_graphic(*self.markup.stroke.last().unwrap());
            w.focus(&self.focus);
            cx.notify();
        }
        cx.stop_propagation();
        true
    }
    fn pad_vertex(&self, pos: Point<Pixels>) -> Vertex {
        let b = self.markup.pad_bounds.get();
        [
            (f32::from(pos.x - b.left()) / f32::from(b.size.width).max(1.)).clamp(0., 1.),
            (f32::from(pos.y - b.top()) / f32::from(b.size.height).max(1.)).clamp(0., 1.),
        ]
    }
    pub(super) fn cancel_interrupted_stroke(&mut self, cx: &mut Context<Self>) {
        self.end_text_box_drag(cx);
        if self.markup.drawing_pad || !self.markup.stroke.is_empty() {
            self.markup.drawing_pad = false;
            self.markup.stroke.clear();
            self.markup.preview = None;
            cx.notify();
        }
    }
    pub(super) fn clamped_page_point(&self, page: usize, pos: Point<Pixels>) -> Option<[f32; 2]> {
        let sheet = self.layout.sheets.get(page)?;
        let cursor = pos - self.scroll.bounds().origin;
        let pan = self.scroll.offset();
        let left = sheet.screen_left(self.viewport_width, -f32::from(pan.x));
        Some(sheet.clamp_point(
            (f32::from(cursor.x) - left) / sheet.width,
            (f32::from(cursor.y - pan.y) - sheet.top) / sheet.height,
        ))
    }

    pub(super) fn markup_move(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        if self.drag_text_box(pos, cx) {
            return true;
        }
        if self.markup.drawing_pad {
            let pt = self.pad_vertex(pos);
            if let Some(path) = self.markup.sample.last_mut()
                && path.len() < 8192
                && path.last() != Some(&pt)
            {
                path.push(pt);
            }
            cx.notify();
            return true;
        }
        if self.markup.stroke.is_empty() {
            return false;
        }
        // A stroke belongs to the sheet where the press started, even when a
        // fast drag or the final mouse-up lands on the next sheet.
        if let Some(pt) = self.clamped_page_point(self.markup.page, pos) {
            if self.markup.mode == Some(Kind::Ink) {
                if self.markup.stroke.len() < 16_384 && self.markup.stroke.last() != Some(&pt) {
                    self.markup.stroke.push(pt);
                }
            } else {
                self.markup.preview = self.shape_graphic(pt);
            }
            cx.notify();
        }
        true
    }
    pub(super) fn markup_up(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        if self.drag_text_box(pos, cx) {
            self.end_text_box_drag(cx);
            return true;
        }
        if !self.markup_move(pos, cx) {
            return false;
        }
        if self.markup.drawing_pad {
            self.markup.drawing_pad = false;
            return true;
        }
        let graphic = if self.markup.mode == Some(Kind::Ink) && self.markup.stroke.len() > 1 {
            Some(Graphic {
                page: self.markup.page,
                kind: Kind::Ink,
                color: self.ink_color(),
                weight: if self.prefs.thick_pen { 2.8 } else { 1.4 },
                paths: vec![std::mem::take(&mut self.markup.stroke)],
                image: None,
                caption: None,
                source_index: None,
                text_layout: None,
            })
        } else {
            self.markup.preview.take()
        };
        if let Some(graphic) = graphic {
            if matches!(graphic.kind, Kind::Signature | Kind::Stamp) {
                self.stop_drawing();
            }
            self.annotations.add_graphic(graphic);
            self.notify_annotation_change(cx);
        }
        self.markup.stroke.clear();
        cx.notify();
        true
    }
    fn shape_graphic(&self, end: Vertex) -> Option<Graphic> {
        let mode = self.markup.mode?;
        let page = self.markup.page;
        let &(pw, ph) = self.sizes.get(page)?;
        let (pw, ph) = (pw as f32, ph as f32);
        let &[ax, ay] = self.markup.stroke.first()?;
        let [bx, by] = end;
        if matches!(mode, Kind::Rectangle | Kind::Ellipse)
            && (((bx - ax) * pw).abs() < 0.5 || ((by - ay) * ph).abs() < 0.5)
        {
            return None;
        }
        let color = self.ink_color();
        let mut image = None;
        let paths = match mode {
            Kind::Ink | Kind::Text => return None,
            Kind::Rectangle => vec![vec![[ax, ay], [bx, ay], [bx, by], [ax, by], [ax, ay]]],
            Kind::Ellipse => {
                let mut path = Vec::new();
                for n in 0..=60 {
                    let a = std::f32::consts::TAU * n as f32 / 60.;
                    path.push([
                        (ax + bx + (bx - ax) * a.cos()) / 2.,
                        (ay + by + (by - ay) * a.sin()) / 2.,
                    ]);
                }
                vec![path]
            }
            Kind::Arrow => {
                let dx = (bx - ax) * pw;
                let dy = (by - ay) * ph;
                let length = dx.hypot(dy);
                if length < 1. {
                    return None;
                }
                let ux = dx / length;
                let uy = dy / length;
                let head = 9.0f32.min(length * 0.35);
                let side = |s: f32| {
                    [
                        (bx - (ux + s * uy * 0.55) * head / pw).clamp(0., 1.),
                        (by - (uy - s * ux * 0.55) * head / ph).clamp(0., 1.),
                    ]
                };
                vec![vec![[ax, ay], end], vec![side(1.), end, side(-1.)]]
            }
            Kind::Signature | Kind::Stamp => {
                let template = self.markup.template.as_ref()?;
                let asp = template.data.aspect;
                let extent = if ((bx - ax) * pw).abs().max(((by - ay) * ph).abs()) < 4. {
                    125.
                } else {
                    ((bx - ax) * pw).abs().max(((by - ay) * ph).abs() * asp)
                };
                let width = extent.clamp(1., pw.min(ph * asp).max(1.));
                let height = width / asp;
                let w = (width / pw).min(1.);
                let h = (height / ph).min(1.);
                let x = ax.min(bx).min(1. - w);
                let y = ay.min(by).min(1. - h);
                image = template.picture.clone();
                template
                    .data
                    .paths
                    .iter()
                    .map(|p| {
                        p.iter()
                            .map(|v| [(x + v[0] * w).clamp(0., 1.), (y + v[1] * h).clamp(0., 1.)])
                            .collect()
                    })
                    .collect()
            }
        };
        Some(Graphic {
            page,
            kind: mode,
            color,
            weight: if self.prefs.thick_pen { 2.8 } else { 1.4 },
            paths,
            image,
            source_index: None,
            text_layout: None,
            caption: None,
        })
    }
    pub(super) fn markup_sheet(
        &self,
        mut sheet: Stateful<Div>,
        page: usize,
        c: Colors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if self.markup.mode.is_some() {
            sheet = sheet.cursor(CursorStyle::Crosshair);
        }
        let slot = self.layout.sheets[page];
        // Consecutive vector marks share a canvas. Insert image stamps between
        // the corresponding batches in the same paint order used for export.
        let mut batch_start = 0;
        let mut count = 0;
        for (index, g) in self.sheet_graphics(page).enumerate() {
            count = index + 1;
            let Some(picture) = &g.image else { continue };
            if batch_start < index {
                sheet = sheet.child(self.vector_layer(page, batch_start..index, cx));
            }
            batch_start = count;
            let Some(img) = self.markup.images.get(&picture.id) else {
                continue;
            };
            let Some([a, b, ..]) = g.paths.first().map(Vec::as_slice) else {
                continue;
            };
            let rect_w = (b[0] - a[0]) * slot.width;
            let rect_h = (b[1] - a[1]) * slot.height;
            sheet = sheet.child(
                div()
                    .absolute()
                    .left(px(a[0] * slot.width))
                    .top(px(a[1] * slot.height))
                    .w(px(rect_w))
                    .h(px(rect_h))
                    .child(super::render_cache::raster_layer(
                        img.clone(),
                        size(rect_w, rect_h),
                    )),
            );
        }
        if batch_start < count {
            sheet = sheet.child(self.vector_layer(page, batch_start..count, cx));
        }
        let has_preview = self.markup.preview.as_ref().is_some_and(|g| g.page == page);
        let drawing_ink = self.markup.mode == Some(Kind::Ink)
            && self.markup.page == page
            && !self.markup.stroke.is_empty();
        if has_preview || drawing_ink {
            sheet = sheet.child(self.active_markup_layer(page, has_preview, drawing_ink, cx));
        }
        sheet.children(self.page_text_editor(page, c, cx))
    }

    pub(super) fn hidden_text_boxes(&self, page: usize) -> Vec<usize> {
        let mut indices: Vec<_> = self.annotations.edited_pdf_text_box_indices(page).collect();
        indices.extend(self.annotations.changed_mark_indices(page));
        indices.sort_unstable();
        indices.dedup();
        if let Some(TextBoxId::Embedded {
            page: active_page,
            index,
        }) = self.markup.text_editor.as_ref().and_then(|e| e.id)
            && active_page == page
            && let Err(pos) = indices.binary_search(&index)
        {
            indices.insert(pos, index);
        }
        indices
    }

    fn sheet_graphics(&self, page: usize) -> impl Iterator<Item = &Graphic> {
        let editing = self
            .markup
            .text_editor
            .as_ref()
            .and_then(|editor| editor.id);
        let raster = self.cache.get(&page);
        let existing = raster.into_iter().flat_map(move |r| {
            r.text_boxes.iter().filter(move |g| {
                let Some(index) = g.source_index else {
                    return false;
                };
                let id = TextBoxId::Embedded { page, index };
                r.hidden_text_boxes.binary_search(&index).is_ok()
                    && editing != Some(id)
                    && self.annotations.text_box(id).is_none()
            })
        });
        let hidden = editing.and_then(|id| self.annotations.text_box(id));
        existing.chain(self.annotations.graphics_on_page(page).filter(move |g| {
            !hidden.is_some_and(|edited| std::ptr::eq(*g, edited))
                && g.source_index.is_none_or(|index| {
                    raster.is_some_and(|r| r.hidden_text_boxes.binary_search(&index).is_ok())
                })
        }))
    }

    fn vector_layer(
        &self,
        page: usize,
        range: std::ops::Range<usize>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let reader = cx.entity();
        canvas(
            |_, _, _| (),
            move |b, _, w, cx| {
                let r = reader.read(cx);
                let scale = f32::from(b.size.width) / r.sizes[page].0 as f32;
                let scale_factor = w.scale_factor();
                let editing = r.markup.text_editor.as_ref().and_then(|e| e.id);
                let hidden_len = r
                    .cache
                    .get(&page)
                    .map_or(0, |raster| raster.hidden_text_boxes.len());
                let key: VectorCacheKey = (
                    page,
                    range.start,
                    range.end,
                    r.annotations.revision(),
                    editing,
                    hidden_len,
                    f32::from(b.size.width).to_bits(),
                    f32::from(b.size.height).to_bits(),
                    scale_factor.to_bits(),
                );
                let cached = {
                    let cache = r.markup.vector_cache.borrow();
                    cache
                        .iter()
                        .find(|(k, _)| *k == key)
                        .map(|(_, m)| m.clone())
                };
                let meshes = cached.unwrap_or_else(|| {
                    let size_w = f32::from(b.size.width);
                    let size_h = f32::from(b.size.height);
                    let mut built = Vec::new();
                    for g in r.sheet_graphics(page).skip(range.start).take(range.len()) {
                        built.push(tessellate_local(
                            &g.paths,
                            size_w,
                            size_h,
                            g.color,
                            g.weight * scale,
                            g.kind,
                            scale_factor,
                        ));
                    }
                    let arc = Arc::new(built);
                    let mut cache = r.markup.vector_cache.borrow_mut();
                    cache.push((key, arc.clone()));
                    if cache.len() > 16 {
                        cache.remove(0);
                    }
                    arc
                });
                paint_cached_meshes(&meshes, b.origin, w);
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn active_markup_layer(
        &self,
        page: usize,
        has_preview: bool,
        drawing_ink: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let reader = cx.entity();
        canvas(
            |_, _, _| (),
            move |b, _, w, cx| {
                let r = reader.read(cx);
                let scale = f32::from(b.size.width) / r.sizes[page].0 as f32;
                if has_preview && let Some(g) = r.markup.preview.as_ref().filter(|g| g.page == page)
                {
                    if let Some(picture) = &g.image
                        && let Some(img) = r.markup.images.get(&picture.id)
                        && let Some([a, b_pt, ..]) = g.paths.first().map(Vec::as_slice)
                    {
                        let target = Bounds::new(
                            point(
                                b.origin.x + b.size.width * a[0],
                                b.origin.y + b.size.height * a[1],
                            ),
                            size(
                                b.size.width * (b_pt[0] - a[0]),
                                b.size.height * (b_pt[1] - a[1]),
                            ),
                        );
                        let _ = w.paint_image(target, Default::default(), img.clone(), 0, false);
                    } else {
                        paint_paths(&g.paths, b, g.color, g.weight * scale, g.kind, w);
                    }
                }
                if drawing_ink {
                    paint_paths(
                        std::slice::from_ref(&r.markup.stroke),
                        b,
                        r.ink_color(),
                        scale * if r.prefs.thick_pen { 2.8 } else { 1.4 },
                        Kind::Ink,
                        w,
                    );
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

fn tessellate_local(
    strokes: &[Vec<Vertex>],
    size_w: f32,
    size_h: f32,
    color: [u8; 3],
    weight: f32,
    kind: Kind,
    scale_factor: f32,
) -> CachedMesh {
    use crate::pdf::graphics::freehand::{self, Segment};
    use lyon_tessellation::{
        BuffersBuilder, FillOptions, FillTessellator, FillVertex, LineCap, LineJoin, StrokeOptions,
        StrokeTessellator, StrokeVertex, VertexBuffers, math::point as lyon_point, path::Path,
    };

    let tolerance = 0.25 / scale_factor;
    let project = |v: &Vertex| [size_w * v[0], size_h * v[1]];
    let mut buffers = Vec::new();
    let flush =
        |builder: lyon_tessellation::path::path::Builder,
         buffers: &mut Vec<VertexBuffers<lyon_tessellation::math::Point, u16>>| {
            let built = builder.build();
            let mut buf: VertexBuffers<lyon_tessellation::math::Point, u16> = VertexBuffers::new();
            let ok = if kind == Kind::Text {
                FillTessellator::new()
                    .tessellate_path(
                        &built,
                        &FillOptions::default().with_tolerance(tolerance),
                        &mut BuffersBuilder::new(&mut buf, |v: FillVertex| v.position()),
                    )
                    .is_ok()
            } else {
                StrokeTessellator::new()
                    .tessellate_path(
                        &built,
                        &StrokeOptions::default()
                            .with_line_width(weight.max(0.5))
                            .with_line_cap(LineCap::Round)
                            .with_line_join(LineJoin::Round)
                            .with_tolerance(tolerance),
                        &mut BuffersBuilder::new(&mut buf, |v: StrokeVertex| v.position()),
                    )
                    .is_ok()
            };
            if ok && !buf.indices.is_empty() {
                buffers.push(buf);
            }
        };
    let mut builder = Path::builder();
    let mut segments_in_batch = 0;
    for stroke in strokes {
        let [start, rest @ ..] = stroke.as_slice() else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        let first = project(start);
        builder.begin(lyon_point(first[0], first[1]));
        let vertices = rest.iter().map(project);
        if matches!(kind, Kind::Ink | Kind::Signature) {
            freehand::segments(first, vertices, weight, |segment| {
                let end = match segment {
                    Segment::Line(end) => {
                        builder.line_to(lyon_point(end[0], end[1]));
                        end
                    }
                    Segment::Cubic(a, b, end) => {
                        builder.cubic_bezier_to(
                            lyon_point(a[0], a[1]),
                            lyon_point(b[0], b[1]),
                            lyon_point(end[0], end[1]),
                        );
                        end
                    }
                };
                segments_in_batch += 1;
                if segments_in_batch == 512 {
                    builder.end(false);
                    flush(
                        std::mem::replace(&mut builder, Path::builder()),
                        &mut buffers,
                    );
                    builder.begin(lyon_point(end[0], end[1]));
                    segments_in_batch = 0;
                }
            });
            builder.end(false);
        } else {
            for v in vertices {
                builder.line_to(lyon_point(v[0], v[1]));
            }
            let close = matches!(kind, Kind::Text | Kind::Rectangle | Kind::Ellipse);
            builder.end(close);
        }
    }
    flush(builder, &mut buffers);
    let [r, g, blue] = color;
    CachedMesh {
        buffers,
        color: rgba(u32::from_be_bytes([r, g, blue, 255])),
    }
}

fn paint_cached_meshes(meshes: &[CachedMesh], origin: Point<Pixels>, w: &mut Window) {
    let shift = |p: lyon_tessellation::math::Point| point(origin.x + px(p.x), origin.y + px(p.y));
    let st = (point(0., 1.), point(0., 1.), point(0., 1.));
    for mesh in meshes {
        for buf in &mesh.buffers {
            if buf.vertices.is_empty() || buf.indices.len() < 3 {
                continue;
            }
            let mut path = gpui::Path::new(shift(buf.vertices[0]));
            for &[i0, i1, i2] in buf.indices.as_chunks::<3>().0 {
                path.push_triangle(
                    (
                        shift(buf.vertices[i0 as usize]),
                        shift(buf.vertices[i1 as usize]),
                        shift(buf.vertices[i2 as usize]),
                    ),
                    st,
                );
            }
            w.paint_path(path, mesh.color);
        }
    }
}
fn paint_paths(
    strokes: &[Vec<Vertex>],
    b: Bounds<Pixels>,
    color: [u8; 3],
    weight: f32,
    kind: Kind,
    w: &mut Window,
) {
    use crate::pdf::graphics::freehand::{self, Segment};
    use lyon_tessellation::{LineCap, LineJoin};

    let to_window = |v: Vertex| point(px(v[0]), px(v[1]));
    let project = |v: &Vertex| {
        [
            f32::from(b.left() + b.size.width * v[0]),
            f32::from(b.top() + b.size.height * v[1]),
        ]
    };
    let tolerance = 0.25 / w.scale_factor();
    let new_path = || match kind {
        Kind::Text => PathBuilder::fill(),
        _ => PathBuilder::default().with_style(PathStyle::Stroke(
            StrokeOptions::default()
                .with_line_width(weight.max(0.5))
                .with_line_cap(LineCap::Round)
                .with_line_join(LineJoin::Round)
                .with_tolerance(tolerance),
        )),
    };
    let [r, g, blue] = color;
    let color = rgba(u32::from_be_bytes([r, g, blue, 255]));
    let mut paint = |builder: PathBuilder| {
        if let Ok(path) = builder.build() {
            w.paint_path(path, color);
        }
    };
    let mut builder = new_path();
    let mut segments_in_batch = 0;
    for stroke in strokes {
        let [start, rest @ ..] = stroke.as_slice() else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        let first = project(start);
        builder.move_to(to_window(first));
        let vertices = rest.iter().map(project);
        if matches!(kind, Kind::Ink | Kind::Signature) {
            freehand::segments(first, vertices, weight, |segment| {
                let end = match segment {
                    Segment::Line(end) => {
                        builder.line_to(to_window(end));
                        end
                    }
                    Segment::Cubic(a, b, end) => {
                        builder.cubic_bezier_to(to_window(end), to_window(a), to_window(b));
                        end
                    }
                };
                // GPUI tessellates into 16-bit vertex indices. Bound each
                // batch so long handwriting stays visible as it grows.
                segments_in_batch += 1;
                if segments_in_batch == 512 {
                    paint(std::mem::replace(&mut builder, new_path()));
                    builder.move_to(to_window(end));
                    segments_in_batch = 0;
                }
            });
        } else {
            for v in vertices {
                builder.line_to(to_window(v));
            }
            if matches!(kind, Kind::Text | Kind::Rectangle | Kind::Ellipse) {
                builder.close();
            }
        }
    }
    paint(builder);
}
