use crate::{preferences::ViewMode, shortcuts::ShortcutAction};

#[derive(Clone, Copy)]
pub(super) enum Binding {
    Custom(ShortcutAction),
    Follow(ShortcutAction),
    Fixed(&'static str),
}

pub(super) struct Group {
    pub title: &'static str,
    pub english: &'static str,
    pub entries: &'static [Entry],
}

pub(super) struct Entry {
    pub action: &'static str,
    pub english: &'static str,
    pub binding: Binding,
}

const fn custom(action: ShortcutAction) -> Entry {
    Entry {
        action: action.label_zh(),
        english: action.label_en(),
        binding: Binding::Custom(action),
    }
}

const fn follow(action: &'static str, english: &'static str, target: ShortcutAction) -> Entry {
    Entry {
        action,
        english,
        binding: Binding::Follow(target),
    }
}

const fn fixed(action: &'static str, english: &'static str, keys: &'static str) -> Entry {
    Entry {
        action,
        english,
        binding: Binding::Fixed(keys),
    }
}

const fn layout(mode: ViewMode) -> Entry {
    custom(mode.shortcut_action())
}

pub(super) static GROUPS: &[Group] = &[
    Group {
        title: "文件与工作区",
        english: "Files and workspace",
        entries: &[
            custom(ShortcutAction::OpenPdf),
            custom(ShortcutAction::QuickOpen),
            custom(ShortcutAction::SearchOutline),
            fixed(
                "在参考页打开选中的目录搜索结果",
                "Open the selected outline result in the reference pane",
                "Shift+Enter",
            ),
            custom(ShortcutAction::CloseTab),
            fixed(
                "用鼠标中键关闭标签",
                "Close the tab under the pointer",
                "Middle click",
            ),
            custom(ShortcutAction::ReopenClosedTab),
            custom(ShortcutAction::NextTab),
            custom(ShortcutAction::PrevTab),
            custom(ShortcutAction::MoveTabLeft),
            custom(ShortcutAction::MoveTabRight),
            custom(ShortcutAction::SaveAnnotatedCopy),
            custom(ShortcutAction::PrintDocument),
            fixed(
                "输入密码后解锁 PDF",
                "Unlock PDF from the password field",
                "Enter",
            ),
            fixed(
                "关闭等待解锁的标签",
                "Close the tab awaiting a password",
                "Esc",
            ),
            custom(ShortcutAction::OpenSettings),
            custom(ShortcutAction::ToggleCommandPalette),
        ],
    },
    Group {
        title: "阅读与缩放",
        english: "Reading and zoom",
        entries: &[
            layout(ViewMode::Continuous),
            layout(ViewMode::Single),
            layout(ViewMode::Facing),
            layout(ViewMode::Cover),
            fixed(
                "单页浏览时向上或向下滚动翻页",
                "Scroll up or down to turn a page in single-page view",
                "Wheel",
            ),
            fixed(
                "单页浏览时在放大的页面内上下滚动",
                "Scroll within a zoomed page in single-page view",
                "Alt+Wheel",
            ),
            custom(ShortcutAction::ToggleZen),
            custom(ShortcutAction::ToggleFullscreen),
            fixed(
                "退出禅模式或全屏阅读",
                "Leave Zen mode or fullscreen reading",
                "Esc",
            ),
            custom(ShortcutAction::ToggleSidebar),
            custom(ShortcutAction::ZoomIn),
            custom(ShortcutAction::ZoomOut),
            custom(ShortcutAction::ResetZoom),
            fixed(
                "在主视图中以指针位置为中心缩放",
                "Zoom around the pointer in the main view",
                "Ctrl+Wheel",
            ),
        ],
    },
    Group {
        title: "页面与书签",
        english: "Pages and bookmarks",
        entries: &[
            custom(ShortcutAction::PrevPage),
            custom(ShortcutAction::NextPage),
            custom(ShortcutAction::PrevSpread),
            custom(ShortcutAction::NextSpread),
            custom(ShortcutAction::FirstPage),
            custom(ShortcutAction::LastPage),
            custom(ShortcutAction::GoToPage),
            fixed(
                "编辑当前聚焦的页码控件",
                "Edit the focused page number",
                "Enter / Space",
            ),
            follow(
                "在欢迎页打开命令面板",
                "Open the command palette on the welcome screen",
                ShortcutAction::GoToPage,
            ),
            fixed("跳到输入的页码", "Go to the entered page number", "Enter"),
            fixed("取消页码输入", "Cancel page number entry", "Esc"),
            custom(ShortcutAction::NavBack),
            custom(ShortcutAction::NavForward),
            custom(ShortcutAction::ToggleBookmark),
            fixed(
                "打开当前聚焦书签的菜单",
                "Open menu for focused bookmark",
                "Shift+F10 / Menu",
            ),
            fixed(
                "确认书签名称",
                "Apply bookmark name while renaming",
                "Enter",
            ),
            fixed("取消书签重命名", "Cancel bookmark rename", "Esc"),
        ],
    },
    Group {
        title: "查找与选词",
        english: "Find and text selection",
        entries: &[
            custom(ShortcutAction::Find),
            custom(ShortcutAction::FindInTabs),
            fixed(
                "在跨标签查找结果中切换文档",
                "Switch documents in search results across tabs",
                "Ctrl+↑ / Ctrl+↓",
            ),
            fixed(
                "查找框内跳到下一处匹配",
                "Next match in the search field",
                "Enter / ↓",
            ),
            fixed(
                "查找框内跳到上一处匹配",
                "Previous match in the search field",
                "Shift+Enter / ↑",
            ),
            custom(ShortcutAction::FindNext),
            custom(ShortcutAction::FindPrev),
            fixed("关闭查找栏", "Close find bar", "Esc"),
            custom(ShortcutAction::CopySelection),
            custom(ShortcutAction::SmartCopySelection),
            fixed("取消 PDF 文字选区", "Clear PDF text selection", "Esc"),
            custom(ShortcutAction::LookupSelection),
            custom(ShortcutAction::TranslateSelection),
            fixed("关闭释义卡", "Close definition card", "Esc"),
        ],
    },
    Group {
        title: "批注与编辑",
        english: "Annotations and editing",
        entries: &[
            custom(ShortcutAction::HighlightSelection),
            custom(ShortcutAction::DeleteSelectedMarkup),
            custom(ShortcutAction::UndoAnnotation),
            custom(ShortcutAction::RedoAnnotation),
            custom(ShortcutAction::ToggleNoteMode),
            fixed(
                "确认便签或文本框编辑",
                "Apply note or text box edit",
                "Ctrl+Enter",
            ),
            fixed(
                "在便签或文本框中换行",
                "Insert a line break in a note or text box",
                "Enter",
            ),
            fixed(
                "取消当前便签或文本框编辑",
                "Cancel note or text box edit",
                "Esc",
            ),
            fixed(
                "编辑已添加的本地便签时删除它",
                "Delete the existing local note being edited",
                "Ctrl+Shift+Delete",
            ),
            fixed("退出绘图工具", "Exit drawing tool", "Esc"),
            fixed("取消选中的文字标记", "Deselect text markup", "Esc"),
        ],
    },
    Group {
        title: "区域截图",
        english: "Page region capture",
        entries: &[
            custom(ShortcutAction::ToggleSnapshot),
            custom(ShortcutAction::SnapshotCopy),
            custom(ShortcutAction::SnapshotSave),
            fixed("退出截图模式", "Exit capture mode", "Esc"),
        ],
    },
    Group {
        title: "菜单与面板",
        english: "Menus and panels",
        entries: &[
            fixed("选择上一项", "Select previous item", "↑"),
            fixed("选择下一项", "Select next item", "↓"),
            fixed(
                "执行选中的菜单项或命令",
                "Activate selected item or command",
                "Enter",
            ),
            fixed(
                "执行选中的右键菜单项或阅读模式",
                "Activate selected context menu item or reading mode",
                "Space",
            ),
            fixed(
                "关闭当前菜单或面板",
                "Close the current menu or panel",
                "Esc",
            ),
            fixed(
                "关闭标签或书签的右键菜单",
                "Dismiss the tab or bookmark context menu",
                "Tab / Shift+Tab",
            ),
            fixed(
                "选择标签菜单中的第一项",
                "Select the first item in the tab menu",
                "Home",
            ),
            fixed(
                "选择标签菜单中的最后一项",
                "Select the last item in the tab menu",
                "End",
            ),
            fixed(
                "选择命令、文档或章节列表的首项或末项",
                "Select first or last command, document or chapter",
                "Ctrl+Home / Ctrl+End",
            ),
            fixed(
                "在命令、文档或章节列表中翻页",
                "Page through commands, documents or chapters",
                "Page Up / Page Down",
            ),
            fixed(
                "在选区菜单的颜色行切换到上一种颜色",
                "Previous color in the selection menu’s color row",
                "←",
            ),
            fixed(
                "在选区菜单的颜色行切换到下一种颜色",
                "Next color in the selection menu’s color row",
                "→",
            ),
            fixed("移至下一个控件", "Focus next control", "Tab"),
            fixed("移至上一个控件", "Focus previous control", "Shift+Tab"),
        ],
    },
    Group {
        title: "Markdown 转 PDF 窗口",
        english: "Markdown to PDF window",
        entries: &[
            fixed("添加 Markdown 文件", "Add Markdown files", "Ctrl+O"),
            fixed("转换当前文件", "Convert current file", "Ctrl+Enter"),
            fixed("转换全部文件", "Convert all files", "Ctrl+Shift+Enter"),
            fixed(
                "停止当前任务，空闲时关闭窗口",
                "Stop the task or close the window when idle",
                "Esc",
            ),
            fixed("关闭转换窗口", "Close conversion window", "Ctrl+W"),
        ],
    },
    Group {
        title: "设置窗口",
        english: "Settings window",
        entries: &[
            fixed(
                "聚焦设置搜索框并选中搜索词",
                "Focus settings search and select its text",
                "Ctrl+F / Ctrl+,",
            ),
            fixed(
                "在设置搜索框中选择上一分类",
                "Previous matching category in settings search",
                "↑",
            ),
            fixed(
                "在设置搜索框中选择下一分类",
                "Next matching category in settings search",
                "↓",
            ),
            fixed(
                "在设置搜索框中打开选中分类",
                "Open the selected category from settings search",
                "Enter",
            ),
            fixed("清空设置搜索词", "Clear settings search", "Esc"),
            fixed("关闭设置窗口", "Close settings window", "Ctrl+W"),
            fixed(
                "搜索词为空时关闭设置",
                "Close settings when the search field is empty",
                "Esc",
            ),
            fixed(
                "在更新清单地址输入框中检查更新",
                "Check for updates from the manifest URL field",
                "Enter",
            ),
            fixed(
                "在字体选择器中选择上一种字体（字号框外）",
                "Select the previous font in the picker (outside the size field)",
                "↑",
            ),
            fixed(
                "在字体选择器中选择下一种字体（字号框外）",
                "Select the next font in the picker (outside the size field)",
                "↓",
            ),
            fixed(
                "应用所选字体与字号",
                "Apply the selected font and size",
                "Enter",
            ),
            fixed("关闭字体选择器", "Dismiss the font picker", "Esc"),
            fixed(
                "在快捷键列表中向上滚动",
                "Scroll up in the shortcut list",
                "↑",
            ),
            fixed(
                "在快捷键列表中向下滚动",
                "Scroll down in the shortcut list",
                "↓",
            ),
            fixed(
                "在快捷键列表中上翻一屏",
                "Scroll up one screen in the shortcut list",
                "Page Up",
            ),
            fixed(
                "在快捷键列表中下翻一屏",
                "Scroll down one screen in the shortcut list",
                "Page Down",
            ),
            fixed(
                "滚动到快捷键列表开头",
                "Scroll to the top of the shortcut list",
                "Home",
            ),
            fixed(
                "滚动到快捷键列表末尾",
                "Scroll to the bottom of the shortcut list",
                "End",
            ),
        ],
    },
    Group {
        title: "文本输入框",
        english: "Text fields",
        entries: &[
            fixed("全选文字", "Select all text", "Ctrl+A"),
            fixed(
                "复制选中文字（密码框除外）",
                "Copy selected text outside password fields",
                "Ctrl+C",
            ),
            fixed(
                "剪切选中文字（密码框除外）",
                "Cut selected text outside password fields",
                "Ctrl+X",
            ),
            fixed("粘贴文字", "Paste text", "Ctrl+V"),
            fixed("撤销文字编辑", "Undo text edit", "Ctrl+Z"),
            fixed("重做文字编辑", "Redo text edit", "Ctrl+Y / Ctrl+Shift+Z"),
            fixed("向左扩展选区", "Extend selection left", "Shift+←"),
            fixed("向右扩展选区", "Extend selection right", "Shift+→"),
            fixed(
                "在多行文本中向上扩选",
                "Extend selection up in multiline text",
                "Shift+↑",
            ),
            fixed(
                "在多行文本中向下扩选",
                "Extend selection down in multiline text",
                "Shift+↓",
            ),
            fixed("移到行首", "Move to start of line", "Home"),
            fixed("移到行末", "Move to end of line", "End"),
            fixed("扩选至行首", "Select to start of line", "Shift+Home"),
            fixed("扩选至行末", "Select to end of line", "Shift+End"),
            fixed(
                "移到多行文本开头",
                "Move to start of multiline text",
                "Ctrl+Home",
            ),
            fixed(
                "移到多行文本末尾",
                "Move to end of multiline text",
                "Ctrl+End",
            ),
            fixed(
                "扩选至多行文本开头",
                "Select to start of multiline text",
                "Ctrl+Shift+Home",
            ),
            fixed(
                "扩选至多行文本末尾",
                "Select to end of multiline text",
                "Ctrl+Shift+End",
            ),
        ],
    },
];
