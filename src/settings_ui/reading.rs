use super::*;

pub(super) fn section(reader: &Reader, colors: Colors, cx: &Context<Reader>) -> Div {
    use crate::preferences::ViewMode::*;
    let mut views = choice_group(colors);
    for (label, mode) in [
        ("连续滚动", Continuous),
        ("单页", Single),
        ("双页", Facing),
        ("双页含封面", Cover),
    ] {
        views = views.child(choice(
            label,
            reader.prefs.default_view == mode,
            colors,
            cx,
            move |r, cx| r.set_preference(cx, |p| p.default_view = mode),
        ));
    }
    let mut choices = choice_group(colors);
    for (label, value) in [("75%", 75), ("100%", 100), ("125%", 125), ("150%", 150)] {
        choices = choices.child(choice(
            label,
            reader.prefs.default_zoom == value,
            colors,
            cx,
            move |r, cx| r.set_preference(cx, |p| p.default_zoom = value),
        ));
    }
    div()
        .flex()
        .flex_col()
        .child(section_label("页面显示", colors))
        .child(row(colors, "默认页面布局", "未记录阅读位置的文档采用此布局。").child(views))
        .child(row(colors, "默认缩放", "应用于没有已保存阅读位置的文档。").child(choices))
        .child(toggle(
            colors,
            "增强文字对比度",
            "让深色小字的细笔画更容易辨认。",
            reader.prefs.enhance_text,
            true,
            cx,
            |p, value| p.enhance_text = value,
        ))
        .child(toggle(
            colors,
            "LCD 次像素文字渲染",
            "启用 ClearType 风格次像素抗锯齿，提升低分屏下小字清晰度（开启时替代灰度文字增强）。",
            reader.prefs.lcd_text,
            false,
            cx,
            |p, value| p.lcd_text = value,
        ))
        .child(section_label("继续阅读", colors))
        .child(toggle(
            colors,
            "记住阅读位置",
            "再次打开同一份 PDF 时，恢复页内位置和缩放。",
            reader.prefs.remember_position,
            true,
            cx,
            |p, value| p.remember_position = value,
        ))
        .child(toggle(
            colors,
            "启动时恢复标签",
            "重新打开上次的文档，并选中离开时的标签。",
            reader.prefs.restore_on_startup,
            true,
            cx,
            |p, value| p.restore_on_startup = value,
        ))
}
