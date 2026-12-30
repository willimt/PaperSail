use crate::{
    find_input::FindInput,
    i18n::{Language, set_language, tr},
    preferences::{Appearance, HighlightColor, Palette, Preferences, data_dir},
    session::Session,
    typography::{BODY, CAPTION, HEADING, LABEL},
    ui::{Reader, ScrollBar},
};
use gpui::{
    AnyElement, Context, Div, Entity, Focusable, FontWeight, PathPromptOptions, PromptButton,
    PromptLevel, SharedString, Stateful, Window, WindowAppearance, div, prelude::*, px, rgb,
};
pub(crate) mod ai;
mod annotations;
mod appearance;
pub(crate) mod corners;
pub(crate) mod lookup;
mod privacy;
mod reading;
mod shortcuts;
mod theme;
pub(crate) mod updates;
pub(crate) mod window;

struct SettingsCategory {
    label: &'static str,
    icon: &'static str,
    keywords: &'static str,
}

impl SettingsCategory {
    fn matches(&self, query: &str) -> bool {
        query
            .split_whitespace()
            .all(|word| self.label.contains(word) || self.keywords.contains(word))
    }
}

pub(crate) const AI_SECTION: usize = 4;
pub(crate) const SHORTCUTS_SECTION: usize = 6;
pub(crate) const UPDATES_SECTION: usize = 7;

const CATEGORIES: [SettingsCategory; 8] = [
    SettingsCategory {
        label: "外观",
        icon: "\u{e771}",
        keywords: "字体 字号 font family text size 界面语言 简体中文 英文 英语 工作区配色 自定义主题 编辑颜色 界面底色 强调色 恢复默认颜色 zed 雾蓝 暖墨 明暗模式 跟随系统 浅色 深色 appearance theme custom palette edit background surface accent reset colors colour rgb hex interface language english simplified chinese workspace colors mist blue warm ink color mode system light dark",
    },
    SettingsCategory {
        label: "阅读",
        icon: "\u{e736}",
        keywords: "新文档 页面显示 默认页面布局 连续滚动 单页 双页含封面 默认缩放 75% 100% 125% 150% 增强文字对比度 LCD 次像素 ClearType 正文 字体 小字 清晰度 细笔画 模糊 继续阅读 记住阅读位置 启动时恢复标签 恢复上次的文档标签 reading new documents page display default page layout continuous scroll single page two pages with cover default zoom enhance text contrast lcd subpixel cleartype sharpness legibility small fonts resume reading remember reading position restore tabs on startup",
    },
    SettingsCategory {
        label: "批注与手写签名",
        icon: "\u{e70f}",
        keywords: "默认高亮颜色 黄色 绿色 粉色 画笔颜色 墨黑 朱红 靛蓝 松绿 画笔线宽 细线 粗线 常用手写签名 签名位置 签名一 签名二 签名三 清空画板 保存签名 载入签名 删除签名 annotations handwritten signatures markup tools default highlight color pen ink vermilion indigo pine stroke width thin thick yellow green pink signature slot clear pad save load delete",
    },
    SettingsCategory {
        label: "词典与查词",
        icon: "\u{e82d}",
        keywords: "双击英文单词查词 右键查词 短语 术语 单词翻译 中文释义 sumatra 英汉词典 汉语词典 内置词库 重试 匹配单词原形 显示音标 自定义词表 导入词表 移除自定义词表 tsv dictionary local dictionaries word lookup phrase term right-click ctrl+shift+d look up words on double-click english–chinese definition download retry match base forms show phonetic symbols custom word list import remove",
    },
    SettingsCategory {
        label: "AI 与翻译",
        icon: "\u{e8c1}",
        keywords: "ai 翻译 大模型 第三方 openai deepseek openrouter ollama api key 密钥 base url model 模型 prompt 提示词 划词工具条 附注 目标语言 自动互译 ocr 截图 识别 视觉 侧边栏 windows vision screenshot sidebar translation llm endpoint secret dpapi floating toolbar",
    },
    SettingsCategory {
        label: "文件与隐私",
        icon: "\u{e72e}",
        keywords: "最近打开 移除 单条 清除阅读记录 批注草稿 清理残留草稿 默认 pdf 应用 打开方式 设置默认应用 本机数据目录 打开目录 离线阅读 历史 files privacy reading history recent files remove clear annotation drafts clean unused storage system set default pdf app data folder open folder offline reading",
    },
    shortcuts::CATEGORY,
    SettingsCategory {
        label: "更新与关于",
        icon: "\u{e946}",
        keywords: "papersail 版本更新 github 仓库 打开仓库 版权 willimt 自动检查更新 更新清单地址 安装增量更新 立即重启 跳过此版本 更新日志 发布说明 release notes skip version 第三方许可 查看许可 updates about software updates check for updates automatically manifest url install update restart github repository copyright project open repository third-party licenses view licenses",
    },
];

