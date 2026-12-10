<div align="center">
  <img src="assets/icons/PaperSail.png" alt="PaperSail icon" width="84" />
  <h1>PaperSail</h1>
  <p><strong>Native Windows x64 PDF Reader · AI Research Companion · Markdown Publishing Studio</strong></p>
  <p>Built from the ground up with Rust, GPUI, and PDFium — zero WebView or Electron bloat.<br />Unifies <strong>side-by-side reference reading, offline dictionary lookup, AI translation &amp; dual-engine OCR, reversible PDF annotations, and Markdown → Typst/PDF typesetting</strong>.</p>
  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4?style=flat-square" alt="Platform: Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/Built%20with-Rust%20%2B%20GPUI%20%2B%20PDFium-1D4ED8?style=flat-square" alt="Built with Rust + GPUI + PDFium" />
    <img src="https://img.shields.io/badge/Portable%20ZIP-~25.6%20MB-059669?style=flat-square" alt="Portable ZIP ~25.6 MB" />
    <img src="https://img.shields.io/badge/Privacy-Offline%20First%20%2B%20DPAPI-6D28D9?style=flat-square" alt="Privacy: Offline First + DPAPI" />
    <img src="https://img.shields.io/badge/Version-v1.8.1-334155?style=flat-square" alt="Version v1.8.1" />
  </p>
  <p>
    <a href="README.md">简体中文</a> ·
    <strong>English</strong> ·
    <a href="#1-why-papersail-core-advantages">Core Advantages</a> ·
    <a href="#2-feature-deep-dive">Features</a> ·
    <a href="#3-install-on-windows">Download</a> ·
    <a href="#4-settings--shortcuts">Settings &amp; Shortcuts</a> ·
    <a href="#5-privacy-security--delta-updates">Privacy &amp; Updates</a> ·
    <a href="#6-project-structure--build-from-source">Build from Source</a>
  </p>
</div>

---

## 1. Why PaperSail? (Core Advantages)

PaperSail is engineered for long technical manuals, academic papers, engineering specifications, and structured writing. It replaces the fragmented four-app workflow ("PDF reader + translator + OCR capture tool + Markdown typesetter") with a single **~25.6 MB** native Windows application:

1. **Pure Native Rust + GPUI GPU Rendering — Zero Electron Bloat**
   - Renders directly with GPU-accelerated GPUI and the C++ PDFium engine — no embedded browser runtime, no ads, and no background resident services.
   - Ships as an all-in-one **~25.6 MB** portable archive; its PDF worker schedules tasks across **3 strict priority tiers** (**P0 visible pages & live interaction > P1 thumbnails & chapter anchors > P2 full-text search & annotation scan**) and switches automatically to bounded tile caching at high zoom.
   - **Release Performance Targets**: First sharp page on a 10 MB / 100-page text PDF in `P95 ≤ 1.5 s`, prefetched scrolling frame interval `P95 ≤ 20 ms`, and `≤ 350 MiB` private RAM across a 300-page text sample.

2. **Purpose-Built Split Reference Workspace for Papers & Manuals**
   - **Pinned Split Reference Pane:** Pin any outline entry, internal PDF link, or search hit to a side-by-side reference pane with independent zoom and scrolling — inspect figures, equations, or pinout tables without losing your main reading position.
   - **4-in-1 Resizable Sidebar & Full Session Restore:** Combines Outline (with same-page multi-anchor chapter tracking), Bookmarks, Page Thumbnails, and Document Annotations in one panel; step through jump history via `Alt+←` / `Alt+→` or **mouse side buttons (X1 / X2)**, and restore tabs, scroll offsets, zoom, and reference panes on relaunch or `Ctrl+Shift+T`.

3. **Offline Dictionary × Streaming AI Translation × Dual-Engine OCR Loop**
   - **Sub-100ms Offline Lookup:** Bundles `SumatraDict` with a compact sorted binary-search index (`P95 ≤ 100 ms`), English lemma matching, phonetics, and priority custom UTF-8 TSV glossaries.
   - **AI Selection Translation & Clear Region OCR:** Streams translations from OpenAI, DeepSeek, OpenRouter, or local Ollama after normalizing PDF line breaks and hyphens. Region capture (`Alt+S`) dims only the outer area so formulas and tables stay 100% sharp inside the selection, offering **one-click switching between offline Windows WinRT Local OCR and multimodal AI Vision**.
   - **Direct PDF Note Loop:** Edit or review results in place, compare against the source text/image, and **save directly as an anchored PDF note** on the page (with `Ctrl+Z` undo and original file write-back).

