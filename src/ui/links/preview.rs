use super::*;
use crate::pdf::links::LinkAction;

const HOVER_DELAY: Duration = Duration::from_millis(420);
const GAP: f32 = 16.;

fn at(
    links: &[PageLink],
    bounds: Bounds<Pixels>,
    point: Point<Pixels>,
) -> Option<(usize, &PageLink)> {
    let (x, y) = page_point(bounds, point)?;
    links
        .iter()
        .enumerate()
        .rev()
        .find(|(_, link)| link.contains(x, y))
}

#[derive(Clone, Copy)]
struct Hover {
    index: usize,
    target: LinkTarget,
    position: Point<Pixels>,
}

pub(in crate::ui) struct LinkPreview {
    source_page: usize,
    source: Hover,
    interaction: u64,
    offset: Point<Pixels>,
    viewport: Size<Pixels>,
    _task: Task<()>,
    result: Option<(LinkLocation, Arc<RenderImage>)>,
}

struct Geometry {
    above: bool,
    width: f32,
    height: f32,
}

impl Geometry {
    fn new(pointer_y: f32, viewport: Size<f32>, rem: f32) -> Option<Self> {
        let above = pointer_y > viewport.height * 0.5;
        let space = if above {
            pointer_y
        } else {
            viewport.height - pointer_y
        };
        // Keep the pointer outside the preview, including when it is near a window edge.
        let height = (space - GAP - rem * 2. - 20.).min(260.);
        let width = (viewport.width - 32.).min(500.);
        (height >= 54. && width >= 130.).then_some(Self {
            above,
            width,
            height,
        })
    }
}

fn vertical_crop(image_height: f32, height: f32, target: Option<f32>) -> f32 {
    let y = target.unwrap_or(0.).clamp(0., 1.) * image_height;
    (y - height * 0.18).clamp(0., (image_height - height).max(0.))
}

impl Reader {
    pub(in crate::ui) fn clear_link_preview(
        &mut self,
        w: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        if let Some(preview) = self.link_preview.take()
            && let Some((_, image)) = preview.result
        {
            cx.drop_image(image, w);
        }
    }

