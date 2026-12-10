use crate::i18n::tr;
use image::{RgbaImage, imageops};
use std::io::Cursor;

pub(crate) const MAX_OCR_EDGE: u32 = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OcrLanguageInfo {
    pub tag: String,
    pub display_name: String,
}

/// Compute a sharp DPI for region OCR while keeping the rendered bitmap within `MAX_OCR_EDGE`.
pub(crate) fn effective_ocr_dpi(
    page_size: (f64, f64),
    bounds: [f32; 4],
    preferred_dpi: u16,
) -> u16 {
    let base = preferred_dpi.clamp(240, 300);
    if let Ok(area) = crate::pdf::snapshot_region(page_size, bounds, base)
        && area.width.max(area.height) <= MAX_OCR_EDGE
    {
        return base;
    }

    let frac_w = (bounds[2] - bounds[0]).max(1e-4) as f64;
    let frac_h = (bounds[3] - bounds[1]).max(1e-4) as f64;
    let pts_w = (page_size.0 * frac_w).max(1.0);
    let pts_h = (page_size.1 * frac_h).max(1.0);
    let max_pts = pts_w.max(pts_h);
    let fit_dpi = ((f64::from(MAX_OCR_EDGE) * 72.0 / max_pts).floor() as u16).clamp(72, base);

    let mut dpi = fit_dpi;
    while dpi >= 72 {
        if let Ok(area) = crate::pdf::snapshot_region(page_size, bounds, dpi)
            && area.width.max(area.height) <= MAX_OCR_EDGE
        {
            return dpi;
        }
        if dpi <= 72 {
            break;
        }
        dpi = dpi.saturating_sub(12).max(72);
    }
    72
}

pub(crate) fn resize_bgra_if_needed(
    width: u32,
    height: u32,
    mut bgra: Vec<u8>,
    max_edge: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    if width == 0 || height == 0 || max_edge == 0 {
        return Err(tr("截图区域无效，无法识别。").into());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| tr("截图区域过大，请缩小选区或降低分辨率。").to_owned())?;
    if bgra.len() != expected {
        return Err(tr("截图图像数据长度无效。").into());
    }
    if width <= max_edge && height <= max_edge {
        return Ok((width, height, bgra));
    }

    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let rgba = RgbaImage::from_raw(width, height, bgra)
        .ok_or_else(|| tr("无法解析截图图像数据。").to_owned())?;
    let scale = f64::from(max_edge) / f64::from(width.max(height));
    let new_w = ((f64::from(width) * scale).round() as u32).clamp(1, max_edge);
    let new_h = ((f64::from(height) * scale).round() as u32).clamp(1, max_edge);
    let resized = imageops::resize(&rgba, new_w, new_h, imageops::FilterType::Triangle);
    let mut out = resized.into_raw();
    for pixel in out.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok((new_w, new_h, out))
}

pub(crate) fn bgra_to_png(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err(tr("截图区域无效，无法识别。").into());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| tr("截图区域过大，请缩小选区或降低分辨率。").to_owned())?;
    if bgra.len() != expected {
        return Err(tr("截图图像数据长度无效。").into());
    }

    let mut rgba = bgra.to_vec();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mut png_bytes = Vec::new();
    let mut encoder = png::Encoder::new(Cursor::new(&mut png_bytes), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(png_bytes)
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF01..=0xFF60
    )
}

fn is_cjk_opening_punct(ch: char) -> bool {
    matches!(ch, '（' | '《' | '「' | '『' | '【' | '〈')
}

fn is_curly_opening_quote(ch: char) -> bool {
    matches!(ch, '‘' | '“')
}

fn is_cjk_closing_punct(ch: char) -> bool {
    matches!(
        ch,
        '。' | '，'
            | '、'
            | '：'
            | '；'
            | '？'
            | '！'
            | '）'
            | '》'
            | '」'
            | '』'
            | '】'
            | '’'
            | '”'
            | '〉'
    )
}

