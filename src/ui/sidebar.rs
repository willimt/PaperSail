use super::{Colors, Reader, search::RESULTS_WIDTH};
use gpui::{prelude::*, *};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SidebarState {
    open: bool,
    manual: bool,
    width: Option<u16>,
}

pub(super) struct WorkspaceSidebar {
    state: Cell<SidebarState>,
}

impl WorkspaceSidebar {
    pub(super) fn new(open: bool) -> Self {
        Self {
            state: Cell::new(SidebarState {
                open,
                manual: false,
                width: None,
            }),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.state.get().open
    }

    pub(super) fn is_manual(&self) -> bool {
        self.state.get().manual
    }

    pub(super) fn width(&self) -> Option<u16> {
        self.state.get().width
    }

    pub(super) fn set_open(&self, open: bool) {
        let mut state = self.state.get();
        state.open = open;
        self.state.set(state);
    }

    pub(super) fn set_open_manual(&self, open: bool) {
        let mut state = self.state.get();
        state.open = open;
        state.manual = true;
        self.state.set(state);
    }

    pub(super) fn mark_manual(&self) {
        let mut state = self.state.get();
        state.manual = true;
        self.state.set(state);
    }

    pub(super) fn set_width(&self, width: Option<u16>) {
        let mut state = self.state.get();
        state.width = width;
        self.state.set(state);
    }
}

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

#[derive(Clone, Copy)]
struct SidebarView {
    focus_mode: bool,
    count: usize,
    results_open: bool,
    window_width: f32,
    sidebar_width: f32,
    split: bool,
}

fn sidebar_visible_for(state: SidebarState, view: SidebarView) -> bool {
    if view.focus_mode || view.count == 0 {
        return false;
    }
    // Only collapse an automatically opened navigation sidebar. Leave manual navigation alone.
    if view.results_open {
        return true;
    }
    if !state.open || state.manual {
        return state.open;
    }
    auto_sidebar_fits(view.window_width, view.sidebar_width, view.split)
}

impl Reader {
    pub(super) fn sidebar_open(&self) -> bool {
        self.workspace_sidebar.is_open()
    }

    pub(super) fn dismiss_overlay_sidebar(&self, window: &Window) {
        if window.viewport_size().width < px(820.) && self.workspace_sidebar.is_manual() {
            self.workspace_sidebar.set_open(false);
        }
    }

    pub(super) fn sidebar_visible(&self, window: &Window) -> bool {
        sidebar_visible_for(
            self.workspace_sidebar.state.get(),
            SidebarView {
                focus_mode: self.focus_mode,
                count: self.count,
                results_open: self.search.results_open,
                window_width: f32::from(window.viewport_size().width),
                sidebar_width: self.sidebar_width(window),
                split: self.reference.is_some() || self.split.is_some(),
            },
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
                .workspace_sidebar
                .width()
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
                    if manual_navigation_after_resize(
                        r.workspace_sidebar.is_manual(),
                        r.search.results_open,
                    ) {
                        r.workspace_sidebar.mark_manual();
                    }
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
                self.workspace_sidebar.set_width(Some(width as u16));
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

    #[test]
    fn sidebar_visibility_does_not_depend_on_outline_and_respects_manual_and_fit() {
        use super::{SidebarState, SidebarView, sidebar_visible_for};

        let state = |open, manual| SidebarState {
            open,
            manual,
            width: None,
        };
        let view =
            |focus_mode, count, results_open, window_width, sidebar_width, split| SidebarView {
                focus_mode,
                count,
                results_open,
                window_width,
                sidebar_width,
                split,
            };

        // Focus mode and empty documents always hide the sidebar.
        assert!(!sidebar_visible_for(
            state(true, true),
            view(true, 10, true, 1280., 224., false)
        ));
        assert!(!sidebar_visible_for(
            state(true, true),
            view(false, 0, true, 1280., 224., false)
        ));

        // Search results always keep the sidebar visible when a document is open.
        assert!(sidebar_visible_for(
            state(false, true),
            view(false, 10, true, 640., 224., false)
        ));

        // Closed state stays closed regardless of viewport width or manual flag.
        assert!(!sidebar_visible_for(
            state(false, false),
            view(false, 10, false, 1280., 224., false)
        ));
        assert!(!sidebar_visible_for(
            state(false, true),
            view(false, 10, false, 1280., 224., false)
        ));

        // Manual open overrides narrow and split auto-collapse rules.
        assert!(sidebar_visible_for(
            state(true, true),
            view(false, 10, false, 640., 224., false)
        ));
        assert!(sidebar_visible_for(
            state(true, true),
            view(false, 10, false, 840., 224., true)
        ));

        // Automatic open depends only on viewport fit (not outline presence).
        assert!(sidebar_visible_for(
            state(true, false),
            view(false, 10, false, 1280., 224., false)
        ));
        assert!(!sidebar_visible_for(
            state(true, false),
            view(false, 10, false, 800., 224., false)
        ));
        assert!(!sidebar_visible_for(
            state(true, false),
            view(false, 10, false, 840., 224., true)
        ));
        assert!(sidebar_visible_for(
            state(true, false),
            view(false, 10, false, 944., 224., true)
        ));
    }

    #[test]
    fn workspace_sidebar_shares_open_manual_and_width_across_tabs() {
        use super::WorkspaceSidebar;
        use std::rc::Rc;

        let tab_a = Rc::new(WorkspaceSidebar::new(true));
        let tab_b = tab_a.clone();
        assert!(tab_b.is_open());
        assert!(!tab_b.is_manual());
        assert_eq!(tab_b.width(), None);

        tab_a.set_open_manual(false);
        assert!(!tab_b.is_open());
        assert!(tab_b.is_manual());

        tab_b.set_open(true);
        assert!(tab_a.is_open());
        assert!(tab_a.is_manual());

        let auto_tab_a = Rc::new(WorkspaceSidebar::new(true));
        let auto_tab_b = auto_tab_a.clone();
        auto_tab_a.mark_manual();
        assert!(auto_tab_b.is_manual());

        auto_tab_b.set_width(Some(312));
        assert_eq!(auto_tab_a.width(), Some(312));
    }
}
