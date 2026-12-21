use super::{DocumentMetadata, PdfLayout};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PageMargin {
    Uniform(String),
    Sides {
        #[serde(default)]
        top: String,
        #[serde(default)]
        bottom: String,
        #[serde(default)]
        left: String,
        #[serde(default)]
        right: String,
        #[serde(default)]
        x: String,
        #[serde(default)]
        y: String,
    },
}

impl PageMargin {
    pub fn parse_shorthand(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let candidate = Self::Uniform(trimmed.to_owned());
        candidate.to_typst_expr().map(|_| candidate)
    }

    /// Format as a compact human-editable shorthand string (for UI display & YAML write-back).
    pub fn to_shorthand_string(&self) -> String {
        match self {
            Self::Uniform(raw) => raw.trim().to_owned(),
            Self::Sides {
                top,
                bottom,
                left,
                right,
                x,
                y,
            } => {
                let x_clean = sanitize_typst_length(x);
                let y_clean = sanitize_typst_length(y);
                let t = sanitize_typst_length(top).or_else(|| y_clean.clone());
                let b = sanitize_typst_length(bottom).or(y_clean);
                let l = sanitize_typst_length(left).or_else(|| x_clean.clone());
                let r = sanitize_typst_length(right).or(x_clean);
                match (t, r, b, l) {
                    (Some(t), Some(r), Some(b), Some(l)) => {
                        if t == r && r == b && b == l {
                            t
                        } else if t == b && l == r {
                            format!("{t} {r}")
                        } else if l == r {
                            format!("{t} {r} {b}")
                        } else {
                            format!("{t} {r} {b} {l}")
                        }
                    }
                    _ => self.to_typst_expr().unwrap_or_default(),
                }
            }
        }
    }

    /// Validate and format into a safe Typst margin expression (`2.5cm` or `(top: ..., ...)`).
    pub fn to_typst_expr(&self) -> Option<String> {
        match self {
            Self::Uniform(raw) => {
                let parts: Vec<String> = raw
                    .split_whitespace()
                    .map(sanitize_typst_length)
                    .collect::<Option<Vec<_>>>()?;
                match parts.as_slice() {
                    [all] => Some(all.clone()),
                    [y, x] => Some(format!("(x: {x}, y: {y})")),
                    [top, x, bottom] => Some(format!("(top: {top}, bottom: {bottom}, x: {x})")),
                    [top, right, bottom, left] => Some(format!(
                        "(top: {top}, right: {right}, bottom: {bottom}, left: {left})"
                    )),
                    _ => None,
                }
            }
            Self::Sides {
                top,
                bottom,
                left,
                right,
                x,
                y,
            } => {
                let x_clean = sanitize_typst_length(x);
                let y_clean = sanitize_typst_length(y);
                let t = sanitize_typst_length(top).or_else(|| y_clean.clone());
                let b = sanitize_typst_length(bottom).or(y_clean);
                let l = sanitize_typst_length(left).or_else(|| x_clean.clone());
                let r = sanitize_typst_length(right).or(x_clean);
                let mut fields = Vec::with_capacity(4);
                if let Some(v) = t {
                    fields.push(format!("top: {v}"));
                }
                if let Some(v) = b {
                    fields.push(format!("bottom: {v}"));
                }
                if let Some(v) = l {
                    fields.push(format!("left: {v}"));
                }
                if let Some(v) = r {
                    fields.push(format!("right: {v}"));
                }
                (!fields.is_empty()).then(|| format!("({})", fields.join(", ")))
            }
        }
    }
}

pub fn sanitize_typst_length(raw: &str) -> Option<String> {
    let s = raw.trim();
    let (num_part, unit) = ["cm", "mm", "in", "pt", "em"]
        .into_iter()
        .find_map(|u| s.strip_suffix(u).map(|n| (n.trim(), u)))?;
    if num_part.is_empty()
        || num_part.starts_with('-')
        || !num_part
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '+')
    {
        return None;
    }
    let val: f64 = num_part.parse().ok()?;
    if !val.is_finite() || !(0.0..=2000.0).contains(&val) {
        return None;
    }
    let clean_num = num_part.strip_prefix('+').unwrap_or(num_part);
    Some(format!("{clean_num}{unit}"))
}

