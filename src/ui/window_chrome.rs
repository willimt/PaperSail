use super::{Colors, Reader, tabs::HeaderTip};
use crate::i18n::tr;
use gpui::{prelude::*, *};

const TOP_RESIZE_INSET: f32 = 4.;
const CAPTION_BUTTON_WIDTH: f32 = 46.;
const TRAFFIC_LIGHT_WIDTH: f32 = 76.;
pub(super) const ZEN_BAR_HEIGHT: f32 = 28.;

fn has_caption_buttons(window: &Window) -> bool {
    !cfg!(target_os = "macos")
        && !(cfg!(target_os = "linux")
            && matches!(window.window_decorations(), Decorations::Server))
}

pub(super) fn caption_width(window: &Window) -> f32 {
    if has_caption_buttons(window) {
        3. * CAPTION_BUTTON_WIDTH
    } else {
        0.
    }
}

pub(super) fn traffic_light_width(window: &Window) -> f32 {
    if cfg!(target_os = "macos") && !window.is_fullscreen() {
        TRAFFIC_LIGHT_WIDTH
    } else {
        0.
    }
}

pub(crate) fn macos_traffic_light_spacer(window: &Window) -> Option<Div> {
    let width = traffic_light_width(window);
    (width > 0.).then(|| div().w(px(width)).h_full().flex_none())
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
                None,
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
            .h(px(super::header::HEIGHT))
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
            .border_color(colors.hairline())
            .when_some(macos_traffic_light_spacer(window), |bar, spacer| {
                bar.child(spacer)
            })
            .child(
                drag_region().child(
                    div()
                        .pl(px(14.))
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_size(crate::typography::BODY)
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
                .top(px(if cfg!(windows) { TOP_RESIZE_INSET } else { 0. }))
                .bottom_0()
                .window_control_area(WindowControlArea::Drag)
                .when(cfg!(target_os = "linux"), |d| {
                    d.on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count >= 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                }),
        )
}

pub(super) fn caption_controls(c: Colors, window: &Window, _: &Context<Reader>) -> Div {
    if !has_caption_buttons(window) {
        return div().flex_none();
    }
    let maximized = window.is_maximized();
    let ink = if window.is_window_active() {
        c.ink
    } else {
        c.muted
    };
    let inset = if cfg!(windows) && !maximized {
        TOP_RESIZE_INSET
    } else {
        0.
    };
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
        let native_hover = cfg!(windows) && area == WindowControlArea::Max;
        controls = controls.child(
            div()
                .id(id)
                .relative()
                .w(px(CAPTION_BUTTON_WIDTH))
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
                .child(crate::icons::icon_px(glyph, 10.))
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
                        .when(cfg!(target_os = "linux"), |d| {
                            d.cursor_pointer()
                                .on_click(move |_, window, cx| match area {
                                    WindowControlArea::Min => window.minimize_window(),
                                    WindowControlArea::Max => window.zoom_window(),
                                    WindowControlArea::Close => {
                                        let handle = window.window_handle();
                                        cx.defer(move |cx| {
                                            if let Some(ws) = handle.downcast::<crate::ui::Workspace>()
                                        {
                                            let _ = ws.update(cx, |ws, window, cx| {
                                                if ws.request_close(None, window, cx) {
                                                    window.remove_window();
                                                }
                                            });
                                        } else if let Some(settings) = handle
                                            .downcast::<crate::settings_ui::window::SettingsWindow>(
                                        ) {
                                            let _ = settings.update(cx, |s, window, cx| {
                                                s.close_window(window, cx);
                                            });
                                        } else if let Some(md) =
                                            handle.downcast::<crate::ui::md2typst::MarkdownWindow>()
                                        {
                                            let _ = md.update(cx, |m, window, cx| {
                                                m.close_window(window, cx);
                                            });
                                        } else {
                                            let _ = handle.update(cx, |_, window, _| {
                                                window.remove_window();
                                            });
                                        }
                                        });
                                    }
                                    WindowControlArea::Drag => {}
                                })
                        })
                        .when(!native_hover, |d| {
                            d.tooltip(move |_, cx| {
                                let label = match area {
                                    WindowControlArea::Close => tr("关闭"),
                                    WindowControlArea::Max => {
                                        if maximized {
                                            tr("还原")
                                        } else {
                                            tr("最大化")
                                        }
                                    }
                                    _ => tr("最小化"),
                                };
                                cx.new(|_| HeaderTip(label.into(), c)).into()
                            })
                        }),
                ),
        );
    }
    controls
}