/// Clean spaces that Windows WinRT OCR inserts between adjacent CJK characters.
pub(crate) fn normalize_ocr_lines(lines: &[String]) -> String {
    let mut normalized_lines = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let chars: Vec<char> = trimmed.chars().collect();
        let mut out = String::with_capacity(trimmed.len());
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            if ch == ' ' || ch == '\t' {
                while i + 1 < chars.len() && (chars[i + 1] == ' ' || chars[i + 1] == '\t') {
                    i += 1;
                }
                let prev = out.chars().next_back();
                let next = chars.get(i + 1).copied();
                let drop_space = match (prev, next) {
                    (Some(p), Some(n)) => {
                        (is_cjk_char(p) && is_cjk_char(n))
                            || is_cjk_closing_punct(n)
                            || (is_cjk_closing_punct(p) && is_cjk_char(n))
                            || is_cjk_opening_punct(p)
                            || is_cjk_opening_punct(n)
                            || is_curly_opening_quote(p)
                            || (is_cjk_char(p) && is_curly_opening_quote(n))
                    }
                    _ => true,
                };
                if !drop_space {
                    out.push(' ');
                }
            } else {
                out.push(ch);
            }
            i += 1;
        }
        let cleaned = out.trim();
        if !cleaned.is_empty() {
            normalized_lines.push(cleaned.to_owned());
        }
    }
    normalized_lines.join("\n")
}

#[cfg(windows)]
mod platform {
    use super::{OcrLanguageInfo, normalize_ocr_lines};
    use crate::i18n::tr;
    use windows::{
        Globalization::Language,
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
        Win32::{
            Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK},
            System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        },
        core::HSTRING,
    };

    struct ComGuard(bool);

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn with_com_mta<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let should_uninit = if hr == S_OK || hr == S_FALSE {
            true
        } else if hr == RPC_E_CHANGED_MODE {
            false
        } else {
            return Err(windows::core::Error::from_hresult(hr).to_string());
        };
        let _guard = ComGuard(should_uninit);
        f()
    }

    pub(super) fn available_languages() -> Vec<OcrLanguageInfo> {
        with_com_mta(|| {
            let langs = OcrEngine::AvailableRecognizerLanguages().map_err(|e| e.to_string())?;
            let count = langs.Size().map_err(|e| e.to_string())?;
            let mut list = Vec::with_capacity(count as usize);
            for i in 0..count {
                if let Ok(lang) = langs.GetAt(i)
                    && let (Ok(tag), Ok(name)) = (lang.LanguageTag(), lang.DisplayName())
                {
                    list.push(OcrLanguageInfo {
                        tag: tag.to_string_lossy(),
                        display_name: name.to_string_lossy(),
                    });
                }
            }
            list.sort_by(|a, b| a.tag.cmp(&b.tag));
            Ok(list)
        })
        .unwrap_or_default()
    }

    fn create_engine(language_tag: &str) -> Result<OcrEngine, String> {
        let tag = language_tag.trim();
        if !tag.is_empty() {
            let lang = Language::CreateLanguage(&HSTRING::from(tag)).map_err(|e| {
                crate::tr_format!(
                    "无效的 OCR 语言标识（{tag}）：{e}",
                    "Invalid OCR language tag ({tag}): {e}"
                )
            })?;
            if !OcrEngine::IsLanguageSupported(&lang).unwrap_or(false) {
                return Err(crate::tr_format!(
                    "系统未安装 {tag} 的 Windows OCR 语言包，请在设置中改用其他语言或切换为「AI 视觉模型」。",
                    "Windows OCR language pack for {tag} is not installed. Choose another language or switch to AI Vision in Settings."
                ));
            }
            return OcrEngine::TryCreateFromLanguage(&lang).map_err(|e| e.to_string());
        }

        if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
            return Ok(engine);
        }
        if let Ok(langs) = OcrEngine::AvailableRecognizerLanguages()
            && let Ok(count) = langs.Size()
            && count > 0
            && let Ok(first) = langs.GetAt(0)
            && let Ok(engine) = OcrEngine::TryCreateFromLanguage(&first)
        {
            return Ok(engine);
        }
        Err(tr(
            "未检测到可用的 Windows 本地 OCR 语言包，请在 Windows「设置 → 时间和语言」安装语言包，或在 PaperSail 设置中切换为「AI 视觉模型」。",
        )
        .into())
    }

    pub(super) fn recognize_bgra(
        width: u32,
        height: u32,
        bgra: &[u8],
        language_tag: &str,
    ) -> Result<String, String> {
        with_com_mta(|| {
            let engine = create_engine(language_tag)?;
            let writer = DataWriter::new().map_err(|e| e.to_string())?;
            writer.WriteBytes(bgra).map_err(|e| e.to_string())?;
            let buffer = writer.DetachBuffer().map_err(|e| e.to_string())?;
            let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
                &buffer,
                BitmapPixelFormat::Bgra8,
                width as i32,
                height as i32,
            )
            .map_err(|e| e.to_string())?;
            let op = engine.RecognizeAsync(&bitmap).map_err(|e| e.to_string())?;
            let result = op.get().map_err(|e| e.to_string())?;
            let ocr_lines = result.Lines().map_err(|e| e.to_string())?;
            let count = ocr_lines.Size().map_err(|e| e.to_string())?;
            let mut lines = Vec::with_capacity(count as usize);
            for i in 0..count {
                if let Ok(line) = ocr_lines.GetAt(i)
                    && let Ok(text) = line.Text()
                {
                    lines.push(text.to_string_lossy());
                }
            }
            Ok(normalize_ocr_lines(&lines))
        })
    }
}