fn matching_categories<'a>(
    query: &'a str,
    shortcuts: &'a crate::shortcuts::ShortcutOverrides,
) -> impl Iterator<Item = (usize, &'static SettingsCategory)> + 'a {
    CATEGORIES
        .iter()
        .enumerate()
        .filter(move |(index, category)| {
            category.matches(query)
                || (*index == SHORTCUTS_SECTION && shortcuts::has_match(query, shortcuts))
        })
}

// Protect the description column when larger text leaves too little room for
// the segmented controls. Even a maximized window caps the body at 760 px.
fn compact_settings(width: f32, rem: f32, english: bool) -> bool {
    let (navigation, body_rem) = if english { (204., 33.) } else { (184., 27.) };
    (width - navigation - 52.).min(760.) < body_rem * rem.max(16.)
}

// Navigation padding and the scrollbar rail are outside the selection.
fn navigation_metrics(widest: f32, font_size: f32, preferred: f32, width: f32) -> (f32, bool) {
    let with_icons = widest + font_size + 48.;
    let available = (width * 0.36).min((width - 328.).max(150.));
    (
        with_icons.max(preferred).min(available),
        with_icons <= available,
    )
}

fn navigation_layout(prefs: &Preferences, window: &Window, compact: bool) -> (gpui::Pixels, bool) {
    // Measure the selected (heavier) label so switching categories never
    // changes the position of the content. Narrow windows allow wrapping.
    let font_size = window.rem_size() * (13. / 16.);
    let mut font = gpui::font(prefs.ui_font.clone());
    font.weight = FontWeight::SEMIBOLD;
    let widest = CATEGORIES
        .iter()
        .map(|category| {
            let label = tr(category.label);
            let mut run = window.text_style().to_run(label.len());
            run.font = font.clone();
            window
                .text_system()
                .shape_line(label.into(), font_size, &[run], None)
                .width
        })
        .max()
        .unwrap_or_default();
    let preferred = if compact {
        150.
    } else if prefs.language.is_english() {
        204.
    } else {
        184.
    };
    let (width, icons) = navigation_metrics(
        widest.into(),
        font_size.into(),
        preferred,
        window.viewport_size().width.into(),
    );
    (px(width), icons)
}

#[derive(Clone, Copy)]
struct Colors {
    paper: u32,
    panel: u32,
    text: u32,
    muted: u32,
    line: u32,
    selected: u32,
    accent: u32,
    on_accent: u32,
    dark: bool,
    compact: bool,
}

impl Colors {
    fn new(prefs: &Preferences, window: &Window) -> Self {
        let dark = prefs.uses_dark(matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ));
        let palette = prefs.palette.resolve(&prefs.custom_theme, dark);
        Self {
            paper: palette.paper,
            panel: palette.panel,
            text: palette.ink,
            muted: palette.muted,
            line: palette.line,
            selected: palette.selected,
            accent: palette.accent,
            on_accent: palette.on_accent,
            dark,
            compact: compact_settings(
                window.viewport_size().width.into(),
                window.rem_size().into(),
                prefs.language.is_english(),
            ),
        }
    }
}

fn button(
    label: &'static str,
    selected: bool,
    colors: Colors,
    cx: &Context<Reader>,
    action: impl Fn(&mut Reader, &mut Context<Reader>) + 'static,
) -> AnyElement {
    button_style(label, selected, colors)
        .on_click(cx.listener(move |reader, _, _, cx| action(reader, cx)))
        .into_any_element()
}

fn control_style_id(
    id: &'static str,
    label: &'static str,
    selected: bool,
    colors: Colors,
    hover_border: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .tab_index(0)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(29.))
        .max_w(gpui::relative(1.))
        .line_height(gpui::relative(1.35))
        .py(px(4.))
        .px(px(10.))
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(LABEL)
        .border_1()
        .border_color(rgb(if selected { colors.accent } else { colors.line }))
        .bg(rgb(if selected {
            colors.selected
        } else {
            colors.paper
        }))
        .text_color(rgb(if selected { colors.accent } else { colors.text }))
        .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
        .active(move |s| s.bg(rgb(colors.selected)).border_color(rgb(colors.accent)))
        .hover(move |style| {
            style
                .bg(rgb(colors.selected))
                .border_color(rgb(hover_border))
        })
        .focus(move |style| {
            style
                .border_color(rgb(colors.accent))
                .text_color(rgb(colors.accent))
                .underline()
        })
        .child(tr(label))
}

