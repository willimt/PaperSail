use super::*;
mod overlay;
pub(crate) use overlay::ScrollBar;

const RAIL_WIDTH: f32 = 14.;
const TRACK_INSET: f32 = 4.;
const MIN_THUMB: f32 = 28.;

#[derive(Clone, Copy)]
pub(super) struct Drag {
    track_top: f32,
    track_height: f32,
    thumb_height: f32,
    grab_offset: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    thumb_top: f32,
    thumb_height: f32,
}

fn compute_metrics(progress: f32, visible_ratio: f32, track_height: f32) -> Metrics {
    let track_height = if track_height.is_finite() {
        track_height.max(1.)
    } else {
        1.
    };
    let progress = if progress.is_finite() {
        progress.clamp(0., 1.)
    } else {
        0.
    };
    let ratio = if visible_ratio.is_finite() {
        visible_ratio.clamp(0., 1.)
    } else {
        1.
    };
    let thumb_height = (track_height * ratio).clamp(MIN_THUMB.min(track_height), track_height);
    let travel = (track_height - thumb_height).max(0.);
    Metrics {
        thumb_top: progress * travel,
        thumb_height,
    }
}

fn progress_from_cursor(
    local_y: f32,
    grab_offset: f32,
    track_height: f32,
    thumb_height: f32,
) -> f32 {
    let travel = track_height - thumb_height;
    if !travel.is_finite() || travel <= 0. {
        return 0.;
    }
    let y = if local_y.is_finite() { local_y } else { 0. };
    ((y - grab_offset) / travel).clamp(0., 1.)
}

impl Reader {
    fn scrollbar_state(&self) -> Option<(f32, f32)> {
        if self.count == 0 || self.opening {
            return None;
        }
        let max_scroll = (self.layout.height - self.viewport_height).max(0.);
        if self.view_mode == viewport::ViewMode::Single && max_scroll <= 1. && self.count > 1 {
            let progress = self.page as f32 / (self.count - 1) as f32;
            let visible_ratio = 1. / self.count as f32;
            return Some((progress, visible_ratio));
        }
        if max_scroll <= 1. || self.layout.height <= 0. {
            return None;
        }
        let y = (-f32::from(self.scroll.offset().y)).clamp(0., max_scroll);
        let progress = y / max_scroll;
        let visible_ratio = (self.viewport_height / self.layout.height).clamp(0., 1.);
        Some((progress, visible_ratio))
    }

    fn apply_scrollbar_progress(&mut self, progress: f32, cx: &mut Context<Self>) {
        let progress = progress.clamp(0., 1.);
        let max_scroll = (self.layout.height - self.viewport_height).max(0.);
        if self.view_mode == viewport::ViewMode::Single && max_scroll <= 1. && self.count > 1 {
            let target =
                ((progress * (self.count - 1) as f32).round() as usize).min(self.count - 1);
            if target != self.page {
                self.page = target;
                self.navigation_target = Some(target);
                self.pending_position = None;
                self.outline.clicked = None;
                self.pages_scroll
                    .scroll_to_item(target, ScrollStrategy::Center);
                let offset = self.scroll.offset();
                self.scroll.set_offset(point(offset.x, px(0.)));
                cx.notify();
            }
            return;
        }
        if max_scroll > 0. {
            let offset = self.scroll.offset();
            self.scroll
                .set_offset(point(offset.x, px(-(progress * max_scroll))));
            self.navigation_target = None;
            self.outline.clicked = None;
            self.pending_position = None;
            cx.notify();
        }
    }

    pub(super) fn drag_scrollbar(
        &mut self,
        pointer_y: Pixels,
        finished: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.scrollbar_drag else {
            return;
        };
        let local_y = f32::from(pointer_y) - drag.track_top;
        let progress = progress_from_cursor(
            local_y,
            drag.grab_offset,
            drag.track_height,
            drag.thumb_height,
        );
        self.apply_scrollbar_progress(progress, cx);
        if finished {
            self.scrollbar_drag = None;
            cx.notify();
        }
    }

