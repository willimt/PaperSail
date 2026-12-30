# <img src="assets/icons/PaperSail.png" width="36" alt="纸船图标" /> PaperSail [![v1.10.1](https://img.shields.io/badge/v1.10.1-276458?style=flat-square)](docs/releases/v1.10.1.md)

**简体中文** · [English](README.en.md)　 [使用手册](docs/guide.md) · [构建与测试](docs/README.md) · [全部版本](https://github.com/willimt/PaperSail/releases)

PaperSail 是一款原生桌面 PDF 阅读器。把表格固定在右侧，一边读正文，一边核对数据、查词和批注。也可以把 Markdown 排成 PDF。

**下载**　Windows [安装版](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64-setup.exe) / [便携版](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64.zip)　·　macOS [Apple Silicon](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-arm64.dmg) / [Intel](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-x64.dmg)　·　Linux [x64](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-linux-x64.tar.gz) / [ARM64](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-linux-arm64.tar.gz)

![中文版 PaperSail 实机界面，左侧是章节目录，中间是练习正文，右侧固定了共读记录表](docs/design/reference-reading.png)

## 用四页练习试读

1. 在欢迎页点击 **打开上手练习**。已有阅读记录时，按 `Ctrl+Shift+P` 搜索「上手练习」。也可以直接拖入自己的 PDF，或按 `Ctrl+O` 打开。
2. 在练习中按 `Ctrl+Shift+O`，输入「对照 记录表」，选中「共读记录表」后按 `Shift+Enter`。表格会留在右边，左边可以独立翻页。
3. 在左侧打开「核对答案」，选中结论，按 `Ctrl+Shift+H` 高亮。按 `Ctrl+S` 把批注保存到一份新 PDF。

悬停顶部图标可查看名称和当前快捷键。上面使用默认按键，macOS 上用 `Cmd` 代替 `Ctrl`，用 `Option` 代替 `Alt`。

| 练习 | 阅读 | 排版源文件 |
| --- | --- | --- |
| 简体中文 | [四页 PDF](docs/examples/PaperSail-Guide.pdf) | [Markdown](docs/examples/PaperSail-Guide.md) |
| English | [Four-page PDF](docs/examples/PaperSail-Guide.en.pdf) | [Markdown](docs/examples/PaperSail-Guide.en.md) |

从命令面板打开「练习源文件」，选择「现代技术文档」模板，就能试排同一份练习。应用按需创建本机副本，重新打开时保留你的修改。

## 阅读时常用的操作

| 想做什么 | 如何操作 |
| --- | --- |
| 继续上次阅读 | `Ctrl+K` 搜索文件名或路径。选中另一个已打开的 PDF，按 `Shift+Enter` 并排阅读两份文档。 |
| 找到一段原文 | `Ctrl+F` 搜当前文档，`Ctrl+Shift+F` 搜已打开的标签，`Alt+←` 返回跳转前的位置。 |
| 跳到某一页 | `Ctrl+G` 输入页码或 PDF 页码标签。按 `F12` 展开目录、书签、缩略图和批注。 |
| 处理一段引文 | 选中文字，`Ctrl+Shift+C` 合并断行，`Ctrl+Shift+D` 离线查词，`Alt+T` 调用已配置的翻译服务。 |
| 识别扫描件 | `Alt+S` 框选一块区域，复制图片、保存 PNG 或识别文字。拖动翻译浮窗标题栏可以露出原文。 |
| 调整工作区 | `Ctrl+,` 打开设置，切换深浅色、调节字体、编辑配色或重新绑定快捷键。 |

[对照阅读与标签](docs/guide.md#对照阅读与标签) · [批注与页面整理](docs/guide.md#批注与页面整理) · [截图与翻译](docs/guide.md#截图与翻译) · [Markdown 排版](docs/guide.md#markdown-排版)

## 安装与可选组件

| 平台 | 安装方式 |
| --- | --- |
| Windows 10 / 11 x64 | 运行安装程序，或完整解压 ZIP 后启动 `PaperSail.exe`。保留随包的运行库、词典与工具目录。 |
| macOS 13.0 及以上 | 按芯片选择 DMG，将 `PaperSail.app` 拖入「应用程序」。另提供 [Apple Silicon 归档](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-arm64.tar.gz) 和 [Intel 归档](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-x64.tar.gz)。 |
| Linux x64 / ARM64 | 解压后进入 `PaperSail` 目录，运行 `./papersail`。支持 X11 和 Wayland。本机 OCR 需安装 Tesseract 和对应语言包。 |

阅读 PDF 和预览内置模板无需 Typst。导出 PDF 时可以在转换窗口安装 Typst。渲染 Mermaid 图还需要本机的 Chrome、Edge、Brave 或 Chromium。

## 隐私与更新

PDF 阅读、查找、批注、词典和本机 OCR 都在电脑上完成。翻译会把选文或识别出的文字发往你配置的服务，AI 视觉识别会发送框选图片。检查更新、下载 Typst 和加载 Markdown 中的远程图片也会联网。可在「设置 → 更新与关于」关闭自动检查。[了解数据与网络访问](docs/guide.md#本机数据与网络访问)

PaperSail 由 **willimt** 开发维护，使用 Rust、GPUI 和 PDFium。发行包的 `licenses` 目录收录第三方许可。[词典来源](assets/dictionary/SumatraDict-NOTICE.txt) · [ECDICT](assets/dictionary/ECDICT-NOTICE.txt) · [Mermaid](assets/mermaid/MERMAID-NOTICE.txt)
