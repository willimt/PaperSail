use super::*;

mod output;

pub(super) const BAR_HEIGHT: f32 = 36.;

#[derive(Clone, Copy)]
struct Region {
    page: usize,
    start: [f32; 2],
    end: [f32; 2],
}

impl Region {
    fn bounds(self) -> [f32; 4] {
        [
            self.start[0].min(self.end[0]),
            self.start[1].min(self.end[1]),
            self.start[0].max(self.end[0]),
            self.start[1].max(self.end[1]),
        ]
    }

    fn has_area(self, width: f32, height: f32) -> bool {
        let [l, t, r, b] = self.bounds();
        (r - l) * width >= 2. && (b - t) * height >= 2.
    }
}

pub(super) struct Snapshot {
    region: Option<Region>,
    dragging: bool,
    dpi: u16,
}

impl Reader {
    pub(super) fn start_snapshot(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening {
            return;
        }
        if self.properties.permissions & 0x10 == 0 {
            self.message = tr("此 PDF 的权限限制了区域截图。").into();
            self.tools.status = self.message.clone();
            cx.notify();
            return;
        }
        if !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        self.dismiss_search(cx);
        if w.viewport_size().width < px(820.) {
            self.pages_open = false;
        }
        self.page_entry = None;
        self.palette.open = false;
        self.selection = Default::default();
        self.message.clear();
        self.snapshot = Some(Snapshot {
            region: None,
            dragging: false,
            dpi: 150,
        });
        w.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn end_snapshot(&mut self) {
        self.snapshot = None;
        self.snapshot_output = None;
    }

    fn finish_snapshot_output(&mut self, success: bool, cx: &mut Context<Self>) {
        self.snapshot_output = None;
        if success {
            self.snapshot = None;
        }
        cx.notify();
    }

    pub(super) fn snapshot_dragging(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.dragging)
    }

    pub(super) fn update_snapshot_drag(
        &mut self,
        pos: Point<Pixels>,
        end: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(mut region) = self.snapshot.as_ref().and_then(|s| s.region) else {
            return;
        };
        let Some(next) = self.clamped_page_point(region.page, pos) else {
            return;
        };
        if region.end == next && !end {
            return;
        }
        region.end = next;
        let sheet = &self.layout.sheets[region.page];
        let snapshot = self.snapshot.as_mut().unwrap();
        snapshot.dragging = !end;
        snapshot.region = (!end || region.has_area(sheet.width, sheet.height)).then_some(region);
        cx.notify();
    }

    fn visible_snapshot_region(&self, s: &Snapshot) -> Option<Region> {
        s.region.filter(|r| {
            self.view_mode != viewport::ViewMode::Single || r.page == self.layout.single
        })
    }

