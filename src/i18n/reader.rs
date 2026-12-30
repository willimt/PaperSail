pub(super) fn english(source: &str) -> Option<&'static str> {
    Some(match source {
        "批注索引无效" => "Invalid annotation index",
        "-整理.pdf" => "-arranged.pdf",
        "PAPERSAIL_DATA_DIR 必须为绝对路径。" => {
            "PAPERSAIL_DATA_DIR must be an absolute path."
        }
        "PAPERSAIL_PDFIUM_DLL 必须是 DLL 的绝对路径" => {
            "PAPERSAIL_PDFIUM_DLL must be an absolute DLL path"
        }
        "PDF 中没有可读取的页面" => "The PDF has no readable pages",
        "PDF 引擎已被另一个工作线程占用" => "Another worker is using the PDF engine",
        "PDF 引擎未能保存批注" => "The PDF engine could not save the annotation",
        "PDF 引擎未能创建批注" => "The PDF engine could not create the annotation",
        "PDF 文件为空" => "The PDF file is empty",
        "PDF 文档" => "PDF document",
        "PDF 返回了无效的文字范围" => "The PDF returned an invalid text range",
        "PDF 页面尺寸无效" => "Invalid PDF page dimensions",
        "PDFium 无法创建页面位图" => "PDFium could not create the page bitmap",
        "PDFium 无法载入当前页" => "PDFium could not load this page",
        "PaperSail PDF 阅读器" => "PaperSail PDF reader",
        "□   打印批注" => "□   Print annotations",
        "✓   打印批注" => "✓   Print annotations",
        "一次打开的文件路径过多" => "Too many file paths were opened at once",
        "一次最多选择 50 万个字符，请缩小选区后复制" => {
            "Select up to 500,000 characters at a time to copy text"
        }
        "上一组" => "Previous group",
        "下一组" => "Next group",
        "下划线" => "Underline",
        "下载超过声明的大小" => "The download exceeds its declared size",
        "不支持的加密方式" => "Unsupported encryption",
        "仓库尚未提供请求的文件（HTTP 404）" => {
            "The requested file is not available in the repository (HTTP 404)"
        }
        "使用常用" => "Load preset",
        "例如 3,1-2,6-4" => "e.g. 3,1-2,6-4",
        "便签" => "Note",
        "便签 · 只读" => "Note · Read-only",
        "便签包含无效字符或超过长度上限，请缩短内容。" => {
            "The note contains invalid characters or is too long. Shorten the text."
        }
        "便签坐标无效" => "Invalid note coordinates",
        "便签正文不能为空或包含空字符" => {
            "Note text must not be empty or contain null characters"
        }
        "便签正文过长" => "The note is too long",
        "便签索引无效" => "Invalid note index",
        "保存到原文件？" => "Save to the original file?",
        "保存对话框已断开" => "The save dialog disconnected",
        "保存带批注的 PDF 副本（Ctrl+S）" => "Save an annotated PDF copy (Ctrl+S)",
        "保存整理副本…" => "Save arranged copy…",
        "保存期间原文件已被其他程序替换。" => {
            "Another application replaced the original file while saving."
        }
        "保存期间目标文件发生变化。" => "The destination file changed while saving.",
        "保存期间目标文件已变化，请重新选择文件名" => {
            "The destination changed while saving. Choose the file name again."
        }
        "全部" => "All",
        "关闭批注工具（Esc）" => "Close annotation tools (Esc)",
        "内存不足，无法载入页面尺寸" => {
            "There is not enough memory to load page dimensions"
        }
        "删除" => "Delete",
        "删除线" => "Strikethrough",
        "标记颜色" => "Mark color",
        "蓝色" => "Blue",
        "紫色" => "Purple",
        "红色" => "Red",
        "深灰色" => "Dark gray",
        "新建书签" => "Add bookmark",
        "移除书签" => "Remove bookmark",
        "书签名称" => "Bookmark name",
        "请输入书签名称" => "Enter a bookmark name",
        "编辑" => "Edit",
        "保存" => "Save",
        "已移除书签" => "Bookmark removed",
        "已更新书签名称" => "Bookmark renamed",
        "书签已更改或移除，请在列表中重新选择。" => {
            "The bookmark was changed or removed. Select it again in the list."
        }
        "移除标记" => "Remove mark",
        "剩余内存不足，无法渲染页面" => {
            "There is not enough memory to render this page"
        }
        "副本" => "Copy",
        "单击放置，或拖动调整大小 · Esc 取消" => {
            "Click to place or drag to resize · Esc to cancel"
        }
        "原便签已不存在" => "The original note no longer exists",
        "原始尺寸" => "Actual size",
        "原文件为只读，请另存副本。" => {
            "The original file is read-only. Save a copy instead."
        }
        "原文件也在其他标签中打开，请关闭重复标签或另存副本。" => {
            "The original file is open in another tab. Close the duplicate tab or save a copy."
        }
        "原文件已被其他程序替换，请将修改另存为副本。" => {
            "Another application replaced the original file. Save your changes as a copy."
        }
        "原文件路径无效" => "Invalid original file path",
        "原方向" => "Original orientation",
        "发布文件过大" => "The release files are too large",
        "取消操作" => "Cancel operation",
        "另一个窗口正在准备更新" => "Another window is preparing an update",
        "图文" => "Graphics",
        "手写签名板" => "Draw signature",
        "图片签名" => "Image signature",
        "图章" => "Stamp",
        "在页面上添加便签" => "Add a note to the page",
        "在侧边栏打开批注列表" => "Open annotations in the sidebar",
        "复制选区" => "Copy selection",
        "智能复制" => "Smart copy",
        "右键可在参考页打开" => "Right-click to open in the reference pane",
        "PDF 页码" => "PDF page",
        "印刷页码" => "Printed page",
        "校准页码" => "Calibrate",
        "校准" => "Apply",
        "重置" => "Reset",
        "跳转" => "Go",
        "已重置印刷页码。" => "Printed page numbering reset.",
        "重置后将使用 PDF 自带的页码标签。" => {
            "Reset to the page labels embedded in the PDF."
        }
        "页码无效或超出范围。" => "Invalid page number or page out of range.",
        "未找到页码标签。可在对应页校准印刷页码。" => {
            "Page label not found. Calibrate the printed number on the matching page."
        }
        "正在查找页码标签…" => "Finding page label…",
        "输入文档中的页码标签。如无标签，请先校准。" => {
            "Enter a page label. If the PDF has no labels, calibrate first."
        }
        "复制选区（Ctrl+C）" => "Copy selection (Ctrl+C)",
        "多边形" => "Polygon",
        "字段值无效或过长" => "The field value is invalid or too long",
        "存为常用" => "Save preset",
        "完成" => "Done",
        "密码含有无效字符" => "The password contains an invalid character",
        "导入 PNG 或 JPEG 签名" => "Import a PNG or JPEG signature",
        "导出当前列表为文本" => "Export the current list as text",
        "导出摘要" => "Export summary",
        "尚未保存常用签名。" => "No saved signature yet.",
        "工作副本校验失败，原文件保留。" => {
            "The working copy failed verification. The original file was preserved."
        }
        "已保存到原文件。" => "Saved to the original file.",
        "已取消" => "Canceled",
        "已取消打印" => "Printing canceled",
        "已取消打印任务" => "Print job canceled",
        "已取消拆分" => "Split canceled",
        "已取消操作" => "Operation canceled",
        "已取消文字选择" => "Text selection canceled",
        "已恢复上次未保存的修改。" => "Your unsaved changes were restored.",
        "已移除常用签名。" => "Saved signature removed.",
        "常用签名已保存到本机。" => "Signature saved to this device.",
        "应用便签" => "Apply",
        "输入文本…" => "Enter text…",
        "应用便签（Ctrl+Enter）" => "Apply note (Ctrl+Enter)",
        "当前缩放的页面过大，请降低缩放比例" => {
            "The page is too large at this zoom. Reduce the zoom level."
        }
        "所选文字" => "Selected text",
        "打印任务提交失败" => "Could not submit the print job",
        "打印机无法开始新页面" => "The printer could not start a new page",
        "打印页码范围无效" => "Invalid print page range",
        "批注列表" => "Annotations",
        "批注坐标超出页面" => "Annotation coordinates are outside the page",
        "批注工具" => "Markup",
        "批注摘要已保存。" => "Annotation summary saved.",
        "批注笔迹为空" => "The annotation stroke is empty",
        "批注草稿过大" => "The annotation draft is too large",
        "批注草稿过大，请保存 PDF 副本" => {
            "The annotation draft is too large. Save a PDF copy."
        }
        "批注读取线程已停止。" => "The annotation reader has stopped.",
        "批注页码超出范围" => "The annotation page is out of range",
        "找不到 PDF 引擎，请将 x64 pdfium.dll 放在 PaperSail.exe 旁边。" => {
            "PDF engine not found. Place the x64 pdfium.dll next to PaperSail.exe."
        }
        "找不到内置词典文件，请确认 dictionaries/sumatra-text-v1.pack.gz 位于程序目录中。" => {
            "Built-in dictionary not found. Place dictionaries/sumatra-text-v1.pack.gz in the application folder."
        }
        "PAPERSAIL_DICTIONARY_PACK 必须是词典文件的绝对路径" => {
            "PAPERSAIL_DICTIONARY_PACK must be an absolute path to the dictionary file"
        }
        "找不到当前用户的应用数据目录。" => {
            "Could not locate the current user's application data folder."
        }
        "折线" => "Polyline",
        "拆分页码无效" => "Invalid page number for split",
        "拖动绘制图形 · Esc 结束" => "Drag to draw a shape · Esc to finish",
        "插入" => "Insert",
        "撤销" => "Undo",
        "撤销批注（Ctrl+Z）" => "Undo annotation (Ctrl+Z)",
        "操作已取消" => "Operation canceled",
        "放置签名" => "Place signature",
        "数据迁移尚未完成，源目录暂时不可用。" => {
            "Data migration is incomplete and the source folder is temporarily unavailable."
        }
        "整理结果另存为 PDF 副本。" => "Save the arranged pages as a PDF copy.",
        "整理页面" => "Organize pages",
        "文件超出进程地址空间" => "The file exceeds the process address space",
        "文字选区工作线程已停止。" => "The text selection worker has stopped.",
        "字体和字号" => "Font and size",
        "预览" => "Preview",
        "字号" => "Size",
        "搜索字体…" => "Search fonts…",
        "没有匹配的字体" => "No matching fonts",
        "应用字体" => "Apply font",
        "文本框" => "Text box",
        "插入文本框" => "Insert text box",
        "单击页面输入文字 · Esc 取消" => "Click the page to type · Esc to cancel",
        "拖动移动文本框" => "Drag to move the text box",
        "拖动调整宽度" => "Drag to resize width",
        "文字超出页面，请移动文本框或缩短内容。" => {
            "The text extends beyond the page. Move the box or shorten the text."
        }
        "自定义颜色" => "Custom color",
        "保存文本框（Ctrl+Enter）" => "Apply text box (Ctrl+Enter)",
        "文本框请输入 1 到 256 个字符。" => "Enter between 1 and 256 characters.",
        "文档工具已停止" => "Document tools have stopped",
        "文档已关闭" => "Document closed",
        "文档已切换" => "The active document changed",
        "文档权限不允许填写表单" => "This document does not permit filling forms",
        "文档权限不允许打印" => "This document does not permit printing",
        "文档权限不允许整理页面" => "This document does not permit rearranging pages",
        "文档权限禁止拆分页面" => "This document does not permit splitting pages",
        "文档没有页面" => "The document has no pages",
        "无效的更新端口" => "Invalid update port",
        "无效的更新记录" => "Invalid update record",
        "无标题" => "Untitled",
        "无法保存便签正文" => "Could not save the note text",
        "无法保存笔迹坐标" => "Could not save stroke coordinates",
        "无法保存高亮四边形" => "Could not save highlight quadrilaterals",
        "无法写入 PDF 副本" => "Could not write the PDF copy",
        "无法写入便签批注外观" => "Could not write the note appearance",
        "无法写入批注外观" => "Could not write the annotation appearance",
        "无法写入批注说明" => "Could not write the annotation description",
        "无法写入高亮批注外观" => "Could not write the highlight appearance",
        "无法创建便签批注" => "Could not create the note",
        "无法创建拆分副本" => "Could not create a split copy",
        "无法创建用于另存的 PDF 副本" => "Could not create a PDF copy for Save As",
        "无法创建目标文档" => "Could not create the output document",
        "无法创建签名位图" => "Could not create the signature bitmap",
        "无法创建签名图像" => "Could not create the signature image",
        "无法创建高亮批注" => "Could not create the highlight",
        "无法启动打印任务，或已取消输出。" => {
            "The print job could not start, or output was canceled."
        }
        "无法定位 PDF 查找结果" => "Could not locate the search result",
        "无法定位选中文字" => "Could not locate the selected text",
        "无法导入 PDF 页面" => "Could not import PDF pages",
        "无法嵌入签名图像" => "Could not embed the signature image",
        "无法开始 PDF 文字查找" => "Could not start the PDF text search",
        "无法打开保存对话框" => "Could not open the save dialog",
        "无法打开拆分目录选择对话框" => "Could not open the output folder picker",
        "无法打开追加文件对话框" => "Could not open the file picker for appending PDFs",
        "无法换算文字区域的页面坐标" => {
            "Could not transform the text region into page coordinates"
        }
        "无法换算页面坐标" => "Could not transform page coordinates",
        "无法提取页面" => "Could not extract the page",
        "无法旋转页面" => "Could not rotate the page",
        "无法设置批注属性" => "Could not set annotation properties",
        "无法设置表单选项" => "Could not set the form option",
        "无法设置选项" => "Could not set the option",
        "无法读取 PDF 文字层" => "Could not read the PDF text layer",
        "无法读取文件" => "Could not read the file",
        "无法读取文字区域的位置" => "Could not locate the text region",
        "无法读取更新后的字段" => "Could not read the updated field",
        "无法读取页面文字或裁剪范围" => "Could not read the page text or crop bounds",
        "无法读取页面裁剪范围" => "Could not read the page crop bounds",
        "更新分块校验失败，请稍后重试。" => {
            "Update block verification failed. Try again later."
        }
        "更新分块下载失败，请检查网络后重试。" => {
            "Could not download an update block. Check your network and try again."
        }
        "已取消安装增量更新" => "Update installation canceled.",
        "更新签名格式无效" => "Invalid update signature format",
        "更新签名公钥无效" => "Invalid update signing public key",
        "更新签名校验失败" => "Update signature verification failed",
        "无法初始化更新签名校验" => "Could not initialize update signature verification",
        "更新清单签名校验失败，已拒绝安装。" => {
            "The update manifest signature failed verification and was rejected."
        }
        "更新文件路径、大小或校验信息无效" => {
            "Invalid update file path, size, or checksum"
        }
        "更新清单与此版本不兼容" => {
            "This update manifest is incompatible with this version"
        }
        "发布版本尚未公开" => "Release is still a draft",
        "跳过预发布版本" => "Skipping prerelease version",
        "无法解析发布标签" => "Could not parse the release tag",
        "无法解析发布重定向地址" => "Could not parse the release redirect URL",
        "更新源缺少主机名" => "The update source is missing its host name",
        "更新源须使用 HTTPS，本机回环地址也可使用 HTTP。" => {
            "Use HTTPS for the update source. HTTP is also supported for loopback addresses."
        }
        "更新缺少必需文件" => "The update is missing required files",
        "未知的批注草稿版本" => "Unsupported annotation draft version",
        "本地更新清单校验失败" => "Local update manifest verification failed",
        "标记" => "Markup",
        "查找中…" => "Searching…",
        "查找失败" => "Find failed",
        "格式无效或文件损坏" => "Invalid format or damaged file",
        "椭圆" => "Ellipse",
        "正在保存 PDF，请稍候再应用便签。" => {
            "Wait for the PDF to finish saving before applying the note."
        }
        "正在保存批注，请稍候。" => "Saving annotations. Please wait.",
        "正在保存文档，请稍后再试。" => "Saving the document. Try again shortly.",
        "正在处理…" => "Working…",
        "正在读取…" => "Loading…",
        "此 PDF 的权限禁止添加批注" => "This PDF does not permit annotations",
        "此 PDF 的权限限制了文字复制。" => "This PDF does not permit copying text.",
        "此 PDF 的权限限制了添加便签。" => "This PDF does not permit adding notes.",
        "此 PDF 的权限限制了添加批注。" => {
            "This PDF does not permit adding annotations."
        }
        "此便签为只读" => "This note is read-only",
        "此便签正文过长或无法读取。" => "The note is too long or could not be read.",
        "此操作将重建文档，不能保留源文件的加密设置。" => {
            "Rebuilding this document would discard its encryption settings."
        }
        "此文档包含加密或交互表单，逐页拆分会破坏相关数据。" => {
            "Splitting this document would break its encryption or interactive forms."
        }
        "此文档带交互表单，页面重排或合并可能破坏字段关系。" => {
            "Reordering or merging pages could break relationships between interactive form fields."
        }
        "此文档的权限仅允许查看批注。" => {
            "This document only permits viewing annotations."
        }
        "没有匹配的批注" => "No matching annotations",
        "没有可写入的批注" => "No annotations to write",
        "没有可显示的文字。" => "There is no visible text.",
        "波浪线" => "Squiggly underline",
        "添加高亮（Ctrl+Shift+H）" => "Highlight selection (Ctrl+Shift+H)",
        "清空" => "Clear",
        "清空追加列表" => "Clear appended files",
        "源文件权限禁止整理页面" => {
            "The source document does not permit rearranging pages"
        }
        "版本号无效" => "Invalid version number",
        "用逗号分隔页码或范围，如 3,1-2,6-4。省略的页将从副本中移除。" => {
            "Separate pages or ranges with commas, e.g. 3,1-2,6-4. Omitted pages are excluded from the copy."
        }
        "画笔" => "Pen",
        "画笔 · 按住拖动，Esc 结束" => "Pen · Drag to draw. Esc to finish",
        "目录条目指向了不同的页面" => "The outline entry points to a different page",
        "目标与已打开的 PDF 指向同一文件，请选择其他文件名" => {
            "The destination refers to the open PDF. Choose a different name."
        }
        "目标文件路径无效" => "Invalid destination path",
        "目标页码超出范围" => "The target page is out of range",
        "直线" => "Line",
        "矩形" => "Rectangle",
        "笔触" => "Stroke",
        "笔迹" => "Ink",
        "签名" => "Signature",
        "签名图像不能超过 24 MiB。" => "The signature image must be 24 MiB or smaller.",
        "签名图像无效" => "Invalid signature image",
        "签名数据损坏。" => "The signature data is damaged.",
        "箭头" => "Arrow",
        "粗线 · 2.8 pt" => "Bold · 2.8 pt",
        "系统打印对话框最多处理 65535 页，请先提取需要的页面。" => {
            "The system print dialog supports up to 65,535 pages. Extract the required pages first."
        }
        "细线 · 1.4 pt" => "Fine · 1.4 pt",
        "结束绘制（Esc）" => "Finish drawing (Esc)",
        "绘图" => "Draw",
        "缺少独立工作副本" => "A separate working copy is required",
        "草稿图片位置无效" => "Invalid draft image location",
        "草稿图片引用无效" => "Invalid draft image reference",
        "草稿超过恢复上限" => "The draft exceeds the recovery limit",
        "草稿超过恢复上限，请保存 PDF 副本" => {
            "The draft exceeds the recovery limit. Save a PDF copy."
        }
        "补全 .pdf 后目标文件已存在，请在保存对话框中选择完整文件名。" => {
            "A file with the .pdf extension already exists. Enter its complete name in the save dialog."
        }
        "补全扩展名后目标文件已存在，请在对话框中选择完整文件名。" => {
            "A file with the added extension already exists. Enter the complete file name in the dialog."
        }
        "表单不可用" => "Form unavailable",
        "表单字段不存在" => "Form field not found",
        "表单字段只读或类型不支持" => {
            "This field is read-only or its type is unsupported"
        }
        "解析文档失败" => "Could not parse the document",
        "词表中没有可用条目。" => "The word list has no usable entries.",
        "词表必须采用 UTF-8 编码。" => "The word list must use UTF-8 encoding.",
        "词表超过 32 MiB。" => "The word list exceeds 32 MiB.",
        "该 PDF 已在当前窗口打开，请为副本选择其他文件名。" => {
            "This PDF is open in the current window. Choose a different name for the copy."
        }
        "请从应用目录运行更新。" => "Run the update from the application folder.",
        "请使用 .pdf 文件扩展名保存副本。" => "Use the .pdf extension for the copy.",
        "请先在签名框内书写。" => "Draw your signature in the signature pad first.",
        "请先应用或取消当前便签。" => "Apply or cancel the current note first.",
        "请在当前导出完成后保存到原文件。" => {
            "Wait for the current export before saving to the original."
        }
        "请检查批注内容后重试" => "Check the annotation text and try again",
        "请等待当前文档操作完成。" => {
            "Wait for the current document operation to finish."
        }
        "请等批注列表读取完成。" => "Wait for the annotation list to finish loading.",
        "请输入便签内容。" => "Enter the note text.",
        "请输入完整的 HTTPS 清单地址" => "Enter the full HTTPS manifest URL",
        "请选择要查询的词语或短语。" => "Select a word or phrase to look up.",
        "请选择 .txt 文件名。" => "Use a file name ending in .txt.",
        "请选择 PNG 或 JPEG 图像。" => "Choose a PNG or JPEG image.",
        "请选择其他文件名，当前打开的 PDF 不能被覆盖" => {
            "Choose a different name. The open PDF cannot be overwritten."
        }
        "请选择列表中的选项" => "Select an option from the list",
        "输出文件与打开的文档或合并源文件相同，请选择新名称。" => {
            "The output matches an open document or a merge source. Choose a different file name."
        }
        "输出目录已存在，请选择其他目录。" => {
            "The output folder already exists. Choose another folder."
        }
        "输出目录无效" => "Invalid output folder",
        "输出目标已变化，请重新选择文件" => {
            "The destination has changed. Choose the file again."
        }
        "输出路径无效" => "Invalid output path",
        "输出页序" => "Page order",
        "返回文档工具" => "Back to document tools",
        "追加 PDF" => "Append PDFs",
        "追加其他 PDF…" => "Append PDFs…",
        "适合纸张" => "Fit to paper",
        "选择 PNG 或 JPEG 签名图像" => "Choose a PNG or JPEG signature",
        "选择打印机…" => "Choose printer…",
        "选择新建拆分子目录的位置" => "Choose a location for the split output folder",
        "选择的页码超出范围" => "The selected page is out of range",
        "逐页拆分到目录…" => "Split into individual files…",
        "重做" => "Redo",
        "重做批注（Ctrl+Y）" => "Redo annotation (Ctrl+Y)",
        "链接目标页超出文档范围" => "The link points outside this document",
        "阅读器未接收文件列表" => "The reader did not receive the file list",
        "阅读窗口已经关闭" => "The reader window has closed",
        "页码范围无效" => "Invalid page range",
        "页码范围过大" => "The page range is too large",
        "页码超出范围" => "Page number out of range",
        "页面坐标无效" => "Invalid page coordinates",
        "页面渲染区域超出范围" => "The page render region is out of range",
        "页面缩放" => "Page scaling",
        "顺时针旋转" => "Rotate clockwise",
        "高亮" => "Highlight",
        "高亮缺少选区" => "Missing selection for highlight",
        "高亮缺少页面" => "Missing page for highlight",
        "高亮选区坐标无效" => "Invalid highlight selection coordinates",
        "高亮选区面积为零" => "The highlight selection has no area",
        "数据超出加密大小限制" => "Data exceeds the encryption size limit",
        "请先填写接口 Base URL。" => "Enter the API Base URL first.",
        "请先填写模型名称。" => "Enter a model name first.",
        "无法序列化翻译请求。" => "Could not serialize the translation request.",
        "已取消翻译。" => "Translation cancelled.",
        "AI 未返回任何译文内容。" => "The AI returned no translation.",
        "正在保存 PDF，请稍候再添加便签。" => {
            "Wait for the PDF save to finish before adding a note."
        }
        "译文为空或包含无效字符，无法保存为附注。" => {
            "Translation is empty or contains invalid characters."
        }
        "译文超过 PDF 便签长度上限，请缩短后重试。" => {
            "Translation exceeds the PDF note length limit."
        }
        "AI 翻译" => "AI Translate",
        "AI 翻译选中文本" => "Translate selection with AI",
        "切换翻译侧栏" => "Toggle translation sidebar",
        "展开翻译侧栏" => "Expand translation sidebar",
        "收起翻译侧栏" => "Collapse translation sidebar",
        "中文" => "ZH",
        "取消固定，切回浮窗" => "Unpin to floating popup",
        "固定到右侧栏" => "Pin to right sidebar",
        "关闭翻译" => "Close translation",
        "▾ 收起原文" => "▾ Hide source",
        "▸ 查看清洗后原文" => "▸ Show cleaned source",
        "尚未配置 AI 服务" => "Set up your AI service",
        "请在「AI 与翻译」中填写服务地址、密钥和模型。" => {
            "Add your endpoint, API key and model in AI & Translation."
        }
        "前往设置" => "Open Settings",
        "正在请求 AI 生成译文…" => "Requesting AI translation…",
        "正在流式输出…" => "Streaming…",
        "停止" => "Stop",
        "已取消本次翻译。" => "Translation cancelled.",
        "检查设置" => "Check Settings",
        "在文档中选中段落并点击「AI 翻译」，译文会显示在此处。" => {
            "Select a paragraph in the document and click AI Translate to view the translation here."
        }
        "记录:" => "History:",
        "复制译文" => "Copy translation",
        "重新翻译" => "Retranslate",
        "已存为附注" => "Saved as note",
        "存为附注" => "Save as note",
        "此 PDF 的权限限制了文字复制，无法发送至 AI 翻译。" => {
            "This PDF does not permit copying text for AI translation."
        }
        "API 密钥包含无效的换行或控制字符。" => {
            "API key contains invalid newline or control characters."
        }
        "流式响应单行超出大小限制。" => "SSE response line exceeded the size limit.",
        "翻译连接意外中断，请重试。" => {
            "Translation connection was interrupted unexpectedly. Please retry."
        }
        "已复制" => "Copied",
        "已取消本次识别。" => "OCR cancelled.",
        "本地 OCR" => "Local OCR",
        "AI 视觉" => "AI Vision",
        "点击切换为 AI 视觉模型重试" => "Switch to AI Vision and retry",
        "点击切换为 Windows 本地 OCR 重试" => "Switch to Windows Local OCR and retry",
        "切换截图识别引擎（本地 OCR / AI 视觉）" => {
            "Switch OCR engine (Local OCR / AI Vision)"
        }
        "区域截图与 OCR 翻译（Alt+S）" => "Capture region, OCR & AI translate (Alt+S)",
        "识别文字" => "OCR Text",
        "截图翻译" => "Capture & Translate",
        "截图识别" => "Screenshot OCR",
        "▸ 查看识别原文" => "▸ Show recognized text",
        "复制文字" => "Copy text",
        "重新识别" => "Re-recognize",
        "正在渲染截图区域…" => "Rendering captured region…",
        "正在本地 OCR 识别文字…" => "Recognizing text with Windows OCR…",
        "正在使用 AI 视觉模型识别…" => "Recognizing text with AI Vision…",
        "正在使用 AI 视觉模型翻译…" => "Translating screenshot with AI Vision…",
        "连接意外中断，请重试。" => {
            "Connection was interrupted unexpectedly. Please retry."
        }
        "截图区域无效，无法识别。" => "Invalid capture region for OCR.",
        "截图图像数据长度无效。" => "Invalid captured image buffer length.",
        "无法解析截图图像数据。" => "Could not decode captured image data.",
        "请先填写模型名称或视觉模型名称。" => {
            "Enter a model name or vision model name first."
        }
        "提示：当前模型可能不支持图像输入，请在「设置 → AI 与翻译」填写视觉模型，或切换为「Windows 本地 OCR」。" => {
            "Tip: This model may not support image inputs. Set a vision model or switch to Windows Local OCR in Settings → AI & Translation."
        }
        "提示：当前模型可能不支持图像输入，请在「设置 → AI 与翻译」填写视觉模型，或切换为「Apple Vision 本地 OCR」。" => {
            "Tip: This model may not support image inputs. Set a vision model or switch to Apple Vision Local OCR in Settings → AI & Translation."
        }
        "提示：当前模型可能不支持图像输入，请在「设置 → AI 与翻译」填写视觉模型，或切换为「Tesseract 本地 OCR」。" => {
            "Tip: This model may not support image inputs. Set a vision model or switch to Tesseract Local OCR in Settings → AI & Translation."
        }
        "未检测到可用的 Windows 本地 OCR 语言包，请在 Windows「设置 → 时间和语言」安装语言包，或在 PaperSail 设置中切换为「AI 视觉模型」。" => {
            "No Windows OCR language packs are installed. Install one in Windows Settings → Time & Language, or switch to AI Vision in PaperSail Settings."
        }
        "未在截图区域识别到文字，请尝试放大选区或在设置中切换为「AI 视觉模型」。" => {
            "No text detected in the captured region. Try enlarging the selection or switching to AI Vision in Settings."
        }
        "请求内容过大，超出发送限制。" => "Request payload is too large to send.",
        "当前有未保存的修改或后台任务正在进行，暂时无法从磁盘重新加载。" => {
            "Cannot reload from disk while there are unsaved changes or active background tasks."
        }
        _ => return None,
    })
}
