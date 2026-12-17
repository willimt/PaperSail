use crate::i18n::{language, tr};
use gpui::Keystroke;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Reader,
    Snapshot,
    Both,
}

impl Scope {
    pub const fn overlaps(self, other: Self) -> bool {
        matches!((self, other), (Self::Both, _) | (_, Self::Both))
            || matches!(
                (self, other),
                (Self::Reader, Self::Reader) | (Self::Snapshot, Self::Snapshot)
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShortcutAction {
    OpenPdf,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PrevTab,
    MoveTabLeft,
    MoveTabRight,
    SaveAnnotatedCopy,
    PrintDocument,
    OpenSettings,
    ToggleCommandPalette,
    QuickOpen,
    SearchOutline,
    FindInTabs,
    SmartCopySelection,
    ViewContinuous,
    ViewSingle,
    ViewFacing,
    ViewCover,
    ToggleZen,
    ToggleFullscreen,
    ToggleSidebar,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    PrevPage,
    NextPage,
    PrevSpread,
    NextSpread,
    FirstPage,
    LastPage,
    GoToPage,
    NavBack,
    NavForward,
    ToggleBookmark,
    Find,
    FindNext,
    FindPrev,
    CopySelection,
    LookupSelection,
    TranslateSelection,
    HighlightSelection,
    DeleteSelectedMarkup,
    UndoAnnotation,
    RedoAnnotation,
    ToggleNoteMode,
    ToggleSnapshot,
    SnapshotCopy,
    SnapshotSave,
}

impl ShortcutAction {
    pub const ALL: &'static [Self] = &[
        Self::OpenPdf,
        Self::CloseTab,
        Self::ReopenClosedTab,
        Self::NextTab,
        Self::PrevTab,
        Self::MoveTabLeft,
        Self::MoveTabRight,
        Self::SaveAnnotatedCopy,
        Self::PrintDocument,
        Self::OpenSettings,
        Self::ToggleCommandPalette,
        Self::QuickOpen,
        Self::SearchOutline,
        Self::FindInTabs,
        Self::SmartCopySelection,
        Self::ViewContinuous,
        Self::ViewSingle,
        Self::ViewFacing,
        Self::ViewCover,
        Self::ToggleZen,
        Self::ToggleFullscreen,
        Self::ToggleSidebar,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ResetZoom,
        Self::PrevPage,
        Self::NextPage,
        Self::PrevSpread,
        Self::NextSpread,
        Self::FirstPage,
        Self::LastPage,
        Self::GoToPage,
        Self::NavBack,
        Self::NavForward,
        Self::ToggleBookmark,
        Self::Find,
        Self::FindNext,
        Self::FindPrev,
        Self::CopySelection,
        Self::LookupSelection,
        Self::TranslateSelection,
        Self::HighlightSelection,
        Self::DeleteSelectedMarkup,
        Self::UndoAnnotation,
        Self::RedoAnnotation,
        Self::ToggleNoteMode,
        Self::ToggleSnapshot,
        Self::SnapshotCopy,
        Self::SnapshotSave,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::OpenPdf => "open_pdf",
            Self::CloseTab => "close_tab",
            Self::ReopenClosedTab => "reopen_closed_tab",
            Self::NextTab => "next_tab",
            Self::PrevTab => "prev_tab",
            Self::MoveTabLeft => "move_tab_left",
            Self::MoveTabRight => "move_tab_right",
            Self::SaveAnnotatedCopy => "save_annotated_copy",
            Self::PrintDocument => "print_document",
            Self::OpenSettings => "open_settings",
            Self::ToggleCommandPalette => "toggle_command_palette",
            Self::QuickOpen => "quick_open",
            Self::SearchOutline => "search_outline",
            Self::FindInTabs => "find_in_tabs",
            Self::SmartCopySelection => "smart_copy_selection",
            Self::ViewContinuous => "view_continuous",
            Self::ViewSingle => "view_single",
            Self::ViewFacing => "view_facing",
            Self::ViewCover => "view_cover",
            Self::ToggleZen => "toggle_zen",
            Self::ToggleFullscreen => "toggle_fullscreen",
            Self::ToggleSidebar => "toggle_sidebar",
            Self::ZoomIn => "zoom_in",
            Self::ZoomOut => "zoom_out",
            Self::ResetZoom => "reset_zoom",
            Self::PrevPage => "prev_page",
            Self::NextPage => "next_page",
            Self::PrevSpread => "prev_spread",
            Self::NextSpread => "next_spread",
            Self::FirstPage => "first_page",
            Self::LastPage => "last_page",
            Self::GoToPage => "go_to_page",
            Self::NavBack => "nav_back",
            Self::NavForward => "nav_forward",
            Self::ToggleBookmark => "toggle_bookmark",
            Self::Find => "find",
            Self::FindNext => "find_next",
            Self::FindPrev => "find_prev",
            Self::CopySelection => "copy_selection",
            Self::LookupSelection => "lookup_selection",
            Self::TranslateSelection => "translate_selection",
            Self::HighlightSelection => "highlight_selection",
            Self::DeleteSelectedMarkup => "delete_selected_markup",
            Self::UndoAnnotation => "undo_annotation",
            Self::RedoAnnotation => "redo_annotation",
            Self::ToggleNoteMode => "toggle_note_mode",
            Self::ToggleSnapshot => "toggle_snapshot",
            Self::SnapshotCopy => "snapshot_copy",
            Self::SnapshotSave => "snapshot_save",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|action| action.id() == id)
    }

    pub const fn scope(self) -> Scope {
        match self {
            Self::ToggleSnapshot => Scope::Both,
            Self::SnapshotCopy | Self::SnapshotSave => Scope::Snapshot,
            _ => Scope::Reader,
        }
    }

    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::OpenPdf => "打开 PDF",
            Self::CloseTab => "关闭当前标签",
            Self::ReopenClosedTab => "恢复刚关闭的标签",
            Self::NextTab => "切换到下一个标签",
            Self::PrevTab => "切换到上一个标签",
            Self::MoveTabLeft => "向左移动当前标签",
            Self::MoveTabRight => "向右移动当前标签",
            Self::SaveAnnotatedCopy => "另存批注副本",
            Self::PrintDocument => "打印文档",
            Self::OpenSettings => "打开设置",
            Self::ToggleCommandPalette => "打开或关闭命令面板",
            Self::QuickOpen => "搜索标签页与最近文档",
            Self::SearchOutline => "搜索文档目录",
            Self::FindInTabs => "在所有已打开的 PDF 中查找",
            Self::SmartCopySelection => "智能复制",
            Self::ViewContinuous => "连续滚动",
            Self::ViewSingle => "单页浏览",
            Self::ViewFacing => "双页并排",
            Self::ViewCover => "双页并排 · 单独显示封面",
            Self::ToggleZen => "切换禅模式",
            Self::ToggleFullscreen => "切换窗口全屏",
            Self::ToggleSidebar => "显示或收起导航侧栏",
            Self::ZoomIn => "放大主视图",
            Self::ZoomOut => "缩小主视图",
            Self::ResetZoom => "恢复 100% 缩放",
            Self::PrevPage => "上一页",
            Self::NextPage => "下一页",
            Self::PrevSpread => "上一页（双页布局按整组翻页）",
            Self::NextSpread => "下一页（双页布局按整组翻页）",
            Self::FirstPage => "跳到首页",
            Self::LastPage => "跳到末页",
            Self::GoToPage => "输入要跳转的页码",
            Self::NavBack => "返回跳转前的位置",
            Self::NavForward => "前进到下一处跳转位置",
            Self::ToggleBookmark => "添加或移除本页书签",
            Self::Find => "打开文档查找",
            Self::FindNext => "查找栏打开时跳到下一处匹配",
            Self::FindPrev => "查找栏打开时跳到上一处匹配",
            Self::CopySelection => "复制选中的 PDF 文字",
            Self::LookupSelection => "查询选中单词或短语",
            Self::TranslateSelection => "AI 翻译选中段落",
            Self::HighlightSelection => "高亮选中的文字",
            Self::DeleteSelectedMarkup => "删除选中的文字标记",
            Self::UndoAnnotation => "撤销批注修改",
            Self::RedoAnnotation => "重做批注修改",
            Self::ToggleNoteMode => "开启或关闭添加便签模式",
            Self::ToggleSnapshot => "开始区域截图 / OCR 翻译",
            Self::SnapshotCopy => "复制框选区域为图片",
            Self::SnapshotSave => "将框选区域保存为 PNG",
        }
    }

    pub const fn label_en(self) -> &'static str {
        match self {
            Self::OpenPdf => "Open PDF",
            Self::CloseTab => "Close current tab",
            Self::ReopenClosedTab => "Reopen closed tab",
            Self::NextTab => "Switch to next tab",
            Self::PrevTab => "Switch to previous tab",
            Self::MoveTabLeft => "Move current tab left",
            Self::MoveTabRight => "Move current tab right",
            Self::SaveAnnotatedCopy => "Save annotated copy",
            Self::PrintDocument => "Print document",
            Self::OpenSettings => "Open settings",
            Self::ToggleCommandPalette => "Toggle command palette",
            Self::QuickOpen => "Search tabs and recent documents",
            Self::SearchOutline => "Search document outline",
            Self::FindInTabs => "Find in all open PDFs",
            Self::SmartCopySelection => "Smart copy",
            Self::ViewContinuous => "Continuous scrolling",
            Self::ViewSingle => "Single page",
            Self::ViewFacing => "Two-page view",
            Self::ViewCover => "Two-page view with separate cover",
            Self::ToggleZen => "Toggle Zen mode",
            Self::ToggleFullscreen => "Toggle fullscreen",
            Self::ToggleSidebar => "Toggle navigation sidebar",
            Self::ZoomIn => "Zoom in on the main view",
            Self::ZoomOut => "Zoom out on the main view",
            Self::ResetZoom => "Reset zoom to 100%",
            Self::PrevPage => "Previous page",
            Self::NextPage => "Next page",
            Self::PrevSpread => "Previous page or facing-page spread",
            Self::NextSpread => "Next page or facing-page spread",
            Self::FirstPage => "Go to first page",
            Self::LastPage => "Go to last page",
            Self::GoToPage => "Enter a page number",
            Self::NavBack => "Go back to the previous location",
            Self::NavForward => "Go forward in navigation history",
            Self::ToggleBookmark => "Toggle bookmark on this page",
            Self::Find => "Find in document",
            Self::FindNext => "Next match while the find bar is open",
            Self::FindPrev => "Previous match while the find bar is open",
            Self::CopySelection => "Copy selected PDF text",
            Self::LookupSelection => "Look up selected word or phrase",
            Self::TranslateSelection => "Translate selected paragraph with AI",
            Self::HighlightSelection => "Highlight selected text",
            Self::DeleteSelectedMarkup => "Delete selected text markup",
            Self::UndoAnnotation => "Undo annotation edit",
            Self::RedoAnnotation => "Redo annotation edit",
            Self::ToggleNoteMode => "Toggle Add note mode",
            Self::ToggleSnapshot => "Start area snapshot / OCR translate",
            Self::SnapshotCopy => "Copy selected region as image",
            Self::SnapshotSave => "Save selected region as PNG",
        }
    }

    pub fn label(self) -> &'static str {
        if language().is_english() {
            self.label_en()
        } else {
            self.label_zh()
        }
    }

    const fn default_specs(self) -> &'static [&'static str] {
        #[cfg(target_os = "macos")]
        {
            match self {
                Self::OpenPdf => &["Cmd+O"],
                Self::CloseTab => &["Cmd+W"],
                Self::ReopenClosedTab => &["Cmd+Shift+T"],
                Self::NextTab => &["Ctrl+Tab"],
                Self::PrevTab => &["Ctrl+Shift+Tab"],
                Self::MoveTabLeft => &["Ctrl+Shift+PageUp"],
                Self::MoveTabRight => &["Ctrl+Shift+PageDown"],
                Self::SaveAnnotatedCopy => &["Cmd+S"],
                Self::PrintDocument => &["Cmd+P"],
                Self::OpenSettings => &["Cmd+,"],
                Self::ToggleCommandPalette => &["Cmd+Shift+P"],
                Self::QuickOpen => &["Cmd+K"],
                Self::SearchOutline => &["Cmd+Shift+O"],
                Self::FindInTabs => &["Cmd+Shift+F"],
                Self::SmartCopySelection => &["Cmd+Shift+C"],
                Self::ViewContinuous => &["Cmd+1"],
                Self::ViewSingle => &["Cmd+2"],
                Self::ViewFacing => &["Cmd+3"],
                Self::ViewCover => &["Cmd+4"],
                Self::ToggleZen => &["Cmd+Shift+J"],
                Self::ToggleFullscreen => &["F11"],
                Self::ToggleSidebar => &["F12"],
                Self::ZoomIn => &["Cmd++", "Cmd+="],
                Self::ZoomOut => &["Cmd+-"],
                Self::ResetZoom => &["Cmd+0"],
                Self::PrevPage => &["Left"],
                Self::NextPage => &["Right"],
                Self::PrevSpread => &["PageUp"],
                Self::NextSpread => &["PageDown"],
                Self::FirstPage => &["Home"],
                Self::LastPage => &["End"],
                Self::GoToPage => &["Cmd+G"],
                Self::NavBack => &["Alt+Left"],
                Self::NavForward => &["Alt+Right"],
                Self::ToggleBookmark => &["Cmd+D"],
                Self::Find => &["Cmd+F"],
                Self::FindNext => &["F3"],
                Self::FindPrev => &["Shift+F3"],
                Self::CopySelection => &["Cmd+C"],
                Self::LookupSelection => &["Cmd+Shift+D"],
                Self::TranslateSelection => &["Alt+T"],
                Self::HighlightSelection => &["Cmd+Shift+H"],
                Self::DeleteSelectedMarkup => &["Delete"],
                Self::UndoAnnotation => &["Cmd+Z"],
                Self::RedoAnnotation => &["Cmd+Y", "Cmd+Shift+Z"],
                Self::ToggleNoteMode => &["Cmd+Shift+N"],
                Self::ToggleSnapshot => &["Alt+S"],
                Self::SnapshotCopy => &["Cmd+C"],
                Self::SnapshotSave => &["Cmd+S"],
            }
        }
        #[cfg(not(target_os = "macos"))]
        match self {
            Self::OpenPdf => &["Ctrl+O"],
            Self::CloseTab => &["Ctrl+W"],
            Self::ReopenClosedTab => &["Ctrl+Shift+T"],
            Self::NextTab => &["Ctrl+Tab"],
            Self::PrevTab => &["Ctrl+Shift+Tab"],
            Self::MoveTabLeft => &["Ctrl+Shift+PageUp"],
            Self::MoveTabRight => &["Ctrl+Shift+PageDown"],
            Self::SaveAnnotatedCopy => &["Ctrl+S"],
            Self::PrintDocument => &["Ctrl+P"],
            Self::OpenSettings => &["Ctrl+,"],
            Self::ToggleCommandPalette => &["Ctrl+Shift+P"],
            Self::QuickOpen => &["Ctrl+K"],
            Self::SearchOutline => &["Ctrl+Shift+O"],
            Self::FindInTabs => &["Ctrl+Shift+F"],
            Self::SmartCopySelection => &["Ctrl+Shift+C"],
            Self::ViewContinuous => &["Ctrl+1"],
            Self::ViewSingle => &["Ctrl+2"],
            Self::ViewFacing => &["Ctrl+3"],
            Self::ViewCover => &["Ctrl+4"],
            Self::ToggleZen => &["Ctrl+Shift+J"],
            Self::ToggleFullscreen => &["F11"],
            Self::ToggleSidebar => &["F12"],
            Self::ZoomIn => &["Ctrl++", "Ctrl+="],
            Self::ZoomOut => &["Ctrl+-"],
            Self::ResetZoom => &["Ctrl+0"],
            Self::PrevPage => &["Left"],
            Self::NextPage => &["Right"],
            Self::PrevSpread => &["PageUp"],
            Self::NextSpread => &["PageDown"],
            Self::FirstPage => &["Home"],
            Self::LastPage => &["End"],
            Self::GoToPage => &["Ctrl+G"],
            Self::NavBack => &["Alt+Left"],
            Self::NavForward => &["Alt+Right"],
            Self::ToggleBookmark => &["Ctrl+D"],
            Self::Find => &["Ctrl+F"],
            Self::FindNext => &["F3"],
            Self::FindPrev => &["Shift+F3"],
            Self::CopySelection => &["Ctrl+C"],
            Self::LookupSelection => &["Ctrl+Shift+D"],
            Self::TranslateSelection => &["Alt+T"],
            Self::HighlightSelection => &["Ctrl+Shift+H"],
            Self::DeleteSelectedMarkup => &["Delete"],
            Self::UndoAnnotation => &["Ctrl+Z"],
            Self::RedoAnnotation => &["Ctrl+Y", "Ctrl+Shift+Z"],
            Self::ToggleNoteMode => &["Ctrl+Shift+N"],
            Self::ToggleSnapshot => &["Alt+S"],
            Self::SnapshotCopy => &["Ctrl+C"],
            Self::SnapshotSave => &["Ctrl+S"],
        }
    }

    pub fn defaults(self) -> Vec<KeyChord> {
        self.default_specs()
            .iter()
            .filter_map(|spec| KeyChord::parse(spec))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    Cancelled,
    ModifierOnly,
    PlatformModifier,
    ReservedFocusKey,
    ReservedEscapeKey,
    UnsupportedKey,
}