fn control_style(
    label: &'static str,
    selected: bool,
    colors: Colors,
    hover_border: u32,
) -> Stateful<Div> {
    control_style_id(label, label, selected, colors, hover_border)
}

fn button_style(label: &'static str, selected: bool, colors: Colors) -> Stateful<Div> {
    control_style(label, selected, colors, colors.muted)
}

fn button_style_id(
    id: &'static str,
    label: &'static str,
    selected: bool,
    colors: Colors,
) -> Stateful<Div> {
    control_style_id(id, label, selected, colors, colors.muted)
}

fn choice_group(colors: Colors) -> Div {
    div()
        .min_w_0()
        .max_w(gpui::relative(1.))
        .flex()
        .flex_wrap()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(8.))
        .bg(rgb(colors.panel))
}

fn choice_style(label: &'static str, selected: bool, colors: Colors) -> Stateful<Div> {
    control_style(label, selected, colors, colors.line)
        .min_h(px(26.))
        .py(px(2.))
        .px(px(8.))
        .rounded(px(5.))
        .bg(rgb(if selected { colors.paper } else { colors.panel }))
        .border_color(rgb(if selected { colors.line } else { colors.panel }))
        .text_color(rgb(if selected {
            colors.accent
        } else {
            colors.muted
        }))
        .when(selected, |d| d.shadow_sm())
}

fn choice(
    label: &'static str,
    selected: bool,
    colors: Colors,
    cx: &Context<Reader>,
    action: impl Fn(&mut Reader, &mut Context<Reader>) + 'static,
) -> AnyElement {
    choice_style(label, selected, colors)
        .on_click(cx.listener(move |reader, _, _, cx| action(reader, cx)))
        .into_any_element()
}

fn color_choice(
    label: &'static str,
    selected: bool,
    [r, g, b]: [u8; 3],
    colors: Colors,
) -> Stateful<Div> {
    choice_style(label, selected, colors).gap(px(5.)).child(
        div()
            .size(px(9.))
            .rounded_full()
            .border_1()
            .border_color(rgb(colors.line))
            .bg(rgb(u32::from_be_bytes([0, r, g, b]))),
    )
}

fn row(colors: Colors, title: &'static str, hint: &'static str) -> Div {
    row_with_detail(colors, title, tr(hint))
}

fn row_with_detail(colors: Colors, title: &'static str, hint: impl Into<SharedString>) -> Div {
    let hint = hint.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .line_height(gpui::relative(1.42))
        .when(colors.compact, |d| d.flex_col().items_start().gap(px(8.)))
        .when(!colors.compact, |d| d.flex_wrap())
        .py(px(if colors.compact { 12. } else { 10. }))
        .border_b_1()
        .border_color(rgb(colors.line))
        .child(
            div()
                .when(colors.compact, |d| d.w_full())
                .when(!colors.compact, |d| d.flex_1().flex_basis(gpui::rems(10.)))
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(BODY)
                        .font_weight(FontWeight::MEDIUM)
                        .child(tr(title)),
                )
                .when(!hint.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(LABEL)
                            .text_color(rgb(colors.muted))
                            .child(hint),
                    )
                }),
        )
}

fn toggle(
    colors: Colors,
    title: &'static str,
    hint: &'static str,
    checked: bool,
    enabled: bool,
    cx: &Context<Reader>,
    change: fn(&mut Preferences, bool),
) -> Stateful<Div> {
    toggle_with_detail(colors, title, tr(hint), checked, enabled, cx, change)
}

fn toggle_with_detail(
    colors: Colors,
    title: &'static str,
    hint: impl Into<SharedString>,
    checked: bool,
    enabled: bool,
    cx: &Context<Reader>,
    change: fn(&mut Preferences, bool),
) -> Stateful<Div> {
    let track = crate::ui::switch_track(
        checked,
        colors.accent,
        colors.on_accent,
        colors.panel,
        colors.muted,
    );
    row_with_detail(
        Colors {
            compact: false,
            ..colors
        },
        title,
        hint,
    )
    .id(title)
    .flex_nowrap()
    .child(track)
    .when(enabled, |d| {
        d.tab_index(0)
            .cursor_pointer()
            .hover(move |s| s.bg(rgb(colors.panel)))
            .active(move |s| s.bg(rgb(colors.selected)))
            .focus(move |s| s.border_color(rgb(colors.accent)).bg(rgb(colors.selected)))
            .on_click(cx.listener(move |reader, _, _, cx| {
                reader.set_preference(cx, |p| change(p, !checked));
            }))
    })
    .when(!enabled, |d| d.opacity(0.55))
}

