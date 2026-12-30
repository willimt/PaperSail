use super::*;
use crate::ui::reference::{
    CONTROL, GROUP_GAP, ROW_GAP, SuspendedView, TOOLBAR_PADDING, TOOLBAR_ROW, ToolbarLayout,
};
use crate::ui::viewport::{ViewMode, spread, step_zoom};

// Keep the page and zoom groups aligned with the pinned reference toolbar.
// Reserve space for all three actions even when the file name is very long.
struct Toolbar {
    layout: ToolbarLayout,
    padding: f32,
    title: f32,
    counter: f32,
    show_total: bool,
    zoom: f32,
}

impl Toolbar {
    fn new(width: f32, rem: f32, count: usize) -> Self {
        let layout = ToolbarLayout::for_width(width, rem, count);
        let stacked = layout == ToolbarLayout::Stacked;
        let padding = if stacked { 4. } else { 8. };
        let inner = width - 2. * padding;
        let nav_buttons = 2. * CONTROL + 4.; // Border and padding on both sides.
        let zoom_buttons = 3. * CONTROL + 4. + 5.; // Plus the divider.
        let full_counter = ToolbarLayout::counter_width(rem, count);
        let (counter, zoom) = if stacked {
            (
                (inner - nav_buttons).max(0.),
                (inner - zoom_buttons).max(0.),
            )
        } else {
            (full_counter, rem * 0.75 * 3. + 2.)
        };
        let mut title = inner - 3. * CONTROL - GROUP_GAP;
        if layout == ToolbarLayout::Inline {
            title -= nav_buttons + counter + zoom_buttons + zoom + 2. * GROUP_GAP;
        }
        Self {
            layout,
            padding,
            title: title.max(0.),
            counter,
            show_total: counter >= full_counter,
            zoom,
        }
    }
}

#[derive(Default)]
struct Shared {
    size: Cell<Size<f32>>,
    // Captured at link time so manuals with different amounts of front matter
    // stay aligned. No need to change the physical page numbers.
    offset: Cell<Option<f64>>,
}

impl Shared {
    fn swapped(&self) -> Self {
        // Negate the original offset, even if one side has since reached the
        // first or last page. Recalibrating at that point loses the alignment.
        Self {
            offset: Cell::new(self.offset.get().map(|offset| -offset)),
            ..Self::default()
        }
    }
}

pub(in crate::ui) struct Split {
    peer: WeakEntity<Reader>,
    right: bool,
    shared: Rc<Shared>,
    pub(in crate::ui) suspended: SuspendedView,
    last: Option<f64>,
    receiving: bool,
    // A remote jump may land on the second sheet of a spread. Keep using
    // that column when the user resumes scrolling from this pane.
    column: usize,
}

fn linked_page(mode: ViewMode, page: usize, count: usize, column: usize) -> usize {
    let (first, width) = spread(mode, page);
    (first + column.min(width - 1)).min(count.saturating_sub(1))
}

fn map_position(value: f64, delta: f64, count: usize) -> (usize, f32) {
    let max = count.saturating_sub(1);
    let value = (value + delta).clamp(0., max as f64 + 0.999999);
    let index = value.floor() as usize;
    (index.min(max), (value - index as f64) as f32)
}

// Resizing or zooming may clamp the top of a short document to an earlier
// page. Only propagate a change that was already present before reflow.
// Always record the final anchor so the next wheel tick starts from there.
fn reader_moved(
    last: &mut Option<f64>,
    before_reflow: Option<f64>,
    value: f64,
    receiving: bool,
) -> bool {
    let Some(previous) = last.replace(value) else {
        return false;
    };
    let changed = |anchor: f64| (anchor - previous).abs() >= 0.000001;
    !receiving && changed(value) && before_reflow.is_none_or(changed)
}

impl Workspace {
    pub(super) fn can_split(&self, index: usize, cx: &App) -> bool {
        let ready = |i: usize| {
            self.tabs
                .get(i)
                .is_some_and(|t| t.reader.read(cx).ready_for_split())
        };
        ready(index)
            && if index == self.active {
                (0..self.tabs.len()).any(|i| i != index && ready(i))
            } else {
                ready(self.active)
            }
    }

