<div align="center">
  <img src="assets/icons/PaperSail.png" alt="PaperSail 图标" width="72" />
  <h1>PaperSail</h1>
  <p>面向 Windows x64 的原生 PDF 阅读器与 Markdown 排版工具，基于 Rust、GPUI 与 PDFium 构建。<br />在同一个窗口里查阅手册、对照图表、标注原文，也可以用 Typst 把 Markdown 排版成 PDF。</p>
  <p>
    <strong>简体中文</strong> ·
    <a href="README.en.md">English</a> ·
    <a href="#安装与下载">安装与下载</a> ·
    <a href="https://github.com/willimt/PaperSail/releases/latest">最新发行版</a> ·
    <a href="https://github.com/willimt/PaperSail/issues">反馈问题</a>
  </p>
</div>

---

[特性一览](#特性一览) · [安装与下载](#安装与下载) · [快捷键与鼠标操作](#快捷键与鼠标操作) · [设置、安全与增量更新](#设置安全与增量更新) · [从源码构建](#从源码构建) · [作者与第三方许可](#作者与第三方许可)

## 特性一览

### 阅读体验与多文档对照

![PaperSail 分栏参考页对照视图：左侧阅读第 2 页正文，右侧固定第 1 页图解与河道示意图，支持独立缩放与右侧滚动条拖拽](docs/design/reference-reading.png)

- **继续阅读**　欢迎页显示最近文档、所在文件夹和已记住的页码。按 `Ctrl+K` 搜索已打开的标签和最近文档，可以把文件夹名和文件名用空格隔开，区分同名文件。
- **定位章节**　按 `Ctrl+Shift+O`，或点击底栏的章节名，搜索内嵌目录中的标题。折叠的章节也能找到。按 `Enter` 跳转，按 `Alt+←` 返回跳转前的位置。
- **固定参考页**　选中章节搜索结果后按 `Shift+Enter`，或按住 `Shift` 点击结果，把章节固定到右侧。两侧可独立滚动和缩放。如果分栏会裁掉原本可见的主页面，阅读器会临时适宽。关闭参考页后恢复原比例，期间手动调整的缩放会保留。
- **阅读布局**　支持连续滚动、单页浏览、双页并排与双页含封面。可拖动进度条翻阅，或通过目录、书签、缩略图和文内链接定位。按 `Ctrl+Shift+P` 后直接输入页码，或输入 `125%` 这样的整数比例（25% 至 400%），再按 `Enter`。
- **优先级调度与高倍分块缓存**：PDF 工作线程按「可见页与交互 > 后台缩略图与全文搜索」三级优先级异步调度；高倍率缩放采用有界分块缓存按需渲染，保持低内存占用与流畅滚动。

### 文本选择、检索与离线查词

![PaperSail 柔圆角文本选区高亮与离线英汉词典原地查词浮窗](docs/design/offline-lookup.png)

- **自然统一的文本选区高亮**：同行字符与中英文标点保持统一行高与平滑无缝合并渲染，支持柔和圆角高亮显示。
- **全文查找**　选中可复制的短文本（最多 256 个字符），按 `Ctrl+F` 即可查找。搜索从当前阅读位置附近开始，扫到末尾后再查前面的页面。结果列表显示页码、同页序号和命中上下文。查找框内按 `↑` / `↓` 可逐项浏览。
- **区域截图**　框选后可导出高分辨率 PNG，或直接复制到剪贴板。
- **离线外文查词与自定义词表**：选中英文单词或短语按 `Ctrl+Shift+D`（或在「设置 → 词典与查词」开启双击查词）即可原地弹出释义。内置随包分发的 `dictionaries/sumatra-text-v1.pack.gz`（支持 `PAPERSAIL_DICTIONARY_PACK` 覆盖），并可导入优先命中的 UTF-8 TSV 个人/团队术语表。[词典来源说明](assets/dictionary/SumatraDict-NOTICE.txt)

### 批注编辑与文档工具

![PaperSail 深色 Zed 工作区：多标签阅读、左侧页面缩略图导航与右侧批注工具及签名面板|1000](docs/design/reader-workspace.png)

- **完整批注与自由排版文本框**：支持多色荧光高亮、下划线/删除线/波浪线、附注、手绘笔迹与几何图形；页内文本框支持独立选择字体与字号、预设色块与系统拾色器改色，以及左右拖拽边缘自由拉伸宽度与自动重排。
- **手写签名、加密解锁与修改保存**：支持在设置中预存 3 个手写签名位并一键插入页面；支持受密码保护 PDF 的解锁阅读，以及批注副本（`Ctrl+S`）与原文件写回保存。
- **页面整理与非阻塞系统打印**：内置页面旋转、删除、重排、合并等文档工具；打印对话框在独立系统线程打开，提交打印作业时不阻塞当前阅读窗口。

### Markdown 转 Typst / PDF 排版输出

![PaperSail 原生 Markdown 转 Typst / PDF 转换窗口：左侧支持多文件队列，右侧提供模板切换、YAML Frontmatter 元数据编辑、输出设置与 Typst 引擎状态检测](docs/design/markdown-converter.png)

将 UTF-8 编码的 `.md` 或 `.markdown` 文件拖入 PaperSail，或从欢迎页、文档工具、命令面板选择「从 Markdown 生成 PDF」。如果找不到 Typst，可在转换窗口点「自动下载 Typst」或手动选择已有的 `typst.exe`。

- **模板与元数据**　整个队列共用一套模板，可选三套内置模板或导入 `.typ`、`.zip`。标题、作者等按文件设置。只有点击「写回 Frontmatter」才会修改源文件的 YAML 文档头。
- **输出位置**　默认将 `report.md` 转为同目录下的 `report.pdf`，成功时会替换已有 PDF。要保留旧版，请另选输出目录。批量转换会检查文件重名冲突。如果目标 PDF 在 PaperSail 中有未保存的修改，转换器会停止覆盖。
- **批量与取消**　「转换当前」只处理选中的文件，「全部转换」按队列顺序逐个处理。按 `Esc` 请求取消当前任务并停止后续转换，已完成的 PDF 会保留。勾选「保留 .typ 与资源目录」后，即使取消或失败，已写入的 `.typ` 文件和 `.assets` 目录也会保留。
- **排查与重试**　在「日志与诊断」中查看出错文件及原因。修复后点「重试失败项」只会重跑失败的文件。已取消或尚未开始的文件可选中后单独转换。
- **排版与资源**　支持表格、脚注、提示框、章节链接和常用 LaTeX 公式。本地图片须放在源文件目录或其子目录中。远程图片会自动下载，失败时保留链接。Mermaid 使用本机 Edge 或 Chrome 离线渲染，渲染失败时保留代码块。

## 安装与下载

适用于 **64 位 Windows 10 / 11**，无需预先安装任何运行时环境。

| 获取方式 | 下载地址与说明 |
| --- | --- |
| 安装版（推荐） | [下载 `PaperSail-windows-x64-setup.exe`](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64-setup.exe)<br />支持自定义安装目录、开始菜单/桌面快捷方式与 Windows「已安装的应用」卸载，亦支持 `/VERYSILENT` 静默部署。 |
| 便携版 ZIP | [下载 `PaperSail-windows-x64.zip`](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64.zip)<br />完整解压后直接运行 `PaperSail.exe`（请保持同目录下的 `pdfium.dll`、`dictionaries\`、`tools\` 与 `licenses\` 完整）。 |

> 历史版本的完整变更日志与校验包可在 [GitHub Releases](https://github.com/willimt/PaperSail/releases) 查看。

## 快捷键与鼠标操作

可在 **设置（`Ctrl+,`）→ 快捷键** 中按功能名称或按键组合实时检索全部快捷键；常用操作如下：

| 操作 | 快捷键 / 鼠标 |
| --- | --- |
| 打开 PDF / 关闭标签 / 恢复刚关闭标签 | `Ctrl+O` / `Ctrl+W` 或中键点击标签 / `Ctrl+Shift+T` |
| 切换下一个 / 上一个标签页 | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| 搜索已打开的标签和最近文档 | `Ctrl+K` |
| 搜索目录 / 在参考页打开选中章节 | `Ctrl+Shift+O` / `Shift+Enter` |
| 全文查找 / 跳转到指定页 | `Ctrl+F` / `Ctrl+G` |
| 查找框内移到下一项 / 上一项 | `Enter` 或 `↓` / `Shift+Enter` 或 `↑` |
| 跳转历史后退 / 前进 | `Alt+←` / `Alt+→` 或 鼠标左侧后退 / 前进键 |
| 添加书签 / 查询选中词释义 | `Ctrl+D` / `Ctrl+Shift+D` |
| 连续滚动 / 单页 / 双页 / 双页含封面 | `Ctrl+1` / `Ctrl+2` / `Ctrl+3` / `Ctrl+4` |
| 专注模式 / 全屏阅读 / 导航侧栏 | `Ctrl+Shift+J` / `F11` / `F12` |
| 撤销 / 重做批注编辑 | `Ctrl+Z` / `Ctrl+Y` |
| 保存带批注副本 / 打印文档 | `Ctrl+S` / `Ctrl+P` |
| 打开命令面板 / 打开设置窗口 | `Ctrl+Shift+P` / `Ctrl+,` |

| Markdown 转换窗口 | 快捷键 |
| --- | --- |
| 添加文件 | `Ctrl+O` |
| 转换当前 / 全部转换 | `Ctrl+Enter` / `Ctrl+Shift+Enter` |
| 取消转换或 Typst 下载，空闲时关闭窗口 | `Esc` |
| 关闭窗口 | `Ctrl+W` |

## 设置、安全与增量更新

![PaperSail 原生设置窗口：提供外观、阅读、批注与手写签名、词典与查词、文件与隐私、快捷键及更新与关于七大分类](docs/design/native-settings-window.png)

按 `Ctrl+,` 打开原生设置窗口，支持**简体中文 / English**、**Zed / 雾蓝 / 暖墨 / 自定义配色**、跟随系统明暗模式以及 8–16 pt 任意系统字体。

- **全本地离线核心**：PDF 解析、渲染、搜索、批注编辑、查词与本地 Markdown/Mermaid 排版均在本机完成；仅在主动/定时检查更新、点击「自动下载 Typst」，或转换包含远程 `http(s)://` 图片链接的 Markdown 文档时才会按需发起网络请求。
- **可配置本机数据目录**：偏好设置、阅读位置、书签、签名与离线草稿默认存放在 `%LOCALAPPDATA%\PaperSail`（可通过 `PAPERSAIL_DATA_DIR` 覆盖），可在「设置 → 文件与隐私」一键打开。
- **批注草稿**　未保存的修改通过 Windows DPAPI 加密存放在本机。启动时会清理超过 90 天未修改的闲置草稿。如果导出目标有待恢复的草稿，请先打开该 PDF 处理草稿，或另选输出位置。若权限不足，请使用所有者密码重新打开。
- **增量更新、一键重启与任务栏一致启动**：
  - 安装版与便携版均支持应用内并发分块增量更新，所有分块校验 SHA-256（构建期注入 `PAPERSAIL_UPDATE_PUBKEY` 时进一步执行基于 Windows CNG 的 ECDSA P-256 清单验签）。
  - 更新就绪后可直接在设置界面点击 **「立即重启」**，待批注与进度安全落盘后自动切换至新版本。
  - 窗口声明统一的 Windows `AppUserModelID` 与根启动器重启动命令，无论从桌面、开始菜单还是任务栏固定快捷方式启动，都会自动引导至最新激活版本。

## 从源码构建

### 本地开发与测试

在 Windows x64 上安装 **Rust stable（MSVC 工具链）**、Visual Studio **使用 C++ 的桌面开发**工作负载以及 Windows SDK，然后在仓库根目录执行：

```powershell
.\scripts\get-pdfium.ps1
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
```

`get-pdfium.ps1` 会拉取固定版本的 PDFium 并校验 SHA-256 后写入 `vendor/pdfium/`。

### 打包发行产物

一键构建便携压缩包与 Windows 安装程序（安装程序需要 Inno Setup 6.5 或更高版本）：

```powershell
.\scripts\build-release.ps1
```

产物输出至 `%LOCALAPPDATA%\PaperSail\Releases\Current`（包含 `PaperSail\`、`PaperSail-windows-x64.zip` 与 `PaperSail-windows-x64-setup.exe`）；若本地已缓存 Cargo 依赖与 PDFium，可传入 `-Offline`。模块结构、CI 工作流及更新源签名说明详见 [仓库维护指南](docs/README.md) 与 [开发计划](docs/开发计划.md)。

## 作者与第三方许可

PaperSail 由 **willimt** 独立开发与维护（© 2026 willimt）。每个发行包内均附带完整的 `licenses\` 目录，说明 PDFium、Rust 依赖与词典数据的来源及授权（也可在「设置 → 更新与关于 → 查看许可」中打开）：

- [SumatraDict 来源说明](assets/dictionary/SumatraDict-NOTICE.txt)
- [ECDICT 许可说明](assets/dictionary/ECDICT-NOTICE.txt)
- [Mermaid 许可说明](assets/mermaid/MERMAID-NOTICE.txt)
