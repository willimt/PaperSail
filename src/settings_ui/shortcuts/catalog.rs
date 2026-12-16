use crate::preferences::ViewMode;

pub(super) struct Group {
    pub title: &'static str,
    pub english: &'static str,
    pub entries: &'static [Entry],
}

pub(super) struct Entry {
    pub action: &'static str,
    pub english: &'static str,
    pub keys: &'static str,
}

const fn entry(action: &'static str, english: &'static str, keys: &'static str) -> Entry {
    Entry {
        action,
        english,
        keys,
    }
}

const fn layout(mode: ViewMode, english: &'static str) -> Entry {
    entry(mode.source_label(), english, mode.shortcut())
}

pub(super) static GROUPS: &[Group] = &[
    Group {
        title: "文件与工作区",
        english: "Files and workspace",
        entries: &[
            entry("打开 PDF", "Open PDF", "Ctrl+O"),
            entry(
                "搜索标签页与最近文档",
                "Search tabs and recent documents",
                "Ctrl+K",
            ),
            entry("搜索文档目录", "Search document outline", "Ctrl+Shift+O"),
            entry(
                "在参考页打开选中的目录搜索结果",
                "Open the selected outline result in the reference pane",
                "Shift+Enter",
            ),
            entry("关闭当前标签", "Close current tab", "Ctrl+W"),
            entry(
                "用鼠标中键关闭标签",
                "Close the tab under the pointer",
                "Middle click",
            ),
            entry("恢复刚关闭的标签", "Reopen closed tab", "Ctrl+Shift+T"),
            entry("切换到下一个标签", "Switch to next tab", "Ctrl+Tab"),
            entry(
                "切换到上一个标签",
                "Switch to previous tab",
                "Ctrl+Shift+Tab",
            ),
            entry("另存批注副本", "Save annotated copy", "Ctrl+S"),
            entry("打印文档", "Print document", "Ctrl+P"),
            entry(
                "输入密码后解锁 PDF",
                "Unlock PDF from the password field",
                "Enter",
            ),
            entry(
                "关闭等待解锁的标签",
                "Close the tab awaiting a password",
                "Esc",
            ),
            entry("打开设置", "Open settings", "Ctrl+,"),
            entry(
                "打开命令面板，可输入页码或缩放比例",
                "Open command palette, enter a page number or zoom percentage",
                "Ctrl+Shift+P",
            ),
        ],
    },
    Group {
        title: "阅读与缩放",
        english: "Reading and zoom",
        entries: &[
            layout(ViewMode::Continuous, "Continuous scrolling"),
            layout(ViewMode::Single, "Single page"),
            layout(ViewMode::Facing, "Two-page view"),
            layout(ViewMode::Cover, "Two-page view with separate cover"),
            entry(
                "单页浏览时向上或向下滚动翻页",
                "Scroll up or down to turn a page in single-page view",
                "Wheel",
            ),
            entry(
                "单页浏览时在放大的页面内上下滚动",
                "Scroll within a zoomed page in single-page view",
                "Alt+Wheel",
            ),
            entry("切换禅模式", "Toggle Zen mode", "Ctrl+Shift+J"),
            entry("切换窗口全屏", "Toggle fullscreen", "F11"),
            entry(
                "退出禅模式或全屏阅读",
                "Leave Zen mode or fullscreen reading",
                "Esc",
            ),
            entry("显示或收起导航侧栏", "Toggle navigation sidebar", "F12"),
            entry("放大主视图", "Zoom in on the main view", "Ctrl++ / Ctrl+="),
            entry("缩小主视图", "Zoom out on the main view", "Ctrl+-"),
            entry("恢复 100% 缩放", "Reset zoom to 100%", "Ctrl+0"),
            entry(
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
            entry("上一页", "Previous page", "←"),
            entry("下一页", "Next page", "→"),
            entry(
                "上一页（双页布局按整组翻页）",
                "Previous page or facing-page spread",
                "Page Up",
            ),
            entry(
                "下一页（双页布局按整组翻页）",
                "Next page or facing-page spread",
                "Page Down",
            ),
            entry("跳到首页", "Go to first page", "Home"),
            entry("跳到末页", "Go to last page", "End"),
            entry("输入要跳转的页码", "Enter a page number", "Ctrl+G"),
            entry(
                "编辑当前聚焦的页码控件",
                "Edit the focused page number",
                "Enter / Space",
            ),
            entry(
                "在全屏、禅模式或欢迎页打开命令面板",
                "Open the command palette in fullscreen, Zen mode or the welcome screen",
                "Ctrl+G",
            ),
            entry("跳到输入的页码", "Go to the entered page number", "Enter"),
            entry("取消页码输入", "Cancel page number entry", "Esc"),
            entry(
                "返回跳转前的位置",
                "Go back to the previous location",
                "Alt+←",
            ),
            entry(
                "前进到下一处跳转位置",
                "Go forward in navigation history",
                "Alt+→",
            ),
            entry(
                "添加或移除本页书签",
                "Toggle bookmark on this page",
                "Ctrl+D",
            ),
            entry(
                "打开当前聚焦书签的菜单",
                "Open menu for focused bookmark",
                "Shift+F10 / Menu",
            ),
            entry(
                "确认书签名称",
                "Apply bookmark name while renaming",
                "Enter",
            ),
            entry("取消书签重命名", "Cancel bookmark rename", "Esc"),
        ],
    },
    Group {
        title: "查找与选词",
        english: "Find and text selection",
        entries: &[
            entry("打开文档查找", "Find in document", "Ctrl+F"),
            entry(
                "查找框内跳到下一处匹配",
                "Next match in the search field",
                "Enter / ↓",
            ),
            entry(
                "查找框内跳到上一处匹配",
                "Previous match in the search field",
                "Shift+Enter / ↑",
            ),
            entry(
                "查找栏打开时跳到下一处匹配",
                "Next match while the find bar is open",
                "F3",
            ),
            entry(
                "查找栏打开时跳到上一处匹配",
                "Previous match while the find bar is open",
                "Shift+F3",
            ),
            entry("关闭查找栏", "Close find bar", "Esc"),
            entry("复制选中的 PDF 文字", "Copy selected PDF text", "Ctrl+C"),
            entry("取消 PDF 文字选区", "Clear PDF text selection", "Esc"),
            entry(
                "查询选中单词或短语",
                "Look up selected word or phrase",
                "Ctrl+Shift+D",
            ),
            entry("关闭释义卡", "Close definition card", "Esc"),
        ],
    },
    Group {
        title: "批注与编辑",
        english: "Annotations and editing",
        entries: &[
            entry("高亮选中的文字", "Highlight selected text", "Ctrl+Shift+H"),
            entry(
                "删除选中的文字标记",
                "Delete selected text markup",
                "Delete",
            ),
            entry("撤销批注修改", "Undo annotation edit", "Ctrl+Z"),
            entry(
                "重做批注修改",
                "Redo annotation edit",
                "Ctrl+Y / Ctrl+Shift+Z",
            ),
            entry(
                "开启或关闭添加便签模式",
                "Toggle Add note mode",
                "Ctrl+Shift+N",
            ),
            entry(
                "确认便签或文本框编辑",
                "Apply note or text box edit",
                "Ctrl+Enter",
            ),
            entry(
                "在便签或文本框中换行",
                "Insert a line break in a note or text box",
                "Enter",
            ),
            entry(
                "取消当前便签或文本框编辑",
                "Cancel note or text box edit",
                "Esc",
            ),
            entry(
                "编辑已添加的本地便签时删除它",
                "Delete the existing local note being edited",
                "Ctrl+Shift+Delete",
            ),
            entry("退出绘图工具", "Exit drawing tool", "Esc"),
            entry("取消选中的文字标记", "Deselect text markup", "Esc"),
        ],
    },
    Group {
        title: "区域截图",
        english: "Page region capture",
        entries: &[
            entry(
                "复制框选区域为图片",
                "Copy selected region as image",
                "Ctrl+C",
            ),
            entry(
                "将框选区域保存为 PNG",
                "Save selected region as PNG",
                "Ctrl+S",
            ),
            entry("退出截图模式", "Exit capture mode", "Esc"),
        ],
    },
    Group {
        title: "菜单与面板",
        english: "Menus and panels",
        entries: &[
            entry("选择上一项", "Select previous item", "↑"),
            entry("选择下一项", "Select next item", "↓"),
            entry(
                "执行选中的菜单项或命令",
                "Activate selected item or command",
                "Enter",
            ),
            entry(
                "执行选中的右键菜单项或阅读模式",
                "Activate selected context menu item or reading mode",
                "Space",
            ),
            entry(
                "关闭当前菜单或面板",
                "Close the current menu or panel",
                "Esc",
            ),
            entry(
                "关闭标签或书签的右键菜单",
                "Dismiss the tab or bookmark context menu",
                "Tab / Shift+Tab",
            ),
            entry(
                "选择标签菜单中的第一项",
                "Select the first item in the tab menu",
                "Home",
            ),
            entry(
                "选择标签菜单中的最后一项",
                "Select the last item in the tab menu",
                "End",
            ),
            entry(
                "选择命令、文档或章节列表的首项或末项",
                "Select first or last command, document or chapter",
                "Ctrl+Home / Ctrl+End",
            ),
            entry(
                "在命令、文档或章节列表中翻页",
                "Page through commands, documents or chapters",
                "Page Up / Page Down",
            ),
            entry(
                "在选区菜单的颜色行切换到上一种颜色",
                "Previous color in the selection menu’s color row",
                "←",
            ),
            entry(
                "在选区菜单的颜色行切换到下一种颜色",
                "Next color in the selection menu’s color row",
                "→",
            ),
            entry("移至下一个控件", "Focus next control", "Tab"),
            entry("移至上一个控件", "Focus previous control", "Shift+Tab"),
        ],
    },
    Group {
        title: "Markdown 转 PDF 窗口",
        english: "Markdown to PDF window",
        entries: &[
            entry("添加 Markdown 文件", "Add Markdown files", "Ctrl+O"),
            entry("转换当前文件", "Convert current file", "Ctrl+Enter"),
            entry("转换全部文件", "Convert all files", "Ctrl+Shift+Enter"),
            entry(
                "停止当前任务，空闲时关闭窗口",
                "Stop the task or close the window when idle",
                "Esc",
            ),
            entry("关闭转换窗口", "Close conversion window", "Ctrl+W"),
        ],
    },
    Group {
        title: "设置窗口",
        english: "Settings window",
        entries: &[
            entry(
                "聚焦设置搜索框并选中搜索词",
                "Focus settings search and select its text",
                "Ctrl+F / Ctrl+,",
            ),
            entry(
                "在设置搜索框中选择上一分类",
                "Previous matching category in settings search",
                "↑",
            ),
            entry(
                "在设置搜索框中选择下一分类",
                "Next matching category in settings search",
                "↓",
            ),
            entry(
                "在设置搜索框中打开选中分类",
                "Open the selected category from settings search",
                "Enter",
            ),
            entry("清空设置搜索词", "Clear settings search", "Esc"),
            entry("关闭设置窗口", "Close settings window", "Ctrl+W"),
            entry(
                "搜索词为空时关闭设置",
                "Close settings when the search field is empty",
                "Esc",
            ),
            entry(
                "在更新清单地址输入框中检查更新",
                "Check for updates from the manifest URL field",
                "Enter",
            ),
            entry(
                "在字体选择器中选择上一种字体（字号框外）",
                "Select the previous font in the picker (outside the size field)",
                "↑",
            ),
            entry(
                "在字体选择器中选择下一种字体（字号框外）",
                "Select the next font in the picker (outside the size field)",
                "↓",
            ),
            entry(
                "应用所选字体与字号",
                "Apply the selected font and size",
                "Enter",
            ),
            entry("关闭字体选择器", "Dismiss the font picker", "Esc"),
            entry(
                "在快捷键列表中向上滚动",
                "Scroll up in the shortcut list",
                "↑",
            ),
            entry(
                "在快捷键列表中向下滚动",
                "Scroll down in the shortcut list",
                "↓",
            ),
            entry(
                "在快捷键列表中上翻一屏",
                "Scroll up one screen in the shortcut list",
                "Page Up",
            ),
            entry(
                "在快捷键列表中下翻一屏",
                "Scroll down one screen in the shortcut list",
                "Page Down",
            ),
            entry(
                "滚动到快捷键列表开头",
                "Scroll to the top of the shortcut list",
                "Home",
            ),
            entry(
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
            entry("全选文字", "Select all text", "Ctrl+A"),
            entry(
                "复制选中文字（密码框除外）",
                "Copy selected text outside password fields",
                "Ctrl+C",
            ),
            entry(
                "剪切选中文字（密码框除外）",
                "Cut selected text outside password fields",
                "Ctrl+X",
            ),
            entry("粘贴文字", "Paste text", "Ctrl+V"),
            entry("撤销文字编辑", "Undo text edit", "Ctrl+Z"),
            entry("重做文字编辑", "Redo text edit", "Ctrl+Y / Ctrl+Shift+Z"),
            entry("向左扩展选区", "Extend selection left", "Shift+←"),
            entry("向右扩展选区", "Extend selection right", "Shift+→"),
            entry(
                "在多行文本中向上扩选",
                "Extend selection up in multiline text",
                "Shift+↑",
            ),
            entry(
                "在多行文本中向下扩选",
                "Extend selection down in multiline text",
                "Shift+↓",
            ),
            entry("移到行首", "Move to start of line", "Home"),
            entry("移到行末", "Move to end of line", "End"),
            entry("扩选至行首", "Select to start of line", "Shift+Home"),
            entry("扩选至行末", "Select to end of line", "Shift+End"),
            entry(
                "移到多行文本开头",
                "Move to start of multiline text",
                "Ctrl+Home",
            ),
            entry(
                "移到多行文本末尾",
                "Move to end of multiline text",
                "Ctrl+End",
            ),
            entry(
                "扩选至多行文本开头",
                "Select to start of multiline text",
                "Ctrl+Shift+Home",
            ),
            entry(
                "扩选至多行文本末尾",
                "Select to end of multiline text",
                "Ctrl+Shift+End",
            ),
        ],
    },
];
