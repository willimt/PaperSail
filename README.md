<div align="center">
  <img src="assets/icons/PaperSail.png" alt="PaperSail 图标" width="84" />
  <h1>PaperSail</h1>
  <p><strong>阅读 PDF、对照资料、批注原文，也能将 Markdown 排版成 PDF。</strong></p>
  <p>适用于 Windows、macOS 和 Linux 的原生桌面应用，使用 Rust、GPUI 与 PDFium 构建。</p>
  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-0078D4?style=flat-square" alt="Platform: Windows · macOS · Linux" />
    <img src="https://img.shields.io/badge/Built%20with-Rust%20%2B%20GPUI%20%2B%20PDFium-1D4ED8?style=flat-square" alt="Built with Rust + GPUI + PDFium" />
    <img src="https://img.shields.io/badge/Portable%20ZIP-~28%20MB-059669?style=flat-square" alt="Portable ZIP ~28 MB" />
    <img src="https://img.shields.io/badge/Privacy-Offline%20First%20%2B%20Native%20Encryption-6D28D9?style=flat-square" alt="Privacy: Offline First + Native Encryption" />
    <img src="https://img.shields.io/badge/Version-v1.9.3-334155?style=flat-square" alt="Version v1.9.3" />
  </p>
  <p>
    <strong>简体中文</strong> ·
    <a href="README.en.md">English</a> ·
    <a href="#一为什么选择-papersail核心优势">核心优势</a> ·
    <a href="#二核心功能详解">功能详解</a> ·
    <a href="#三安装与下载">安装与下载</a> ·
    <a href="#四设置中心与快捷键指南">设置与快捷键</a> ·
    <a href="#五隐私安全与增量更新">隐私与更新</a> ·
    <a href="#六项目结构与从源码构建">源码构建</a>
  </p>
</div>

![PaperSail 欢迎页展示最近文档、阅读页码和快速打开入口](docs/design/welcome.png)

**从这里开始**　拖入 PDF 或按 `Ctrl+O` 打开。按 `Ctrl+K` 查找最近文档，按 `Ctrl+Shift+O` 搜索章节，选中章节后按 `Shift+Enter` 把它固定在右侧。macOS 上用 `Cmd` 代替 `Ctrl`。

**先试一份样例**　首次使用时，点击欢迎页的「打开上手练习」。在这份[四页 PDF](docs/examples/PaperSail-Guide.pdf) 中把表格固定在右侧，在左侧查答案、做批注。以后按 `Ctrl+Shift+P` 搜索「上手练习」可再次打开，搜索「练习源文件」可用[配套 Markdown](docs/examples/PaperSail-Guide.md) 试排其他模板。示例按需保存在本机，重新打开会保留你的修改。

---

## 一、为什么选择 PaperSail？（核心优势）

读论文时，可以把图表固定在右侧，继续在左侧读正文。核对两份手册时，可以让两个文档从对应章节开始同步滚动。整理完笔记后，把 Markdown 文件拖入窗口，选择模板即可生成 PDF。

1. **优先渲染当前正在阅读的页面**
   - GPUI 用 GPU 绘制窗口，PDFium 负责解析和渲染文档。顶部工具栏只显示图标，悬停可查看功能名称和已设置的快捷键。支持浅色、深色和自定义主题。
   - Windows 便携包约 **28 MB**，macOS / Linux 同样开箱即用；PDF 工作线程采用 **P0（可见页与实时交互）> P1（缩略图与目录锚点）> P2（全文搜索与批注扫描）** 三级优先级调度，高倍率缩放自动切换有界分块缓存。
   - **Release 性能目标**为10 MB 百页文本 PDF 首屏清晰渲染 `P95 ≤ 1.5 s`、预取滚动帧间隔 `P95 ≤ 20 ms`、300 页文本样本进程专用内存 `≤ 350 MiB`。

2. **专为论文与技术手册设计的对照研读工作区**
   - **多文档阅读**　将两版手册并排打开，对齐同一段后开启同步滚动。按 `Ctrl+Shift+F` 查找所有打开的 PDF，用可折叠的彩色标签组收纳同一项目的资料。
   - **长文阅读**　按纸面页码定位章节，悬停预览文内链接，自动裁剪白边。选中文本后按 `Ctrl+Shift+C`，复制时修复换行和常见英文断词。
   - **固定参考页独立分栏**：可将任意目录项、文内链接或查找命中固定到分栏一侧，两侧独立缩放与滚动；核对图 1、公式附录或引脚定义时无需反复来回翻页。
   - **四合一导航侧栏与会话全恢复**：集目录（支持同页多章节精确锚点高亮）、个人书签、页面缩略图与全文档批注列表于一栏；支持鼠标前进/后退侧键跳转历史，重启或 `Ctrl+Shift+T`（macOS 为 `Cmd+Shift+T`）恢复标签时连同页内位置、缩放与参考页一并还原。

3. **离线词典 × AI 流式翻译 × 双引擎截图 OCR 闭环**
   - **毫秒级离线查词**：随包内置 `SumatraDict` 压缩词包与有序二分索引（`P95 ≤ 100 ms`），支持词形还原、音标显示及优先命中的自定义 UTF-8 TSV 术语表。
   - **AI 划词翻译与透明框选 OCR**：兼容 OpenAI / DeepSeek / OpenRouter / 本地 Ollama 流式翻译，智能合并 PDF 断行与连字符；`Alt+S` 外部压暗、内部 100% 透明清晰框选支持 **三端原生本地离线 OCR**（Windows WinRT / macOS Apple Vision / Linux Tesseract CLI）与 **AI 视觉多模态模型** 双引擎一键切换重试（专攻公式、表格与图表）。
   - **直通原文档附注**：识别与译文结果可直接编辑润色、对照原文，并**一键存为对应页 PDF 附注**（支持 `Ctrl+Z` / `Cmd+Z` 撤销与原子写回原文档）。

4. **可逆原文档批注、自由文本框与页面整理工具**
   - 覆盖 6 色文字标记（高亮/下划线/波浪线/删除线）、矢量画笔、矩形/椭圆/箭头、页内便签，以及**可自由选择系统字体字号、内置跨平台原生颜色选择器改色、拖拽左右边缘自由拉宽自动重排的页内文本框**。
   - 支持 3 槽位预存手写签名、导入 PNG/JPEG 图片签名、保留既有 PDF 表单值、另存批注副本与原文件原子写回，并内置页面重排、旋转、合并、逐页拆分与非阻塞系统打印（Windows 原生打印、macOS Cocoa 打印、Linux XDG Desktop Portal / `lp`）。

