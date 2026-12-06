use super::DocumentMetadata;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontmatterData {
    pub has_frontmatter: bool,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub author: Option<String>,
    pub date: Option<String>,
    pub show_cover: Option<bool>,
    pub show_toc: Option<bool>,
    pub toc_depth: Option<u8>,
    pub shift_headings: Option<bool>,
}

fn split_frontmatter(markdown: &str) -> Option<(String, &str, &str)> {
    let clean = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let eol = if clean.contains("\r\n") { "\r\n" } else { "\n" };
    let after_open = clean
        .strip_prefix("---\r\n")
        .or_else(|| clean.strip_prefix("---\n"))?;

    let mut offset = 0usize;
    for segment in after_open.split_inclusive('\n') {
        let trimmed = segment.trim_end_matches(['\r', '\n']);
        if trimmed == "---" {
            let yaml = &after_open[..offset];
            let body = &after_open[offset + segment.len()..];
            return Some((eol.to_string(), yaml, body));
        }
        offset += segment.len();
    }
    // Also handle closing delimiter at EOF without trailing newline.
    if after_open[offset..].trim_end_matches(['\r', '\n']) == "---" {
        let yaml = &after_open[..offset];
        return Some((eol.to_string(), yaml, ""));
    }
    None
}

fn strip_inline_yaml_comment(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'#' && (i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t') {
            return raw[..i].trim_end();
        }
    }
    raw
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(after_open) = trimmed.strip_prefix('"') {
        let mut out = String::with_capacity(after_open.len());
        let mut chars = after_open.chars();
        while let Some(ch) = chars.next() {
            if ch == '"' {
                return out;
            }
            if ch == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    if let Some(after_open) = trimmed.strip_prefix('\'') {
        let mut out = String::with_capacity(after_open.len());
        let mut chars = after_open.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    out.push('\'');
                } else {
                    return out;
                }
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    strip_inline_yaml_comment(trimmed).to_string()
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" => Some(true),
        "false" | "no" => Some(false),
        _ => None,
    }
}