impl CaptureError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Cancelled | Self::ModifierOnly => "",
            Self::PlatformModifier => tr("不支持 Win 键组合，请按其他快捷键"),
            Self::ReservedFocusKey => tr("Tab / Shift+Tab 保留用于界面焦点切换，请按其他快捷键"),
            Self::ReservedEscapeKey => tr("Esc 组合键保留用于系统或取消操作，请按其他快捷键"),
            Self::UnsupportedKey => tr("不支持此按键，请按其他快捷键"),
        }
    }
}

pub(crate) fn is_primary_modifier(modifiers: &gpui::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.platform && !modifiers.control
    } else {
        modifiers.control && !modifiers.platform
    }
}

pub(crate) fn has_foreign_platform_modifier(modifiers: &gpui::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        false
    } else {
        modifiers.platform
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
    pub key: String,
}

impl KeyChord {
    pub fn from_keystroke(ks: &Keystroke) -> Result<Self, CaptureError> {
        if !cfg!(target_os = "macos") && ks.modifiers.platform {
            return Err(CaptureError::PlatformModifier);
        }
        let key = normalize_key(&ks.key);
        if key.is_empty() {
            return Err(CaptureError::UnsupportedKey);
        }
        if matches!(
            key.as_str(),
            "control" | "ctrl" | "shift" | "alt" | "platform" | "cmd" | "command" | "super"
        ) {
            return Err(CaptureError::ModifierOnly);
        }
        let ctrl = ks.modifiers.control;
        let alt = ks.modifiers.alt;
        let shift = ks.modifiers.shift;
        let cmd = cfg!(target_os = "macos") && ks.modifiers.platform;
        if key == "escape" {
            return if !ctrl && !alt && !shift && !cmd {
                Err(CaptureError::Cancelled)
            } else {
                Err(CaptureError::ReservedEscapeKey)
            };
        }
        if key == "tab" && !ctrl && !alt && !cmd {
            return Err(CaptureError::ReservedFocusKey);
        }
        if !is_valid_key(&key) {
            return Err(CaptureError::UnsupportedKey);
        }
        Ok(Self {
            ctrl,
            alt,
            shift,
            cmd,
            key,
        })
    }

