use crate::{
    find_input::{FindInput, QueryChanged},
    i18n::tr,
    preferences::Preferences,
    settings_ui::{
        corners,
        window::{
            NativeOwner, attach_to_owner, macos_traffic_light_position, native_handle,
            set_owner_enabled,
        },
    },
};
use futures_channel::oneshot;
use gpui::{prelude::*, *};

const PRESET_SWATCHES: [u32; 24] = [
    0xFFFFFF, 0xF8F9FA, 0xF4EFE6, 0xEAECEF, 0xD0D7DE, 0x6E7781, 0x24292F, 0x1F2328, 0x161B22,
    0x0D1117, 0x1E1E1E, 0x000000, 0xC92A2A, 0xE03131, 0xE67700, 0xD97706, 0x2B8A3E, 0x0F766E,
    0x1C7ED6, 0x2563EB, 0x3B5BDB, 0x7048E8, 0xAE3EC9, 0xA61E4D,
];

pub(crate) fn pick(
    owner: &Window,
    cx: &mut App,
    prefs: &Preferences,
    initial: u32,
) -> Task<Result<Option<u32>, String>> {
    let (tx, rx) = oneshot::channel();
    if let Err(e) = open(owner, cx, prefs.clone(), initial & 0x00FF_FFFF, tx) {
        return Task::ready(Err(e.to_string()));
    }
    cx.spawn(async move |_| Ok(rx.await.unwrap_or(None)))
}

fn open(
    owner: &Window,
    cx: &mut App,
    prefs: Preferences,
    initial: u32,
    tx: oneshot::Sender<Option<u32>>,
) -> gpui::Result<()> {
    let hwnd = native_handle(owner)?;
    let parent = owner.window_handle();
    let display = owner.display(cx);
    let screen = display.as_ref().map_or(owner.bounds(), |d| d.bounds());
    let extent = size(
        px(420.).min(screen.size.width),
        px(390.).min(screen.size.height),
    );
    let center = owner.bounds().center();
    let origin = point(
        (center.x - extent.width * 0.5).clamp(screen.left(), screen.right() - extent.width),
        (center.y - extent.height * 0.5).clamp(screen.top(), screen.bottom() - extent.height),
    );
    let options = WindowOptions {
        kind: WindowKind::Floating,
        show: !cfg!(windows),
        focus: !cfg!(windows),
        is_minimizable: false,
        is_resizable: false,
        display_id: display.map(|d| d.id()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, extent))),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("{} · PaperSail", tr("选择颜色")).into()),
            appears_transparent: true,
            traffic_light_position: macos_traffic_light_position(),
        }),
        ..Default::default()
    };
    let handle = cx.open_window(options, move |_, cx| {
        cx.new(|cx| ColorPicker::new(prefs, initial, tx, cx))
    })?;
    handle.update(cx, |p, w, cx| {
        let child = match attach_to_owner(w, hwnd) {
            Ok(h) => h,
            Err(e) => {
                w.remove_window();
                return Err(e);
            }
        };
        p.owner = Some(hwnd);
        p._corners = corners::apply(child, w, cx);
        set_owner_enabled(hwnd, false);
        cx.on_release(move |_, cx| {
            cx.defer(move |cx| {
                let _ = parent.update(cx, |_, w, _| {
                    if native_handle(w).ok() == Some(hwnd) {
                        set_owner_enabled(hwnd, true);
                        w.activate_window();
                    }
                });
            });
        })
        .detach();
        w.activate_window();
        w.focus(&p.hex.focus_handle(cx));
        Ok(())
    })?
}

pub(crate) fn u32_to_rgb(color: u32) -> [u8; 3] {
    [
        ((color >> 16) & 0xff) as u8,
        ((color >> 8) & 0xff) as u8,
        (color & 0xff) as u8,
    ]
}

pub(crate) fn rgb_to_u32([r, g, b]: [u8; 3]) -> u32 {
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
}