    pub(super) fn snapshot_overlay(&self, c: Colors, cx: &Context<Self>) -> Stateful<Div> {
        let pan = (-f32::from(self.scroll.offset().x))
            .clamp(0., (self.layout.width - self.viewport_width).max(0.));
        let region = self
            .snapshot
            .as_ref()
            .and_then(|s| self.visible_snapshot_region(s));
        div()
            .id("snapshot-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .cursor(CursorStyle::Crosshair)
            .when_some(region, |overlay, region| {
                let sheet = self.layout.sheets[region.page];
                let [left, top, right, bottom] = region.bounds();
                let sheet_left = sheet.screen_left(self.viewport_width, pan) + pan;
                let sel_x = left * sheet.width;
                let sel_y = top * sheet.height;
                let sel_w = (right - left) * sheet.width;
                let sel_h = (bottom - top) * sheet.height;
                let mask_color = black().opacity(0.22);
                let corner = |cx_pos: f32, cy_pos: f32| {
                    div()
                        .absolute()
                        .left(px(cx_pos - 3.))
                        .top(px(cy_pos - 3.))
                        .size(px(6.))
                        .rounded_xs()
                        .bg(c.accent)
                        .border_1()
                        .border_color(white())
                };
                overlay
                    .when(sel_y > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(sheet_left))
                                .top(px(sheet.top))
                                .w(px(sheet.width))
                                .h(px(sel_y))
                                .bg(mask_color),
                        )
                    })
                    .when(sheet.height - (sel_y + sel_h) > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(sheet_left))
                                .top(px(sheet.top + sel_y + sel_h))
                                .w(px(sheet.width))
                                .h(px((sheet.height - (sel_y + sel_h)).max(0.)))
                                .bg(mask_color),
                        )
                    })
                    .when(sel_x > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(sheet_left))
                                .top(px(sheet.top + sel_y))
                                .w(px(sel_x))
                                .h(px(sel_h))
                                .bg(mask_color),
                        )
                    })
                    .when(sheet.width - (sel_x + sel_w) > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(sheet_left + sel_x + sel_w))
                                .top(px(sheet.top + sel_y))
                                .w(px((sheet.width - (sel_x + sel_w)).max(0.)))
                                .h(px(sel_h))
                                .bg(mask_color),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px(sheet_left + sel_x))
                            .top(px(sheet.top + sel_y))
                            .w(px(sel_w))
                            .h(px(sel_h))
                            .border_2()
                            .border_color(c.accent),
                    )
                    .child(corner(sheet_left + sel_x, sheet.top + sel_y))
                    .child(corner(sheet_left + sel_x + sel_w, sheet.top + sel_y))
                    .child(corner(sheet_left + sel_x, sheet.top + sel_y + sel_h))
                    .child(corner(
                        sheet_left + sel_x + sel_w,
                        sheet.top + sel_y + sel_h,
                    ))
            })
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|r, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if r.snapshot_output.is_some() {
                        return;
                    }
                    let region = r.text_point(e.position, false).map(|p| {
                        let start = [p.x as f32, p.y as f32];
                        Region {
                            page: p.page,
                            start,
                            end: start,
                        }
                    });
                    if let Some(s) = &mut r.snapshot {
                        s.region = region;
                        s.dragging = region.is_some();
                        r.message.clear();
                        w.focus(&r.focus);
                        cx.notify();
                    }
                }),
            )
    }

    fn submit_snapshot(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &self.snapshot else { return };
        if self.snapshot_output.is_none()
            && !s.dragging
            && let Some(region) = self.visible_snapshot_region(s)
            && crate::pdf::snapshot_region(self.sizes[region.page], region.bounds(), s.dpi).is_ok()
        {
            self.output_snapshot(region.page, region.bounds(), s.dpi, save, w, cx);
        }
    }

    pub(super) fn snapshot_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.snapshot.is_none() {
            return false;
        }
        let k = &event.keystroke;
        if k.modifiers.alt || k.modifiers.platform || k.modifiers.shift {
            return false;
        }
        match (k.modifiers.control, k.key.as_str()) {
            (false, "escape") => {
                self.end_snapshot();
                w.focus(&self.focus);
            }
            (true, "c" | "s") => {
                if !event.is_held {
                    self.submit_snapshot(k.key == "s", w, cx);
                }
            }
            _ => return false,
        }
        cx.stop_propagation();
        w.prevent_default();
        cx.notify();
        true
    }

    pub(super) fn snapshot_bar(
        &self,
        s: &Snapshot,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let area = self
            .visible_snapshot_region(s)
            .filter(|r| r.start[0] != r.end[0] && r.start[1] != r.end[1])
            .map(|r| {
                (
                    r.page,
                    crate::pdf::snapshot_region(self.sizes[r.page], r.bounds(), s.dpi),
                )
            });
        let ready =
            matches!(&area, Some((_, Ok(_)))) && !s.dragging && self.snapshot_output.is_none();
        let label_buttons = w.viewport_size().width >= px(520.);
        let hint = if !self.message.is_empty() {
            self.message.clone()
        } else if let Some((page, result)) = area {
            match result {
                Ok(area) => crate::tr_format!(
                    "第 {} 页 · {} × {} px",
                    "Page {} · {} × {} px",
                    page + 1,
                    area.width,
                    area.height
                ),
                Err(e) => e,
            }
        } else {
            tr("拖动框选页面区域").into()
        };
        let mut bar = div()
            .w_full()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .px_2()
            .gap_1()
            .flex()
            .items_center()
            .bg(c.panel)
            .border_b_1()
            .border_color(c.line)
            .child(div().flex_1().min_w_0().truncate().text_xs().child(hint));
        for (dpi, id, label) in [
            (150, "snapshot-150", "150 DPI"),
            (300, "snapshot-300", "300 DPI"),
        ] {
            bar = bar.child(
                self.header_control(
                    id,
                    label,
                    s.dpi == dpi,
                    c,
                    move |r, _, cx| {
                        if let Some(s) = &mut r.snapshot
                            && r.snapshot_output.is_none()
                        {
                            s.dpi = dpi;
                            cx.notify();
                        }
                    },
                    cx,
                )
                .px_1()
                .child(label),
            );
        }
        for (save, id, glyph, text) in [
            (false, "snapshot-copy", "\u{e8c8}", tr("复制图片")),
            (true, "snapshot-save", "\u{e74e}", tr("保存 PNG…")),
        ] {
            bar = bar.child(
                self.header_button(
                    (id, glyph, text),
                    label_buttons.then_some(text),
                    false,
                    c,
                    move |r, w, cx| r.submit_snapshot(save, w, cx),
                    cx,
                )
                .when(!ready, |d| d.opacity(0.4).cursor_default()),
            );
        }
        bar.child(self.header_button(
            ("snapshot-cancel", "\u{e711}", tr("取消")),
            None,
            false,
            c,
            |r, w, cx| {
                r.end_snapshot();
                w.focus(&r.focus);
                cx.notify();
            },
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::Region;

    #[test]
    fn backwards_snapshot_drag_uses_same_bounds_and_rejects_slivers() {
        let region = Region {
            page: 1,
            start: [0.9, 0.6],
            end: [0.1, 0.2],
        };
        assert_eq!(region.bounds(), [0.1, 0.2, 0.9, 0.6]);
        assert!(region.has_area(400., 600.));
        assert!(
            !Region {
                end: [0.1, 0.5999],
                ..region
            }
            .has_area(400., 600.)
        );
    }
}