5. **内置 Markdown → Typst / PDF 出版级排版工作台**
   - 支持拖入批量转换、六套中英双语专业模板与自定义 `.typ`/`.zip` 模板库（防 Zip Slip 校验与 `--font-path` 字体注入）、YAML Frontmatter 可视化无损写回、离线 Mermaid `2x`/`3x` 高清渲染、并发远程图片缓存与页内章节锚点跳转，三端均可自动下载并按 SHA-256 校验 Typst 官方发行包。
   - 转换完成后自动打开或**保留当前页码与缩放原地无感刷新**目标 PDF 标签（存在未保存批注时自动拦截保护），形成「写 Markdown → 导出专业 PDF → 原地审阅批注」的完整闭环。

6. **离线优先、本机安全加密与可验证增量更新**
   - 核心阅读、搜索、批注、签名、离线查词、本地 OCR 与本地排版 **100% 离线执行、零遥测**。
   - 未保存批注草稿与 AI API 密钥在 Windows 下通过 **Windows DPAPI** 加密保存，在 macOS 与 Linux 下通过 **`ChaCha20-Poly1305`（Keychain / Secret Service / `0600` 本机主密钥）** 加密保存，绝不明文落盘。
   - 支持并发分块增量更新、SHA-256 校验、跨平台 `ring` `ECDSA P-256` 清单验签，以及 40+ 快捷键可视化录制改键（macOS 自动适配 `Cmd` 修饰键）。

### 核心能力与性能目标速览

| 维度 | PaperSail 设计方案 | 关键指标 / 特性细节 |
| --- | --- | --- |
| **渲染与界面架构** | Rust + GPUI 0.2.2 + PDFium + `lopdf` + `lyon` | 三端原生 GPU 加速，无 WebView；内嵌 SVG 矢量图标；4 种布局 + 禅模式 + 主题/拾色器 |
| **响应与资源目标** | 三级优先级异步队列 + 有界分块缓存 | Windows 便携包 `~28 MB` · 首屏 `P95 ≤ 1.5 s` · 滚动帧间隔 `P95 ≤ 20 ms` · 300 页内存 `≤ 350 MiB` |
| **对照与高效导航** | 固定参考页分栏 + 四合一侧栏 + 历史栈 | 两侧独立缩放滚动；支持同页多章节锚点、鼠标 X1/X2 侧键往返、标签/位置会话全恢复 |
| **查词、AI 与 OCR** | `SumatraDict` + OpenAI 兼容 + 本地 OCR / 视觉 | 查词 `P95 ≤ 100 ms`；WinRT / Apple Vision / Tesseract 三端离线 OCR；双引擎一键重试 |
| **批注与文档工具** | 矢量墨迹/图形 + 自重排文本框 + 签名 + `lopdf` | 6 色标记、3 槽位手写/图片签名、表单兼容、重排/旋转/合并/逐页拆分、三端原生打印 |
| **Markdown 出版** | `comrak` AST + 离线 Mermaid CDP + `Typst` | 无损 Frontmatter 写回、`2x`/`3x` Mermaid、三端自动拉取 Typst、原地无感热刷新 |
| **安全与更新机制** | 离线优先 + DPAPI / Keychain / Secret Service + `ring` | 草稿 90 天自动清理、API Key 独立加密、SHA-256 / `ECDSA P-256` 验签、设置页一键热重启 |

![PaperSail 原生系统架构与三级优先级调度](docs/design/architecture-overview.svg)

---

## 二、核心功能详解

### 2.1 多标签阅读、智能导航与分栏参考页对照

![PaperSail 分栏参考页对照视图：左侧阅读正文，右侧固定参考页并支持独立缩放与滚动条拖拽](docs/design/reference-reading.png)

#### 拖动标签调整顺序

按住标签左右拖动，看到竖线后松开，标签就会插入该位置。拖到空白处或最右侧临时出现的「末尾」即可移到最后。标签太多时，按住标签停在左右箭头上，可以翻到隐藏的标签。按 `Esc` 取消拖动。

拖到组内标签的左半边或右半边，插入线会显示组的颜色。松开即可加入该组并指定位置。拖到组名左边缘可以放在整组前面，拖到普通标签旁可以移出原组。

用 `Ctrl+Shift+PageUp` / `Ctrl+Shift+PageDown` 向左或向右移动当前标签。组内标签只在组内移动，普通标签会一次跨过整个相邻组。调整顺序时当前文档和分栏保持不变。开启启动时恢复标签后，重启会保留新顺序。

点击标签栏右侧的「所有标签页」可查看完整列表，包括折叠组中的文件。用 `↑` / `↓` 逐项选择，`PageUp` / `PageDown` 快速移动，`Enter` 打开选中的标签。折叠组上的小圆点表示组内有未保存的批注。

#### 对照阅读两份 PDF

打开两份文件，把另一份文档的标签拖到阅读区，或右键选择 **「在右侧分栏阅读」**。两侧可以独立滚动、翻页和缩放。点击右栏的缩放百分比可恢复 100%。拖动中间分隔线可调宽，双击可均分。需要选字或批注右侧文档时，点击「交换左右文档」把它移到主栏。

把第三份文档的标签拖到阅读区可以替换右栏，并保留主栏的缩放和分栏宽度。直接点击其他标签会结束分栏。关闭分栏后两份文档仍会打开，原来固定的参考页也会恢复。

核对不同版本的手册时，先把两边滚到对应段落，再点右栏的 **「同步滚动」**。例如左边第 5 页对应右边第 8 页，向后翻一页就会看到第 6 页和第 9 页。同步会保留开启时的页差和页内相对位置。遇到增删章节，关掉同步，重新对齐再开启即可。

#### 在多份手册之间查找和切换

