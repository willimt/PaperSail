# PaperSail 仓库维护指南

安装说明、阅读技巧和常用快捷键见[中文首页](../README.md)与[英文首页](../README.en.md)。各模块的设计约定、验收样本和演进计划记录在[开发计划](开发计划.md)。

## 按功能查找源码

| 要维护的功能 | 源码入口 |
| --- | --- |
| 启动、窗口与持久化 | [应用入口](../src/main.rs)创建窗口，[标签管理](../src/ui/tabs.rs)处理文档切换，[会话](../src/session.rs)与[后台持久化队列](../src/persistence.rs)异步合并写入阅读进度、标签会话与窗口状态。 |
| 界面主架构与分模块 | [阅读器 UI](../src/ui.rs)统筹文档视图状态；[渲染缓存](../src/ui/render_cache.rs)、[键盘分发](../src/ui/keyboard.rs)、[底部页码条](../src/ui/footer.rs)与 [UI 子模块](../src/ui/)拆分职责。 |
| 页面绘制与优先级调度 | [PDF 工作线程](../src/reader.rs)使用 3 级优先级队列调度渲染与文档任务并调用 [PDFium 后端](../src/pdf.rs)。见[视口计算](../src/viewport.rs)与[分块绘制](../src/ui/tiles.rs)。 |
| 欢迎页与快速导航 | [欢迎页](../src/ui/welcome.rs)显示最近文档和已保存的进度。[命令面板](../src/ui/commands.rs)解析页码和缩放比例。[文档和章节搜索](../src/ui/commands/picker.rs)复用键盘交互与虚拟列表，[历史记录](../src/ui/links.rs)保存跳转前的位置。 |
| 跨文档阅读 | [双文档分栏](../src/ui/tabs/split.rs)共用两个已打开的阅读器，按页码差和页内位置联动。[标签组](../src/ui/tabs/groups.rs)管理标签栏与会话中的分组，[跨标签检索](../src/ui/tabs/global_search.rs)轮流扫描各文档。 |
| 阅读辅助 | [页码跳转](../src/ui/page_number.rs)解析 PDF 标签和校准值。[自动裁边](../src/ui/auto_crop.rs)从页面预览估计空白。[链接预览](../src/ui/links/preview.rs)仅解析文内目标。[选区](../src/ui/selection.rs)处理普通复制和智能复制。 |
| 对照阅读与查找 | [参考页](../src/ui/reference.rs)维护独立缩放与滚动。[查找界面](../src/ui/search.rs)与 [PDF 搜索](../src/pdf/search.rs)处理文本匹配。[结果顺序](../src/ui/search/order.rs)将从当前页开始的扫描结果映射回文档顺序，保持所选项和参考页目标稳定。 |
| 导出与恢复 | [输出目标](../src/pdf/output.rs)在写入前记录目标文件身份，提交时复核并保护已有草稿。PDF 副本、页面导出和 Markdown 输出共用这条路径。[原件回写](../src/pdf/original.rs)另行验证页数、尺寸、加密状态和替换后的文件。 |
| 转换队列 | [批处理](../src/ui/md2typst/batch.rs)汇总转换结果，在后台解析目标目录别名并检查队列中同名输出。[转换窗口](../src/ui/md2typst/mod.rs)在 PDF 提交前向工作区确认编辑状态。 |
| 文字标记、文本框与草稿清理 | [文字标记](../src/ui/highlights.rs)、[DPAPI 草稿与清理](../src/ui/highlights/draft.rs)与[文本框编辑](../src/ui/markup/text_box.rs)处理页内交互；[截图工具](../src/ui/snapshot.rs)与[区域渲染](../src/pdf/snapshot.rs)导出图像。 |
| 页序、表单与非阻塞打印 | [文档工具面板](../src/ui/doc_tools/panel.rs)提供页面整理与打印入口；[PDF 文档工具](../src/pdf/doc_tools.rs)及其[打印子模块](../src/pdf/doc_tools/print.rs)在独立系统线程打开打印对话框后提交作业。 |
| 设置窗口与语言包 | [设置窗口](../src/settings_ui.rs)按分类拆分为 `appearance`/`reading`/`annotations`/`lookup`/`ai`/`privacy`/`shortcuts`/`updates` 等[子模块](../src/settings_ui/)，配合[偏好存储](../src/preferences.rs)、[快捷键模型](../src/shortcuts.rs)与[多语言字典](../src/i18n.rs)。 |
| 离线词典 | [词典加载与查词](../src/dictionary.rs)从外置 `dictionaries/sumatra-text-v1.pack.gz`（或 `PAPERSAIL_DICTIONARY_PACK`）加载数据，由[词典索引](../src/dictionary/sumatra.rs)以紧凑有序索引执行二分查找。[词库说明](../assets/dictionary/)附有来源与许可文件。 |
| AI 翻译、OCR 与 DPAPI | [AI 客户端](../src/ai.rs)（[WinHTTP 流式客户端](../src/ai/http.rs)、[文本清洗](../src/ai/text.rs)）对接 OpenAI 兼容服务商；[OCR 模块](../src/ocr.rs)集成 Windows WinRT 本地识字与多模态视觉识别；[DPAPI 封装](../src/dpapi.rs)保护 API 密钥与离线批注草稿；交互层见[译文与识别面板](../src/ui/translation.rs)及[AI 设置页](../src/settings_ui/ai.rs)。 |
| Markdown → Typst/PDF | [Markdown 转换引擎](../src/md2typst/mod.rs) 通过 [AST 解析器](../src/md2typst/parser.rs)（支持章节锚点标签、`file:///`、`data:image/` 与段落大图提升）、[无损 Frontmatter](../src/md2typst/frontmatter.rs)、[远程图与 WinHTTP 下载器](../src/md2typst/remote_images.rs) / [共用 HTTP 封装](../src/md2typst/http.rs)、三套双语预置与自定义模板（[模板管理](../src/md2typst/templates.rs)）、带超时的 Edge CDP Mermaid 会话（随包提供 `tools/mermaid.min.js.gz`，见 [Mermaid 模块](../src/md2typst/mermaid.rs)）及外部/按需 SHA-256 下载的 `typst.exe`（[Typst 封装](../src/md2typst/typst.rs)）通过 [转换流水线](../src/md2typst/pipeline.rs) 生成 PDF；由 [Markdown 转换窗口](../src/ui/md2typst/mod.rs) 交互并支持在主窗口标签原地刷新（环境变量：`PAPERSAIL_TYPST_BIN`、`PAPERSAIL_MERMAID_BROWSER`、`PAPERSAIL_MERMAID_JS`）。[Mermaid 许可说明](../assets/mermaid/MERMAID-NOTICE.txt) |
| 增量更新与签名校验 | [更新客户端](../src/update.rs)与[签名模块](../src/update/signature.rs)实现并发分块下载、`.verified` 快速校验、旧版本清理以及基于 Windows CNG 的可选 ECDSA P-256 清单验签。 |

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

