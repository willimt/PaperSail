# PaperSail 仓库维护指南

安装说明、阅读技巧和常用快捷键见[中文首页](../README.md)与[英文首页](../README.en.md)。各模块的设计约定、验收样本和演进计划记录在[开发计划](开发计划.md)。

用[上手练习](examples/PaperSail-Guide.pdf)可以同时检查阅读器和排版工具。按 `Ctrl+Shift+P` 搜索「练习源文件」，或把[源文件](examples/PaperSail-Guide.md)复制到空目录，用「现代技术文档」模板转换。本例使用 A5 纸，含封面共 4 页。全文查找「灯塔」应得到两处匹配，目录搜索「对照 记录表」应只显示「共读记录表」。将该节固定到右侧，在左侧点击「核对答案」，可以对照表格验证跳转和批注。

[练习入口](../src/ui/practice.rs)将上述文件及[英文 PDF](examples/PaperSail-Guide.en.pdf) 和[英文 Markdown](examples/PaperSail-Guide.en.md) 一起编入应用。每次只在用户选择打开时准备对应文件，已有副本保持不变。应用数据目录的 `examples/` 中，阅读练习使用 `PaperSail-Guide` 文件名，排版练习使用 `PaperSail-Example`，英文另加 `.en` 后缀，避免排版输出覆盖阅读批注。更新练习时请同步更新对应 PDF。英文版全文查找 `Pier` 应有两处，目录搜索 `compare log` 应仅匹配 `Reading log`。

## 按功能查找源码