fn format_yaml_scalar(val: &str) -> String {
    let needs_quotes = val.is_empty()
        || val.starts_with(' ')
        || val.ends_with(' ')
        || val.contains(':')
        || val.contains('#')
        || val.contains('"')
        || val.contains('\'')
        || val.contains('\n')
        || val.starts_with(['-', '[', '{', '*', '&', '!', '|', '>', '%', '@', '`'])
        || matches!(
            val.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no"
        )
        || val.parse::<f64>().is_ok();
    if !needs_quotes {
        return val.to_string();
    }
    let escaped = val
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

pub fn parse_frontmatter(markdown: &str) -> FrontmatterData {
    let Some((_, yaml, _)) = split_frontmatter(markdown) else {
        return FrontmatterData::default();
    };
    let mut data = FrontmatterData {
        has_frontmatter: true,
        ..Default::default()
    };
    for line in yaml.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Only handle flat top-level `key: value` pairs safely.
        if line.starts_with([' ', '\t', '-']) {
            continue;
        }
        let Some((key, raw_val)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let scalar = unquote_yaml_scalar(raw_val);
        match key {
            "title" => {
                if !scalar.trim().is_empty() {
                    data.title = Some(scalar.trim().to_string());
                }
            }
            "subtitle" => {
                if !scalar.trim().is_empty() {
                    data.subtitle = Some(scalar.trim().to_string());
                }
            }
            "author" => {
                if !scalar.trim().is_empty() {
                    data.author = Some(scalar.trim().to_string());
                }
            }
            "date" => {
                if !scalar.trim().is_empty() {
                    data.date = Some(scalar.trim().to_string());
                }
            }
            "cover" | "showCover" | "show_cover" => {
                if let Some(b) = parse_bool(&scalar) {
                    data.show_cover = Some(b);
                }
            }
            "toc" | "showToc" | "show_toc" => {
                if let Some(b) = parse_bool(&scalar) {
                    data.show_toc = Some(b);
                }
            }
            "tocDepth" | "toc_depth" => {
                if let Ok(n) = scalar.trim().parse::<u8>()
                    && (1..=4).contains(&n)
                {
                    data.toc_depth = Some(n);
                }
            }
            "shiftHeadings" | "shift_headings" => {
                if let Some(b) = parse_bool(&scalar) {
                    data.shift_headings = Some(b);
                }
            }
            _ => {}
        }
    }
    data
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum YamlBlock {
    Key { key: String, lines: Vec<String> },
    Raw(String),
}

fn is_multiline_block_indicator(raw_val: &str) -> bool {
    let stripped = strip_inline_yaml_comment(raw_val.trim()).trim();
    matches!(stripped, "|" | "|-" | "|+" | ">" | ">-" | ">+")
}

fn parse_yaml_blocks(yaml: &str) -> Vec<YamlBlock> {
    let mut blocks: Vec<YamlBlock> = Vec::new();
    let mut in_multiline = false;
    for raw_line in yaml.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        // Preserve trailing empty split slice from ending `\n` only if inside yaml
        if line.starts_with([' ', '\t', '-']) {
            if let Some(YamlBlock::Key { lines, .. }) = blocks.last_mut() {
                lines.push(line.to_string());
            } else {
                blocks.push(YamlBlock::Raw(line.to_string()));
            }
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if in_multiline && let Some(YamlBlock::Key { lines, .. }) = blocks.last_mut() {
                lines.push(line.to_string());
            } else {
                blocks.push(YamlBlock::Raw(line.to_string()));
            }
            continue;
        }
        in_multiline = false;
        if trimmed.starts_with('#') {
            blocks.push(YamlBlock::Raw(line.to_string()));
            continue;
        }
        if let Some((key, val)) = line.split_once(':') {
            let key_trimmed = key.trim();
            if !key_trimmed.is_empty() {
                in_multiline = is_multiline_block_indicator(val);
                blocks.push(YamlBlock::Key {
                    key: key_trimmed.to_string(),
                    lines: vec![line.to_string()],
                });
                continue;
            }
        }
        blocks.push(YamlBlock::Raw(line.to_string()));
    }
    if matches!(blocks.last(), Some(YamlBlock::Raw(s)) if s.is_empty()) {
        blocks.pop();
    }
    blocks
}

pub fn update_frontmatter(markdown: &str, meta: &DocumentMetadata) -> String {
    let clean = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let eol = if clean.contains("\r\n") { "\r\n" } else { "\n" };
    let (mut blocks, rest) = match split_frontmatter(clean) {
        Some((_, yaml, body)) => (parse_yaml_blocks(yaml), body),
        None => (Vec::new(), clean),
    };

    blocks.retain(|b| {
        !matches!(
            b,
            YamlBlock::Key { key, .. }
                if matches!(
                    key.as_str(),
                    "showCover"
                        | "show_cover"
                        | "showToc"
                        | "show_toc"
                        | "toc_depth"
                        | "shift_headings"
                )
        )
    });

    let mut upsert = |key: &str, val: Option<String>| {
        let pos = blocks
            .iter()
            .position(|b| matches!(b, YamlBlock::Key { key: k, .. } if k == key));
        if let Some(idx) = pos {
            if let Some(v) = val {
                blocks[idx] = YamlBlock::Key {
                    key: key.to_string(),
                    lines: vec![format!("{key}: {v}")],
                };
            } else {
                blocks.remove(idx);
            }
        } else if let Some(v) = val {
            blocks.push(YamlBlock::Key {
                key: key.to_string(),
                lines: vec![format!("{key}: {v}")],
            });
        }
    };

    upsert("title", Some(format_yaml_scalar(&meta.title)));
    upsert(
        "subtitle",
        (!meta.subtitle.trim().is_empty()).then(|| format_yaml_scalar(&meta.subtitle)),
    );
    upsert(
        "author",
        (!meta.author.trim().is_empty()).then(|| format_yaml_scalar(&meta.author)),
    );
    upsert("date", Some(format_yaml_scalar(&meta.date)));
    upsert("cover", Some(meta.show_cover.to_string()));
    upsert("toc", Some(meta.show_toc.to_string()));
    upsert("tocDepth", Some(meta.toc_depth.clamp(1, 4).to_string()));
    upsert("shiftHeadings", Some(meta.shift_headings.to_string()));

    let mut yaml_lines = Vec::new();
    for b in blocks {
        match b {
            YamlBlock::Key { lines, .. } => yaml_lines.extend(lines),
            YamlBlock::Raw(line) => yaml_lines.push(line),
        }
    }
    format!("---{eol}{}{eol}---{eol}{rest}", yaml_lines.join(eol))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter_and_supports_aliases() {
        let md = "---\ntitle: \"系统设计: V1\"\nsubtitle: 评审版\nauthor: 张三\ndate: 2026 年 12 月 3 日\nshowCover: false\ntoc: true\ntocDepth: 3\nshift_headings: false\n---\n\n# 标题\n正文\n";
        let parsed = parse_frontmatter(md);
        assert!(parsed.has_frontmatter);
        assert_eq!(parsed.title.as_deref(), Some("系统设计: V1"));
        assert_eq!(parsed.subtitle.as_deref(), Some("评审版"));
        assert_eq!(parsed.author.as_deref(), Some("张三"));
        assert_eq!(parsed.date.as_deref(), Some("2026 年 12 月 3 日"));
        assert_eq!(parsed.show_cover, Some(false));
        assert_eq!(parsed.show_toc, Some(true));
        assert_eq!(parsed.toc_depth, Some(3));
        assert_eq!(parsed.shift_headings, Some(false));
    }

    #[test]
    fn update_frontmatter_preserves_unknown_keys_body_and_eol() {
        let md = "---\r\ncustom: keep-me\r\ntitle: Old\r\n---\r\n\r\n# Heading\r\nBody\r\n";
        let meta = DocumentMetadata {
            title: "New: Title".into(),
            subtitle: String::new(),
            author: "Alice".into(),
            date: "2026-12-03".into(),
            show_cover: true,
            show_toc: false,
            toc_depth: 2,
            shift_headings: true,
        };
        let updated = update_frontmatter(md, &meta);
        assert!(updated.contains("\r\n"));
        assert!(updated.contains("custom: keep-me\r\n"));
        assert!(updated.contains("title: \"New: Title\"\r\n"));
        assert!(updated.contains("author: Alice\r\n"));
        assert!(!updated.contains("subtitle:"));
        assert!(updated.ends_with("---\r\n\r\n# Heading\r\nBody\r\n"));

        let reparsed = parse_frontmatter(&updated);
        assert_eq!(reparsed.title.as_deref(), Some("New: Title"));
        assert_eq!(reparsed.author.as_deref(), Some("Alice"));
        assert_eq!(reparsed.show_toc, Some(false));
    }

    #[test]
    fn update_frontmatter_preserves_multiline_lists_nested_maps_and_comments() {
        let md = "---\n# header comment\ntitle: Old\ntags:\n  - rust\n  - typst\nmeta:\n  category: spec\n---\nBody\n";
        let meta = DocumentMetadata {
            title: "Updated".into(),
            subtitle: String::new(),
            author: String::new(),
            date: "2026-12-03".into(),
            show_cover: true,
            show_toc: true,
            toc_depth: 2,
            shift_headings: true,
        };
        let updated = update_frontmatter(md, &meta);
        assert!(updated.contains("# header comment\n"));
        assert!(updated.contains("tags:\n  - rust\n  - typst\n"));
        assert!(updated.contains("meta:\n  category: spec\n"));
        assert!(updated.contains("title: Updated\n"));
        assert!(updated.ends_with("---\nBody\n"));
    }

    #[test]
    fn handles_utf8_bom_inline_comments_and_multiline_blank_lines() {
        let md = "\u{feff}---\ntitle: 文档标题 # trailing comment\nsummary: |\n  first paragraph\n\n  second paragraph\n---\n\n正文\n";
        let parsed = parse_frontmatter(md);
        assert!(parsed.has_frontmatter);
        assert_eq!(parsed.title.as_deref(), Some("文档标题"));

        let meta = DocumentMetadata {
            title: "新标题".into(),
            subtitle: String::new(),
            author: String::new(),
            date: "2026-12-06".into(),
            show_cover: true,
            show_toc: true,
            toc_depth: 2,
            shift_headings: true,
        };
        let updated = update_frontmatter(md, &meta);
        assert!(!updated.starts_with('\u{feff}'));
        assert!(updated.contains("summary: |\n  first paragraph\n\n  second paragraph\n"));
        assert!(updated.contains("title: 新标题\n"));
    }
}
