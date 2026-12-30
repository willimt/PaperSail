use super::*;
use crate::i18n::tr;

impl Reader {
    pub(super) fn property_rows(&self, colors: Colors) -> Div {
        let p = &self.properties;
        let row = |label: &'static str, value: String| {
            div()
                .flex()
                .flex_none()
                .gap(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(colors.hairline())
                .child(
                    div()
                        .w(rems(if crate::i18n::language().is_english() {
                            5.3
                        } else {
                            3.5
                        }))
                        .font_weight(FontWeight::MEDIUM)
                        .flex_none()
                        .text_color(colors.muted)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().overflow_hidden().child(value))
        };
        let mut rows = div()
            .flex_none()
            .flex()
            .flex_col()
            .text_size(crate::typography::LABEL);
        if let Some(path) = &self.path {
            rows = rows
                .child(row(
                    tr("文件"),
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ))
                .child(row(
                    tr("位置"),
                    path.parent().unwrap_or(path).to_string_lossy().into_owned(),
                ));
        }
        rows = rows.child(row(
            tr("格式"),
            crate::tr_format!(
                "PDF {}  ·  {} 页  ·  {:.2} MiB",
                "PDF {}  ·  Pages: {}  ·  {:.2} MiB",
                p.version,
                self.count,
                p.bytes as f64 / 1048576.
            ),
        ));
        if let Some((width, height)) = self.sizes.get(self.page) {
            rows = rows.child(row(
                tr("当前页面"),
                format!("{:.1} × {:.1} mm", width * 25.4 / 72., height * 25.4 / 72.),
            ));
        }
        for (label, value) in [
            (tr("标题"), &p.title),
            (tr("作者"), &p.author),
            (tr("主题"), &p.subject),
            (tr("创建工具"), &p.creator),
            (tr("生成程序"), &p.producer),
        ] {
            if !value.is_empty() {
                rows = rows.child(row(label, value.chars().take(400).collect()));
            }
        }
        if p.encrypted {
            for (label, bit) in [
                (tr("打印"), 4),
                (tr("复制文本"), 16),
                (tr("批注"), 32),
                (tr("填写表单"), 256),
            ] {
                rows = rows.child(row(
                    label,
                    if p.permissions & bit != 0 {
                        tr("允许")
                    } else {
                        tr("受限")
                    }
                    .into(),
                ));
            }
        }
        rows
    }
}