- **跨标签全文查找**　按 `Ctrl+Shift+F`，输入关键词或沿用选中的文字。结果按文件分组，显示目录路径、页码和上下文，同页有多处匹配时会显示序号。用 `↑` / `↓` 浏览，`Ctrl+↑` / `Ctrl+↓` 切换文档，`Enter` 跳转。按 `Tab` 移到「区分大小写」或「整词匹配」，按空格切换。按 `Esc` 返回原处。查找依赖已解锁 PDF 的文字层，5,000 条结果额度在各标签间分配。数量带 `+` 时可缩小查询范围，或在目标文档里按 `Ctrl+F` 继续查找。
- **标签组**　右键标签，选择「管理标签组…」，输入名称并选色。把其他标签拖到组名上就能加入。点击组名可折叠或展开，右键可改名、换色、解散或关闭整组。整组关闭后按 `Ctrl+Shift+T` 一次恢复。开启启动时恢复标签后，重启会保留分组和折叠状态。
- **继续阅读**　欢迎页显示最近打开的文件，点右侧文件夹图标可定位原件。启用「记住阅读位置」后，首页和快速打开列表会显示上次阅读的页码和进度。可在「设置 → 文件与隐私」中单独移除一条记录。PDF 和书签会保留，已打开的标签仍可续读。重新打开文件或恢复已关闭的标签会把它加回列表。
- **快速打开**　`Ctrl+K` 按文件名或路径搜索已打开的标签和最近文档，也可直接粘贴从 Windows 复制的带引号路径。选中另一份已加载的 PDF，按 `Enter` 切换，按 `Shift+Enter` 在右侧分栏阅读。
- **搜索目录**　`Ctrl+Shift+O` 搜索当前 PDF 的章节，折叠的条目也能找到。输入「第三章 小结」能从多个同名小结中定位目标。按 `Shift+Enter` 可将章节固定到同一份 PDF 的参考页。

#### 按印刷页码阅读

- 按 `Ctrl+G`，直接输入数字跳到 PDF 中的实际页序。可输入 `iv`、`A-12` 等内嵌标签，或用 `@1` 跳到印刷第 1 页。没有内嵌标签时，先翻到一个已知页，选「校准页码」并填入纸面页码。校准值随本机阅读记录保存，重置后恢复 PDF 自带标签。按 `Tab` 可切换输入模式，也可以直接输入 `=1` 把当前页校准为印刷第 1 页，输入 `=` 重置。
- 鼠标停在文内链接上可预览目标位置，移开后继续阅读。预览只处理文档内部跳转，不请求外部网址。
- 在「阅读模式」菜单或命令面板中开启 **「自动裁剪白边」**。阅读器会按正文范围适宽并保留少量边距，绘图、放置便签等操作会暂时显示整张纸。裁边只影响阅读视图，原文件和打印范围保持不变。

#### 布局与导航

- **多标签工作区与四种阅读布局**：
  - 顶部标签栏支持多文档并行阅读、拖拽/右键管理（关闭其他、关闭右侧、复制路径、在资源管理器中显示），以及 `Ctrl+Shift+T` 恢复刚关闭的标签。
  - 提供 **连续滚动（`Ctrl+1`）**、**单页浏览（`Ctrl+2`，支持 `Wheel` 翻页与 `Alt+Wheel` 放大后页内滚动）**、**双页并排（`Ctrl+3`）** 与 **双页并排 · 单独显示封面（`Ctrl+4`）** 四种布局，配合 **全屏（`F11`）** 与隐藏所有工具条的 **禅模式（`Ctrl+Shift+J`）**。
- **固定参考页对照视图**：
  - 在**目录大纲项、文内内部链接或查找结果**上右键选择「在参考页打开」，或通过工具栏 / 命令面板将当前页固定至右侧分栏。
  - 两侧可独立缩放和滚动。放大参考页后，按住页面拖动或使用横向和纵向滚动条查看细节。启用「记住阅读位置」后，重新打开 PDF 会恢复固定的参考页、缩放、位置与分栏比例。取消固定后再打开，正文会独占阅读区。
- **四合一可调宽导航侧栏（`F12`）**：
  - 拖拽侧栏右边缘自由调整宽度（216 px 至自适应上限）并自动记忆：
    1. **目录**　可一键展开或折叠全部章节。跨章跳转时，目录跟到当前小节或其折叠的上级。手动滚动目录查看其他章节时，正文位置保持不变。
    2. **书签**：支持添加、右键重命名与定位个人阅读书签。
    3. **页面缩略图**：按 P1 中优先级后台渲染全文档缩略图网格，点击即跳。
    4. **批注列表**：汇总全文档标记、便签与图文批注，支持按类别筛选、悬浮查看完整预览并导出纯文本摘要。
- **平滑进度条、导航历史与命令面板**：
  - 阅读区右侧提供可拖拽的垂直进度条实时映射阅读进度；支持 `Alt+←` / `Alt+→` 或**鼠标左侧前进/后退侧键**在跳转历史间往返。
  - 按 `Ctrl+Shift+P` 呼出命令面板，可模糊检索全部命令，也可直接输入页码数字按 `Enter` 直达目标页。
- **小字增强与高倍分块渲染**：
  - 「设置 → 阅读」支持开启「增强文字对比度」，针对细笔画与扫描件小字提升锐度与可读性；高倍缩放（最高 `400%`）或超长图幅自动切换有界分块缓存，兼顾清晰度与内存可控。

---

### 2.2 文本选择、精确全文检索与离线查词

![PaperSail 柔圆角文本选区高亮与离线英汉词典原地查词浮窗](docs/design/offline-lookup.png)

**智能复制**　按 `Ctrl+Shift+C` 合并段内换行、整理多余空格和英文断词，例如跨行的 `inter-` 和 `national` 会拼回 `international`。复制代码、表格或型号时可用 `Ctrl+C` 保留原始换行。两种操作都在本机完成，并遵循 PDF 的复制权限。

- **柔圆角统一行高选区与划词快捷条**：
  - 同行文字与中英文标点自动对齐行高并合并为平滑连续的柔圆角选区，避免传统阅读器逐字块高低参差的割裂感。
  - 拖选文本后可按偏好自动弹出轻量划词浮条，一键触发 **AI 翻译**、**复制文本**、**高亮** 或 **查词**。
- **精确全文检索与上下文预览（`Ctrl+F`）**：
  - 支持「区分大小写」与「整词匹配」开关，实时在页面叠加高亮全部命中项（当前命中橙色、其余命中浅黄色）。
  - 可展开左侧搜索结果栏查看每处命中的前后文语境，支持 `F3` / `Shift+F3` 跳转上下项，或右键命中项直接在参考页打开。