仓库已配置 [GitHub Actions CI 工作流](../.github/workflows/ci.yml)，在每次推送 `main` 与 Pull Request 时于 Windows、macOS 和 Linux 自动执行格式检查、`clippy -- -D warnings` 与全量测试。

- **PDF 测试样本**：位于 [测试样本目录](../src/pdf/fixtures/)。
- **Typst 集成测试**使用临时目录生成中英文样稿，分别检查三套预设的输出、取消转换与覆盖保护。本机安装 Typst 后可单独执行。

```powershell
cargo test --locked -- --ignored exports_local_markdown_through_all_builtin_templates conversion_rechecks_live_edits_and_cancellation_after_compilation
```

- **真实词典回归测试**（可选）：将 `PAPERSAIL_TEST_SUMATRA_DIR` 设为 Sumatra PDF Plus 的 `dict` 目录绝对路径后运行：

```powershell
cargo test --locked real_sumatra_english_and_chinese_dictionaries -- --ignored
```

## Windows 打包与更新源

日常构建运行 [build-release.ps1](../scripts/build-release.ps1)（构建前请先关闭正在运行中的 `dist\PaperSail\PaperSail.exe` 以免文件占用）。安装版与便携版共用项目根目录下的 `dist\`。

| 产物 | 构建入口与说明 |
| --- | --- |
| 便携版 | [打包脚本](../scripts/build-portable.ps1)运行 Release 构建，将 `PaperSail.exe`、`pdfium.dll`、`vcruntime140.dll`、`dictionaries\sumatra-text-v1.pack.gz`、`tools\mermaid.min.js.gz` 与 `licenses\` 整理到 `PaperSail/` 并输出 `PaperSail-windows-x64.zip`（支持 `-Offline`）。 |
| 安装版 | 先生成便携版，再运行[安装包脚本](../scripts/build-installer.ps1)，使用 Inno Setup 6.5+ 与 [Windows 安装配置](../packaging/windows/)生成 `PaperSail-windows-x64-setup.exe`。 |
| 增量更新源 | [更新清单脚本](../scripts/build-update-feed.ps1)（由 [UpdateFeedSigner.cs](../scripts/UpdateFeedSigner.cs) 负责清单签名）生成 `papersail.json`（含 `dictionaries/sumatra-text-v1.pack.gz`、`tools/mermaid.min.js.gz` 等）及兼容旧版清单与分块。支持 `-PruneUnusedBlocks` 清理孤立块，以及 `-SigningKeyBase64` 生成 `.sig` 清单签名（客户端可在编译期通过 `PAPERSAIL_UPDATE_PUBKEY` 注入对应 P-256 公钥）。推送 `v*.*.*` 标签时由[自动发布工作流](../.github/workflows/release.yml)构建并发布 Release 与 `updates` 分支，手动发布 Release 时也可触发[更新源工作流](../.github/workflows/update-feed.yml)。 |
| MSIX | [MSIX 脚本](../scripts/package-msix.ps1)使用 Windows SDK `MakeAppx` 将便携目录、`dictionaries\` 与 `tools\mermaid.min.js.gz` 打包为 MSIX 与 `.appinstaller`。 |

下载的 PDFium 位于 `vendor/pdfium/`，准备与验证过程可使用 `.build/`；Cargo 输出至 `target/`，更新源与 MSIX 默认输出至 `dist/update-site/` 与 `dist/msix/`，均已列入 [`.gitignore`](../.gitignore)。