4. **Reversible Annotations, Resizable Text Boxes & Document Organizer**
   - Includes 6-color text markups (highlight, underline, squiggly, strikethrough), vector ink, shapes, sticky notes, and **freeform inline text boxes** with per-box font/size controls, custom color picker support, and draggable left/right resize handles with live re-wrapping.
   - Stores up to **3 reusable handwritten signature slots**, imports PNG/JPEG stamps, preserves existing interactive form values, saves annotated copies or atomically writes back to the original PDF, and includes page reorder/rotate/merge/per-page split plus non-blocking printing.

5. **Built-In Markdown → Typst / PDF Publishing Studio**
   - Batch-converts `.md` / `.markdown` queues with three bilingual templates, custom `.typ` / `.zip` template management (with Zip Slip guards and `--font-path` font loading), lossless YAML frontmatter write-back, offline `2x`/`3x` Mermaid diagram rendering, concurrent remote image caching, and clickable in-PDF heading anchors.
   - Automatically opens the output or **hot-reloads the open PDF tab in place** while preserving page position and zoom (blocking reloads if unsaved annotations are present).

6. **Offline-First Core, DPAPI Encryption & Verified Delta Updates**
   - Core reading, search, markup, signatures, dictionary lookup, Windows Local OCR, and local typesetting run **100% offline with zero telemetry**.
   - Unsaved annotation drafts and AI API keys are encrypted locally using **Windows DPAPI** — never stored in plaintext configuration files.
   - Both installer and portable builds support concurrent chunked delta updates with SHA-256 verification, optional Windows CNG `ECDSA P-256` manifest signatures, and live customization of 40+ keyboard shortcuts.

### Capabilities & Performance Targets at a Glance

| Pillar | Architecture / Approach | Key Targets & Highlights |
| --- | --- | --- |
| **UI & Rendering Core** | Rust + GPUI 0.2.2 + PDFium + `lopdf` + `lyon` | Native GPU UI, zero WebView; 4 layouts + Zen mode + 3 built-in themes + custom palettes |
| **Speed & Footprint** | 3-tier priority async worker + bounded tile cache | `~25.6 MB` portable ZIP · `P95 ≤ 1.5 s` first page · `P95 ≤ 20 ms` scroll · `≤ 350 MiB` RAM (300p) |
| **Reference & Navigation** | Split reference pane + 4-in-1 sidebar + history | Independent zoom/scroll; same-page anchor tracking; mouse X1/X2 back/forward; session restore |
| **Lookup, AI & OCR** | `SumatraDict` + OpenAI-compatible + WinRT / Vision | `P95 ≤ 100 ms` lookup; 32-entry LRU cache; 1-click OCR engine retry; save result as PDF note |
| **Markup & Page Tools** | Vector ink/shapes + reflow text boxes + `lopdf` | 6-color markups, 3 signature slots, form preservation, reorder/rotate/merge/split, async print |
| **Markdown Publishing** | `comrak` AST + offline Mermaid CDP + `Typst` | Lossless frontmatter write-back, `2x`/`3x` Mermaid, multi-page tables/callouts, in-place tab reload |
| **Privacy & Updates** | Offline-first + Windows DPAPI + delta chunks | 90-day draft pruning, encrypted `ai-secret.bin`, SHA-256 / CNG signing, 1-click Settings restart |

![PaperSail Native Architecture & 3-Tier Priority Scheduling](docs/design/architecture-overview-en.svg)

---

## 2. Feature Deep Dive

### 2.1 Multi-Tab Reading, Smart Navigation & Split Reference Pane

![PaperSail split reference pane showing Page 2 on the left and Page 1 pinned on the right with independent zoom and a draggable scrollbar](docs/design/reference-reading.png)