- **内置 SumatraDict 离线英汉查词与自定义术语表**：
  - 选中英文单词或短语后按 `Ctrl+Shift+D`、右键「查词」，或在「设置 → 词典与查词」开启**双击英文单词自动查词**，即可在原文旁原地弹出释义卡片。
  - 随包内置 `dictionaries/sumatra-text-v1.pack.gz`（支持通过 `PAPERSAIL_DICTIONARY_PACK` 环境变量覆盖），采用紧凑有序索引执行二分查找，支持**英文词形原形回查**（如复数/过去式/分词还原）与音标展示。
  - 支持在设置中导入个人或团队 **UTF-8 TSV 词表**（每行格式：`英文词条<Tab>中文释义[<Tab>音标]`），查询时**优先命中自定义词表**。[词典来源与许可说明](assets/dictionary/SumatraDict-NOTICE.txt)

---

### 2.3 AI 划词翻译与双引擎区域截图 OCR

![PaperSail AI 划词翻译与双引擎区域截图 OCR 闭环流程](docs/design/ai-ocr-workflow.svg)

PaperSail 将「文本划词翻译」与「扫描件 / 公式 / 图表区域识别」深度整合进同一套阅读工作流，无需切出窗口即可完成「选区 → 识别/翻译 → 润色 → 落盘为 PDF 附注」全闭环：

  - **OpenAI 兼容多服务商接入与本地私钥加密**：
    - 在「设置（`Ctrl+,` / macOS `Cmd+,`）→ AI 与翻译」内置 **OpenAI**、**DeepSeek**、**OpenRouter** 与 **Ollama（本地 `http://127.0.0.1:11434/v1`，免密钥）** 一键预设，亦支持任意 OpenAI 兼容中转/私有化端点与「测试连接」延迟检测。
    - API 密钥单独加密存储在 `ai-secret.bin`（Windows 使用 **DPAPI**，macOS/Linux 使用 **Keychain / Secret Service / `0600` 密钥文件派生的 `ChaCha20-Poly1305`**），不会以明文形式写入 `preferences.json`。
- **流式划词翻译（`Alt+T` / 划词浮条 / 右键菜单）**：
  - 发送前自动清洗 PDF 换行断词与连字符连接，保留专业术语与列表结构；支持「自动互译（中文段落译英文、其余译简体中文）」「简体中文」「English」及自定义系统提示词。
  - 支持流式实时输出、随时取消、强制重译，以及会话内 **32 条 LRU 翻译缓存**命中即出。
- **透明框选截图与双引擎 OCR（`Alt+S`）**：
  - 启动区域截图后，仅压暗选区外部遮罩，**选区内部保持 100% 透明清晰视野**，方便精确对齐公式角标与表格边线。
  - 支持切换 `150 DPI` / `300 DPI` 直接复制图片到剪贴板或保存高分辨率 PNG，也可在悬浮条直接触发 **「识别文字」** 或 **「截图翻译」**（自动采用 240–300 DPI 锐利渲染并限制最长边 `2048 px`）：
    - **本机离线 OCR（默认）**：Windows 调用系统 WinRT `OcrEngine`、macOS 调用原生 **Apple Vision（`VNRecognizeTextRequest`）**、Linux 调用本机 **`tesseract` CLI**，均**纯离线识字**并内置 CJK 字符间多余空格智能清洗算法（保留英文单词间空格），支持在设置中选择系统语言包。
    - **AI 视觉多模态模型**：将高清截图直接提交至支持 `image_url` 的视觉模型（可在设置中单独填写 `视觉模型名称`，留空则复用主模型），专攻**数学公式、复杂双栏表格、架构图与手写扫描件**。
  - **单次截图双引擎一键切换**：若本地 OCR 遇到公式乱码或漏字，无需重新框选，直接点击结果面板顶部的引擎徽章即可切换至 AI 视觉模型重跑同一选区。
- **浮窗 / 停靠对照栏与一键存为 PDF 附注**：
  - 按住划词翻译、截图翻译或 OCR 结果浮窗的标题栏拖动，把它移到不挡正文的位置。拖动时按 `Esc` 可回到原位。重试或切换语言会保留你移动后的位置。
  - 点击图钉，停靠到**右侧可调宽对照侧栏（260–560 px）**。取消固定可切回浮窗。支持展开原文或截图、直接编辑结果，在侧栏中可回看最近 10 条记录。
  - 点击 **「存为附注」** 即可将最终文本精确锚定为当前 PDF 页面的原生批注便签，支持 `Ctrl+Z` 撤销并与文档一起保存写回。

---

### 2.4 完整批注、手写签名与文档整理工具

![PaperSail 深色 Zed 工作区：多标签阅读、左侧页面缩略图导航与右侧批注工具及签名面板](docs/design/reader-workspace.png)

- **文本标记与多色编辑**：
  - 支持 **高亮、下划线、波浪线、删除线** 四种文字标记与 **6 种预设颜色**（黄、绿、粉等默认与黄/绿/蓝/紫/红/深灰选区调色板）；点击已有标记可随时更换颜色或按 `Delete` 移除。
- **矢量绘图与自由排版文本框**：
  - 批注工具面板提供 **画笔（自由墨迹）、矩形、椭圆、箭头**，支持墨黑、朱红、靛蓝、松绿 4 色笔触与细线（`1.4 pt`）/ 粗线（`2.8 pt`）线宽切换。
  - 支持插入 **页内便签（`Ctrl+Shift+N`）** 与 **自由文本框**：文本框支持独立设置字体与字号、内置跨平台颜色选择器（24 色板 + `#RRGGBB` + R/G/B 微调），以及**拖拽左右边缘自由拉伸宽度并自动重排换行**，提交时持久化为兼容标准 PDF 阅读器的图形与文本标注。
- **手写签名与图片签名**：
  - 内置手写签名画板，可在「设置 → 批注与手写签名」中预存 **3 个常用手写签名槽位**，审阅文档时一键调用并放置到页面任意位置；同时支持导入透明或白底 PNG / JPEG 图片作为签章。
