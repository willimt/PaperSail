use super::*;
use std::ops::Range;
use std::time::{Duration, Instant};

pub(super) struct DraggedTab {
    pub(super) id: EntityId,
    // Capture eligibility when the drag actually starts. The drop handler
    // checks again in case a document has closed or started reloading.
    pub(super) can_split: Cell<bool>,
}

pub(super) struct Preview {
    name: SharedString,
    font: SharedString,
    colors: Colors,
    offset: Point<Pixels>,
    can_split: bool,
}

impl Preview {
    fn width(w: &Window) -> Pixels {
        (w.rem_size() * 16.)
            .clamp(px(246.), px(426.))
            .min(w.viewport_size().width)
    }

    pub(super) fn new(
        name: &str,
        font: &Font,
        colors: Colors,
        offset: Point<Pixels>,
        can_split: bool,
        w: &Window,
    ) -> Self {
        let size = w.rem_size() * (13. / 16.);
        let available = Self::width(w) - w.rem_size() - px(4.);
        let name = tab_label(name, f32::from(available), |s| text_width(w, font, size, s));
        Self {
            name,
            font: font.family.clone(),
            colors,
            offset,
            can_split,
        }
    }
}

impl Render for Preview {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        // GPUI positions the preview at the original grab point. Keep the tab
        // strip and the insertion line visible, including at the window edges.
        let width = Self::width(w);
        let x = w.mouse_position().x;
        let left = (x - width * 0.5).clamp(px(0.), w.viewport_size().width - width);
        let room_below = w.viewport_size().height - w.mouse_position().y;
        let height = w.rem_size() * 4.25;
        let offset = if room_below < height + px(BAR_HEIGHT) {
            -height - px(8.)
        } else {
            px(BAR_HEIGHT)
        };
        c.popup()
            .relative()
            .left(self.offset.x + left - x)
            .top(self.offset.y + offset)
            .w(width)
            .p_2()
            .shadow_md()
            .font_family(self.font.clone())
            .text_color(c.ink)
            .child(
                div()
                    .text_size(rems(13. / 16.))
                    .truncate()
                    .child(self.name.clone()),
            )
            .child(
                div()
                    .text_size(rems(11. / 16.))
                    .text_color(c.muted)
                    .child(if self.can_split {
                        tr("拖到标签栏排序，拖到正文分栏")
                    } else {
                        tr("拖到标签栏排序，Esc 取消")
                    }),
            )
    }
}

#[derive(Clone, Copy)]
pub(super) enum DropSite {
    Before(EntityId),
    After(EntityId),
    BeforeGroup(EntityId),
    End,
}

// Slots describe gaps in the strip before removing the dragged tab.
fn destination(from: usize, slot: usize) -> usize {
    slot - usize::from(from < slot)
}

// Keyboard moves never change group membership. An ungrouped tab steps
// over an adjacent group as one unit, even if its members are visible.
fn keyboard_slot(groups: &[Option<&TabGroup>], from: usize, back: bool) -> Option<usize> {
    let current = *groups.get(from)?;
    let neighbor = if back { from.checked_sub(1)? } else { from + 1 };
    let adjacent = *groups.get(neighbor)?;
    if current.is_some() && current != adjacent {
        return None;
    }
    let mut slot = if back { neighbor } else { neighbor + 1 };
    if current.is_none() && adjacent.is_some() {
        if back {
            while slot > 0 && groups[slot - 1] == adjacent {
                slot -= 1;
            }
        } else {
            while groups.get(slot) == Some(&adjacent) {
                slot += 1;
            }
        }
    }
    Some(slot)
}

