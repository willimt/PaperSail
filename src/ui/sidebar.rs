use super::{Colors, Reader, search::RESULTS_WIDTH};
use gpui::{prelude::*, *};
use std::cell::Cell;

pub(super) fn overlays_document(window_width: f32) -> bool {
    window_width < 820.
}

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

    fn dismiss_overlay(&self, width: f32) -> bool {
        if overlays_document(width) && self.is_manual() && self.is_open() {
            self.set_open(false);
            return true;
        }
        false
    }

    fn reveal_result(&self, width: f32, results_open: &mut bool) -> bool {
        // Closing results alone could expose a second overlay (manual navigation).
        // An automatic sidebar can remain open for the next wide layout.
        let closed_navigation = self.dismiss_overlay(width);
        if overlays_document(width) && *results_open {
            *results_open = false;
            return true;
        }
        closed_navigation
    }
}

pub(super) struct Resize {
    initial_width: f32,
    pointer_offset: f32,
    width: f32,
}

fn bounded_width(desired: f32, window_width: f32, split: bool) -> f32 {
    // Keep part of the document accessible even when the sidebar floats over it.
    let document_space = if overlays_document(window_width) {
        72.
    } else if split {
        560.
    } else {
        320.
    };
    let maximum = (window_width - document_space).max(1.);
    desired.clamp(216_f32.min(maximum), maximum)
}

fn default_navigation_width(rem: f32) -> f32 {
    // Keep roughly the same amount of a chapter title visible at larger
    // text sizes. Explicit widths and split-view limits still take priority.
    (rem * 13.5).round().clamp(224., 360.)
}

fn auto_sidebar_fits(width: f32, sidebar: f32, split: bool) -> bool {
    !overlays_document(width) && (!split || width - sidebar >= 720.)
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
        self.workspace_sidebar
            .dismiss_overlay(f32::from(window.viewport_size().width));
    }

    pub(super) fn finish_sidebar_jump(&self, window: &mut Window) {
        if overlays_document(f32::from(window.viewport_size().width)) {
            self.dismiss_overlay_sidebar(window);
            window.focus(&self.focus);
        }
    }

    pub(super) fn dismiss_search_overlay(&mut self, window: &Window) -> bool {
        self.workspace_sidebar.reveal_result(
            f32::from(window.viewport_size().width),
            &mut self.search.results_open,
        )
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
        if !overlays_document(f32::from(window.viewport_size().width))
            && self.sidebar_visible(window)
        {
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
                default_navigation_width(f32::from(window.rem_size()))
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
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w_full()
                            .h(px(32.))
                            .rounded_full()
                            .bg(c.muted.opacity(0.45)),
                    )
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
    fn default_navigation_width_follows_the_font_and_respects_split_limits() {
        use super::default_navigation_width as width;
        assert_eq!(width(16.), 224.);
        assert_eq!(width(22.), 297.);
        assert_eq!(width(28.), 360.);
        assert_eq!(bounded_width(width(26.), 820., true), 260.);
    }

    #[test]
    fn jumping_to_a_result_reveals_only_overlaid_panes_and_preserves_automatic_navigation() {
        for (width, overlay) in [(550., true), (819.5, true), (820., false), (1200., false)] {
            for manual in [false, true] {
                let sidebar = super::WorkspaceSidebar::new(true);
                if manual {
                    sidebar.set_open_manual(true);
                }
                sidebar.set_width(Some(311));
                let mut results_open = true;
                assert_eq!(sidebar.reveal_result(width, &mut results_open), overlay);
                assert_eq!(results_open, !overlay);
                assert_eq!(sidebar.is_open(), !(manual && overlay));
                assert_eq!(sidebar.is_manual(), manual);
                assert_eq!(sidebar.width(), Some(311));
                // The next jump must not move focus again.
                assert!(!sidebar.reveal_result(width, &mut results_open));
            }
        }
    }

    #[test]
    fn search_reports_only_the_navigation_overlay_it_actually_closes() {
        let sidebar = super::WorkspaceSidebar::new(true);
        let mut results_open = false;
        // Automatic navigation is already hidden below the breakpoint.
        assert!(!sidebar.reveal_result(550., &mut results_open));
        sidebar.set_open_manual(true);
        assert!(!sidebar.reveal_result(820., &mut results_open));
        assert!(sidebar.is_open());
        assert!(sidebar.reveal_result(819., &mut results_open));
        assert!(!sidebar.is_open());
        assert!(!sidebar.reveal_result(819., &mut results_open));
    }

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
