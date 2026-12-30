use super::*;
use crate::pdf::{
    SearchRect,
    links::{LinkLocation, LinkTarget},
};
use crate::session::{ReferenceAnchor, ReferenceSnapshot};

const MARGIN: f32 = 12.;
pub(super) const CONTROL: f32 = 24.;
pub(super) const GROUP_GAP: f32 = 8.;
pub(super) const TOOLBAR_ROW: f32 = 28.;
pub(super) const ROW_GAP: f32 = 4.;
pub(super) const TOOLBAR_PADDING: f32 = 5.;

fn split_width(available: f32, ratio: f32) -> f32 {
    let min = 240_f32.min(available / 2.);
    (available * ratio).round().clamp(min, available - min)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ToolbarLayout {
    Inline,
    TwoRows,
    Stacked,
}

impl ToolbarLayout {
    pub(super) fn counter_width(rem: f32, count: usize) -> f32 {
        // Reserve both numbers at the document's full digit count, including
        // the slash and its two 3 px gaps, so the next-page button stays put.
        let digits = count.max(1).ilog10() as f32 + 1.;
        rem * 0.75 * (digits * 1.25 + 0.5) + 6.
    }

    pub(super) fn for_width(width: f32, rem: f32, count: usize) -> Self {
        let font = rem * 0.75;
        let page_group = 2. * CONTROL + 4. + Self::counter_width(rem, count);
        let zoom_group = 3. * CONTROL + 11. + 3. * font;
        let controls = page_group + GROUP_GAP + zoom_group + 16.;
        if width >= controls + CONTROL + 46. + 7. * font {
            Self::Inline
        } else if width >= controls {
            Self::TwoRows
        } else {
            Self::Stacked
        }
    }

    pub(super) fn height(self) -> f32 {
        let rows = match self {
            Self::Inline => 1.,
            Self::TwoRows => 2.,
            Self::Stacked => 3.,
        };
        2. * TOOLBAR_PADDING + rows * TOOLBAR_ROW + (rows - 1.) * ROW_GAP + 1.
    }
}

#[derive(Clone, Copy)]
pub(super) enum ReferenceTarget {
    Link(LinkTarget),
    SearchHit { generation: u64, index: usize },
}

pub(super) struct ReferencePage {
    pub(super) page: usize,
    pub(super) fit_main: bool,
    zoom: Zoom,
    scroll: ScrollHandle,
    pub(super) tiles: tiles::TileCache,
    // Keep the requested anchor through reflow and late page measurements.
    // Once the user scrolls, read the live offset against the last drawn sheet.
    anchor: Option<ReferenceAnchor>,
    sheet: Size<f32>,
    pub(super) pan: Option<Point<Pixels>>,
    pub(super) hit_rects: Vec<SearchRect>,
}

// While two documents share the viewport, the manual zoom remains the one
// written to reading history. Keep its horizontal pan with it, even though
// the temporary fit-width layout has no horizontal scroll range.
pub(super) struct SuspendedView {
    reference: Option<ReferenceSnapshot>,
    manual_x: Option<f32>,
    // Highlights belong to a live search, never to a reopened tab snapshot.
    highlights: Option<(u64, Vec<SearchRect>)>,
}

impl SuspendedView {
    pub(super) fn new(
        reference: Option<ReferenceSnapshot>,
        zoom: Zoom,
        fit_page: bool,
        position: Option<ReadingPosition>,
    ) -> Self {
        Self {
            reference,
            manual_x: (!zoom.is_fit_width() && !fit_page).then(|| position.map_or(0., |p| p.x)),
            highlights: None,
        }
    }

    fn into_highlights(self, active_search: Option<u64>) -> Vec<SearchRect> {
        self.highlights
            .filter(|(generation, _)| Some(*generation) == active_search)
            .map(|(_, rects)| rects)
            .unwrap_or_default()
    }

    pub(super) fn restore_pan(&self, position: &mut ReadingPosition) {
        if let Some(x) = self.manual_x {
            position.x = x;
        }
    }

    fn clear_fit(&mut self) -> bool {
        // The pinned reference will be restored later. It must also respect
        // a zoom selected while this document was in the split.
        if let Some(reference) = &mut self.reference {
            reference.fit_main = false;
        }
        self.manual_x.take().is_some()
    }
}

/// Use the same geometry to place the sheet and request its visible native-resolution tiles.
struct Geometry {
    viewport: Size<f32>,
    extent: Size<f32>,
    sheet: Size<f32>,
    left: f32,
    view: Viewport,
    toolbar: ToolbarLayout,
}

impl Geometry {
    fn new(
        pane_width: f32,
        height: f32,
        scale: f32,
        zoom: Zoom,
        page: (f64, f64),
        toolbar: ToolbarLayout,
    ) -> Self {
        let width = (pane_width - 1.).max(1.); // divider
        let view = Viewport {
            zoom,
            available_width: (width - 2. * MARGIN).max(1.),
            scale,
        };
        let (w, h) = view.display_size(page);
        let viewport = size(width, (height - toolbar.height()).max(1.));
        Self {
            viewport,
            extent: size(
                (w + 2. * MARGIN).max(width),
                (h + 2. * MARGIN).max(viewport.height),
            ),
            sheet: size(w, h),
            left: ((width - w) / 2.).max(MARGIN),
            view,
            toolbar,
        }
    }

    fn clamp_offset(&self, offset: Point<Pixels>) -> Point<Pixels> {
        point(
            px(f32::from(offset.x).clamp(self.viewport.width - self.extent.width, 0.)),
            px(f32::from(offset.y).clamp(self.viewport.height - self.extent.height, 0.)),
        )
    }

    fn anchor_offset(&self, anchor: ReferenceAnchor) -> Point<Pixels> {
        match anchor {
            ReferenceAnchor::Scroll { x, y } => self.clamp_offset(point(
                px(-x * (self.sheet.width + 2. * MARGIN)),
                px(-y * (self.sheet.height + 2. * MARGIN)),
            )),
            ReferenceAnchor::Destination { x, y } => self.destination_offset(x, y),
        }
    }

    fn destination_offset(&self, x: Option<f32>, y: Option<f32>) -> Point<Pixels> {
        // Leave context above and to the left of the referenced text.
        let x = x.map_or(0., |x| {
            self.left + x * self.sheet.width - self.viewport.width * 0.20
        });
        let y = y.map_or(0., |y| {
            MARGIN + y * self.sheet.height - self.viewport.height * 0.18
        });
        self.clamp_offset(point(px(-x), px(-y)))
    }
}

impl ReferencePage {
    fn anchor(&self) -> ReferenceAnchor {
        self.anchor.unwrap_or_else(|| {
            let offset = self.scroll.offset();
            ReferenceAnchor::Scroll {
                x: -f32::from(offset.x) / (self.sheet.width + 2. * MARGIN),
                y: -f32::from(offset.y) / (self.sheet.height + 2. * MARGIN),
            }
        })
    }
}

impl ReferenceSnapshot {
    fn initial(page: usize, ratio: f32) -> Self {
        Self {
            page,
            fit_main: false,
            zoom: Zoom::FitWidth {
                previous_percent: 100,
            },
            anchor: ReferenceAnchor::Scroll { x: 0., y: 0. },
            ratio,
        }
    }

    fn capture(reference: &ReferencePage, ratio: f32) -> Self {
        Self {
            page: reference.page,
            fit_main: reference.fit_main,
            zoom: reference.zoom,
            anchor: reference.anchor(),
            ratio,
        }
    }

    fn restore(self, count: usize) -> (ReferencePage, f32) {
        let reference = ReferencePage {
            page: self.page.min(count - 1),
            fit_main: self.fit_main,
            zoom: self.zoom,
            scroll: ScrollHandle::new(),
            tiles: Default::default(),
            anchor: (self.page < count).then_some(self.anchor),
            sheet: Size::default(),
            pan: None,
            hit_rects: Vec::new(),
        };
        (reference, self.ratio)
    }
}

// When splitting would cut off a previously visible sheet, fit it for the
// duration of the split. Preserve deliberate close-up views.
fn fit_on_split(page_width: f32, before: f32, after: f32) -> bool {
    page_width <= before + 1. && page_width > after + 1.
}

impl Reader {
    pub(super) fn clear_temporary_fit(&mut self) -> bool {
        if let Some(split) = &mut self.split {
            return split.suspended.clear_fit();
        }
        self.reference
            .as_mut()
            .is_some_and(|reference| std::mem::take(&mut reference.fit_main))
    }

    pub(super) fn effective_zoom(&self) -> Zoom {
        match self.zoom {
            Zoom::Percent(_)
                if self
                    .split
                    .as_ref()
                    .is_some_and(|p| p.suspended.manual_x.is_some()) =>
            {
                self.zoom.toggle_fit_width()
            }
            Zoom::Percent(_) if self.reference.as_ref().is_some_and(|p| p.fit_main) => {
                self.zoom.toggle_fit_width()
            }
            zoom => zoom,
        }
    }

    fn start_reference(&mut self, page: usize, window: &Window) {
        self.translation.expanded_in_split = false;
        let before = self.viewport(self.zoom, window);
        self.restore_reference(Some(ReferenceSnapshot::initial(page, self.reference_ratio)));
        let after = self.viewport(self.zoom, window);
        if let Some(reference) = &mut self.reference
            && !self.zoom.is_fit_width()
        {
            let width = self.layout.sheets.get(self.page).map_or_else(
                || before.display_size(self.sizes[self.page]).0,
                |sheet| sheet.visible_width(),
            );
            reference.fit_main = fit_on_split(width, before.available_width, after.available_width);
        }
    }

    pub(super) fn reference_snapshot(&self) -> Option<ReferenceSnapshot> {
        self.reference
            .as_ref()
            .map(|r| ReferenceSnapshot::capture(r, self.reference_ratio))
            .or_else(|| self.split.as_ref().and_then(|p| p.suspended.reference))
    }

    pub(super) fn suspend_reference(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> SuspendedView {
        let mut view = SuspendedView::new(
            self.reference_snapshot(),
            self.zoom,
            self.fit_page,
            self.pending_position,
        );
        if let Some(mut reference) = self.reference.take() {
            reference.tiles.clear(Some(w), cx);
            if !reference.hit_rects.is_empty() {
                view.highlights = Some((self.search.generation, reference.hit_rects));
            }
        }
        view
    }

    pub(super) fn resume_reference(&mut self, view: SuspendedView) {
        self.restore_reference(view.reference);
        if let Some(reference) = self.reference.as_mut()
            && view
                .reference
                .is_some_and(|saved| saved.page == reference.page)
        {
            reference.hit_rects =
                view.into_highlights(self.search.visible.then_some(self.search.generation));
        }
    }

    pub(super) fn restore_reference(&mut self, snapshot: Option<ReferenceSnapshot>) {
        self.reference = snapshot.filter(|_| self.count > 0).map(|snapshot| {
            let (reference, ratio) = snapshot.restore(self.count);
            self.reference_ratio = ratio;
            reference
        });
    }

    pub(super) fn open_reference_target(
        &mut self,
        target: ReferenceTarget,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.count == 0 || self.opening || !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        w.focus(&self.focus);
        match target {
            ReferenceTarget::Link(target) => {
                self.follow_link(target, links::LinkPane::Reference, w, cx)
            }
            ReferenceTarget::SearchHit { generation, index } => {
                if self.search.generation != generation {
                    return;
                }
                let Some((page, hit)) = self.search.hits.get(index) else {
                    return;
                };
                let Some(rect) = hit.rects.first() else {
                    return;
                };
                let location = LinkLocation {
                    page: *page,
                    x: Some(rect.left),
                    y: Some(rect.top),
                };
                self.show_reference_location(location, hit.rects.clone(), w, cx);
            }
        }
    }

    pub(super) fn show_reference_location(
        &mut self,
        location: LinkLocation,
        hit_rects: Vec<SearchRect>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if location.page >= self.count {
            return;
        }
        self.dismiss_search_overlay(w);
        if self.split.is_some() {
            self.end_split(w, cx);
        }
        if self.reference.is_none() {
            self.wheel_anchor = None;
            self.pending_position = self.current_position();
            self.navigation_target = self.pending_position.map(|p| p.page);
            self.start_reference(location.page, w);
        }
        let reference = self.reference.as_mut().unwrap();
        reference.page = location.page;
        reference.anchor = Some(ReferenceAnchor::Destination {
            x: location.x,
            y: location.y,
        });
        reference.hit_rects = hit_rects;
        cx.notify();
    }

    pub(super) fn reference_target_button(
        &self,
        id: (&'static str, usize),
        target: ReferenceTarget,
        c: Colors,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .tab_index(0)
            .rounded_sm()
            .cursor_pointer()
            .hover(move |d| d.bg(c.selection_background(0.15)))
            .focus(move |d| d.bg(c.selection_background(0.15)))
            .tooltip(move |_, cx| {
                cx.new(|_| tabs::HeaderTip(tr("在参考页打开").into(), c))
                    .into()
            })
            .child(header::symbol("\u{e718}", 12., c.muted))
            .on_click(cx.listener(move |r, _, w, cx| {
                cx.stop_propagation();
                r.open_reference_target(target, w, cx);
            }))
    }

    pub(super) fn toggle_reference(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening || !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        self.palette.mode = None;
        self.wheel_anchor = None;
        self.pending_position = self.current_position();
        self.navigation_target = Some(self.page);
        if self.split.is_some() {
            self.end_split(w, cx);
            return;
        }
        if let Some(mut reference) = self.reference.take() {
            reference.tiles.clear(Some(w), cx);
        } else {
            self.start_reference(self.page, w);
        }
        w.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn reference_width(&self, window: &Window) -> f32 {
        if self.reference.is_some() || self.split.is_some() {
            split_width(
                (self.document_area_width(window) - self.translation_sidebar_width(window)).max(1.),
                self.reference_ratio,
            )
        } else {
            0.
        }
    }

    pub(super) fn reference_divider(
        &self,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let width = self.reference_width(window);
        div()
            .id("reference-divider")
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(width + self.translation_sidebar_width(window) - 4.))
            .w(px(8.))
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .group("reference-divider")
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(2.))
                    .h_full()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .h(px(32.))
                            .rounded_full()
                            .bg(c.muted.opacity(0.45)),
                    )
                    .when(self.reference_drag.is_some(), |d| d.bg(c.accent))
                    .group_hover("reference-divider", |d| d.bg(c.accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |r, e: &MouseDownEvent, w, cx| {
                    r.cancel_page_interaction();
                    if e.click_count == 2 {
                        r.reference_ratio = 0.5;
                    } else {
                        r.reference_drag =
                            Some(f32::from(w.viewport_size().width - e.position.x) - width);
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    pub(super) fn resize_reference(&mut self, x: Pixels, window: &Window, cx: &mut Context<Self>) {
        if let Some(offset) = self.reference_drag {
            let available =
                (self.document_area_width(window) - self.translation_sidebar_width(window)).max(1.);
            let width = f32::from(window.viewport_size().width - x) - offset;
            self.reference_ratio = split_width(available, width / available) / available;
            cx.notify();
        }
    }

    fn reference_toolbar(&self, window: &Window) -> ToolbarLayout {
        ToolbarLayout::for_width(
            self.reference_width(window) - 1.,
            f32::from(window.rem_size()),
            self.count,
        )
    }

    pub(super) fn reference_toolbar_height(&self, window: &Window) -> f32 {
        if self.reference.is_some() {
            self.reference_toolbar(window).height()
        } else {
            0.
        }
    }

    fn reference_geometry(&self, reference: &ReferencePage, window: &Window) -> Geometry {
        let width = self.reference_width(window);
        Geometry::new(
            width,
            self.viewport_height,
            window.scale_factor(),
            reference.zoom,
            self.sizes[reference.page],
            self.reference_toolbar(window),
        )
    }

    pub(super) fn prepare_reference(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reference) = &self.reference else {
            return;
        };
        let g = self.reference_geometry(reference, window);
        let offset = if reference.anchor.is_some() || reference.sheet != g.sheet {
            g.anchor_offset(reference.anchor())
        } else {
            g.clamp_offset(reference.scroll.offset())
        };
        let reference = self.reference.as_mut().unwrap();
        reference.sheet = g.sheet;
        reference.scroll.set_offset(offset);
        let mut visible = Vec::new();
        tiles::visible_tiles(
            reference.page,
            g.view.device_size(self.sizes[reference.page]),
            g.sheet,
            point(g.left + f32::from(offset.x), MARGIN + f32::from(offset.y)),
            g.viewport,
            &mut visible,
        );
        self.request_visible_tiles(tiles::Pane::Reference, visible, window, cx);
    }

    fn start_reference_scroll(
        &mut self,
        _: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_page_interaction();
        if let Some(page) = self.reference.as_mut() {
            page.anchor = None;
        }
        cx.notify();
    }

    pub(super) fn pan_reference(
        &mut self,
        cursor: Option<Point<Pixels>>,
        finished: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(page) = &mut self.reference else {
            return false;
        };
        let Some(origin) = page.pan else { return false };
        if let Some(cursor) = cursor {
            let max = page.scroll.max_offset();
            let next = cursor - origin;
            page.scroll.set_offset(point(
                next.x.clamp(-max.width, px(0.)),
                next.y.clamp(-max.height, px(0.)),
            ));
        }
        if finished || cursor.is_none() {
            page.pan = None;
        }
        cx.notify();
        true
    }

    fn step_reference(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(r) = &mut self.reference else { return };
        let page = r.page.saturating_add_signed(step).min(self.count - 1);
        if page != r.page {
            r.page = page;
            r.anchor = None;
            r.pan = None;
            r.hit_rects.clear();
            r.scroll.set_offset(Point::default());
            cx.notify();
        }
    }

    fn zoom_reference(&mut self, delta: i16, window: &Window, cx: &mut Context<Self>) {
        let Some(r) = &self.reference else { return };
        let before = self.reference_geometry(r, window);
        let page = self.sizes[r.page];
        let zoom = if delta == 0 {
            r.zoom.toggle_fit_width()
        } else {
            let Some(zoom) = viewport::step_zoom(before.view.percent(page), delta) else {
                return;
            };
            zoom
        };
        if zoom == r.zoom {
            return;
        }
        let old = r.scroll.offset();
        let next_view = Viewport {
            zoom,
            ..before.view
        };
        let (w, h) = next_view.display_size(page);
        // Preserve the reading line and the horizontal center of the pane.
        let x = (before.viewport.width * 0.5 - before.left - f32::from(old.x)) / before.sheet.width;
        let y = ((-f32::from(old.y) - MARGIN) / before.sheet.height).max(0.);
        let left = ((before.viewport.width - w) / 2.).max(MARGIN);
        let r = self.reference.as_mut().unwrap();
        r.anchor = None;
        r.pan = None;
        r.sheet = size(w, h);
        r.zoom = zoom;
        r.scroll.set_offset(point(
            px(before.viewport.width * 0.5 - left - x * w),
            if y > 0. { px(-MARGIN - y * h) } else { px(0.) },
        ));
        cx.notify();
    }

    pub(super) fn reference_panel(
        &self,
        reference: &ReferencePage,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let g = self.reference_geometry(reference, window);
        let stacked = g.toolbar == ToolbarLayout::Stacked;
        let group = || {
            div()
                .flex_none()
                .flex()
                .items_center()
                .h(px(TOOLBAR_ROW))
                .px(px(1.))
                .border_1()
                .border_color(c.line)
                .rounded(px(6.))
                .bg(c.paper)
                .when(stacked, |d| d.w_full())
        };
        let nav_button = |id, glyph, tip, step, enabled: bool| {
            if !enabled {
                return div()
                    .size(px(CONTROL))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(header::symbol(glyph, 13., c.muted.opacity(0.4)))
                    .into_any_element();
            }
            self.header_button(
                (id, glyph, tip),
                None,
                false,
                c,
                move |r, _, cx| r.step_reference(step, cx),
                cx,
            )
            .size(px(CONTROL))
            .into_any_element()
        };
        let nav = group()
            .when(g.toolbar == ToolbarLayout::Inline, |d| d.ml(px(GROUP_GAP)))
            .child(nav_button(
                "reference-prev",
                "\u{e76b}",
                tr("上一页"),
                -1,
                reference.page > 0,
            ))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(3.))
                    .text_size(rems(12. / 16.))
                    .whitespace_nowrap()
                    .when(stacked, |d| d.flex_1())
                    .when(!stacked, |d| {
                        d.w(px(ToolbarLayout::counter_width(
                            f32::from(window.rem_size()),
                            self.count,
                        )))
                    })
                    .child(
                        div()
                            .text_color(c.ink)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child((reference.page + 1).to_string()),
                    )
                    .child(div().text_color(c.muted).child("/"))
                    .child(div().text_color(c.muted).child(self.count.to_string())),
            )
            .child(nav_button(
                "reference-next",
                "\u{e76c}",
                tr("下一页"),
                1,
                reference.page + 1 < self.count,
            ));
        let zoom_button = |id, glyph, tip, delta| {
            self.header_button(
                (id, glyph, tip),
                None,
                delta == 0 && reference.zoom.is_fit_width(),
                c,
                move |r, w, cx| r.zoom_reference(delta, w, cx),
                cx,
            )
            .size(px(CONTROL))
        };
        let zoom = group()
            .when(!stacked, |d| d.ml(px(GROUP_GAP)))
            .child(zoom_button(
                "reference-zoom-out",
                "\u{e738}",
                tr("缩小"),
                -25,
            ))
            .child(
                div()
                    .min_w(rems(2.))
                    .text_center()
                    .text_size(rems(12. / 16.))
                    .text_color(c.ink)
                    .whitespace_nowrap()
                    .when(stacked, |d| d.flex_1())
                    .child(format!("{}%", g.view.percent(self.sizes[reference.page]))),
            )
            .child(zoom_button("reference-zoom-in", "\u{e710}", tr("放大"), 25))
            .child(div().flex_none().mx(px(2.)).w(px(1.)).h(px(12.)).bg(c.line))
            .child(zoom_button("reference-fit", "\u{e9a6}", tr("适合宽度"), 0));
        let close = self
            .header_button(
                ("reference-close", "\u{e711}", tr("关闭参考页")),
                None,
                false,
                c,
                Self::toggle_reference,
                cx,
            )
            .size(px(CONTROL));
        let space = div().min_w_0().flex_1();
        let row = || {
            div()
                .h(px(TOOLBAR_ROW))
                .w_full()
                .flex_none()
                .flex()
                .items_center()
        };
        let title = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(header::symbol("\u{e718}", 13., c.accent))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(rems(12. / 16.))
                    .text_color(c.accent)
                    .child(tr("参考页")),
            );
        let header = div()
            .h(px(g.toolbar.height()))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .px(px(if stacked { 4. } else { 8. }))
            .py(px(TOOLBAR_PADDING))
            .bg(c.chrome)
            .border_b_1()
            .border_color(c.hairline());
        let header = match g.toolbar {
            ToolbarLayout::Inline => header.child(
                row()
                    .child(title)
                    .child(nav)
                    .child(zoom)
                    .child(space)
                    .child(close),
            ),
            ToolbarLayout::TwoRows => header
                .child(row().child(title).child(space).child(close))
                .child(row().child(nav).child(zoom)),
            ToolbarLayout::Stacked => header
                .child(row().child(title).child(space).child(close))
                .child(nav)
                .child(zoom),
        };
        let layer = reference.tiles.layer(reference.page);
        let sheet = div()
            .absolute()
            .left(px(g.left))
            .top(px(MARGIN))
            .w(px(g.sheet.width))
            .h(px(g.sheet.height))
            .when(layer.is_some(), |d| {
                d.bg(rgb(0xffffff))
                    .shadow_sm()
                    .when(!c.dark, |d| d.border_1().border_color(c.line))
            })
            .when(layer.is_none(), |d| {
                d.bg(c.paper).border_1().border_color(c.line)
            })
            .when_some(reference.tiles.empty_label(), |d, label| {
                d.child(div().px_2().py_1().text_color(c.muted).child(label))
            })
            .when_some(layer, |d, layer| d.child(layer))
            .when(!reference.hit_rects.is_empty(), |d| {
                let reader = cx.entity();
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, cx| {
                            if let Some(reference) = &reader.read(cx).reference {
                                for rect in &reference.hit_rects {
                                    search::paint_hit(bounds, *rect, true, window);
                                }
                            }
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                )
            });
        let scroll = div()
            .id("reference-scroll")
            .size_full()
            .overflow_scroll()
            .track_scroll(&reference.scroll)
            .when(
                g.extent.width > g.viewport.width + 1. || g.extent.height > g.viewport.height + 1.,
                |d| {
                    d.cursor(if reference.pan.is_some() {
                        CursorStyle::ClosedHand
                    } else {
                        CursorStyle::OpenHand
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|r, e: &MouseDownEvent, w, cx| {
                            r.start_reference_scroll(e, w, cx);
                            if let Some(page) = &mut r.reference {
                                page.pan = Some(e.position - page.scroll.offset());
                            }
                            w.prevent_default();
                            cx.stop_propagation();
                        }),
                    )
                },
            )
            .on_scroll_wheel(cx.listener(|r, _, _, _| {
                if let Some(reference) = &mut r.reference {
                    reference.anchor = None;
                    reference.pan = None;
                }
            }))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(g.extent.width))
                    .h(px(g.extent.height))
                    .child(sheet),
            );
        div()
            .w(px(self.reference_width(window)))
            .min_h_0()
            .flex_none()
            .flex()
            .flex_col()
            .overflow_hidden()
            .border_l_1()
            .border_color(c.line)
            .bg(c.canvas)
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(scroll)
                    .child(
                        ScrollBar::vertical("ref-scroll-y", &reference.scroll, c.muted)
                            .on_start(cx.listener(Self::start_reference_scroll)),
                    )
                    .child(
                        ScrollBar::horizontal("ref-scroll-x", &reference.scroll, c.muted)
                            .on_start(cx.listener(Self::start_reference_scroll)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Geometry, LinkLocation, MARGIN, Point, ReadingPosition, SuspendedView, ToolbarLayout, Zoom,
        point, px,
    };

    #[test]
    fn returning_to_a_reference_restores_only_the_same_live_search() {
        let suspended = || {
            let mut view = SuspendedView::new(None, Zoom::Percent(100), false, None);
            view.highlights = Some((
                7,
                vec![super::SearchRect {
                    left: 0.2,
                    top: 0.1,
                    right: 0.5,
                    bottom: 0.3,
                }],
            ));
            view
        };
        assert_eq!(suspended().into_highlights(Some(7)).len(), 1);
        assert!(suspended().into_highlights(Some(8)).is_empty());
        assert!(suspended().into_highlights(None).is_empty());
    }

    #[test]
    fn temporary_document_fit_keeps_manual_pan_while_reading_other_pages() {
        let zoom = Zoom::Percent(250);
        let before = ReadingPosition {
            x: 1.,
            ..Default::default()
        }
        .with_zoom(zoom);
        let mut suspended = SuspendedView::new(None, zoom, false, Some(before));
        let mut current = ReadingPosition {
            page: 7,
            y: 0.4,
            x: 0.,
            ..before
        };
        suspended.restore_pan(&mut current);
        assert_eq!(
            (current.page, current.y, current.x, current.zoom),
            (7, 0.4, 1., Some(250))
        );

        assert!(suspended.clear_fit());
        current.x = 0.25;
        suspended.restore_pan(&mut current);
        assert_eq!(current.x, 0.25);
        for (mode, fit_page) in [(zoom.toggle_fit_width(), false), (zoom, true)] {
            let already_fitted = SuspendedView::new(None, mode, fit_page, Some(before));
            already_fitted.restore_pan(&mut current);
            assert_eq!(current.x, 0.25);
        }
    }

    #[test]
    fn explicit_zoom_clears_suspended_reference_fitting_but_preserves_its_own_scale() {
        let mut pinned = super::ReferenceSnapshot::initial(3, 0.36);
        pinned.fit_main = true;
        pinned.zoom = Zoom::Percent(175);
        let mut split = SuspendedView::new(Some(pinned), Zoom::Percent(120), false, None);
        assert!(split.clear_fit());
        assert!(!split.clear_fit());
        let (restored, ratio) = split.reference.unwrap().restore(12);
        assert!(!restored.fit_main);
        assert_eq!(restored.zoom, Zoom::Percent(175));
        assert_eq!((restored.page, ratio), (3, 0.36));
    }

    #[test]
    fn split_fits_the_main_page_only_if_opening_the_pane_would_crop_it() {
        assert!(super::fit_on_split(680., 812., 384.));
        assert!(!super::fit_on_split(280., 812., 384.));
        assert!(!super::fit_on_split(1200., 812., 384.));
        let (mut page, _) = super::ReferenceSnapshot::initial(0, 0.5).restore(4);
        page.fit_main = true;
        let snapshot = super::ReferenceSnapshot::capture(&page, 0.5);
        assert!(snapshot.restore(4).0.fit_main);
    }

    #[test]
    fn reopening_keeps_the_adjusted_split_even_in_a_different_window_size() {
        use super::{ReferenceSnapshot, split_width};
        let (page, _) = ReferenceSnapshot::initial(2, 0.5).restore(4);
        let saved = ReferenceSnapshot::capture(&page, 0.36);
        let (restored, ratio) = saved.restore(4);
        assert_eq!(restored.page, 2);
        assert_eq!(split_width(1000., ratio), 360.);
        assert_eq!(split_width(550., ratio), 240.);
        assert_eq!(split_width(1200., ratio), 432.);
    }

    #[test]
    fn restored_reference_preserves_a_relative_reading_line_until_the_user_scrolls() {
        use super::{ReferenceAnchor, ReferenceSnapshot};
        let (mut page, _) = ReferenceSnapshot::initial(4, 0.44).restore(8);
        let geometry = |width| {
            Geometry::new(
                width,
                360.,
                2.,
                page.zoom,
                (400., 1200.),
                ToolbarLayout::TwoRows,
            )
        };
        let (before, after) = (geometry(310.), geometry(510.));
        page.sheet = before.sheet;
        page.anchor = None;
        page.scroll.set_offset(point(px(0.), px(-241.)));
        let saved = ReferenceSnapshot::capture(&page, 0.44);
        let (restored, _) = saved.restore(8);
        assert_eq!(ReferenceSnapshot::capture(&restored, 0.44), saved);
        assert!((f32::from(before.anchor_offset(restored.anchor()).y) + 241.).abs() < 0.001);
        let y = f32::from(after.anchor_offset(restored.anchor()).y);
        assert!((y / after.extent.height + 241. / before.extent.height).abs() < 0.0001);
        let (shorter, _) = saved.restore(2);
        assert_eq!(shorter.page, 1);
        assert_eq!(shorter.anchor(), ReferenceAnchor::Scroll { x: 0., y: 0. });
        assert!(shorter.hit_rects.is_empty());
    }

    #[test]
    fn split_preserves_readable_panes_and_follows_window_width() {
        assert_eq!(super::split_width(840., 0.5), 420.);
        assert_eq!(super::split_width(1000., 0.36), 360.);
        assert_eq!(super::split_width(550., 0.1), 240.);
        assert_eq!(super::split_width(550., 1.2), 310.);
        assert_eq!(super::split_width(400., 0.8), 200.);
    }

    #[test]
    fn reference_toolbar_reserves_canvas_space_for_each_control_row() {
        for (width, layout) in [
            (720., ToolbarLayout::Inline),
            (360., ToolbarLayout::TwoRows),
            (160., ToolbarLayout::Stacked),
        ] {
            let toolbar = ToolbarLayout::for_width(width - 1., 26., 2707);
            assert_eq!(toolbar, layout);
            let g = Geometry::new(width, 600., 1., Zoom::Percent(100), (612., 792.), toolbar);
            assert_eq!(g.viewport.height, 600. - layout.height());
        }
    }

    #[test]
    fn reference_destinations_use_the_target_sheet_and_keep_the_match_visible() {
        let target = LinkLocation {
            page: 3,
            x: Some(0.45),
            y: Some(0.65),
        };
        for width in [320., 720.] {
            let g = Geometry::new(
                width,
                620.,
                2.,
                Zoom::Percent(200),
                (600., 1300.),
                ToolbarLayout::for_width(width - 1., 16., 4),
            );
            let offset = g.destination_offset(target.x, target.y);
            let x = g.left + 0.45 * g.sheet.width + f32::from(offset.x);
            let y = MARGIN + 0.65 * g.sheet.height + f32::from(offset.y);
            assert!((x - g.viewport.width * 0.20).abs() < 0.01);
            assert!((y - g.viewport.height * 0.18).abs() < 0.01);
            assert_eq!(g.destination_offset(None, None), Point::default());
        }
    }

    #[test]
    fn reference_page_fits_inside_its_own_divider_and_margins() {
        let fit = Zoom::FitWidth {
            previous_percent: 100,
        };
        for width in [160., 320., 397., 720.] {
            let g = Geometry::new(
                width,
                600.,
                1.5,
                fit,
                (612., 792.),
                ToolbarLayout::for_width(width - 1., 16., 1),
            );
            assert_eq!(g.sheet.width + 2. * MARGIN + 1., width);
            assert_eq!(g.left, MARGIN);
            assert_eq!(g.extent.width, g.viewport.width);
            assert_eq!(g.clamp_offset(point(px(-300.), px(0.))).x, px(0.));
        }
    }

    #[test]
    fn zoomed_reference_clamps_restored_scroll_to_the_new_page_edges() {
        let g = Geometry::new(
            320.,
            600.,
            1.25,
            Zoom::Percent(400),
            (612., 792.),
            ToolbarLayout::TwoRows,
        );
        let offset = g.clamp_offset(point(px(-80_000.), px(-80_000.)));
        assert_eq!(f32::from(offset.x) + g.extent.width, g.viewport.width);
        assert_eq!(f32::from(offset.y) + g.extent.height, g.viewport.height);
        assert_eq!(g.clamp_offset(point(px(20.), px(30.))), Point::default());
    }
}
