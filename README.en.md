<div align="center">
  <img src="assets/icons/PaperSail.png" alt="PaperSail icon" width="84" />
  <h1>PaperSail</h1>
  <p><strong>Read PDFs, compare sources, annotate pages and publish Markdown.</strong></p>
  <p>A native app for Windows, macOS and Linux, built with Rust, GPUI and PDFium.</p>
  <p>
    <img src="https://img.shields.io/badge/Platform-Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-0078D4?style=flat-square" alt="Platform: Windows · macOS · Linux" />
    <img src="https://img.shields.io/badge/Built%20with-Rust%20%2B%20GPUI%20%2B%20PDFium-1D4ED8?style=flat-square" alt="Built with Rust + GPUI + PDFium" />
    <img src="https://img.shields.io/badge/Portable%20ZIP-~28%20MB-059669?style=flat-square" alt="Portable ZIP ~28 MB" />
    <img src="https://img.shields.io/badge/Privacy-Offline%20First%20%2B%20Native%20Encryption-6D28D9?style=flat-square" alt="Privacy: Offline First + Native Encryption" />
    <img src="https://img.shields.io/badge/Version-v1.9.3-334155?style=flat-square" alt="Version v1.9.3" />
  </p>
  <p>
    <a href="README.md">简体中文</a> ·
    <strong>English</strong> ·
    <a href="#1-why-papersail-core-advantages">Core Advantages</a> ·
    <a href="#2-feature-deep-dive">Features</a> ·
    <a href="#3-install--download">Download</a> ·
    <a href="#4-settings--shortcuts">Settings &amp; Shortcuts</a> ·
    <a href="#5-privacy-security--delta-updates">Privacy &amp; Updates</a> ·
    <a href="#6-project-structure--build-from-source">Build from Source</a>
  </p>
</div>

![PaperSail home screen with recent documents, reading progress and quick access to search](docs/design/welcome-en.png)

**Get started** by dropping a PDF into the window or pressing `Ctrl+O`. Use `Ctrl+K` to find recent documents. Press `Ctrl+Shift+O` to search the outline, then `Shift+Enter` to pin a chapter on the right. On macOS, use `Cmd` in place of `Ctrl`.

**Try the sample PDF.** On your first visit, select **Open sample PDF**. In the [four-page guide](docs/examples/PaperSail-Guide.en.pdf), pin a table on the right and mark your answers on the left. Press `Ctrl+Shift+P` and search for **sample PDF** to return, or **sample Markdown** to try another template with the [source file](docs/examples/PaperSail-Guide.en.md). Each sample is saved locally when you open it and keeps your edits.

---

## 1. Why PaperSail? (Core Advantages)

Pin a figure on the right while you read a paper on the left. Compare two manuals by syncing the scroll position from matching chapters. When your notes are ready, drop Markdown files into the window and choose a template to export them as PDFs.

1. **Visible pages render first**
   - GPUI draws the interface on the GPU, and PDFium parses and renders documents. The icon-only top toolbar adapts to light, dark and custom themes. Hover over an icon to see its name and any assigned shortcut.
   - Ships as a **~28 MB** Windows portable archive alongside native macOS `.dmg`/`.app` and Linux `.tar.gz` packages; its PDF worker schedules tasks across **3 strict priority tiers** (**P0 visible pages & live interaction > P1 thumbnails & chapter anchors > P2 full-text search & annotation scan**) and switches automatically to bounded tile caching at high zoom.
   - **Release Performance Targets**: First sharp page on a 10 MB / 100-page text PDF in `P95 ≤ 1.5 s`, prefetched scrolling frame interval `P95 ≤ 20 ms`, and `≤ 350 MiB` private RAM across a 300-page text sample.

2. **Purpose-Built Split Reference Workspace for Papers & Manuals**
   - **Compare PDFs** side by side and sync scrolling from matching passages. Search open PDFs with `Ctrl+Shift+F` and organize each project's documents in collapsible, color-coded tab groups.
   - **Read long documents** using printed page numbers, internal link previews and automatic margin cropping. Press `Ctrl+Shift+C` to copy a passage with wrapped lines and common word breaks repaired.
   - **Pinned Split Reference Pane:** Pin any outline entry, internal PDF link, or search hit to a side-by-side reference pane with independent zoom and scrolling — inspect figures, equations, or pinout tables without losing your main reading position.
   - **4-in-1 Resizable Sidebar & Full Session Restore:** Combines Outline (with same-page multi-anchor chapter tracking), Bookmarks, Page Thumbnails, and Document Annotations in one panel; step through jump history via `Alt+←` / `Alt+→` or **mouse side buttons (X1 / X2)**, and restore tabs, scroll offsets, zoom, and reference panes on relaunch or `Ctrl+Shift+T` (`Cmd+Shift+T` on macOS).

