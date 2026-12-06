pub(super) fn english(source: &str) -> Option<&'static str> {
    Some(match source {
        "自定义" => "Custom",
        "浅色配色" => "Light palette",
        "深色配色" => "Dark palette",
        "界面底色" => "Surface",
        "强调色" => "Accent",
        "还原颜色" => "Reset colors",
        "强调色会按底色调整对比度，色值保留你的选择。" => {
            "Accent contrast adapts to the surface. Your chosen color values are preserved."
        }
        "外观" => "Appearance",
        "批注与手写签名" => "Annotations",
        "词典与查词" => "Dictionary",
        "文件与隐私" => "Files & privacy",
        "快捷键" => "Keyboard shortcuts",
        "偏好设置" => "Preferences",
        "应用" => "Application",
        "清除阅读记录？" => "Clear reading history?",
        "清除最近文件、阅读位置和启动恢复记录。当前标签可继续阅读，重新打开文件后才会再次记录。" => {
            "Remove recent files, saved positions and the startup session. Open tabs stay available. Recording resumes when you reopen a file."
        }
        "清除" => "Clear",
        "没有找到匹配的设置" => "No matching settings",
        "界面语言" => "Interface language",
        "工作区配色" => "Workspace colors",
        "雾蓝" => "Mist Blue",
        "暖墨" => "Warm Ink",
        "跟随系统" => "System",
        "浅色" => "Light",
        "深色" => "Dark",
        "明暗模式" => "Color mode",
        "PDF 页面保留文档原色。" => "PDF pages keep their original colors.",
        "单页" => "Single page",
        "双页" => "Two pages",
        "双页含封面" => "Two pages with cover",
        "页面显示" => "Page display",
        "增强文字对比度" => "Enhance text contrast",
        "让深色小字的细笔画更容易辨认。" => {
            "Deepen fine strokes in dark text to make small type easier to read."
        }
        "默认页面布局" => "Default page layout",
        "未记录阅读位置的文档采用此布局。" => {
            "Used for documents without a saved reading position."
        }
        "默认缩放" => "Default zoom",
        "应用于没有已保存阅读位置的文档。" => {
            "Used when a document has no saved zoom level."
        }
        "继续阅读" => "Resume reading",
        "记住阅读位置" => "Remember reading position",
        "再次打开同一份 PDF 时，恢复页内位置和缩放。" => {
            "Restore the scroll position and zoom when you reopen a PDF."
        }
        "启动时恢复标签" => "Restore tabs on startup",
        "重新打开上次的文档，并选中离开时的标签。" => {
            "Reopen your documents and return to the last active tab."
        }
        "黄色" => "Yellow",
        "绿色" => "Green",
        "粉色" => "Pink",
        "标记工具" => "Markup tools",
        "默认高亮颜色" => "Default highlight color",
        "用于下一次添加的文字高亮。" => "The color for new text highlights.",
        "墨黑" => "Ink",
        "朱红" => "Vermilion",
        "靛蓝" => "Indigo",
        "松绿" => "Pine",
        "细线" => "Thin",
        "粗线" => "Thick",
        "签名一" => "Slot 1",
        "签名二" => "Slot 2",
        "签名三" => "Slot 3",
        "清空画板" => "Clear pad",
        "保存签名" => "Save signature",
        "载入签名" => "Load signature",
        "删除签名" => "Delete signature",
        "画笔颜色" => "Pen color",
        "用于笔迹、图形和文字标记线。" => "Used for ink, shapes and text markup.",
        "画笔线宽" => "Stroke width",
        "用于笔迹和图形边框。" => "Used for ink strokes and shape outlines.",
        "手写签名" => "Handwritten signatures",
        "签名位置" => "Signature slot",
        "选择一个签名位，在画板上书写并保存。" => {
            "Choose a slot, sign in the pad and save your signature."
        }
        "在本机保留最近打开的 20 份 PDF。" => {
            "Keep the 20 most recently opened PDFs on this device."
        }
        "清除阅读记录" => "Clear history",
        "阅读历史" => "Reading history",
        "本机存储与系统" => "Storage & system",
        "默认 PDF 应用" => "Default PDF app",
        "在 Windows 的默认应用设置中选择打开 PDF 的程序。" => {
            "Choose the app that opens PDFs in Windows Settings."
        }
        "设置默认应用" => "Set default app",
        "本机数据目录" => "App data folder",
        "打开目录" => "Open folder",
        "离线阅读" => "Offline reading",
        "文档渲染和英文查词在本机完成。" => {
            "PDF rendering and word lookup run on this device."
        }
        "Windows PDF 阅读器 · © 2026 willimt" => "PDF reader for Windows · © 2026 willimt",
        "项目信息" => "Project",
        "GitHub 仓库" => "GitHub repository",
        "打开仓库" => "Open repository",
        "界面字体" => "Interface font",
        "选择字体和字号" => "Choose font and size",
        "恢复本页默认设置" => "Reset this page to defaults",
        "无法获取 Windows 窗口句柄" => "Could not access the Windows window handle",
        "PaperSail 设置" => "PaperSail Settings",
        "搜索设置" => "Search settings",
        "HTTPS 更新清单地址" => "HTTPS update manifest URL",
        "正在检查版本…" => "Checking for updates…",
        "当前已是最新版本。" => "You’re up to date.",
        "请先检查新地址的版本。" => "Check the new update URL first.",
        "正在校验本机文件并下载差异分块…" => {
            "Verifying local files and downloading changed blocks…"
        }
        "无法定位程序目录" => "Could not find the application folder",
        "版本更新" => "Software updates",
        "自动检查更新" => "Check for updates automatically",
        "每 24 小时检查一次，有新版本时可在此下载安装。" => {
            "Check every 24 hours. Available updates can be installed here."
        }
        "每 24 小时检查一次。安装版和便携版支持应用内增量更新。" => {
            "Check every 24 hours. The installer and portable editions support in-app updates."
        }
        "下载官方发行版" => "Download official release",
        "直连重试" => "Retry directly",
        "更新清单地址" => "Update manifest URL",
        "检查更新" => "Check for updates",
        "安装增量更新" => "Install update",
        "立即重启" => "Restart now",
        "取消安装" => "Cancel install",
        "未找到已准备的新版本，请重新检查并安装更新。" => {
            "No prepared update was found. Check for and install the update again."
        }
        "仅官方更新源支持直连重试。" => {
            "Direct retry is only available for the official update feed."
        }
        "正在处理上一个更新源，完成后可检查新地址。" => {
            "Finishing the previous request. You can check the new URL when it completes."
        }
        "点击「检查更新」验证并保存此地址。" => {
            "Choose “Check for updates” to verify and save this URL."
        }
        "第三方许可" => "Third-party licenses",
        "PDFium、Rust 依赖与词典数据的来源和授权。" => {
            "Sources and licenses for PDFium, Rust dependencies and dictionary data."
        }
        "查看许可" => "View licenses",
        "离线批注草稿" => "Annotation drafts",
        "清理残留草稿" => "Clean unused drafts",
        "当前没有需要清理的残留批注草稿。" => {
            "No unused annotation drafts to remove."
        }
        "正在读取本地词库…" => "Reading the local dictionary…",
        "内置词库尚未就绪，可在「词典与查词」设置中重试。" => {
            "The dictionary is not ready. Open Dictionary in Settings to retry."
        }
        "本地词典暂无释义" => "No definition in the local dictionary",
        "导入词典目录" => "Import dictionary folder",
        "正在加载本地词库…" => "Loading the local dictionary…",
        "内置文字词典" => "Built-in text dictionaries",
        "重试" => "Retry",
        "划词与词条" => "Word lookup",
        "双击英文单词查词" => "Look up words on double-click",
        "也可选中单词或短语，右键查词或按 Ctrl+Shift+D。" => {
            "You can also select a word or phrase and right-click to look it up, or press Ctrl+Shift+D."
        }
        "匹配单词原形" => "Match base forms",
        "例如将 sediments 还原为 sediment。" => {
            "For example, look up “sediments” as “sediment”."
        }
        "显示音标" => "Show phonetic symbols",
        "在含有发音信息的词条旁显示音标。" => {
            "Show phonetic symbols for entries with pronunciation data."
        }
        "正在读取自定义词表…" => "Loading the custom word list…",
        "正在导入自定义词表…" => "Importing the custom word list…",
        "自定义词表" => "Custom word list",
        "导入词表" => "Import word list",
        "移除自定义词表" => "Remove word list",
        "本地词库" => "Local dictionaries",
        _ => return None,
    })
}
