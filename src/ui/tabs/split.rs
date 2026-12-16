use super::*;
use crate::ui::viewport::{ViewMode, spread};
use crate::ui::{header, reference::ReferenceSnapshot};

const TOOL_HEIGHT: f32 = 32.;

#[derive(Clone)]
pub(super) struct DraggedTab {
    pub(super) id: EntityId,
    pub(super) name: String,
    pub(super) colors: Colors,
}
impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.colors
            .popup()
            .p_2()
            .shadow_md()
            .max_w(px(290.))
            .text_color(self.colors.ink)
            .child(div().truncate().child(self.name.clone()))
            .child(
                div()
                    .text_size(rems(11. / 16.))
                    .text_color(self.colors.muted)
                    .child(tr("拖到右侧对照阅读")),
            )
    }
}

#[derive(Default)]
struct Shared {
    size: Cell<Size<f32>>,
    // Captured at link time so manuals with different amounts of front matter
    // stay aligned. No need to change the physical page numbers.
    offset: Cell<Option<f64>>,
}
pub(in crate::ui) struct Split {
    peer: WeakEntity<Reader>,
    right: bool,
    shared: Rc<Shared>,
    pub(in crate::ui) reference: Option<ReferenceSnapshot>,
    last: Option<f64>,
    receiving: bool,
    // A remote jump may land on the second sheet of a spread. Keep using
    // that column when the user resumes scrolling from this pane.
    column: usize,
    pub(in crate::ui) temporary_fit: bool,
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

impl Workspace {
    pub(super) fn can_split(&self, index: usize, cx: &App) -> bool {
        let ready = |i: usize| {
            self.tabs.get(i).is_some_and(|t| {
                let r = t.reader.read(cx);
                r.count > 0
                    && !r.opening
                    && r.unlock.is_none()
                    && !r.has_active_draft()
                    && r.snapshot.is_none()
            })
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
        left.update(cx, |r, cx| r.end_split(w, cx));
        self.standby.retain(|id| *id != right.entity_id());
        let shared = Rc::new(Shared::default());
        for (reader, peer, secondary) in [(&left, &right, false), (&right, &left, true)] {
            reader.update(cx, |r, cx| {
                r.pending_position = r.current_position();
                r.wheel_anchor = None;
                r.navigation_target = Some(r.page);
                r.cancel_page_interaction();
                let reference = r.reference_snapshot();
                if let Some(mut old) = r.reference.take() {
                    old.tiles.clear(Some(w), cx);
                }
                r.split = Some(Split {
                    peer: peer.downgrade(),
                    right: secondary,
                    shared: shared.clone(),
                    reference,
                    last: None,
                    receiving: false,
                    column: 0,
                    temporary_fit: !r.zoom.is_fit_width() && !r.fit_page,
                });
                cx.notify();
            });
        }
        left.read(cx).restore_tab_focus(w, cx);
        cx.notify();
    }

    pub(in crate::ui) fn drop_target(
        &self,
        body: Stateful<Div>,
        handle: WeakEntity<Workspace>,
        c: Colors,
    ) -> Stateful<Div> {
        body.on_drop(move |drag: &DraggedTab, w, cx| {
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
        .drag_over::<DraggedTab>(move |d, _, _, _| d.border_r_4().border_color(c.accent))
    }
}

impl Reader {
    pub(in crate::ui) fn secondary(&self) -> bool {
        self.split.as_ref().is_some_and(|p| p.right)
    }
    pub(in crate::ui) fn split_width(&self) -> Option<f32> {
        self.split
            .as_ref()
            .filter(|p| p.right)
            .map(|p| (p.shared.size.get().width - 1.).max(1.))
    }
    fn compact_split_toolbar(&self, w: &Window) -> bool {
        let digits = self.count.max(1).ilog10() as f32 + 1.;
        self.split_width().unwrap_or_default() < 270. + (digits + 3.) * f32::from(w.rem_size())
    }
    pub(in crate::ui) fn split_height(&self, w: &Window) -> f32 {
        self.split.as_ref().filter(|p| p.right).map_or_else(
            || (f32::from(w.viewport_size().height) - self.chrome_height()).max(1.),
            |p| {
                (p.shared.size.get().height
                    - TOOL_HEIGHT
                        * if self.compact_split_toolbar(w) {
                            2.
                        } else {
                            1.
                        })
                .max(1.)
            },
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
    fn release_split(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.split.take() else { return };
        self.pending_position = self.current_position();
        self.reference_drag = None;
        self.scrollbar_drag = None;
        self.wheel_anchor = None;
        self.restore_reference(p.reference);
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

    fn split_anchor(&self) -> Option<f64> {
        let pos = self.current_position()?;
        let selected = pos.viewport_page.unwrap_or(pos.page);
        let page = linked_page(
            self.view_mode,
            selected,
            self.count,
            self.split.as_ref()?.column,
        );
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
        let Some(peer) = p.peer.upgrade() else { return };
        let Some(left) = peer.read(cx).split_anchor() else {
            return;
        };
        let Some(right) = self.split_anchor() else {
            return;
        };
        let sync = p.shared.offset.get().is_none();
        p.shared.offset.set(sync.then_some(right - left));
        cx.notify();
    }

    pub(in crate::ui) fn follow_split(&mut self, cx: &mut Context<Self>) {
        if self.split.is_none() {
            return;
        }
        let Some(value) = self.split_anchor() else {
            return;
        };
        let Some(p) = self.split.as_mut() else { return };
        let old = p.last.replace(value);
        let receiving = std::mem::take(&mut p.receiving);
        let Some(offset) = p.shared.offset.get() else {
            return;
        };
        if receiving || old.is_none_or(|old| (value - old).abs() < 0.000001) {
            return;
        }
        let delta = if p.right { -offset } else { offset };
        let peer = p.peer.clone();
        let shared = p.shared.clone();
        // Defer until both views are out of render. A queued scroll from a
        // detached pair must never move a tab that has since become active.
        cx.defer(move |cx| {
            let _ = peer.update(cx, |r, cx| {
                let Some(pair) = r.split.as_ref() else { return };
                if !Rc::ptr_eq(&shared, &pair.shared)
                    || shared.offset.get().is_none()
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
        let id = pair.peer.entity_id();
        let sync = pair.shared.offset.get().is_some();
        let ratio = pair
            .peer
            .upgrade()
            .map(|r| r.read(cx).reference_ratio)
            .unwrap_or(0.5);
        w.defer(cx, move |w, cx| {
            let _ = owner.update(cx, |ws, cx| {
                let Some(i) = ws.tabs.iter().position(|t| t.reader.entity_id() == id) else {
                    return;
                };
                let Some(peer) = ws
                    .current()
                    .read(cx)
                    .split
                    .as_ref()
                    .map(|p| p.peer.entity_id())
                else {
                    return;
                };
                let Some(j) = ws.tabs.iter().position(|t| t.reader.entity_id() == peer) else {
                    return;
                };
                if !ws.can_split(j, cx) || ws.active != i {
                    return;
                }
                ws.activate(j, w, cx);
                ws.current()
                    .update(cx, |r, _| r.reference_ratio = 1. - ratio);
                ws.split_right(i, w, cx);
                if sync {
                    ws.tabs[i].reader.update(cx, |r, cx| r.toggle_sync(cx));
                }
            });
        });
    }
    pub(in crate::ui) fn secondary_view(&self, w: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let c = self.colors(w);
        let sync = self
            .split
            .as_ref()
            .is_some_and(|p| p.shared.offset.get().is_some());
        let name = self
            .path
            .as_deref()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let tip = self
            .path
            .as_deref()
            .unwrap_or(Path::new(""))
            .display()
            .to_string();
        let width = self.split_width().unwrap_or_default();
        let button =
            |id, glyph, tip, checked, run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                div()
                    .id(id)
                    .size(px(if width < 280. { 20. } else { 24. }))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_sm()
                    .cursor_pointer()
                    .hover(move |d| d.bg(c.muted.opacity(0.13)))
                    .when(checked, |d| d.bg(c.accent.opacity(0.16)))
                    .tooltip(move |_, cx| cx.new(|_| HeaderTip(String::from(tip), c)).into())
                    .on_click(cx.listener(move |r, _, w, cx| run(r, w, cx)))
                    .child(header::symbol(
                        glyph,
                        12.,
                        if checked { c.accent } else { c.ink },
                    ))
            };
        let compact = self.compact_split_toolbar(w);
        let title = div()
            .id("companion-title")
            .flex_1()
            .min_w_0()
            .truncate()
            .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.clone(), c)).into())
            .child(name);
        let nav = div()
            .flex()
            .items_center()
            .min_w_0()
            .when(compact, |d| d.w_full().justify_center())
            .child(button(
                "compare-prev",
                "\u{e76b}",
                tr("上一页"),
                false,
                |r, w, cx| r.turn(-1, w, cx),
            ))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(c.muted)
                    .child(format!("{}/{}", self.page + 1, self.count)),
            )
            .child(button(
                "compare-next",
                "\u{e76c}",
                tr("下一页"),
                false,
                |r, w, cx| r.turn(1, w, cx),
            ))
            .child(button(
                "compare-out",
                "\u{e738}",
                tr("缩小"),
                false,
                |r, w, cx| r.resize_page(-25, w, cx),
            ))
            .when(width > 360., |d| {
                d.child(div().flex_none().child(format!("{}%", self.percent())))
            })
            .child(button(
                "compare-in",
                "\u{e710}",
                tr("放大"),
                false,
                |r, w, cx| r.resize_page(25, w, cx),
            ))
            .child(button(
                "compare-fit",
                "\u{e9a6}",
                tr("适合宽度"),
                self.effective_zoom().is_fit_width(),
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
                sync,
                |r, _, cx| r.toggle_sync(cx),
            ))
            .child(button(
                "compare-swap",
                "\u{e8ab}",
                tr("交换左右文档"),
                false,
                Self::swap_split,
            ))
            .child(button(
                "compare-close",
                "\u{e711}",
                tr("关闭文档分栏"),
                false,
                Self::end_split,
            ));
        let toolbar = div()
            .flex()
            .flex_none()
            .px_1()
            .bg(c.panel)
            .border_b_1()
            .border_color(c.line)
            .text_size(rems(12. / 16.));
        let toolbar = if compact {
            toolbar
                .flex_col()
                .h(px(TOOL_HEIGHT * 2.))
                .justify_around()
                .child(div().flex().items_center().child(title).child(actions))
                .child(nav)
        } else {
            toolbar
                .items_center()
                .h(px(TOOL_HEIGHT))
                .child(title)
                .child(nav)
                .child(actions)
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
    use super::{ViewMode, linked_page, map_position};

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
