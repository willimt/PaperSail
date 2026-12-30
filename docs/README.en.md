# PaperSail maintenance guide

[Download and get started](../README.en.md) · [User guide](guide.en.md) · [简体中文](README.md) · [Development plan in Chinese](开发计划.md)

[Source map](#source-map) · [Build and test](#build-and-test) · [Overrides](#paths-and-optional-tools) · [Packaging](#packaging) · [Releases](#releases-and-update-feeds)

## Practice files

The [sample loader](../src/ui/practice.rs) embeds the [English PDF](examples/PaperSail-Guide.en.pdf), [English Markdown](examples/PaperSail-Guide.en.md), [Chinese PDF](examples/PaperSail-Guide.pdf) and [Chinese Markdown](examples/PaperSail-Guide.md). Each file is created on demand in the profile’s `examples/` directory. The reader uses `PaperSail-Guide` and the converter uses `PaperSail-Example`, with an extra `.en` for English. This keeps conversion output separate from any annotations in the reading sample. Existing copies stay in place.

To refresh the PDFs, use copies of the Markdown files in a clean folder, **Modern Tech Doc**, A5 paper and Typst 0.14.2. Each PDF should have four pages including the cover. In English, “Pier” occurs twice and the outline query “compare log” matches **Reading log**. In Chinese, “灯塔” occurs twice and the outline query “对照 记录表” matches “共读记录表”. Pin the table, follow the link to the answers and test annotation placement.

## Source map

| Area | Entry points |
| --- | --- |
| Application and session | [Startup](../src/main.rs), [reader](../src/ui.rs), [tabs](../src/ui/tabs.rs), [session](../src/session.rs) and [persistence queue](../src/persistence.rs) manage windows, reading progress and restoration. |
| Rendering | The [worker](../src/reader.rs) schedules tasks in three priority queues. See [PDFium](../src/pdf.rs), [viewport](../src/viewport.rs), [tile rendering](../src/ui/tiles.rs) and [cache](../src/ui/render_cache.rs). |
| Finding documents | [Welcome](../src/ui/welcome.rs), [file labels](../src/ui/file_labels.rs), [command palette](../src/ui/commands.rs) and [pickers](../src/ui/commands/picker.rs) share navigation and measurement rules. |
| Working across documents | [Split view](../src/ui/tabs/split.rs), [groups](../src/ui/tabs/groups.rs), [cross-tab search](../src/ui/tabs/global_search.rs) and [closed tabs](../src/ui/tabs/recently_closed.rs) manage open documents. |
| Reading | [Page labels](../src/ui/page_number.rs), [margin cropping](../src/ui/auto_crop.rs), [link previews](../src/ui/links/preview.rs), [selection](../src/ui/selection.rs) and [reference pane](../src/ui/reference.rs) operate on the active PDF. |
| Navigation and search | [Outline](../src/ui/outline_panel.rs), [scrollbars](../src/ui/scrollbar/overlay.rs), [search UI](../src/ui/search.rs), [matching](../src/pdf/search.rs) and [result order](../src/ui/search/order.rs). |
| Annotations and exports | [Highlights](../src/ui/highlights.rs), [text boxes](../src/ui/markup/text_box.rs), [drafts](../src/ui/highlights/draft.rs), [output checks](../src/pdf/output.rs) and [original replacement](../src/pdf/original.rs). |
| Organization and printing | [Document tools](../src/ui/doc_tools/panel.rs) drive [page operations](../src/pdf/doc_tools.rs) and the [print backend](../src/pdf/doc_tools/print.rs). |
| Settings and language | [Settings](../src/settings_ui.rs), [preferences](../src/preferences.rs), [palettes](../src/preferences/theme.rs), [shortcuts](../src/shortcuts.rs) and [translations](../src/i18n.rs). |
| Offline lookup | The [dictionary loader](../src/dictionary.rs) opens the [SumatraDict snapshot](../assets/dictionary/SumatraDict-NOTICE.txt). See the [index](../src/dictionary/sumatra.rs), [popup](../src/ui/definition.rs), [ECDICT notice](../assets/dictionary/ECDICT-NOTICE.txt) and [preparation script](../scripts/prepare-ecdict.py). |
| Translation and OCR | [AI client](../src/ai.rs), [streaming](../src/ai/http.rs), [capture](../src/ui/snapshot.rs), [OCR](../src/ocr.rs), [result UI](../src/ui/translation.rs), [popup position](../src/ui/translation/popup.rs) and [local secret storage](../src/dpapi.rs). |
| Markdown | [Converter](../src/ui/md2typst/mod.rs), [batch](../src/ui/md2typst/batch.rs), [preview](../src/ui/md2typst/preview.rs), [pipeline](../src/md2typst/pipeline.rs), [front matter](../src/md2typst/frontmatter.rs), [templates](../assets/templates/), [remote images](../src/md2typst/remote_images.rs), [Mermaid](../src/md2typst/mermaid.rs) and [Typst](../src/md2typst/typst.rs). |
| Updates | The [client](../src/update.rs) handles product layouts, file blocks and installation. See [signature verification](../src/update/signature.rs) and [release details](../src/update/github.rs). |

[Architecture and scheduling](design/architecture-overview-en.svg) · [Data and updates](design/security-update-architecture-en.svg) · [OCR](design/ai-ocr-workflow-en.svg) · [Markdown](design/md2typst-pipeline-en.svg)

## Build and test

Use stable Rust with rustfmt and Clippy. Run commands from the repository root. Prepare PDFium for the host architecture first. The setup scripts download and check the library under `vendor/pdfium/`.

### Windows x64

Install the MSVC toolchain, Visual Studio Desktop development with C++ and the Windows SDK. Give each visual check a new absolute data directory to keep sample files separate from any running personal reader.

```powershell
.\scripts\get-pdfium.ps1
$env:PAPERSAIL_DATA_DIR = Join-Path (Get-Location) ".build/reader-test-$([guid]::NewGuid())"
cargo run --locked
```

### macOS and Linux

Install Xcode Command Line Tools on macOS. Ubuntu build dependencies in [CI](../.github/workflows/ci.yml) include `libxcb1-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libwayland-dev`, `libvulkan-dev`, `libfontconfig1-dev`, `libfreetype6-dev`, `libssl-dev` and `pkg-config`. For local OCR on Linux install `tesseract-ocr` and language packs.

```sh
chmod +x scripts/*.sh
./scripts/get-pdfium.sh
mkdir -p .build
export PAPERSAIL_DATA_DIR="$(mktemp -d "$PWD/.build/reader-test.XXXXXX")"
cargo run --locked
```

The profile override leaves paths selected for file writes unchanged. Test annotation saves, reordering and replacement on sample copies. Turn off automatic update checks during visual checks and leave translation unconfigured or use a loopback fixture.

### Standard checks and integration tests

[CI](../.github/workflows/ci.yml) runs on pushes to `main` and pull requests across all three platforms. Windows also checks PowerShell syntax and compiles the C# packaging and signing helpers.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The complete suite also requires Typst and a local Chromium-based browser. With dependencies cached, PDFium available and those tools installed, run the following offline. Set `CARGO_BUILD_JOBS` to `1` if memory is limited.

```sh
cargo test --locked --offline -- --include-ignored --test-threads 2
```

- [PDF fixtures](../src/pdf/fixtures/) cover document operations. The converter tests generate temporary samples for all six templates, cancellation, output conflicts and multipage Mermaid diagrams.
- `cargo test --locked render_template_samples -- --ignored` writes PNGs to `target/template-samples/`. Review them, copy only intended images to `assets/templates/<id>/preview.png` and rebuild.
- `cargo test --locked real_sumatra_english_and_chinese_dictionaries -- --ignored` reconstructs temporary source files from the bundled snapshot, imports and reloads them. Set `PAPERSAIL_TEST_SUMATRA_DIR` to test an existing Sumatra PDF Plus dictionary folder instead.

## Paths and optional tools

| Variable | Purpose |
| --- | --- |
| `PAPERSAIL_DATA_DIR` | Absolute profile path. See [default locations](guide.en.md#local-data-and-network-access). |
| `PAPERSAIL_PDFIUM_LIB` | Absolute PDFium library path. Unset it to verify that bundled libraries load. |
| `PAPERSAIL_DICTIONARY_PACK` | Override `dictionaries/sumatra-text-v1.pack.gz`. |
| `PAPERSAIL_TYPST_BIN` | Select a Typst executable before automatic discovery. |
| `PAPERSAIL_MERMAID_BROWSER` | Select Chrome, Edge, Brave or Chromium. |
| `PAPERSAIL_MERMAID_JS` | Override `tools/mermaid.min.js.gz`. |
| `PAPERSAIL_TESSERACT_BIN` | Select a Tesseract executable on Linux. |
| `PAPERSAIL_UPDATE_PUBKEY` | Optional build-time Base64 ECDSA P-256 public key. |

## Packaging

The [Windows release script](../scripts/build-release.ps1) normally writes to `dist/`. To preserve earlier builds or avoid replacing a running executable, use an isolated output directory. Install Inno Setup 6.5 or later. The commands below package the same runtime files for both distributions.

```powershell
$out = Join-Path (Get-Location) "dist/check-$([guid]::NewGuid())"
.\scripts\build-portable.ps1 -Offline -OutputDirectory $out
.\scripts\build-installer.ps1 -InputDirectory (Join-Path $out 'PaperSail') -OutputDirectory $out
.\scripts\build-update-feed.ps1 -PortableDirectory (Join-Path $out 'PaperSail') -OutputDirectory (Join-Path $out 'update-site')
```

The [portable script](../scripts/build-portable.ps1) packages the executable, PDFium, VC runtime, launcher marker, dictionaries, Mermaid and licenses in `PaperSail-windows-x64.zip`. The [installer script](../scripts/build-installer.ps1) and [Windows packaging files](../packaging/windows/) produce `PaperSail-windows-x64-setup.exe`. The optional [MSIX script](../scripts/package-msix.ps1) uses MakeAppx from the Windows SDK for MSIX and `.appinstaller` files.

On macOS run [package-macos.sh](../scripts/package-macos.sh). On Linux run [package-linux.sh](../scripts/package-linux.sh). They default to the host architecture. For a different target use `--target` with a Rust target triple and matching toolchain and PDFium. Keep build caches, downloaded libraries and packages out of Git as specified in [.gitignore](../.gitignore).

On macOS, the [packaging check](../scripts/check-macos-version.py) uses the Python 3 standard library to read the deployment targets of the executable and PDFium in the app bundle. Packaging stops before signing if either target exceeds `LSMinimumSystemVersion` in [Info.plist](../packaging/macos/Info.plist). When upgrading PDFium, check both architectures and update the system requirements on both home pages.

## Releases and update feeds

1. Update the package in [Cargo.toml](../Cargo.toml) and [Cargo.lock](../Cargo.lock), the four-part [Windows manifest](../packaging/windows/AppxManifest.xml) version, both home pages and both practice files. Regenerate the PDFs before rebuilding. Check fresh and existing practice copies.
2. Write UTF-8 notes in `docs/releases/vX.Y.Z.md` with `## 中文` and `## English` headings in that order. The in-app reader supports headings, lists and plain text. Follow [v1.10.0](releases/v1.10.0.md) and keep the text self-contained for GitHub Releases.
3. Check main CI, version consistency and tag availability. Create a fresh annotated tag on the verified commit. Pushing a version tag starts the [release workflow](../.github/workflows/release.yml). It checks the tag and Cargo version before building and requires nonempty notes for stable releases. Windows publishes an installer and ZIP. macOS publishes DMGs and archives for both architectures. Linux publishes both archives.
4. Stable releases also update the `updates` branch. A manually published release can use the [standalone feed workflow](../.github/workflows/update-feed.yml). Both consume the published ZIP and [GitHub body and UTC date](../scripts/get-release-metadata.ps1). They advance the feed only for a higher version. The [builder](../scripts/build-update-feed.ps1) falls back to the tagged notes if the body is empty.
5. Check the public release, tag target, stable status, notes and eight assets. Verify the version, date, notes and SHA-256 hashes of files and decompressed blocks in `papersail.json`, `folioferry.json` and `manifest.json`. The last two target older launchers with different names and allowed assets. `-PruneUnusedBlocks` keeps blocks referenced by the current and previous versions.

Signing depends on build configuration. For [UpdateFeedSigner.cs](../scripts/UpdateFeedSigner.cs), pair the `PAPERSAIL_UPDATE_PUBKEY` variable with the `UPDATE_SIGNING_KEY` secret and verify the generated `.sig` files. Clients built with the public key require valid manifest signatures. Keep private keys, user data, runtime libraries and local packages outside version control.