3. **Offline Dictionary × Streaming AI Translation × Dual-Engine OCR Loop**
   - **Sub-100ms Offline Lookup:** Bundles `SumatraDict` with a compact sorted binary-search index (`P95 ≤ 100 ms`), English lemma matching, phonetics, and priority custom UTF-8 TSV glossaries.
   - **AI Selection Translation & Clear Region OCR:** Streams translations from OpenAI, DeepSeek, OpenRouter, or local Ollama after normalizing PDF line breaks and hyphens. Region capture (`Alt+S`) dims only the outer area so formulas and tables stay 100% sharp inside the selection, offering **one-click switching between native offline Local OCR** (Windows WinRT / macOS Apple Vision / Linux Tesseract CLI) **and multimodal AI Vision**.
   - **Direct PDF Note Loop:** Edit or review results in place, compare against the source text/image, and **save directly as an anchored PDF note** on the page (with `Ctrl+Z` / `Cmd+Z` undo and original file write-back).

4. **Reversible Annotations, Resizable Text Boxes & Document Organizer**
   - Includes 6-color text markups (highlight, underline, squiggly, strikethrough), vector ink, shapes, sticky notes, and **freeform inline text boxes** with per-box font/size controls, built-in cross-platform color picker support, and draggable left/right resize handles with live re-wrapping.
   - Stores up to **3 reusable handwritten signature slots**, imports PNG/JPEG stamps, preserves existing interactive form values, saves annotated copies or atomically writes back to the original PDF, and includes page reorder/rotate/merge/per-page split plus non-blocking native printing (Windows Print Dialog, macOS Cocoa Print, Linux XDG Desktop Portal / `lp`).

5. **Built-In Markdown → Typst / PDF Publishing Studio**
   - Batch-converts `.md` / `.markdown` queues with six bilingual templates, custom `.typ` / `.zip` template management (with Zip Slip guards and `--font-path` font loading), lossless YAML frontmatter write-back, offline `2x`/`3x` Mermaid diagram rendering, concurrent remote image caching, and clickable in-PDF heading anchors — with one-click SHA-256-verified Typst downloads on Windows, macOS, and Linux.
   - Automatically opens the output or **hot-reloads the open PDF tab in place** while preserving page position and zoom (blocking reloads if unsaved annotations are present).

6. **Offline-First Core, Native Secret Protection & Verified Delta Updates**
   - Core reading, search, markup, signatures, dictionary lookup, native Local OCR, and local typesetting run **100% offline with zero telemetry**.
   - Unsaved annotation drafts and AI API keys are encrypted locally using **Windows DPAPI** on Windows or **`ChaCha20-Poly1305` (Keychain / Secret Service / `0600` keyfile)** on macOS and Linux — never stored in plaintext configuration files.
   - Supports concurrent chunked delta updates with SHA-256 verification, cross-platform `ring` `ECDSA P-256` manifest signatures, and live customization of 40+ keyboard shortcuts (automatically defaulting to `Cmd` on macOS).

### Capabilities & Performance Targets at a Glance

| Pillar | Architecture / Approach | Key Targets & Highlights |
| --- | --- | --- |
| **UI & Rendering Core** | Rust + GPUI 0.2.2 + PDFium + `lopdf` + `lyon` | Cross-platform native GPU UI, embedded SVG icons; 4 layouts + Zen mode + themes/picker |
| **Speed & Footprint** | 3-tier priority async worker + bounded tile cache | `~28 MB` Windows ZIP · `P95 ≤ 1.5 s` first page · `P95 ≤ 20 ms` scroll · `≤ 350 MiB` RAM (300p) |
| **Reference & Navigation** | Split reference pane + 4-in-1 sidebar + history | Independent zoom/scroll; same-page anchor tracking; mouse X1/X2 back/forward; session restore |
| **Lookup, AI & OCR** | `SumatraDict` + OpenAI-compatible + Local OCR / Vision | `P95 ≤ 100 ms` lookup; WinRT / Apple Vision / Tesseract offline OCR; 1-click AI Vision retry |
| **Markup & Page Tools** | Vector ink/shapes + reflow text boxes + `lopdf` | 6-color markups, 3 signature slots, form preservation, reorder/rotate/merge/split, native print |
| **Markdown Publishing** | `comrak` AST + offline Mermaid CDP + `Typst` | Lossless frontmatter write-back, `2x`/`3x` Mermaid, auto Typst setup on all 3 OSes, hot reload |
| **Privacy & Updates** | Offline-first + DPAPI / Keychain / Secret Service + `ring` | 90-day draft pruning, encrypted `ai-secret.bin`, SHA-256 / `ECDSA P-256`, 1-click restart |

![PaperSail Native Architecture & 3-Tier Priority Scheduling](docs/design/architecture-overview-en.svg)

---

## 2. Feature Deep Dive

### 2.1 Multi-Tab Reading, Smart Navigation & Split Reference Pane

![PaperSail split reference pane showing Page 2 on the left and Page 1 pinned on the right with independent zoom and a draggable scrollbar](docs/design/reference-reading.png)

#### Reorder tabs

