<div align="center">
  <img src="assets/icons/PaperSail.png" alt="PaperSail icon" width="72" />
  <h1>PaperSail</h1>
  <p>A native Windows x64 PDF reader and Markdown typesetting tool built with Rust, GPUI, and PDFium.<br />Read manuals, compare figures, annotate PDFs, and turn Markdown into PDFs with Typst.</p>
  <p>
    <a href="README.md">简体中文</a> ·
    <strong>English</strong> ·
    <a href="#install-on-windows">Download</a> ·
    <a href="https://github.com/willimt/PaperSail/releases/latest">Latest Release</a> ·
    <a href="https://github.com/willimt/PaperSail/issues">Report Issue</a>
  </p>
</div>

---

[Highlights](#highlights) · [Install on Windows](#install-on-windows) · [Shortcuts & Controls](#shortcuts--controls) · [Settings, Privacy & Updates](#settings-privacy--updates) · [Build from Source](#build-from-source) · [Author & Notices](#author--notices)

## Highlights

### Reading & Side-by-Side Reference

![PaperSail split reference pane showing Page 2 on the left and Page 1 pinned on the right with independent zoom and a draggable scrollbar](docs/design/reference-reading.png)

- **Resume reading.** The welcome screen shows recent documents, their folders and saved page numbers. Press `Ctrl+K` to search open tabs and recent files. Combine a folder name and a filename with a space to distinguish identically named documents.
- **Find a chapter.** Press `Ctrl+Shift+O` or click the chapter name in the status bar. Search includes collapsed sections of the embedded outline. Press `Enter` to jump or `Alt+←` to return.
- **Pin a reference.** Press `Shift+Enter` or Shift-click an outline search result to open it beside the current page. Scroll and zoom each pane independently. If opening the reference would crop a page that previously fit, the main pane temporarily fits the page width. Closing the reference restores the original zoom unless you changed it manually.
- **Choose a layout.** Switch between continuous, single-page, facing and facing-with-cover views. Navigate with the scrollbar, outline, bookmarks, thumbnails or internal links. Press `Ctrl+Shift+P`, type a page number or a whole-number zoom such as `125%` (25–400%), then press `Enter`.
- **Priority-scheduled PDF worker:** Visible renders, text selection, link navigation, and saves take priority over background thumbnails and full-text indexing; high zoom levels render through a bounded tile cache.

### Selection, Search & Offline Lookup

![PaperSail smooth rounded text selection highlight with the inline offline English-Chinese dictionary popup](docs/design/offline-lookup.png)

- **Seamless text selection highlights:** Characters and punctuation on the same line unify cleanly to a consistent line height with soft rounded corners.
- **Find in document.** Select up to 256 characters of copyable text and press `Ctrl+F`. Search starts near your current position and wraps to earlier pages. Each result shows a page number, its position among matches on that page, and a short excerpt. Use `↑` / `↓` in the search field to step through results.
- **Region capture.** Select an area to export as a high-resolution PNG or copy it to the clipboard.
- **Offline English lookup & custom glossaries:** Select words or phrases and press `Ctrl+Shift+D` (or enable double-click lookup in **Settings → Dictionary**) for instant definitions from `dictionaries/sumatra-text-v1.pack.gz` (overrideable via `PAPERSAIL_DICTIONARY_PACK`), with support for importing priority UTF-8 TSV glossaries. [Dictionary notice](assets/dictionary/SumatraDict-NOTICE.txt)

### Annotations & Document Tools

![PaperSail dark Zed workspace with multiple tabs, page thumbnail sidebar, and annotation & signature tools panel](docs/design/reader-workspace.png)

- **Rich markup & resizable text boxes:** Add highlights, underlines/strikethrough/squiggly lines, sticky notes, freehand ink, and shapes. Inline text boxes support per-box font choice, preset color swatches, the Windows custom color picker, and left/right edge dragging to resize and re-wrap text.
- **Handwritten signatures, password unlock & saving:** Store up to 3 handwritten signature slots in Settings and stamp them onto pages; unlock password-protected PDFs and save annotated copies (`Ctrl+S`) or write back to the original file.
- **Page organizer & non-blocking print:** Rotate, reorder, delete, or merge pages from the tools panel. The native Windows print dialog runs on a dedicated thread so reading stays responsive.

### Markdown to Typst / PDF Publishing

![PaperSail native Markdown to Typst / PDF converter window with batch file queue, template selector, YAML frontmatter metadata editor, output options, and Typst engine status](docs/design/markdown-converter.png)

Drag UTF-8 `.md` or `.markdown` files into PaperSail, or choose **Markdown to PDF** from the Welcome screen, Document Tools, or the Command Palette. If PaperSail cannot find Typst, click **Download Typst** in the converter or browse to an existing `typst.exe`.

- **Templates and metadata** — Choose one of three built-in templates or import a `.typ` file or `.zip` bundle. The template applies to the whole queue. Set the title, author, and other fields per file. Only **Save to Frontmatter** updates the source file’s YAML header.
- **Output folder** — By default, `report.md` becomes `report.pdf` in the same folder, replacing the existing PDF on success. Choose another folder to keep the previous version. PaperSail checks for conflicting output names in a batch and blocks replacement if the target tab has unsaved edits.
- **Batch conversion and cancellation** — **Convert Current** processes the selected file. **Convert All** runs the queue in order. Press `Esc` to request cancellation and stop the remaining queue. Completed PDFs stay in place. With **Keep .typ and asset folder** enabled, any `.typ` files and `.assets` folders already written remain after cancellation or failure.
- **Troubleshooting** — Check **Logs & Diagnostics** for the affected file and the cause. After fixing the issue, choose **Retry failed** to rerun only failed files. Select cancelled or unstarted files individually and use **Convert Current**.
- **Formatting and assets** — Tables, footnotes, callouts, heading links, and common LaTeX formulas are supported. Keep local images in the source folder or its subfolders. Remote images download automatically and fall back to links on failure. Mermaid renders offline using a local copy of Edge or Chrome. If rendering fails, the PDF retains the code block.

## Install on Windows

Requires **64-bit Windows 10 or 11** with zero external runtime setup.

| Package | Download & Details |
| --- | --- |
| Installer (Recommended) | [Download `PaperSail-windows-x64-setup.exe`](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64-setup.exe)<br />Guided setup with custom directory selection, Start Menu / Desktop shortcuts, Windows **Installed apps** uninstallation, and `/VERYSILENT` unattended installs. |
| Portable ZIP | [Download `PaperSail-windows-x64.zip`](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64.zip)<br />Extract and run `PaperSail.exe` (keep `pdfium.dll`, `dictionaries\`, `tools\`, and `licenses\` alongside the executable). |

> Browse all release notes and checksums on [GitHub Releases](https://github.com/willimt/PaperSail/releases).

## Shortcuts & Controls

Search every command or keybinding live inside **Settings (`Ctrl+,`) → Keyboard shortcuts**.

| Action | Shortcut / Input |
| --- | --- |
| Open PDF / close tab / reopen closed tab | `Ctrl+O` / `Ctrl+W` or middle-click tab / `Ctrl+Shift+T` |
| Next tab / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Search tabs and recent files | `Ctrl+K` |
| Search outline / open selected chapter in reference pane | `Ctrl+Shift+O` / `Shift+Enter` |
| Find text / go to page | `Ctrl+F` / `Ctrl+G` |
| Next / previous match in the search field | `Enter` or `↓` / `Shift+Enter` or `↑` |
| Back / forward in jump history | `Alt+←` / `Alt+→` or Mouse Back / Forward side buttons |
| Bookmark page / look up selection | `Ctrl+D` / `Ctrl+Shift+D` |
| Continuous / single / facing / facing with cover | `Ctrl+1` / `Ctrl+2` / `Ctrl+3` / `Ctrl+4` |
| Zen mode / fullscreen / sidebar | `Ctrl+Shift+J` / `F11` / `F12` |
| Undo / redo annotation edit | `Ctrl+Z` / `Ctrl+Y` |
| Save annotated copy / print | `Ctrl+S` / `Ctrl+P` |
| Command palette / Settings | `Ctrl+Shift+P` / `Ctrl+,` |

| Markdown converter | Shortcut |
| --- | --- |
| Add files | `Ctrl+O` |
| Convert current / all files | `Ctrl+Enter` / `Ctrl+Shift+Enter` |
| Cancel conversion or Typst download, or close the window when idle | `Esc` |
| Close the window | `Ctrl+W` |

## Settings, Privacy & Updates

![PaperSail native Settings window featuring Appearance, Reading, Annotations, Dictionary, Files & privacy, Keyboard shortcuts, and Updates & About](docs/design/native-settings-window.png)

Press `Ctrl+,` to open Settings. Switch between **Simplified Chinese / English**, choose **Zed**, **Mist Blue**, **Warm Ink**, or custom palettes with system/light/dark appearance, and select any installed UI font at 8–16 pt.

- **100% local offline core:** Parsing, rendering, search, annotation editing, word lookup, and local Markdown/Mermaid typesetting run offline; network requests are only made when checking/downloading updates, running the optional one-click Typst download, or fetching remote `http(s)://` images referenced inside a converted Markdown document.
- **Configurable app data directory:** Preferences, reading positions, bookmarks, signatures, and drafts default to `%LOCALAPPDATA%\PaperSail` (override with `PAPERSAIL_DATA_DIR`), accessible under **Settings → Files & privacy**.
- **Recovery drafts.** Windows DPAPI encrypts unsaved annotations on this device. The app prunes inactive drafts older than 90 days at startup. If a PDF you want to replace has a recovery draft, open it to review the draft first or choose another output location. If permissions prevent recovery, reopen with the owner password.
- **Verified incremental updates & one-click restart:**
  - Both installer and portable builds download missing blocks concurrently with SHA-256 verification (and optional Windows CNG ECDSA P-256 manifest signatures when compiled with `PAPERSAIL_UPDATE_PUBKEY`).
  - Once staged, click **Restart now** directly in Settings to flush reading state, handle any unsaved prompt cleanly, and relaunch into the new version.
  - Consistent Windows `AppUserModelID` and root-launcher redirection ensure Taskbar, Desktop, and Start Menu shortcuts always open the active updated version.

## Build from Source

### Local Build & Tests

On Windows x64, install the **stable Rust MSVC toolchain**, Visual Studio **Desktop development with C++**, and the Windows SDK, then run from the repository root:

```powershell
.\scripts\get-pdfium.ps1
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
```

`get-pdfium.ps1` downloads the pinned PDFium release, verifies its SHA-256 digest, and extracts it into `vendor/pdfium/`.

### Release Packaging

Build both the portable archive and Windows installer (requires Inno Setup 6.5+ for the installer):

```powershell
.\scripts\build-release.ps1
```

Artifacts are written to `%LOCALAPPDATA%\PaperSail\Releases\Current` (`PaperSail\PaperSail.exe`, `PaperSail-windows-x64.zip`, and `PaperSail-windows-x64-setup.exe`). Pass `-Offline` when Cargo dependencies and PDFium are already cached. See [Maintainer Guide (Chinese)](docs/README.md) and [Development Plan (Chinese)](docs/开发计划.md) for module architecture, CI workflows, and update-feed signing details.

## Author & Notices

PaperSail is independently built by **willimt** (© 2026 willimt). Every distribution includes `licenses\` with third-party attributions for PDFium, Rust dependencies, and dictionary sources (also accessible via **Settings → Updates & About → View licenses**):

- [SumatraDict Source Notice](assets/dictionary/SumatraDict-NOTICE.txt)
- [ECDICT License Notice](assets/dictionary/ECDICT-NOTICE.txt)
- [Mermaid License Notice](assets/mermaid/MERMAID-NOTICE.txt)
