use super::*;
use crate::find_input::{FindInput, QueryChanged};
use crate::i18n::tr;
use viewport::ViewMode;

#[derive(Clone, Copy)]
pub(super) enum Command {
    Open,
    MarkdownToPdf,
    Recent,
    Chapters,
    Shortcuts,
    ReopenClosed,
    Settings,
    Updates,
    Find,
    Navigation,
    Focus,
    Zen,
    Reference,
    Actual,
    ZoomPercent(u16),
    FitWidth,
    FitPage,
    ReadingLayout(ViewMode),
    Bookmark,
    Bookmarks,
    Note,
    TextBox,
    Markup,
    Tools,
    Snapshot,
    Print,
    Save,
    SaveOriginal,
    Undo,
    Redo,
    Properties,
    Define,
    Jump(usize),
}
use Command::*;

mod picker;
pub(super) use picker::Mode;

pub(super) struct CommandPalette {
    input: Entity<FindInput>,
    pub mode: Option<Mode>,
    selected: usize,
    scroll: UniformListScrollHandle,
}

impl CommandPalette {
    pub fn new(cx: &mut Context<Reader>) -> Self {
        let input = cx.new(FindInput::new);
        cx.subscribe(&input, |r, _, _: &QueryChanged, cx| {
            r.palette.selected = 0;
            r.palette.scroll.scroll_to_item(0, ScrollStrategy::Top);
            cx.notify();
        })
        .detach();
        Self {
            input,
            mode: None,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

#[derive(Clone)]
struct Item(Command, &'static str, String, &'static str);

fn numeric_input(query: &str) -> bool {
    !query.is_empty()
        && query.chars().all(|ch| {
            ch.is_whitespace()
                || matches!(ch,
            '0'..='9' | '０'..='９' | '%' | '％' | '.' | '。' | '+' | '＋' | '-' | '−' | '－')
        })
}

fn numeric_command(query: &str, count: usize) -> Option<Item> {
    if count == 0 {
        return None;
    }
    if let Some(value) = query.trim().strip_suffix(['%', '％']) {
        let percent = (page_number::page_index(value, Zoom::MAX_PERCENT as usize)? + 1) as u16;
        return (percent >= Zoom::MIN_PERCENT).then(|| {
            Item(
                ZoomPercent(percent),
                tr("视图"),
                crate::tr_format!("缩放至 {percent}%", "Zoom to {percent}%"),
                "Enter",
            )
        });
    }
    let page = page_number::page_index(query, count)?;
    let n = page + 1;
    Some(Item(
        Jump(page),
        tr("导航"),
        crate::tr_format!("跳到第 {n} 页", "Go to page {n}"),
        "Enter",
    ))
}

impl Reader {
    fn commands(&self, cx: &App) -> Vec<Item> {
        let query = self.palette.input.read(cx).value().trim().to_lowercase();
        let mut rows = Vec::new();
        // Numeric input is an explicit destination, never a shortcut filter.
        // An invalid page must not trigger an unrelated command on Enter.
        if numeric_input(&query) {
            return numeric_command(&query, self.count).into_iter().collect();
        }
        let entries = [
            (Open, "文件", "打开 PDF…", "Ctrl+O"),
            (MarkdownToPdf, "文档", "从 Markdown 生成 PDF…", ""),
            (Recent, "文件", "快速打开文档", "Ctrl+K"),
            (Chapters, "导航", "搜索目录", "Ctrl+Shift+O"),
            (Shortcuts, "工作区", "快捷键", ""),
            (ReopenClosed, "文件", "恢复刚关闭的标签", "Ctrl+Shift+T"),
            (Settings, "工作区", "设置", "Ctrl+,"),
            (Updates, "工作区", "更新与关于", ""),
            (Navigation, "工作区", "切换导航侧栏", "F12"),
            (Focus, "工作区", "全屏阅读", "F11"),
            (
                Zen,
                "视图",
                if self.zen_mode {
                    "退出禅模式"
                } else {
                    "禅模式"
                },
                "Ctrl+Shift+J",
            ),
            (Find, "导航", "查找文字", "Ctrl+F"),
            (
                Reference,
                "视图",
                if self.reference.is_some() {
                    "关闭参考页"
                } else {
                    "固定当前页为参考页"
                },
                "",
            ),
            (Bookmarks, "导航", "显示个人书签", ""),
            (Bookmark, "导航", "添加或移除本页书签", "Ctrl+D"),
            (FitPage, "视图", "适合整页", ""),
            (FitWidth, "视图", "适合宽度", ""),
            (Actual, "视图", "实际大小 100%", "Ctrl+0"),
            (Markup, "批注", "批注工具与签名", ""),
            (Note, "批注", "添加便签", "Ctrl+Shift+N"),
            (TextBox, "批注", "插入文本框", ""),
            (Undo, "批注", "撤销修改", "Ctrl+Z"),
            (Redo, "批注", "重做修改", "Ctrl+Y"),
            (Save, "文件", "保存批注副本…", "Ctrl+S"),
            (SaveOriginal, "文件", "保存到原文件…", ""),
            (Print, "文件", "打印…", "Ctrl+P"),
            (Tools, "文档", "文档工具", ""),
            (Snapshot, "文档", "区域截图", ""),
            (Properties, "文档", "文档属性", ""),
            (Define, "阅读", "查询选中单词或短语", "Ctrl+Shift+D"),
        ];
        for (cmd, group, label, key) in entries.into_iter().chain(ViewMode::ALL.map(|mode| {
            (
                ReadingLayout(mode),
                "视图",
                mode.source_label(),
                mode.shortcut(),
            )
        })) {
            if self.focus_mode && matches!(cmd, Navigation | Bookmarks) {
                continue;
            }
            if matches!(cmd, Define) && !self.can_request_lookup() {
                continue;
            }
            if self.count == 0
                && !matches!(
                    cmd,
                    Open | MarkdownToPdf
                        | Recent
                        | ReopenClosed
                        | Settings
                        | Shortcuts
                        | Updates
                        | Focus
                )
            {
                continue;
            }
            if matches!(cmd, ReopenClosed)
                && !self
                    .workspace
                    .upgrade()
                    .is_some_and(|workspace| workspace.read(cx).can_reopen_tab())
            {
                continue;
            }
            if !self.can_annotate && matches!(cmd, Note | TextBox) {
                continue;
            }
            if matches!(cmd, Recent) && !self.document_tab && self.session.recent.is_empty() {
                continue;
            }
            if matches!(cmd, SaveOriginal) && !self.has_edits_to_save() {
                continue;
            }
            if matches!(cmd, Undo | Redo) && !self.can_step_annotation_history(matches!(cmd, Redo))
            {
                continue;
            }
            let (category, title) = (tr(group), tr(label));
            let alias = match cmd {
                Recent => "最近打开 切换标签 recent documents tabs quick open",
                Chapters => "搜索章节 outline chapters",
                Shortcuts => "键盘 keyboard shortcuts",
                MarkdownToPdf => "markdown md typst pdf 转换",
                Focus => "专注阅读 focus mode fullscreen",
                Zen => "禅模式 zen mode",
                Reference => "固定参考页 pin reference page",
                Snapshot => "截图 框选 区域截图 screenshot snapshot snip capture image png",
                _ => "",
            };
            let haystack =
                format!("{group} {label} {category} {title} {key} {alias}").to_lowercase();
            if query.split_whitespace().all(|q| haystack.contains(q)) {
                rows.push(Item(cmd, category, title.into(), key));
            }
        }
        rows
    }

    pub(super) fn run_command(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        self.palette.mode = None;
        self.restore_tab_focus(w, cx);
        cx.notify();
        match cmd {
            Open => self.pick(w, cx),
            MarkdownToPdf => self.open_markdown(Vec::new(), cx),
            Recent => self.quick_open(w, cx),
            Chapters => self.chapter_picker(w, cx),
            Shortcuts => self.open_settings(Some(crate::settings_ui::SHORTCUTS_SECTION), cx),
            ReopenClosed => cx.emit(TabRequest::ReopenClosed),
            Settings => self.open_settings(None, cx),
            Updates => self.open_settings(Some(crate::settings_ui::UPDATES_SECTION), cx),
            Find => self.show_search(w, cx),
            Navigation => self.toggle_pages(w, cx),
            Focus => self.toggle_focus(w, cx),
            Zen => self.toggle_zen(w, cx),
            Reference => self.toggle_reference(w, cx),
            ReadingLayout(mode) => self.set_reading_layout(mode, cx),
            Actual => self.reset_zoom(cx),
            ZoomPercent(percent) => self.set_zoom_percent(percent, cx),
            FitWidth | FitPage => self.set_zoom(
                Zoom::FitWidth {
                    previous_percent: self.zoom.manual_percent(),
                },
                matches!(cmd, FitPage),
                cx,
            ),
            Bookmark => self.toggle_bookmark(cx),
            Bookmarks => self.show_bookmarks(cx),
            Note => self.toggle_note_tool(w, cx),
            TextBox => self.select_text_box_tool(w, cx),
            Properties => self.show_properties(w, cx),
            Define => self.define_selection(cx),
            Markup => self.toggle_markup(cx),
            Tools => self.open_doc_tools(w, cx),
            Snapshot => self.start_snapshot(w, cx),
            Print => self.print_document(w, cx),
            Save => {
                self.save_annotations(w, cx);
            }
            SaveOriginal => self.save_original(w, cx),
            Undo => self.step_annotation_history(false, cx),
            Redo => self.step_annotation_history(true, cx),
            Jump(n) => self.go_to(n, cx),
        }
    }

    pub(super) fn set_reading_layout(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening || self.view_mode == mode {
            return;
        }
        self.pending_position = self.current_position();
        if let Some(position) = &mut self.pending_position {
            // The active sheet may be lower than the viewport on a short page.
            // Keep that sheet selected when the old rows are regrouped.
            if position.viewport_page.take().is_some() {
                position.y = 0.;
            }
            position.view_mode = Some(self.layout.mode);
        }
        self.wheel_anchor = None;
        self.view_mode = mode;
        self.navigation_target = Some(self.page);
        cx.notify();
    }

    pub(super) fn toggle_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pending_position = self.current_position();
        w.focus(&self.focus);
        cx.emit(TabRequest::ToggleFullscreen);
    }

    pub(super) fn palette_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if let Some(mode) = self.palette.mode {
            return self.picker_key(mode, e, w, cx);
        }
        if let Some(mode) = Mode::shortcut(k, self.count > 0) {
            if !e.is_held {
                self.toggle_picker(mode, w, cx);
            }
        } else if !self.note_draft_dirty() && !k.modifiers.alt && !k.modifiers.platform {
            match (k.modifiers.control, k.key.as_str()) {
                (false, "f11") if !e.is_held => self.toggle_focus(w, cx),
                (false, "escape") if !e.is_held && !self.zen_mode && w.is_fullscreen() => {
                    self.toggle_focus(w, cx)
                }
                (true, "j") if k.modifiers.shift && self.count > 0 => {
                    if !e.is_held {
                        self.toggle_zen(w, cx);
                    }
                }
                (true, digit @ ("1" | "2" | "3" | "4")) if !k.modifiers.shift && self.count > 0 => {
                    let mode = ViewMode::ALL[(digit.as_bytes()[0] - b'1') as usize];
                    self.set_reading_layout(mode, cx);
                }
                (true, "g") if self.count > 0 && !self.focus_mode => self.edit_page_number(w, cx),
                (true, "g") => self.open_palette(w, cx),
                (true, "d") if k.modifiers.shift && self.can_request_lookup() => {
                    self.define_selection(cx)
                }
                (true, "p") if !k.modifiers.shift => self.print_document(w, cx),
                (true, "d") if !k.modifiers.shift => self.toggle_bookmark(cx),
                _ => return false,
            }
        } else {
            return false;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Item, numeric_command, numeric_input};

    #[test]
    fn numeric_commands_distinguish_page_and_zoom_and_validate_both() {
        assert!(matches!(
            numeric_command("０５", 5),
            Some(Item(Command::Jump(4), ..))
        ));
        assert!(matches!(
            numeric_command("１２５ ％", 5),
            Some(Item(Command::ZoomPercent(125), ..))
        ));
        for query in ["6", "0", "0%", "24%", "401%", "-1", "+3", "1.5", "2 % %"] {
            assert!(numeric_input(query), "{query}");
            assert!(numeric_command(query, 5).is_none(), "{query}");
        }
        for query in ["Ctrl+3", "ctrl+shift+o", "zoom 100%", ""] {
            assert!(!numeric_input(query));
        }
        assert!(numeric_command("100%", 0).is_none());
    }
}