Drag a tab along the tab bar and release it at the insertion line. Drop it in empty space or on **End**, which appears at the far right while dragging, to put it last. When tabs overflow, hold the dragged tab over either arrow to reveal hidden tabs. Press `Esc` to cancel.

Drop on either side of a grouped tab to join its group at the insertion line. The line takes the group's color. Drop on the left edge of the group heading to place the tab before the entire group, or beside an ungrouped tab to leave a group.

Press `Ctrl+Shift+PageUp` or `Ctrl+Shift+PageDown` to move the current tab left or right. Grouped tabs move within their group. Ungrouped tabs step over an adjacent group in one move. Reordering keeps the current document and split view open. With session restore enabled, the new order survives a restart.

**All tabs** at the right of the tab bar includes documents in collapsed groups. Use `↑` / `↓` to select a tab, `PageUp` / `PageDown` to move faster, and `Enter` to open it. A dot on a collapsed group means it contains unsaved annotations.

#### Compare two documents

Open both PDFs and drag the second tab onto the reading area, or right-click it and choose **Read in right pane**. Scroll, turn pages and zoom independently. Click the zoom percentage in the right pane to return to 100%. Drag the divider to resize the panes, or double-click it to split the space evenly. Use **Swap documents** to select text or annotate the other PDF in the main pane.

Drag a third tab onto the reading area to replace the right document while keeping the main pane's zoom and width. Clicking a different tab ends the comparison. Closing the split leaves both tabs open and restores any previously pinned reference page.

To compare editions with different front matter, line up the two passages first and turn on **Sync scrolling** in the right toolbar. Moving either pane preserves the starting offset in pages and the position within each page. Turn sync off and realign when a chapter changes length.

#### Find a passage and keep related PDFs together

- **Search open PDFs** with `Ctrl+Shift+F`. Start with selected text or type a query. Results show the folder, page and surrounding text, with numbered matches on the same page. Move between hits with `↑` / `↓`, switch documents with `Ctrl+↑` / `Ctrl+↓`, and press `Enter` to jump. Use `Tab` to reach the case and whole-word filters, then press Space to toggle them. Press `Esc` to return to the previous control. Search uses the text layer of unlocked PDFs. Each tab gets a share of the 5,000-hit budget. A `+` means the list was truncated. Narrow the query or use `Ctrl+F` in that document.
- **Create a tab group** from a tab's context menu. Choose a name and color, then drag other tabs onto the group heading. Click the heading to collapse it or right-click to rename, recolor, ungroup or close it. `Ctrl+Shift+T` restores a group closed together. Startup session restore preserves group membership and collapsed state.
- **Resume reading.** The welcome screen lists recent files. Click the folder icon to locate the original. When reading positions are saved, the welcome screen and Quick Open show your last page and reading progress. Remove a single entry under **Settings → Files & privacy**. The PDF and bookmarks stay intact. Open tabs keep their place. Reopening the file or restoring its closed tab adds it back to the list.
- **Quick Open.** Press `Ctrl+K` to search open and recent PDFs by file name or path. You can paste a quoted path copied from Windows. Select another loaded tab and press `Enter` to switch to it or `Shift+Enter` to read it alongside the current PDF.
- **Search the outline.** Press `Ctrl+Shift+O` to find a section, including collapsed headings. Combine parent and child terms such as `Part 3 Notes` to distinguish headings with the same name. Press `Shift+Enter` to pin a section in the same-document reference pane.

#### Read by printed page number

- Press `Ctrl+G`. A number selects a physical PDF page. Type a label such as `iv` or `A-12`, or use `@1` for printed page 1. If the file has no labels, go to a known page, choose **Calibrate** and enter its printed number. Reset calibration to use the PDF labels again. The offset stays in local reading history. Press `Tab` to cycle through the modes. Enter `=1` to assign printed page 1 to the current page, or `=` to clear the calibration.
- Hover over an internal link to preview its destination without moving the current page. External links are never fetched for previews.
- Turn on **Auto-crop margins** in the reading layout menu or command palette. It fits the content to the pane, leaves some padding and temporarily shows the entire sheet for drawing and note placement. The original PDF and print output are unchanged.

#### Layouts and navigation

- **Multi-Tab Workspace & Four Reading Layouts:**
  - Open multiple PDFs across tabs with drag/context-menu management (close others, close to the right, copy path, reveal in Explorer) and `Ctrl+Shift+T` to reopen recently closed tabs.
  - Switch between **Continuous scrolling (`Ctrl+1`)**, **Single page (`Ctrl+2`, wheel turns pages while `Alt+Wheel` scrolls within zoomed pages)**, **Two-page facing (`Ctrl+3`)**, and **Two-page with separate cover (`Ctrl+4`)**, alongside **Fullscreen (`F11`)** and toolbar-free **Zen mode (`Ctrl+Shift+J`)**.
- **Pinned Split Reference Pane:**
  - Right-click any **outline item, internal document link, or search result** and choose **Open in reference pane**, or pin the current page from the toolbar / command palette.
  - Zoom and scroll each side independently. Drag a magnified reference page or use its horizontal and vertical scrollbars to inspect details. With **Remember reading position** enabled, reopening a PDF restores the pinned page, zoom, scroll position and divider. Unpin before closing to reopen the document in a single pane.