    pub fn matches_keystroke(&self, ks: &Keystroke) -> bool {
        let cmd_matches = if cfg!(target_os = "macos") {
            self.cmd == ks.modifiers.platform
        } else {
            !self.cmd && !ks.modifiers.platform
        };
        cmd_matches
            && self.ctrl == ks.modifiers.control
            && self.alt == ks.modifiers.alt
            && self.shift == ks.modifiers.shift
            && (ks.key == self.key || normalize_key(&ks.key) == self.key)
    }

    pub fn is_function_key(&self) -> bool {
        is_function_key(&self.key)
    }

    pub fn is_non_typing(&self) -> bool {
        self.ctrl || self.alt || self.cmd || self.is_function_key()
    }

    pub fn is_standard_text_edit(&self) -> bool {
        let primary = if cfg!(target_os = "macos") {
            self.cmd && !self.ctrl
        } else {
            self.ctrl && !self.cmd
        };
        primary
            && !self.alt
            && ((!self.shift
                && matches!(
                    self.key.as_str(),
                    "a" | "c" | "x" | "v" | "z" | "y" | "home" | "end"
                ))
                || (self.shift && matches!(self.key.as_str(), "z" | "home" | "end")))
    }

    pub fn display(&self) -> String {
        self.format_with(true, |key| match key {
            "left" => "←".to_owned(),
            "right" => "→".to_owned(),
            "up" => "↑".to_owned(),
            "down" => "↓".to_owned(),
            "pageup" => "Page Up".to_owned(),
            "pagedown" => "Page Down".to_owned(),
            "back" => "Browser Back".to_owned(),
            "forward" => "Browser Forward".to_owned(),
            other => format_common_key(other),
        })
    }