fn section_label(label: &'static str, colors: Colors) -> Div {
    div()
        .flex_none()
        .pt(px(16.))
        .pb(px(4.))
        .text_size(HEADING)
        .line_height(gpui::relative(1.32))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(colors.text))
        .child(tr(label))
}

fn palette_preview(
    palette: Palette,
    label: &'static str,
    prefs: &Preferences,
    colors: Colors,
    cx: &Context<Reader>,
) -> Stateful<Div> {
    let selected = prefs.palette == palette;
    let preview = palette.resolve(&prefs.custom_theme, colors.dark);
    let (paper, sidebar, surface, ink, line, accent) = (
        preview.paper,
        preview.panel,
        preview.canvas,
        preview.ink,
        preview.line,
        preview.accent,
    );
    let sample = div()
        .h(px(58.))
        .w_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(rgb(colors.line))
        .child(
            div()
                .h(px(11.))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(3.))
                .px(px(5.))
                .bg(rgb(preview.chrome))
                .border_b_1()
                .border_color(rgb(line))
                .children(
                    [accent, preview.muted, line]
                        .map(|dot| div().size(px(3.)).rounded_full().bg(rgb(dot))),
                ),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .bg(rgb(surface))
                .child(
                    div()
                        .w(px(24.))
                        .h_full()
                        .bg(rgb(sidebar))
                        .border_r_1()
                        .border_color(rgb(line))
                        .child(
                            div()
                                .mt(px(7.))
                                .mx(px(4.))
                                .h(px(3.))
                                .rounded_sm()
                                .bg(rgb(accent)),
                        )
                        .children([14., 10.].map(|width| {
                            div()
                                .mt(px(5.))
                                .ml(px(4.))
                                .h(px(2.))
                                .w(px(width))
                                .bg(rgb(line))
                        })),
                )
                .child(
                    div().flex_1().flex().justify_center().pt(px(6.)).child(
                        div()
                            .w(px(48.))
                            .h_full()
                            .shadow_sm()
                            .bg(rgb(paper))
                            .border_1()
                            .border_color(rgb(line))
                            .p(px(5.))
                            .child(div().h(px(3.)).w(px(19.)).bg(rgb(ink)))
                            .child(div().mt(px(4.)).h(px(2.)).bg(rgb(line)))
                            .child(div().mt(px(3.)).h(px(2.)).bg(rgb(line))),
                    ),
                ),
        );
    div()
        .id(label)
        .tab_index(0)
        .min_w_0()
        .flex_1()
        .rounded(px(8.))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(if selected { colors.accent } else { colors.line }))
        .bg(rgb(if selected {
            colors.selected
        } else {
            colors.paper
        }))
        .cursor_pointer()
        .hover(move |s| s.border_color(rgb(colors.accent)))
        .focus(move |s| {
            s.bg(rgb(colors.selected))
                .border_color(rgb(colors.accent))
                .underline()
        })
        .on_click(
            cx.listener(move |reader, _, _, cx| reader.set_preference(cx, |p| p.palette = palette)),
        )
        .child(sample)
        .child(
            div()
                .min_h(px(29.))
                .px(px(8.))
                .line_height(gpui::relative(1.45))
                .gap(px(4.))
                .when(selected, |d| {
                    d.text_color(rgb(colors.accent))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .flex()
                .items_center()
                .justify_between()
                .text_size(LABEL)
                .child(tr(label))
                .when(selected, |d| {
                    d.child(settings_icon("\u{e73e}", colors.accent))
                }),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct SharedFilesFingerprint {
    session: Option<(u64, u64)>,
    prefs: Option<(u64, u64)>,
}

fn file_stamp(path: &std::path::Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64);
    Some((meta.len(), modified))
}

fn current_shared_fingerprint() -> SharedFilesFingerprint {
    let Ok(dir) = crate::preferences::data_dir() else {
        return SharedFilesFingerprint {
            session: None,
            prefs: None,
        };
    };
    SharedFilesFingerprint {
        session: file_stamp(&dir.join("session.json")),
        prefs: file_stamp(&dir.join("preferences.json")),
    }
}

pub(in crate::settings_ui) struct SettingsViewArgs<'a> {
    pub filter: &'a Entity<FindInput>,
    pub shortcut_editor: &'a Entity<shortcuts::ShortcutEditor>,
    pub section_scroll: &'a [gpui::ScrollHandle; CATEGORIES.len()],
    pub navigation_scroll: &'a gpui::ScrollHandle,
    pub settings_focus: &'a gpui::FocusHandle,
    pub draft_summary: Option<(usize, u64)>,
}

impl Reader {
    pub(crate) fn refresh_shared_data(&mut self, cx: &mut Context<Self>) {
        let fp = current_shared_fingerprint();
        if self.shared_fingerprint == Some(fp) {
            return;
        }
        self.shared_fingerprint = Some(fp);
        match Session::load() {
            Ok(latest) => self.session = latest,
            Err(error) => self.message = error,
        }
        match Preferences::load() {
            Ok(latest) => {
                let changed = latest != self.prefs;
                set_language(latest.language);
                updates::set_automatic(latest.auto_check_updates, cx);
                self.apply_preferences(latest.clone(), cx);
                if changed {
                    ai::sync_from_preferences(&latest, cx);
                    self.notify_settings_changed(cx);
                }
            }
            Err(error) => self.message = error,
        }
        cx.notify();
    }

    fn choose_ui_font(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let dialog = crate::typography::pick(
            w,
            cx,
            &self.prefs,
            self.prefs.ui_font.clone(),
            self.prefs.ui_font_size,
            (crate::typography::UI_MIN, crate::typography::UI_MAX),
        );
        cx.spawn_in(w, async move |this, cx| {
            let choice = dialog.await;
            let _ = this.update(cx, |r, cx| match choice {
                Ok(Some((family, size))) => r.set_preference(cx, |p| {
                    p.ui_font = family;
                    p.ui_font_size = size;
                }),
                Err(e) => {
                    r.message = e;
                    cx.notify();
                }
                Ok(None) => {}
            });
        })
        .detach();
    }

    fn clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(
            PromptLevel::Warning,
            tr("清除阅读记录？"),
            Some(tr("清除最近文件、阅读位置和启动恢复记录。当前标签可继续阅读，重新打开文件后才会再次记录。")),
            &[
                PromptButton::Cancel(tr("取消").into()),
                PromptButton::Ok(tr("清除").into()),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |reader, cx| reader.request_history_clear(cx));
            }
        })
        .detach();
    }

    pub(crate) fn try_set_preference(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Preferences),
    ) -> Result<(), String> {
        match Preferences::update(change) {
            Ok(next) => {
                set_language(next.language);
                updates::set_automatic(next.auto_check_updates, cx);
                self.apply_preferences(next, cx);
                self.message.clear();
                self.notify_settings_changed(cx);
                cx.notify();
                Ok(())
            }
            Err(error) => {
                self.message = error.clone();
                cx.notify();
                Err(error)
            }
        }
    }

    pub(crate) fn set_preference(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Preferences),
    ) {
        let _ = self.try_set_preference(cx, change);
    }

    pub(in crate::settings_ui) fn settings_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        args: SettingsViewArgs<'_>,
    ) -> Div {
        let SettingsViewArgs {
            filter,
            shortcut_editor,
            section_scroll,
            navigation_scroll,
            settings_focus,
            draft_summary,
        } = args;
        let colors = Colors::new(&self.prefs, window);
        let query = filter.read(cx).value().trim().to_lowercase();
        let matches: Vec<_> = matching_categories(&query, &self.prefs.shortcuts).collect();
        let current = matches
            .iter()
            .find(|(i, _)| *i == self.settings_tab)
            .or(matches.first())
            .map(|(i, _)| *i);
        let (nav_width, show_icons) = navigation_layout(&self.prefs, window, colors.compact);
        let search_focus = filter.focus_handle(cx);
        let click_focus = search_focus.clone();
        let clear_filter = filter.clone();
        let editor_search = shortcut_editor.clone();
        let search = div()
            .id("settings-search")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h((window.rem_size() * 1.55).max(px(32.)))
            .mr(px(9.))
            .px(px(7.))
            .rounded(px(7.))
            .bg(rgb(colors.paper))
            .border_1()
            .border_color(rgb(colors.line))
            .when(search_focus.is_focused(window), |d| {
                d.border_color(rgb(colors.accent))
            })
            .text_size(BODY)
            .on_click(cx.listener(move |_, _, window, cx| {
                editor_search.update(cx, |e, cx| {
                    e.cancel(cx);
                });
                window.focus(&click_focus);
            }))
            .when(show_icons, |d| {
                d.child(settings_icon("\u{e721}", colors.muted))
            })
            .child(div().flex_1().min_w_0().child(filter.clone()))
            .when(!filter.read(cx).value().is_empty(), |d| {
                d.child(
                    div()
                        .id("clear-settings-filter")
                        .tab_index(0)
                        .cursor_pointer()
                        .rounded(px(4.))
                        .px_1()
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .focus(move |s| s.border_color(rgb(colors.accent)))
                        .hover(move |s| s.bg(rgb(colors.selected)))
                        .on_click(cx.listener(move |_, _, window, cx| {
                            clear_filter.update(cx, |input, cx| input.clear(cx));
                            window.focus(&search_focus);
                        }))
                        .child(settings_icon("\u{e711}", colors.muted)),
                )
            });
        let mut sections = div()
            .id("settings-categories")
            .pr(px(12.))
            .flex()
            .flex_col()
            .gap(px(2.));
        for (index, category) in matches {
            if query.is_empty() && matches!(index, 0 | 5) {
                let group = if index == 0 { "偏好设置" } else { "应用" };
                sections = sections.child(
                    div()
                        .flex_none()
                        .px(px(9.))
                        .pt(px(if index == 0 { 2. } else { 16. }))
                        .pb(px(4.))
                        .text_size(CAPTION)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(colors.muted))
                        .child(tr(group)),
                );
            }
            let selected = current == Some(index);
            let editor_tab = shortcut_editor.clone();
            sections = sections.child(
                div()
                    .id(("settings-tab", index))
                    .tab_index(0)
                    .flex_none()
                    .flex()
                    .items_center()
                    .min_h(px(34.))
                    .py(px(5.))
                    .line_height(gpui::relative(1.32))
                    .gap(px(8.))
                    .px(px(7.))
                    .rounded(px(7.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .text_size(BODY)
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(rgb(colors.selected))
                            .text_color(rgb(colors.accent))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |style| {
                        style.bg(rgb(if selected {
                            colors.selected
                        } else {
                            colors.paper
                        }))
                    })
                    .active(move |style| style.bg(rgb(colors.selected)))
                    .focus(move |style| style.border_color(rgb(colors.accent)))
                    .on_click(cx.listener(move |reader, _, _, cx| {
                        if reader.settings_tab != index {
                            reader.message.clear();
                            editor_tab.update(cx, |e, cx| {
                                e.cancel(cx);
                            });
                        }
                        reader.settings_tab = index;
                        cx.notify();
                    }))
                    .when(show_icons, |d| {
                        d.child(settings_icon(
                            category.icon,
                            if selected {
                                colors.accent
                            } else {
                                colors.muted
                            },
                        ))
                    })
                    .child(div().flex_1().min_w_0().child(tr(category.label))),
            );
        }
        let nav = div()
            .flex_none()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(12.))
            .pl(px(8.))
            .py(px(12.))
            .w(nav_width)
            .bg(rgb(colors.panel))
            .border_r_1()
            .border_color(rgb(colors.line))
            .child(search)
            .child(ScrollBar::panel(
                "settings-nav-bar",
                navigation_scroll,
                rgb(colors.muted),
                sections,
            ));
        let body = match current {
            Some(index) => {
                if index == 3 && self.dictionary.read(cx).custom_unloaded() {
                    self.dictionary
                        .update(cx, |state, cx| state.load_custom(cx));
                }
                let pad = px(if colors.compact { 16. } else { 24. });
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .min_h(px(50.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .px(pad)
                            .border_b_1()
                            .border_color(rgb(colors.line))
                            .child(
                                div()
                                    .max_w(px(760.))
                                    .mx_auto()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .size(px(29.))
                                            .flex_none()
                                            .rounded(px(8.))
                                            .bg(rgb(colors.selected))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(settings_icon(
                                                CATEGORIES[index].icon,
                                                colors.accent,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_size(gpui::rems(1.))
                                            .line_height(gpui::relative(1.34))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(tr(CATEGORIES[index].label)),
                                    ),
                            ),
                    )
                    .child(ScrollBar::panel(
                        "settings-content-bar",
                        &section_scroll[index],
                        rgb(colors.muted),
                        div()
                            .id(("settings-scroll", index))
                            .flex()
                            .flex_col()
                            .px(pad)
                            .pb(px(16.))
                            .child(if index == SHORTCUTS_SECTION {
                                shortcuts::page(
                                    &query,
                                    self,
                                    shortcut_editor,
                                    settings_focus,
                                    colors,
                                    window,
                                    cx,
                                )
                            } else {
                                self.settings_content(index, colors, draft_summary, window, cx)
                            }),
                    ))
                    .into_any_element()
            }
            None => div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .flex_col()
                .p(px(16.))
                .gap(px(12.))
                .text_size(BODY)
                .text_color(rgb(colors.muted))
                .child(crate::icons::icon("\u{e721}", 20.))
                .child(tr("没有找到匹配的设置"))
                .into_any_element(),
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .text_color(rgb(colors.text))
            .bg(rgb(colors.paper))
            .when_some(current, |body, index| {
                let scroll = section_scroll[index].clone();
                let search_focus = filter.focus_handle(cx);
                body.on_key_down(move |event: &gpui::KeyDownEvent, window, cx| {
                    if search_focus.is_focused(window)
                        || event.keystroke.modifiers.modified()
                        || ai::is_input_focused(window, cx)
                        || updates::is_composing(window, cx)
                    {
                        return;
                    }
                    if !ScrollBar::scroll_key(&scroll, event.keystroke.key.as_str()) {
                        return;
                    }
                    window.refresh();
                    window.prevent_default();
                    cx.stop_propagation();
                })
            })
            .child(nav)
            .child(body)
    }

    fn settings_content(
        &self,
        current: usize,
        colors: Colors,
        draft_summary: Option<(usize, u64)>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let mut content = div()
            .max_w(px(760.))
            .mx_auto()
            .w_full()
            .flex_none()
            .flex()
            .flex_col();
        match current {
            0 => content = content.child(appearance::section(self, colors, window, cx)),
            1 => content = content.child(reading::section(self, colors, cx)),
            2 => content = content.child(annotations::section(self, colors, cx)),
            3 => content = content.child(lookup::section(colors, self, cx)),
            4 => content = content.child(ai::section(self, colors, window, cx)),
            5 => content = content.child(privacy::section(self, colors, draft_summary, cx)),
            _ => {
                content = content
                    .child(
                        div()
                            .py(px(16.))
                            .border_b_1()
                            .border_color(rgb(colors.line))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .size(px(40.))
                                    .rounded(px(7.))
                                    .bg(rgb(colors.selected))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(gpui::img(self.icon.clone()).size(px(27.))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(gpui::rems(1.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("PaperSail"),
                                    )
                                    .child(
                                        div()
                                            .text_size(LABEL)
                                            .text_color(rgb(colors.muted))
                                            .child(tr("PDF 阅读器 · © 2026 willimt")),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(LABEL)
                                    .text_color(rgb(colors.muted))
                                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                            ),
                    )
                    .child(updates::section(
                        colors,
                        self.prefs.auto_check_updates,
                        window,
                        cx,
                    ))
                    .child(section_label("项目信息", colors))
                    .child(row(colors, "GitHub 仓库", "PaperSail").child(button(
                        "打开仓库",
                        false,
                        colors,
                        cx,
                        |_, cx| cx.open_url(env!("CARGO_PKG_REPOSITORY")),
                    )))
                    .child(updates::licenses(colors, cx));
            }
        }
        if matches!(current, 0..=4) {
            content = content.child(div().mt(px(14.)).flex().justify_end().child(button(
                "恢复本页默认设置",
                false,
                colors,
                cx,
                move |r, cx| {
                    let previous_slot = r.prefs.signature_slot;
                    if current == 4 {
                        ai::reset_defaults(r, cx);
                        return;
                    }
                    r.set_preference(cx, |p| {
                        let defaults = Preferences::default();
                        match current {
                            0 => {
                                p.language = std::env::current_exe()
                                    .ok()
                                    .map(|exe| crate::i18n::Language::installation_default(&exe))
                                    .unwrap_or(defaults.language);
                                p.ui_font = defaults.ui_font;
                                p.ui_font_size = defaults.ui_font_size;
                                p.palette = defaults.palette;
                                p.appearance = defaults.appearance;
                            }
                            1 => {
                                p.default_zoom = defaults.default_zoom;
                                p.default_view = defaults.default_view;
                                p.enhance_text = defaults.enhance_text;
                                p.remember_position = defaults.remember_position;
                                p.restore_on_startup = defaults.restore_on_startup;
                            }
                            2 => {
                                p.highlight_color = defaults.highlight_color;
                                p.pen_color = defaults.pen_color;
                                p.thick_pen = defaults.thick_pen;
                                p.signature_slot = defaults.signature_slot;
                            }
                            3 => {
                                p.lookup_enabled = defaults.lookup_enabled;
                                p.match_lemma = defaults.match_lemma;
                                p.show_phonetic = defaults.show_phonetic;
                            }
                            _ => {}
                        }
                    });
                    if current == 2 && r.prefs.signature_slot != previous_slot {
                        r.preview_signature(cx);
                    }
                },
            )));
        }
        if !self.message.is_empty() {
            content = content.child(
                div()
                    .pt_4()
                    .text_sm()
                    .text_color(rgb(colors.muted))
                    .child(self.message.clone()),
            );
        }
        content
    }
}

struct SettingsTip(String, Colors);

impl Render for SettingsTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(460.))
            .rounded(px(4.))
            .bg(rgb(self.1.paper))
            .border_1()
            .border_color(rgb(self.1.line))
            .px_2()
            .py_1()
            .shadow_sm()
            .text_color(rgb(self.1.text))
            .text_size(LABEL)
            .child(self.0.clone())
    }
}