| 要维护的功能 | 源码入口 |
| --- | --- |
| 启动、窗口与持久化 | [应用入口](../src/main.rs)创建窗口，[标签管理](../src/ui/tabs.rs)处理文档切换，[会话](../src/session.rs)与[后台持久化队列](../src/persistence.rs)异步合并写入阅读进度、标签会话与窗口状态。 |
| 界面主架构与分模块 | [阅读器 UI](../src/ui.rs)统筹文档视图状态；[渲染缓存](../src/ui/render_cache.rs)、[键盘分发](../src/ui/keyboard.rs)、[底部页码条](../src/ui/footer.rs)与 [UI 子模块](../src/ui/)拆分职责。 |
| 页面绘制与优先级调度 | [PDF 工作线程](../src/reader.rs)使用 3 级优先级队列调度渲染与文档任务并调用 [PDFium 后端](../src/pdf.rs)。见[视口计算](../src/viewport.rs)与[分块绘制](../src/ui/tiles.rs)。 |
| 欢迎页与快速导航 | [欢迎页](../src/ui/welcome.rs)显示最近文档和阅读进度。[名称与路径](../src/ui/file_labels.rs)按字体和可用宽度缩略，保留便于区分的目录名。[命令面板](../src/ui/commands.rs)解析页码和缩放比例。[文档和章节搜索](../src/ui/commands/picker.rs)复用键盘交互与虚拟列表，[历史记录](../src/ui/links.rs)保存跳转前的位置。 |
| 跨文档阅读 | [双文档分栏](../src/ui/tabs/split.rs)共用两个已打开的阅读器，按页码差和页内位置联动。[标签组](../src/ui/tabs/groups.rs)管理标签栏与会话中的分组，[跨标签检索](../src/ui/tabs/global_search.rs)轮流扫描各文档。 |
| 阅读辅助 | [页码跳转](../src/ui/page_number.rs)解析 PDF 标签和校准值。[自动裁边](../src/ui/auto_crop.rs)从页面预览估计空白。[链接预览](../src/ui/links/preview.rs)仅解析文内目标。[选区](../src/ui/selection.rs)处理普通复制和智能复制。 |
| 对照阅读与查找 | [参考页](../src/ui/reference.rs)维护独立缩放与页面位置。[浮动滚动条](../src/ui/scrollbar/overlay.rs)供正文和参考页共用。[关闭标签快照](../src/ui/tabs/recently_closed.rs)与会话记录一起恢复阅读现场。[查找界面](../src/ui/search.rs)与 [PDF 搜索](../src/pdf/search.rs)处理文本匹配。[结果顺序](../src/ui/search/order.rs)将从当前页开始的扫描结果映射回文档顺序，保持所选项和参考页目标稳定。 |
| 导出与恢复 | [输出目标](../src/pdf/output.rs)在写入前记录目标文件身份，提交时复核并保护已有草稿。PDF 副本、页面导出和 Markdown 输出共用这条路径。[原件回写](../src/pdf/original.rs)另行验证页数、尺寸、加密状态和替换后的文件。 |
| 转换队列 | [批处理](../src/ui/md2typst/batch.rs)汇总转换结果，在后台解析目标目录别名并检查队列中同名输出。[转换窗口](../src/ui/md2typst/mod.rs)在 PDF 提交前向工作区确认编辑状态。[模板预览](../src/ui/md2typst/preview.rs)共用内置样页，静态资源保存在[对应模板目录](../assets/templates/)。 |
| 文字标记、文本框与草稿清理 | [文字标记](../src/ui/highlights.rs)、[草稿保存与清理](../src/ui/highlights/draft.rs)与[文本框编辑](../src/ui/markup/text_box.rs)处理页内交互；[截图工具](../src/ui/snapshot.rs)与[区域渲染](../src/pdf/snapshot.rs)导出图像。 |
| 页序、表单与非阻塞打印 | [文档工具面板](../src/ui/doc_tools/panel.rs)提供页面整理与打印入口；[PDF 文档工具](../src/pdf/doc_tools.rs)及其[打印子模块](../src/pdf/doc_tools/print.rs)在独立系统线程打开打印对话框后提交作业。 |
| 设置窗口与语言包 | [设置窗口](../src/settings_ui.rs)按分类拆分为 `appearance`/`reading`/`annotations`/`lookup`/`ai`/`privacy`/`shortcuts`/`updates` 等[子模块](../src/settings_ui/)，配合[偏好存储](../src/preferences.rs)、[快捷键模型](../src/shortcuts.rs)与[多语言字典](../src/i18n.rs)。 |
| 离线词典 | [词典加载与查词](../src/dictionary.rs)从外置 `dictionaries/sumatra-text-v1.pack.gz`（或 `PAPERSAIL_DICTIONARY_PACK`）加载数据，由[词典索引](../src/dictionary/sumatra.rs)以紧凑有序索引执行二分查找。[浮动释义](../src/ui/definition.rs)根据选区位置安排可滚动的词条。[词库说明](../assets/dictionary/)附有来源与许可文件。 |
| 翻译、识别与本机存储 | [AI 客户端](../src/ai.rs)通过[流式请求](../src/ai/http.rs)与[文本清洗](../src/ai/text.rs)对接 OpenAI 兼容服务商。[OCR](../src/ocr.rs)支持 Windows WinRT、macOS Vision、Linux Tesseract 和多模态视觉模型。[本机加密](../src/dpapi.rs)保护 API 密钥和批注草稿。界面见[译文与识别面板](../src/ui/translation.rs)、[浮窗定位与拖动](../src/ui/translation/popup.rs)和[AI 设置页](../src/settings_ui/ai.rs)。 |
| Markdown → Typst/PDF | [转换流水线](../src/md2typst/pipeline.rs)串联 [Markdown 解析](../src/md2typst/parser.rs)、[元数据读写](../src/md2typst/frontmatter.rs)、[模板](../src/md2typst/templates.rs)、[远程图片](../src/md2typst/remote_images.rs)和 [HTTP 请求](../src/md2typst/http.rs)。[Mermaid](../src/md2typst/mermaid.rs)通过 Chromium 系浏览器渲染图表，随包提供[许可文件](../assets/mermaid/MERMAID-NOTICE.txt)。[Typst](../src/md2typst/typst.rs)负责编译，支持指定本机程序或按需下载并校验。 |
| 增量更新与签名校验 | [更新客户端](../src/update.rs)与[签名模块](../src/update/signature.rs)实现并发分块下载、`.verified` 快速校验、旧版本清理以及使用 `ring` 的可选 ECDSA P-256 清单验签。 |

当前阅读器使用外置的 [SumatraDict 词库](../assets/dictionary/SumatraDict-NOTICE.txt)（`dictionaries/sumatra-text-v1.pack.gz`）。仓库保留 [ECDICT 出处与许可](../assets/dictionary/ECDICT-NOTICE.txt)及[预处理脚本](../scripts/prepare-ecdict.py)，供维护词表工具链参考（原静态编译与废弃短语包代码已移除）。

## 本地验证与 CI

在 Windows x64 上安装 Rust stable（MSVC 工具链）、Visual Studio「使用 C++ 的桌面开发」工作负载和 Windows SDK。从仓库根目录运行：

```powershell
.\scripts\get-pdfium.ps1
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
```

测试会话恢复、最近文档和偏好设置时，可在单独的 PowerShell 窗口执行以下命令。它会为这次运行指定新的用户数据目录。请用测试副本验证批注回写或页面整理，因为应用仍会将更改写入选中的文件。

```powershell
$env:PAPERSAIL_DATA_DIR = Join-Path (Get-Location) ".build/reader-test-$([guid]::NewGuid())"
cargo run --locked
```

