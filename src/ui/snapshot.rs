use super::*;

mod output;

const BAR_HEIGHT: f32 = 36.;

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
        self.palette.mode = None;
        self.selection = Default::default();
        self.translation.toolbar_at = None;
        self.definition = None;
        self.close_translation_popup_if_open(cx);
        self.message.clear();
        self.snapshot = Some(Snapshot {
            region: None,
            dragging: false,
            dpi: 150,
        });
        w.focus(&self.focus);
        cx.notify();
    }

    pub(super) fn toggle_snapshot(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot.is_some() {
            self.end_snapshot();
            w.focus(&self.focus);
            cx.notify();
        } else {
            self.start_snapshot(w, cx);
        }
    }

    fn snapshot_ocr_ready(&self, page: usize, bounds: [f32; 4], dpi: u16) -> bool {
        self.sizes.get(page).is_some_and(|&size| {
            crate::pdf::snapshot_region(
                size,
                bounds,
                crate::ocr::effective_ocr_dpi(size, bounds, dpi),
            )
            .is_ok()
        })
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
                let visible_left = sheet_left + sheet.inset_x();
                let above = sel_y - sheet.inset_y();
                let below = sheet.visible_height() - above - sel_h;
                let before = sel_x - sheet.inset_x();
                let after = sheet.visible_width() - before - sel_w;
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
                    .when(above > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(visible_left))
                                .top(px(sheet.row_top))
                                .w(px(sheet.visible_width()))
                                .h(px(above))
                                .bg(mask_color),
                        )
                    })
                    .when(below > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(visible_left))
                                .top(px(sheet.top + sel_y + sel_h))
                                .w(px(sheet.visible_width()))
                                .h(px(below))
                                .bg(mask_color),
                        )
                    })
                    .when(before > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(visible_left))
                                .top(px(sheet.top + sel_y))
                                .w(px(before))
                                .h(px(sel_h))
                                .bg(mask_color),
                        )
                    })
                    .when(after > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(sheet_left + sel_x + sel_w))
                                .top(px(sheet.top + sel_y))
                                .w(px(after))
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
                    .when(
                        self.snapshot.as_ref().is_some_and(|s| {
                            !s.dragging
                                && self.snapshot_output.is_none()
                                && self.snapshot_ocr_ready(region.page, region.bounds(), s.dpi)
                        }),
                        |d| {
                            let export_ready = self.snapshot.as_ref().is_some_and(|s| {
                                crate::pdf::snapshot_region(
                                    self.sizes[region.page],
                                    region.bounds(),
                                    s.dpi,
                                )
                                .is_ok()
                            });
                            let scroll_y = -f32::from(self.scroll.offset().y);
                            let view_h = f32::from(self.scroll.bounds().size.height).max(240.);
                            let bar_h = 32.;
                            let below = sheet.top + sel_y + sel_h + 6.;
                            let bar_y = if below + bar_h <= scroll_y + view_h - 6. {
                                below
                            } else {
                                (sheet.top + sel_y - 6. - bar_h).max(scroll_y + BAR_HEIGHT + 18.)
                            };
                            let bar_w = if crate::i18n::language().is_english() {
                                350.
                            } else {
                                258.
                            };
                            let bar_x = (sheet_left + sel_x)
                                .clamp(pan + 8., (pan + self.viewport_width - bar_w).max(pan + 8.));
                            d.child(
                                div()
                                    .id("snapshot-mini-bar")
                                    .absolute()
                                    .left(px(bar_x))
                                    .top(px(bar_y))
                                    .h(px(bar_h))
                                    .px(px(5.))
                                    .rounded(px(6.))
                                    .bg(c.paper)
                                    .border_1()
                                    .border_color(c.line)
                                    .shadow_md()
                                    .occlude()
                                    .cursor_default()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        div()
                                            .id("snap-mini-translate")
                                            .h(px(23.))
                                            .px_2()
                                            .rounded(px(4.))
                                            .bg(c.accent)
                                            .text_size(gpui::rems(12. / 16.))
                                            .text_color(c.on_accent)
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.9))
                                            .on_click(cx.listener(|r, _, w, cx| {
                                                r.submit_snapshot_ocr(true, w, cx);
                                            }))
                                            .child(tr("截图翻译")),
                                    )
                                    .child(
                                        div()
                                            .id("snap-mini-ocr")
                                            .h(px(23.))
                                            .px_2()
                                            .rounded(px(4.))
                                            .border_1()
                                            .border_color(c.line)
                                            .bg(c.panel)
                                            .text_size(gpui::rems(12. / 16.))
                                            .text_color(c.ink)
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .hover(move |s| s.border_color(c.accent))
                                            .on_click(cx.listener(|r, _, w, cx| {
                                                r.submit_snapshot_ocr(false, w, cx);
                                            }))
                                            .child(tr("识别文字")),
                                    )
                                    .child(div().mx(px(1.)).h(px(15.)).w(px(1.)).bg(c.line))
                                    .child(
                                        self.header_button(
                                            ("snap-mini-copy", "\u{e8c8}", tr("复制图片")),
                                            None,
                                            false,
                                            c,
                                            |r, w, cx| r.submit_snapshot(false, w, cx),
                                            cx,
                                        )
                                        .when(!export_ready, |d| d.opacity(0.4).cursor_default()),
                                    )
                                    .child(
                                        self.header_button(
                                            ("snap-mini-save", "\u{e74e}", tr("保存 PNG…")),
                                            None,
                                            false,
                                            c,
                                            |r, w, cx| r.submit_snapshot(true, w, cx),
                                            cx,
                                        )
                                        .when(!export_ready, |d| d.opacity(0.4).cursor_default()),
                                    ),
                            )
                        },
                    )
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

    fn submit_snapshot_ocr(&mut self, translate: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = &self.snapshot else { return };
        if self.snapshot_output.is_some() || s.dragging {
            return;
        }
        let Some(region) = self.visible_snapshot_region(s) else {
            return;
        };
        let bounds = region.bounds();
        if !self.snapshot_ocr_ready(region.page, bounds, s.dpi) {
            return;
        }
        let page = region.page;
        let dpi = s.dpi;
        let note_anchor = super::translation::NoteAnchor {
            page,
            x: bounds[2].clamp(0.02, 0.96),
            y: bounds[1].clamp(0.02, 0.96),
        };
        let popup_anchor = if let Some(sheet) = self.layout.sheets.get(page) {
            let scroll_bounds = self.scroll.bounds();
            let offset = self.scroll.offset();
            let x = sheet.screen_left(self.viewport_width, -f32::from(offset.x))
                + bounds[2] * sheet.width;
            let y = f32::from(offset.y) + sheet.top + bounds[3] * sheet.height;
            let p = scroll_bounds.origin + point(px(x), px(y));
            if scroll_bounds.contains(&p) {
                p
            } else {
                scroll_bounds.center()
            }
        } else {
            self.scroll.bounds().center()
        };

        self.end_snapshot();
        w.focus(&self.focus);
        self.start_screenshot_task(
            super::translation::ScreenshotCapture {
                page,
                bounds,
                dpi,
                engine_override: None,
            },
            translate,
            None,
            popup_anchor,
            note_anchor,
            cx,
        );
    }

    pub(super) fn snapshot_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.snapshot.is_none()
            || self.palette.mode.is_some()
            || self.is_text_input_focused(w, cx)
            || self.is_text_input_composing(w, cx)
        {
            return false;
        }
        let k = &event.keystroke;
        let shortcuts = &self.prefs.shortcuts;
        if shortcuts.matches(crate::shortcuts::ShortcutAction::ToggleSnapshot, k) {
            if !event.is_held {
                self.end_snapshot();
                w.focus(&self.focus);
                cx.notify();
            }
            cx.stop_propagation();
            w.prevent_default();
            return true;
        }
        if !k.modifiers.modified() && k.key == "escape" {
            self.end_snapshot();
            w.focus(&self.focus);
        } else if shortcuts.matches(crate::shortcuts::ShortcutAction::SnapshotCopy, k) {
            if !event.is_held {
                self.submit_snapshot(false, w, cx);
            }
        } else if shortcuts.matches(crate::shortcuts::ShortcutAction::SnapshotSave, k) {
            if !event.is_held {
                self.submit_snapshot(true, w, cx);
            }
        } else {
            return false;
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
        let ocr_ready = matches!(&area, Some((p, _)) if {
            let bounds = self.visible_snapshot_region(s).unwrap().bounds();
            self.snapshot_ocr_ready(*p, bounds, s.dpi)
        }) && !s.dragging
            && self.snapshot_output.is_none();
        let ready =
            matches!(&area, Some((_, Ok(_)))) && !s.dragging && self.snapshot_output.is_none();
        let label_buttons = self.reading_width(w) >= 740.;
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
            .id("snapshot-bar")
            .max_w_full()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .px(px(8.))
            .gap_1()
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(c.paper)
            .border_1()
            .border_color(c.line)
            .shadow_md()
            .occlude()
            .cursor_default()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .min_w_0()
                    .max_w(px(220.))
                    .truncate()
                    .pr(px(4.))
                    .text_xs()
                    .text_color(if self.message.is_empty() {
                        c.muted
                    } else {
                        c.ink
                    })
                    .child(hint),
            )
            .child(div().mx(px(2.)).h(px(14.)).w(px(1.)).bg(c.line));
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
        let engine_label = match self.prefs.ai.ocr_engine {
            crate::preferences::AiOcrEngine::WindowsLocal => tr("本地 OCR"),
            crate::preferences::AiOcrEngine::AiVision => tr("AI 视觉"),
        };
        bar = bar
            .child(
                self.header_control(
                    "snapshot-ocr-engine",
                    tr("切换截图识别引擎（本地 OCR / AI 视觉）"),
                    self.prefs.ai.ocr_engine == crate::preferences::AiOcrEngine::AiVision,
                    c,
                    |r, _, cx| {
                        let next = match r.prefs.ai.ocr_engine {
                            crate::preferences::AiOcrEngine::WindowsLocal => {
                                crate::preferences::AiOcrEngine::AiVision
                            }
                            crate::preferences::AiOcrEngine::AiVision => {
                                crate::preferences::AiOcrEngine::WindowsLocal
                            }
                        };
                        r.set_preference(cx, |p| p.ai.ocr_engine = next);
                    },
                    cx,
                )
                .px_1()
                .child(engine_label),
            )
            .child(div().mx(px(2.)).h(px(14.)).w(px(1.)).bg(c.line));
        for (translate, id, glyph, text) in [
            (false, "snapshot-ocr", "\u{e8d2}", tr("识别文字")),
            (true, "snapshot-translate", "\u{e8f2}", tr("截图翻译")),
        ] {
            bar = bar.child(
                self.header_button(
                    (id, glyph, text),
                    label_buttons.then_some(text),
                    false,
                    c,
                    move |r, w, cx| r.submit_snapshot_ocr(translate, w, cx),
                    cx,
                )
                .when(!ocr_ready, |d| d.opacity(0.4).cursor_default()),
            );
        }
        let copy_tip = self.prefs.shortcuts.format_tip(
            "复制图片",
            "Copy image",
            crate::shortcuts::ShortcutAction::SnapshotCopy,
        );
        let save_tip = self.prefs.shortcuts.format_tip(
            "保存 PNG…",
            "Save PNG…",
            crate::shortcuts::ShortcutAction::SnapshotSave,
        );
        for (save, id, glyph, text, tip) in [
            (false, "snapshot-copy", "\u{e8c8}", tr("复制图片"), copy_tip),
            (true, "snapshot-save", "\u{e74e}", tr("保存 PNG…"), save_tip),
        ] {
            bar = bar.child(
                self.header_button(
                    (id, glyph, tip),
                    label_buttons.then_some(text),
                    false,
                    c,
                    move |r, w, cx| r.submit_snapshot(save, w, cx),
                    cx,
                )
                .when(!ready, |d| d.opacity(0.4).cursor_default()),
            );
        }
        let bar = bar.child(self.header_button(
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
        ));
        div()
            .absolute()
            .top(px(10.))
            .left_0()
            .right_0()
            .px(px(12.))
            .flex()
            .justify_center()
            .child(bar)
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