// Resolve both ends against the current strip. A background open may have
// failed (and removed a tab) between grabbing the tab and releasing it.
fn resolve_drop<'a>(
    tabs: &[(EntityId, Option<&'a TabGroup>)],
    id: EntityId,
    site: DropSite,
) -> Option<(usize, usize, Option<&'a TabGroup>)> {
    let index = |target| tabs.iter().position(|(key, _)| *key == target);
    let from = index(id)?;
    let (slot, group) = match site {
        DropSite::Before(target) | DropSite::After(target) => {
            let i = index(target)?;
            if i == from {
                return None;
            }
            (
                i + usize::from(matches!(site, DropSite::After(_))),
                tabs[i].1,
            )
        }
        DropSite::BeforeGroup(target) => {
            let group = tabs[index(target)?].1?;
            let start = tabs.iter().position(|(_, g)| *g == Some(group))?;
            (start, None)
        }
        DropSite::End => (tabs.len(), None),
    };
    Some((from, slot, group))
}

impl Workspace {
    fn move_slot(&self, back: bool) -> Option<usize> {
        if self.confirming_close || self.tabs.len() < 2 {
            return None;
        }
        let groups: Vec<_> = self.tabs.iter().map(|t| t.group.as_ref()).collect();
        keyboard_slot(&groups, self.active, back)
    }

    pub(in crate::ui) fn can_move_tab(&self, back: bool) -> bool {
        self.move_slot(back).is_some()
    }

    pub(super) fn move_active_tab(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(slot) = self.move_slot(back) else {
            return;
        };
        // Reveal the new position if the active tab was inside a folded group.
        let mut group = self.tabs[self.active].group.clone();
        if group.as_ref().is_some_and(|g| g.collapsed) {
            for tab in &mut self.tabs {
                if tab.group == group
                    && let Some(g) = tab.group.as_mut()
                {
                    g.collapsed = false;
                }
            }
            group = self.tabs[self.active].group.clone();
        }
        self.place_tab(self.active, slot, group, cx);
    }

    pub(super) fn place_tab(
        &mut self,
        from: usize,
        slot: usize,
        group: Option<TabGroup>,
        cx: &mut Context<Self>,
    ) {
        let to = destination(from, slot);
        if self.confirming_close || (from == to && self.tabs[from].group == group) {
            return;
        }
        // Move the live reader, retaining the current document, split and drafts.
        let active = self.current().entity_id();
        let mut tab = self.tabs.remove(from);
        tab.group = group;
        self.tabs.insert(to, tab);
        self.active = self
            .tabs
            .iter()
            .position(|t| t.reader.entity_id() == active)
            .expect("moving a tab retains the active reader");
        self.save_tabs(cx);
        cx.notify();
    }

    fn drop_tab(&mut self, id: EntityId, site: DropSite, cx: &mut Context<Self>) {
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .map(|t| (t.reader.entity_id(), t.group.as_ref()))
            .collect();
        if let Some((from, slot, group)) = resolve_drop(&tabs, id, site) {
            self.place_tab(from, slot, group.cloned(), cx);
        }
    }
}

pub(super) fn drop_zone(
    d: Div,
    owner: &WeakEntity<Workspace>,
    site: DropSite,
    marker: Hsla,
) -> Div {
    let owner = owner.clone();
    d.on_drop(move |drag: &DraggedTab, _, cx| {
        let _ = owner.update(cx, |ws, cx| ws.drop_tab(drag.id, site, cx));
    })
    .drag_over::<DraggedTab>(move |s, drag, _, _| match site {
        DropSite::Before(id) | DropSite::After(id) if id == drag.id => s,
        DropSite::After(_) => s.bg(marker.opacity(0.10)).border_r_2().border_color(marker),
        DropSite::Before(_) => s.bg(marker.opacity(0.10)).border_l_2().border_color(marker),
        DropSite::End => s.bg(marker.opacity(0.14)).border_l_2().border_color(marker),
        _ => s.border_l_2().border_color(marker),
    })
}

pub(super) fn tab_zones(
    owner: &WeakEntity<Workspace>,
    target: EntityId,
    marker: Hsla,
    from: Option<usize>,
    index: usize,
) -> Div {
    // A center-to-center drag should move the tab past its neighbor in either
    // direction. The outer halves still allow exact placement on either side.
    let split = match from {
        Some(i) if i < index => 0.42,
        Some(i) if i > index => 0.58,
        _ => 0.5,
    };
    div()
        .absolute()
        .inset_0()
        .flex()
        .child(drop_zone(
            div().h_full().w(relative(split)),
            owner,
            DropSite::Before(target),
            marker,
        ))
        .child(drop_zone(
            div().h_full().flex_1(),
            owner,
            DropSite::After(target),
            marker,
        ))
}

// A drag may reveal hidden tabs without activating any of them. This transient
// range is discarded on mouse-up or Escape, even for a drop outside the strip.
#[derive(Default)]
pub(super) struct DragState {
    pub(super) source: Option<EntityId>,
    edge: Option<(bool, usize)>,
    hover: Option<(bool, Bounds<Pixels>, Instant)>,
}

impl DragState {
    pub(super) fn begin(&mut self, id: EntityId) {
        *self = Self {
            source: Some(id),
            ..Default::default()
        };
    }

    pub(super) fn hover_arrow(&mut self, back: bool, bounds: Bounds<Pixels>) {
        if self
            .hover
            .is_none_or(|(was, rect, _)| was != back || rect != bounds)
        {
            self.hover = Some((back, bounds, Instant::now()));
        }
    }

    pub(super) fn visible(
        &mut self,
        widths: &[f32],
        range: Range<usize>,
        budget: f32,
        w: &Window,
    ) -> Range<usize> {
        let range = self.advance(widths, range, budget, w.mouse_position(), Instant::now());
        if self.hover.is_some() {
            w.request_animation_frame();
        }
        range
    }

    fn advance(
        &mut self,
        widths: &[f32],
        mut range: Range<usize>,
        budget: f32,
        pointer: Point<Pixels>,
        now: Instant,
    ) -> Range<usize> {
        if let Some((back, edge)) = self.edge {
            range = fit_from_edge(widths, edge, back, budget);
        }
        let Some((back, bounds, since)) = self.hover else {
            return range;
        };
        let edge = if back {
            range.start.checked_sub(1)
        } else {
            (range.end < widths.len()).then_some(range.end)
        };
        if let Some(edge) = edge
            && bounds.contains(&pointer)
        {
            if now.saturating_duration_since(since) >= Duration::from_millis(360) {
                self.edge = Some((back, edge));
                self.hover = Some((back, bounds, now));
                range = fit_from_edge(widths, edge, back, budget);
            }
        } else {
            self.hover = None;
        }
        range
    }
}

fn fit_from_edge(widths: &[f32], edge: usize, back: bool, budget: f32) -> Range<usize> {
    if widths.is_empty() {
        return 0..0;
    }
    let i = edge.min(widths.len() - 1);
    let mut range = i..i + 1;
    let mut used = widths[i];
    if back {
        while range.end < widths.len() && used + widths[range.end] <= budget {
            used += widths[range.end];
            range.end += 1;
        }
    } else {
        while range.start > 0 && used + widths[range.start - 1] <= budget {
            range.start -= 1;
            used += widths[range.start];
        }
    }
    range
}

#[cfg(test)]
mod tests {
    use super::{DropSite::*, EntityId, TabGroup, destination, fit_from_edge, resolve_drop};

    #[test]
    fn keyboard_moves_cross_whole_groups_or_stay_inside_one() {
        use super::keyboard_slot;
        for collapsed in [false, true] {
            let g = TabGroup {
                name: "team".into(),
                collapsed,
                ..Default::default()
            };
            let other = TabGroup {
                name: "next".into(),
                ..Default::default()
            };
            let groups = [None, Some(&g), Some(&g), None, None, Some(&other)];
            let check = |i, back| keyboard_slot(&groups, i, back).map(|s| destination(i, s));
            assert_eq!(check(0, true), None);
            assert_eq!(check(0, false), Some(2));
            assert_eq!(check(3, true), Some(1));
            assert_eq!(check(3, false), Some(4));
            assert_eq!(check(4, false), Some(5));
            assert_eq!(check(1, false), Some(2));
            assert_eq!(check(2, true), Some(1));
            assert_eq!(check(1, true), None);
            assert_eq!(check(2, false), None);
            assert_eq!(check(5, false), None);
            assert_eq!(check(5, true), None);
        }
        assert_eq!(keyboard_slot(&[], 0, false), None);
    }

    #[test]
    fn every_insertion_preserves_the_order_of_other_tabs() {
        for len in 1..=12 {
            let original: Vec<_> = (0..len).collect();
            for from in 0..len {
                for slot in 0..=len {
                    let mut result = original.clone();
                    let item = result.remove(from);
                    result.insert(destination(from, slot), item);
                    let expected: Vec<_> = original[..slot]
                        .iter()
                        .filter(|&&id| id != from)
                        .chain(std::iter::once(&from))
                        .chain(original[slot..].iter().filter(|&&id| id != from))
                        .copied()
                        .collect();
                    assert_eq!(result, expected);
                }
            }
        }
    }

    #[test]
    fn moving_across_groups_uses_the_target_membership_without_splitting_groups() {
        let [a, b, c, d, e] = [1, 2, 3, 4, 5].map(EntityId::from);
        let first = TabGroup {
            name: "first".into(),
            ..Default::default()
        };
        let second = TabGroup {
            name: "second".into(),
            collapsed: true,
            ..Default::default()
        };
        let tabs = [
            (a, None),
            (b, Some(&first)),
            (c, Some(&first)),
            (d, Some(&second)),
            (e, None),
        ];
        assert_eq!(resolve_drop(&tabs, a, After(b)), Some((0, 2, Some(&first))));
        assert_eq!(
            resolve_drop(&tabs, c, Before(b)),
            Some((2, 1, Some(&first)))
        );
        assert_eq!(resolve_drop(&tabs, b, After(e)), Some((1, 5, None)));
        assert_eq!(resolve_drop(&tabs, b, BeforeGroup(d)), Some((1, 3, None)));
        assert_eq!(resolve_drop(&tabs, e, BeforeGroup(c)), Some((4, 1, None)));
        assert_eq!(resolve_drop(&tabs, c, End), Some((2, 5, None)));
    }

    #[test]
    fn dropping_uses_live_ids_and_ignores_missing_or_self_targets() {
        let [a, b, c] = [1, 2, 3].map(EntityId::from);
        let tabs = [(b, None), (c, None)];
        assert_eq!(resolve_drop(&tabs, b, After(c)), Some((0, 2, None)));
        assert_eq!(resolve_drop(&tabs, c, Before(b)), Some((1, 0, None)));
        assert_eq!(resolve_drop(&tabs, b, Before(b)), None);
        assert_eq!(resolve_drop(&tabs, b, After(a)), None);
        assert_eq!(resolve_drop(&tabs, a, End), None);
        assert_eq!(resolve_drop(&tabs, c, BeforeGroup(b)), None);
    }

    #[test]
    fn arrow_hover_waits_repeats_and_stops_after_leaving_the_arrow() {
        use super::{Bounds, DragState, Duration, Instant, point, px, size};
        let mut state = DragState::default();
        let now = Instant::now();
        let arrow = Bounds::new(point(px(10.), px(0.)), size(px(28.), px(34.)));
        state.hover = Some((false, arrow, now));
        let tick = |state: &mut DragState, ms, x| {
            state.advance(
                &[120.; 6],
                0..2,
                250.,
                point(px(x), px(20.)),
                now + Duration::from_millis(ms),
            )
        };
        assert_eq!(tick(&mut state, 359, 20.), 0..2);
        assert_eq!(tick(&mut state, 360, 20.), 1..3);
        assert_eq!(tick(&mut state, 719, 20.), 1..3);
        assert_eq!(tick(&mut state, 720, 20.), 2..4);
        assert_eq!(tick(&mut state, 1100, 50.), 2..4);
        assert!(state.hover.is_none());
        assert_eq!(tick(&mut state, 1500, 20.), 2..4);
        state.begin(EntityId::from(3));
        assert_eq!(tick(&mut state, 2000, 20.), 0..2);
        state.hover = Some((true, arrow, now));
        assert_eq!(tick(&mut state, 2400, 20.), 0..2);
        assert!(state.hover.is_none());
    }

    #[test]
    fn arrow_hover_reveals_hidden_tabs_in_both_directions_at_mixed_widths() {
        let widths = [160., 112., 212., 96., 120.];
        assert_eq!(fit_from_edge(&widths, 2, false, 330.), 1..3);
        assert_eq!(fit_from_edge(&widths, 2, true, 330.), 2..4);
        assert_eq!(fit_from_edge(&widths, 2, true, 112.), 2..3);
        assert_eq!(fit_from_edge(&widths, 10, false, 330.), 3..5);
        assert_eq!(fit_from_edge(&[], 0, false, 330.), 0..0);
    }
}