pub fn sanitize_typst_paper(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.len() > 32 {
        return None;
    }
    let mapped = match lower.as_str() {
        "letter" => "us-letter",
        "legal" => "us-legal",
        other => other,
    };
    let mut chars = mapped.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    if !mapped
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || mapped.ends_with('-')
        || mapped.contains("--")
    {
        return None;
    }
    Some(mapped.to_owned())
}

pub fn sanitize_doc_lang(raw: &str) -> Option<String> {
    let primary = raw
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if (2..=3).contains(&primary.len()) && primary.chars().all(|c| c.is_ascii_lowercase()) {
        Some(primary)
    } else {
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontmatterData {
    pub has_frontmatter: bool,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub author: Option<String>,
    pub date: Option<String>,
    pub version: Option<String>,
    pub organization: Option<String>,
    pub status: Option<String>,
    pub show_cover: Option<bool>,
    pub show_toc: Option<bool>,
    pub toc_depth: Option<u8>,
    pub shift_headings: Option<bool>,
    pub lang: Option<String>,
    pub paper: Option<String>,
    pub margin: Option<PageMargin>,
    pub chapter_break: Option<bool>,
    pub print_friendly: Option<bool>,
    pub title_mode: String,
    pub compact: Option<bool>,
    pub layout: PdfLayout,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DelimiterKind {
    Yaml,
    Toml,
}

fn split_frontmatter(markdown: &str) -> Option<(DelimiterKind, &str, &str)> {
    let clean = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let (kind, fence, after_open) = if let Some(rest) = clean
        .strip_prefix("---\r\n")
        .or_else(|| clean.strip_prefix("---\n"))
    {
        (DelimiterKind::Yaml, "---", rest)
    } else {
        let rest = clean
            .strip_prefix("+++\r\n")
            .or_else(|| clean.strip_prefix("+++\n"))?;
        (DelimiterKind::Toml, "+++", rest)
    };

    let mut offset = 0usize;
    for segment in after_open.split_inclusive('\n') {
        let trimmed = segment.trim_end_matches(['\r', '\n']);
        if trimmed == fence {
            let block = &after_open[..offset];
            let body = &after_open[offset + segment.len()..];
            return Some((kind, block, body));
        }
        offset += segment.len();
    }
    // Also handle closing delimiter at EOF without trailing newline.
    if after_open[offset..].trim_end_matches(['\r', '\n']) == fence {
        let block = &after_open[..offset];
        return Some((kind, block, ""));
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
        "true" | "yes" | "on" => Some(true),
        "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_toc_depth(raw: &str) -> Option<u8> {
    raw.trim().parse().ok().filter(|n| (1..=4).contains(n))
}

fn format_yaml_scalar(val: &str) -> String {
    let needs_quotes = val.is_empty()
        || val.starts_with(' ')
        || val.ends_with(' ')
        || val.contains(':')
        || val.contains('#')
        || val.contains('"')
        || val.contains('\'')
        || val.contains(['\n', '\r', '\t'])
        || val == "~"
        || val.starts_with('?')
        || val.starts_with(['-', '[', '{', '*', '&', '!', '|', '>', '%', '@', '`'])
        || matches!(
            val.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "yes" | "no" | "on" | "off"
        )
        || val.parse::<f64>().is_ok();
    if !needs_quotes {
        return val.to_string();
    }
    let escaped = val
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

// Preserve any additional pipe characters in the description column.
fn revision_fields(item: &str) -> Option<[String; 4]> {
    let row = unquote_yaml_scalar(item);
    let mut parts = row.splitn(4, '|').map(|s| s.trim().to_owned());
    let fields = [parts.next()?, parts.next()?, parts.next()?, parts.next()?];
    fields.iter().any(|s| !s.is_empty()).then_some(fields)
}

pub fn parse_frontmatter(markdown: &str) -> FrontmatterData {
    let Some((kind, block, _)) = split_frontmatter(markdown) else {
        return FrontmatterData::default();
    };
    let mut data = FrontmatterData {
        has_frontmatter: true,
        ..Default::default()
    };
    let mut in_revisions = false;
    for line in block.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if in_revisions && let Some(item) = trimmed.strip_prefix("- ") {
            if let Some(row) = revision_fields(item) {
                data.layout.revisions.push(row);
            }
            continue;
        }
        // Only handle flat top-level `key: value` / `key = value` pairs safely.
        if line.starts_with([' ', '\t', '-']) {
            continue;
        }
        in_revisions = false;
        let pair = match kind {
            DelimiterKind::Yaml => line.split_once(':'),
            DelimiterKind::Toml => line.split_once('=').or_else(|| line.split_once(':')),
        };
        let Some((key, raw_val)) = pair else {
            continue;
        };
        let key_norm = key.trim().to_ascii_lowercase();
        if key_norm.is_empty() {
            continue;
        }
        if kind == DelimiterKind::Yaml
            && key_norm == "revisions"
            && strip_inline_yaml_comment(raw_val.trim()).trim().is_empty()
        {
            in_revisions = true;
            continue;
        }
        let scalar = unquote_yaml_scalar(raw_val);
        let val = scalar.trim();
        if val.is_empty() {
            continue;
        }
        match key_norm.as_str() {
            "title" => data.title = Some(val.to_string()),
            "subtitle" => data.subtitle = Some(val.to_string()),
            "author" => data.author = Some(val.to_string()),
            "date" => data.date = Some(val.to_string()),
            "version" | "ver" | "rev" => data.version = Some(val.to_string()),
            "org" | "organization" | "organisation" | "department" | "dept" | "company"
            | "unit" => data.organization = Some(val.to_string()),
            "status" | "classification" | "state" => data.status = Some(val.to_string()),
            "cover" | "showcover" | "show_cover" => {
                if let Some(b) = parse_bool(val) {
                    data.show_cover = Some(b);
                }
            }
            "toc" | "showtoc" | "show_toc" => {
                if let Some(b) = parse_bool(val) {
                    data.show_toc = Some(b);
                }
            }
            "tocdepth" | "toc_depth" => {
                if let Some(n) = parse_toc_depth(&scalar) {
                    data.toc_depth = Some(n);
                }
            }
            "shiftheadings" | "shift_headings" => {
                if let Some(b) = parse_bool(val) {
                    data.shift_headings = Some(b);
                }
            }
            "lang" | "language" => data.lang = sanitize_doc_lang(val),
            "paper" | "pagesize" | "page_size" => data.paper = sanitize_typst_paper(val),
            "margin" | "pagemargin" | "page_margin" => {
                data.margin = PageMargin::parse_shorthand(val);
            }
            "chapterbreak" | "chapter_break" => {
                if let Some(b) = parse_bool(val) {
                    data.chapter_break = Some(b);
                }
            }
            "titlemode" | "title_mode" => data.title_mode = val.to_ascii_lowercase(),
            "compact" => {
                if let Some(b) = parse_bool(val) {
                    data.compact = Some(b);
                }
            }
            "density" => {
                let d = val.to_ascii_lowercase();
                if d == "spacious" {
                    data.layout.spacious = true;
                    data.compact = Some(false);
                } else if d == "compact" {
                    data.layout.spacious = false;
                    data.compact = Some(true);
                } else if matches!(d.as_str(), "standard" | "normal") {
                    data.layout.spacious = false;
                    data.compact = Some(false);
                }
            }
            "numberfigures" | "number_figures" => {
                if let Some(b) = parse_bool(val) {
                    data.layout.number_figures = Some(b);
                }
            }
            "duplex" => {
                if let Some(b) = parse_bool(val) {
                    data.layout.duplex = b;
                }
            }
            "header" => data.layout.header = val.to_ascii_lowercase(),
            "pagenumbers" | "page_numbers" => {
                if let Some(b) = parse_bool(val) {
                    data.layout.page_numbers = Some(b);
                }
            }
            "documentid" | "document_id" => data.layout.document_id = val.to_string(),
            "wrapcode" | "wrap_code" => {
                if let Some(b) = parse_bool(val) {
                    data.layout.wrap_code = Some(b);
                }
            }
            "codelanguage" | "code_language" => {
                if let Some(b) = parse_bool(val) {
                    data.layout.code_language = Some(b);
                }
            }
            "linenumbers" | "line_numbers" => {
                if let Some(b) = parse_bool(val) {
                    data.layout.line_numbers = b;
                }
            }
            "monochrome" => {
                if let Some(b) = parse_bool(val) {
                    data.layout.monochrome = b;
                }
            }
            "printfriendly" | "print_friendly" | "lightprint" | "light_print" => {
                if let Some(b) = parse_bool(val) {
                    data.print_friendly = Some(b);
                }
            }
            _ => {}
        }
    }
    data
}

// Only the YAML header participates in conflict detection. Edits to the body
// made in another editor are copied from disk at the time of write-back.
pub(crate) type HeaderRevision = Option<[u8; 32]>;

pub(crate) fn header_revision(markdown: &str) -> HeaderRevision {
    use sha2::{Digest, Sha256};
    split_frontmatter(markdown).map(|(_, block, _)| Sha256::digest(block).into())
}

fn unsupported_field(field: &str) -> String {
    crate::tr_format!(
        "字段 {field} 重复或使用了不支持的 YAML 结构，未修改源文件。",
        "Duplicate or unsupported YAML in {field}. The source file was not changed."
    )
}

// Locate a trailing comment without treating a quoted '#' as a comment.
// Values that this editor cannot round-trip must not be flattened to strings.
fn scalar_comment(raw: &str) -> Option<&str> {
    let raw = raw.trim();
    let comment = if raw.starts_with(['"', '\'']) {
        let mut chars = raw.chars();
        let quote = chars.next()?;
        loop {
            match chars.next()? {
                '\\' if quote == '"' => {
                    if !matches!(chars.next()?, 'n' | 'r' | 't' | '"' | '\\') {
                        return None;
                    }
                }
                '\'' if quote == '\'' && chars.as_str().starts_with('\'') => {
                    chars.next();
                }
                c if c == quote => break,
                _ => {}
            }
        }
        chars.as_str().trim_start()
    } else {
        if raw.starts_with(['[', '{', '|', '>', '*', '&', '!']) {
            return None;
        }
        raw[strip_inline_yaml_comment(raw).len()..].trim_start()
    };
    (comment.is_empty() || comment.starts_with('#')).then_some(comment)
}

fn update_frontmatter(markdown: &str, meta: &DocumentMetadata) -> Result<String, String> {
    let clean = markdown.trim_start_matches('\u{feff}');
    let bom = &markdown[..markdown.len() - clean.len()];
    let eol = if clean.contains("\r\n") { "\r\n" } else { "\n" };
    let (yaml, body) = match split_frontmatter(markdown) {
        Some((DelimiterKind::Yaml, yaml, body)) => (yaml, body),
        Some((DelimiterKind::Toml, _, _)) => {
            return Err(unsupported_field("TOML frontmatter"));
        }
        None => ("", clean),
    };
    let mut output = format!("{bom}---{eol}");
    let margin_val = meta
        .margin
        .as_ref()
        .filter(|m| m.to_typst_expr().is_some())
        .map(PageMargin::to_shorthand_string)
        .filter(|s| !s.is_empty())
        .map(|s| format_yaml_scalar(&s));
    let density = if meta.compact == Some(true) {
        Some("compact".to_string())
    } else if meta.layout.spacious {
        Some("spacious".to_string())
    } else {
        None
    };
    let fields: [(&str, Option<String>); 23] = [
        ("title", Some(format_yaml_scalar(&meta.title))),
        (
            "subtitle",
            (!meta.subtitle.trim().is_empty()).then(|| format_yaml_scalar(&meta.subtitle)),
        ),
        (
            "author",
            (!meta.author.trim().is_empty()).then(|| format_yaml_scalar(&meta.author)),
        ),
        ("date", Some(format_yaml_scalar(&meta.date))),
        (
            "version",
            (!meta.version.trim().is_empty()).then(|| format_yaml_scalar(meta.version.trim())),
        ),
        (
            "organization",
            (!meta.organization.trim().is_empty())
                .then(|| format_yaml_scalar(meta.organization.trim())),
        ),
        (
            "status",
            (!meta.status.trim().is_empty()).then(|| format_yaml_scalar(meta.status.trim())),
        ),
        (
            "documentId",
            (!meta.layout.document_id.trim().is_empty())
                .then(|| format_yaml_scalar(meta.layout.document_id.trim())),
        ),
        ("cover", Some(meta.show_cover.to_string())),
        ("toc", Some(meta.show_toc.to_string())),
        ("tocDepth", Some(meta.toc_depth.clamp(1, 4).to_string())),
        ("shiftHeadings", Some(meta.shift_headings.to_string())),
        (
            "lang",
            sanitize_doc_lang(&meta.lang).map(|v| format_yaml_scalar(&v)),
        ),
        (
            "paper",
            sanitize_typst_paper(&meta.paper).map(|v| format_yaml_scalar(&v)),
        ),
        ("margin", margin_val),
        ("density", density),
        ("printFriendly", meta.print_friendly.map(|b| b.to_string())),
        ("monochrome", meta.layout.monochrome.then(|| "true".into())),
        ("chapterBreak", meta.chapter_break.map(|b| b.to_string())),
        (
            "titleMode",
            (!meta.title_mode.trim().is_empty() && meta.title_mode != "auto")
                .then(|| format_yaml_scalar(meta.title_mode.trim())),
        ),
        (
            "header",
            (!meta.layout.header.trim().is_empty() && meta.layout.header != "auto")
                .then(|| format_yaml_scalar(meta.layout.header.trim())),
        ),
        (
            "pageNumbers",
            meta.layout.page_numbers.map(|b| b.to_string()),
        ),
        (
            "numberFigures",
            meta.layout.number_figures.map(|b| b.to_string()),
        ),
    ];
    let extra_fields: [(&str, Option<String>); 4] = [
        ("duplex", meta.layout.duplex.then(|| "true".into())),
        ("wrapCode", meta.layout.wrap_code.map(|b| b.to_string())),
        (
            "codeLanguage",
            meta.layout.code_language.map(|b| b.to_string()),
        ),
        (
            "lineNumbers",
            meta.layout.line_numbers.then(|| "true".into()),
        ),
    ];
    let all_fields = fields.iter().chain(extra_fields.iter());
    let mut written = std::collections::HashSet::new();
    let mut managed = None;
    let mut first_field = true;
    for line in yaml.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            output.push_str(line);
            continue;
        }
        // Appending block keys to a flow-style root or indented mapping
        // would invalidate the entire header.
        if first_field {
            if line.starts_with([' ', '\t', '{', '[']) || trimmed == "-" || line.starts_with("- ") {
                return Err(unsupported_field("frontmatter"));
            }
            first_field = false;
        }
        if line.starts_with([' ', '\t']) || trimmed == "-" || line.starts_with("- ") {
            if let Some(key) = managed {
                return Err(unsupported_field(key));
            }
            output.push_str(line);
            continue;
        }
        managed = None;
        let Some((name, raw)) = line.split_once(':') else {
            output.push_str(line);
            continue;
        };
        let name = name.trim();
        let key = match name.trim_matches(['"', '\'']) {
            "showCover" | "show_cover" => "cover",
            "showToc" | "show_toc" => "toc",
            "toc_depth" => "tocDepth",
            "shift_headings" => "shiftHeadings",
            "ver" | "rev" => "version",
            "org" | "organisation" | "department" | "dept" | "company" | "unit" => "organization",
            "classification" | "state" => "status",
            "document_id" => "documentId",
            "language" => "lang",
            "pageSize" | "page_size" => "paper",
            "pageMargin" | "page_margin" => "margin",
            "print_friendly" | "lightPrint" | "light_print" => "printFriendly",
            "chapter_break" => "chapterBreak",
            "title_mode" => "titleMode",
            "page_numbers" => "pageNumbers",
            "number_figures" => "numberFigures",
            "wrap_code" => "wrapCode",
            "code_language" => "codeLanguage",
            "line_numbers" => "lineNumbers",
            other => other,
        };
        let Some((key, value)) = all_fields.clone().find(|(field, _)| *field == key) else {
            output.push_str(line);
            continue;
        };
        if name.starts_with(['"', '\'']) || !written.insert(*key) {
            return Err(unsupported_field(key));
        }
        managed = Some(*key);
        let comment = scalar_comment(raw).ok_or_else(|| unsupported_field(key))?;
        // Other tools also use "cover" for an image path. A value that
        // inspection could not load must not be replaced by a UI default.
        match *key {
            "cover" | "toc" | "shiftHeadings" | "printFriendly" | "monochrome" | "chapterBreak"
            | "pageNumbers" | "numberFigures" | "duplex" | "wrapCode" | "codeLanguage"
            | "lineNumbers"
                if parse_bool(&unquote_yaml_scalar(raw)).is_none() =>
            {
                return Err(unsupported_field(key));
            }
            "tocDepth" if parse_toc_depth(&unquote_yaml_scalar(raw)).is_none() => {
                return Err(unsupported_field(key));
            }
            _ => {}
        }
        if let Some(value) = value {
            output.push_str(&format!("{name}: {value}"));
            if !comment.is_empty() {
                output.push(' ');
            }
        }
        if value.is_some() || !comment.is_empty() {
            output.push_str(comment);
            output.push_str(eol);
        }
    }
    for (key, value) in all_fields {
        if !written.contains(key)
            && let Some(value) = value
        {
            output.push_str(&format!("{key}: {value}{eol}"));
        }
    }
    output.push_str("---");
    output.push_str(eol);
    output.push_str(body);
    Ok(output)
}

pub(crate) fn write_frontmatter(
    path: &std::path::Path,
    expected: HeaderRevision,
    meta: &DocumentMetadata,
) -> Result<HeaderRevision, String> {
    use same_file::Handle;
    #[cfg(windows)]
    use std::os::windows::fs::OpenOptionsExt;
    use std::{fs::File, io::Read};
    #[cfg(windows)]
    use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};

    // Protect the read/modify/write against in-place edits. Editors can still
    // replace the file, so check its identity again after staging our changes.
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let mut options = File::options();
    #[cfg(windows)]
    options.share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0);
    #[cfg(unix)]
    options.write(true);
    let mut source = options.read(true).open(&path).map_err(|e| e.to_string())?;
    let mut raw = String::new();
    source.read_to_string(&mut raw).map_err(|e| e.to_string())?;
    if header_revision(&raw) != expected {
        return Err(crate::i18n::tr("文件的元数据已更改，请重新添加文件后再写回。").into());
    }
    let updated = update_frontmatter(&raw, meta)?;
    let original = Handle::from_file(source).map_err(|e| e.to_string())?;
    let recheck = || {
        if Handle::from_path(&path)? != original {
            return Err(std::io::Error::other(crate::i18n::tr(
                "写回期间源文件已被替换，已停止写入。",
            )));
        }
        // Unix readers cannot deny concurrent in-place writes as Windows does.
        #[cfg(unix)]
        if std::fs::read(&path)? != raw.as_bytes() {
            return Err(std::io::Error::other(crate::tr_format!(
                "写回期间源文件内容已更改，已停止写入。",
                "The Markdown file changed while saving. No changes were written."
            )));
        }
        Ok(())
    };
    #[cfg(windows)]
    crate::preferences::write_atomic_checked(&path, updated.as_bytes(), recheck)
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let parent = path.parent().ok_or(crate::i18n::tr("目标文件路径无效"))?;
        let mode = original
            .as_file()
            .metadata()
            .map_err(|e| e.to_string())?
            .permissions()
            .mode();
        let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        staged
            .write_all(updated.as_bytes())
            .and_then(|_| {
                staged
                    .as_file()
                    .set_permissions(std::fs::Permissions::from_mode(mode & 0o777))
            })
            .and_then(|_| staged.as_file().sync_all())
            .and_then(|_| recheck())
            .map_err(|e| e.to_string())?;
        staged.persist(&path).map_err(|e| e.to_string())?;
    }
    Ok(header_revision(&updated))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter_and_supports_aliases() {
        let md = "---\ntitle: \"系统设计: V1\"\nsubtitle: 评审版\nauthor: 张三\ndate: 2026 年 12 月 3 日\nversion: v2.1\norg: PaperSail Lab\nstatus: 评审稿\ndocument_id: DOC-042\nlang: zh-CN\npaper: Letter\nmargin: 2cm 2.4cm\ndensity: spacious\nprintFriendly: true\nmonochrome: true\nchapterBreak: false\nheader: chapter\npageNumbers: false\nnumberFigures: true\nduplex: true\nwrapCode: false\ncodeLanguage: false\nlineNumbers: true\nshowCover: false\ntoc: true\ntocDepth: 3\nshift_headings: false\nrevisions:\n  - \"v1 | 2026-12-01 | 张三 | 初稿\"\n  - 'v2 | 2026-12-03 | O''Connor | Fix: A | B'\n---\n\n# 标题\n正文\n";
        let parsed = parse_frontmatter(md);
        assert!(parsed.has_frontmatter);
        assert_eq!(parsed.title.as_deref(), Some("系统设计: V1"));
        assert_eq!(parsed.subtitle.as_deref(), Some("评审版"));
        assert_eq!(parsed.author.as_deref(), Some("张三"));
        assert_eq!(parsed.date.as_deref(), Some("2026 年 12 月 3 日"));
        assert_eq!(parsed.version.as_deref(), Some("v2.1"));
        assert_eq!(parsed.organization.as_deref(), Some("PaperSail Lab"));
        assert_eq!(parsed.status.as_deref(), Some("评审稿"));
        assert_eq!(parsed.layout.document_id, "DOC-042");
        assert_eq!(parsed.lang.as_deref(), Some("zh"));
        assert_eq!(parsed.paper.as_deref(), Some("us-letter"));
        assert_eq!(
            parsed
                .margin
                .as_ref()
                .and_then(PageMargin::to_typst_expr)
                .as_deref(),
            Some("(x: 2.4cm, y: 2cm)")
        );
        assert_eq!(parsed.compact, Some(false));
        assert!(parsed.layout.spacious);
        assert_eq!(parsed.print_friendly, Some(true));
        assert!(parsed.layout.monochrome);
        assert_eq!(parsed.chapter_break, Some(false));
        assert_eq!(parsed.layout.header, "chapter");
        assert_eq!(parsed.layout.page_numbers, Some(false));
        assert_eq!(parsed.layout.number_figures, Some(true));
        assert!(parsed.layout.duplex);
        assert_eq!(parsed.layout.wrap_code, Some(false));
        assert_eq!(parsed.layout.code_language, Some(false));
        assert!(parsed.layout.line_numbers);
        assert_eq!(parsed.show_cover, Some(false));
        assert_eq!(parsed.show_toc, Some(true));
        assert_eq!(parsed.toc_depth, Some(3));
        assert_eq!(parsed.shift_headings, Some(false));
        assert_eq!(parsed.layout.revisions.len(), 2);
        assert_eq!(
            parsed.layout.revisions[1],
            ["v2", "2026-12-03", "O'Connor", "Fix: A | B"]
        );
    }

    #[test]
    fn parses_toml_frontmatter_and_rejects_unsafe_lengths_and_papers() {
        let md =
            "+++\ntitle = \"TOML: Part 1\"\nauthor = \"Will\"\nshow_cover = false\n+++\n\n正文\n";
        let fm = parse_frontmatter(md);
        assert!(fm.has_frontmatter);
        assert_eq!(fm.title.as_deref(), Some("TOML: Part 1"));
        assert_eq!(fm.author.as_deref(), Some("Will"));
        assert_eq!(fm.show_cover, Some(false));

        assert_eq!(sanitize_typst_paper("a4); #panic()"), None);
        assert_eq!(sanitize_typst_length("-2cm"), None);
        assert_eq!(sanitize_typst_length("2cm + 1pt"), None);
        assert_eq!(PageMargin::parse_shorthand("2cm; #panic()"), None);
    }

    #[test]
    fn update_frontmatter_preserves_unknown_keys_body_and_eol() {
        let md = "---\r\ncustom: keep-me\r\ntitle: Old\r\n---\r\n\r\n# Heading\r\nBody\r\n";
        let meta = DocumentMetadata {
            title: "New: Title".into(),
            subtitle: String::new(),
            author: "Alice".into(),
            date: "2026-12-03".into(),
            version: "v1.2".into(),
            organization: "Team A".into(),
            status: "Draft".into(),
            show_cover: true,
            show_toc: false,
            toc_depth: 2,
            shift_headings: true,
            paper: "a5".into(),
            margin: PageMargin::parse_shorthand("2cm 2.5cm"),
            compact: Some(true),
            print_friendly: Some(true),
            layout: PdfLayout {
                document_id: "ENG-01".into(),
                duplex: true,
                line_numbers: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let updated = update_frontmatter(md, &meta).unwrap();
        assert!(updated.contains("\r\n"));
        assert!(updated.contains("custom: keep-me\r\n"));
        assert!(updated.contains("title: \"New: Title\"\r\n"));
        assert!(updated.contains("author: Alice\r\n"));
        assert!(updated.contains("version: v1.2\r\n"));
        assert!(updated.contains("organization: Team A\r\n"));
        assert!(updated.contains("status: Draft\r\n"));
        assert!(updated.contains("documentId: ENG-01\r\n"));
        assert!(updated.contains("paper: a5\r\n"));
        assert!(updated.contains("margin: 2cm 2.5cm\r\n"));
        assert!(updated.contains("density: compact\r\n"));
        assert!(updated.contains("printFriendly: true\r\n"));
        assert!(updated.contains("duplex: true\r\n"));
        assert!(updated.contains("lineNumbers: true\r\n"));
        assert!(!updated.contains("subtitle:"));
        assert!(updated.ends_with("---\r\n\r\n# Heading\r\nBody\r\n"));

        let reparsed = parse_frontmatter(&updated);
        assert_eq!(reparsed.title.as_deref(), Some("New: Title"));
        assert_eq!(reparsed.author.as_deref(), Some("Alice"));
        assert_eq!(reparsed.show_toc, Some(false));
        assert_eq!(reparsed.paper.as_deref(), Some("a5"));
        assert_eq!(reparsed.compact, Some(true));
        assert_eq!(reparsed.layout.document_id, "ENG-01");
        assert!(reparsed.layout.duplex);
        assert!(reparsed.layout.line_numbers);
    }

    #[test]
    fn update_frontmatter_preserves_multiline_lists_nested_maps_and_comments() {
        let md = "---\n# header comment\ntitle: Old\ntags:\n  - rust\n  - typst\nrevisions:\n  - \"v1 | 2026-12-01 | A | init\"\nmeta:\n  category: spec\n---\nBody\n";
        let meta = DocumentMetadata {
            title: "Updated".into(),
            date: "2026-12-03".into(),
            ..Default::default()
        };
        let updated = update_frontmatter(md, &meta).unwrap();
        assert!(updated.contains("# header comment\n"));
        assert!(updated.contains("tags:\n  - rust\n  - typst\n"));
        assert!(updated.contains("revisions:\n  - \"v1 | 2026-12-01 | A | init\"\n"));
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
            date: "2026-12-06".into(),
            ..Default::default()
        };
        let updated = update_frontmatter(md, &meta).unwrap();
        assert!(updated.starts_with('\u{feff}'));
        assert!(updated.contains("summary: |\n  first paragraph\n\n  second paragraph\n"));
        assert!(updated.contains("title: 新标题 # trailing comment\n"));
    }

    #[test]
    fn rejects_ambiguous_or_structured_fields_without_modifying_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.md");
        for yaml in [
            "author:\n  - Alice\n  - Bob",
            "author: # team\n\n- Alice\n- Bob",
            "author: [Alice, Bob]",
            "title: |2-\n  First line\n  Second line",
            "title: First\n  second",
            "author: &authors Alice",
            "date: *updated",
            "title: A\ntitle: B",
            "cover: true\nshowCover: false",
            "cover: ./images/title.jpg # site banner",
            "toc: auto",
            "toc_depth: 6",
            "# metadata\n{title: Notes, author: Alice}",
            "  title: Indented",
            "\"subtitle\": draft",
            "title: \"broken",
        ] {
            let md = format!("---\n{yaml}\n---\nBody\n");
            std::fs::write(&path, &md).unwrap();
            assert!(
                write_frontmatter(&path, header_revision(&md), &Default::default()).is_err(),
                "{yaml}"
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), md);
        }
    }

    #[test]
    fn write_back_keeps_latest_body_and_rejects_stale_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.md");
        let md = "---\ntitle: 'A # title' # label\nshowCover: false\n---\nBody\n";
        let old = header_revision(md);
        let mut meta = DocumentMetadata {
            title: "New".into(),
            ..Default::default()
        };
        std::fs::write(&path, md.replace("Body", "Edited body")).unwrap();
        let current = write_frontmatter(&path, old, &meta).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("title: New # label\nshowCover: true\n"));
        assert!(saved.ends_with("---\nEdited body\n"));
        assert_eq!(header_revision(&saved), current);
        meta.title = "Next".into();
        assert!(write_frontmatter(&path, old, &meta).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
        write_frontmatter(&path, current, &meta).unwrap();
        let newer = std::fs::read_to_string(path).unwrap();
        assert!(newer.contains("title: Next # label\n"));
    }

    #[test]
    #[cfg(unix)]
    fn updating_a_private_source_preserves_unix_file_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("private.md");
        std::fs::write(&path, "Body").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_frontmatter(&path, None, &Default::default()).unwrap();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn rejected_replacement_preserves_source_and_removes_only_the_staging_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.md");
        std::fs::write(&path, "original").unwrap();
        let result = crate::preferences::write_atomic_checked(&path, b"stale", || {
            std::fs::write(&path, "changed in another editor")?;
            Err(std::io::Error::other("conflict"))
        });
        assert!(result.is_err());
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "changed in another editor"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
