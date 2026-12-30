# PaperSail user guide

[Download and get started](../README.en.md) · [简体中文](guide.md) · [Build, test and release](README.en.md)

[Navigation](#reading-and-navigation) · [Tabs](#tabs-and-comparison) · [Search](#search-and-dictionary) · [Annotations](#annotations-and-pages) · [Translation](#capture-and-translation) · [Markdown](#markdown-to-pdf) · [Settings](#settings-and-shortcuts) · [Privacy](#local-data-and-network-access)

Start with the [four-page sample](examples/PaperSail-Guide.en.pdf) on the welcome screen. Later, press `Ctrl+Shift+P` and search for “sample PDF” or “sample Markdown”. The two local copies have different file names so you can try exporting the Markdown without replacing your annotated PDF.

![The welcome screen offers Open PDF, Markdown conversion and a practice file](design/welcome-en.png)

## Reading and navigation

Drop a PDF into the window or press `Ctrl+O`. Hover over a toolbar icon to see its name and current shortcut. Press `Ctrl+Shift+P` to find a command or enter a page number. This guide uses the default keys. See [Settings and shortcuts](#settings-and-shortcuts) for macOS modifiers.

- Press `F12` for the outline, bookmarks, page thumbnails and annotations. Drag the right edge of the sidebar to resize it. Expand or collapse all chapters, or scroll through the outline without moving the page.
- Press `Ctrl+D` to bookmark the current page or remove its bookmark. Right-click a bookmark to rename it. Use `Alt+Left` and `Alt+Right` or your mouse’s back and forward buttons to revisit locations after a jump.
- `Ctrl+1` through `Ctrl+4` choose continuous, single-page, facing pages and facing pages with a separate cover. In single-page mode, turn pages with the wheel or hold `Alt` to scroll within a magnified page. `F11` toggles full screen and `Ctrl+Shift+J` toggles Zen mode.
- Hold `Ctrl` and scroll to zoom around the pointer, press `Ctrl++` or `Ctrl+-` to change magnification, and use `Ctrl+0` for 100%. Turn on automatic margin cropping in the reading mode menu to fit the text to the available width. Drawing and note placement reveal the full sheet. Cropping leaves the file and print area intact.

### When printed and PDF page numbers differ

Press `Ctrl+G`. A number selects a page by its position in the file. Labels such as `iv` or `A-12` use the PDF’s embedded numbering. Type `@1` for printed page 1. If the PDF lacks useful labels, go to the page marked 1 and enter `=1` to calibrate it. You can then jump to printed page 35 with `@35`. Enter `=` alone to reset. `Tab` cycles through input modes.

## Tabs and comparison

### Pin a page in the same document

Press `Ctrl+Shift+O` to search the outline, including collapsed chapters. Combine words from a chapter and a subsection, such as **compare log** in the sample. Press `Enter` to jump there or `Shift+Enter` to pin the result on the right. You can also right-click an outline entry, internal link or search result to open it in the reference pane. Hover over an internal link for a preview.

Drag the divider to resize the pane. Zoom independently, drag the magnified page or use the scrollbars. With reading position enabled, PaperSail restores the pinned page, zoom, position and split when you reopen the document.

### Compare two files

1. Open both PDFs. Drag the other tab into the reading area or use its context menu to put it on the right. You can also press `Ctrl+K`, select another loaded document and press `Shift+Enter`.
2. Align the passages and turn on synchronized scrolling. If page 5 on the left corresponds to page 8 on the right, the next pair will be 6 and 9. After an inserted chapter, turn synchronization off, realign and switch it on again.
3. Double-click the divider for equal widths. Swap documents to select or annotate text in the one on the right. Drag a third tab into the reading area to replace the right pane. Selecting another tab ends the comparison and keeps both files open.

### Organize a reading session

- The welcome screen and `Ctrl+K` show recent files. Enable reading position to see progress and page numbers. Quick open accepts names, paths and quoted paths copied from Windows. Use the folder icon next to a recent item to locate its file.
- Tabs use folder names to distinguish files with identical names. The list at the end of the tab strip includes hidden tabs and files in collapsed groups. Navigate with the arrow keys, `PageUp`, `PageDown` and `Enter`.
- Drag a tab to the insertion line. Hover over the arrows to reach hidden positions and press `Esc` to cancel. Use the tab context menu to create, name and color a group. Drop a tab on the group name to join, or beside a member to choose its position. Drop it before the group or beside an ungrouped tab to move it out.
- Click a group name to collapse or expand it. A dot on a collapsed group indicates unsaved annotations. To restore a closed group, press `Ctrl+Shift+T` (`Cmd+Shift+T` on macOS). Startup restoration remembers tab order, groups and collapsed state.

## Search and dictionary

Press `Ctrl+F` to search the current PDF and `F3` or `Shift+F3` to move between matches. Expand the results to see context. Use the case and whole-word filters to narrow a search.

`Ctrl+Shift+F` searches open tabs. Results are grouped by file and show a page, section and excerpt. Use `Up` / `Down` for results, `Ctrl+Up` / `Ctrl+Down` for documents, `Enter` to jump and `Esc` to close. `Tab` reaches the filters and Space toggles them. Tabs share a budget of 5,000 results. A `+` after the count means you can narrow the search or look in a single PDF. Unlock protected files before searching. For a scan with no text layer, try [region OCR](#capture-and-translation).

- `Ctrl+C` keeps extracted line breaks for tables and code. `Ctrl+Shift+C` joins wrapped lines, adjusts spacing and repairs common hyphenated word breaks. Both respect PDF copy permissions.
- Select an English word or phrase and press `Ctrl+Shift+D` or use **Look up** in the context menu. Settings → Dictionary controls double-click lookup, matching base forms and phonetics.
- The [English–Chinese and Chinese dictionaries](../assets/dictionary/SumatraDict-NOTICE.txt) work locally. Import a UTF-8 TSV glossary for priority matches. Each line contains a term, a definition and optional phonetics, separated by tabs.

![Local dictionary entry for lighthouse in the sample PDF](design/offline-lookup.png)

## Annotations and pages

Select text to use the floating toolbar or context menu. Press `Ctrl+Shift+H` for a highlight or choose an underline, squiggle or strikethrough. Click an existing mark to change color or press `Delete` to remove it. Undo with `Ctrl+Z` and redo with `Ctrl+Y` or `Ctrl+Shift+Z`.

- `Ctrl+Shift+N` toggles note placement. Click the page to add a note. `Enter` adds a line, `Ctrl+Enter` applies changes and `Esc` cancels editing. A text box supports font, size and color changes. Drag a side handle to adjust wrapping.
- In **Markup**, select a pen, rectangle, ellipse or arrow and choose a stroke color and width. Draw a signature, save it in one of three reusable slots or place a PNG or JPEG stamp. These marks do not certify a document with a digital certificate.
- Filter annotations in the sidebar. Hover to preview an entry or click to locate it. Once scanning finishes, export the filtered list as plain text.
- `Ctrl+S` saves an annotated copy. To change the original, select **Save to original file** and confirm. Choose a new file name when the original has changed externally, is read-only or has restricted permissions.

![A highlighted conclusion and note in the practice PDF](design/reader-workspace-en.png)

Open **PDF tools** to view properties and permissions or organize pages. The toolbar tooltip reads **Document tools and properties**. The expression `3,1-2,6-4` selects pages 3, 1, 2, 6, 5 and 4 in order. Rotate, append other PDFs, split into individual pages or save a reorganized copy. Use `Ctrl+P` for printing, with choices for fit, actual size and annotations.

## Capture and translation

In **Settings → AI & Translation**, select a preset or supply an OpenAI-compatible endpoint, model and any required API key. You can set a separate vision model, target language, prompt and timeout. A common local Ollama endpoint is `http://127.0.0.1:11434/v1`.

| Task | Action and data sent |
| --- | --- |
| Translate a passage | Select text and press `Alt+T` or click **AI Translate**. PaperSail cleans up line breaks and sends the selection to your chosen service. |
| Save a region | Press `Alt+S` and drag to frame a region. Use `Ctrl+C` to copy, `Ctrl+S` to save a PNG and `Esc` to exit. |
| Recognize text locally | Select local OCR and run text recognition. Windows uses its system OCR engine, macOS uses Apple Vision and Linux uses Tesseract. Install language packs appropriate to the document. |
| Translate a region | With local OCR, the recognized text goes to the translation service. AI vision sends the selected image. Click the engine control in a result to retry with the other engine. |

Drag the popup by its title bar to reveal the source. Press `Esc` during a drag to restore the previous position. Retries and language changes keep your chosen position. You can stop an active request. Pin results on the right to resize the pane, expand the source or revisit the last ten entries. The translation cache holds up to 32 results per session. Review or edit a result and save it as a PDF note, then save an annotated copy.

In a narrow split view, click the translation icon on the right of the tab bar to show or hide the result. Translation continues while the panel is hidden, and you can reopen it to see the result.

[Text, image and OCR flow](design/ai-ocr-workflow-en.svg)

## Markdown to PDF

Drop `.md` or `.markdown` files into the window, or open the converter from the welcome screen, **PDF tools** or the command palette. Search for “sample Markdown” to try it. The [English sample](examples/PaperSail-Guide.en.md) uses **Modern Tech Doc** and A5 paper for four pages including the cover.

![The conversion queue, template and document options](design/markdown-converter-en.png)

### Templates and document settings

Hover over a template to enlarge its sample. You can preview built-in samples without Typst. **Change template** applies to the whole queue. Adjust the title, cover, contents, author, date, paper and margins for each file.

| Template | ID | Suitable for |
| --- | --- | --- |
| Formal Spec / Manual | `formal-spec` | Product manuals and specifications |
| Modern Tech Doc | `tech-doc` | Developer guides and code samples |
| Brief Report / Minutes | `brief-report` | Updates and meeting notes |
| Ink Essays | `ink-essay` | Essays and longer prose |
| Research Paper | `research-paper` | Numbered sections and academic tables |
| Field Notes | `field-notes` | Observations and reading journals |

- Choose a contents depth of one to four. Margins accept one to four lengths with units. For example, `2cm 24mm` gives 2 cm above and below and 24 mm at each side. Leave it blank for template defaults.
- The converter reads YAML front matter and the first level-one heading. Writing back changes the source Markdown and preserves multiline lists, nested fields, comments and line endings. For a trial export, convert without writing back.
- In **Templates**, duplicate a built-in layout, import a `.typ` file or `.zip` with fonts, or export a template bundle. Review the source of external templates before use.

### Conversion and troubleshooting

1. Convert the current document or the entire queue. When prompted, download Typst or point to an existing installation. The bundled Mermaid script uses a local Chromium-based browser. Check **Logs & Diagnostics** for rendering warnings.
2. **Check the output folder. Successful conversion replaces a PDF with the same name.** Conflicting destinations, unsaved annotations or pending drafts can prevent replacement. `Esc` cancels the queue and keeps completed files. After fixing errors, retry the failed items.
3. Check the outline, images and pagination. Supported elements include tables, footnotes, task lists, callouts, common math expressions and heading links. Images may use relative paths, `file:///`, `data:image/`, Obsidian embeds or remote URLs. Remote images use the network and may fall back to links.

[Conversion flow](design/md2typst-pipeline-en.svg)

## Settings and shortcuts

Press `Ctrl+,` to open Settings. Search for a category, feature or shortcut. In a small window, scroll the categories and the content independently.

![Appearance settings for palette, color mode, language and interface font](design/native-settings-window-en.png)

| Category | Controls |
| --- | --- |
| Appearance | Zed, Mist Blue, Warm Ink or a custom palette, system/light/dark mode, English or Simplified Chinese, system fonts and 8–16 pt sizes. PDF pages retain their colors. |
| Reading | Layout and zoom for new documents, text contrast, LCD rendering, reading position and startup restoration. |
| Annotations | Highlight color, pen color and width, three signature slots. |
| Dictionary | Dictionary status, glossary imports, double-click lookup, base forms and phonetics. |
| AI & Translation | Services, models, connection tests, target language, selection toolbar, docking, OCR engine and language. |
| Files & privacy | Data folder, default PDF application, recent items, reading history and drafts. |
| Keyboard shortcuts | Select an editable shortcut to record a new combination, resolve conflicts or restore defaults. Some system and navigation keys are fixed. |
| Updates & About | Automatic checks, manifest URL, release notes, skipping a version, project and third-party notices. |

On macOS, use `Cmd` for most `Ctrl` combinations and `Option` for `Alt`. The default shortcuts for closing and reopening tabs depend on your platform.

| Action | Windows and Linux | macOS |
| --- | --- | --- |
| Close the current tab | `Ctrl+W` | `Cmd+W` |
| Reopen the last closed tab or group | `Ctrl+Shift+T` | `Cmd+Shift+T` |

On all three platforms, switch tabs with `Ctrl+Tab` and `Ctrl+Shift+Tab`. Move tabs left or right with `Ctrl+Shift+PageUp` or `Ctrl+Shift+PageDown`. Group members move within their group. An ungrouped tab moves past an adjacent group in one step. After changing bindings, check the toolbar tips or **Keyboard shortcuts**.

## Local data and network access

- **Files & privacy** opens the active data directory. On Windows this is usually `%LOCALAPPDATA%\PaperSail`. The portable launcher can also use `PaperSailData\<SID>` beside it. macOS uses `~/Library/Application Support/PaperSail`. Linux uses `$XDG_DATA_HOME/PaperSail` or `~/.local/share/PaperSail`.
- Removing a recent item keeps its PDF and bookmarks. Reopening the file lists it again. Unsaved annotations may remain under `drafts/`. Save important work to a PDF before clearing drafts. Treat the entire data directory as personal, including settings, history and signatures.
- Local encryption protects annotation drafts and AI keys. Windows uses DPAPI, macOS uses Keychain and Linux prefers Secret Service with a `0600` key file as a fallback. Reading, search, dictionary lookup and local OCR work offline.
- Connection tests, translation, AI vision, update checks and downloads, Typst downloads and remote images contact the relevant services. Check the chosen endpoint, engine and remote resources before processing sensitive files.
- Under **Updates & About**, turn off periodic checks, read release notes or skip a version. Windows installer and portable builds support block updates and can restart once ready. The official source on macOS and Linux offers release details and download links. See the [maintenance guide](README.en.md#releases-and-update-feeds) for build-time signature options.

[Back to downloads](../README.en.md) · [What changed in this version](releases/v1.10.0.md)