- **4-in-1 Resizable Navigation Sidebar (`F12`):**
  - Drag the right divider to resize (from 216 px up to adaptive limits) across four tabs:
    1. **Outline** — Expand or collapse all branches. The outline follows the current heading or its closest visible parent, even when several headings share a page. Scroll the outline independently to browse other sections.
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

**Smart copy** (`Ctrl+Shift+C`) joins wrapped lines, cleans up spacing and repairs common English word breaks. For example, `inter-` followed by `national` on the next line becomes `international`. Use `Ctrl+C` to keep the extracted line breaks for code, tables or identifiers. Both actions respect PDF copy permissions and run locally.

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

- **OpenAI-Compatible Providers & Native Key Vault:**
  - Configure in **Settings (`Ctrl+,` / `Cmd+,` on macOS) → AI & Translation** using one-click presets for **OpenAI**, **DeepSeek**, **OpenRouter**, and **Ollama (`http://127.0.0.1:11434/v1`, no API key required)**, or any OpenAI-compatible Base URL with a built-in latency connection test.
  - API keys are encrypted per user inside `ai-secret.bin` (**Windows DPAPI** on Windows, **Keychain / Secret Service / `0600` keyfile + `ChaCha20-Poly1305`** on macOS and Linux) and never written in plaintext to `preferences.json`.
- **Streaming Selection Translation (`Alt+T` / Floating Toolbar / Context Menu):**
  - Automatically cleans PDF line breaks and hyphenated wraps before sending; supports **Auto (ZH ↔ EN)**, **Simplified Chinese**, **English**, and custom system prompts.
  - Features live token streaming, cancellation, forced re-translation, and an in-session **32-entry LRU cache**.
- **Clear Region Capture & Dual-Engine OCR (`Alt+S`):**
  - Only dims the area outside your drag box so the **captured region remains 100% clear and unobstructed** for aligning subscripts, tables, or circuit labels.
  - Export or copy crisp `150 DPI` / `300 DPI` PNGs directly, or click **Recognize text** / **Translate screenshot** (rendered sharply at 240–300 DPI, clamped at `2048 px` max edge):
    - **Native Local OCR (Default):** Runs **100% offline** via Windows WinRT `OcrEngine`, macOS **Apple Vision (`VNRecognizeTextRequest`)**, or Linux **`tesseract` CLI**, with smart CJK whitespace normalization (removing inter-character gaps while preserving English word spacing) and selectable OS language packs.
    - **Multimodal AI Vision:** Sends the crisp PNG directly to a multimodal vision model (optionally configured separately under **Vision model name**), ideal for **math equations, dense multi-column tables, diagrams, and scans**.
  - **One-Click Engine Retry:** If Local OCR struggles with formulas or layout, click the engine badge in the result header to re-run the exact same capture with AI Vision immediately.
- **Popup / Docked Sidebar & One-Click PDF Note:**
  - Drag the title bar of a translation or OCR popup to uncover the source. Press `Esc` while dragging to return it to its previous position. Switching languages or retrying keeps the position you chose.
  - Pin results in a **resizable right sidebar (260–560 px)** or unpin to return to the popup. Expand the source text or image, edit the result directly, and browse the last 10 entries in the sidebar.
  - Click **Save as note** to anchor the final text onto the PDF page as a native annotation note (undoable with `Ctrl+Z` and saved back with the document).

---

### 2.4 Full Annotations, Signatures & Document Organizer

![PaperSail dark Zed workspace with multiple tabs, page thumbnail sidebar, and annotation & signature tools panel](docs/design/reader-workspace.png)

- **Multi-Color Text Markups:**
  - Apply **Highlights, Underlines, Squiggly lines, and Strikethroughs** across 6 curated colors; click any existing markup to recolor or press `Delete` to remove it.
- **Vector Ink, Shapes & Resizable Inline Text Boxes:**
  - Draw **Freehand ink, Rectangles, Ellipses, and Arrows** in 4 ink colors (Black, Vermilion, Indigo, Pine) with Thin (`1.4 pt`) or Thick (`2.8 pt`) stroke weights.
  - Insert **Sticky notes (`Ctrl+Shift+N`)** and **Freeform text boxes** with per-box font family & size selection, preset swatches + a built-in cross-platform color picker (24 presets, `#RRGGBB`, and RGB channel steppers), and **draggable left/right resize handles with live text re-wrapping**.
- **Handwritten Signatures & Image Stamps:**
  - Draw signatures on the built-in pad, save up to **3 reusable signature slots** in Settings for 1-click placement, or import transparent/white-background PNG and JPEG signature stamps.