#[cfg(not(windows))]
mod platform {
    use super::OcrLanguageInfo;

    pub(super) fn available_languages() -> Vec<OcrLanguageInfo> {
        Vec::new()
    }

    pub(super) fn recognize_bgra(
        _width: u32,
        _height: u32,
        _bgra: &[u8],
        _language_tag: &str,
    ) -> Result<String, String> {
        Err("Windows local OCR is only supported on Windows.".into())
    }
}

pub(crate) fn available_languages() -> Vec<OcrLanguageInfo> {
    platform::available_languages()
}

pub(crate) fn recognize_bgra(
    width: u32,
    height: u32,
    bgra: &[u8],
    language_tag: &str,
) -> Result<String, String> {
    if width == 0 || height == 0 {
        return Err(tr("截图区域无效，无法识别。").into());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| tr("截图区域过大，请缩小选区或降低分辨率。").to_owned())?;
    if bgra.len() != expected {
        return Err(tr("截图图像数据长度无效。").into());
    }
    platform::recognize_bgra(width, height, bgra, language_tag)
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_OCR_EDGE, bgra_to_png, effective_ocr_dpi, normalize_ocr_lines, resize_bgra_if_needed,
    };

    #[test]
    fn effective_ocr_dpi_prefers_sharp_dpi_and_clamps_huge_regions() {
        assert_eq!(
            effective_ocr_dpi((612., 792.), [0.1, 0.1, 0.5, 0.4], 150),
            240
        );
        assert_eq!(
            effective_ocr_dpi((612., 792.), [0.1, 0.1, 0.5, 0.4], 300),
            300
        );

        let dpi = effective_ocr_dpi((612., 792.), [0., 0., 1., 1.], 300);
        let area = crate::pdf::snapshot_region((612., 792.), [0., 0., 1., 1.], dpi).unwrap();
        assert!(area.width.max(area.height) <= MAX_OCR_EDGE);
        assert!(dpi >= 72);
    }

    #[test]
    fn resize_bgra_scales_large_images_and_keeps_small_images_unchanged() {
        let small = vec![10, 20, 30, 255, 40, 50, 60, 255];
        assert!(resize_bgra_if_needed(2, 1, small.clone(), 2048).is_ok());

        let (w, h, big) = (4000, 2000, vec![0u8; 4000 * 2000 * 4]);
        let (nw, nh, out) = resize_bgra_if_needed(w, h, big, MAX_OCR_EDGE).unwrap();
        assert_eq!((nw, nh), (2048, 1024));
        assert_eq!(out.len(), 2048 * 1024 * 4);
    }

    #[test]
    fn bgra_to_png_produces_valid_png_signature() {
        let bgra = vec![255, 0, 0, 255, 0, 255, 0, 255];
        let png = bgra_to_png(2, 1, &bgra).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn normalize_ocr_lines_joins_cjk_spacing_and_preserves_ascii_words() {
        let lines = vec![
            "1. 全 局 禁 用 中 断 (DINT 或 SETC INTM) 。".to_string(),
            "   ".to_string(),
            "2. Clear the PIEIER bit in CPU register.".to_string(),
            "3. 参 见 Figure 4-2 与 表 1 （ 表 中 数 值 ） 。".to_string(),
            "4. The author wrote “ hello world ” and ‘ foo ’.".to_string(),
            "5. 参 见 “ 表 格 ” 内 容 。".to_string(),
        ];
        assert_eq!(
            normalize_ocr_lines(&lines),
            "1. 全局禁用中断 (DINT 或 SETC INTM)。\n2. Clear the PIEIER bit in CPU register.\n3. 参见 Figure 4-2 与表 1（表中数值）。\n4. The author wrote “hello world” and ‘foo’.\n5. 参见“表格”内容。"
        );
    }
}