- **批注列表、摘要导出与可逆双轨保存**：
  - 支持全局 `Ctrl+Z` / `Ctrl+Y` 多步撤销重做；在侧栏「批注」标签可按「全部 / 标记 / 便签 / 图文」筛选全部批注并导出为纯文本摘要。
  - 保存时完整保留 PDF 原有交互式表单值；支持 **`Ctrl+S` 另存批注副本**，也支持通过命令面板「保存到原文件…」执行临时文件原子替换写回原文档（并发防冲突、外部修改检测与密码加密 PDF 解锁）。
- **文档整理与非阻塞系统打印**：
  - 点击顶部工具栏的扳手图标，打开「文档工具」后可执行：
    - **文档属性**：查看标题、作者、页数、PDF 版本、安全权限等元信息并一键复制文件路径。
    - **整理页面**：按自定义页序规则（如 `3,1-2,6-4`）重排或剔除页面、执行 `0° / 90° / 180° / 270°` 顺时针旋转、追加合并多个 PDF，以及将文档**逐页拆分为独立 PDF** 到指定目录。
    - **非阻塞打印（`Ctrl+P` / macOS `Cmd+P`）**：支持选择「适合纸张 / 原始尺寸」与「是否打印批注」，Windows 打开系统打印对话框、macOS 调起原生 Cocoa 打印面板、Linux 通过 XDG Desktop Portal 打印（缺失时回退至 `lp`），均不卡顿当前阅读窗口。

---

### 2.5 Markdown → Typst / PDF 出版级排版工作台

![PaperSail 排版工作台展示三份文档的队列、六套模板的样页、当前文档的元数据和纸张设置](docs/design/markdown-converter.png)

PaperSail 不止是阅读器，还内置了一套完整的原生 **Markdown → Typst / PDF** 批量排版出版流水线：

![Markdown 到 Typst / PDF 出版级排版流水线](docs/design/md2typst-pipeline.svg)

- **四入口呼出与批量队列转换**：
  - 直接将 `.md` / `.markdown` 文件拖入主窗口，或从欢迎页、文档工具面板与命令面板（`Ctrl+Shift+P`）打开独立转换窗口。
  - 左侧支持多文件队列，自动统计每篇文档包含的 Mermaid 图表数与图片数，支持单份或全部批量转换，并在底部与「日志与诊断」标签页实时展示耗时与诊断输出。
- **内置六套双语模板与自定义模板库**：
  - 在「排版与元数据」中选择样页，悬停可放大预览。加入文件后，点击「更换模板」可调整整个队列的版式。样页来自内置示例，查看时无需安装 Typst。六套模板均支持中英文自适应与封面、目录和标题层级自动配置。

| 模板 ID | 中文名称 | 英文名称 | 适用场景 |
| --- | --- | --- | --- |
| `formal-spec` | **正式规格书 / 手册** | Formal Spec / Manual | 架构设计说明书、产品规格书、技术白皮书与正式交付手册 |
| `tech-doc` | **现代技术文档** | Modern Tech Doc | API 文档、开发指南、工程笔记与带丰富代码块的技术资料 |
| `brief-report` | **简洁汇报 / 纪要** | Brief Report / Minutes | 周报、项目评审纪要、轻量总结与单页快速汇报 |
| `ink-essay` | **墨韵随笔** | Ink Essays | 水墨山湖与朱砂点缀、居中章题与疏朗衬线正文，适合散文与长篇阅读 |
| `research-paper` | **学术论文** | Research Paper | 酒红色刊头、分级编号与三线表，适合学术论文与研究报告 |
| `field-notes` | **自然手记** | Field Notes | 草木插画封面、苔绿章题与轻盈无衬线正文，适合观察记录、旅行日记与读书笔记 |

  - 支持在「模板管理」标签导入单文件 `.typ` 或 `.zip` 模板包（内置 Zip Slip 与路径穿越安全校验，并向 Typst 自动注入 `--font-path` 加载模板自带字体）、复制预设模板二次定制、导出 `.zip` 分享，以及免 `$body$` 占位符的通用 Typst 模板兼容模式。
- **YAML Frontmatter 可视化编辑与无损写回**
  - 页边距可填 1 至 4 个带单位的长度。比如 `2cm 24mm` 表示上下 2 厘米、左右 24 毫米，留空沿用模板。若有输入错误，转换或写回前会定位到对应文件的页边距。
  - 自动解析 YAML 文档头与首个一级标题生成封面、目录深度（1–4 级）、副标题、作者与日期；支持将窗口内修改的参数**无损写回 Markdown Frontmatter**，精确保留 `tags` 多行列表、嵌套字段、YAML 注释与原始 `CRLF/LF` 换行风格。
- **富文本语法、离线 Mermaid 与全场景图片还原**：
  - **离线 Mermaid 渲染**：随包内置 `tools/mermaid.min.js.gz`，批量转换中复用单实例无头 Edge / Chrome（CDP）按 `2x` / `3x` 超清分辨率截图，以固定宽高比适配版心，支持超时保护、随时取消或无浏览器时安全退回代码块。
  - **复杂排版元素**：支持 CJK 自适应列宽三线表/斑马纹长表格（自动跨页续排不截断）、任务清单、脚注、GFM Callout 提示框（`NOTE`/`TIP`/`IMPORTANT`/`WARNING`/`CAUTION`）及常见 LaTeX 数学公式映射。
  - **全路径图片管道**：统一支持相对路径、`file:///` 本地图片、内嵌 `data:image/`（Base64 位图与 SVG）以及远程 `http(s)://` 图片（Windows 经由 WinHTTP、macOS/Linux 经由 `ureq` + `rustls` 并发下载，按文件魔数校验格式并基于 URL 哈希缓存复用，失败时安全降级为可点击链接）；自动将段落内大图提升为居中防截断块避免两端对齐拉伸文字，同时兼容 Obsidian `![[...]]` / `|宽度` 写法。
  - **页内章节锚点跳转**：自动为所有标题生成 `<md-h-N>` 标签，使 `[章节名](#流程图)`（反引号内示例语法）、URL 编码锚点及同名 `-1`/`-2` 锚点导出 PDF 后点击即可直达对应章节；无效站内相对路径安全降级为普通文本。