仓库已配置 [GitHub Actions CI 工作流](../.github/workflows/ci.yml)，在每次推送 `main` 与 Pull Request 时于 Windows、macOS 和 Linux 自动执行格式检查、`clippy -- -D warnings` 与全量测试。

- **PDF 测试样本**：位于 [测试样本目录](../src/pdf/fixtures/)。
- **Typst 集成测试**使用临时目录生成中英文样稿，分别检查六套预设的输出、取消转换与覆盖保护。本机安装 Typst 后可单独执行。

```powershell
cargo test --locked -- --ignored exports_local_markdown_through_all_builtin_templates conversion_rechecks_live_edits_and_cancellation_after_compilation
```

- **多页图文导出**使用临时生成的中英文文档，在本机用 Chromium 内核的浏览器渲染两张 Mermaid 图，再通过 Typst 和 PDFium 检查导出的 PDF。可用 `PAPERSAIL_MERMAID_BROWSER` 和 `PAPERSAIL_TYPST_BIN` 指定可执行文件。

```powershell
cargo test --locked converts_multi_page_spec_with_mermaid_without_warnings -- --ignored
```

- **更新内置模板样页**　在本机安装 Typst 后，运行下列命令生成六张 PNG。检查 `target/template-samples/` 中的结果，再将需要更新的 `<模板 ID>.png` 复制到 `assets/templates/<模板 ID>/preview.png`。重新编译即可预览，测试本身不会修改源文件。

```powershell
cargo test --locked render_template_samples -- --ignored
```

- **完整词典导入与重载**会将随包快照中的两对 `.idx` 和 `.dat` 文件还原到临时目录，导入后移除临时源，再从新建的用户目录读取并查词。也可以将 `PAPERSAIL_TEST_SUMATRA_DIR` 指向已有的 Sumatra PDF Plus `dict` 目录，测试会保留该目录。

```powershell
cargo test --locked real_sumatra_english_and_chinese_dictionaries -- --ignored
```

具备 Typst 和 Chromium 环境后，可用 `cargo test --locked -- --include-ignored` 一次运行常规测试及上述集成测试。

## Windows 打包与更新源

日常构建运行 [build-release.ps1](../scripts/build-release.ps1)（构建前请先关闭正在运行中的 `dist\PaperSail\PaperSail.exe` 以免文件占用）。安装版与便携版共用项目根目录下的 `dist\`。

| 产物 | 构建入口与说明 |
| --- | --- |
| 便携版 | [打包脚本](../scripts/build-portable.ps1)运行 Release 构建，将 `PaperSail.exe`、`pdfium.dll`、`vcruntime140.dll`、`dictionaries\sumatra-text-v1.pack.gz`、`tools\mermaid.min.js.gz` 与 `licenses\` 整理到 `PaperSail/` 并输出 `PaperSail-windows-x64.zip`（支持 `-Offline`）。 |
| 安装版 | 先生成便携版，再运行[安装包脚本](../scripts/build-installer.ps1)，使用 Inno Setup 6.5+ 与 [Windows 安装配置](../packaging/windows/)生成 `PaperSail-windows-x64-setup.exe`。 |
| 增量更新源 | [更新清单脚本](../scripts/build-update-feed.ps1)（由 [UpdateFeedSigner.cs](../scripts/UpdateFeedSigner.cs) 负责清单签名）生成 `papersail.json`（含 `dictionaries/sumatra-text-v1.pack.gz`、`tools/mermaid.min.js.gz` 等）及兼容旧版清单与分块。支持 `-PruneUnusedBlocks` 清理孤立块，以及 `-SigningKeyBase64` 生成 `.sig` 清单签名（客户端可在编译期通过 `PAPERSAIL_UPDATE_PUBKEY` 注入对应 P-256 公钥）。推送 `v*.*.*` 标签时由[自动发布工作流](../.github/workflows/release.yml)构建并发布 Release 与 `updates` 分支，手动发布 Release 时也可触发[更新源工作流](../.github/workflows/update-feed.yml)。 |
| MSIX | [MSIX 脚本](../scripts/package-msix.ps1)使用 Windows SDK `MakeAppx` 将便携目录、`dictionaries\` 与 `tools\mermaid.min.js.gz` 打包为 MSIX 与 `.appinstaller`。 |

下载的 PDFium 位于 `vendor/pdfium/`，准备与验证过程可使用 `.build/`；Cargo 输出至 `target/`，更新源与 MSIX 默认输出至 `dist/update-site/` 与 `dist/msix/`，均已列入 [`.gitignore`](../.gitignore)。