    pub(super) fn split_right(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_split(index, cx) || self.confirming_close {
            return;
        }
        if let Some(pair) = &self.current().read(cx).split {
            if index == self.active {
                let shared = pair.shared.clone();
                self.swap_panes(&shared, w, cx);
                return;
            }
            if pair.peer.entity_id() == self.tabs[index].reader.entity_id() {
                self.dismiss_tab_menu(w, cx);
                return;
            }
        }
        if index == self.active {
            let Some(other) = (0..self.tabs.len())
                .filter(|&i| i != index && self.can_split(i, cx))
                .min_by_key(|i| i.abs_diff(index))
            else {
                return;
            };
            self.activate(other, w, cx);
        }
        let right = self.tabs[index].reader.clone();
        let left = self.current().clone();
        self.dismiss_tab_menu(w, cx);
        // Replacing only the right document must not restore and re-suspend
        // the left document's pinned reference or reset the divider and zoom.
        if let Some(pair) = &left.read(cx).split {
            let previous = pair.peer.clone();
            let _ = previous.update(cx, |r, cx| r.release_split(w, cx));
        }
        self.standby.retain(|id| *id != right.entity_id());
        let shared = Rc::new(Shared::default());
        for (reader, peer, secondary) in [(&left, &right, false), (&right, &left, true)] {
            reader.update(cx, |r, cx| {
                r.prepare_split();
                let suspended = if let Some(pair) = r.split.take() {
                    pair.suspended
                } else {
                    r.suspend_reference(w, cx)
                };
                r.split = Some(Split {
                    peer: peer.downgrade(),
                    right: secondary,
                    shared: shared.clone(),
                    suspended,
                    last: None,
                    receiving: false,
                    column: 0,
                });
                cx.notify();
            });
        }
        left.read(cx).restore_tab_focus(w, cx);
        cx.notify();
    }

    fn swap_panes(&mut self, expected: &Rc<Shared>, w: &mut Window, cx: &mut Context<Self>) {
        let left = self.current().clone();
        let Some(pair) = &left.read(cx).split else {
            return;
        };
        // This may be a deferred click. A different pair can now own the same tabs.
        if self.confirming_close || pair.right || !Rc::ptr_eq(expected, &pair.shared) {
            return;
        }
        let Some(index) = self
            .tabs
            .iter()
            .position(|t| t.reader.entity_id() == pair.peer.entity_id())
        else {
            return;
        };
        let right = self.tabs[index].reader.clone();
        if !self.can_split(index, cx)
            || !right.read(cx).split.as_ref().is_some_and(|p| {
                p.right && p.peer.entity_id() == left.entity_id() && Rc::ptr_eq(expected, &p.shared)
            })
        {
            return;
        }

        // Keep both panes attached while flushing the outgoing tab. Detaching
        // first would publish a transient unpin and lose its suspended pan.
        let ratio = 1. - left.read(cx).reference_ratio;
        left.update(cx, |r, cx| {
            r.commit_text_box(cx);
            r.leave_active_tab(w, cx);
        });
        let shared = Rc::new(expected.swapped());
        for reader in [left, right] {
            reader.update(cx, |r, cx| {
                r.prepare_split();
                let pane = r.split.as_mut().unwrap();
                pane.right = !pane.right;
                if !pane.right {
                    r.reference_ratio = ratio;
                }
                pane.shared = shared.clone();
                pane.last = None;
                pane.receiving = false;
                cx.notify();
            });
        }
        self.active = index;
        self.focus_current(w, cx);
        self.save_tabs(cx);
    }

    pub(in crate::ui) fn drop_target(
        &self,
        body: Stateful<Div>,
        handle: WeakEntity<Workspace>,
        c: Colors,
    ) -> Stateful<Div> {
        body.on_drop(move |drag: &DraggedTab, w, cx| {
            if !drag.can_split.get() {
                return;
            }
            let _ = handle.update(cx, |ws, cx| {
                if let Some(i) = ws
                    .tabs
                    .iter()
                    .position(|tab| tab.reader.entity_id() == drag.id)
                {
                    ws.split_right(i, w, cx);
                }
            });
        })
        .drag_over::<DraggedTab>(move |d, drag, _, _| {
            if drag.can_split.get() {
                d.border_r_4().border_color(c.accent)
            } else {
                d
            }
        })
    }
}

impl Reader {
    pub(in crate::ui) fn ready_for_split(&self) -> bool {
        self.count > 0
            && !self.opening
            && self.unlock.is_none()
            && !self.has_active_draft()
            && self.snapshot.is_none()
    }

