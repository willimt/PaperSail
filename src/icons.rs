use gpui::{AssetSource, Div, Hsla, SharedString, div, prelude::*, px, rems};
use gpui::{Bounds, Pixels, TransformationMatrix, Window, canvas};
#[cfg(windows)]
use gpui::{font, point};
use std::borrow::Cow;

pub(crate) struct IconAssets;

impl AssetSource for IconAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(svg_for_asset_path(path).map(|s| Cow::Borrowed(s.as_bytes())))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        if path.is_empty() || path == "icons" || path == "icons/" {
            Ok(ALL_GLYPHS.iter().filter_map(|&g| asset_path(g)).collect())
        } else {
            Ok(Vec::new())
        }
    }
}

pub(crate) fn asset_path(glyph: &str) -> Option<SharedString> {
    let ch = glyph.chars().next()?;
    if glyph.len() != ch.len_utf8() || svg_for_codepoint(ch as u32).is_none() {
        return None;
    }
    Some(SharedString::from(format!("icons/{:04x}.svg", ch as u32)))
}

fn svg_for_asset_path(path: &str) -> Option<&'static str> {
    let hex = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
    let code = u32::from_str_radix(hex, 16).ok()?;
    svg_for_codepoint(code)
}

fn paint_icon(glyph: &'static str, bounds: Bounds<Pixels>, window: &mut Window, cx: &gpui::App) {
    if let Some(path) = asset_path(glyph) {
        let color = window.text_style().color;
        let _ = window.paint_svg(bounds, path, TransformationMatrix::unit(), color, cx);
    }
}

/// Use the same artwork for tools on every platform. Several identifiers
/// (notably bookmarks and split view) mean something else in the Windows font.
pub(crate) fn icon(glyph: &'static str, size_px: f32) -> Div {
    const SVG_SCALE: f32 = 1.25;
    // Keep space around the artwork inside fixed-size controls even at 16 pt.
    let s = rems(size_px * SVG_SCALE / 16.);
    let cap = px(size_px * 1.52);
    div()
        .flex_none()
        .size(s)
        .max_w(cap)
        .max_h(cap)
        .flex()
        .items_center()
        .justify_center()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| paint_icon(glyph, bounds, window, cx),
            )
            .size_full(),
        )
}

/// Match the system caption controls on Windows.
#[cfg(windows)]
fn caption(glyph: &'static str, size_px: f32) -> Div {
    div().size_full().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                // Text elements shape before hover styles are resolved.
                // Paint the symbol in the same hover color as its surface.
                let glyph: SharedString = glyph.into();
                let mut run = window.text_style().to_run(glyph.len());
                run.font = font("Segoe MDL2 Assets");
                let line = window
                    .text_system()
                    .shape_line(glyph, px(size_px), &[run], None);
                let origin = point(bounds.center().x - line.width * 0.5, bounds.top());
                let _ = line.paint(origin, bounds.size.height, window, cx);
            },
        )
        .size_full(),
    )
}

/// Render an icon at a fixed logical pixel size, inheriting current text color.
pub(crate) fn icon_px(glyph: &'static str, size_px: f32) -> Div {
    #[cfg(windows)]
    if matches!(glyph, "\u{e921}" | "\u{e922}" | "\u{e923}" | "\u{e8bb}") {
        return caption(glyph, size_px);
    }
    const SVG_PX_SCALE: f32 = 1.3;
    let s = px(size_px * SVG_PX_SCALE);
    div()
        .flex_none()
        .size(s)
        .flex()
        .items_center()
        .justify_center()
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| paint_icon(glyph, bounds, window, cx),
            )
            .size_full(),
        )
}

/// Render an icon scaled with `ui_font_size` with an explicit color.
pub(crate) fn icon_colored(glyph: &'static str, size_px: f32, color: Hsla) -> Div {
    icon(glyph, size_px).text_color(color)
}

macro_rules! icon_svg {
    ($body:literal) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">"##,
            $body,
            r##"</svg>"##
        )
    };
}

macro_rules! icon_svg_filled {
    ($body:literal) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#000">"##,
            $body,
            r##"</svg>"##
        )
    };
}