    pub fn to_storage_string(&self) -> String {
        self.format_with(false, |key| match key {
            "left" => "Left".to_owned(),
            "right" => "Right".to_owned(),
            "up" => "Up".to_owned(),
            "down" => "Down".to_owned(),
            "pageup" => "PageUp".to_owned(),
            "pagedown" => "PageDown".to_owned(),
            "back" => "Back".to_owned(),
            "forward" => "Forward".to_owned(),
            other => format_common_key(other),
        })
    }

    fn format_with(&self, _display: bool, key_fmt: impl FnOnce(&str) -> String) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.cmd {
            parts.push("Cmd".to_owned());
        }
        if self.ctrl {
            parts.push("Ctrl".to_owned());
        }
        if self.alt {
            parts.push("Alt".to_owned());
        }
        if self.shift {
            parts.push("Shift".to_owned());
        }
        parts.push(key_fmt(&self.key));
        parts.join("+")
    }

    pub fn parse(input: &str) -> Option<Self> {
        let mut rest = input.trim();
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut cmd = false;
        loop {
            if let Some(next) =
                strip_modifier(rest, "ctrl").or_else(|| strip_modifier(rest, "control"))
            {
                if ctrl {
                    return None;
                }
                ctrl = true;
                rest = next;
            } else if let Some(next) = strip_modifier(rest, "alt") {
                if alt {
                    return None;
                }
                alt = true;
                rest = next;
            } else if let Some(next) = strip_modifier(rest, "shift") {
                if shift {
                    return None;
                }
                shift = true;
                rest = next;
            } else if let Some(next) = strip_modifier(rest, "cmd")
                .or_else(|| strip_modifier(rest, "command"))
                .or_else(|| strip_modifier(rest, "⌘"))
            {
                if cmd {
                    return None;
                }
                cmd = true;
                rest = next;
            } else {
                break;
            }
        }
        let key = normalize_key(rest);
        if key.is_empty() || key == "escape" || (key == "tab" && !ctrl && !alt && !cmd) {
            return None;
        }
        if !is_valid_key(&key) {
            return None;
        }
        Some(Self {
            ctrl,
            alt,
            shift,
            cmd,
            key,
        })
    }
}

