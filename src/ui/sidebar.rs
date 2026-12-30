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

const NAVIGATION_MIN: f32 = 216.;
const TRANSLATION_MIN: f32 = 260.;
const TRANSLATION_MAX: f32 = 560.;

// Allocate both sidebars from the same space, leaving the document (or pair
// of documents) usable. Only a divider drag changes the user's saved widths.
#[derive(Clone, Copy)]
pub(super) struct SidebarSpace {
    window: f32,
    available: f32,
    translation: bool,
}

impl SidebarSpace {
    fn new(window: f32, split: bool, translation: bool) -> Self {
        Self {
            window,
            available: window - if split { 560. } else { 320. },
            translation: translation && window >= 720.,
        }
    }

    fn navigation_width(self, desired: f32) -> f32 {
        let maximum = if overlays_document(self.window) {
            self.window - 72.
        } else if self.translation && self.available >= NAVIGATION_MIN + TRANSLATION_MIN {
            // Even a fully extended divider must leave room for the other panel.
            self.available - TRANSLATION_MIN
        } else {
            self.available
        }
        .max(1.);
        desired.clamp(NAVIGATION_MIN.min(maximum), maximum)
    }

    pub(super) fn translation_width(self, docked_navigation: f32, desired: f32) -> Option<f32> {
        let maximum = (self.available - docked_navigation).min(TRANSLATION_MAX);
        (self.translation && maximum >= TRANSLATION_MIN)
            .then(|| desired.clamp(TRANSLATION_MIN, maximum))
    }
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
    capturing: bool,
    count: usize,
    results_open: bool,
    window_width: f32,
    sidebar_width: f32,
    split: bool,
}

fn sidebar_visible_for(state: SidebarState, view: SidebarView) -> bool {
    // Resizing can turn a docked panel into an overlay mid-capture. Hide
    // it without changing the workspace preference or the selected region.
    if view.focus_mode
        || view.count == 0
        || (view.capturing && overlays_document(view.window_width))
    {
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
                capturing: self.snapshot.is_some(),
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

    pub(super) fn sidebar_space(&self, window: &Window) -> SidebarSpace {
        SidebarSpace::new(
            f32::from(window.viewport_size().width),
            self.reference.is_some() || self.split.is_some(),
            self.translation_sidebar_open(),
        )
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
        self.sidebar_space(window).navigation_width(desired)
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
        let space = self.sidebar_space(window);
        let Some(drag) = self.sidebar_drag.as_mut() else {
            return;
        };
        let width = space
            .navigation_width(f32::from(pointer_x) - drag.pointer_offset)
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
    use super::SidebarSpace;

    fn bounded_width(desired: f32, window_width: f32, split: bool) -> f32 {
        SidebarSpace::new(window_width, split, false).navigation_width(desired)
    }

    #[test]
    fn navigation_and_translation_share_the_remaining_space_at_both_breakpoints() {
        // Layout widths are temporary. Each resize starts with the saved values.
        let fit = |window, split, translation| {
            let space = SidebarSpace::new(window, split, translation);
            let left = if super::overlays_document(window) {
                0.
            } else {
                space.navigation_width(520.)
            };
            let right = space.translation_width(left, 340.).unwrap_or_default();
            (left, right, window - left - right)
        };
        assert_eq!(fit(719., false, true), (0., 0., 719.));
        assert_eq!(fit(720., false, true), (0., 340., 380.));
        assert_eq!(fit(819., false, true), (0., 340., 479.));
        assert_eq!(fit(820., false, true), (240., 260., 320.));
        assert_eq!(fit(840., false, true), (260., 260., 320.));
        assert_eq!(fit(840., false, false), (520., 0., 320.));
        assert_eq!(fit(819., true, true), (0., 0., 819.));
        assert_eq!(fit(820., true, true), (260., 0., 560.));
        assert_eq!(fit(840., true, true), (280., 0., 560.));
        assert_eq!(fit(1035., true, true), (475., 0., 560.));
        assert_eq!(fit(1036., true, true), (216., 260., 560.));
        assert_eq!(fit(1440., true, true), (520., 340., 580.));
        // Collapsing navigation makes room for translation beside the pair.
        let split = SidebarSpace::new(820., true, true);
        assert_eq!(split.translation_width(0., 340.), Some(260.));
    }

    #[test]
    fn divider_drags_leave_both_reading_panes_accessible() {
        for window in (550..=1750).map(|width| width as f32) {
            for split in [false, true] {
                let space = SidebarSpace::new(window, split, true);
                for desired in [0., super::default_navigation_width(26.26), 520., 2000.] {
                    let width = space.navigation_width(desired);
                    assert!(width >= super::NAVIGATION_MIN);
                    let nav = if super::overlays_document(window) {
                        0.
                    } else {
                        width
                    };
                    for requested in [0., 340., 2000.] {
                        let right = space.translation_width(nav, requested);
                        if let Some(px) = right {
                            assert!(
                                (super::TRANSLATION_MIN..=super::TRANSLATION_MAX).contains(&px)
                            );
                        }
                        let available = window - nav - right.unwrap_or_default();
                        let minimum: f32 = if split { 560. } else { 320. };
                        assert!(available >= minimum.min(window));
                    }
                }
            }
        }
    }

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
                capturing: false,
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

        // A narrow window must not cover the active capture after a resize.
        let manual = state(true, true);
        for width in [719., 720., 819., 820., 840.] {
            let mut active = view(false, 10, false, width, 520., false);
            active.capturing = true;
            assert_eq!(sidebar_visible_for(manual, active), width >= 820.);
            active.capturing = false;
            assert!(sidebar_visible_for(manual, active));
        }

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
