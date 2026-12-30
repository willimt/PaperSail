use super::practice::Practice;
use super::*;
use crate::find_input::{FindInput, QueryChanged};
use crate::i18n::tr;
use crate::shortcuts::ShortcutAction;
use viewport::ViewMode;

#[derive(Clone, Copy)]
pub(super) enum Command {
    Open,
    MarkdownToPdf,
    OpenPractice(Practice),
    Recent,
    Chapters,
    Shortcuts,
    ReopenClosed,
    MoveTab(bool),
    Settings,
    Updates,
    Find,
    FindInTabs,
    SmartCopy,
    AutoCrop,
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
    Annotations,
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
    Translate,
    TranslationSidebar,
    Jump(usize),
}
use Command::*;

mod picker;
pub(super) use picker::Mode;
pub(super) use picker::{list_edge, next_index};

pub(super) struct CommandPalette {
    pub(super) input: Entity<FindInput>,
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
struct Item(Command, &'static str, String, String);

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
                "Enter".into(),
            )
        });
    }
    let page = page_number::page_index(query, count)?;
    let n = page + 1;
    Some(Item(
        Jump(page),
        tr("导航"),
        crate::tr_format!("跳到第 {n} 页", "Go to page {n}"),
        "Enter".into(),
    ))
}

impl Reader {
    pub(super) fn can_move_tab(&self, back: bool, cx: &App) -> bool {
        self.workspace
            .upgrade()
            .is_some_and(|workspace| workspace.read(cx).can_move_tab(back))
    }