- **Sidebar Annotation List, Summary Export & Reversible Saving:**
  - Multi-step `Ctrl+Z` / `Ctrl+Y` undo & redo across edits; filter all document annotations in the sidebar by **All / Marks / Notes / Graphics** and export a plain-text summary.
  - Preserves existing interactive PDF form field values on export; supports **`Ctrl+S` Save annotated copy** and **Save to original file** (atomic temp-file replacement with external modification checks and password-protected PDF unlocking).
- **Document Organizer & Non-Blocking System Print:**
  - Click the wrench in the top toolbar to open **Document tools** for:
    - **Document properties:** Inspect metadata, page count, PDF version, permissions, and copy the file path.
    - **Organize pages:** Reorder or drop pages with custom expressions (e.g., `3,1-2,6-4`), rotate `0° / 90° / 180° / 270°` clockwise, append/merge additional PDFs, or **split into one PDF per page**.
    - **Non-blocking print (`Ctrl+P` / `Cmd+P`):** Choose **Fit to paper** or **Actual size** and toggle annotation printing; opens the Windows print dialog, native macOS print sheet, or Linux XDG Desktop Portal print dialog (`lp` fallback) without freezing reading.

---

### 2.5 Markdown → Typst / PDF Publishing Studio

![PaperSail’s Markdown workspace showing a three-file queue, six template previews, document metadata and page settings](docs/design/markdown-converter.png)

PaperSail includes a complete native **Markdown → Typst / PDF** publishing pipeline right inside the app:

![Markdown → Typst / PDF Publishing Pipeline](docs/design/md2typst-pipeline-en.svg)

- **Four Entry Points & Batch Conversion Queue:**
  - Drag and drop `.md` / `.markdown` files onto the window, or launch the converter from the Welcome screen, Document Tools panel, or Command Palette (`Ctrl+Shift+P`).
  - Queue multiple files with live Mermaid & image counts, convert individually or in batch, and inspect timings/diagnostics under **Logs & Diagnostics**.
- **Six Bilingual Templates & Custom Library**
  - Hover over a built-in template to enlarge its sample page. The previews work without Typst. After adding files, click **Change template** to choose a layout for the whole queue.

| Template ID | English Name | Simplified Chinese | Best Suited For |
| --- | --- | --- | --- |
| `formal-spec` | **Formal Spec / Manual** | 正式规格书 / 手册 | Architecture specs, product manuals, technical whitepapers, formal deliverables |
| `tech-doc` | **Modern Tech Doc** | 现代技术文档 | API references, developer guides, engineering notes with heavy code blocks |
| `brief-report` | **Brief Report / Minutes** | 简洁汇报 / 纪要 | Weekly reports, review minutes, concise summaries, and one-pagers |
| `ink-essay` | **Ink Essays** | 墨韵随笔 | Misty ink ridges, vermilion accents, centered chapter titles and serif body text for essays |
| `research-paper` | **Research Paper** | 学术论文 | Burgundy journal masthead, numbered sections and three-line tables for papers and reports |
| `field-notes` | **Field Notes** | 自然手记 | Botanical cover art, moss-green headings and sans-serif text for journals and reading notes |

  - Import standalone `.typ` files or `.zip` bundles under **Templates** (protected against Zip Slip & path traversal, with automatic `--font-path` injection for bundled fonts), duplicate and customize built-ins, export `.zip` packages, or use generic `.typ` templates in compatibility mode.
- **Visual YAML Frontmatter Editing & Lossless Write-Back**
  - Enter one to four lengths with units for the margins. For example, `2cm 24mm` applies 2 cm at the top and bottom and 24 mm on each side. Leave the field blank to use the template defaults. Conversion and write-back take you to the affected file if a margin needs correction.
  - Automatically parses frontmatter and leading H1 headings for cover pages, TOC depth (1–4), subtitles, authors, and dates; writes edits back to the source Markdown while preserving multi-line YAML lists (`tags`), nested maps, comments, and `CRLF/LF` line endings.
- **Rich Markdown, Offline Mermaid & Complete Image Pipeline:**
  - **Offline Mermaid Rendering:** Bundles `tools/mermaid.min.js.gz` and reuses a single headless Edge/Chrome CDP session across batches to capture `2x` / `3x` diagrams fitted cleanly by aspect ratio, with read timeouts and graceful code-block fallback.
  - **Rich Elements:** Supports CJK-balanced multi-page tables, task lists, footnotes, GFM callouts (`NOTE`/`TIP`/`IMPORTANT`/`WARNING`/`CAUTION`), and common LaTeX-to-Typst math expressions.
  - **Complete Image Pipeline:** Resolves relative paths, `file:///` URLs, inline `data:image/` Base64/SVG, and concurrent downloading of remote `http(s)://` images via WinHTTP (Windows) or `ureq` + `rustls` (macOS/Linux), validated by magic bytes with URL-hash caching and clickable link fallbacks; automatically promotes large paragraph images to centered non-breakable blocks and honors Obsidian `![[...]]` / `|width` hints.
  - **Clickable In-PDF Anchors:** Emits `<md-h-N>` Typst labels so `#slug`, percent-encoded headings, and duplicate `-1`/`-2` anchors jump accurately inside the PDF, while dead relative links degrade cleanly to plain text.