- **Multi-Tab Workspace & Four Reading Layouts:**
  - Open multiple PDFs across tabs with drag/context-menu management (close others, close to the right, copy path, reveal in Explorer) and `Ctrl+Shift+T` to reopen recently closed tabs.
  - Switch between **Continuous scrolling (`Ctrl+1`)**, **Single page (`Ctrl+2`, wheel turns pages while `Alt+Wheel` scrolls within zoomed pages)**, **Two-page facing (`Ctrl+3`)**, and **Two-page with separate cover (`Ctrl+4`)**, alongside **Fullscreen (`F11`)** and toolbar-free **Zen mode (`Ctrl+Shift+J`)**.
- **Pinned Split Reference Pane:**
  - Right-click any **outline item, internal document link, or search result** and choose **Open in reference pane**, or pin the current page from the toolbar / command palette.
  - Both sides maintain independent zoom and vertical scroll positions, and reference state is preserved across tab close/reopen.
- **4-in-1 Resizable Navigation Sidebar (`F12`):**
  - Drag the right divider to resize (from 216 px up to adaptive limits) across four tabs:
    1. **Outline:** Expand/collapse all branches; accurately tracks and highlights the active subsection even when multiple headings share the same PDF page.
    2. **Bookmarks:** Add, rename, and jump to personal bookmarks.
    3. **Pages:** P1-scheduled background thumbnail grid for rapid visual scanning.
    4. **Annotations:** Aggregates markups, sticky notes, and graphics across the document with category filters, full-text hover previews, and plain-text summary export.
- **Draggable Progress Scrollbar, Jump History & Command Palette:**
  - Scrub seamlessly along the right-edge progress scrollbar; navigate jump history with `Alt+←` / `Alt+→` or **mouse Back/Forward side buttons**.
  - Press `Ctrl+Shift+P` for the fuzzy Command Palette, or type a page number directly and hit `Enter` to jump.
- **Small-Text Contrast & High-DPI Tile Caching:**
  - Toggle **Enhance text contrast** under **Settings → Reading** to sharpen thin strokes and scanned small print; zooming up to `400%` or viewing oversized sheets automatically engages bounded native-DPI tile caching.

---

### 2.2 Text Selection, Precision Search & Offline Dictionary

![PaperSail smooth rounded text selection highlight with the inline offline English-Chinese dictionary popup](docs/design/offline-lookup.png)

- **Unified Rounded Selection & Floating Selection Toolbar:**
  - Characters and CJK/Latin punctuation on the same line unify smoothly into a consistent line height with soft rounded corners.
  - Dragging a selection optionally displays a compact floating toolbar for one-click **AI Translate**, **Copy**, **Highlight**, or **Look up**.
- **Exact Full-Text Search & Context Preview (`Ctrl+F`):**
  - Supports **Match case** and **Whole word** toggles, highlighting all matches on-page (amber for active match, soft yellow for others).
  - Expand the left search results pane to browse contextual snippets, step with `F3` / `Shift+F3`, or right-click any hit to open it in the reference pane.
- **Bundled SumatraDict Lookup & Priority Custom Glossaries:**
  - Select an English word or phrase and press `Ctrl+Shift+D`, right-click **Look up**, or enable **double-click word lookup** in **Settings → Dictionary** for instant inline definitions.
  - Powered by bundled `dictionaries/sumatra-text-v1.pack.gz` (overrideable via `PAPERSAIL_DICTIONARY_PACK`) using sorted binary search, **English lemma matching** (plurals, past tense, participles), and phonetic transcriptions.
  - Import custom **UTF-8 TSV glossaries** (`word/phrase<Tab>definition[<Tab>phonetics]`) that take priority over the built-in dictionary. [Dictionary notice](assets/dictionary/SumatraDict-NOTICE.txt)

---

### 2.3 AI Selection Translation & Dual-Engine Region OCR

![PaperSail AI Selection Translation × Dual-Engine Region OCR × PDF Note Loop](docs/design/ai-ocr-workflow-en.svg)

PaperSail integrates selectable-text translation and scanned/formula region capture directly into your reading loop — turning selections or screenshots into editable, note-savable insights without leaving the PDF:

- **OpenAI-Compatible Providers & DPAPI Key Protection:**
  - Configure in **Settings (`Ctrl+,`) → AI & Translation** using one-click presets for **OpenAI**, **DeepSeek**, **OpenRouter**, and **Ollama (`http://127.0.0.1:11434/v1`, no API key required)**, or any OpenAI-compatible Base URL with a built-in latency connection test.
  - API keys are encrypted per user via **Windows DPAPI** in `ai-secret.bin` and never written in plaintext to `preferences.json`.
- **Streaming Selection Translation (`Alt+T` / Floating Toolbar / Context Menu):**
  - Automatically cleans PDF line breaks and hyphenated wraps before sending; supports **Auto (ZH ↔ EN)**, **Simplified Chinese**, **English**, and custom system prompts.
  - Features live token streaming, cancellation, forced re-translation, and an in-session **32-entry LRU cache**.
- **Clear Region Capture & Dual-Engine OCR (`Alt+S`):**
  - Only dims the area outside your drag box so the **captured region remains 100% clear and unobstructed** for aligning subscripts, tables, or circuit labels.
  - Export or copy crisp `150 DPI` / `300 DPI` PNGs directly, or click **Recognize text** / **Translate screenshot** (rendered sharply at 240–300 DPI, clamped at `2048 px` max edge):
    - **Windows Local OCR (Default):** Uses the native WinRT `OcrEngine` **100% offline** with smart CJK whitespace normalization (removing WinRT inter-character gaps while preserving English word spacing) and selectable installed OS language packs.
    - **Multimodal AI Vision:** Sends the crisp PNG directly to a multimodal vision model (optionally configured separately under **Vision model name**), ideal for **math equations, dense multi-column tables, diagrams, and scans**.
  - **One-Click Engine Retry:** If Local OCR struggles with formulas or layout, click the engine badge in the result header to re-run the exact same capture with AI Vision immediately.
- **Popup / Docked Sidebar & One-Click PDF Note:**
  - View results in an anchored inline popup or dock them in a **resizable right sidebar (260–560 px)**; inspect source text/image, edit the generated result directly in a multiline editor, and browse the last 10 entries.
  - Click **Save as note** to anchor the final text onto the PDF page as a native annotation note (undoable with `Ctrl+Z` and saved back with the document).

---

### 2.4 Full Annotations, Signatures & Document Organizer

![PaperSail dark Zed workspace with multiple tabs, page thumbnail sidebar, and annotation & signature tools panel](docs/design/reader-workspace.png)

- **Multi-Color Text Markups:**
  - Apply **Highlights, Underlines, Squiggly lines, and Strikethroughs** across 6 curated colors; click any existing markup to recolor or press `Delete` to remove it.
- **Vector Ink, Shapes & Resizable Inline Text Boxes:**
  - Draw **Freehand ink, Rectangles, Ellipses, and Arrows** in 4 ink colors (Black, Vermilion, Indigo, Pine) with Thin (`1.4 pt`) or Thick (`2.8 pt`) stroke weights.
  - Insert **Sticky notes (`Ctrl+Shift+N`)** and **Freeform text boxes** with per-box font family & size selection, preset swatches + Windows custom color picker, and **draggable left/right resize handles with live text re-wrapping**.
- **Handwritten Signatures & Image Stamps:**
  - Draw signatures on the built-in pad, save up to **3 reusable signature slots** in Settings for 1-click placement, or import transparent/white-background PNG and JPEG signature stamps.
- **Sidebar Annotation List, Summary Export & Reversible Saving:**
  - Multi-step `Ctrl+Z` / `Ctrl+Y` undo & redo across edits; filter all document annotations in the sidebar by **All / Marks / Notes / Graphics** and export a plain-text summary.
  - Preserves existing interactive PDF form field values on export; supports **`Ctrl+S` Save annotated copy** and **Save to original file** (atomic temp-file replacement with external modification checks and password-protected PDF unlocking).
- **Document Organizer & Non-Blocking System Print:**
  - Open **Document tools** from the header for:
    - **Document properties:** Inspect metadata, page count, PDF version, permissions, and copy the file path.
    - **Organize pages:** Reorder or drop pages with custom expressions (e.g., `3,1-2,6-4`), rotate `0° / 90° / 180° / 270°` clockwise, append/merge additional PDFs, or **split into one PDF per page**.
    - **Non-blocking print (`Ctrl+P`):** Choose **Fit to paper** or **Actual size** and toggle annotation printing; the native Windows print dialog opens on a dedicated thread so reading never freezes.

