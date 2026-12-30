pub(super) fn english(source: &str) -> Option<&'static str> {
    Some(match source {
        "从 Markdown 生成 PDF" => "Markdown to PDF",
        "从 Markdown 生成 PDF…" => "Markdown to PDF…",
        "也可以将 PDF 或 Markdown 文件拖到窗口中。" => {
            "You can also drop PDF or Markdown files into this window."
        }
        "Typst 排版转换" => "Markdown → Typst / PDF",
        "Markdown 转 Typst / PDF" => "Markdown → Typst / PDF",
        "文件队列" => "Queue",
        "当前文件" => "Current file",
        "排版" => "Layout",
        "模板" => "Templates",
        "日志" => "Logs",
        "当前文件诊断" => "Diagnostics for the current file",
        "当前文件暂无转换结果。" => "No output for this file yet.",
        "本次转换日志" => "Latest conversion log",
        "复制日志" => "Copy log",
        "转换日志已复制。" => "Conversion log copied.",
        "从队列中移除" => "Remove from queue",
        "已取消转换" => "Conversion cancelled",
        "转换意外中断" => "Conversion interrupted",
        "有警告" => "Warnings",
        "输出文件" => "Output file",
        "若文件已存在，转换成功后将替换该 PDF。" => {
            "If this PDF already exists, a successful conversion will replace it."
        }
        "请选择 .md 或 .markdown 文件。" => "Select .md or .markdown files.",
        "添加…" => "Add…",
        "添加 Markdown 文件" => "Add Markdown files",
        "也可拖入 .md 文件" => "Or drop .md files here",
        "更换模板" => "Change template",
        "收起模板" => "Hide templates",
        "等待转换" => "Queued",
        "转换中" => "Running",
        "已完成" => "Done",
        "失败" => "Failed",
        "排版与元数据" => "Layout & Metadata",
        "模板管理" => "Templates",
        "日志与诊断" => "Logs & Diagnostics",
        "排版模板" => "Template",
        "排版模板（整个队列）" => "Template for all files",
        "排版与元数据（当前文件）" => "Layout & metadata for this file",
        "导入模板…" => "Import…",
        "文档标题" => "Title",
        "输入文档标题" => "Enter document title",
        "副标题" => "Subtitle",
        "可选副标题" => "Optional subtitle",
        "作者" => "Author",
        "可选作者" => "Optional author",
        "日期" => "Date",
        "例如 2026 年 12 月 3 日" => "e.g. 2026-12-03",
        "显示封面" => "Show cover page",
        "生成目录" => "Include table of contents",
        "标题自动上提一级" => "Shift headings up (H1 as cover)",
        "目录深度" => "TOC depth",
        "写回 Frontmatter" => "Save to Frontmatter",
        "正在写回…" => "Saving…",
        "写回期间源文件已被替换，已停止写入。" => {
            "The source file was replaced during save. No changes were written."
        }
        "文件的元数据已更改，请重新添加文件后再写回。" => {
            "The metadata has changed on disk. Re-add the file before saving."
        }
        "已写回 Markdown Frontmatter。" => "Saved metadata to Markdown frontmatter.",
        "可选单位或团队" => "Optional org or team",
        "例如 v1.0" => "e.g. v1.0",
        "例如 评审稿" => "e.g. Draft",
        "例如 DOC-001" => "e.g. DOC-001",
        "留空沿用模板，如 2cm 2.4cm" => "Template default, e.g. 2cm 2.4cm",
        "排版密度" => "Density",
        "紧凑" => "Compact",
        "标准" => "Standard",
        "宽松" => "Spacious",
        "色彩模式" => "Color mode",
        "屏幕彩色" => "Screen color",
        "彩色打印" => "Color print",
        "黑白灰度" => "Grayscale",
        "纸张规格" => "Paper size",
        "自动" => "Auto",
        "展开更多排版与文档项 ▸" => "More layout & document options ▸",
        "收起更多排版与文档项 ▾" => "Hide extra layout & document options ▾",
        "单位 / 组织" => "Organization",
        "版本" => "Version",
        "状态" => "Status",
        "文档编号" => "Document ID",
        "页边距" => "Margins",
        "页边距有误" => "Check margins",
        "请输入 1 至 4 个带单位的长度，如 2cm 24mm。留空沿用模板。" => {
            "Enter 1 to 4 lengths with units, e.g. 2cm 24mm. Leave blank for template defaults."
        }
        "章节分页" => "Chapters",
        "每章换页" => "New page",
        "连续排版" => "Continuous",
        "页眉内容" => "Header",
        "标题" => "Title",
        "章节" => "Chapter",
        "关闭" => "Off",
        "开启" => "On",
        "图表编号" => "Numbering",
        "双面装订留白" => "Duplex gutter",
        "代码自动折行" => "Wrap code",
        "代码显示行号" => "Line numbers",
        "代码显示语言" => "Code language",
        "输出设置" => "Output",
        "输出位置" => "Output folder",
        "与源文件同目录" => "Same folder as source",
        "自定义目录" => "Custom folder",
        "未选择" => "Not selected",
        "选择文件夹…" => "Browse…",
        "选择输出文件夹" => "Choose output folder",
        "保留 .typ 与资源目录" => "Keep .typ and asset folder",
        "完成后在 PaperSail 打开" => "Open PDF in PaperSail when done",
        "Mermaid 清晰度" => "Mermaid scale",
        "Typst 引擎" => "Typst Engine",
        "正在检测 Typst…" => "Checking Typst…",
        "正在读取 Markdown 文件…" => "Inspecting Markdown files…",
        "未检测到 typst.exe" => "typst.exe not found",
        "未检测到 typst" => "typst not found",
        "未找到 Typst（typst.exe），请先点击「自动下载 Typst」或手动指定路径。" => {
            "typst.exe not found. Click Download Typst or Browse to select it first."
        }
        "未找到 Typst（typst），请先点击「自动下载 Typst」或手动指定路径。" => {
            "typst not found. Click Download Typst or Browse to select it first."
        }
        "自动下载 Typst" => "Download Typst",
        "手动指定…" => "Browse…",
        "选择 typst.exe" => "Select typst.exe",
        "选择 typst" => "Select typst",
        "正在下载 Typst…" => "Downloading Typst…",
        "Typst 下载并校验完成。" => "Typst downloaded and verified.",
        "导入 .typ…" => "Import .typ…",
        "导入 .zip…" => "Import .zip…",
        "打开模板目录" => "Open folder",
        "选择 .typ 模板文件" => "Select .typ template file",
        "选择 .zip 模板包" => "Select .zip template bundle",
        "导出模板包" => "Export template bundle",
        "内置" => "Built-in",
        "自定义" => "Custom",
        "占位符模板" => "Placeholder template",
        "兼容模式" => "Compat mode",
        "选用" => "Use",
        "已选用" => "Active",
        "复制" => "Duplicate",
        "导出 .zip" => "Export .zip",
        "打开 .typ" => "Edit .typ",
        "正在转换，日志将在这里显示。" => {
            "Conversion in progress. The log will appear here."
        }
        "添加 Markdown 文件并转换后，可在这里查看日志。" => {
            "Add a Markdown file and convert it to see the log here."
        }
        "点击下方「转换当前」后，可在这里查看日志。" => {
            "Click Convert Current to see the log here."
        }
        "暂无日志。点击下方「转换当前」或「全部转换」开始生成。" => {
            "No logs yet. Click Convert Current or Convert All to start."
        }
        "暂无诊断告警。" => "No diagnostics.",
        "在 PaperSail 打开 PDF" => "Open PDF in PaperSail",
        "打开输出目录" => "Open output folder",
        "正在取消…" => "Cancelling…",
        "转换当前" => "Convert Current",
        "全部转换" => "Convert All",
        "请先添加至少一个 Markdown 文件。" => "Add at least one Markdown file first.",
        "已将模板导出为压缩包。" => "Template exported to zip bundle.",
        "已导入自定义模板。" => "Custom template imported.",
        "已复制为自定义模板。" => "Duplicated as a custom template.",
        "已删除自定义模板。" => "Custom template deleted.",
        "同时删除模板目录中的所有文件，此操作无法撤销。" => {
            "This will permanently delete every file in the template folder."
        }
        "目标 PDF 已在 PaperSail 中打开且包含未保存的批注修改，磁盘文件已更新，请先保存或放弃修改后再重新打开。" => {
            "The PDF was updated on disk, but this tab has unsaved edits. Save or discard your edits before reopening."
        }
        _ => return None,
    })
}