    pub(in crate::ui) fn dismiss_link_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.link_preview.is_some() {
            self.clear_link_preview(Some(w), cx);
            cx.notify();
        }
    }

    fn can_preview_link(&self, w: &Window) -> bool {
        !self.opening
            && !self.secondary()
            && self.unlock.is_none()
            && self.palette.mode.is_none()
            && self.page_entry.is_none()
            && self.definition.is_none()
            && self.snapshot.is_none()
            && self.page_interaction_task.is_none()
            && !self.has_active_draft()
            && !self.has_active_menu()
            && !self.markup_active()
            && !self.notes.placing
            && !self.doc_tools_visible()
            && self.translation.toolbar_at.is_none()
            && !matches!(self.translation.mode, translation::DisplayMode::Popup(_))
            && w.is_window_active()
    }

    pub(in crate::ui) fn link_cursor_layer(
        &self,
        page: usize,
        links: Rc<[PageLink]>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let watching = self
            .link_preview
            .as_ref()
            .is_some_and(|p| p.source_page == page);
        let over = cx.listener(move |r, hover: &Option<Hover>, w, cx| {
            if let Some(hover) = *hover {
                r.hover_link(page, hover, w, cx);
            } else if r
                .link_preview
                .as_ref()
                .is_some_and(|p| p.source_page == page)
            {
                r.dismiss_link_preview(w, cx);
            }
        });
        let dismiss = cx.listener(|r, _: &(), w, cx| r.dismiss_link_preview(w, cx));
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| {
                let pointer = at(&links, bounds, window.mouse_position()).is_some();
                if pointer {
                    window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let hovered = hitbox.is_hovered(window);
                    let link = hovered
                        .then(|| at(&links, bounds, event.position))
                        .flatten();
                    if hovered && pointer != link.is_some() {
                        window.refresh();
                    }
                    let hover = link.and_then(|(index, link)| match link.target {
                        LinkAction::Internal(target) if event.pressed_button.is_none() => {
                            Some(Hover {
                                index,
                                target,
                                position: event.position,
                            })
                        }
                        _ => None,
                    });
                    if hover.is_some() || watching {
                        over(&hover, window, cx);
                    }
                });
                if watching {
                    let dismiss = Rc::new(dismiss);
                    let on_exit = dismiss.clone();
                    window.on_mouse_event(move |_: &MouseExitEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture {
                            on_exit(&(), w, cx);
                        }
                    });
                    let on_down = dismiss.clone();
                    window.on_mouse_event(move |_: &MouseDownEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture {
                            on_down(&(), w, cx);
                        }
                    });
                    window.on_mouse_event(move |_: &ScrollWheelEvent, phase, w, cx| {
                        if phase == DispatchPhase::Capture {
                            dismiss(&(), w, cx);
                        }
                    });
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn hover_link(
        &mut self,
        page: usize,
        source: Hover,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_preview_link(window) {
            self.dismiss_link_preview(window, cx);
            return;
        }
        if self.link_preview.as_ref().is_some_and(|p| {
            p.source_page == page
                && p.source.index == source.index
                && (p.source.position.y - source.position.y).abs() < px(GAP * 0.7)
        }) {
            return;
        }
        self.dismiss_link_preview(window, cx);
        let viewport = window.viewport_size();
        let Some(geometry) = Geometry::new(
            source.position.y.into(),
            viewport.map(f32::from),
            window.rem_size().into(),
        ) else {
            return;
        };
        let view = Viewport {
            zoom: Zoom::FitWidth {
                previous_percent: 100,
            },
            available_width: geometry.width,
            scale: window.scale_factor().min(2.),
        };
        let interaction = self.interaction_generation;
        let id = self.document_id;
        let delay = cx.background_executor().timer(HOVER_DELAY);
        let task = cx.spawn_in(window, async move |this, cx| {
            delay.await;
            let Ok(resolve) = this.update(cx, |r, _| r.worker.resolve_link(id, source.target))
            else {
                return;
            };
            let Ok(Ok(location)) = resolve.await else {
                return;
            };
            let Ok(render) = this.update(cx, |r, _| {
                r.worker.render_thumbnail(id, location.page, view)
            }) else {
                return;
            };
            let Ok(Ok(rendered)) = render.await else {
                return;
            };
            let bitmap = rendered.bitmap;
            let Ok(image) = Raster::make_image(bitmap.width, bitmap.height, bitmap.bgra) else {
                return;
            };
            let _ = this.update_in(cx, |r, _, cx| {
                if r.interaction_generation == interaction
                    && r.document_id == id
                    && let Some(preview) = &mut r.link_preview
                    && preview.source_page == page
                    && preview.source.index == source.index
                {
                    preview.result = Some((location, image));
                    cx.notify();
                }
            });
        });
        self.link_preview = Some(LinkPreview {
            source_page: page,
            source,
            interaction,
            offset: self.scroll.offset(),
            viewport,
            _task: task,
            result: None,
        });
        cx.notify();
    }

    pub(in crate::ui) fn link_preview_panel(
        &mut self,
        c: Colors,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Anchored> {
        let preview = self.link_preview.as_ref()?;
        if !self.can_preview_link(w)
            || preview.interaction != self.interaction_generation
            || preview.offset != self.scroll.offset()
            || preview.viewport != w.viewport_size()
            || !self.visible.contains(&preview.source_page)
            || !self.cache.contains_key(&preview.source_page)
        {
            self.clear_link_preview(Some(w), cx);
            return None;
        }
        let (location, image) = preview.result.as_ref()?;
        let pos = preview.source.position;
        let geometry = Geometry::new(
            pos.y.into(),
            preview.viewport.map(f32::from),
            w.rem_size().into(),
        )?;
        let pixels = image.size(0);
        let width = geometry.width;
        let image_height = (width * u32::from(pixels.height) as f32
            / u32::from(pixels.width).max(1) as f32)
            .clamp(1., 65536.);
        let height = geometry.height.min(image_height);
        let top = vertical_crop(image_height, height, location.y);
        let sheet = div()
            .relative()
            .overflow_hidden()
            .bg(rgb(0xffffff))
            .w(px(width))
            .h(px(height))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(-top))
                    .w(px(width))
                    .h(px(image_height))
                    .child(raster_layer(image.clone(), size(width, image_height))),
            )
            .when_some(location.y, |d, y| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(
                            (image_height * y - top - 3.).clamp(0., (height - 8.).max(0.))
                        ))
                        .w(px(4.))
                        .h(px(8.))
                        .bg(c.accent),
                )
            });
        let header = div()
            .w(px(width))
            .h(rems(2.))
            .px_2()
            .gap_2()
            .flex()
            .items_center()
            .text_size(rems(12. / 16.))
            .child(div().flex_none().text_color(c.ink).child(crate::tr_format!(
                "第 {} 页",
                "Page {}",
                location.page + 1
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c.muted)
                    .child(tr("右键可在参考页打开")),
            );
        let card = c
            .popup()
            .shadow_md()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(header)
            .child(sheet);
        let (corner, offset) = if geometry.above {
            (Corner::BottomLeft, -GAP)
        } else {
            (Corner::TopLeft, GAP)
        };
        Some(
            anchored()
                .anchor(corner)
                .position(point(pos.x - px(width * 0.25), pos.y + px(offset)))
                .snap_to_window_with_margin(px(8.))
                .child(card),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{GAP, Geometry, size, vertical_crop};

    #[test]
    fn preview_uses_the_larger_side_and_leaves_clearance_around_the_pointer() {
        for rem in [12., 16., 24.] {
            for y in [0., 10., 239., 240., 241., 464., 480.] {
                let g = Geometry::new(y, size(610., 480.), rem).unwrap();
                let available = if g.above { y } else { 480. - y };
                assert!(g.height + rem * 2. + GAP + 10. <= available);
                assert!(g.width <= 610. - 16.);
            }
        }
        assert!(Geometry::new(40., size(500., 90.), 16.).is_none());
    }

    #[test]
    fn cropped_preview_includes_destination_without_running_past_page_edges() {
        for image in [100., 240., 780., 2048.] {
            let height = f32::min(240., image);
            assert_eq!(vertical_crop(image, height, None), 0.);
            for y in [0., 0.2, 0.4, 0.95, 1.] {
                let top = vertical_crop(image, height, Some(y));
                assert!(top >= 0. && top + height <= image);
                assert!((top..=top + height).contains(&(y * image)));
            }
        }
    }
}
