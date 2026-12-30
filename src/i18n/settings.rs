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
        "LCD 次像素文字渲染" => "LCD subpixel text rendering",
        "启用 ClearType 风格次像素抗锯齿，提升低分屏下小字清晰度（开启时替代灰度文字增强）。" => {
            "Enable ClearType-style subpixel antialiasing for sharper small text on standard-DPI displays (replaces grayscale text enhancement when enabled)."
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
        "从最近打开中移除" => "Remove from recent documents",
        "从最近打开中移除？" => "Remove from recent documents?",
        "移除" => "Remove",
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
        "AI 与翻译" => "AI & Translation",
        "自动互译" => "Auto-detect",
        "简体中文" => "Simplified Chinese",
        "Ollama (本地)" => "Ollama (Local)",
        "输入 API Key（本地 Ollama 可留空）" => {
            "Enter API key (optional for local Ollama)"
        }
        "留空则使用内置学术与技术文档翻译提示词…" => {
            "Leave empty to use the built-in academic and technical translation prompt…"
        }
        "AI 配置已保存。" => "AI settings saved.",
        "已清除本机保存的 API 密钥。" => "Saved API key cleared.",
        "已取消测试。" => "Connection test cancelled.",
        "连接测试线程意外中止。" => "Connection test thread terminated unexpectedly.",
        "常用服务预设：" => "Quick presets:",
        "保存配置" => "Save",
        "取消测试" => "Cancel test",
        "测试连接" => "Test connection",
        "正在测试连接…" => "Testing connection…",
        "接口配置（OpenAI 兼容）" => "Endpoint (OpenAI-compatible)",
        "接口 Base URL" => "Base URL",
        "API 密钥" => "API Key",
        "隐藏" => "Hide",
        "显示" => "Show",
        "清除密钥" => "Clear key",
        "密钥使用 Windows DPAPI 加密保存在本机，不会明文写入配置文件；本地 Ollama 等无需密钥的服务可留空。" => {
            "Keys are encrypted locally with Windows DPAPI and never stored in plaintext config; leave empty for local Ollama."
        }
        "密钥使用 macOS 钥匙串派生的本机加密密钥加密保存，不会明文写入配置文件；本地 Ollama 等无需密钥的服务可留空。" => {
            "Keys are encrypted locally using a key derived from macOS Keychain and never stored in plaintext config; leave empty for local Ollama."
        }
        "密钥使用本机安全密钥（Secret Service / 0600 密钥文件）加密保存，不会明文写入配置文件；本地 Ollama 等无需密钥的服务可留空。" => {
            "Keys are encrypted locally using a machine secret (Secret Service / 0600 keyfile) and never stored in plaintext config; leave empty for local Ollama."
        }
        "模型名称" => "Model",
        "翻译偏好" => "Translation preferences",
        "默认目标语言" => "Default target language",
        "「自动互译」会在检测到中文段落时译为英文，其余段落译为简体中文。" => {
            "Auto-detect translates Chinese paragraphs into English and other text into Simplified Chinese."
        }
        "划词后自动弹出快捷工具条" => "Show floating toolbar on selection",
        "拖选文本后在选区附近显示快捷按钮，可直接触发 AI 翻译、复制或高亮。" => {
            "Show quick actions near selected text to translate with AI, copy, or highlight."
        }
        "自定义系统提示词（可选）" => "Custom system prompt (optional)",
        "恢复默认提示词" => "Reset default prompt",
        "Windows 本地 OCR" => "Windows Local OCR",
        "Apple Vision 本地 OCR" => "Apple Vision Local OCR",
        "Tesseract 本地 OCR" => "Tesseract Local OCR",
        "选择颜色" => "Choose color",
        "确定" => "OK",
        "AI 视觉模型" => "AI Vision",
        "留空则复用上方模型（如 gpt-4o-mini / qwen2.5vl）" => {
            "Leave empty to reuse the model above (e.g. gpt-4o-mini / qwen2.5vl)"
        }
        "截图识别（OCR）" => "Screenshot OCR",
        "OCR 引擎" => "OCR engine",
        "「Windows 本地 OCR」纯离线识字；「AI 视觉模型」适合公式、表格与图表，需支持 image_url 的多模态模型。" => {
            "Windows Local OCR runs offline; AI Vision excels at formulas, tables, and figures using a multimodal model supporting image_url."
        }
        "「Apple Vision 本地 OCR」纯离线识字；「AI 视觉模型」适合公式、表格与图表，需支持 image_url 的多模态模型。" => {
            "Apple Vision Local OCR runs offline; AI Vision excels at formulas, tables, and figures using a multimodal model supporting image_url."
        }
        "「Tesseract 本地 OCR」纯离线识字（需安装 tesseract）；「AI 视觉模型」适合公式、表格与图表，需支持 image_url 的多模态模型。" => {
            "Tesseract Local OCR runs offline (requires tesseract); AI Vision excels at formulas, tables, and figures using a multimodal model supporting image_url."
        }
        "自动（系统语言）" => "Auto (System)",
        "正在检测系统 OCR 语言包…" => "Detecting Windows OCR language packs…",
        "翻译结果默认在右侧边栏打开" => {
            "Open translations in right sidebar by default"
        }
        "开启后，划词翻译与截图识别/翻译会直接停靠在右侧边栏，方便对照原文阅读。" => {
            "Dock selection translations and screenshot OCR/translations in the right sidebar for side-by-side reading."
        }
        "有未保存的文本修改（关闭窗口也会自动保存）" => {
            "Unsaved text changes (also saved automatically on close)"
        }
        "本地 OCR 语言" => "Local OCR language",
        "当前系统未检测到 Windows OCR 语言包，请在系统「设置 → 时间和语言」安装语言包，或切换为「AI 视觉模型」。" => {
            "No Windows OCR language packs found. Install one in Windows Settings → Time & Language, or switch to AI Vision."
        }
        "未能读取系统 Apple Vision OCR 语言列表，请检查系统语言设置，或切换为「AI 视觉模型」。" => {
            "Could not read Apple Vision OCR languages. Check macOS language settings, or switch to AI Vision."
        }
        "未检测到 Tesseract OCR（或缺少语言包），请安装 tesseract-ocr 与 tesseract-ocr-chi-sim / tesseract-ocr-eng，或切换为「AI 视觉模型」。" => {
            "Tesseract OCR (or language data) was not found. Install tesseract-ocr with tesseract-ocr-chi-sim / tesseract-ocr-eng, or switch to AI Vision."
        }
        "视觉模型名称（可选）" => "Vision model name (optional)",
        "留空则复用上方的默认模型名称；若默认模型不支持识图，可在此单独指定多模态模型。" => {
            "Leave empty to reuse the default model above, or specify a multimodal model for screenshots."
        }
        "也可选中单词或短语，右键查词。" => {
            "You can also select a word or phrase and right-click to look it up."
        }
        "全部恢复默认" => "Reset all to defaults",
        "按下快捷键…" => "Press shortcut…",
        "未设置" => "Unassigned",
        "替换" => "Replace",
        "恢复默认" => "Reset to default",
        "清除快捷键" => "Clear shortcut",
        "点击快捷键可重新录制，按 Esc 取消。部分系统及导航按键不可修改。" => {
            "Click a shortcut to record a new key combination, or press Esc to cancel. Some system and navigation keys cannot be changed."
        }
        "不支持 Win 键组合，请按其他快捷键" => {
            "Windows key combinations are not supported. Press another shortcut."
        }
        "Tab / Shift+Tab 保留用于界面焦点切换，请按其他快捷键" => {
            "Tab / Shift+Tab is reserved for focus navigation. Press another shortcut."
        }
        "Esc 组合键保留用于系统或取消操作，请按其他快捷键" => {
            "Escape combinations are reserved for system or cancel actions. Press another shortcut."
        }
        "不支持此按键，请按其他快捷键" => {
            "This key is not supported. Press another shortcut."
        }
        "隐私说明：PaperSail 不会主动上传文档内容；仅在你主动点击「AI 翻译」「截图识别/翻译」（使用 AI 视觉模型时）或「测试连接」时，才会将所选文本或截图发往上方配置的接口地址。" => {
            "Privacy: PaperSail never uploads documents automatically. Text or screenshots are sent to your configured endpoint only when you trigger AI Translate, Screenshot OCR/Translate (with AI Vision), or Test connection."
        }
        "正在统计离线批注草稿…" => "Checking offline annotation drafts…",
        "更新资源地址超出允许的源范围。" => {
            "Update resource URL is outside the allowed origin."
        }
        "当前平台暂未提供应用内增量更新源，请点击「下载官方发行版」前往 GitHub Releases 获取最新版本。" => {
            "In-app incremental updates are not yet published for this platform. Click Download official release to get the latest build from GitHub Releases."
        }
        "当前平台暂不支持官方应用内增量更新，可前往 GitHub Releases 下载新版，或配置自定义更新源。" => {
            "Official in-app incremental updates are not yet available on this platform. Download updates from GitHub Releases or configure a custom feed."
        }
        "每 24 小时检查一次，发现新版本时显示更新说明与下载链接。" => {
            "Check every 24 hours. Shows release notes and download links when a new version is found."
        }
        "跳过此版本" => "Skip this version",
        "取消跳过" => "Unskip",
        "下载新版本" => "Download update",
        "打开发布页" => "Open release page",
        "查看发布页" => "Release notes page",
        "该版本未附带更新说明，可前往发布页查看详情。" => {
            "No release notes were included for this version. Open the release page for details."
        }
        "更新就绪" => "Update ready",
        _ => return None,
    })
}