- **Lean Typst Discovery, One-Click Setup & In-Place Hot Reload:**
  - `typst` is omitted from the main download to stay compact; PaperSail probes `PAPERSAIL_TYPST_BIN` / configured path → portable `tools` → user data `tools` → `PATH`, or downloads and SHA-256 verifies the official Typst release archive for your OS/architecture inside the app.
  - Automatically opens the resulting PDF or **hot-reloads an already-open tab in place** at the exact same scroll position and zoom (tabs with unsaved annotations are protected from overwrite).

**Batch conversion** uses one template for the queue. Check the output folder before running it. A successful conversion replaces the existing PDF of the same name. Conflicting destinations, unsaved edits and pending recovery drafts block replacement. Press `Esc` to cancel the queue. Completed files remain available. Use **Retry failed** after correcting errors.

---

## 3. Install & Download

### System Requirements
- **Windows:** **64-bit Windows 10 or 11** (`x64`), zero external runtime prerequisites.
- **macOS:** **macOS 12 Monterey or later** (Apple Silicon `arm64` and Intel `x64`), bundling `libpdfium.dylib` and Apple Vision Local OCR.
- **Linux:** **64-bit Linux (`x64` / `arm64`, X11 or Wayland)**; self-contained core runtime. For offline local OCR on Linux, install `tesseract-ocr` and language data (e.g. `tesseract-ocr-eng`, `tesseract-ocr-chi-sim`).
- **Optional Tools:** `typst` (downloadable inside the app) and Chrome / Edge / Brave / Chromium are only needed when using Markdown → PDF conversion or Mermaid diagram rendering.

### Download Options

