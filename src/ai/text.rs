use crate::preferences::AiTargetLanguage;

pub(crate) const MAX_TRANSLATE_CHARS: usize = 6_000;

fn collapse_horizontal_ws(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut prev_ws = false;
    for ch in line.trim().chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn is_list_item_start(line: &str) -> bool {
    if line.starts_with("- ")
        || line.starts_with("• ")
        || line.starts_with("* ")
        || line.starts_with("· ")
    {
        return true;
    }
    // Numbered items like "1. foo" or "(1) foo"
    let bytes = line.as_bytes();
    if let Some(rest) = line.strip_prefix('(') {
        let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && digits <= 3 && rest[digits..].starts_with(") ") {
            return true;
        }
    }
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 && digits <= 3 {
        let after = &line[digits..];
        if after.starts_with(". ") || after.starts_with(") ") || after.starts_with("、") {
            return true;
        }
    }
    false
}

fn is_cjk_or_punct(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F // CJK symbols and punctuation
        | 0x3040..=0x30FF // Hiragana / Katakana
        | 0x3400..=0x4DBF // CJK Extension A
        | 0x4E00..=0x9FFF // CJK Unified Ideographs
        | 0xF900..=0xFAFF // CJK Compatibility Ideographs
        | 0xFF00..=0xFFEF // Fullwidth ASCII & punctuation
    )
}

fn is_cjk_ideograph(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
    )
}

fn ends_with_soft_hyphenation(prev: &str, next: &str) -> bool {
    let mut rev = prev.chars().rev();
    let Some(hyphen @ ('-' | '\u{00AD}' | '\u{2010}')) = rev.next() else {
        return false;
    };
    let Some(before_hyphen) = rev.next() else {
        return false;
    };
    let Some(next_first) = next.chars().next() else {
        return false;
    };
    // Keep hard hyphens at the end of model numbers and abbreviations.
    (before_hyphen.is_ascii_lowercase()
        || (hyphen == '\u{00AD}' && before_hyphen.is_ascii_alphabetic()))
        && next_first.is_ascii_lowercase()
}

fn joins_without_space(prev: &str, next: &str) -> bool {
    let mut rev = prev.chars().rev();
    let (Some(last), Some(first)) = (rev.next(), next.chars().next()) else {
        return false;
    };
    (is_cjk_or_punct(last) && is_cjk_or_punct(first))
        || matches!(
            first,
            ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '，' | '。' | '）'
        )
        || matches!(last, '(' | '[' | '{' | '（' | '\u{00ad}')
        || (matches!(last, '-' | '\u{2010}' | '\u{2011}')
            && rev.next().is_some_and(|ch| ch.is_ascii_alphanumeric())
            && first.is_ascii_alphanumeric())
}

pub(crate) fn clean_pdf_paragraph(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut paragraphs = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();

    for line in normalized.lines() {
        let cleaned = collapse_horizontal_ws(line);
        if cleaned.is_empty() {
            if !current_lines.is_empty() {
                paragraphs.push(std::mem::take(&mut current_lines));
            }
        } else {
            current_lines.push(cleaned);
        }
    }
    if !current_lines.is_empty() {
        paragraphs.push(current_lines);
    }

    let mut result = String::new();
    for (p_idx, lines) in paragraphs.into_iter().enumerate() {
        if p_idx > 0 {
            result.push_str("\n\n");
        }
        let mut para = String::new();
        for line in lines {
            if para.is_empty() {
                para.push_str(&line);
                continue;
            }
            if is_list_item_start(&line) {
                para.push('\n');
                para.push_str(&line);
                continue;
            }
            if ends_with_soft_hyphenation(&para, &line) {
                para.pop();
                para.push_str(&line);
                continue;
            }
            if !joins_without_space(&para, &line) {
                para.push(' ');
            }
            para.push_str(&line);
        }
        result.push_str(&para);
    }
    result.replace('\u{00AD}', "")
}

pub(crate) fn truncate_for_limit(text: &str, max_chars: usize) -> (&str, bool) {
    if max_chars == 0 {
        return ("", !text.is_empty());
    }
    match text.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => (&text[..byte_idx], true),
        None => (text, false),
    }
}

pub(crate) fn resolve_target_language(pref: AiTargetLanguage, text: &str) -> AiTargetLanguage {
    match pref {
        AiTargetLanguage::Auto => {
            let mut cjk = 0usize;
            let mut latin = 0usize;
            for ch in text.chars() {
                if is_cjk_ideograph(ch) {
                    cjk += 1;
                } else if ch.is_ascii_alphabetic() {
                    latin += 1;
                }
            }
            if cjk > 0 && cjk * 3 >= latin {
                AiTargetLanguage::En
            } else {
                AiTargetLanguage::ZhCn
            }
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_english_hyphenation_and_hard_line_breaks() {
        let raw = "Modern PDF architec-\r\nture relies   on\tprecise\nfont metrics.\n\nSecond   paragraph\ncontinues here.";
        let cleaned = clean_pdf_paragraph(raw);
        assert_eq!(
            cleaned,
            "Modern PDF architecture relies on precise font metrics.\n\nSecond paragraph continues here."
        );
        assert_eq!(
            clean_pdf_paragraph("architec\u{00AD}\nture and hyphen\u{2010}\nation"),
            "architecture and hyphenation"
        );
    }

    #[test]
    fn preserves_model_number_hyphens_and_cleans_unicode_spacing() {
        let raw = "USB-\nC\u{00a0}\u{00a0}and\t 32-\nbit, MCU-\nbased systems (\nrev. 2\n).\n\nRead PDF\n。";
        assert_eq!(
            clean_pdf_paragraph(raw),
            "USB-C and 32-bit, MCU-based systems (rev. 2).\n\nRead PDF。"
        );
    }

    #[test]
    fn joins_cjk_wrapped_lines_without_spaces_and_preserves_lists() {
        let raw = "这是一个跨越\n两行的中文段落。\n- 第一项\n说明\n1. 第二项";
        let cleaned = clean_pdf_paragraph(raw);
        assert_eq!(
            cleaned,
            "这是一个跨越两行的中文段落。\n- 第一项说明\n1. 第二项"
        );
    }

    #[test]
    fn joins_mixed_cjk_and_english_lines_with_space() {
        let raw = "使用 Rust\n语言构建";
        assert_eq!(clean_pdf_paragraph(raw), "使用 Rust 语言构建");
    }

    #[test]
    fn truncates_on_char_boundary_and_resolves_auto_language() {
        let (slice, truncated) = truncate_for_limit("你好世界ab", 4);
        assert!(truncated);
        assert_eq!(slice, "你好世界");

        let (full, not_truncated) = truncate_for_limit("hello", 10);
        assert!(!not_truncated);
        assert_eq!(full, "hello");

        assert_eq!(
            resolve_target_language(AiTargetLanguage::Auto, "这是一段中文摘要。"),
            AiTargetLanguage::En
        );
        assert_eq!(
            resolve_target_language(AiTargetLanguage::Auto, "This is an English abstract."),
            AiTargetLanguage::ZhCn
        );
        assert_eq!(
            resolve_target_language(AiTargetLanguage::ZhCn, "中文"),
            AiTargetLanguage::ZhCn
        );
    }
}
