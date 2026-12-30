use super::{Colors, window::SettingsWindow};
use crate::{
    i18n::tr,
    preferences::{CustomTheme, Palette},
    ui::Reader,
};
use gpui::{App, Context, Div, FontWeight, Stateful, Window, div, prelude::*, px, rgb};

#[derive(Clone, Copy)]
enum Channel {
    Surface,
    Accent,
}

impl Channel {
    fn label(self) -> &'static str {
        match self {
            Self::Surface => "界面底色",
            Self::Accent => "强调色",
        }
    }
}

pub(super) fn editor(theme: &CustomTheme, c: Colors, cx: &Context<Reader>) -> Div {
    let mut editor = div().flex().flex_col();
    let mut adjusted_accent = false;
    for dark in [false, true] {
        let raw = theme.variant(dark);
        let preview = Palette::Custom.resolve(theme, dark);
        adjusted_accent |= raw.accent != preview.accent;
        let defaults = CustomTheme::default().variant(dark);
        let name = if dark { "深色配色" } else { "浅色配色" };
        let heading = div()
            .flex()
            .min_h(px(24.))
            .flex_wrap()
            .gap(px(6.))
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(gpui::rems(12. / 16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(c.muted))
                    .child(tr(name)),
            )
            .when(raw != defaults, |d| {
                d.child(
                    super::button_style("还原颜色", false, c)
                        .min_h(px(22.))
                        .px(px(6.))
                        .on_click(cx.listener(move |r, _, window, cx| {
                            // The reset disappears after activation. Its next tab stop is the surface swatch.
                            window.focus_next();
                            r.set_preference(cx, |p| *p.custom_theme.variant_mut(dark) = defaults);
                        })),
                )
            });
        let sample = div()
            .w(px(35.))
            .h(px(28.))
            .flex_none()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(preview.line))
            .bg(rgb(preview.paper))
            .px(px(6.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(3.))
            .child(div().h(px(3.)).w(px(18.)).rounded_sm().bg(rgb(preview.ink)))
            .child(
                div()
                    .h(px(3.))
                    .w(px(11.))
                    .rounded_sm()
                    .bg(rgb(preview.accent)),
            );
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .child(sample)
            .child(swatch(dark, Channel::Surface, raw.surface, c))
            .child(swatch(dark, Channel::Accent, raw.accent, c));
        editor = editor.child(
            div()
                .id(if dark { "theme-dark" } else { "theme-light" })
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(5.))
                .py(px(10.))
                .border_b_1()
                .border_color(rgb(c.line))
                .child(heading)
                .child(controls),
        );
    }
    editor.when(adjusted_accent, |d| {
        d.child(
            div()
                .pt(px(5.))
                .text_size(gpui::rems(11. / 16.))
                .text_color(rgb(c.muted))
                .child(tr("强调色会按底色调整对比度，色值保留你的选择。")),
        )
    })
}

fn swatch(dark: bool, channel: Channel, color: u32, c: Colors) -> Stateful<Div> {
    div()
        .id(channel.label())
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .min_h(px(31.))
        .max_w(gpui::relative(1.))
        .px(px(8.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(c.line))
        .bg(rgb(c.paper))
        .cursor_pointer()
        .text_size(gpui::rems(12. / 16.))
        .hover(move |d| d.border_color(rgb(c.muted)).bg(rgb(c.panel)))
        .focus(move |d| d.border_color(rgb(c.accent)))
        .child(
            div()
                .size(px(16.))
                .flex_none()
                .rounded(px(3.))
                .border_1()
                .border_color(rgb(c.line))
                .bg(rgb(color)),
        )
        .child(tr(channel.label()))
        .child(
            div()
                .text_size(gpui::rems(11. / 16.))
                .text_color(rgb(c.muted))
                .child(format!("#{color:06X}")),
        )
        .on_click(move |_, w, cx| open_picker(dark, channel, color, w, cx))
}

fn open_picker(dark: bool, channel: Channel, color: u32, window: &mut Window, cx: &mut App) {
    let Some(settings) = window.root::<SettingsWindow>().flatten() else {
        return;
    };
    settings.update(cx, |s, cx| {
        if s.picking_color {
            return;
        }
        s.picking_color = true;
        let prefs = s.reader.read(cx).prefs.clone();
        let dialog = crate::color_picker::pick(window, cx, &prefs, color);
        cx.spawn(async move |this, cx| {
            let result = dialog.await;
            let _ = this.update(cx, |s, cx| {
                s.picking_color = false;
                s.reader.update(cx, |r, cx| match result {
                    Ok(Some(new_color)) if new_color != color => r.set_preference(cx, |p| {
                        let variant = p.custom_theme.variant_mut(dark);
                        match channel {
                            Channel::Surface => variant.surface = new_color,
                            Channel::Accent => variant.accent = new_color,
                        }
                    }),
                    Err(error) => {
                        r.message = crate::tr_format!(
                            "无法打开颜色选择器（{error}）。",
                            "Could not open the color picker ({error})."
                        );
                        cx.notify();
                    }
                    _ => {}
                });
            });
        })
        .detach();
    });
}