fn strip_modifier<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    input[prefix.len()..]
        .trim_start()
        .strip_prefix('+')
        .map(str::trim_start)
}

fn is_valid_key(key: &str) -> bool {
    (key.chars().count() == 1 && !key.chars().any(char::is_control))
        || is_function_key(key)
        || matches!(
            key,
            "left"
                | "right"
                | "up"
                | "down"
                | "pageup"
                | "pagedown"
                | "home"
                | "end"
                | "insert"
                | "delete"
                | "backspace"
                | "enter"
                | "tab"
                | "space"
                | "menu"
                | "back"
                | "forward"
        )
}

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
}

fn format_common_key(key: &str) -> String {
    match key {
        "home" => "Home".to_owned(),
        "end" => "End".to_owned(),
        "insert" => "Insert".to_owned(),
        "delete" => "Delete".to_owned(),
        "backspace" => "Backspace".to_owned(),
        "enter" => "Enter".to_owned(),
        "tab" => "Tab".to_owned(),
        "space" => "Space".to_owned(),
        "menu" => "Menu".to_owned(),
        other if is_function_key(other) => other.to_ascii_uppercase(),
        other if other.len() == 1 && other.as_bytes()[0].is_ascii_alphabetic() => {
            other.to_ascii_uppercase()
        }
        other => other.to_owned(),
    }
}