fn svg_for_codepoint(code: u32) -> Option<&'static str> {
    Some(match code {
        // GlobalNavButton (menu)
        0xe700 => icon_svg!(
            r#"<line x1="4" y1="6" x2="20" y2="6"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="18" x2="20" y2="18"/>"#
        ),
        // QuickNote (sticky note)
        0xe70b => icon_svg!(r#"<path d="M5 4h14v11l-5 5H5z"/><path d="M14 20v-5h5"/>"#),
        // ChevronDown
        0xe70d => icon_svg!(r#"<polyline points="6 9 12 15 18 9"/>"#),
        // ChevronUp
        0xe70e => icon_svg!(r#"<polyline points="18 15 12 9 6 15"/>"#),
        // Edit (pencil)
        0xe70f => icon_svg!(
            r#"<path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/>"#
        ),
        // Add (plus)
        0xe710 => icon_svg!(
            r#"<line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/>"#
        ),
        // Cancel (close X)
        0xe711 => icon_svg!(
            r#"<line x1="5" y1="5" x2="19" y2="19"/><line x1="19" y1="5" x2="5" y2="19"/>"#
        ),
        // Setting (gear)
        0xe713 => icon_svg!(
            r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.26.6.84 1 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>"#
        ),
        0xe71b => icon_svg!(
            r#"<path d="M10 13a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-2 2M14 11a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l2-2"/>"#
        ),
        0xe8ab => icon_svg!(r#"<path d="M3 7h17l-4-4m5 14H4l4 4"/>"#),
        // Pin
        0xe718 => icon_svg!(
            r#"<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16h14v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/>"#
        ),
        // Search
        0xe721 => {
            icon_svg!(r#"<circle cx="11" cy="11" r="7"/><line x1="20" y1="20" x2="16" y2="16"/>"#)
        }
        // Camera / Snapshot
        0xe722 => icon_svg!(
            r#"<path d="M4 7h3l2-2h6l2 2h3a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2z"/><circle cx="12" cy="13" r="3.5"/>"#
        ),
        // Forward (right arrow)
        0xe72a => icon_svg!(
            r#"<line x1="5" y1="12" x2="19" y2="12"/><polyline points="13 6 19 12 13 18"/>"#
        ),
        // Back (left arrow)
        0xe72b => icon_svg!(
            r#"<line x1="19" y1="12" x2="5" y2="12"/><polyline points="11 6 5 12 11 18"/>"#
        ),
        // Refresh
        0xe72c => icon_svg!(
            r#"<path d="M21 12a9 9 0 1 1-2.64-6.36"/><polyline points="21 3 21 9 15 9"/>"#
        ),
        // Lock
        0xe72e => icon_svg!(
            r#"<rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>"#
        ),
        // Library / Book (reading)
        0xe736 => icon_svg!(
            r#"<path d="M2 5a2 2 0 0 1 2-2h6a3 3 0 0 1 3 3v14a2 2 0 0 0-2-2H4a2 2 0 0 1-2-2z"/><path d="M22 5a2 2 0 0 0-2-2h-6a3 3 0 0 0-3 3v14a2 2 0 0 1 2-2h7a2 2 0 0 0 2-2z"/>"#
        ),
        // Remove (minus)
        0xe738 => icon_svg!(r#"<line x1="5" y1="12" x2="19" y2="12"/>"#),
        // Rectangle
        0xe739 => icon_svg!(r#"<rect x="4" y="5" width="16" height="14" rx="1.5"/>"#),
        // CheckMark
        0xe73e => icon_svg!(r#"<polyline points="5 13 10 18 19 7"/>"#),
        // Print
        0xe749 => icon_svg!(
            r#"<polyline points="6 9 6 3 18 3 18 9"/><path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><rect x="6" y="14" width="12" height="7"/>"#
        ),
        // Delete (trash)
        0xe74d => icon_svg!(
            r#"<polyline points="3 6 5 6 21 6"/><path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/>"#
        ),
        // Save (floppy)
        0xe74e => icon_svg!(
            r#"<path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z"/><polyline points="17 21 17 13 7 13 7 21"/><polyline points="7 3 7 8 15 8"/>"#
        ),
        // Command palette
        0xe756 => icon_svg!(
            r#"<rect x="2" y="4" width="20" height="16" rx="3"/><path d="m6 9 3 3-3 3m6 0h5"/>"#
        ),
        // Keyboard
        0xe765 => icon_svg!(
            r#"<rect x="2" y="6" width="20" height="12" rx="2"/><line x1="6" y1="10" x2="6.01" y2="10"/><line x1="10" y1="10" x2="10.01" y2="10"/><line x1="14" y1="10" x2="14.01" y2="10"/><line x1="18" y1="10" x2="18.01" y2="10"/><line x1="7" y1="14" x2="17" y2="14"/>"#
        ),
        // ChevronLeft
        0xe76b => icon_svg!(r#"<polyline points="15 18 9 12 15 6"/>"#),
        // ChevronRight
        0xe76c => icon_svg!(r#"<polyline points="9 18 15 12 9 6"/>"#),
        // InkingTool / Brush
        0xe76d => icon_svg!(
            r#"<path d="M18.37 2.63a2.12 2.12 0 0 1 3 3L11.5 15.5l-4 1 1-4Z"/><path d="M7.5 16.5c-2.5.5-3.5 2-4.5 4.5 2.5 0 4.5-.5 5.5-2.5"/>"#
        ),
        // Color / Palette
        0xe771 => icon_svg!(
            r#"<circle cx="12" cy="12" r="9"/><circle cx="9" cy="9.5" r="1"/><circle cx="14.5" cy="9" r="1"/><circle cx="15.5" cy="14" r="1"/><path d="M12 21a2 2 0 0 1-2-2c0-1.1.9-2 2-2h1a2 2 0 0 0 2-2"/>"#
        ),
        // FontColor
        0xe790 => icon_svg!(
            r#"<path d="M6 16L12 4l6 12"/><line x1="8" y1="12" x2="16" y2="12"/><line x1="4" y1="20" x2="20" y2="20"/>"#
        ),
        // SaveAs
        0xe792 => icon_svg!(
            r#"<path d="M17 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v4"/><polyline points="7 3 7 8 14 8"/><path d="M18 14v7"/><path d="M15 18l3 3 3-3"/>"#
        ),
        // Redo
        0xe7a6 => icon_svg!(
            r#"<polyline points="15 14 20 9 15 4"/><path d="M4 20v-7a4 4 0 0 1 4-4h12"/>"#
        ),
        // Undo
        0xe7a7 => {
            icon_svg!(r#"<polyline points="9 14 4 9 9 4"/><path d="M20 20v-7a4 4 0 0 0-4-4H4"/>"#)
        }
        // Warning
        0xe7ba => icon_svg!(
            r#"<path d="M10.4 4.2a1.8 1.8 0 0 1 3.2 0l8 14A1.8 1.8 0 0 1 20 21H4a1.8 1.8 0 0 1-1.6-2.8zM12 9v5m0 3v.1"/>"#
        ),
        // Highlight (marker)
        0xe7e6 => icon_svg!(
            r#"<path d="M9 11l-6 6v3h9l3-3"/><path d="M22 12l-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4"/>"#
        ),
        // History (clock)
        0xe81c => {
            icon_svg!(r#"<circle cx="12" cy="12" r="9"/><polyline points="12 7 12 12 15.5 14"/>"#)
        }
        // Dictionary (book)
        0xe82d => icon_svg!(
            r#"<path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/>"#
        ),
        // FolderOpen
        0xe838 => icon_svg!(
            r#"<path d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v1H3z"/><path d="M3 9h19l-2 10H4z"/>"#
        ),
        // DockLeft (sidebar)
        0xe8a0 => icon_svg!(
            r#"<rect x="3" y="4" width="18" height="16" rx="2"/><line x1="9" y1="4" x2="9" y2="20"/>"#
        ),
        // Bookmarks
        0xe8a4 => icon_svg!(r#"<path d="M6 3h12a1 1 0 0 1 1 1v17l-7-4-7 4V4a1 1 0 0 1 1-1z"/>"#),
        // Document
        0xe8a5 => icon_svg!(
            r#"<path d="M6 3h8l5 5v13H6z"/><polyline points="14 3 14 8 19 8"/><line x1="9" y1="13" x2="15" y2="13"/><line x1="9" y1="17" x2="15" y2="17"/>"#
        ),
        // Unpin / Open in pane
        0xe8a7 => icon_svg!(
            r#"<rect x="3" y="4" width="18" height="16" rx="2"/><line x1="14" y1="4" x2="14" y2="20"/><polyline points="8 9 11 12 8 15"/>"#
        ),
        // Organize (pages grid)
        0xe8b7 => icon_svg!(
            r#"<rect x="3" y="3" width="8" height="8" rx="1"/><rect x="13" y="3" width="8" height="8" rx="1"/><rect x="3" y="13" width="8" height="8" rx="1"/><rect x="13" y="13" width="8" height="8" rx="1"/>"#
        ),
        // ChromeClose
        0xe8bb => icon_svg!(
            r#"<line x1="5" y1="5" x2="19" y2="19"/><line x1="19" y1="5" x2="5" y2="19"/>"#
        ),
        // Translate / AI chat bubble
        0xe8c1 => icon_svg!(
            r#"<path d="M4 5h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H8l-5 3V7a2 2 0 0 1 2-2z"/><line x1="8" y1="10" x2="16" y2="10"/><line x1="8" y1="14" x2="13" y2="14"/>"#
        ),
        // CloseOthers / ClearSelection
        0xe8c4 => icon_svg!(
            r#"<rect x="4" y="4" width="12" height="12" rx="1.5"/><path d="M8 20h10a2 2 0 0 0 2-2V8"/><line x1="8" y1="8" x2="12" y2="12"/><line x1="12" y1="8" x2="8" y2="12"/>"#
        ),
        // Copy
        0xe8c8 => icon_svg!(
            r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>"#
        ),
        // Font / Text
        0xe8d2 => icon_svg!(
            r#"<polyline points="5 7 5 5 19 5 19 7"/><line x1="12" y1="5" x2="12" y2="19"/><line x1="9" y1="19" x2="15" y2="19"/>"#
        ),
        // Underline
        0xe8dc => icon_svg!(
            r#"<path d="M7 5v6a5 5 0 0 0 10 0V5"/><line x1="5" y1="19" x2="19" y2="19"/>"#
        ),
        // OpenFile
        0xe8e5 => icon_svg!(
            r#"<path d="M3 6a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v3"/><path d="M3 10h16l-2 9H3z"/>"#
        ),
        // ReadingMode (two pages)
        0xe8f1 => icon_svg!(
            r#"<rect x="3" y="4" width="8" height="16" rx="1"/><rect x="13" y="4" width="8" height="16" rx="1"/>"#
        ),
        // Snapshot Translate
        0xe8f2 => icon_svg!(
            r#"<path d="M4 5h10"/><path d="M9 3v2c0 4.4-2.4 7.8-5 9"/><path d="M6 9c1.2 2 2.8 3.6 5 4.6"/><path d="M13 20l4-9 4 9"/><line x1="14.5" y1="17" x2="19.5" y2="17"/>"#
        ),
        // BulletedList
        0xe8fd => icon_svg!(
            r#"<line x1="9" y1="6" x2="20" y2="6"/><line x1="9" y1="12" x2="20" y2="12"/><line x1="9" y1="18" x2="20" y2="18"/><circle cx="4.5" cy="6" r="1"/><circle cx="4.5" cy="12" r="1"/><circle cx="4.5" cy="18" r="1"/>"#
        ),
        // Repair / Tools wrench
        0xe90f => icon_svg!(
            r#"<path d="M14.7 6.3a4 4 0 0 0-5.4 5.4L4 17a2 2 0 1 0 2.8 2.8l5.3-5.3a4 4 0 0 0 5.4-5.4l-2.2 2.2-2.8-2.8z"/>"#
        ),
        // ChromeMinimize
        0xe921 => icon_svg!(r#"<line x1="4" y1="12" x2="20" y2="12"/>"#),
        // ChromeMaximize
        0xe922 => icon_svg!(r#"<rect x="4" y="4" width="16" height="16" rx="1"/>"#),
        // ChromeRestore
        0xe923 => icon_svg!(
            r#"<rect x="4" y="8" width="12" height="12" rx="1"/><path d="M8 8V4h12v12h-4"/>"#
        ),
        // Info
        0xe946 => icon_svg!(
            r##"<circle cx="12" cy="12" r="9"/><line x1="12" y1="16" x2="12" y2="11"/><circle cx="12" cy="8" r="0.7" fill="#000"/>"##
        ),
        // FitWidth
        0xe9a6 => icon_svg!(
            r#"<line x1="4" y1="5" x2="4" y2="19"/><line x1="20" y1="5" x2="20" y2="19"/><line x1="7" y1="12" x2="17" y2="12"/><polyline points="10 9 7 12 10 15"/><polyline points="14 9 17 12 14 15"/>"#
        ),
        // Ellipse / CircleRing
        0xea3a => icon_svg!(r#"<circle cx="12" cy="12" r="8"/>"#),
        // Stamp
        0xeb9f => icon_svg_filled!(
            r#"<path d="M12 3a3.2 3.2 0 0 0-3.2 3.2c0 1.4.8 2.5 1.3 3.7.3.7.4 1.5.4 2.1H6a2 2 0 0 0-2 2v3h16v-3a2 2 0 0 0-2-2h-4.5c0-.6.1-1.4.4-2.1.5-1.2 1.3-2.3 1.3-3.7A3.2 3.2 0 0 0 12 3zM5 19h14v2H5z"/>"#
        ),
        // Strikethrough
        0xede0 => icon_svg!(
            r#"<line x1="4" y1="12" x2="20" y2="12"/><path d="M16 7.5C16 5.6 14.2 4.5 12 4.5s-4 1.1-4 3c0 1.4 1 2.2 2.4 2.7"/><path d="M8 16.5c0 1.9 1.8 3 4 3s4-1.1 4-3c0-.9-.4-1.6-1-2.1"/>"#
        ),
        // Handwriting / Signature
        0xedfb => icon_svg!(
            r#"<path d="M3 17c2-4 3.5-8 5-8s1.2 5.5 2.5 5.5S13 10 14.5 10s1.5 5 3 5c1 0 2-1 3.5-2"/><line x1="3" y1="20" x2="21" y2="20"/>"#
        ),
        _ => return None,
    })
}

const ALL_GLYPHS: &[&str] = &[
    "\u{e700}", "\u{e70b}", "\u{e70d}", "\u{e70e}", "\u{e70f}", "\u{e710}", "\u{e711}", "\u{e713}",
    "\u{e71b}", "\u{e8ab}", "\u{e718}", "\u{e721}", "\u{e722}", "\u{e72a}", "\u{e72b}", "\u{e72c}",
    "\u{e72e}", "\u{e736}", "\u{e738}", "\u{e739}", "\u{e73e}", "\u{e749}", "\u{e74d}", "\u{e74e}",
    "\u{e765}", "\u{e76b}", "\u{e76c}", "\u{e76d}", "\u{e771}", "\u{e790}", "\u{e792}", "\u{e7a6}",
    "\u{e7a7}", "\u{e7e6}", "\u{e81c}", "\u{e82d}", "\u{e838}", "\u{e8a0}", "\u{e8a4}", "\u{e8a5}",
    "\u{e8a7}", "\u{e8b7}", "\u{e8bb}", "\u{e8c1}", "\u{e8c4}", "\u{e8c8}", "\u{e8d2}", "\u{e8dc}",
    "\u{e8e5}", "\u{e8f1}", "\u{e8f2}", "\u{e8fd}", "\u{e90f}", "\u{e921}", "\u{e922}", "\u{e923}",
    "\u{e946}", "\u{e9a6}", "\u{ea3a}", "\u{eb9f}", "\u{ede0}", "\u{edfb}", "\u{e756}", "\u{e7ba}",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icon_glyphs_resolve_to_valid_svg_assets() {
        let listed = IconAssets.list("icons").unwrap();
        assert_eq!(listed.len(), ALL_GLYPHS.len());
        for glyph in ALL_GLYPHS {
            let path = asset_path(glyph).unwrap_or_else(|| panic!("missing path for {glyph:?}"));
            let bytes = IconAssets
                .load(&path)
                .unwrap()
                .unwrap_or_else(|| panic!("missing asset for {path}"));
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(text.starts_with("<svg ") && text.ends_with("</svg>"));
        }
        assert!(asset_path("\u{ffff}").is_none());
        assert!(IconAssets.load("icons/ffff.svg").unwrap().is_none());
    }
}