---

### 2.5 Markdown → Typst / PDF Publishing Studio

![PaperSail native Markdown to Typst / PDF converter window with batch file queue, template selector, YAML frontmatter metadata editor, output options, and Typst engine status](docs/design/markdown-converter.png)

PaperSail includes a complete native **Markdown → Typst / PDF** publishing pipeline right inside the app:

![Markdown → Typst / PDF Publishing Pipeline](docs/design/md2typst-pipeline-en.svg)

- **Four Entry Points & Batch Conversion Queue:**
  - Drag and drop `.md` / `.markdown` files onto the window, or launch the converter from the Welcome screen, Document Tools panel, or Command Palette (`Ctrl+Shift+P`).
  - Queue multiple files with live Mermaid & image counts, convert individually or in batch, and inspect timings/diagnostics under **Logs & Diagnostics**.
- **Three Bilingual Templates & Custom Library:**

| Template ID | English Name | Simplified Chinese | Best Suited For |
| --- | --- | --- | --- |
| `formal-spec` | **Formal Spec / Manual** | 正式规格书 / 手册 | Architecture specs, product manuals, technical whitepapers, formal deliverables |
| `tech-doc` | **Modern Tech Doc** | 现代技术文档 | API references, developer guides, engineering notes with heavy code blocks |
| `brief-report` | **Brief Report / Minutes** | 简洁汇报 / 纪要 | Weekly reports, review minutes, concise summaries, and one-pagers |

  - Import standalone `.typ` files or `.zip` bundles under **Templates** (protected against Zip Slip & path traversal, with automatic `--font-path` injection for bundled fonts), duplicate and customize built-ins, export `.zip` packages, or use generic `.typ` templates in compatibility mode.
- **Visual YAML Frontmatter Editing & Lossless Write-Back:**
  - Automatically parses frontmatter and leading H1 headings for cover pages, TOC depth (1–4), subtitles, authors, and dates; writes edits back to the source Markdown while preserving multi-line YAML lists (`tags`), nested maps, comments, and `CRLF/LF` line endings.
- **Rich Markdown, Offline Mermaid & Complete Image Pipeline:**
  - **Offline Mermaid Rendering:** Bundles `tools/mermaid.min.js.gz` and reuses a single headless Edge/Chrome CDP session across batches to capture `2x` / `3x` diagrams fitted cleanly by aspect ratio, with read timeouts and graceful code-block fallback.
  - **Rich Elements:** Supports CJK-balanced multi-page tables, task lists, footnotes, GFM callouts (`NOTE`/`TIP`/`IMPORTANT`/`WARNING`/`CAUTION`), and common LaTeX-to-Typst math expressions.
  - **Complete Image Pipeline:** Resolves relative paths, `file:///` URLs, inline `data:image/` Base64/SVG, and concurrent WinHTTP downloading of remote `http(s)://` images (validated by magic bytes with URL-hash caching and clickable link fallbacks); automatically promotes large paragraph images to centered non-breakable blocks and honors Obsidian `![[...]]` / `|width` hints.
  - **Clickable In-PDF Anchors:** Emits `<md-h-N>` Typst labels so `#slug`, percent-encoded headings, and duplicate `-1`/`-2` anchors jump accurately inside the PDF, while dead relative links degrade cleanly to plain text.
