use super::{MarkdownWindow, ThemeColors, section_hdr};
use crate::i18n::tr;
use crate::icons::{icon_colored, icon_px};
use crate::md2typst::{TemplateConfig, templates::builtin_previews};
use gpui::{
    App, Context, Div, FontWeight, Image, ImageFormat, Render, Window, div, img, prelude::*, px,
    rems, rgb,
};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
};

// Give GPUI stable image IDs across renders and window openings. A user copy
// can change independently of its base, so it never borrows the base's sample.
fn sample(tpl: &TemplateConfig) -> Option<Arc<Image>> {
    if !tpl.builtin {
        return None;
    }
    static SAMPLES: OnceLock<HashMap<&'static str, Arc<Image>>> = OnceLock::new();
    SAMPLES
        .get_or_init(|| {
            builtin_previews()
                .map(|(id, png)| {
                    (
                        id,
                        Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())),
                    )
                })
                .collect()
        })
        .get(tpl.id.as_str())
        .cloned()
}

pub(super) fn thumbnail(tpl: &TemplateConfig, width: f32, c: ThemeColors) -> Div {
    let frame = div()
        .flex_none()
        .w(px(width))
        .h(px(width * 1.414))
        .rounded(px(3.))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(c.line))
        .bg(rgb(c.paper));
    if let Some(image) = sample(tpl) {
        frame.child(img(image).size_full())
    } else {
        frame
            .flex()
            .items_center()
            .justify_center()
            .child(icon_px("\u{e8a5}", 15.).text_color(rgb(c.muted)))
    }
}

#[derive(Clone)]
struct SampleTip {
    name: String,
    description: String,
    page: Option<Arc<Image>>,
    colors: ThemeColors,
}

impl Render for SampleTip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.colors;
        // Reserve room for the title and wrapped description before sizing the sample.
        let available = f32::from(window.viewport_size().height) - 62.;
        let line = f32::from(window.rem_size()) * 0.75 * 1.3;
        let lines = ((available - 148.) / line).floor().clamp(3., 7.) as usize;
        let w = ((available - line * lines as f32) / 1.414).clamp(96., 180.);
        let width = (window.rem_size() * 15.).clamp(px(248.), px(396.));
        div()
            .w(width)
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(7.))
            .rounded(px(8.))
            .shadow_md()
            .bg(rgb(c.panel))
            .border_1()
            .border_color(rgb(c.line))
            .text_color(rgb(c.ink))
            .text_size(rems(12. / 16.))
            .line_height(gpui::relative(1.3))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(2)
                    .child(self.name.clone()),
            )
            .when_some(self.page.clone(), |d, image| {
                d.child(
                    div()
                        .flex()
                        .justify_center()
                        .child(img(image).w(px(w)).h(px(w * 1.414)).rounded(px(3.))),
                )
            })
            .when(!self.description.is_empty(), |d| {
                d.child(
                    div()
                        .text_color(rgb(c.muted))
                        .line_clamp(lines - 2)
                        .child(self.description.clone()),
                )
            })
    }
}

pub(super) fn tip(
    tpl: &TemplateConfig,
    colors: ThemeColors,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + use<> {
    let content = SampleTip {
        name: tpl.display_name().to_string(),
        description: tpl.display_description().to_string(),
        page: sample(tpl),
        colors,
    };
    move |_, cx| cx.new(|_| content.clone()).into()
}

pub(super) fn chooser(win: &MarkdownWindow, c: ThemeColors, cx: &Context<MarkdownWindow>) -> Div {
    let mut root = div().flex().flex_col().gap(px(7.));
    let title = if win.queue.len() > 1 {
        "排版模板（整个队列）"
    } else {
        "排版模板"
    };
    let selected = win
        .templates
        .iter()
        .find(|t| t.id == win.selected_template_id);

    if let Some(tpl) = selected.filter(|_| !win.queue.is_empty()) {
        let expanded = win.choosing_template;
        root = root.pt(px(12.)).child(
            div()
                .id("md-current-template")
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .py(px(9.))
                .line_height(gpui::relative(1.4))
                .border_1()
                .rounded(px(8.))
                .border_color(rgb(if expanded { c.accent } else { c.line }))
                .bg(rgb(if expanded { c.selected } else { c.panel }))
                .hover(move |s| s.border_color(rgb(c.accent)))
                .focus(move |s| s.border_color(rgb(c.accent)))
                .tooltip(tip(tpl, c))
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.choosing_template = !expanded;
                    cx.notify();
                }))
                .child(thumbnail(tpl, 34., c))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(rems(11. / 16.))
                                .text_color(rgb(c.muted))
                                .child(tr(title)),
                        )
                        .child(
                            div()
                                .text_size(rems(13. / 16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(tpl.display_name().to_string()),
                        ),
                )
                .when(c.preview_columns > 1, |d| {
                    d.child(
                        div()
                            .text_size(rems(12. / 16.))
                            .text_color(rgb(c.accent))
                            .child(tr(if expanded {
                                "收起模板"
                            } else {
                                "更换模板"
                            })),
                    )
                })
                .child(icon_colored(
                    if expanded { "\u{e70e}" } else { "\u{e70d}" },
                    13.,
                    rgb(c.muted).into(),
                )),
        );
        if !expanded {
            return root;
        }
    } else {
        root = root.child(section_hdr(title, c));
    }
    let mut grid = div().grid().grid_cols(c.preview_columns).gap(px(8.));
    for (idx, tpl) in win.templates.iter().enumerate() {
        let active = tpl.id == win.selected_template_id;
        let id = tpl.id.clone();
        let detail = tpl.display_tags().first().map_or_else(
            || tr(if tpl.builtin { "内置" } else { "自定义" }).to_string(),
            Clone::clone,
        );
        grid = grid.child(
            div()
                .id(("tpl-pick", idx))
                .tab_index(0)
                .cursor_pointer()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .p(px(10.))
                .line_height(gpui::relative(1.38))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if active { c.accent } else { c.line }))
                .bg(rgb(if active { c.selected } else { c.panel }))
                .hover(move |s| s.border_color(rgb(c.accent)))
                .focus(move |s| s.border_color(rgb(c.ink)).underline())
                .tooltip(tip(tpl, c))
                .on_click(cx.listener(move |w, _, _, cx| w.select_template(id.clone(), cx)))
                .child(thumbnail(tpl, 44., c))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .line_clamp(2)
                                .text_size(rems(12. / 16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .when(active, |d| d.text_color(rgb(c.accent)))
                                .child(tpl.display_name().to_string()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .truncate()
                                        .text_size(rems(11. / 16.))
                                        .text_color(rgb(c.muted))
                                        .child(detail),
                                )
                                .when(active, |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(px(16.))
                                            .rounded_full()
                                            .bg(rgb(c.accent))
                                            .child(
                                                icon_px("\u{e73e}", 11.)
                                                    .text_color(rgb(c.on_accent)),
                                            ),
                                    )
                                }),
                        ),
                ),
        );
    }
    root.child(grid)
}