fn icon_action(
    id: (&'static str, usize),
    glyph: &'static str,
    tip: &'static str,
    colors: Colors,
    on_click: impl Fn(&mut Reader, &mut Window, &mut Context<Reader>) + 'static,
    cx: &Context<Reader>,
) -> gpui::Stateful<Div> {
    let tip = tr(tip).to_owned();
    div()
        .id(id)
        .tab_index(0)
        .flex_none()
        .size(px(28.))
        .rounded(px(6.))
        .border_1()
        .border_color(gpui::transparent_black())
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(colors.selected)).border_color(rgb(colors.line)))
        .focus(move |s| s.border_color(rgb(colors.accent)))
        .tooltip(move |_, cx| cx.new(|_| SettingsTip(tip.clone(), colors)).into())
        .on_click(cx.listener(move |reader, _, window, cx| on_click(reader, window, cx)))
        .child(settings_icon(glyph, colors.muted))
}

fn settings_icon(glyph: &'static str, color: u32) -> Div {
    crate::icons::icon_colored(glyph, 13., rgb(color).into())
}

#[cfg(test)]
mod tests {
    use super::{
        AI_SECTION, SHORTCUTS_SECTION, UPDATES_SECTION, compact_settings, matching_categories,
    };

    #[test]
    fn settings_stack_large_controls_before_squeezing_the_description() {
        // 10 pt and 16 pt mapped to GPUI rem sizes by typography::apply_size.
        let normal = 16.41;
        let large = 26.26;
        for english in [false, true] {
            assert!(!compact_settings(880., normal, english));
            assert!(compact_settings(520., normal, english));
            assert!(compact_settings(880., large, english));
        }
        // English page layout choices also need stacking at the body width cap.
        assert!(compact_settings(1600., large, true));
        assert!(!compact_settings(1600., large, false));
    }