- **轻量 Typst 引擎发现、一键下载与原地无感刷新**：
  - 主发行包不捆绑 `typst` 以保持体积极简，转换窗口按「环境变量 `PAPERSAIL_TYPST_BIN` / 手动指定 → 便携 `tools` 目录 → 本机用户数据 `tools` 目录 → 系统 `PATH`」自动探测，缺失时可在窗口内一键下载三端对应的 Typst 官方发行包并校验 SHA-256。
  - 导出完成后可自动在 PaperSail 打开，若目标 PDF 已在标签页打开则**保留当前页码与缩放原地刷新**（若该标签页存在未保存批注会自动拦截防止覆盖）。

**批量转换**　整个队列共用模板，转换前请确认输出目录。成功时会替换同名 PDF，遇到输出重名冲突、未保存的修改或待恢复草稿会阻止覆盖。按 `Esc` 可取消队列，已经完成的文件会保留。修复错误后可在日志中「重试失败项」。

---

## 三、安装与下载

### 系统要求
- **Windows**：64 位 **Windows 10 / 11**（`x64`），零前置运行时依赖。
- **macOS**：**macOS 12 Monterey 及以上**（提供 Apple Silicon `arm64` 与 Intel `x64` 构建），内嵌 `libpdfium.dylib` 与 Apple Vision 本地 OCR。
- **Linux**：**64 位 Linux（`x64` / `arm64`，支持 X11 与 Wayland）**；核心功能开箱即用，如需在 Linux 启用本地离线 OCR 可安装 `tesseract-ocr` 及对应语言包（如 `tesseract-ocr-chi-sim`、`tesseract-ocr-eng`）。
- **按需扩展依赖**：仅在启用 Markdown → Typst/PDF 转换或 Mermaid 渲染时按需使用 `typst`（支持应用内一键下载）与本机 Chrome / Edge / Brave / Chromium 浏览器。

### 下载方式

