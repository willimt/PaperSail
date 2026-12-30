use super::*;

pub(super) const MARGIN: Pixels = px(6.);

#[derive(Clone, Copy)]
struct PopupDrag {
    start: Point<Pixels>,
    grab: Point<Pixels>,
    previous: Option<Point<Pixels>>,
}

#[derive(Default)]
pub(super) struct PopupState {
    // A PDF selection can open above the pointer or snap to an edge. Always
    // grab the actual painted card, not the selection or the requested origin.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    origin: Option<Point<Pixels>>,
    drag: Option<PopupDrag>,
}

impl PopupState {
    pub(super) fn reset(&mut self) {
        self.origin = None;
        self.drag = None;
    }

    fn start(&mut self, pointer: Point<Pixels>) {
        self.drag = Some(PopupDrag {
            start: pointer,
            grab: pointer - self.bounds.get().origin,
            previous: self.origin,
        });
    }

    fn move_to(&mut self, pointer: Point<Pixels>, view: Size<Pixels>, title: Pixels) {
        let Some(drag) = self.drag else { return };
        let delta = pointer - drag.start;
        if self.origin == drag.previous && delta.x.abs().max(delta.y.abs()) < px(2.) {
            return;
        }
        let card = self.bounds.get().size;
        let min = point(MARGIN, title + MARGIN);
        let max = point(
            (view.width - card.width - MARGIN).max(MARGIN),
            (view.height - card.height - MARGIN).max(min.y),
        );
        self.origin = Some((pointer - drag.grab).clamp(&min, &max));
    }

    fn cancel(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        self.origin = drag.previous;
        true
    }

    pub(super) fn place(
        &self,
        anchor: Point<Pixels>,
        view: Size<Pixels>,
        title: Pixels,
        popup: Div,
    ) -> Anchored {
        // Include an empty strip above the card in the anchor's fit calculation.
        // GPUI can then fit a growing translation below the native title bar.
        let (corner, position) = match self.origin {
            Some(origin) => (Corner::TopLeft, point(origin.x, origin.y - title)),
            None if anchor.y > view.height * 0.55 => {
                (Corner::BottomLeft, point(anchor.x, anchor.y - px(12.)))
            }
            None => (Corner::TopLeft, point(anchor.x, anchor.y + px(12.) - title)),
        };
        let bounds = self.bounds.clone();
        anchored()
            .anchor(corner)
            .position(position)
            .snap_to_window_with_margin(MARGIN)
            .child(
                div()
                    .pt(title)
                    .on_children_prepainted(move |children, _, _| {
                        if let Some(rect) = children.first() {
                            bounds.set(*rect);
                        }
                    })
                    .child(popup),
            )
    }
}

impl Reader {
    pub(super) fn movable_translation_header(&self, header: Div, cx: &Context<Self>) -> Div {
        header
            .rounded_t(px(9.))
            .cursor(if self.translation.popup.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|r, event: &MouseDownEvent, w, cx| {
                    r.translation.popup.start(event.position);
                    w.prevent_default();
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    pub(in crate::ui) fn move_translation_popup(
        &mut self,
        pointer: Option<Point<Pixels>>,
        finished: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.translation.popup.drag.is_none() {
            return false;
        }
        if let Some(pointer) = pointer {
            let title = px(self.title_bar_height());
            self.translation
                .popup
                .move_to(pointer, window.viewport_size(), title);
        }
        if finished || pointer.is_none() {
            self.translation.popup.drag = None;
        }
        cx.notify();
        true
    }

    pub(in crate::ui) fn end_translation_drag(&mut self, cx: &mut Context<Self>) {
        if self.translation.popup.drag.take().is_some() {
            cx.notify();
        }
    }

    pub(in crate::ui) fn cancel_translation_drag(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.translation.popup.cancel() {
            return false;
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::PopupState;
    use gpui::{Bounds, Pixels, Point, point, px, size};

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    #[test]
    fn grab_uses_the_painted_corner_and_keeps_the_pointer_offset_across_the_midpoint() {
        let mut popup = PopupState::default();
        let view = size(px(1080.), px(760.));
        popup
            .bounds
            .set(Bounds::new(at(654., 242.), size(px(420.), px(250.))));
        popup.start(at(745., 266.));
        popup.move_to(at(746., 266.), view, px(38.));
        assert!(popup.origin.is_none());
        popup.move_to(at(566., 460.), view, px(38.));
        assert_eq!(popup.origin, Some(at(475., 436.)));
        popup.move_to(at(370., 93.), view, px(38.));
        assert_eq!(popup.origin, Some(at(279., 69.)));
        assert!(popup.cancel());
        assert!(popup.origin.is_none());
        assert!(!popup.cancel());
    }

    #[test]
    fn drag_stays_reachable_after_growth_and_window_resize() {
        let mut popup = PopupState::default();
        let view = size(px(550.), px(400.));
        popup
            .bounds
            .set(Bounds::new(at(32., 54.), size(px(420.), px(176.))));
        popup.start(at(82., 70.));
        popup.move_to(at(2500., 1200.), view, px(38.));
        assert_eq!(popup.origin, Some(at(124., 218.)));
        popup
            .bounds
            .set(Bounds::new(at(124., 44.), size(px(420.), px(350.))));
        popup.move_to(at(470., 310.), view, px(38.));
        assert_eq!(popup.origin, Some(at(124., 44.)));
        popup.move_to(at(-30., -40.), view, px(38.));
        assert_eq!(popup.origin, Some(at(6., 44.)));
        popup.move_to(at(-30., -40.), view, px(0.));
        assert_eq!(popup.origin, Some(at(6., 6.)));
        popup.move_to(at(300., 300.), size(px(280.), px(150.)), px(0.));
        assert_eq!(popup.origin, Some(at(6., 6.)));
    }

    #[test]
    fn escape_restores_a_manual_position_and_reset_forgets_the_gesture() {
        let mut popup = PopupState {
            origin: Some(at(52., 182.)),
            ..Default::default()
        };
        popup
            .bounds
            .set(Bounds::new(at(52., 182.), size(px(420.), px(201.))));
        popup.start(at(165., 195.));
        let view = size(px(1024.), px(768.));
        popup.move_to(at(300., 120.), view, px(38.));
        assert_eq!(popup.origin, Some(at(187., 107.)));
        assert!(popup.cancel());
        assert_eq!(popup.origin, Some(at(52., 182.)));
        popup.start(at(145., 194.));
        popup.reset();
        popup.move_to(at(700., 560.), view, px(38.));
        assert!(popup.origin.is_none() && popup.drag.is_none());
    }
}
