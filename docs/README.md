# PaperSail 维护指南

[下载与上手](../README.md) · [使用手册](guide.md) · [English](README.en.md) · [开发计划](开发计划.md)

[模块索引](#按功能查找源码) · [本地构建](#本地验证与-ci) · [可选组件](#路径与可选组件) · [打包](#windows-打包与更新源) · [发布](#发布与更新清单)

用[上手练习](examples/PaperSail-Guide.pdf)可以同时检查阅读器和排版工具。按 `Ctrl+Shift+P` 搜索「练习源文件」，或把[源文件](examples/PaperSail-Guide.md)复制到空目录，用「现代技术文档」模板转换。本例使用 A5 纸，含封面共 4 页。全文查找「灯塔」应得到两处匹配，目录搜索「对照 记录表」应只显示「共读记录表」。将该节固定到右侧，在左侧点击「核对答案」，可以对照表格验证跳转和批注。

[练习入口](../src/ui/practice.rs)将上述文件及[英文 PDF](examples/PaperSail-Guide.en.pdf) 和[英文 Markdown](examples/PaperSail-Guide.en.md) 一起编入应用。每次只在用户选择打开时准备对应文件，已有副本保持不变。应用数据目录的 `examples/` 中，阅读练习使用 `PaperSail-Guide` 文件名，排版练习使用 `PaperSail-Example`，英文另加 `.en` 后缀，避免排版输出覆盖阅读批注。更新练习时请同步更新对应 PDF。英文版全文查找 `Pier` 应有两处，目录搜索 `compare log` 应仅匹配 `Reading log`。

## 按功能查找源码

| 要维护的功能 | 源码入口 |
| --- | --- |
| 启动、窗口与持久化 | [应用入口](../src/main.rs)创建窗口，[标签管理](../src/ui/tabs.rs)处理文档切换，[会话](../src/session.rs)与[后台持久化队列](../src/persistence.rs)异步合并写入阅读进度、标签会话与窗口状态。 |
| 界面主架构与分模块 | [阅读器 UI](../src/ui.rs)统筹文档视图状态。[渲染缓存](../src/ui/render_cache.rs)、[键盘分发](../src/ui/keyboard.rs)、[底部页码条](../src/ui/footer.rs)与 [UI 子模块](../src/ui/)拆分职责。 |
| 页面绘制与优先级调度 | [PDF 工作线程](../src/reader.rs)使用 3 级优先级队列调度渲染与文档任务并调用 [PDFium 后端](../src/pdf.rs)。见[视口计算](../src/viewport.rs)与[分块绘制](../src/ui/tiles.rs)。 |
| 欢迎页与快速导航 | [欢迎页](../src/ui/welcome.rs)显示最近文档和阅读进度。[名称与路径](../src/ui/file_labels.rs)按字体和可用宽度缩略，保留便于区分的目录名。[命令面板](../src/ui/commands.rs)解析页码和缩放比例。[文档和章节搜索](../src/ui/commands/picker.rs)复用键盘交互与虚拟列表，[历史记录](../src/ui/links.rs)保存跳转前的位置。 |
| 跨文档阅读 | [双文档分栏](../src/ui/tabs/split.rs)共用两个已打开的阅读器，按页码差和页内位置联动。[标签组](../src/ui/tabs/groups.rs)管理标签栏与会话中的分组，[跨标签检索](../src/ui/tabs/global_search.rs)轮流扫描各文档。 |
| 阅读辅助 | [页码跳转](../src/ui/page_number.rs)解析 PDF 标签和校准值。[自动裁边](../src/ui/auto_crop.rs)从页面预览估计空白。[链接预览](../src/ui/links/preview.rs)仅解析文内目标。[选区](../src/ui/selection.rs)处理普通复制和智能复制。 |
| 对照阅读与查找 | [参考页](../src/ui/reference.rs)维护独立缩放与页面位置。[浮动滚动条](../src/ui/scrollbar/overlay.rs)供正文和参考页共用。[关闭标签快照](../src/ui/tabs/recently_closed.rs)与会话记录一起恢复阅读现场。[查找界面](../src/ui/search.rs)与 [PDF 搜索](../src/pdf/search.rs)处理文本匹配。[结果顺序](../src/ui/search/order.rs)将从当前页开始的扫描结果映射回文档顺序，保持所选项和参考页目标稳定。 |
| 导出与恢复 | [输出目标](../src/pdf/output.rs)在写入前记录目标文件身份，提交时复核并保护已有草稿。PDF 副本、页面导出和 Markdown 输出共用这条路径。[原件回写](../src/pdf/original.rs)另行验证页数、尺寸、加密状态和替换后的文件。 |
| 转换队列 | [批处理](../src/ui/md2typst/batch.rs)汇总转换结果，在后台解析目标目录别名并检查队列中同名输出。[转换窗口](../src/ui/md2typst/mod.rs)在 PDF 提交前向工作区确认编辑状态。[模板预览](../src/ui/md2typst/preview.rs)共用内置样页，静态资源保存在[对应模板目录](../assets/templates/)。 |
| 文字标记、文本框与草稿清理 | [文字标记](../src/ui/highlights.rs)、[草稿保存与清理](../src/ui/highlights/draft.rs)与[文本框编辑](../src/ui/markup/text_box.rs)处理页内交互。[截图工具](../src/ui/snapshot.rs)与[区域渲染](../src/pdf/snapshot.rs)导出图像。 |
| 页序、表单与非阻塞打印 | [文档工具面板](../src/ui/doc_tools/panel.rs)提供页面整理与打印入口。[PDF 文档工具](../src/pdf/doc_tools.rs)及其[打印子模块](../src/pdf/doc_tools/print.rs)在独立系统线程打开打印对话框后提交作业。 |
| 设置窗口与语言包 | [设置窗口](../src/settings_ui.rs)按分类拆分为 `appearance`/`reading`/`annotations`/`lookup`/`ai`/`privacy`/`shortcuts`/`updates` 等[子模块](../src/settings_ui/)，配合[偏好存储](../src/preferences.rs)、[快捷键模型](../src/shortcuts.rs)与[多语言字典](../src/i18n.rs)。 |
| 离线词典 | [词典加载与查词](../src/dictionary.rs)从外置 `dictionaries/sumatra-text-v1.pack.gz`（或 `PAPERSAIL_DICTIONARY_PACK`）加载数据，由[词典索引](../src/dictionary/sumatra.rs)以紧凑有序索引执行二分查找。[浮动释义](../src/ui/definition.rs)根据选区位置安排可滚动的词条。[词库说明](../assets/dictionary/)附有来源与许可文件。 |
| 翻译、识别与本机存储 | [AI 客户端](../src/ai.rs)通过[流式请求](../src/ai/http.rs)与[文本清洗](../src/ai/text.rs)对接 OpenAI 兼容服务商。[OCR](../src/ocr.rs)支持 Windows WinRT、macOS Vision、Linux Tesseract 和多模态视觉模型。[本机加密](../src/dpapi.rs)保护 API 密钥和批注草稿。界面见[译文与识别面板](../src/ui/translation.rs)、[浮窗定位与拖动](../src/ui/translation/popup.rs)和[AI 设置页](../src/settings_ui/ai.rs)。 |
| Markdown → Typst/PDF | [转换流水线](../src/md2typst/pipeline.rs)串联 [Markdown 解析](../src/md2typst/parser.rs)、[元数据读写](../src/md2typst/frontmatter.rs)、[模板](../src/md2typst/templates.rs)、[远程图片](../src/md2typst/remote_images.rs)和 [HTTP 请求](../src/md2typst/http.rs)。[Mermaid](../src/md2typst/mermaid.rs)通过 Chromium 系浏览器渲染图表，随包提供[许可文件](../assets/mermaid/MERMAID-NOTICE.txt)。[Typst](../src/md2typst/typst.rs)负责编译，支持指定本机程序或按需下载并校验。 |
| 增量更新与签名校验 | [更新客户端](../src/update.rs)与[签名模块](../src/update/signature.rs)实现并发分块下载、`.verified` 快速校验、旧版本清理以及使用 `ring` 的可选 ECDSA P-256 清单验签。 |

当前阅读器使用外置的 [SumatraDict 词库](../assets/dictionary/SumatraDict-NOTICE.txt)（`dictionaries/sumatra-text-v1.pack.gz`）。仓库保留 [ECDICT 出处与许可](../assets/dictionary/ECDICT-NOTICE.txt)及[预处理脚本](../scripts/prepare-ecdict.py)，供维护词表工具链参考。

[架构与调度](design/architecture-overview.svg) · [数据与更新](design/security-update-architecture.svg) · [OCR 流程](design/ai-ocr-workflow.svg) · [Markdown 排版](design/md2typst-pipeline.svg)

## 本地验证与 CI

使用 Rust stable、rustfmt 和 Clippy。以下命令都在仓库根目录执行。首先按平台准备 PDFium。脚本按目标架构获取并检查动态库，放到 `vendor/pdfium/`。

### Windows x64

安装 MSVC 工具链、Visual Studio「使用 C++ 的桌面开发」工作负载和 Windows SDK。在 PowerShell 中运行以下命令。每次启动视觉检查时，选用新的绝对路径，避免文件转交给已打开的个人阅读器。

```powershell
.\scripts\get-pdfium.ps1
$env:PAPERSAIL_DATA_DIR = Join-Path (Get-Location) ".build/reader-test-$([guid]::NewGuid())"
cargo run --locked
```

### macOS 和 Linux

macOS 需要 Xcode 命令行工具。Ubuntu 上的构建依赖见 [CI](../.github/workflows/ci.yml)，包括 `libxcb1-dev`、`libxkbcommon-dev`、`libxkbcommon-x11-dev`、`libwayland-dev`、`libvulkan-dev`、`libfontconfig1-dev`、`libfreetype6-dev`、`libssl-dev` 与 `pkg-config`。Linux 本地 OCR 按需安装 `tesseract-ocr` 和语言包。

```sh
chmod +x scripts/*.sh
./scripts/get-pdfium.sh
mkdir -p .build
export PAPERSAIL_DATA_DIR="$(mktemp -d "$PWD/.build/reader-test.XXXXXX")"
cargo run --locked
```

隔离数据目录不会重定向对原文件的写入。请使用样本副本测试回写、页面整理和覆盖导出。视觉复核时关闭自动检查更新，用未配置状态或本机模拟服务检查翻译。

### 常规检查与集成测试

[CI 工作流](../.github/workflows/ci.yml)在推送 `main` 和创建拉取请求时运行三平台常规检查。Windows 还检查 PowerShell 脚本、清单签名和安装包辅助程序的编译。

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

完整测试另需 Typst 和本机 Chromium 内核浏览器。练习文件使用 Typst 0.14.2 生成。依赖已缓存、PDFium 和可选组件就绪后，可以离线运行以下命令。内存紧张时也可以把 `CARGO_BUILD_JOBS` 设为 `1`。

```sh
cargo test --locked --offline -- --include-ignored --test-threads 2
```

- PDF 测试样本位于 [测试样本目录](../src/pdf/fixtures/)。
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

## 路径与可选组件

| 环境变量 | 用途 |
| --- | --- |
| `PAPERSAIL_DATA_DIR` | 绝对数据目录。默认位置见[本机数据](guide.md#本机数据与网络访问)。 |
| `PAPERSAIL_PDFIUM_LIB` | PDFium 动态库绝对路径。验证发行包时去掉覆盖，检查随包运行库。 |
| `PAPERSAIL_DICTIONARY_PACK` | 覆盖随包的 `dictionaries/sumatra-text-v1.pack.gz`。 |
| `PAPERSAIL_TYPST_BIN` | 指定 Typst 程序，优先于自动查找。 |
| `PAPERSAIL_MERMAID_BROWSER` | 指定 Chrome、Edge、Brave 或 Chromium。 |
| `PAPERSAIL_MERMAID_JS` | 指定随包 `tools/mermaid.min.js.gz` 的替代资源。 |
| `PAPERSAIL_TESSERACT_BIN` | 指定 Linux 本地 OCR 的 Tesseract 程序。 |
| `PAPERSAIL_UPDATE_PUBKEY` | 编译期可选的 Base64 编码 ECDSA P-256 公钥。 |

## Windows 打包与更新源

[日常构建](../scripts/build-release.ps1)默认将安装版与便携版输出到 `dist/`。如果已有运行中的便携版或要保留旧版本，使用独立输出目录。安装包需要 Inno Setup 6.5 或更高版本。以下操作复用同一组已构建的运行库。

```powershell
$out = Join-Path (Get-Location) "dist/check-$([guid]::NewGuid())"
.\scripts\build-portable.ps1 -Offline -OutputDirectory $out
.\scripts\build-installer.ps1 -InputDirectory (Join-Path $out 'PaperSail') -OutputDirectory $out
.\scripts\build-update-feed.ps1 -PortableDirectory (Join-Path $out 'PaperSail') -OutputDirectory (Join-Path $out 'update-site')
```

[便携版脚本](../scripts/build-portable.ps1)将程序、PDFium、VC 运行库、启动标记、词典、Mermaid 与许可文件打包为 `PaperSail-windows-x64.zip`。[安装版脚本](../scripts/build-installer.ps1)配合 [Windows 安装配置](../packaging/windows/)生成 `PaperSail-windows-x64-setup.exe`。另可通过 [MSIX 脚本](../scripts/package-msix.ps1)和 Windows SDK 的 MakeAppx 创建 MSIX 和 `.appinstaller`。

macOS 与 Linux 分别运行 [package-macos.sh](../scripts/package-macos.sh) 和 [package-linux.sh](../scripts/package-linux.sh)。默认按本机架构构建，指定其他目标时使用 `--target` 加 Rust 目标三元组，保持目标工具链和 PDFium 一致。构建缓存、下载的运行库与分发产物在 [Git 忽略范围](../.gitignore)内。

macOS 打包时，[检查脚本](../scripts/check-macos-version.py)使用 Python 3 标准库，从应用包内的主程序和 PDFium 读取最低系统版本。如果任一文件要求的版本高于 [Info.plist](../packaging/macos/Info.plist) 中的 `LSMinimumSystemVersion`，打包会在签名前停止。升级 PDFium 时请核对两种架构，并同步中英文首页的系统要求。

## 发布与更新清单

1. 同步 [Cargo.toml](../Cargo.toml)、[Cargo.lock](../Cargo.lock) 中的自身版本、[Windows 清单](../packaging/windows/AppxManifest.xml) 的四段版本、双语首页和练习。用「现代技术文档」与 A5 纸张重出两份 PDF，再重新编译，用新数据目录验证内置副本。核对已存在的副本继续保留编辑。
2. 在 `docs/releases/vX.Y.Z.md` 写入 UTF-8 双语说明，依次使用 `## 中文` 和 `## English` 标题。应用内支持标题、列表与纯文本。参考 [v1.10.0](releases/v1.10.0.md)。发布正文要能独立阅读，避免依赖仓库相对链接。
3. 核对主分支 CI、版本和标签可用性，在已验证提交上建立新的附注标签。推送版本标签会启动[发布工作流](../.github/workflows/release.yml)。工作流在构建前验证标签和 Cargo 版本，正式版还会检查非空说明。Windows 发布安装包与 ZIP，macOS 发布两种架构的 DMG 和归档，Linux 发布两种架构的归档。
4. 正式版通过同一工作流更新 `updates` 分支。手动发布时也可运行[独立更新工作流](../.github/workflows/update-feed.yml)。两者都读取已发布的 ZIP 和 [GitHub 正文与 UTC 发布日](../scripts/get-release-metadata.ps1)，只在版本递增时写入。若正文为空，[清单脚本](../scripts/build-update-feed.ps1)从对应版本说明回退。
5. 检查公开 Release 的标签、目标提交、正式状态、说明和八份资产。核对 `papersail.json`、`folioferry.json` 和 `manifest.json` 的版本、日期、说明、文件与解压后分块的 SHA-256。后两份清单兼容旧启动器，文件名和资源范围有所不同。`-PruneUnusedBlocks` 保留本版与上一版引用的块。

更新签名按构建配置启用。若使用 [UpdateFeedSigner.cs](../scripts/UpdateFeedSigner.cs)，同时配置仓库变量 `PAPERSAIL_UPDATE_PUBKEY` 和机密 `UPDATE_SIGNING_KEY`，并核实实际生成的 `.sig` 文件。只配置公钥的客户端会要求清单通过验签。请勿提交私钥、个人资料、运行库和本机构建目录。