pub(crate) fn parse_hex_color(input: &str) -> Option<u32> {
    let hex = input.trim().strip_prefix('#').unwrap_or(input.trim());
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

struct ColorPicker {
    prefs: Preferences,
    owner: Option<NativeOwner>,
    initial: u32,
    current: u32,
    hex: Entity<FindInput>,
    syncing_hex: bool,
    tx: Option<oneshot::Sender<Option<u32>>>,
    _corners: Option<Subscription>,
}

impl ColorPicker {
    fn new(
        prefs: Preferences,
        initial: u32,
        tx: oneshot::Sender<Option<u32>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let hex = cx.new(|cx| {
            FindInput::field(
                format!("#{:06X}", initial & 0x00FF_FFFF),
                "#RRGGBB",
                false,
                cx,
            )
        });
        cx.subscribe(&hex, |this, input, _: &QueryChanged, cx| {
            if this.syncing_hex {
                return;
            }
            if let Some(parsed) = parse_hex_color(input.read(cx).value()) {
                this.current = parsed;
                cx.notify();
            }
        })
        .detach();
        Self {
            prefs,
            owner: None,
            initial,
            current: initial,
            hex,
            syncing_hex: false,
            tx: Some(tx),
            _corners: None,
        }
    }

    fn set_color(&mut self, color: u32, cx: &mut Context<Self>) {
        let masked = color & 0x00FF_FFFF;
        self.current = masked;
        self.syncing_hex = true;
        self.hex.update(cx, |input, cx| {
            input.set_value(&format!("#{masked:06X}"), cx)
        });
        self.syncing_hex = false;
        cx.notify();
    }

    fn nudge_channel(&mut self, idx: usize, delta: i16, cx: &mut Context<Self>) {
        let mut channels = u32_to_rgb(self.current);
        channels[idx] = (i16::from(channels[idx]) + delta).clamp(0, 255) as u8;
        self.set_color(rgb_to_u32(channels), cx);
    }

    fn close(&mut self, w: &mut Window) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(None);
        }
        if let Some(hwnd) = self.owner {
            set_owner_enabled(hwnd, true);
        }
        w.remove_window();
    }

    fn apply(&mut self, w: &mut Window, cx: &App) {
        let chosen = parse_hex_color(self.hex.read(cx).value()).unwrap_or(self.current);
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Some(chosen));
        }
        if let Some(hwnd) = self.owner {
            set_owner_enabled(hwnd, true);
        }
        w.remove_window();
    }

    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.hex.read(cx).is_composing() {
            return;
        }
        match e.keystroke.key.as_str() {
            "escape" => self.close(w),
            "enter" => self.apply(w, cx),
            "tab" => {
                if e.keystroke.modifiers.shift {
                    w.focus_prev()
                } else {
                    w.focus_next()
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for ColorPicker {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::typography::apply_size(w, self.prefs.ui_font_size);
        let dark = self.prefs.uses_dark(matches!(
            w.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ));
        let c = self.prefs.palette.resolve(&self.prefs.custom_theme, dark);
        let paper = rgb(c.paper);
        let panel = rgb(c.panel);
        let ink = rgb(c.ink);
        let muted = rgb(c.muted);
        let line = rgb(c.line);
        let accent = rgb(c.accent);
        let rgb_vals = u32_to_rgb(self.current);
        let hex_valid = parse_hex_color(self.hex.read(cx).value()).is_some();

        let mut grid = div().flex().flex_wrap().gap(px(6.));
        for (idx, swatch) in PRESET_SWATCHES.into_iter().enumerate() {
            let active = swatch == self.current;
            grid = grid.child(
                div()
                    .id(("color-swatch", idx))
                    .tab_index(0)
                    .size(px(24.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if active { accent } else { line })
                    .bg(rgb(swatch))
                    .cursor_pointer()
                    .hover(move |d| d.border_color(ink))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_color(swatch, cx))),
            );
        }

        let mut channels = div().flex().flex_col().gap(px(7.));
        for (idx, label, bar_color) in [
            (0usize, "R", 0xD93838u32),
            (1usize, "G", 0x2F9E44u32),
            (2usize, "B", 0x1971C2u32),
        ] {
            let value = rgb_vals[idx];
            let pct = f32::from(value) / 255.0;
            let step_btn = |id: (&'static str, usize), text: &'static str, delta: i16| {
                div()
                    .id(id)
                    .h(px(22.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(line)
                    .bg(panel)
                    .text_size(rems(11. / 16.))
                    .cursor_pointer()
                    .hover(move |d| d.bg(rgb(c.selected)))
                    .child(text)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.nudge_channel(idx, delta, cx);
                    }))
            };
            channels = channels.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .w(px(14.))
                            .text_size(rems(12. / 16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child(label),
                    )
                    .child(step_btn(("ch-m16", idx), "-16", -16))
                    .child(step_btn(("ch-m1", idx), "-1", -1))
                    .child(
                        div()
                            .flex_1()
                            .h(px(8.))
                            .rounded_full()
                            .bg(panel)
                            .border_1()
                            .border_color(line)
                            .overflow_hidden()
                            .child(div().h_full().w(relative(pct)).bg(rgb(bar_color))),
                    )
                    .child(step_btn(("ch-p1", idx), "+1", 1))
                    .child(step_btn(("ch-p16", idx), "+16", 16))
                    .child(
                        div()
                            .w(px(28.))
                            .text_right()
                            .text_size(rems(12. / 16.))
                            .child(value.to_string()),
                    ),
            );
        }

        let button = |id, label: &'static str| {
            div()
                .id(id)
                .h(px(28.))
                .px_3()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .child(tr(label))
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(4.))
            .border_1()
            .border_color(line)
            .bg(paper)
            .font_family(self.prefs.ui_font.clone())
            .text_size(rems(13. / 16.))
            .text_color(ink)
            .on_key_down(cx.listener(Self::key))
            .child(
                div()
                    .h(px(37.))
                    .flex_none()
                    .px_3()
                    .flex()
                    .items_center()
                    .bg(rgb(c.chrome))
                    .border_b_1()
                    .border_color(line)
                    .when(cfg!(target_os = "macos") && !w.is_fullscreen(), |d| {
                        d.child(div().w(px(64.)).h_full().flex_none())
                    })
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .font_weight(FontWeight::MEDIUM)
                            .window_control_area(WindowControlArea::Drag)
                            .when(cfg!(target_os = "linux"), |d| {
                                d.on_mouse_down(MouseButton::Left, |_, window, _| {
                                    window.start_window_move();
                                })
                            })
                            .child(
                                div()
                                    .size(px(14.))
                                    .rounded(px(3.))
                                    .border_1()
                                    .border_color(line)
                                    .bg(rgb(self.current)),
                            )
                            .child(tr("选择颜色")),
                    )
                    .child(
                        div()
                            .id("dismiss-color-picker")
                            .px_2()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_color(muted)
                            .hover(|d| d.bg(rgb(c.selected)))
                            .child("×")
                            .on_click(cx.listener(|this, _, w, _| this.close(w))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .rounded(px(5.))
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(line)
                                    .child(div().w(px(32.)).h(px(32.)).bg(rgb(self.initial)))
                                    .child(div().w(px(32.)).h(px(32.)).bg(rgb(self.current))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(32.))
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if hex_valid { line } else { rgb(0xC92A2A) })
                                    .bg(panel)
                                    .child(self.hex.clone()),
                            ),
                    )
                    .child(grid)
                    .child(channels),
            )
            .child(
                div()
                    .h(px(45.))
                    .flex_none()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .border_t_1()
                    .border_color(line)
                    .bg(panel)
                    .child(
                        button("cancel-color", "取消")
                            .border_1()
                            .border_color(line)
                            .hover(|d| d.bg(rgb(c.selected)))
                            .on_click(cx.listener(|this, _, w, _| this.close(w))),
                    )
                    .child(
                        button("apply-color", "确定")
                            .bg(accent)
                            .text_color(rgb(c.on_accent))
                            .on_click(cx.listener(|this, _, w, cx| this.apply(w, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::std::prelude::v1::test]
    fn hex_color_parsing_and_rgb_conversions_round_trip() {
        assert_eq!(parse_hex_color("#1a2B3c"), Some(0x1A2B3C));
        assert_eq!(parse_hex_color("  00ff88 "), Some(0x00FF88));
        assert_eq!(parse_hex_color("#12345"), None);
        assert_eq!(parse_hex_color("#GGGGGG"), None);

        let rgb_bytes = u32_to_rgb(0x1A2B3C);
        assert_eq!(rgb_bytes, [0x1A, 0x2B, 0x3C]);
        assert_eq!(rgb_to_u32(rgb_bytes), 0x1A2B3C);
    }
}
