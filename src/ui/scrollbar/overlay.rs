use super::{compute_metrics, progress_from_cursor};
use gpui::{prelude::*, *};

// Unlike the document's page-aware vertical scrollbar, these tracks directly
// reflect the pixel ranges computed by GPUI, including after layout changes.
const RAIL: f32 = 11.;
const INSET: f32 = 4.;

#[derive(Clone, Copy)]
struct Track {
    start: f32,
    length: f32,
    thumb: f32,
    span: f32,
}

impl Track {
    fn new(length: f32, max: f32, offset: f32, corner: bool) -> Option<Self> {
        let track = length - INSET * 2. - if corner { RAIL } else { 0. };
        if max <= 1. || track <= super::MIN_THUMB {
            return None;
        }
        let metrics = compute_metrics(-offset / max, length / (length + max), track);
        Some(Self {
            start: metrics.thumb_top,
            length: track,
            thumb: metrics.thumb_height,
            span: max,
        })
    }

    fn grab(self, cursor: f32) -> f32 {
        let offset = cursor - self.start;
        if (0. ..=self.thumb).contains(&offset) {
            offset
        } else {
            self.thumb * 0.5
        }
    }

    fn offset(self, cursor: f32, grab: f32) -> f32 {
        -self.span * progress_from_cursor(cursor, grab, self.length, self.thumb)
    }
}

type StartDrag = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct ScrollBar {
    id: &'static str,
    handle: ScrollHandle,
    axis: Axis,
    color: Hsla,
    start: Option<StartDrag>,
}

impl ScrollBar {
    pub(crate) fn scroll_key(handle: &ScrollHandle, key: &str) -> bool {
        let offset = handle.offset();
        let bottom = -handle.max_offset().height;
        let line = px(34.);
        let page = (handle.bounds().size.height - line).max(line);
        let y = match key {
            "up" => offset.y + line,
            "down" => offset.y - line,
            "pageup" => offset.y + page,
            "pagedown" => offset.y - page,
            "home" => px(0.),
            "end" => bottom,
            _ => return false,
        };
        handle.set_offset(point(offset.x, y.clamp(bottom, px(0.))));
        true
    }

    /// Lay out the scrolling content first so the overlay uses this frame's bounds.
    pub(crate) fn panel(
        id: &'static str,
        scroll: &ScrollHandle,
        color: impl Into<Hsla>,
        content: Stateful<Div>,
    ) -> Div {
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(content.size_full().overflow_y_scroll().track_scroll(scroll))
            .child(Self::vertical(id, scroll, color))
    }

    /// The virtual list still owns its offset and keyboard navigation. Draw
    /// the thumb against its underlying scroll handle after it lays out.
    pub(crate) fn list(
        id: &'static str,
        scroll: &UniformListScrollHandle,
        color: Hsla,
        list: UniformList,
    ) -> Div {
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(list.size_full().pr(px(RAIL)).track_scroll(scroll.clone()))
            .child(Self::for_list(id, scroll, color))
    }

    pub(crate) fn for_list(
        id: &'static str,
        scroll: &UniformListScrollHandle,
        color: Hsla,
    ) -> Self {
        Self::vertical(id, &scroll.0.borrow().base_handle, color)
    }

    /// A popup should hug short content, then scroll inside its height limit.
    /// Its header and footer remain stationary while the thumb tracks the body.
    pub(crate) fn auto_height(
        id: &'static str,
        scroll: &ScrollHandle,
        color: impl Into<Hsla>,
        content: Stateful<Div>,
    ) -> Div {
        div()
            .relative()
            .min_h_0()
            .child(content.overflow_y_scroll().track_scroll(scroll))
            .child(Self::vertical(id, scroll, color))
    }

    pub(crate) fn vertical(
        id: &'static str,
        scroll: &ScrollHandle,
        color: impl Into<Hsla>,
    ) -> Self {
        Self {
            id,
            handle: scroll.clone(),
            axis: Axis::Vertical,
            color: color.into(),
            start: None,
        }
    }

    pub(crate) fn horizontal(
        id: &'static str,
        scroll: &ScrollHandle,
        color: impl Into<Hsla>,
    ) -> Self {
        Self {
            axis: Axis::Horizontal,
            ..Self::vertical(id, scroll, color)
        }
    }

    pub(crate) fn on_start(
        mut self,
        f: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.start = Some(Box::new(f));
        self
    }
}