    fn prepare_split(&mut self) {
        self.translation.expanded_in_split = false;
        self.pending_position = self.current_position();
        self.navigation_target = Some(self.pending_position.map_or(self.page, |p| p.page));
        self.wheel_anchor = None;
        self.page_wheel = Default::default();
        self.cancel_page_interaction();
    }

    pub(in crate::ui) fn secondary(&self) -> bool {
        self.split.as_ref().is_some_and(|p| p.right)
    }
    pub(in crate::ui) fn split_width(&self) -> Option<f32> {
        self.split
            .as_ref()
            .filter(|p| p.right)
            .map(|p| (p.shared.size.get().width - 1.).max(1.))
    }
    fn split_toolbar(&self, w: &Window) -> Toolbar {
        Toolbar::new(
            self.split_width().unwrap_or_default(),
            f32::from(w.rem_size()),
            self.count,
        )
    }
    pub(in crate::ui) fn companion_toolbar_height(&self, w: &Window, cx: &App) -> f32 {
        self.split
            .as_ref()
            .and_then(|pair| pair.peer.upgrade())
            .map_or(0., |peer| peer.read(cx).split_toolbar(w).layout.height())
    }
    pub(in crate::ui) fn split_height(&self, w: &Window) -> f32 {
        self.split.as_ref().filter(|p| p.right).map_or_else(
            || (f32::from(w.viewport_size().height) - self.chrome_height()).max(1.),
            |p| (p.shared.size.get().height - self.split_toolbar(w).layout.height()).max(1.),
        )
    }
    pub(in crate::ui) fn split_panel(&self, w: &Window) -> Option<Div> {
        let p = self.split.as_ref().filter(|p| !p.right)?;
        let width = self.reference_width(w);
        p.shared.size.set(size(width, self.viewport_height));
        Some(
            div()
                .w(px(width))
                .flex_none()
                .h_full()
                .min_h_0()
                .overflow_hidden()
                .child(p.peer.upgrade()?),
        )
    }
    fn detach_split(&mut self) -> Option<Split> {
        // Capture the manual pan before removing its temporary fit state.
        self.pending_position = self.current_position();
        self.split.take()
    }
    fn release_split(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.detach_split() else { return };
        self.reference_drag = None;
        self.scrollbar_drag = None;
        self.wheel_anchor = None;
        self.page_wheel = Default::default();
        self.resume_reference(p.suspended);
        if p.right {
            self.flush_position();
            self.clear_page_images(Some(w), cx);
            self.page_sizes.task = None;
        }
        cx.notify();
    }
    pub(in crate::ui) fn end_split(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.split.as_ref() else { return };
        let peer = p.peer.clone();
        let right = p.right;
        self.release_split(w, cx);
        let _ = peer.update(cx, |r, cx| {
            r.release_split(w, cx);
            if right {
                r.restore_tab_focus(w, cx);
            }
        });
    }

    pub(in crate::ui) fn split_anchor(&self) -> Option<f64> {
        let column = self.split.as_ref()?.column;
        let pos = self.viewport_position()?;
        let selected = pos.viewport_page.unwrap_or(pos.page);
        let page = linked_page(self.view_mode, selected, self.count, column);
        // Selection changes to the row's first page on the first wheel tick.
        // Never interpret a change of focus on the same row as a page turn.
        let fraction = if page != selected && self.pending_position.is_none() {
            let y = (-f32::from(self.scroll.offset().y))
                .clamp(0., (self.layout.height - self.viewport_height).max(0.));
            self.layout.sheets.get(page)?.anchor_y(y)
        } else {
            pos.y
        };
        Some(page as f64 + f64::from(fraction))
    }
    fn toggle_sync(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.split else { return };
        if p.shared.offset.take().is_some() {
            cx.notify();
            return;
        }
        let Some(peer) = p.peer.upgrade() else { return };
        let Some(left) = peer.read(cx).split_anchor() else {
            return;
        };
        let Some(right) = self.split_anchor() else {
            return;
        };
        p.shared.offset.set(Some(right - left));
        cx.notify();
    }