    pub(super) fn document_scrollbar(
        &self,
        c: Colors,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (progress, visible_ratio) = self.scrollbar_state()?;
        let track_height = (self.viewport_height - 2. * TRACK_INSET).max(1.);
        let metrics = compute_metrics(progress, visible_ratio, track_height);
        let dragging = self.scrollbar_drag.is_some();
        let indicator_top = (metrics.thumb_top + metrics.thumb_height * 0.5 - 12.)
            .clamp(0., (track_height - 24.).max(0.));

        let thumb = div()
            .absolute()
            .top(px(metrics.thumb_top))
            .right(px(3.))
            .h(px(metrics.thumb_height))
            .w(px(if dragging { 8. } else { 6. }))
            .rounded_full()
            .bg(if dragging {
                c.accent.opacity(0.85)
            } else {
                c.muted.opacity(0.38)
            })
            .group_hover("doc-scrollbar", move |d| {
                if dragging {
                    d
                } else {
                    d.w(px(8.)).bg(c.muted.opacity(0.62))
                }
            });

        let track = div()
            .relative()
            .size_full()
            .child(thumb)
            .when(dragging, |d| {
                d.child(
                    c.tooltip()
                        .absolute()
                        .top(px(indicator_top))
                        .right(px(RAIL_WIDTH + 6.))
                        .whitespace_nowrap()
                        .child(format!("{} / {}", self.page + 1, self.count)),
                )
            });

        Some(
            div()
                .id("document-scrollbar")
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(RAIL_WIDTH))
                .py(px(TRACK_INSET))
                .occlude()
                .cursor_pointer()
                .group("doc-scrollbar")
                .when(dragging, |d| d.bg(c.muted.opacity(0.08)))
                .hover(move |d| d.bg(c.muted.opacity(0.08)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |r, e: &MouseDownEvent, w, cx| {
                        r.cancel_page_interaction();
                        let Some((progress, visible_ratio)) = r.scrollbar_state() else {
                            return;
                        };
                        let bounds = r.scroll.bounds();
                        let track_top = f32::from(bounds.top()) + TRACK_INSET;
                        let track_height =
                            (f32::from(bounds.size.height) - 2. * TRACK_INSET).max(1.);
                        let metrics = compute_metrics(progress, visible_ratio, track_height);
                        let local_y = f32::from(e.position.y) - track_top;
                        let on_thumb = local_y >= metrics.thumb_top
                            && local_y <= metrics.thumb_top + metrics.thumb_height;
                        let grab_offset = if on_thumb {
                            local_y - metrics.thumb_top
                        } else {
                            let half = metrics.thumb_height * 0.5;
                            let p = progress_from_cursor(
                                local_y,
                                half,
                                track_height,
                                metrics.thumb_height,
                            );
                            r.apply_scrollbar_progress(p, cx);
                            half
                        };
                        r.scrollbar_drag = Some(Drag {
                            track_top,
                            track_height,
                            thumb_height: metrics.thumb_height,
                            grab_offset,
                        });
                        w.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .child(track),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{MIN_THUMB, compute_metrics, progress_from_cursor};

    #[test]
    fn compute_metrics_clamps_thumb_and_handles_non_finite_inputs() {
        let tiny = compute_metrics(0.5, 0.001, 400.);
        assert_eq!(tiny.thumb_height, MIN_THUMB);
        assert!((tiny.thumb_top - (400. - MIN_THUMB) * 0.5).abs() < 1e-4);

        let short_track = compute_metrics(1.5, 0.5, 18.);
        assert_eq!(short_track.thumb_height, 18.);
        assert_eq!(short_track.thumb_top, 0.);

        let bad = compute_metrics(f32::NAN, f32::INFINITY, 200.);
        assert_eq!(bad.thumb_top, 0.);
        assert_eq!(bad.thumb_height, 200.);
    }

    #[test]
    fn progress_from_cursor_tracks_grab_offset_within_travel_range() {
        // Track height 228, thumb height 28 -> travel = 200.
        assert_eq!(progress_from_cursor(14., 14., 228., 28.), 0.);
        assert!((progress_from_cursor(114., 14., 228., 28.) - 0.5).abs() < 1e-5);
        assert_eq!(progress_from_cursor(500., 14., 228., 28.), 1.);
        assert_eq!(progress_from_cursor(10., 0., 28., 28.), 0.);
    }
}