- **Lean Typst Discovery, One-Click Setup & In-Place Hot Reload:**
  - `typst.exe` is omitted from the main download to stay compact; PaperSail probes `PAPERSAIL_TYPST_BIN` / configured path → portable `tools\` → `%LOCALAPPDATA%\PaperSail\tools\` → `PATH`, or downloads and SHA-256 verifies the official `typst.exe` release inside the app.
  - Automatically opens the resulting PDF or **hot-reloads an already-open tab in place** at the exact same scroll position and zoom (tabs with unsaved annotations are protected from overwrite).

---

## 3. Install on Windows

### System Requirements
- **OS:** **64-bit Windows 10 or 11** (`x64`)
- **Dependencies:** **Zero external runtime prerequisites** (native binary, PDFium, offline dictionary, and Mermaid script are self-contained; Edge/Chrome and `typst.exe` are only needed if using Mermaid rendering or Markdown → PDF conversion).

### Download Options

| Package | Download & Details |
| --- | --- |
| **Installer EXE (Recommended)** | [**Download `PaperSail-windows-x64-setup.exe`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64-setup.exe)<br />Guided setup with custom directory selection, Start Menu / Desktop shortcuts, Windows **Installed apps** uninstallation, and `/VERYSILENT` silent deployment. |
| **Portable ZIP (~25.6 MB)** | [**Download `PaperSail-windows-x64.zip`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64.zip)<br />Extract and run `PaperSail.exe` immediately (keep `pdfium.dll`, `vcruntime140.dll`, `dictionaries\`, `tools\`, and `licenses\` alongside the executable). |

> Browse full release notes and checksums on [GitHub Releases](https://github.com/willimt/PaperSail/releases). Register PaperSail as your default PDF viewer anytime via **Settings → Files & privacy**.

### Environment Variables (Optional)

| Variable | Purpose |
| --- | --- |
| `PAPERSAIL_DATA_DIR` | Override local user data directory (default `%LOCALAPPDATA%\PaperSail`; must be an absolute path) |
| `PAPERSAIL_DICTIONARY_PACK` | Override bundled `dictionaries\sumatra-text-v1.pack.gz` with a custom dictionary pack path |
| `PAPERSAIL_TYPST_BIN` | Explicit path to `typst.exe`, taking precedence over automatic discovery |
| `PAPERSAIL_MERMAID_BROWSER` | Explicit Edge / Chrome executable path for offline Mermaid rendering |
| `PAPERSAIL_MERMAID_JS` | Override bundled `tools\mermaid.min.js.gz` script path |
| `PAPERSAIL_UPDATE_PUBKEY` | Compile-time Base64 ECDSA P-256 public key enabling mandatory update manifest verification |

---

## 4. Settings & Shortcuts

![PaperSail native Settings window featuring Appearance, Reading, Annotations, Dictionary, Files & privacy, Keyboard shortcuts, and Updates & About](docs/design/native-settings-window.png)

Press `Ctrl+,` to open the native Settings window. Its top search bar filters categories and shortcuts live by **action name or key chord** (e.g., `ctrl+s`, `Shift+Tab`, `Ctrl+Wheel`).

### All 8 Settings Categories

| Category | Key Options |
| --- | --- |
| **Appearance** | 4 palettes (**Zed**, **Mist Blue**, **Warm Ink**, **Custom** with editable surface & accent colors), System/Light/Dark mode (PDF pages keep original paper colors), **Simplified Chinese / English** UI, and any system UI font at 8–16 pt |
| **Reading** | Default layout (Continuous / Single / Facing / Cover), default zoom (75% / 100% / 125% / 150%), Enhance text contrast, remember reading position, restore tabs on startup |
| **Annotations & Signatures** | Default highlight color (Yellow / Green / Pink), pen ink color (Black / Vermilion / Indigo / Pine) & width (Thin / Thick), **3 handwritten signature slots** with built-in capture pad |
| **Dictionary & Lookup** | Double-click English word lookup toggle, bundled dictionary pack management, match base forms (lemmas), show phonetics, import/remove priority UTF-8 TSV glossaries |
| **AI & Translation** | One-click presets (OpenAI / DeepSeek / OpenRouter / local Ollama), Base URL, DPAPI-encrypted API key controls, model & optional vision model, latency connection test, default target language, floating selection toolbar toggle, sidebar dock toggle, **OCR engine (Windows Local OCR / AI Vision)** & local language selector, custom system prompt & timeout |
| **Files & Privacy** | Open local data folder, register as default Windows PDF app, clear reading history, inspect and prune unused encrypted annotation drafts |
| **Keyboard Shortcuts** | Grouped shortcut browser, **click-to-record rebinding**, scope-aware conflict detection with 1-click replace, individual clear/reset & reset all |
| **Updates & About** | Automatic update check toggle, manifest URL, concurrent delta update install + **Restart now**, GitHub repository link, and third-party license viewer |

### Essential Shortcuts & Mouse Controls

> Most bindings below can be customized directly inside **Settings (`Ctrl+,`) → Keyboard shortcuts**.

#### Files, Tabs & Workspace
| Action | Default Binding |
| --- | --- |
| Open PDF / close tab / reopen closed tab | `Ctrl+O` / `Ctrl+W` / `Ctrl+Shift+T` |
| Next tab / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Save annotated copy / print document | `Ctrl+S` / `Ctrl+P` |
| Command palette / Settings | `Ctrl+Shift+P` / `Ctrl+,` |

#### Reading, Zoom & Navigation
| Action | Default Binding |
| --- | --- |
| Continuous / single / facing / facing with cover | `Ctrl+1` / `Ctrl+2` / `Ctrl+3` / `Ctrl+4` |
| Zen mode / fullscreen / toggle navigation sidebar | `Ctrl+Shift+J` / `F11` / `F12` |
| Zoom in / zoom out / reset zoom to 100% | `Ctrl++` (`Ctrl+=`) / `Ctrl+-` / `Ctrl+0` (or `Ctrl+Wheel` around cursor) |
| Prev / next page · prev / next spread · first / last page | `←` / `→` · `Page Up` / `Page Down` · `Home` / `End` |
| Turn page / scroll within zoomed page (single-page view) | `Wheel` / `Alt+Wheel` |
| Back / forward in jump history | `Alt+←` / `Alt+→` or **Mouse Back / Forward side buttons** |
| Go to page / toggle bookmark | `Ctrl+G` / `Ctrl+D` |

#### Search, Lookup, AI Translation & Region OCR
| Action | Default Binding |
| --- | --- |
| Find in document / next match / previous match | `Ctrl+F` / `F3` / `Shift+F3` |
| Copy selection / offline word lookup | `Ctrl+C` / `Ctrl+Shift+D` (or double-click / context menu) |
| Translate selected paragraph with AI | `Alt+T` (or floating toolbar / context menu) |
| Start region snapshot & OCR translate | `Alt+S` (in capture mode: `Ctrl+C` copy, `Ctrl+S` save PNG, `Esc` exit) |

#### Annotations & Editing
| Action | Default Binding |
| --- | --- |
| Highlight selection / delete selected markup | `Ctrl+Shift+H` / `Delete` |
| Undo / redo annotation edit | `Ctrl+Z` / `Ctrl+Y` (or `Ctrl+Shift+Z`) |
| Toggle Add note mode | `Ctrl+Shift+N` |
| Apply note or text box / line break / cancel / delete local note | `Ctrl+Enter` / `Enter` / `Esc` / `Ctrl+Shift+Delete` |

---

## 5. Privacy, Security & Delta Updates

![Offline Privacy Boundary, DPAPI Encryption & Verified Delta Updates](docs/design/security-update-architecture-en.svg)

### Explicit Network Boundary
- **100% Local Offline Core:** PDF opening, password unlocking, rendering, full-text search, markup, signatures, dictionary lookup, Windows Local OCR, and local Markdown/Mermaid typesetting run strictly on your machine with **zero telemetry**.
- **Only 4 Explicit On-Demand Network Triggers:**
  1. Manual or scheduled update checks and chunk downloads (toggleable in Settings);
  2. Clicking **Download Typst** inside the Markdown converter;
  3. Converting a Markdown document that embeds remote `http(s)://` images;
  4. User-initiated AI translation or AI Vision OCR (remains strictly loopback when pointed at local Ollama).