    pub(in crate::ui) fn follow_split(
        &mut self,
        before_reflow: Option<f64>,
        cx: &mut Context<Self>,
    ) {
        let Some(value) = self.split_anchor() else {
            return;
        };
        let Some(p) = self.split.as_mut() else { return };
        let receiving = std::mem::take(&mut p.receiving);
        if !reader_moved(&mut p.last, before_reflow, value, receiving) {
            return;
        }
        let Some(offset) = p.shared.offset.get() else {
            return;
        };
        let delta = if p.right { -offset } else { offset };
        let peer = p.peer.clone();
        let shared = p.shared.clone();
        // Defer until both views are out of render. A queued scroll from a
        // detached pair must never move a tab that has since become active.
        cx.defer(move |cx| {
            let _ = peer.update(cx, |r, cx| {
                let Some(pair) = r.split.as_ref() else { return };
                if !Rc::ptr_eq(&shared, &pair.shared)
                    || shared.offset.get() != Some(offset)
                    || r.count == 0
                {
                    return;
                }
                let (page, y) = map_position(value, delta, r.count);
                let Some(mut position) = r.current_position() else {
                    return;
                };
                position.page = page;
                position.viewport_page = None;
                position.y = y;
                r.navigation_target = Some(page);
                r.wheel_anchor = None;
                r.pending_position = Some(position);
                r.outline.clicked = None;
                let pair = r.split.as_mut().unwrap();
                pair.receiving = true;
                pair.column = page - spread(r.view_mode, page).0;
                cx.notify();
            });
        });
    }