    fn commands(&self, cx: &App) -> Vec<Item> {
        let query = self.palette.input.read(cx).value().trim().to_lowercase();
        let mut rows = Vec::new();
        // Numeric input is an explicit destination, never a shortcut filter.
        // An invalid page must not trigger an unrelated command on Enter.
        if numeric_input(&query) {
            return numeric_command(&query, self.count).into_iter().collect();
        }
        let entries = [
            (Open, "文件", "打开 PDF…", Some(ShortcutAction::OpenPdf)),
            (MarkdownToPdf, "文档", "从 Markdown 生成 PDF…", None),
            (
                Recent,
                "文件",
                "快速打开文档",
                Some(ShortcutAction::QuickOpen),
            ),
            (
                Chapters,
                "导航",
                "搜索目录",
                Some(ShortcutAction::SearchOutline),
            ),
            (Shortcuts, "工作区", "快捷键", None),
            (
                ReopenClosed,
                "文件",
                "恢复刚关闭的标签",
                Some(ShortcutAction::ReopenClosedTab),
            ),
            (
                MoveTab(true),
                "工作区",
                ShortcutAction::MoveTabLeft.label(),
                Some(ShortcutAction::MoveTabLeft),
            ),
            (
                MoveTab(false),
                "工作区",
                ShortcutAction::MoveTabRight.label(),
                Some(ShortcutAction::MoveTabRight),
            ),
            (
                Settings,
                "工作区",
                "设置",
                Some(ShortcutAction::OpenSettings),
            ),
            (Updates, "工作区", "更新与关于", None),
            (
                Navigation,
                "工作区",
                "切换导航侧栏",
                Some(ShortcutAction::ToggleSidebar),
            ),
            (
                Focus,
                "工作区",
                "全屏阅读",
                Some(ShortcutAction::ToggleFullscreen),
            ),
            (
                Zen,
                "视图",
                if self.zen_mode {
                    "退出禅模式"
                } else {
                    "禅模式"
                },
                Some(ShortcutAction::ToggleZen),
            ),
            (Find, "导航", "查找文字", Some(ShortcutAction::Find)),
            (
                FindInTabs,
                "导航",
                ShortcutAction::FindInTabs.label(),
                Some(ShortcutAction::FindInTabs),
            ),
            (
                SmartCopy,
                "阅读",
                ShortcutAction::SmartCopySelection.label(),
                Some(ShortcutAction::SmartCopySelection),
            ),
            (AutoCrop, "视图", "自动裁剪白边", None),
            (
                Reference,
                "视图",
                if self.split.is_some() {
                    "关闭文档分栏"
                } else if self.reference.is_some() {
                    "关闭参考页"
                } else {
                    "固定当前页为参考页"
                },
                None,
            ),
            (Bookmarks, "导航", "显示个人书签", None),
            (Annotations, "导航", "显示批注列表", None),
            (
                Bookmark,
                "导航",
                "添加或移除本页书签",
                Some(ShortcutAction::ToggleBookmark),
            ),
            (FitPage, "视图", "适合整页", None),
            (FitWidth, "视图", "适合宽度", None),
            (
                Actual,
                "视图",
                "实际大小 100%",
                Some(ShortcutAction::ResetZoom),
            ),
            (Markup, "批注", "批注工具与签名", None),
            (
                Note,
                "批注",
                "添加便签",
                Some(ShortcutAction::ToggleNoteMode),
            ),
            (TextBox, "批注", "插入文本框", None),
            (
                Undo,
                "批注",
                "撤销修改",
                Some(ShortcutAction::UndoAnnotation),
            ),
            (
                Redo,
                "批注",
                "重做修改",
                Some(ShortcutAction::RedoAnnotation),
            ),
            (
                Save,
                "文件",
                "保存批注副本…",
                Some(ShortcutAction::SaveAnnotatedCopy),
            ),
            (SaveOriginal, "文件", "保存到原文件…", None),
            (Print, "文件", "打印…", Some(ShortcutAction::PrintDocument)),
            (Tools, "文档", "文档工具", None),
            (
                Snapshot,
                "文档",
                "区域截图",
                Some(ShortcutAction::ToggleSnapshot),
            ),
            (Properties, "文档", "文档属性", None),
            (
                Define,
                "阅读",
                "查询选中单词或短语",
                Some(ShortcutAction::LookupSelection),
            ),
            (
                Translate,
                "阅读",
                "AI 翻译选中文本",
                Some(ShortcutAction::TranslateSelection),
            ),
            (TranslationSidebar, "视图", "切换翻译侧栏", None),
            (OpenPractice(Practice::Guide), "文档", "打开上手练习", None),
            (
                OpenPractice(Practice::Markdown),
                "文档",
                "打开练习源文件",
                None,
            ),
        ];
        for (cmd, group, label, action) in entries.into_iter().chain(ViewMode::ALL.map(|mode| {
            (
                ReadingLayout(mode),
                "视图",
                mode.source_label(),
                Some(mode.shortcut_action()),
            )
        })) {
            if self.focus_mode && matches!(cmd, Navigation | Bookmarks) {
                continue;
            }
            let key = action
                .map(|a| self.prefs.shortcuts.display_primary(a))
                .unwrap_or_default();
            if matches!(cmd, Define | Translate) && !self.can_request_lookup() {
                continue;
            }
            if self.count == 0
                && !matches!(
                    cmd,
                    Open | MarkdownToPdf
                        | OpenPractice(_)
                        | Recent
                        | ReopenClosed
                        | MoveTab(_)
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
            if let MoveTab(back) = cmd
                && !self.can_move_tab(back, cx)
            {
                continue;
            }
            if matches!(cmd, SmartCopy) && !self.can_smart_copy() {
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
                MoveTab(true) => "左移标签 向左移动标签 排序 move current tab left reorder",
                MoveTab(false) => "右移标签 向右移动标签 排序 move current tab right reorder",
                FindInTabs => "跨标签 全文搜索 查找 所有文档 global search all tabs",
                SmartCopy => "智能复制 smart copy",
                Chapters => "搜索章节 outline chapters",
                Shortcuts => "键盘 keyboard shortcuts",
                MarkdownToPdf => "markdown md typst pdf 转换",
                OpenPractice(Practice::Guide) => "示例 帮助 入门 教程 guide tutorial sample pdf",
                OpenPractice(Practice::Markdown) => "示例 排版 入门 markdown md sample source",
                Focus => "专注阅读 focus mode fullscreen",
                Zen => "禅模式 zen mode",
                Reference => "固定参考页 pin reference page",
                Snapshot => {
                    "截图 框选 区域截图 ocr 识图 截图翻译 screenshot snapshot snip capture image png"
                }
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
            OpenPractice(sample) => self.open_practice(sample, cx),
            Recent => self.quick_open(w, cx),
            Chapters => self.chapter_picker(w, cx),
            Shortcuts => self.open_settings(Some(crate::settings_ui::SHORTCUTS_SECTION), cx),
            ReopenClosed => cx.emit(TabRequest::ReopenClosed),
            MoveTab(back) => cx.emit(TabRequest::MoveTab(back)),
            Settings => self.open_settings(None, cx),
            Updates => self.open_settings(Some(crate::settings_ui::UPDATES_SECTION), cx),
            Find => self.show_search(w, cx),
            FindInTabs => self.find_in_tabs(cx),
            SmartCopy => self.smart_copy_selection(cx),
            AutoCrop => self.toggle_auto_crop(cx),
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
            Annotations => self.show_annotations(cx),
            Note => self.toggle_note_tool(w, cx),
            TextBox => self.select_text_box_tool(w, cx),
            Properties => self.show_properties(w, cx),
            Define => self.define_selection(cx),
            Translate => self.translate_selection(cx),
            TranslationSidebar => self.toggle_translation_sidebar(w, cx),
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
        editing_query: bool,
    ) -> bool {
        let k = &e.keystroke;
        if let Some(mode) = self.palette.mode {
            return self.picker_key(mode, e, w, cx);
        }
        if let Some(mode) = self.picker_shortcut(k, editing_query) {
            if !e.is_held {
                self.toggle_picker(mode, w, cx);
            }
        } else if !self.note_draft_dirty() {
            let shortcuts = &self.prefs.shortcuts;
            if shortcuts.matches_in_context(ShortcutAction::ToggleFullscreen, k, editing_query) {
                if !e.is_held {
                    self.toggle_focus(w, cx);
                }
            } else if editing_query {
                return false;
            } else if shortcuts.matches(ShortcutAction::ToggleZen, k) && self.count > 0 {
                if !e.is_held {
                    self.toggle_zen(w, cx);
                }
            } else if self.count > 0 && shortcuts.matches(ShortcutAction::ViewContinuous, k) {
                self.set_reading_layout(ViewMode::Continuous, cx);
            } else if self.count > 0 && shortcuts.matches(ShortcutAction::ViewSingle, k) {
                self.set_reading_layout(ViewMode::Single, cx);
            } else if self.count > 0 && shortcuts.matches(ShortcutAction::ViewFacing, k) {
                self.set_reading_layout(ViewMode::Facing, cx);
            } else if self.count > 0 && shortcuts.matches(ShortcutAction::ViewCover, k) {
                self.set_reading_layout(ViewMode::Cover, cx);
            } else if shortcuts.matches(ShortcutAction::GoToPage, k) {
                if self.count > 0 {
                    self.edit_page_number(w, cx);
                } else if !e.is_held {
                    self.open_palette(w, cx);
                }
            } else if shortcuts.matches(ShortcutAction::LookupSelection, k)
                && self.can_request_lookup()
            {
                self.define_selection(cx);
            } else if shortcuts.matches(ShortcutAction::PrintDocument, k) && !e.is_held {
                self.print_document(w, cx);
            } else if shortcuts.matches(ShortcutAction::ToggleBookmark, k) && !e.is_held {
                self.toggle_bookmark(cx);
            } else {
                return false;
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