impl RenderOnce for ScrollBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let drag = window.use_keyed_state(self.id, cx, |_, _| None::<f32>);
        let axis = self.axis;
        let cross = axis.invert();
        let handle = self.handle.clone();
        canvas(
            move |bounds, window, _| {
                let max = handle.max_offset();
                let track = Track::new(
                    bounds.size.along(axis).into(),
                    max.along(axis).into(),
                    handle.offset().along(axis).into(),
                    max.along(cross) > px(1.),
                )?;
                let origin = bounds
                    .origin
                    .apply_along(axis, |x| x + px(INSET))
                    .apply_along(cross, |x| x + bounds.size.along(cross) - px(RAIL));
                let size = bounds
                    .size
                    .apply_along(axis, |_| px(track.length))
                    .apply_along(cross, |_| px(RAIL));
                let hitbox = window.insert_hitbox(
                    Bounds::new(origin, size),
                    HitboxBehavior::BlockMouseExceptScroll,
                );
                Some((track, hitbox))
            },
            move |_, rail, window, cx| {
                let Some((track, hitbox)) = rail else { return };
                let hover = hitbox.is_hovered(window);
                let active = drag.read(cx).is_some();
                let width = if hover || active { 7. } else { 5. };
                let thumb = Bounds::new(
                    hitbox
                        .origin
                        .apply_along(axis, |x| x + px(track.start))
                        .apply_along(cross, |x| x + px((RAIL - width) * 0.5)),
                    hitbox
                        .size
                        .apply_along(axis, |_| px(track.thumb))
                        .apply_along(cross, |_| px(width)),
                );
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                window.paint_quad(
                    fill(
                        thumb,
                        self.color.opacity(if active {
                            0.9
                        } else if hover {
                            0.68
                        } else {
                            0.4
                        }),
                    )
                    .corner_radii(px(4.)),
                );
                let coordinate = move |pos: Point<Pixels>| {
                    f32::from(pos.along(axis) - hitbox.bounds.origin.along(axis))
                };
                let scroll = move |cursor, grab| {
                    let pos = self
                        .handle
                        .offset()
                        .apply_along(axis, |_| px(track.offset(cursor, grab)));
                    self.handle.set_offset(pos);
                };
                let hit = hitbox.id;
                let down = drag.clone();
                let handle = scroll.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    // A lost capture must not carry a drag into the next click.
                    if phase == DispatchPhase::Capture && down.read(cx).is_some() {
                        down.update(cx, |state, _| *state = None);
                        window.refresh();
                    }
                    if phase == DispatchPhase::Bubble
                        && e.button == MouseButton::Left
                        && hit.is_hovered(window)
                    {
                        if let Some(start) = &self.start {
                            start(e, window, cx);
                        }
                        let cursor = coordinate(e.position);
                        let grab = track.grab(cursor);
                        down.update(cx, |state, _| *state = Some(grab));
                        handle(cursor, grab);
                        window.prevent_default();
                        window.refresh();
                        cx.stop_propagation();
                    }
                });
                let moving = drag.clone();
                let handle = scroll.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    if let Some(grab) = *moving.read(cx) {
                        if e.pressed_button == Some(MouseButton::Left) {
                            handle(coordinate(e.position), grab);
                        } else {
                            moving.update(cx, |state, _| *state = None);
                        }
                        window.refresh();
                        cx.stop_propagation();
                    } else if hover != hit.is_hovered(window) {
                        window.refresh();
                    }
                });
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture
                        && e.button == MouseButton::Left
                        && let Some(grab) = *drag.read(cx)
                    {
                        scroll(coordinate(e.position), grab);
                        drag.update(cx, |state, _| *state = None);
                        window.refresh();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::Track;

    #[test]
    fn dragging_preserves_the_grab_point_and_reaches_both_edges() {
        assert!(Track::new(100., 0., 0., false).is_none());
        assert!(Track::new(30., 300., -80., true).is_none());
        for corner in [false, true] {
            let track = Track::new(400., 1200., -360., corner).unwrap();
            let cursor = track.start + 7.;
            let grab = track.grab(cursor);
            assert_eq!(grab, 7.);
            assert!((track.offset(cursor, grab) + 360.).abs() < 0.001);
            assert_eq!(track.offset(0., grab), 0.);
            assert_eq!(track.offset(400., grab), -1200.);
            assert_eq!(track.grab(0.), track.thumb * 0.5);
        }
    }
}
