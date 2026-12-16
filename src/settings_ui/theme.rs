use super::{Colors, window::SettingsWindow};
use crate::{
    i18n::tr,
    preferences::{CustomTheme, Palette},
    ui::Reader,
};
use gpui::{App, Context, Div, FontWeight, Stateful, Window, div, prelude::*, px, rgb};
use windows::Win32::{
    Foundation::{COLORREF, HWND},
    UI::Controls::Dialogs::{
        CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW, CommDlgExtendedError,
    },
};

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
            .min_h(px(22.))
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
                .py(px(7.))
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
        .min_h(px(28.))
        .px(px(8.))
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(c.line))
        .bg(rgb(c.paper))
        .cursor_pointer()
        .text_size(gpui::rems(12. / 16.))
        .hover(move |d| d.border_color(rgb(c.muted)).bg(rgb(c.panel)))
        .focus(move |d| d.border_color(rgb(c.accent)))
        .child(
            div()
                .size(px(14.))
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
        let Some(mut swatches) = s.picker_swatches.take() else {
            return;
        };
        // A common dialog pumps a native event loop. Keep that loop off the
        // GPUI thread and commit only if its owning settings view still exists.
        let task = cx.background_executor().spawn(async move {
            let mut dialog = CHOOSECOLORW {
                lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
                hwndOwner: HWND::default(),
                rgbResult: COLORREF(swap_red_blue(color)),
                lpCustColors: swatches.as_mut_ptr(),
                Flags: CC_RGBINIT | CC_FULLOPEN,
                ..Default::default()
            };
            let result = if unsafe { ChooseColorW(&mut dialog) }.as_bool() {
                Ok(Some(swap_red_blue(dialog.rgbResult.0)))
            } else {
                let code = unsafe { CommDlgExtendedError() }.0;
                if code == 0 { Ok(None) } else { Err(code) }
            };
            (swatches, result)
        });
        cx.spawn(async move |this, cx| {
            let (swatches, result) = task.await;
            let _ = this.update(cx, |s, cx| {
                s.picker_swatches = Some(swatches);
                s.reader.update(cx, |r, cx| match result {
                    Ok(Some(new_color)) if new_color != color => r.set_preference(cx, |p| {
                        let variant = p.custom_theme.variant_mut(dark);
                        match channel {
                            Channel::Surface => variant.surface = new_color,
                            Channel::Accent => variant.accent = new_color,
                        }
                    }),
                    Err(code) => {
                        r.message = crate::tr_format!(
                            "无法打开颜色选择器（{code}）。",
                            "Could not open the color picker ({code})."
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

// COLORREF stores red in its least significant byte; GPUI uses 0xRRGGBB.
fn swap_red_blue(color: u32) -> u32 {
    color.swap_bytes() >> 8
}