| 平台 | 发行包 | 下载地址与适用场景 |
| --- | --- | --- |
| **Windows x64** | **安装版 EXE（推荐）** | [**下载 `PaperSail-windows-x64-setup.exe`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64-setup.exe)<br />提供图形化向导，支持自定义安装目录、开始菜单/桌面快捷方式、系统规范卸载及 `/VERYSILENT` 静默部署。 |
| **Windows x64** | **便携版 ZIP（~28 MB）** | [**下载 `PaperSail-windows-x64.zip`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64.zip)<br />免安装解压即用，运行 `PaperSail.exe`（请保持同目录下 `pdfium.dll`、`vcruntime140.dll`、`dictionaries\`、`tools\`、`licenses\` 完整）。 |
| **macOS Apple Silicon** | **DMG 镜像 / `.tar.gz`** | [**下载 `PaperSail-macos-arm64.dmg`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-arm64.dmg) · [**`.tar.gz`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-arm64.tar.gz)<br />打开 DMG 将 `PaperSail.app` 拖入「应用程序」（若首次打开遇未公证提示，可在右键打开或系统隐私设置中放行）。 |
| **macOS Intel** | **DMG 镜像 / `.tar.gz`** | [**下载 `PaperSail-macos-x64.dmg`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-x64.dmg) · [**`.tar.gz`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-x64.tar.gz)<br />适用于 Intel Mac 的 `PaperSail.app` 安装镜像与归档包。 |
| **Linux x64 / arm64** | **便携归档 `.tar.gz`** | [**下载 `PaperSail-linux-x64.tar.gz`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-linux-x64.tar.gz) · [**`PaperSail-linux-arm64.tar.gz`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-linux-arm64.tar.gz)<br />解压后运行 `./papersail`（保持同目录 `libpdfium.so`、`dictionaries/`、`tools/`、`licenses/` 完整；内含 `papersail.desktop` 与图标）。 |

> 历史版本的完整变更日志与校验包可在 [GitHub Releases](https://github.com/willimt/PaperSail/releases) 查看；可在「设置 → 文件与隐私」注册默认 PDF 应用（Windows 打开默认应用设置、macOS 提供 Finder 指引、Linux 自动写入桌面入口并调用 `xdg-mime`）。

### 高级环境变量配置（可选）

| 环境变量 | 作用说明 |
| --- | --- |
| `PAPERSAIL_DATA_DIR` | 覆盖本机用户数据目录（默认：Windows `%LOCALAPPDATA%\PaperSail`、macOS `~/Library/Application Support/PaperSail`、Linux `$XDG_DATA_HOME/PaperSail` 或 `~/.local/share/PaperSail`，须为绝对路径） |
| `PAPERSAIL_PDFIUM_LIB` | 指定外置 PDFium 动态库（`pdfium.dll` / `libpdfium.dylib` / `libpdfium.so`）的绝对路径 |
| `PAPERSAIL_DICTIONARY_PACK` | 指定外置离线词典包路径，覆盖随包的 `dictionaries/sumatra-text-v1.pack.gz` |
| `PAPERSAIL_TYPST_BIN` | 指定 `typst` / `typst.exe` 可执行文件路径，优先于自动探测与默认目录 |
| `PAPERSAIL_MERMAID_BROWSER` | 指定渲染 Mermaid 所用的 Chrome / Edge / Brave / Chromium 可执行文件路径 |
| `PAPERSAIL_MERMAID_JS` | 覆盖随包的 `tools/mermaid.min.js.gz` 脚本路径 |
| `PAPERSAIL_TESSERACT_BIN` | 指定 Linux 下 `tesseract` 可执行文件路径（默认从 `PATH` 探测） |
| `PAPERSAIL_UPDATE_PUBKEY` | 编译期注入 Base64 编码的 ECDSA P-256 公钥，启用更新清单强制验签 |

---

## 四、设置中心与快捷键指南

![PaperSail 原生设置窗口：提供外观主题、明暗模式、中英双语与字体等可视化配置](docs/design/native-settings-window.png)

按 `Ctrl+,` 打开原生设置窗口，顶部搜索栏支持**按功能名称、英文关键词或直接输入按键组合（如 `ctrl+s`、`Shift+Tab`、`Ctrl+滚轮`）实时筛选分类与快捷键**：

### 设置 8 大分类一览

| 分类 | 核心配置项 |
| --- | --- |
| **外观** | 4 套配色（**Zed** / **雾蓝** / **暖墨** / **自定义**可分别调色底色与强调色）、明暗模式（跟随系统/浅色/深色，PDF 纸面保持文档原色）、**简体中文 / English** 双语切换、8–16 pt 任意系统界面字体 |
| **阅读** | 默认页面布局（连续滚动 / 单页 / 双页 / 双页含封面）、默认缩放（75% / 100% / 125% / 150%）、增强文字对比度、LCD 次像素文字渲染、记住阅读位置、启动时恢复上次打开标签 |
| **批注与手写签名** | 默认高亮颜色（黄/绿/粉）、画笔颜色（墨黑/朱红/靛蓝/松绿）与线宽（细/粗）、**3 个常用手写签名槽位**画板录制与切换管理 |
| **词典与查词** | 双击英文单词查词开关、内置词库状态管理、匹配单词原形、显示音标、导入或移除优先命中的 UTF-8 TSV 自定义词表 |
| **AI 与翻译** | OpenAI / DeepSeek / OpenRouter / 本地 Ollama 一键预设、Base URL、本机加密 API Key 管理、模型/视觉模型名称、连通性测速、默认目标语言、划词快捷工具条开关、侧栏默认停靠开关、**OCR 引擎切换（本机离线 OCR / AI 视觉模型）** 与本地语言包选择、自定义系统提示词与超时 |
| **文件与隐私** | 一键打开本机数据目录、设为默认 PDF 应用（Windows / macOS / Linux）、单独移除最近打开的文件或清空阅读记录、查看并手动清理未写回的离线批注草稿 |
| **快捷键** | 全量快捷键分组浏览、**点击直接录制新快捷键**、同作用域冲突检测与一键替换、单条清除/恢复默认与全部恢复默认 |
| **更新与关于** | 自动检查更新开关、更新清单地址配置、更新说明（Release Notes）卡片展示、**「跳过此版本」**、标题栏更新图标（窄窗口显示在设置图标角标中）、并发增量下载安装与 **「立即重启」**、GitHub 仓库链接与第三方许可查看 |

### 常用快捷键与鼠标操作

> 以下展示 Windows / Linux 默认绑定（macOS 上主要 `Ctrl+` 组合自动映射为 `Cmd+`，可在 **设置（`Ctrl+,` / `Cmd+,`）→ 快捷键** 中查看或自定义改键）。

#### 文件、标签与工作区
| 操作 | 默认快捷键 / 鼠标 |
| --- | --- |
| 打开 PDF / 关闭当前标签 / 恢复刚关闭的标签 | `Ctrl+O` / `Ctrl+W` / `Ctrl+Shift+T` |
| 切换下一个 / 上一个标签页 | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| 向左 / 向右移动当前标签页 | `Ctrl+Shift+PageUp` / `Ctrl+Shift+PageDown` |
| 快速打开文档 / 搜索目录 | `Ctrl+K` / `Ctrl+Shift+O` |
| 在右侧分栏阅读 / 管理标签组 | 右键点击标签 |
| 保存带批注副本 / 打印文档 | `Ctrl+S` / `Ctrl+P` |
| 打开命令面板 / 打开设置窗口 | `Ctrl+Shift+P` / `Ctrl+,` |

#### 阅读布局、缩放与导航
| 操作 | 默认快捷键 / 鼠标 |
| --- | --- |
| 连续滚动 / 单页 / 双页 / 双页含封面 | `Ctrl+1` / `Ctrl+2` / `Ctrl+3` / `Ctrl+4` |
| 禅模式 / 全屏阅读 / 显示或收起导航侧栏 | `Ctrl+Shift+J` / `F11` / `F12` |
| 放大 / 缩小 / 恢复 100% 缩放 | `Ctrl++`（`Ctrl+=`） / `Ctrl+-` / `Ctrl+0`（或 `Ctrl+滚轮` 以指针为中心缩放） |
| 上一页 / 下一页 / 上一组 / 下一组 / 首页 / 末页 | `←` / `→` / `Page Up` / `Page Down` / `Home` / `End` |
| 单页布局翻页 / 单页放大后页内滚动 | `滚轮` / `Alt+滚轮` |
| 跳转历史后退 / 前进 | `Alt+←` / `Alt+→` 或 **鼠标左侧后退 / 前进侧键** |
| 输入页码跳转 / 添加或移除本页书签 | `Ctrl+G` / `Ctrl+D` |

#### 查找、离线查词、AI 翻译与区域截图 OCR
| 操作 | 默认快捷键 / 鼠标 |
| --- | --- |
| 打开文档查找 / 下一处匹配 / 上一处匹配 | `Ctrl+F` / `F3` / `Shift+F3` |
| 跨标签全文查找 / 智能复制 | `Ctrl+Shift+F` / `Ctrl+Shift+C` |
| 复制选中文字 / 离线查词 | `Ctrl+C` / `Ctrl+Shift+D`（或开启双击查词 / 右键菜单） |
| AI 翻译选中段落 | `Alt+T`（或划词快捷浮条 / 右键菜单） |
| 启动区域截图与 OCR 识别翻译 | `Alt+S`（截图模式下：`Ctrl+C` 复制图片、`Ctrl+S` 保存 PNG、`Esc` 退出） |

#### 批注与编辑
| 操作 | 默认快捷键 |
| --- | --- |
| 高亮选中文字 / 删除选中的文字标记 | `Ctrl+Shift+H` / `Delete` |
| 撤销 / 重做批注编辑 | `Ctrl+Z` / `Ctrl+Y`（或 `Ctrl+Shift+Z`） |
| 开启或关闭添加便签模式 | `Ctrl+Shift+N` |
| 确认便签或文本框编辑 / 换行 / 取消 / 删除本地便签 | `Ctrl+Enter` / `Enter` / `Esc` / `Ctrl+Shift+Delete` |

---

## 五、隐私安全与增量更新

![PaperSail 离线隐私边界、DPAPI 本地加密与增量更新校验架构](docs/design/security-update-architecture.svg)

### 透明的网络访问边界
- **核心功能 100% 本地离线**：PDF 打开、密码解锁、渲染、全文搜索、批注编辑、签名、离线词典查词、三端本地离线 OCR 以及本地 Markdown / Mermaid 排版均在本机完成，**零遥测、零静默数据上报**。
- **仅以下 4 类明确操作按需联网**：
  1. 主动或定时检查软件更新与下载更新分块（可在设置关闭）；
  2. 在 Markdown 转换界面主动点击「自动下载 Typst」；
  3. 转换包含远程 `http(s)://` 图片链接的 Markdown 文档；
  4. 用户主动触发 AI 翻译或 AI 视觉多模态识别（若指向本地 Ollama 则全程仅回环本机通信）。