### Windows DPAPI Encryption & Atomic Storage
- **DPAPI-Encrypted Drafts:** Unsaved annotation edits are encrypted per Windows user via `CryptProtectData` under `drafts\`; drafts untouched for over 90 days are pruned automatically on startup and can be cleared anytime in **Settings → Files & privacy**.
- **Isolated AI Key Vault:** API keys are stored encrypted with dedicated entropy inside `ai-secret.bin`, never in plaintext `preferences.json`.
- **Configurable Local Data Directory:** User data defaults to `%LOCALAPPDATA%\PaperSail` (or portable `PaperSailData\<SID>` beside a portable root launcher, overrideable via `PAPERSAIL_DATA_DIR`), persisted via same-directory temp files and atomic renames.

### Verified Delta Updates & Consistent Launch
- **Concurrent Blocks & Verification:** Both installer and portable builds download only missing chunks concurrently, reuse `.verified` local blocks, verify every block's `SHA-256` digest, and enforce Windows CNG `ECDSA P-256` manifest signatures when compiled with `PAPERSAIL_UPDATE_PUBKEY`.
- **One-Click Restart & Taskbar Continuity:** Click **Restart now** in Settings once staged to flush state cleanly and relaunch into the new version; a consistent Windows `AppUserModelID` and root-launcher redirection ensure Taskbar, Desktop, and Start Menu pins always open the active version.

---

## 6. Project Structure & Build from Source

### Repository Architecture

```text
PaperSail/
├── src/
│   ├── main.rs                 # Entry point, single-instance IPC & main window bootstrap
│   ├── reader.rs               # 3-tier priority async PDF worker & cache scheduling
│   ├── pdf/                    # PDFium FFI, text selection, search, forms, page tools & async print
│   ├── ui/                     # GPUI workspace: tabs, reference pane, sidebars, markup/text boxes, OCR & translation UI
│   ├── ai/ & src/ai.rs         # OpenAI-compatible WinHTTP streaming client, LRU cache & DPAPI key store
│   ├── ocr.rs                  # Windows WinRT local OCR, CJK spacing normalization & DPI scaling
│   ├── dictionary/             # SumatraDict sorted binary search, lemmatization & custom TSV loader
│   ├── md2typst/               # comrak AST, lossless frontmatter, offline Mermaid CDP, remote images & Typst pipeline
│   ├── settings_ui/            # Native Settings window (8 categories & live shortcut recorder/conflict resolver)
│   ├── shortcuts.rs            # 40+ customizable shortcut actions, scope conflict checks & persistence
│   ├── dpapi.rs & update/      # Windows DPAPI wrappers, concurrent delta updater & CNG ECDSA P-256 verification
│   ├── i18n/ & preferences/    # Bilingual EN/ZH-CN strings, palettes & preferences persistence
│   └── session.rs, persistence.rs, association.rs, typography.rs, window_state.rs ...
├── assets/                     # Icons, SumatraDict pack, Mermaid JS, 3 built-in Typst templates & notices
├── docs/                       # Maintainer Guide, Development Plan & screenshots/diagrams (docs/design/)
├── scripts/                    # PDFium fetcher, portable/installer builders, MSIX & update-feed signing
└── packaging/windows/          # Inno Setup scripts & Windows app manifest assets
```

See [Maintainer Guide (Chinese)](docs/README.md) and [Development Plan (Chinese)](docs/开发计划.md) for module details, CI workflows, and update-feed signing.

### Local Build & Tests

On **Windows x64**, install the **stable Rust MSVC toolchain**, Visual Studio **Desktop development with C++**, and the **Windows SDK**, then run from the repository root:

```powershell
.\scripts\get-pdfium.ps1
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
```

- `.\scripts\get-pdfium.ps1` downloads the pinned PDFium release, verifies its SHA-256 digest, and extracts it into `vendor/pdfium/`.

### Release Packaging

Build both the portable archive and Windows installer (requires **Inno Setup 6.5+** for the installer):

```powershell
.\scripts\build-release.ps1
```

- Artifacts are written to `dist\` in the repository root (`PaperSail\PaperSail.exe`, `PaperSail-windows-x64.zip`, and `PaperSail-windows-x64-setup.exe`).
- Pass `-Offline` when Cargo dependencies and PDFium are already cached locally.

---

## 7. Author & Notices

PaperSail is independently built by **willimt** (© 2026 willimt). Every distribution includes `licenses\` with third-party attributions for PDFium, Rust dependencies, and bundled assets (also accessible via **Settings → Updates & About → View licenses**):

- [SumatraDict Source Notice](assets/dictionary/SumatraDict-NOTICE.txt)
- [ECDICT License Notice](assets/dictionary/ECDICT-NOTICE.txt)
- [Mermaid License Notice](assets/mermaid/MERMAID-NOTICE.txt)
