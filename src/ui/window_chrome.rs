use super::{Colors, Reader, tabs::HeaderTip};
use crate::i18n::tr;
use gpui::{prelude::*, *};

const TOP_RESIZE_INSET: f32 = 4.;
pub(super) const ZEN_BAR_HEIGHT: f32 = 28.;

pub(crate) fn macos_traffic_light_spacer(window: &Window) -> Option<Div> {
    (cfg!(target_os = "macos") && !window.is_fullscreen())
        .then(|| div().w(px(76.)).h_full().flex_none())
}

impl Reader {
    pub(super) fn zen_title_bar(&self, c: Colors, window: &Window, cx: &Context<Self>) -> Div {
        div()
            .h(px(ZEN_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .pl(px(6.))
            .bg(c.canvas)
            .when_some(macos_traffic_light_spacer(window), |bar, spacer| {
                bar.child(spacer)
            })
            .child(self.header_button(
                ("exit-zen", "\u{e72b}", tr("退出禅模式（Esc）")),
                Some(tr("退出禅模式")),
                false,
                c,
                Self::toggle_zen,
                cx,
            ))
            .when(!window.is_fullscreen(), |bar| {
                bar.child(drag_region())
                    .child(caption_controls(c, window, cx))
            })
    }

    pub(crate) fn settings_titlebar(&self, window: &Window, cx: &Context<Self>) -> Div {
        self.tool_titlebar(tr("设置"), window, cx)
    }

    pub(crate) fn tool_titlebar(
        &self,
        title: &'static str,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let colors = self.colors(window);
        div()
            .h(px(34.))
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .bg(if window.is_window_active() {
                colors.chrome
            } else {
                colors.panel
            })
            .border_b_1()
            .border_color(colors.line)
            .when_some(macos_traffic_light_spacer(window), |bar, spacer| {
                bar.child(spacer)
            })
            .child(
                drag_region().child(
                    div()
                        .pl(px(14.))
                        .text_size(gpui::rems(13. / 16.))
                        .text_color(colors.ink)
                        .child(title),
                ),
            )
            .child(caption_controls(colors, window, cx))
    }
}

/// Only put non-interactive content in this region. The window manager owns
/// its drag, double-click, and system-menu gestures.
pub(super) fn drag_region() -> Div {
    div()
        .relative()
        .h_full()
        .min_w_0()
        .flex_1()
        .flex()
        .items_center()
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(TOP_RESIZE_INSET))
                .bottom_0()
                .window_control_area(WindowControlArea::Drag),
        )
}

pub(super) fn caption_controls(c: Colors, window: &Window, _: &Context<Reader>) -> Div {
    if cfg!(target_os = "macos") {
        return div().flex_none();
    }
    let maximized = window.is_maximized();
    let ink = if window.is_window_active() {
        c.ink
    } else {
        c.muted
    };
    let inset = if maximized { 0. } else { TOP_RESIZE_INSET };
    let mut controls = div().h_full().flex_none().flex();
    for (id, glyph, area) in [
        ("caption-minimize", "\u{e921}", WindowControlArea::Min),
        (
            "caption-maximize",
            if maximized { "\u{e923}" } else { "\u{e922}" },
            WindowControlArea::Max,
        ),
        ("caption-close", "\u{e8bb}", WindowControlArea::Close),
    ] {
        let is_close = area == WindowControlArea::Close;
        let native_hover = area == WindowControlArea::Max;
        controls = controls.child(
            div()
                .id(id)
                .relative()
                .w(px(46.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(ink)
                .hover(move |style| {
                    if is_close {
                        style.bg(rgb(0xc42b1c)).text_color(white())
                    } else {
                        style.bg(c.canvas).text_color(c.ink)
                    }
                })
                // Let Windows handle hover over Max for its snap layout flyout.
                // Other caption buttons show the same tooltip as our tools.
                .when(!native_hover, |d| {
                    d.on_mouse_move(|_, _, cx| cx.stop_propagation())
                })
                .child(crate::icons::icon_px(glyph, 11.))
                // Only the native hit area has a top inset so the entire button
                // can be painted while Windows keeps its resize edge.
                .child(
                    div()
                        .id("caption-hit")
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(inset))
                        .bottom_0()
                        .window_control_area(area)
                        .when(!native_hover, |d| {
                            d.tooltip(move |_, cx| {
                                let label = if is_close {
                                    tr("关闭")
                                } else {
                                    tr("最小化")
                                };
                                cx.new(|_| HeaderTip(label.into(), c)).into()
                            })
                        }),
                ),
        );
    }
    controls
}
