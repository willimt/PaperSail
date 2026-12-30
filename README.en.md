# <img src="assets/icons/PaperSail.png" width="36" alt="Paper boat icon" /> PaperSail [![v1.10.1](https://img.shields.io/badge/v1.10.1-276458?style=flat-square)](docs/releases/v1.10.1.md)

[简体中文](README.md) · **English**　 [User guide](docs/guide.en.md) · [Build and test](docs/README.en.md) · [All releases](https://github.com/willimt/PaperSail/releases)

PaperSail is a native desktop PDF reader. Keep a table in view while you read, look up a term or annotate a passage. You can also turn Markdown files into PDFs.

**Download**　Windows [Installer](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64-setup.exe) / [ZIP](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-windows-x64.zip)　·　macOS [Apple Silicon](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-arm64.dmg) / [Intel](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-x64.dmg)　·　Linux [x64](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-linux-x64.tar.gz) / [ARM64](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-linux-arm64.tar.gz)

![PaperSail in English with the outline on the left, the sample text in the center and a reading log pinned on the right](docs/design/reference-reading-en.png)

## Try the four-page sample

1. Choose **Open sample PDF** on the welcome screen. If you already have recent files, press `Ctrl+Shift+P` and search for “sample PDF”. To open your own PDF, drag it into the window or press `Ctrl+O`.
2. In the sample, press `Ctrl+Shift+O` and type **compare log**. Select **Reading log** and press `Shift+Enter`. The table stays on the right while you turn pages on the left.
3. Follow **Check your answers** on the left. Select the conclusion and press `Ctrl+Shift+H` to highlight it. Press `Ctrl+S` to save an annotated copy.

Hover over a toolbar icon to see its name and current shortcut. These instructions use the defaults. On macOS, use `Cmd` for `Ctrl` and `Option` for `Alt`.

| Sample | Read | Typeset |
| --- | --- | --- |
| English | [Four-page PDF](docs/examples/PaperSail-Guide.en.pdf) | [Markdown](docs/examples/PaperSail-Guide.en.md) |
| 简体中文 | [四页 PDF](docs/examples/PaperSail-Guide.pdf) | [Markdown](docs/examples/PaperSail-Guide.md) |

Choose **Open sample Markdown** in the command palette, then select **Modern Tech Doc** to try the same layout. PaperSail creates local copies on demand and keeps your edits when you reopen them.

## While you read

| Task | How |
| --- | --- |
| Resume or compare | Press `Ctrl+K` to search by name or path. Select another open PDF and press `Shift+Enter` to read both side by side. |
| Find a passage | `Ctrl+F` searches the current PDF. `Ctrl+Shift+F` searches across tabs. `Alt+Left` takes you back after a jump. |
| Navigate | Press `Ctrl+G` to enter a page number or label. `F12` toggles the sidebar with the outline, bookmarks, thumbnails and annotations. |
| Work with a quote | Select text, then use `Ctrl+Shift+C` to join wrapped lines, `Ctrl+Shift+D` for offline lookup or `Alt+T` for your configured translation service. |
| Read a scan | Press `Alt+S` and drag across a region to copy it, save a PNG or recognize text. Drag a translation popup by its title bar to uncover the source. |
| Customize the workspace | Press `Ctrl+,` to choose a theme, adjust fonts and colors or change shortcuts. |

[Tabs and comparison](docs/guide.en.md#tabs-and-comparison) · [Annotations and pages](docs/guide.en.md#annotations-and-pages) · [Capture and translation](docs/guide.en.md#capture-and-translation) · [Markdown to PDF](docs/guide.en.md#markdown-to-pdf)

## Installation and optional tools

| Platform | Installation |
| --- | --- |
| Windows 10 / 11 x64 | Run the installer or extract the entire ZIP and open `PaperSail.exe`. Keep the libraries, dictionaries and tools alongside it. |
| macOS 13.0 or later | Open the DMG for your chip and drag `PaperSail.app` to Applications. Archives are also available for [Apple Silicon](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-arm64.tar.gz) and [Intel](https://github.com/willimt/PaperSail/releases/latest/download/PaperSail-macos-x64.tar.gz). |
| Linux x64 / ARM64 | Extract the archive, enter the `PaperSail` folder and run `./papersail`. X11 and Wayland are supported. For local OCR, install Tesseract and the language packs you need. |

Reading PDFs and previewing the built-in templates work without Typst. You can install Typst from the converter to export PDFs. Rendering Mermaid diagrams also requires a local Chrome, Edge, Brave or Chromium browser.

## Privacy and updates

PDF reading, search, annotations, dictionary lookup and local OCR run on your device. Translation sends selected or recognized text to the service you configure. AI vision sends the selected image region. Update checks, Typst downloads and remote images in Markdown also use the network. Turn off automatic checks in **Settings → Updates & About**. [Local data and network access](docs/guide.en.md#local-data-and-network-access)

**willimt** develops and maintains PaperSail with Rust, GPUI and PDFium. Bundles include third-party notices under `licenses`. [Dictionary sources](assets/dictionary/SumatraDict-NOTICE.txt) · [ECDICT](assets/dictionary/ECDICT-NOTICE.txt) · [Mermaid](assets/mermaid/MERMAID-NOTICE.txt)