| Platform | Package | Download & Details |
| --- | --- | --- |
| **Windows x64** | **Installer EXE (Recommended)** | [**Download `PaperSail-windows-x64-setup.exe`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64-setup.exe)<br />Guided setup with custom directory selection, Start Menu / Desktop shortcuts, Windows **Installed apps** uninstallation, and `/VERYSILENT` silent deployment. |
| **Windows x64** | **Portable ZIP (~28 MB)** | [**Download `PaperSail-windows-x64.zip`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64.zip)<br />Extract and run `PaperSail.exe` (keep `pdfium.dll`, `vcruntime140.dll`, `dictionaries\`, `tools\`, and `licenses\` alongside it). |
| **macOS Apple Silicon** | **DMG / `.tar.gz`** | [**Download `PaperSail-macos-arm64.dmg`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-arm64.dmg) · [**`.tar.gz`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-arm64.tar.gz)<br />Drag `PaperSail.app` to Applications. Ad-hoc signed (right-click → Open or allow in Privacy & Security if prompted by Gatekeeper). |
| **macOS Intel** | **DMG / `.tar.gz`** | [**Download `PaperSail-macos-x64.dmg`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-x64.dmg) · [**`.tar.gz`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-x64.tar.gz)<br />Intel Mac `PaperSail.app` disk image and archive. |
| **Linux x64 / arm64** | **Portable `.tar.gz`** | [**Download `PaperSail-linux-x64.tar.gz`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-linux-x64.tar.gz) · [**`PaperSail-linux-arm64.tar.gz`**](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-linux-arm64.tar.gz)<br />Extract and run `./papersail` (keep `libpdfium.so`, `dictionaries/`, `tools/`, and `licenses/` beside it; includes `papersail.desktop` and app icon). |

> Browse full release notes and checksums on [GitHub Releases](https://github.com/willimt/PaperSail/releases). Configure default PDF association anytime under **Settings → Files & privacy** (opens Windows Default Apps, shows Finder steps on macOS, or installs `.desktop` + runs `xdg-mime` on Linux).

### Environment Variables (Optional)

| Variable | Purpose |
| --- | --- |
| `PAPERSAIL_DATA_DIR` | Override user data directory (default: `%LOCALAPPDATA%\PaperSail` on Windows, `~/Library/Application Support/PaperSail` on macOS, `$XDG_DATA_HOME/PaperSail` or `~/.local/share/PaperSail` on Linux; must be an absolute path) |
| `PAPERSAIL_PDFIUM_LIB` | Explicit absolute path to `pdfium.dll` / `libpdfium.dylib` / `libpdfium.so` |
| `PAPERSAIL_DICTIONARY_PACK` | Override bundled `dictionaries/sumatra-text-v1.pack.gz` with a custom dictionary pack path |
| `PAPERSAIL_TYPST_BIN` | Explicit path to `typst` / `typst.exe`, taking precedence over automatic discovery |
| `PAPERSAIL_MERMAID_BROWSER` | Explicit Chrome / Edge / Brave / Chromium executable path for offline Mermaid rendering |
| `PAPERSAIL_MERMAID_JS` | Override bundled `tools/mermaid.min.js.gz` script path |
| `PAPERSAIL_TESSERACT_BIN` | Explicit path to `tesseract` binary on Linux (defaults to searching `PATH`) |
| `PAPERSAIL_UPDATE_PUBKEY` | Compile-time Base64 ECDSA P-256 public key enabling mandatory update manifest verification |

---

## 4. Settings & Shortcuts

![PaperSail native Settings window featuring Appearance, Reading, Annotations, Dictionary, Files & privacy, Keyboard shortcuts, and Updates & About](docs/design/native-settings-window.png)

Press `Ctrl+,` to open the native Settings window. Its top search bar filters categories and shortcuts live by **action name or key chord** (e.g., `ctrl+s`, `Shift+Tab`, `Ctrl+Wheel`).

### All 8 Settings Categories

| Category | Key Options |
| --- | --- |
| **Appearance** | 4 palettes (**Zed**, **Mist Blue**, **Warm Ink**, **Custom** with editable surface & accent colors), System/Light/Dark mode (PDF pages keep original paper colors), **Simplified Chinese / English** UI, and any system UI font at 8–16 pt |
| **Reading** | Default layout (Continuous / Single / Facing / Cover), default zoom (75% / 100% / 125% / 150%), Enhance text contrast, LCD subpixel text rendering, remember reading position, restore tabs on startup |
| **Annotations & Signatures** | Default highlight color (Yellow / Green / Pink), pen ink color (Black / Vermilion / Indigo / Pine) & width (Thin / Thick), **3 handwritten signature slots** with built-in capture pad |
| **Dictionary & Lookup** | Double-click English word lookup toggle, bundled dictionary pack management, match base forms (lemmas), show phonetics, import/remove priority UTF-8 TSV glossaries |
| **AI & Translation** | One-click presets (OpenAI / DeepSeek / OpenRouter / local Ollama), Base URL, encrypted API key controls, model & optional vision model, latency connection test, default target language, floating selection toolbar toggle, sidebar dock toggle, **OCR engine (Local OCR / AI Vision)** & local language selector, custom system prompt & timeout |
| **Files & Privacy** | Open local data folder, default PDF association helper (Windows / macOS / Linux), remove individual recent documents or clear reading history, inspect and prune unused encrypted annotation drafts |
| **Keyboard Shortcuts** | Grouped shortcut browser, **click-to-record rebinding**, scope-aware conflict detection with 1-click replace, individual clear/reset & reset all |
| **Updates & About** | Automatic update check toggle, manifest URL, scrollable Release Notes card, **Skip this version**, toolbar update icon (a dot on Settings in narrow windows), concurrent delta update install + **Restart now**, GitHub repository link, and third-party license viewer |

### Essential Shortcuts & Mouse Controls

> Defaults below list `Ctrl+` for Windows / Linux (macOS uses `Cmd+` for primary shortcuts) and can be customized anytime under **Settings (`Ctrl+,` / `Cmd+,`) → Keyboard shortcuts**.

#### Files, Tabs & Workspace
| Action | Default Binding |
| --- | --- |
| Open PDF / close tab / reopen closed tab | `Ctrl+O` / `Ctrl+W` / `Ctrl+Shift+T` |
| Next tab / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Move current tab left / right | `Ctrl+Shift+PageUp` / `Ctrl+Shift+PageDown` |
| Quick open / search outline | `Ctrl+K` / `Ctrl+Shift+O` |
| Compare documents / manage groups | Right-click a tab |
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
| Search all open PDFs / smart copy | `Ctrl+Shift+F` / `Ctrl+Shift+C` |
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
- **100% Local Offline Core:** PDF opening, password unlocking, rendering, full-text search, markup, signatures, dictionary lookup, native Local OCR (WinRT / Apple Vision / Tesseract), and local Markdown/Mermaid typesetting run strictly on your machine with **zero telemetry**.
- **Only 4 Explicit On-Demand Network Triggers:**
  1. Manual or scheduled update checks and chunk downloads (toggleable in Settings);
  2. Clicking **Download Typst** inside the Markdown converter;
  3. Converting a Markdown document that embeds remote `http(s)://` images;
  4. User-initiated AI translation or AI Vision OCR (remains strictly loopback when pointed at local Ollama).

### Native Secret Encryption & Atomic Storage
- **Encrypted Drafts & AI Key Vault:** Unsaved annotation edits under `drafts/` and AI API keys in `ai-secret.bin` are never stored in plaintext JSON — Windows protects them with **DPAPI (`CryptProtectData`)**, macOS with a **Keychain-backed key + `ChaCha20-Poly1305`**, and Linux with **Secret Service (`secret-tool`, falling back to a `0600` keyfile) + `ChaCha20-Poly1305`**. Drafts untouched for over 90 days are pruned automatically.
- **Configurable Local Data Directory:** Defaults to `%LOCALAPPDATA%\PaperSail` (or `PaperSailData\<SID>` beside a portable Windows launcher), `~/Library/Application Support/PaperSail` on macOS, and `$XDG_DATA_HOME/PaperSail` / `~/.local/share/PaperSail` on Linux (overrideable via `PAPERSAIL_DATA_DIR`), persisted via same-directory temp files and atomic renames.

### Verified Delta Updates & Consistent Launch
- **Concurrent Blocks & Verification:** Portable builds download missing chunks concurrently, reuse `.verified` local blocks, verify every block's `SHA-256` digest, and enforce cross-platform `ring` `ECDSA P-256` manifest signatures when compiled with `PAPERSAIL_UPDATE_PUBKEY`. On macOS and Linux, official feeds check GitHub Releases for new versions and notes, falling back to HTTP 302 redirect parsing if API rate limits (403/429) are hit.
- **One-Click Restart, Auto-Rollback & Taskbar Continuity:** Review Release Notes, skip a version, or click **Restart now** in Settings once staged to flush state cleanly and relaunch into the new version; if a newly activated build fails startup health confirmation twice, PaperSail automatically rolls back to the previous working version and displays a one-time notice. On Windows, a consistent `AppUserModelID` and root-launcher redirection ensure Taskbar, Desktop, and Start Menu pins always open the active version.

---

## 6. Project Structure & Build from Source

### Repository Architecture

```text
PaperSail/
├── src/
│   ├── main.rs                 # Entry point, single-instance IPC (Named Pipe / Unix Socket) & main window
│   ├── reader.rs               # 3-tier priority async PDF worker & cache scheduling
│   ├── pdf/                    # PDFium FFI, text selection, search, forms, page tools & cross-OS print
│   ├── ui/                     # GPUI workspace: tabs, reference pane, sidebars, markup/text boxes, OCR & AI UI
│   ├── icons.rs & color_picker.rs # Embedded SVG icon set & pure-GPUI cross-platform color picker
│   ├── platform/macos_native.m # macOS Cocoa print, Apple Vision OCR & Keychain Objective-C bridge
│   ├── ai/ & src/ai.rs         # OpenAI-compatible streaming client (WinHTTP / ureq), LRU cache & secret store
│   ├── ocr.rs                  # Windows WinRT / macOS Vision / Linux Tesseract offline OCR
│   ├── dictionary/             # SumatraDict sorted binary search, lemmatization & custom TSV loader
│   ├── md2typst/               # comrak AST, lossless frontmatter, offline Mermaid CDP, remote images & Typst
│   ├── settings_ui/            # Native Settings window (8 categories & live shortcut recorder/conflict resolver)
│   ├── shortcuts.rs            # 40+ customizable shortcut actions, Cmd/Ctrl defaults & persistence
│   ├── dpapi.rs & update/      # DPAPI / ChaCha20-Poly1305 encryption, delta updater & ring ECDSA P-256 verify
│   ├── i18n/ & preferences/    # Bilingual EN/ZH-CN strings, palettes & preferences persistence
│   └── session.rs, persistence.rs, association.rs, typography.rs, window_state.rs ...
├── assets/                     # Icons, SumatraDict pack, Mermaid JS, 6 built-in Typst templates & notices
├── docs/                       # Maintainer Guide, Development Plan & screenshots/diagrams (docs/design/)
├── scripts/                    # PDFium fetchers, Windows/macOS/Linux packagers, MSIX & update-feed signing
└── packaging/                  # Windows Inno Setup / AppX, macOS Info.plist, Linux .desktop entry
```

See [Maintainer Guide (Chinese)](docs/README.md) and [Development Plan (Chinese)](docs/开发计划.md) for module details, CI workflows, and update-feed signing.

### Local Build, Tests & Packaging

#### Windows x64 (MSVC Toolchain + Windows SDK)

```powershell
.\scripts\get-pdfium.ps1
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
.\scripts\build-release.ps1   # Outputs dist\PaperSail-windows-x64.zip & setup.exe (requires Inno Setup 6.5+)
```

- Pass `-Offline` to `build-release.ps1` when Cargo dependencies and PDFium are already cached locally.

#### macOS (Xcode Command Line Tools)

```bash
./scripts/get-pdfium.sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
./scripts/package-macos.sh    # Outputs dist/PaperSail-macos-*.dmg & .tar.gz
```

#### Linux x64 (requires `libxcb1-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libwayland-dev`, `libvulkan-dev`, `libfontconfig1-dev`, `libfreetype6-dev`, `libssl-dev`, `pkg-config`; optional `tesseract-ocr`)

```bash
./scripts/get-pdfium.sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
./scripts/package-linux.sh    # Outputs dist/PaperSail-linux-x64.tar.gz
```

---

## 7. Author & Notices

PaperSail is independently built by **willimt** (© 2026 willimt). Every distribution includes `licenses\` with third-party attributions for PDFium, Rust dependencies, and bundled assets (also accessible via **Settings → Updates & About → View licenses**):

- [SumatraDict Source Notice](assets/dictionary/SumatraDict-NOTICE.txt)
- [ECDICT License Notice](assets/dictionary/ECDICT-NOTICE.txt)
- [Mermaid License Notice](assets/mermaid/MERMAID-NOTICE.txt)
