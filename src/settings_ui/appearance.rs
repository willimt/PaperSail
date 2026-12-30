use super::*;

pub(super) fn section(
    reader: &Reader,
    colors: Colors,
    window: &Window,
    cx: &Context<Reader>,
) -> Div {
    let mut languages = choice_group(colors);
    for (label, language) in [("简体中文", Language::ZhCn), ("English", Language::En)] {
        languages = languages.child(choice(
            label,
            reader.prefs.language == language,
            colors,
            cx,
            move |r, cx| r.set_preference(cx, |p| p.language = language),
        ));
    }
    let columns = if window.viewport_size().width < px(650.) || colors.compact {
        2
    } else {
        4
    };
    let presets = [
        ("Zed", Palette::Zed),
        ("雾蓝", Palette::Fresh),
        ("暖墨", Palette::Ink),
        ("自定义", Palette::Custom),
    ];
    let palettes = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(8.))
        .pt(px(10.))
        .pb(px(12.))
        .children(presets.chunks(columns).map(|group| {
            div()
                .flex()
                .flex_none()
                .w_full()
                .min_h(px(82.))
                .gap(px(8.))
                .children(group.iter().map(|&(name, palette)| {
                    palette_preview(palette, name, &reader.prefs, colors, cx)
                }))
        }));
    let mut modes = choice_group(colors);
    for (name, appearance) in [
        ("跟随系统", Appearance::System),
        ("浅色", Appearance::Light),
        ("深色", Appearance::Dark),
    ] {
        modes = modes.child(choice(
            name,
            reader.prefs.appearance == appearance,
            colors,
            cx,
            move |r, cx| r.set_preference(cx, |p| p.appearance = appearance),
        ));
    }
    div()
        .flex()
        .flex_col()
        .child(section_label("工作区配色", colors))
        .child(palettes)
        .when(reader.prefs.palette == Palette::Custom, |d| {
            d.child(theme::editor(&reader.prefs.custom_theme, colors, cx))
        })
        .child(row(colors, "明暗模式", "PDF 页面保留文档原色。").child(modes))
        .child(row(colors, "界面语言", "").child(languages))
        .child(
            row_with_detail(
                colors,
                "界面字体",
                format!(
                    "{} · {} pt",
                    reader.prefs.ui_font, reader.prefs.ui_font_size
                ),
            )
            .child(
                button_style("选择字体和字号", false, colors)
                    .on_click(cx.listener(|r, _, w, cx| r.choose_ui_font(w, cx))),
            ),
        )
}
