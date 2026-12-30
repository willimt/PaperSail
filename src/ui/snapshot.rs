use super::*;

mod output;

const BAR_HEIGHT: f32 = 36.;
const MINI_HEIGHT: f32 = 34.;
const TOOLS_GAP: f32 = 4.;
const DIVIDER: f32 = 5. + 2. * TOOLS_GAP;

// The capture strip belongs to a reading pane, which can be much narrower
// than the window when a reference or a second document is open.
struct CaptureLayout {
    stacked: bool,
    compact: bool,
    hint_room: f32,
    button: f32,
}

impl CaptureLayout {
    fn new(pane: f32, labels: f32, short_labels: f32) -> Self {
        // Outer margins, padding and border. Three controls each have
        // 5 px padding and a border on both sides.
        let inner = (pane - 30.).max(0.);
        let controls = 3. * 12. + 2. * TOOLS_GAP;
        let actions = 5. * 28. + 4. * TOOLS_GAP;
        let stacked = controls + short_labels + DIVIDER + actions > inner;
        let room = inner - if stacked { 0. } else { actions + DIVIDER };
        let compact = labels + controls > room;
        let settings = if compact { short_labels } else { labels } + controls;
        Self {
            stacked,
            compact,
            hint_room: (room - settings - DIVIDER).max(0.),
            button: ((inner - 4. * TOOLS_GAP) / 5.).clamp(18., 28.),
        }
    }