fn normalize_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match trimmed.to_lowercase().as_str() {
        "←" | "left" => "left".to_owned(),
        "→" | "right" => "right".to_owned(),
        "↑" | "up" => "up".to_owned(),
        "↓" | "down" => "down".to_owned(),
        "page up" | "pageup" | "pgup" => "pageup".to_owned(),
        "page down" | "pagedown" | "pgdn" => "pagedown".to_owned(),
        "del" | "delete" => "delete".to_owned(),
        "return" | "enter" => "enter".to_owned(),
        "esc" | "escape" => "escape".to_owned(),
        "browser back" | "back" => "back".to_owned(),
        "browser forward" | "forward" => "forward".to_owned(),
        "−" => "-".to_owned(),
        "＋" => "+".to_owned(),
        "，" => ",".to_owned(),
        other => other.to_owned(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutOverrides {
    overrides: BTreeMap<ShortcutAction, Vec<KeyChord>>,
}

impl Serialize for ShortcutOverrides {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = BTreeMap::new();
        for (&action, chords) in &self.overrides {
            let encoded: Vec<String> = chords.iter().map(KeyChord::to_storage_string).collect();
            map.insert(action.id(), encoded);
        }
        map.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ShortcutOverrides {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = HashMap::<String, Vec<String>>::deserialize(deserializer)?;
        let mut overrides = BTreeMap::new();
        for (id, specs) in raw {
            let Some(action) = ShortcutAction::from_id(&id) else {
                continue;
            };
            let mut chords = Vec::new();
            for spec in specs {
                if let Some(chord) = KeyChord::parse(&spec)
                    && !chords.contains(&chord)
                {
                    chords.push(chord);
                }
            }
            if chords != action.defaults() {
                overrides.insert(action, chords);
            }
        }
        let mut settings = Self { overrides };
        // Older versions allowed users to assign these keys to other commands.
        // Keep those choices ahead of defaults introduced in a later release.
        if !settings.is_empty() {
            for action in [
                ShortcutAction::QuickOpen,
                ShortcutAction::SearchOutline,
                ShortcutAction::FindInTabs,
                ShortcutAction::SmartCopySelection,
                ShortcutAction::MoveTabLeft,
                ShortcutAction::MoveTabRight,
            ] {
                if !settings.is_customized(action)
                    && !settings
                        .find_conflicts(action, &action.defaults())
                        .is_empty()
                {
                    settings.clear(action);
                }
            }
        }
        Ok(settings)
    }
}

impl ShortcutOverrides {
    pub fn is_empty(&self) -> bool {
        self.overrides.is_empty()
    }

    pub fn is_customized(&self, action: ShortcutAction) -> bool {
        self.overrides.contains_key(&action)
    }

    pub fn bindings(&self, action: ShortcutAction) -> Vec<KeyChord> {
        self.overrides
            .get(&action)
            .cloned()
            .unwrap_or_else(|| action.defaults())
    }

    pub fn display_primary(&self, action: ShortcutAction) -> String {
        self.bindings(action)
            .into_iter()
            .next()
            .map(|chord| chord.display())
            .unwrap_or_default()
    }

    pub fn display_joined(&self, action: ShortcutAction) -> String {
        self.bindings(action)
            .into_iter()
            .map(|chord| chord.display())
            .collect::<Vec<_>>()
            .join(" / ")
    }

    pub fn matches(&self, action: ShortcutAction, ks: &Keystroke) -> bool {
        self.bindings(action)
            .iter()
            .any(|chord| chord.matches_keystroke(ks))
    }

    pub fn matches_in_context(&self, action: ShortcutAction, ks: &Keystroke, typing: bool) -> bool {
        self.bindings(action)
            .iter()
            .any(|chord| (!typing || chord.is_non_typing()) && chord.matches_keystroke(ks))
    }

    // Even modified navigation keys belong to the editor while entering text.
    pub(crate) fn tab_move_direction(&self, ks: &Keystroke, typing: bool) -> Option<bool> {
        if typing {
            None
        } else if self.matches(ShortcutAction::MoveTabLeft, ks) {
            Some(true)
        } else if self.matches(ShortcutAction::MoveTabRight, ks) {
            Some(false)
        } else {
            None
        }
    }

    pub fn matches_for_capture(
        &self,
        action: ShortcutAction,
        ks: &Keystroke,
        typing: bool,
    ) -> bool {
        self.bindings(action).iter().any(|chord| {
            (!typing || (chord.is_non_typing() && !chord.is_standard_text_edit()))
                && chord.matches_keystroke(ks)
        })
    }

    pub fn matches_any_non_typing(&self, ks: &Keystroke, actions: &[ShortcutAction]) -> bool {
        actions.iter().any(|&action| {
            self.bindings(action)
                .iter()
                .any(|chord| chord.is_non_typing() && chord.matches_keystroke(ks))
        })
    }

    pub fn find_conflicts(
        &self,
        action: ShortcutAction,
        chords: &[KeyChord],
    ) -> Vec<(ShortcutAction, KeyChord)> {
        let mut conflicts = Vec::new();
        for &other in ShortcutAction::ALL {
            if other == action || !action.scope().overlaps(other.scope()) {
                continue;
            }
            let other_chords = self.bindings(other);
            for chord in chords {
                if other_chords.contains(chord) {
                    conflicts.push((other, chord.clone()));
                }
            }
        }
        conflicts
    }

    pub fn set_bindings(&mut self, action: ShortcutAction, chords: Vec<KeyChord>) {
        let mut deduped = Vec::with_capacity(chords.len());
        for chord in chords {
            if !deduped.contains(&chord) {
                deduped.push(chord);
            }
        }
        if deduped == action.defaults() {
            self.overrides.remove(&action);
        } else {
            self.overrides.insert(action, deduped);
        }
    }

    pub fn replace_bindings(&mut self, action: ShortcutAction, chords: Vec<KeyChord>) {
        for (other, chord) in self.find_conflicts(action, &chords) {
            let remaining = self
                .bindings(other)
                .into_iter()
                .filter(|existing| existing != &chord)
                .collect();
            self.set_bindings(other, remaining);
        }
        self.set_bindings(action, chords);
    }

    pub fn clear(&mut self, action: ShortcutAction) {
        self.set_bindings(action, Vec::new());
    }

    pub fn reset(&mut self, action: ShortcutAction) {
        self.overrides.remove(&action);
    }

    pub fn reset_all(&mut self) {
        self.overrides.clear();
    }

    pub fn format_tip(&self, zh: &str, en: &str, action: ShortcutAction) -> String {
        let title = if language().is_english() { en } else { zh };
        let key = self.display_primary(action);
        if key.is_empty() {
            title.to_owned()
        } else if language().is_english() {
            format!("{title} ({key})")
        } else {
            format!("{title}（{key}）")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    fn ks(ctrl: bool, alt: bool, shift: bool, key: &str) -> Keystroke {
        Keystroke {
            modifiers: Modifiers {
                control: ctrl,
                alt,
                shift,
                platform: false,
                function: false,
            },
            key: key.to_owned(),
            key_char: None,
        }
    }

    #[test]
    fn default_shortcuts_have_no_conflicts_within_overlapping_scopes() {
        let defaults = ShortcutOverrides::default();
        for &action in ShortcutAction::ALL {
            assert!(
                !defaults.bindings(action).is_empty(),
                "missing default for {}",
                action.id()
            );
            assert_eq!(
                defaults.find_conflicts(action, &defaults.bindings(action)),
                Vec::new(),
                "default conflict for {}",
                action.id()
            );
        }
    }

    #[test]
    fn key_chord_parse_display_and_storage_round_trip() {
        for (input, display, storage) in [
            ("Ctrl++", "Ctrl++", "Ctrl++"),
            ("Ctrl+=", "Ctrl+=", "Ctrl+="),
            ("Ctrl + O", "Ctrl+O", "Ctrl+O"),
            ("Alt+←", "Alt+←", "Alt+Left"),
            ("Alt + ←", "Alt+←", "Alt+Left"),
            ("Page Up", "Page Up", "PageUp"),
            ("Ctrl+Shift+Tab", "Ctrl+Shift+Tab", "Ctrl+Shift+Tab"),
            ("f11", "F11", "F11"),
            ("Ctrl+，", "Ctrl+,", "Ctrl+,"),
        ] {
            let parsed = KeyChord::parse(input).unwrap_or_else(|| panic!("parse failed: {input}"));
            assert_eq!(parsed.display(), display);
            assert_eq!(parsed.to_storage_string(), storage);
            assert_eq!(KeyChord::parse(storage), Some(parsed));
        }
        for invalid in [
            "",
            "Esc",
            "Ctrl+Esc",
            "Tab",
            "Shift+Tab",
            "Ctrl+Ctrl+O",
            "Shift",
        ] {
            assert_eq!(KeyChord::parse(invalid), None, "should reject {invalid}");
        }
    }

    #[test]
    fn from_keystroke_matches_and_rejects_reserved_keys() {
        let chord = KeyChord::from_keystroke(&ks(true, false, true, "H")).unwrap();
        assert_eq!(chord.display(), "Ctrl+Shift+H");
        assert!(chord.matches_keystroke(&ks(true, false, true, "h")));
        assert!(!chord.matches_keystroke(&ks(true, false, false, "h")));

        let non_ascii = KeyChord::from_keystroke(&ks(true, false, false, "Ä")).unwrap();
        assert_eq!(non_ascii.key, "ä");
        assert!(non_ascii.matches_keystroke(&ks(true, false, false, "Ä")));
        assert!(non_ascii.matches_keystroke(&ks(true, false, false, "ä")));

        assert_eq!(
            KeyChord::from_keystroke(&ks(false, false, false, "escape")),
            Err(CaptureError::Cancelled)
        );
        assert_eq!(
            KeyChord::from_keystroke(&ks(true, false, false, "escape")),
            Err(CaptureError::ReservedEscapeKey)
        );
        assert_eq!(
            KeyChord::from_keystroke(&ks(false, false, false, "tab")),
            Err(CaptureError::ReservedFocusKey)
        );
        assert_eq!(
            KeyChord::from_keystroke(&ks(false, false, true, "tab")),
            Err(CaptureError::ReservedFocusKey)
        );
        let mut win_ks = ks(true, false, false, "o");
        win_ks.modifiers.platform = true;
        #[cfg(not(target_os = "macos"))]
        assert_eq!(
            KeyChord::from_keystroke(&win_ks),
            Err(CaptureError::PlatformModifier)
        );
        #[cfg(target_os = "macos")]
        {
            let mut cmd_ks = ks(false, false, false, "o");
            cmd_ks.modifiers.platform = true;
            let parsed = KeyChord::from_keystroke(&cmd_ks).unwrap();
            assert_eq!(parsed.display(), "Cmd+O");
            assert!(parsed.matches_keystroke(&cmd_ks));
        }
        assert_eq!(
            KeyChord::from_keystroke(&ks(false, false, false, "\n")),
            Err(CaptureError::UnsupportedKey)
        );
        assert_eq!(
            KeyChord::from_keystroke(&ks(false, false, false, "unknown_key")),
            Err(CaptureError::UnsupportedKey)
        );
        for modifier_key in ["control", "ctrl", "shift", "alt"] {
            assert_eq!(
                KeyChord::from_keystroke(&ks(true, false, false, modifier_key)),
                Err(CaptureError::ModifierOnly)
            );
        }
        let captured = KeyChord::from_keystroke(&ks(false, true, false, "left")).unwrap();
        assert_eq!(
            KeyChord::parse(&captured.to_storage_string()),
            Some(captured)
        );
    }

    #[test]
    fn new_default_shortcuts_do_not_override_custom_bindings_from_previous_versions() {
        let mut old = ShortcutOverrides::default();
        let keys = ShortcutAction::FindInTabs.defaults();
        old.set_bindings(ShortcutAction::OpenPdf, keys.clone());
        let upgraded: ShortcutOverrides =
            serde_json::from_value(serde_json::to_value(old).unwrap()).unwrap();
        assert_eq!(upgraded.bindings(ShortcutAction::OpenPdf), keys);
        assert!(upgraded.bindings(ShortcutAction::FindInTabs).is_empty());
        assert!(!upgraded.bindings(ShortcutAction::QuickOpen).is_empty());
    }

    #[test]
    fn move_tab_shortcuts_respect_direction_text_focus_and_custom_bindings() {
        let mut shortcuts = ShortcutOverrides::default();
        for (key, back) in [("pageup", true), ("pagedown", false)] {
            let movement = ks(true, false, true, key);
            assert_eq!(shortcuts.tab_move_direction(&movement, false), Some(back));
            assert_eq!(shortcuts.tab_move_direction(&movement, true), None);
            for (ctrl, shift) in [(false, false), (true, false), (false, true)] {
                assert_eq!(
                    shortcuts.tab_move_direction(&ks(ctrl, false, shift, key), false),
                    None
                );
            }
        }

        shortcuts.set_bindings(
            ShortcutAction::MoveTabLeft,
            vec![KeyChord::parse("L").unwrap()],
        );
        shortcuts.clear(ShortcutAction::MoveTabRight);
        let restored: ShortcutOverrides =
            serde_json::from_value(serde_json::to_value(&shortcuts).unwrap()).unwrap();
        assert_eq!(restored, shortcuts);
        let key = ks(false, false, false, "l");
        assert_eq!(restored.tab_move_direction(&key, false), Some(true));
        assert_eq!(restored.tab_move_direction(&key, true), None);
        for key in ["pageup", "pagedown"] {
            assert_eq!(
                restored.tab_move_direction(&ks(true, false, true, key), false),
                None
            );
        }
    }

    #[test]
    fn upgrading_preserves_existing_bindings_for_move_tab_keys() {
        let shortcuts: ShortcutOverrides = serde_json::from_str(
            r#"{"prev_tab":["Ctrl+Shift+PgUp"],"next_tab":["Ctrl+Shift+Page Down"]}"#,
        )
        .unwrap();
        for (key, switch) in [
            ("pageup", ShortcutAction::PrevTab),
            ("pagedown", ShortcutAction::NextTab),
        ] {
            let chord = ks(true, false, true, key);
            assert!(shortcuts.matches(switch, &chord));
            assert_eq!(shortcuts.tab_move_direction(&chord, false), None);
        }
    }

    #[test]
    fn overrides_serde_ignores_unknown_actions_and_invalid_chords() {
        let json = r#"{
            "open_pdf": ["Ctrl+Shift+O", "Tab", "Ctrl+Shift+O"],
            "future_action": ["Ctrl+K"],
            "find": ["Invalid+Key+"]
        }"#;
        let parsed: ShortcutOverrides = serde_json::from_str(json).unwrap();
        assert_eq!(
            parsed.bindings(ShortcutAction::OpenPdf),
            vec![KeyChord::parse("Ctrl+Shift+O").unwrap()]
        );
        assert_eq!(parsed.bindings(ShortcutAction::Find), Vec::new());

        let round_trip: ShortcutOverrides =
            serde_json::from_value(serde_json::to_value(&parsed).unwrap()).unwrap();
        assert_eq!(round_trip, parsed);
    }

    #[test]
    fn conflicts_replace_clear_reset_and_scope_isolation() {
        let mut overrides = ShortcutOverrides::default();
        let primary = if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Ctrl"
        };
        // SnapshotCopy and CopySelection both default to primary+C and do not conflict.
        let primary_c = vec![KeyChord::parse(&format!("{primary}+C")).unwrap()];
        assert!(
            overrides
                .find_conflicts(ShortcutAction::SnapshotCopy, &primary_c)
                .is_empty()
        );
        // ToggleSnapshot has Scope::Both, so Alt+T conflicts with Reader action TranslateSelection.
        let alt_t = vec![KeyChord::parse("Alt+T").unwrap()];
        let conflicts = overrides.find_conflicts(ShortcutAction::ToggleSnapshot, &alt_t);
        assert_eq!(
            conflicts,
            vec![(ShortcutAction::TranslateSelection, alt_t[0].clone())]
        );

        // Replacing Redo's primary+Shift+Z onto OpenPdf preserves primary+Y on Redo.
        let primary_shift_z = vec![KeyChord::parse(&format!("{primary}+Shift+Z")).unwrap()];
        overrides.replace_bindings(ShortcutAction::OpenPdf, primary_shift_z.clone());
        assert_eq!(overrides.bindings(ShortcutAction::OpenPdf), primary_shift_z);
        assert_eq!(
            overrides.bindings(ShortcutAction::RedoAnnotation),
            vec![KeyChord::parse(&format!("{primary}+Y")).unwrap()]
        );

        overrides.clear(ShortcutAction::OpenPdf);
        assert_eq!(overrides.bindings(ShortcutAction::OpenPdf), Vec::new());
        assert_eq!(overrides.display_primary(ShortcutAction::OpenPdf), "");

        overrides.reset(ShortcutAction::OpenPdf);
        assert_eq!(
            overrides.bindings(ShortcutAction::OpenPdf),
            ShortcutAction::OpenPdf.defaults()
        );

        overrides.reset_all();
        assert!(overrides.is_empty());
    }
}