### 本机安全加密与原子持久化
- **草稿与 API 密钥加密存储**：未写回原 PDF 的离线批注草稿与 `ai-secret.bin` 均在本机加密保存——Windows 使用 **DPAPI（`CryptProtectData`）**，macOS 使用 **钥匙串派生密钥 + `ChaCha20-Poly1305`**，Linux 使用 **Secret Service（`secret-tool`，无服务时自动降级为 `0600` 本机主密钥）+ `ChaCha20-Poly1305`**；草稿默认超过 90 天自动清理。
- **本机数据目录可控**：支持 Windows `%LOCALAPPDATA%\PaperSail`（便携启动器旁支持 `PaperSailData\<SID>`）、macOS `~/Library/Application Support/PaperSail` 与 Linux `$XDG_DATA_HOME/PaperSail` / `~/.local/share/PaperSail`（亦可通过 `PAPERSAIL_DATA_DIR` 指定绝对路径），所有配置均采用同目录临时文件 + 原子替换写入。

### 可验证增量更新与一致启动
- **并发分块与双重校验**：便携版支持应用内并发分块增量更新，自动复用本地已通过 `.verified` 校验的文件块，所有下载分块均校验 `SHA-256`；编译期注入 `PAPERSAIL_UPDATE_PUBKEY` 时，进一步执行跨平台 `ring` `ECDSA P-256` 清单签名验证。macOS / Linux 官方源支持通过 GitHub Releases API 检测新版本与更新说明，并在触发 403/429 限流时自动回退至 302 重定向解析。
- **热切换、崩溃自动回滚与一致启动**：更新就绪后可在设置界面查看更新说明、跳过当前版本，或点击 **「立即重启」** 待批注、草稿与阅读进度安全落盘后自动重启至新版本；新激活版本连续 2 次未能正常启动完成健康确认时将自动回退至上一可用版本并提示用户。Windows 声明统一的 `AppUserModelID` 与根启动器自动重定向，保证桌面/任务栏图标始终启动最新激活版本。

---

## 六、项目结构与从源码构建

### 仓库结构概览

```text
PaperSail/
├── src/
│   ├── main.rs                 # 应用入口、单实例 IPC（命名管道 / Unix Socket）与主窗口启动
│   ├── reader.rs               # 3 级优先级 PDF 异步工作线程与缓存调度
│   ├── pdf/                    # PDFium FFI、文本选区、搜索、表单、页面工具与三端打印
│   ├── ui/                     # GPUI 原生工作区：标签、参考页、侧栏、批注/文本框、截图与译文面板
│   ├── icons.rs & color_picker.rs # 内嵌 SVG 矢量图标集与跨平台 GPUI 颜色选择器
│   ├── platform/macos_native.m # macOS Cocoa 打印、Apple Vision OCR 与钥匙串桥接
│   ├── ai/ & src/ai.rs         # OpenAI 兼容流式客户端（WinHTTP / ureq）、LRU 缓存与密钥管理
│   ├── ocr.rs                  # Windows WinRT / macOS Vision / Linux Tesseract 本地 OCR
│   ├── dictionary/             # SumatraDict 有序索引二分查找、词形还原与自定义 TSV 导入
│   ├── md2typst/               # comrak AST、无损 Frontmatter、离线 Mermaid CDP、远程图与 Typst 管道
│   ├── settings_ui/            # 原生设置窗口（8 大分类与实时快捷键录制/冲突检测）
│   ├── shortcuts.rs            # 40+ 可自定义快捷键模型、作用域冲突校验与持久化
│   ├── dpapi.rs & update/      # DPAPI / ChaCha20-Poly1305 加密、增量更新与 ring ECDSA P-256 验签
│   ├── i18n/ & preferences/    # 简体中文 / English 双语字典、主题配色与用户偏好存储
│   └── session.rs, persistence.rs, association.rs, typography.rs, window_state.rs ...
├── assets/                     # 图标、SumatraDict 词包、Mermaid JS、6 套内置 Typst 模板与许可说明
├── docs/                       # 仓库维护指南、开发计划与架构/界面配图（docs/design/）
├── scripts/                    # 三端 PDFium 拉取、Windows / macOS / Linux 打包与更新源签名脚本
└── packaging/                  # Windows Inno Setup / AppX 清单、macOS Info.plist、Linux .desktop 入口
```

更多模块映射与 CI 工作流细节请参阅 [仓库维护指南](docs/README.md) 与 [开发计划](docs/开发计划.md)。

### 本地开发、测试与打包

#### Windows x64（MSVC 工具链 + Windows SDK）

```powershell
.\scripts\get-pdfium.ps1
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
.\scripts\build-release.ps1   # 生成 dist\PaperSail-windows-x64.zip 与 setup.exe（需 Inno Setup 6.5+）
```

- 若本地已缓存 Cargo 依赖与 PDFium，可传入 `-Offline` 跳过联网检查。

#### macOS（Xcode 命令行工具）

```bash
./scripts/get-pdfium.sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
./scripts/package-macos.sh    # 生成 dist/PaperSail-macos-*.dmg 与 .tar.gz
```

#### Linux x64（需 `libxcb1-dev`、`libxkbcommon-dev`、`libxkbcommon-x11-dev`、`libwayland-dev`、`libvulkan-dev`、`libfontconfig1-dev`、`libfreetype6-dev`、`libssl-dev`、`pkg-config`；可选 `tesseract-ocr`）

```bash
./scripts/get-pdfium.sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
./scripts/package-linux.sh    # 生成 dist/PaperSail-linux-x64.tar.gz
```

---

## 七、作者与第三方许可

PaperSail 由 **willimt** 独立开发与维护（© 2026 willimt）。每个发行包内均附带完整的 `licenses\` 目录，说明 PDFium、Rust 依赖与内置资源的数据来源及授权（也可在「设置 → 更新与关于 → 查看许可」中直接打开）：

- [SumatraDict 来源说明](assets/dictionary/SumatraDict-NOTICE.txt)
- [ECDICT 许可说明](assets/dictionary/ECDICT-NOTICE.txt)
- [Mermaid 许可说明](assets/mermaid/MERMAID-NOTICE.txt)