    fn swap_split(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pair) = self.split.as_ref() else {
            return;
        };
        let owner = self.workspace.clone();
        let shared = pair.shared.clone();
        w.defer(cx, move |w, cx| {
            let _ = owner.update(cx, |ws, cx| ws.swap_panes(&shared, w, cx));
        });
    }
    pub(in crate::ui) fn secondary_view(&self, w: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let c = self.colors(w);
        let editing = self
            .split
            .as_ref()
            .and_then(|p| p.peer.upgrade())
            .is_some_and(|primary| primary.read(cx).has_active_draft());
        let sync = self
            .split
            .as_ref()
            .is_some_and(|p| p.shared.offset.get().is_some());
        let toolbar = self.split_toolbar(w);
        let font_size = w.rem_size() * 0.75;
        let path = self.path.as_deref().unwrap_or(Path::new(""));
        let tip = path.display().to_string();
        let ui_font = font(self.prefs.ui_font.clone());
        let mut bold = ui_font.clone();
        bold.weight = FontWeight::SEMIBOLD;
        let label = tab_label(&file_label(path), toolbar.title - 1., |text| {
            text_width(w, &bold, font_size, text)
        });
        // Unusually wide digits and four-digit fit percentages must not push
        // the buttons around or get clipped in a narrow pane.
        let number_size = |text: &str, width: f32, font: &Font| {
            let measured = text_width(w, font, font_size, text);
            font_size * (width / measured.max(1.)).clamp(0.5, 1.)
        };
        let title = div()
            .id("companion-title")
            .text_color(c.accent)
            .flex_1()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.clone(), c)).into())
            .child(label);

        let control = |id: &'static str,
                       tip: &'static str,
                       enabled: bool,
                       checked: bool,
                       run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            div()
                .id(id)
                .size(px(CONTROL))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(transparent_black())
                .text_color(if checked {
                    c.accent_on_selection()
                } else {
                    c.muted
                })
                .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.into(), c)).into())
                .when(checked, |d| d.bg(c.selected))
                .when(!enabled, |d| d.text_color(c.muted.opacity(0.4)))
                .when(enabled, |d| {
                    d.tab_index(0)
                        .focus(move |d| d.border_color(c.accent))
                        .cursor_pointer()
                        .hover(move |d| {
                            if checked {
                                d.bg(c.selection_background(0.18))
                            } else {
                                d.bg(c.muted.opacity(0.12)).text_color(c.ink)
                            }
                        })
                        .on_click(cx.listener(move |r, _, w, cx| run(r, w, cx)))
                })
        };
        let button = |id, glyph, tip, enabled, checked, run| {
            control(id, tip, enabled, checked, run).child(crate::icons::icon_px(glyph, 13.))
        };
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
        };
        let page = self.page.saturating_add(1).min(self.count);
        let page_tip = format!("{page} / {}", self.count);
        let page_size = if toolbar.show_total {
            number_size(
                &format!("{page}/{}", self.count),
                toolbar.counter - 6.,
                &bold,
            )
        } else {
            number_size(&page.to_string(), toolbar.counter, &bold)
        };
        let nav = group()
            .child(button(
                "compare-prev",
                "\u{e76b}",
                tr("上一页"),
                page > 1,
                false,
                |r, w, cx| r.turn(-1, w, cx),
            ))
            .child(
                div()
                    .id("compare-page-number")
                    .w(px(toolbar.counter))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(3.))
                    .text_size(page_size)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .tooltip(move |_, cx| cx.new(|_| HeaderTip(page_tip.clone(), c)).into())
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(page.to_string()),
                    )
                    .when(toolbar.show_total, |d| {
                        d.child(div().text_color(c.muted).child("/"))
                            .child(div().text_color(c.muted).child(self.count.to_string()))
                    }),
            )
            .child(button(
                "compare-next",
                "\u{e76c}",
                tr("下一页"),
                page < self.count,
                false,
                |r, w, cx| r.turn(1, w, cx),
            ));
        let percent = self.percent();
        let zoom_label = format!("{percent}%");
        let reset = if crate::i18n::language().is_english() {
            "Reset to 100%"
        } else {
            "恢复 100%"
        };
        let zoom = group()
            .child(button(
                "compare-out",
                "\u{e738}",
                tr("缩小"),
                step_zoom(percent, -25).is_some(),
                false,
                |r, w, cx| r.resize_page(-25, w, cx),
            ))
            .child(
                control("compare-reset", reset, true, false, |r, _, cx| {
                    r.reset_zoom(cx)
                })
                .w(px(toolbar.zoom))
                .whitespace_nowrap()
                .overflow_hidden()
                .text_size(number_size(&zoom_label, toolbar.zoom - 2., &ui_font))
                .text_color(c.ink)
                .child(zoom_label),
            )
            .child(button(
                "compare-in",
                "\u{e710}",
                tr("放大"),
                step_zoom(percent, 25).is_some(),
                false,
                |r, w, cx| r.resize_page(25, w, cx),
            ))
            .child(div().flex_none().mx(px(2.)).w(px(1.)).h(px(12.)).bg(c.line))
            .child(button(
                "compare-fit",
                "\u{e9a6}",
                tr("适合宽度"),
                true,
                !self.fit_page && self.effective_zoom().is_fit_width(),
                |r, _, cx| r.toggle_fit_width(cx),
            ));
        let actions = div()
            .flex()
            .items_center()
            .flex_none()
            .child(button(
                "compare-sync",
                "\u{e71b}",
                if sync {
                    tr("停止同步滚动")
                } else {
                    tr("同步滚动")
                },
                true,
                sync,
                |r, _, cx| r.toggle_sync(cx),
            ))
            .child(button(
                "compare-swap",
                "\u{e8ab}",
                if editing {
                    tr("请先结束批注编辑，再交换左右文档")
                } else {
                    tr("交换左右文档")
                },
                !editing,
                false,
                Self::swap_split,
            ))
            .child(button(
                "compare-close",
                "\u{e711}",
                tr("关闭文档分栏"),
                true,
                false,
                Self::end_split,
            ));
        let row = || {
            div()
                .h(px(TOOLBAR_ROW))
                .w_full()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(GROUP_GAP))
        };
        let header = div()
            .h(px(toolbar.layout.height()))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(ROW_GAP))
            .px(px(toolbar.padding))
            .py(px(TOOLBAR_PADDING))
            .bg(c.chrome)
            .border_b_1()
            .border_color(c.hairline())
            .line_height(relative(1.1))
            .text_size(font_size);
        let toolbar = match toolbar.layout {
            ToolbarLayout::Inline => {
                header.child(row().child(title).child(nav).child(zoom).child(actions))
            }
            ToolbarLayout::TwoRows => header
                .child(row().child(title).child(actions))
                .child(row().justify_center().child(nav).child(zoom)),
            ToolbarLayout::Stacked => header
                .child(row().child(title).child(actions))
                .child(nav)
                .child(zoom),
        };
        div()
            .id(("companion", cx.entity_id().as_u64()))
            .size_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(c.line)
            .bg(c.canvas)
            .text_color(c.ink)
            .overflow_hidden()
            .child(toolbar)
            .child(self.reading_area(c, w, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CONTROL, GROUP_GAP, Shared, Toolbar, ToolbarLayout, ViewMode, linked_page, map_position,
        reader_moved,
    };

    #[test]
    fn a_clamped_peer_does_not_pull_the_source_back_during_resize_or_zoom() {
        let mut last = None;
        assert!(!reader_moved(&mut last, None, 0., false));
        let (page, _) = map_position(59., 0., 5);
        assert_eq!(page, 4);
        assert!(!reader_moved(&mut last, None, 4.25, true));
        assert!(!reader_moved(&mut last, Some(4.25), 3.5, false));
        assert!(!reader_moved(&mut last, Some(3.5), 2.75, false));
        assert!(!reader_moved(&mut last, None, 2.75, false));
        assert!(reader_moved(&mut last, None, 2.5, false));
        // A jump before a new layout is still intentional.
        assert!(reader_moved(&mut last, Some(1.), 1.125, false));
    }

    #[test]
    fn split_toolbar_keeps_every_button_visible_between_layout_breakpoints() {
        use ToolbarLayout::*;
        for rem in [13.1, 16.4, 26.3] {
            for count in [1, 99, 1_000, 99_999] {
                let mut layouts = Vec::new();
                for width in 129..=700 {
                    let t = Toolbar::new(width as f32, rem, count);
                    if layouts.last() != Some(&t.layout) {
                        layouts.push(t.layout);
                    }
                    let inner = width as f32 - 2. * t.padding;
                    let title = t.title + GROUP_GAP + 3. * CONTROL;
                    let nav = 2. * CONTROL + 4. + t.counter;
                    let zoom = 3. * CONTROL + 9. + t.zoom;
                    let controls = nav + GROUP_GAP + zoom;
                    let widest = match t.layout {
                        Inline => title + GROUP_GAP + controls,
                        TwoRows => title.max(controls),
                        Stacked => title.max(nav).max(zoom),
                    };
                    assert!((widest - inner).abs() < 0.001);
                    assert!(t.title >= rem && t.counter >= rem && t.zoom >= rem);
                }
                assert_eq!(layouts, [Stacked, TwoRows, Inline]);
            }
        }
    }

    #[test]
    fn narrow_split_prefers_current_page_to_a_clipped_total() {
        let narrow = Toolbar::new(129., 26.3, 99_999);
        assert!(!narrow.show_total);
        let wider = Toolbar::new(239., 26.3, 99_999);
        assert!(wider.show_total);
        assert_eq!(narrow.layout, wider.layout);
        assert!(Toolbar::new(129., 26.3, 9).show_total);
    }

    #[test]
    fn swapping_after_the_shorter_document_reaches_its_end_keeps_the_link() {
        let pair = Shared::default();
        assert_eq!(pair.swapped().offset.get(), None);
        pair.offset.set(Some(2.5));
        assert_eq!(map_position(17., pair.offset.get().unwrap(), 6).0, 5);
        let swapped = pair.swapped();
        assert_eq!(
            map_position(4.75, swapped.offset.get().unwrap(), 40),
            (2, 0.25)
        );
        assert_eq!(swapped.swapped().offset.get(), pair.offset.get());
    }

    #[test]
    fn scrolling_after_selecting_the_second_page_does_not_reverse_the_other_pane() {
        use ViewMode::*;
        for (mode, first) in [(Facing, 4), (Cover, 5)] {
            for column in 0..2 {
                let before = linked_page(mode, first + 1, 12, column);
                let after = linked_page(mode, first, 12, column);
                assert_eq!(before, first + column);
                assert_eq!(after, before);
                let offset = 7.0 - before as f64;
                assert_eq!(map_position(after as f64 + 0.125, offset, 12), (7, 0.125));
            }
        }
        assert_eq!(linked_page(Cover, 0, 12, 1), 0);
        assert_eq!(linked_page(Facing, 6, 7, 1), 6);
        assert_eq!(linked_page(Continuous, 3, 12, 1), 3);
        assert_eq!(linked_page(Single, 3, 12, 1), 3);
    }

    #[test]
    fn linked_documents_preserve_page_offset_and_reverse_direction() {
        assert_eq!(map_position(5.25, 2.5, 20), (7, 0.75));
        assert_eq!(map_position(7.75, -2.5, 20), (5, 0.25));
        assert_eq!(map_position(0., -7., 10), (0, 0.));
        assert_eq!(map_position(77., 9., 4).0, 3);
        assert_eq!(map_position(77., 9., 1).0, 0);
    }
}