    #[test]
    fn navigation_reserves_room_for_the_scrollbar_and_the_settings_body() {
        let (width, icons) = super::navigation_metrics(195., 21., 150., 520.);
        assert!(!icons);
        assert!(width >= 150. && 520. - width >= 328.);
        let (width, icons) = super::navigation_metrics(134., 14., 204., 880.);
        assert!(icons && width >= 134. + 14. + 48.);
    }

    #[test]
    fn visible_setting_names_find_their_category() {
        let shortcuts = crate::shortcuts::ShortcutOverrides::default();
        let (reopen_chord, snap_save_chord) = if cfg!(target_os = "macos") {
            ("cmd+shift+t", "截图 cmd+s")
        } else {
            ("ctrl+shift+t", "截图 ctrl+s")
        };
        for (index, query) in [
            (0, "工作区配色"),
            (0, "english"),
            (0, "界面语言"),
            (1, "restore tabs"),
            (2, "save signature"),
            (3, "import word list"),
            (AI_SECTION, "openai"),
            (AI_SECTION, "ai 翻译"),
            (AI_SECTION, "api key"),
            (AI_SECTION, "ocr"),
            (AI_SECTION, "视觉"),
            (5, "default pdf app"),
            (SHORTCUTS_SECTION, "keyboard shortcuts"),
            (SHORTCUTS_SECTION, reopen_chord),
            (UPDATES_SECTION, "view licenses"),
            (1, "双页含封面"),
            (1, "125%"),
            (1, "启动时恢复标签"),
            (2, "签名位置"),
            (2, "保存签名"),
            (3, "导入词表"),
            (5, "默认 pdf 应用"),
            (SHORTCUTS_SECTION, "快捷键"),
            (SHORTCUTS_SECTION, snap_save_chord),
            (UPDATES_SECTION, "查看许可"),
        ] {
            assert!(
                matching_categories(query, &shortcuts).any(|(category, _)| category == index),
                "missing settings search result for {query}"
            );
        }
    }
}