    fn mini_top(&self, top: f32, bottom: f32, view: f32) -> Option<f32> {
        // Keep the secondary actions out of the selection and clear of the
        // capture strip, including when its controls wrap to the second row.
        let header = 10. + BAR_HEIGHT + if self.stacked { 28. + TOOLS_GAP } else { 0. };
        [bottom + 6., top - MINI_HEIGHT - 6.]
            .into_iter()
            .find(|y| *y >= header + 6. && *y + MINI_HEIGHT <= view - 6.)
    }
}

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
        self.dismiss_overlay_sidebar(w);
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

    pub(super) fn snapshot_overlay(
        &self,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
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
                            let view_h = f32::from(self.scroll.bounds().size.height);
                            let (layout, _, _) = self.capture_layout(w);
                            let top = sheet.top + sel_y - scroll_y;
                            let Some(y) = layout.mini_top(top, top + sel_h, view_h) else {
                                return d;
                            };
                            let font = w.text_style().font();
                            let size = w.rem_size() * 0.75;
                            let labels = [tr("截图翻译"), tr("识别文字")]
                                .iter()
                                .map(|text| tabs::text_width(w, &font, size, text).ceil())
                                .sum::<f32>();
                            // Padding and borders, two icons, divider and gaps.
                            let bar_w = labels + 12. + 34. + 56. + 3. + 4. * TOOLS_GAP;
                            if self.viewport_width < bar_w + 16. {
                                // The same actions are always in the top strip.
                                return d;
                            }
                            let bar_x = (sheet_left + sel_x)
                                .clamp(pan + 8., (pan + self.viewport_width - bar_w).max(pan + 8.));
                            d.child(
                                div()
                                    .id("snapshot-mini-bar")
                                    .absolute()
                                    .left(px(bar_x))
                                    .top(px(scroll_y + y))
                                    .h(px(MINI_HEIGHT))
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
                                    .gap(px(TOOLS_GAP))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation();
                                    })
                                    .child(
                                        div()
                                            .id("snap-mini-translate")
                                            .h(px(26.))
                                            .px(px(8.))
                                            .whitespace_nowrap()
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
                                            .h(px(26.))
                                            .px(px(8.))
                                            .whitespace_nowrap()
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
            Some(popup_anchor),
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

    fn capture_layout(&self, w: &Window) -> (CaptureLayout, Pixels, &'static str) {
        let (engine, short_engine) = match self.prefs.ai.ocr_engine {
            crate::preferences::AiOcrEngine::WindowsLocal => (tr("本地 OCR"), "OCR"),
            crate::preferences::AiOcrEngine::AiVision => (tr("AI 视觉"), "AI"),
        };
        let font = w.text_style().font();
        let pane = self.reading_width(w);
        let size = (w.rem_size() * 0.75).min(px((pane / 12.).max(10.)));
        let measure = |text: &str| tabs::text_width(w, &font, size, text).ceil();
        let layout = CaptureLayout::new(
            pane,
            measure("150 DPI") + measure("300 DPI") + measure(engine),
            measure("150") + measure("300") + measure(short_engine),
        );
        let label = if layout.compact { short_engine } else { engine };
        (layout, size, label)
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
        let (layout, size, engine) = self.capture_layout(w);
        let font = w.text_style().font();
        let (hint, short) = if !self.message.is_empty() {
            (self.message.clone(), None)
        } else if let Some((page, result)) = area {
            match result {
                Ok(area) => {
                    let dimensions = format!("{} × {} px", area.width, area.height);
                    (
                        crate::tr_format!(
                            "第 {} 页 · {dimensions}",
                            "Page {} · {dimensions}",
                            page + 1
                        ),
                        Some(dimensions),
                    )
                }
                Err(e) => (e, None),
            }
        } else {
            (
                tr("拖动框选页面区域").into(),
                Some(crate::tr_format!("拖动框选", "Drag to select")),
            )
        };
        let visible = [Some(hint.clone()), short]
            .into_iter()
            .flatten()
            .find(|text| tabs::text_width(w, &font, size, text).ceil() <= layout.hint_room);
        let row = || div().flex_none().flex().gap(px(TOOLS_GAP)).items_center();
        let divider = || div().mx(px(2.)).h(px(14.)).w(px(1.)).bg(c.line);
        let mut settings = row().when_some(visible, |d, text| {
            d.child(
                div()
                    .text_color(if self.message.is_empty() {
                        c.muted
                    } else {
                        c.ink
                    })
                    .child(text),
            )
            .child(divider())
        });
        for (dpi, id, label, short) in [
            (150, "snapshot-150", "150 DPI", "150"),
            (300, "snapshot-300", "300 DPI", "300"),
        ] {
            settings = settings.child(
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
                .px(px(5.))
                .child(if layout.compact { short } else { label }),
            );
        }
        let settings = settings.child(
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
            .px(px(5.))
            .child(engine),
        );
        let mut actions = row();
        for (translate, id, glyph, text) in [
            (false, "snapshot-ocr", "\u{e8d2}", tr("识别文字")),
            (true, "snapshot-translate", "\u{e8f2}", tr("截图翻译")),
        ] {
            actions = actions.child(
                self.header_button(
                    (id, glyph, text),
                    None,
                    false,
                    c,
                    move |r, w, cx| r.submit_snapshot_ocr(translate, w, cx),
                    cx,
                )
                .w(px(layout.button))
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
        for (save, id, glyph, tip) in [
            (false, "snapshot-copy", "\u{e8c8}", copy_tip),
            (true, "snapshot-save", "\u{e74e}", save_tip),
        ] {
            actions = actions.child(
                self.header_button(
                    (id, glyph, tip),
                    None,
                    false,
                    c,
                    move |r, w, cx| r.submit_snapshot(save, w, cx),
                    cx,
                )
                .w(px(layout.button))
                .when(!ready, |d| d.opacity(0.4).cursor_default()),
            );
        }
        let actions = actions.child(
            self.header_button(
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
            )
            .w(px(layout.button)),
        );
        let bar = div()
            .id("snapshot-bar")
            .max_w_full()
            .flex_none()
            .px(px(6.))
            .py(px(3.))
            .flex()
            .gap(px(TOOLS_GAP))
            .items_center()
            .when(layout.stacked, |d| d.flex_col())
            .text_size(size)
            .line_height(px(26.))
            .whitespace_nowrap()
            .rounded(px(8.))
            .bg(c.paper)
            .border_1()
            .border_color(c.line)
            .shadow_md()
            .occlude()
            .cursor_default()
            .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(hint.clone(), c)).into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(settings)
            .when(!layout.stacked, |d| d.child(divider()))
            .child(actions);
        div()
            .absolute()
            .top(px(10.))
            .left_0()
            .right_0()
            .px(px(8.))
            .flex()
            .justify_center()
            .child(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptureLayout, Region};

    #[test]
    fn capture_strip_reserves_actions_before_fitting_the_hint() {
        let wide = CaptureLayout::new(850., 230., 100.);
        assert!(!wide.stacked && !wide.compact);
        assert!(wide.hint_room > 250.);
        let single = CaptureLayout::new(410., 230., 100.);
        assert!(!single.stacked && single.compact);
        assert_eq!(single.button, 28.);
        let narrow = CaptureLayout::new(240., 230., 100.);
        assert!(narrow.stacked && narrow.compact);
        let small_type = CaptureLayout::new(240., 130., 70.);
        assert!(small_type.stacked && !small_type.compact);
    }

    #[test]
    fn quick_actions_never_cover_the_selection_or_the_two_row_strip() {
        let wide = CaptureLayout::new(700., 155., 70.);
        let split = CaptureLayout::new(275., 155., 70.);
        assert_eq!(wide.mini_top(45., 200., 300.), Some(206.));
        assert_eq!(wide.mini_top(104., 295., 300.), Some(64.));
        assert_eq!(split.mini_top(104., 295., 300.), None);
        assert_eq!(split.mini_top(153., 295., 300.), Some(113.));
        assert_eq!(split.mini_top(-90., 410., 300.), None);
    }

    #[test]
    fn capture_strip_preserves_all_five_buttons_on_small_panes() {
        for pane in 140..=560 {
            let pane = pane as f32;
            let layout = CaptureLayout::new(pane, 155., 59.);
            assert!(layout.hint_room >= 0.);
            let buttons = 5. * layout.button + 4. * super::TOOLS_GAP;
            assert!(buttons + 30. <= pane + 0.01);
            if !layout.stacked {
                let labels = if layout.compact { 59. } else { 155. };
                assert!(buttons + 30. + 44. + labels + super::DIVIDER <= pane);
            }
        }
    }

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
