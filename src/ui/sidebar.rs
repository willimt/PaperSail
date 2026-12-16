use super::{Colors, Reader, search::RESULTS_WIDTH};
use gpui::{prelude::*, *};

pub(super) struct Resize {
    initial_width: f32,
    pointer_offset: f32,
    width: f32,
}

fn bounded_width(desired: f32, window_width: f32, split: bool) -> f32 {
    // Keep part of the document accessible even when the sidebar floats over it.
    let document_space = if window_width < 820. {
        72.
    } else if split {
        560.
    } else {
        320.
    };
    let maximum = (window_width - document_space).max(1.);
    desired.clamp(216_f32.min(maximum), maximum)
}

fn auto_sidebar_fits(width: f32, sidebar: f32, split: bool) -> bool {
    width >= 820. && (!split || width - sidebar >= 720.)
}

fn manual_navigation_after_resize(manual: bool, results_open: bool) -> bool {
    // Results borrow the divider but must leave the underlying navigation state alone.
    manual || !results_open
}

impl Reader {
    pub(super) fn sidebar_visible(&self, window: &Window) -> bool {
        if self.focus_mode || self.count == 0 {
            return false;
        }
        // Only collapse an automatically opened outline. Leave manual navigation alone.
        if self.search.results_open {
            return true;
        }
        if !self.pages_open || self.sidebar_manual {
            return self.pages_open;
        }
        self.outline.loaded()
            && !self.outline.empty_outline()
            && auto_sidebar_fits(
                f32::from(window.viewport_size().width),
                self.sidebar_width(window),
                self.reference.is_some() || self.split.is_some(),
            )
    }

    pub(super) fn docked_sidebar_width(&self, window: &Window) -> f32 {
        if window.viewport_size().width >= px(820.) && self.sidebar_visible(window) {
            self.sidebar_width(window)
        } else {
            0.
        }
    }

    pub(super) fn sidebar_width(&self, window: &Window) -> f32 {
        let desired = self
            .sidebar_drag
            .as_ref()
            .map(|drag| drag.width)
            .or(self
                .workspace_sidebar_width
                .get()
                .or(self.prefs.sidebar_width)
                .map(f32::from))
            .unwrap_or(if self.search.results_open {
                RESULTS_WIDTH
            } else {
                224.
            });
        bounded_width(
            desired,
            f32::from(window.viewport_size().width),
            self.reference.is_some() || self.split.is_some(),
        )
    }

    pub(super) fn sidebar_divider(
        &self,
        c: Colors,
        width: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("sidebar-divider")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(width - 4.))
            .w(px(8.))
            .occlude()
            .cursor(CursorStyle::ResizeLeftRight)
            .group("sidebar-divider")
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(2.))
                    .h_full()
                    .when(self.sidebar_drag.is_some(), |d| d.bg(c.accent))
                    .group_hover("sidebar-divider", |d| d.bg(c.accent)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |r, e: &MouseDownEvent, w, cx| {
                    r.cancel_page_interaction();
                    r.sidebar_manual =
                        manual_navigation_after_resize(r.sidebar_manual, r.search.results_open);
                    r.sidebar_drag = Some(Resize {
                        initial_width: width,
                        pointer_offset: f32::from(e.position.x) - width,
                        width,
                    });
                    w.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    pub(super) fn resize_sidebar(
        &mut self,
        pointer_x: Pixels,
        window: &Window,
        finished: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.sidebar_drag.as_mut() else {
            return;
        };
        let width = bounded_width(
            f32::from(pointer_x) - drag.pointer_offset,
            f32::from(window.viewport_size().width),
            self.reference.is_some() || self.split.is_some(),
        )
        .round();
        if finished {
            let changed = width != drag.initial_width.round();
            self.sidebar_drag = None;
            if changed {
                self.workspace_sidebar_width.set(Some(width as u16));
                self.set_preference(cx, |p| p.sidebar_width = Some(width as u16));
            }
            cx.notify();
        } else if drag.width != width {
            drag.width = width;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::bounded_width;

    #[test]
    fn resizing_search_results_preserves_navigation_preference() {
        for manual in [false, true] {
            assert_eq!(super::manual_navigation_after_resize(manual, true), manual);
            assert!(super::manual_navigation_after_resize(manual, false));
        }
    }

    #[test]
    fn wide_sidebar_leaves_room_for_document_and_overlay_can_be_dismissed() {
        assert_eq!(bounded_width(411., 1080., false), 411.);
        assert_eq!(bounded_width(10., 1080., false), 216.);
        assert_eq!(bounded_width(800., 820., false), 500.);
        assert_eq!(bounded_width(800., 550., false), 478.);
        assert_eq!(bounded_width(800., 1280., false), 800.);
        assert_eq!(bounded_width(800., 820., true), 260.);
    }

    #[test]
    fn automatic_outline_leaves_room_for_both_panes() {
        assert!(!super::auto_sidebar_fits(819., 224., false));
        assert!(super::auto_sidebar_fits(840., 224., false));
        assert!(!super::auto_sidebar_fits(840., 224., true));
        assert!(super::auto_sidebar_fits(944., 224., true));
        assert!(!super::auto_sidebar_fits(1080., 380., true));
    }
}
