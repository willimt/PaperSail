use super::frontmatter::parse_frontmatter;
use super::{DocumentMetadata, FileInspection, LayoutOverrides, format_today_cn};
use comrak::nodes::{AlertType, AstNode, ListType, NodeValue, TableAlignment};
use comrak::{Arena, Options, parse_document};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MermaidBlock {
    pub id: String,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalAssetCopy {
    pub src_abs_path: PathBuf,
    pub target_file_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalImageRef {
    pub id: String,
    pub src_abs_path: PathBuf,
    pub rel_path: String,
    pub alt: String,
    pub is_block: bool,
    pub width_px: Option<u32>,
    pub link_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataImageRef {
    pub id: String,
    pub data_uri: String,
    pub alt: String,
    pub is_block: bool,
    pub width_px: Option<u32>,
    pub link_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteImageRef {
    pub id: String,
    pub url: String,
    pub alt: String,
    pub is_block: bool,
    pub width_px: Option<u32>,
    pub link_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OpeningTitle {
    #[default]
    Keep,
    Auto(String),
    Hide,
}

#[derive(Clone, Debug)]
pub struct CompileMdOptions {
    pub source_path: PathBuf,
    pub assets_rel_dir: String,
    pub shift_headings: bool,
    pub review_nav_to_quote: bool,
    pub opening_title: OpeningTitle,
    pub number_figures: bool,
}

#[derive(Clone, Debug)]
pub struct CompiledMarkdown {
    pub typst_body: String,
    pub mermaid_blocks: Vec<MermaidBlock>,
    pub local_assets: Vec<LocalAssetCopy>,
    pub local_images: Vec<LocalImageRef>,
    pub data_images: Vec<DataImageRef>,
    pub remote_images: Vec<RemoteImageRef>,
    pub warnings: Vec<String>,
    pub token_nonce: String,
    pub omitted_title: bool,
}

fn comrak_options() -> Options<'static> {
    let mut opts = Options::default();
    opts.extension.strikethrough = true;
    opts.extension.table = true;
    opts.extension.autolink = true;
    opts.extension.tasklist = true;
    opts.extension.footnotes = true;
    opts.extension.front_matter_delimiter = Some("---".to_string());
    opts.extension.alerts = true;
    opts.extension.math_dollars = true;
    opts.extension.math_code = false;
    opts
}

fn node_to_plain_text<'a>(node: &'a AstNode<'a>) -> String {
    let mut out = String::new();
    collect_plain_text(node, &mut out);
    out
}

fn collect_plain_text<'a>(node: &'a AstNode<'a>, out: &mut String) {
    match &node.data.borrow().value {
        NodeValue::Text(t) => out.push_str(t),
        NodeValue::HtmlInline(t) => {
            if is_html_br(t) {
                out.push(' ');
            } else if !is_html_comment(t) {
                out.push_str(t);
            }
        }
        NodeValue::Code(c) => out.push_str(&c.literal),
        NodeValue::CodeBlock(cb) => out.push_str(&cb.literal),
        NodeValue::Math(m) => out.push_str(&m.literal),
        NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
        _ => {
            for child in node.children() {
                collect_plain_text(child, out);
            }
        }
    }
}

pub fn char_display_width(s: &str) -> usize {
    let mut w = 0usize;
    for ch in s.chars() {
        let code = ch as u32;
        if (0x2E80..=0x9FFF).contains(&code)
            || (0xF900..=0xFAFF).contains(&code)
            || (0x3000..=0x303F).contains(&code)
            || (0xFF00..=0xFF60).contains(&code)
        {
            w += 2;
        } else {
            w += 1;
        }
    }
    w
}

pub fn escape_typst_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

pub fn escape_typst_text(value: &str) -> String {
    let normalized = value.replace("\r\n", " ").replace('\n', " ");
    let mut out = String::with_capacity(normalized.len() + 8);
    let mut prev_slash = false;
    for ch in normalized.chars() {
        if prev_slash && ch == '/' {
            out.pop();
            out.push_str("\\/\\/");
            prev_slash = false;
            continue;
        }
        prev_slash = ch == '/';
        if matches!(
            ch,
            '\\' | '#' | '*' | '_' | '$' | '<' | '>' | '@' | '~' | '[' | ']' | '`'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn highlight_runs(mut text: &str, mut emit: impl FnMut(&str, bool)) {
    while let Some((before, rest)) = text.split_once("==") {
        emit(before, false);
        if let Some((inner, after)) = rest.split_once("==")
            && !inner.is_empty()
            && !inner.starts_with(char::is_whitespace)
            && !inner.ends_with(char::is_whitespace)
            && !inner.contains(['\n', '='])
        {
            emit(inner, true);
            text = after;
        } else {
            emit("==", false);
            text = rest;
        }
    }
    emit(text, false);
}

fn escape_typst_text_with_highlights(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    highlight_runs(value, |run, highlighted| {
        if highlighted {
            out.push_str("#highlight[");
        }
        out.push_str(&escape_typst_text(run));
        if highlighted {
            out.push(']');
        }
    });
    out
}

fn object_reference(fragment: &str) -> Option<(&'static str, u32)> {
    let (kind, index) = fragment.split_once('-')?;
    let typst_kind = match kind {
        "fig" => "fig",
        "tbl" => "tbl",
        "eq" => "eq",
        _ => return None,
    };
    if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = index.parse::<u32>().ok()?;
    (n > 0).then_some((typst_kind, n))
}

fn compute_table_columns(cols: usize, col_widths: &[usize]) -> Vec<String> {
    let widths: Vec<usize> = (0..cols)
        .map(|c| col_widths.get(c).copied().unwrap_or(0).max(6))
        .collect();
    let total: usize = widths.iter().sum();
    let comparison = matches!(cols, 3 | 4) && total <= 64;
    if cols <= 2 || (total > 45 && !comparison) || widths.iter().any(|&w| w > 20) {
        return vec!["auto".to_owned(); cols];
    }
    if widths.iter().all(|&w| w == widths[0]) {
        vec!["1fr".to_owned(); cols]
    } else {
        let inset = if comparison { 6 } else { 0 };
        widths
            .into_iter()
            .map(|w| format!("{}fr", w + inset))
            .collect()
    }
}

fn node_has_rich_inline<'a>(node: &'a AstNode<'a>) -> bool {
    for child in node.children() {
        match child.data.borrow().value {
            NodeValue::Image(_) | NodeValue::FootnoteReference(_) | NodeValue::Math(_) => {
                return true;
            }
            _ => {
                if node_has_rich_inline(child) {
                    return true;
                }
            }
        }
    }
    false
}

fn escape_paragraph_line_starts(typst_content: &str) -> String {
    let mut out = String::with_capacity(typst_content.len());
    for segment in typst_content.split_inclusive('\n') {
        let indent_len = segment.len() - segment.trim_start_matches([' ', '\t']).len();
        let trimmed = &segment[indent_len..];
        let mut chars = trimmed.chars();
        if let Some(first) = chars.next()
            && matches!(first, '=' | '+' | '-')
            && chars.next().is_some_and(char::is_whitespace)
        {
            out.push_str(&segment[..indent_len]);
            out.push('\\');
            out.push_str(trimmed);
        } else {
            out.push_str(segment);
        }
    }
    out
}

fn replace_word_command(input: &str, cmd: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(cmd) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + cmd.len()..];
        let is_boundary = after
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphabetic());
        if is_boundary {
            if !replacement.is_empty()
                && !replacement.starts_with(char::is_whitespace)
                && out
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, ')' | ']' | '}'))
            {
                out.push(' ');
            }
            out.push_str(replacement);
        } else {
            out.push_str(cmd);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn find_matching_brace(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth -= 1;
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn replace_single_brace_fn(input: &str, cmd: &str, format_fn: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let needle = format!("{cmd}{{");
    while let Some(pos) = rest.find(&needle) {
        out.push_str(&rest[..pos]);
        let inner_start = &rest[pos + needle.len()..];
        if let Some(close) = find_matching_brace(inner_start) {
            let arg = &inner_start[..close];
            out.push_str(&format_fn(arg));
            rest = &inner_start[close + 1..];
            continue;
        }
        out.push_str(&needle);
        rest = inner_start;
    }
    out.push_str(rest);
    out
}

fn replace_frac(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let needle = "\\frac{";
    while let Some(pos) = rest.find(needle) {
        out.push_str(&rest[..pos]);
        let after_first = &rest[pos + needle.len()..];
        if let Some(close1) = find_matching_brace(after_first) {
            let arg1 = &after_first[..close1];
            let after_close1 = &after_first[close1 + 1..];
            if let Some(after_second) = after_close1.strip_prefix('{')
                && let Some(close2) = find_matching_brace(after_second)
            {
                let arg2 = &after_second[..close2];
                out.push_str(&format!("frac({arg1}, {arg2})"));
                rest = &after_second[close2 + 1..];
                continue;
            }
        }
        out.push_str(needle);
        rest = after_first;
    }
    out.push_str(rest);
    out
}

fn has_unknown_latex_command(s: &str) -> bool {
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'\\' && bytes.get(i + 1).is_some_and(|b| b.is_ascii_alphabetic()) {
            return true;
        }
    }
    false
}

pub fn latex_to_typst_math(latex: &str) -> String {
    let trimmed = latex.trim();
    let mut out = trimmed.to_string();
    let word_replacements = [
        ("\\times", "times"),
        ("\\cdot", "dot"),
        ("\\cdots", "dots.c"),
        ("\\ldots", "dots"),
        ("\\dots", "dots"),
        ("\\div", "div"),
        ("\\pm", "plus.minus"),
        ("\\mp", "minus.plus"),
        ("\\leq", "<="),
        ("\\le", "<="),
        ("\\geq", ">="),
        ("\\ge", ">="),
        ("\\neq", "!="),
        ("\\ne", "!="),
        ("\\approx", "approx"),
        ("\\equiv", "equiv"),
        ("\\infty", "infinity"),
        ("\\partial", "diff"),
        ("\\nabla", "nabla"),
        ("\\to", "->"),
        ("\\rightarrow", "->"),
        ("\\leftarrow", "<-"),
        ("\\Rightarrow", "=>"),
        ("\\Leftarrow", "arrow.l.double"),
        ("\\Leftrightarrow", "arrow.l.r.double"),
        ("\\iff", "<==>"),
        ("\\implies", "==>"),
        ("\\sum", "sum"),
        ("\\prod", "product"),
        ("\\int", "integral"),
        ("\\lim", "lim"),
        ("\\forall", "forall"),
        ("\\exists", "exists"),
        ("\\emptyset", "emptyset"),
        ("\\notin", "in.not"),
        ("\\in", "in"),
        ("\\subseteq", "subset.eq"),
        ("\\subset", "subset"),
        ("\\cup", "union"),
        ("\\cap", "sect"),
        ("\\sin", "sin"),
        ("\\cos", "cos"),
        ("\\tan", "tan"),
        ("\\log", "log"),
        ("\\ln", "ln"),
        ("\\exp", "exp"),
        ("\\max", "max"),
        ("\\min", "min"),
        ("\\det", "det"),
        ("\\alpha", "alpha"),
        ("\\beta", "beta"),
        ("\\gamma", "gamma"),
        ("\\delta", "delta"),
        ("\\varepsilon", "epsilon.alt"),
        ("\\epsilon", "epsilon"),
        ("\\zeta", "zeta"),
        ("\\eta", "eta"),
        ("\\vartheta", "theta.alt"),
        ("\\theta", "theta"),
        ("\\iota", "iota"),
        ("\\kappa", "kappa"),
        ("\\lambda", "lambda"),
        ("\\mu", "mu"),
        ("\\nu", "nu"),
        ("\\xi", "xi"),
        ("\\pi", "pi"),
        ("\\rho", "rho"),
        ("\\sigma", "sigma"),
        ("\\tau", "tau"),
        ("\\upsilon", "upsilon"),
        ("\\varphi", "phi.alt"),
        ("\\phi", "phi"),
        ("\\chi", "chi"),
        ("\\psi", "psi"),
        ("\\omega", "omega"),
        ("\\Gamma", "Gamma"),
        ("\\Delta", "Delta"),
        ("\\Theta", "Theta"),
        ("\\Lambda", "Lambda"),
        ("\\Xi", "Xi"),
        ("\\Pi", "Pi"),
        ("\\Sigma", "Sigma"),
        ("\\Upsilon", "Upsilon"),
        ("\\Phi", "Phi"),
        ("\\Psi", "Psi"),
        ("\\Omega", "Omega"),
        ("\\qquad", "wide"),
        ("\\quad", "quad"),
    ];
    for (cmd, rep) in word_replacements {
        out = replace_word_command(&out, cmd, rep);
    }
    for (pat, rep) in [
        ("\\left(", "("),
        ("\\right)", ")"),
        ("\\left[", "["),
        ("\\right]", "]"),
        ("\\left\\{", "{"),
        ("\\right\\}", "}"),
        ("\\left|", "|"),
        ("\\right|", "|"),
        ("\\left.", ""),
        ("\\right.", ""),
        ("\\,", " "),
        ("\\;", " "),
        ("\\!", ""),
    ] {
        out = out.replace(pat, rep);
    }
    for (cmd, rep) in [("\\left", ""), ("\\right", "")] {
        out = replace_word_command(&out, cmd, rep);
    }
    for _ in 0..8 {
        let prev = out.clone();
        out = replace_frac(&out);
        out = replace_single_brace_fn(&out, "\\sqrt", |a| format!("sqrt({a})"));
        out = replace_single_brace_fn(&out, "\\mathrm", |a| format!("upright({a})"));
        out = replace_single_brace_fn(&out, "\\mathbf", |a| format!("bold({a})"));
        out = replace_single_brace_fn(&out, "\\operatorname", |a| {
            format!("op(\"{}\")", escape_typst_string(a))
        });
        out = replace_single_brace_fn(&out, "\\text", |a| {
            format!("\"{}\"", escape_typst_string(a))
        });
        out = replace_single_brace_fn(&out, "^", |a| format!("^({a})"));
        out = replace_single_brace_fn(&out, "_", |a| format!("_({a})"));
        if out == prev {
            break;
        }
    }

    if has_unknown_latex_command(&out) {
        return format!("#raw(\"{}\")", escape_typst_string(trimmed));
    }
    out
}

pub fn inspect_markdown(markdown_text: &str, file_path: &Path) -> FileInspection {
    let fm = parse_frontmatter(markdown_text);
    let arena = Arena::new();
    let opts = comrak_options();
    let root = parse_document(&arena, markdown_text, &opts);

    let mut first_h1 = String::new();
    let mut mermaid_count = 0usize;
    let mut image_count = 0usize;

    fn visit<'a>(
        node: &'a AstNode<'a>,
        first_h1: &mut String,
        mermaid_count: &mut usize,
        image_count: &mut usize,
    ) {
        match &node.data.borrow().value {
            NodeValue::Heading(h) if h.level == 1 && first_h1.is_empty() => {
                *first_h1 = node_to_plain_text(node).trim().to_string();
            }
            NodeValue::CodeBlock(cb) => {
                let lang = cb.info.split_whitespace().next().unwrap_or("");
                if lang.eq_ignore_ascii_case("mermaid") {
                    *mermaid_count += 1;
                }
            }
            NodeValue::Image(_) => {
                *image_count += 1;
            }
            _ => {}
        }
        for child in node.children() {
            visit(child, first_h1, mermaid_count, image_count);
        }
    }
    visit(root, &mut first_h1, &mut mermaid_count, &mut image_count);

    let file_name = file_path
        .file_name()
        .unwrap_or(file_path.as_os_str())
        .to_string_lossy()
        .into_owned();
    let stem = file_path
        .file_stem()
        .unwrap_or(file_path.as_os_str())
        .to_string_lossy()
        .into_owned();

    let title = fm
        .title
        .filter(|s| !s.trim().is_empty())
        .or_else(|| (!first_h1.is_empty()).then_some(first_h1))
        .unwrap_or(stem);

    let metadata = DocumentMetadata {
        title,
        subtitle: fm.subtitle.unwrap_or_default(),
        author: fm.author.unwrap_or_default(),
        date: fm
            .date
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(format_today_cn),
        version: fm.version.unwrap_or_default(),
        organization: fm.organization.unwrap_or_default(),
        status: fm.status.unwrap_or_default(),
        show_cover: fm.show_cover.unwrap_or(true),
        show_toc: fm.show_toc.unwrap_or(true),
        toc_depth: fm.toc_depth.unwrap_or(2),
        shift_headings: fm.shift_headings.unwrap_or(true),
        lang: fm.lang.unwrap_or_default(),
        paper: fm.paper.unwrap_or_default(),
        margin: fm.margin,
        chapter_break: fm.chapter_break,
        print_friendly: fm.print_friendly,
        title_mode: fm.title_mode,
        compact: fm.compact,
        layout: fm.layout,
    };

    let word_count = markdown_text.chars().filter(|c| !c.is_whitespace()).count();

    FileInspection {
        file_path: file_path.to_path_buf(),
        file_name,
        metadata,
        layout_overrides: LayoutOverrides {
            show_cover: fm.show_cover.is_some(),
            show_toc: fm.show_toc.is_some(),
            toc_depth: fm.toc_depth.is_some(),
            shift_headings: fm.shift_headings.is_some(),
        },
        mermaid_count,
        image_count,
        word_count,
    }
}

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((hi << 4) | lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn is_remote_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn is_data_image_url(url: &str) -> bool {
    url.trim().to_ascii_lowercase().starts_with("data:image/")
}

fn is_ignored_asset_scheme(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("mailto:")
}

fn normalize_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut stack = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(stack.last(), Some(Component::Normal(_))) {
                    stack.pop();
                } else if !matches!(stack.last(), Some(Component::RootDir)) {
                    stack.push(comp);
                }
            }
            _ => stack.push(comp),
        }
    }
    stack.iter().collect()
}

fn sanitize_asset_stem(stem: &str) -> String {
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric()
                || matches!(c, '.' | '_' | '-')
                || ('\u{4e00}'..='\u{9fa5}').contains(&c)
            {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "image".to_string()
    } else {
        cleaned
    }
}

fn is_html_comment(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some(mut rest) = trimmed.strip_prefix("<!--") else {
        return false;
    };
    let Some(end) = rest.find("-->") else {
        return false;
    };
    rest = rest[end + 3..].trim();
    while !rest.is_empty() {
        let Some(next) = rest.strip_prefix("<!--") else {
            return false;
        };
        let Some(next_end) = next.find("-->") else {
            return false;
        };
        rest = next[next_end + 3..].trim();
    }
    true
}

fn is_html_br(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower == "<br>" || lower == "<br/>" || lower == "<br />"
}

fn is_html_hr(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower == "<hr>" || lower == "<hr/>" || lower == "<hr />"
}

fn is_review_nav_paragraph<'a>(node: &'a AstNode<'a>) -> bool {
    if !matches!(node.data.borrow().value, NodeValue::Paragraph) {
        return false;
    }
    let Some(first) = node.children().next() else {
        return false;
    };
    matches!(first.data.borrow().value, NodeValue::Strong)
        && node_to_plain_text(first).trim() == "评审导航"
}

fn strip_manual_alert_prefix(text: &str) -> Option<(&'static str, &str)> {
    let rest = text.strip_prefix("[!")?;
    let end = rest.find(']')?;
    let kind_raw = &rest[..end];
    let kind = match kind_raw.to_ascii_uppercase().as_str() {
        "NOTE" => "note",
        "TIP" => "tip",
        "IMPORTANT" => "important",
        "WARNING" => "warning",
        "CAUTION" => "caution",
        _ => return None,
    };
    let after = &rest[end + 1..];
    let after = after
        .strip_prefix("\r\n")
        .or_else(|| after.strip_prefix('\n'))
        .unwrap_or_else(|| after.trim_start_matches([' ', '\t']));
    Some((kind, after))
}

pub fn parse_alt_and_width(raw_alt: &str) -> (String, Option<u32>) {
    let trimmed = raw_alt.trim();
    if let Some((left, right)) = trimmed.rsplit_once('|') {
        let spec = right.trim();
        let parsed_w = if let Some((w_str, h_str)) = spec.split_once(['x', 'X']) {
            match (w_str.trim().parse::<u32>(), h_str.trim().parse::<u32>()) {
                (Ok(w), Ok(h)) if w > 0 && h > 0 => Some(w),
                _ => None,
            }
        } else {
            spec.parse::<u32>().ok().filter(|&w| w > 0)
        };
        if let Some(w) = parsed_w {
            return (left.trim().to_string(), Some(w));
        }
    }
    (trimmed.to_string(), None)
}

pub fn format_typst_image(
    rel_path: &str,
    is_block: bool,
    width_px: Option<u32>,
    link_url: Option<&str>,
) -> String {
    let escaped = escape_typst_string(rel_path);
    let width_arg = if is_block {
        match width_px {
            Some(w) if (50..=580).contains(&w) => {
                let pt = ((w as f64) * 0.75).round() as u32;
                format!(", width: {pt}pt")
            }
            _ => String::new(),
        }
    } else {
        match width_px {
            Some(w) if (1..=580).contains(&w) => {
                let pt = ((w as f64) * 0.75).round().max(1.0) as u32;
                format!(", width: {pt}pt")
            }
            _ => String::new(),
        }
    };
    let img = format!("image(\"{escaped}\"{width_arg})");
    let inner = match link_url
        .map(str::trim)
        .filter(|u| !u.is_empty() && !u.starts_with('#'))
    {
        Some(href) => format!("link(\"{}\", {img})", escape_typst_string(href)),
        None => img,
    };
    if is_block {
        format!("#block(width: 100%, breakable: false, align(center, {inner}))")
    } else {
        format!("#box({inner})")
    }
}

pub fn format_typst_image_numbered(
    rel_path: &str,
    alt: &str,
    width_px: Option<u32>,
    link_url: Option<&str>,
) -> String {
    let escaped = escape_typst_string(rel_path);
    let width_arg = match width_px {
        Some(w) if (50..=580).contains(&w) => {
            let pt = ((w as f64) * 0.75).round() as u32;
            format!(", width: {pt}pt")
        }
        _ => String::new(),
    };
    let img = format!("image(\"{escaped}\"{width_arg})");
    let inner = match link_url
        .map(str::trim)
        .filter(|u| !u.is_empty() && !u.starts_with('#'))
    {
        Some(href) => format!("link(\"{}\", {img})", escape_typst_string(href)),
        None => img,
    };
    let caption = if alt.trim().is_empty() {
        "figure.caption(separator: [])[]".to_string()
    } else {
        format!("[{}]", escape_typst_text(alt.trim()))
    };
    format!(
        "#block(width: 100%, breakable: false, align(center, figure({inner}, caption: {caption})))"
    )
}

pub fn format_remote_image_fallback(url: &str, alt: &str, is_block: bool) -> String {
    let display = if alt.trim().is_empty() {
        url
    } else {
        alt.trim()
    };
    let escaped_url = escape_typst_string(url);
    let escaped_display = escape_typst_text(display);
    let prefix = crate::tr_format!("图片: ", "Image: ");
    if is_block {
        format!("#align(center)[#link(\"{escaped_url}\")[{prefix}{escaped_display}]]")
    } else {
        format!("#link(\"{escaped_url}\")[{prefix}{escaped_display}]")
    }
}

pub fn format_missing_local_image_fallback(alt: &str, src_path: &Path, is_block: bool) -> String {
    let display = if !alt.trim().is_empty() {
        alt.trim().to_string()
    } else {
        src_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image")
            .to_string()
    };
    let label = crate::tr_format!("[图片缺失: {}]", "[Missing image: {}]", display);
    let escaped = escape_typst_text(&label);
    if is_block {
        format!("#align(center)[#emph[{escaped}]]")
    } else {
        format!("#emph[{escaped}]")
    }
}

fn decode_file_url(url: &str) -> Option<PathBuf> {
    let rest = url
        .trim()
        .strip_prefix("file://")
        .or_else(|| url.trim().strip_prefix("FILE://"))?;
    let path_part = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decode(path_part);
    let trimmed = if decoded.starts_with('/')
        && decoded.as_bytes().get(2) == Some(&b':')
        && decoded
            .as_bytes()
            .get(1)
            .is_some_and(u8::is_ascii_alphabetic)
    {
        &decoded[1..]
    } else {
        &decoded
    };
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

fn is_inline_badge_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.contains("img.shields.io")
        || lower.contains("shields.io/badge")
        || lower.contains("badgen.net")
        || lower.contains("badge.fury.io")
}

fn is_external_link_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

fn slugify_heading(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.trim().chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else if matches!(ch, '_' | '-' | ' ' | '\t') {
            out.push(if ch == '_' { '_' } else { '-' });
        }
    }
    out
}

fn collapse_hyphens(slug: &str) -> String {
    let mut out = String::with_capacity(slug.len());
    let mut prev_hyphen = false;
    for ch in slug.chars() {
        if ch == '-' {
            if !prev_hyphen && !out.is_empty() {
                out.push('-');
            }
            prev_hyphen = true;
        } else {
            out.push(ch);
            prev_hyphen = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn collect_heading_anchors<'a>(
    raw_blocks: &[&'a AstNode<'a>],
    omitted_first_h1_ptr: Option<usize>,
) -> (HashMap<usize, String>, HashMap<String, String>) {
    let mut heading_labels = HashMap::new();
    let mut anchor_to_label = HashMap::new();
    let mut slug_counts: HashMap<String, usize> = HashMap::new();
    let mut next_id = 1usize;

    let mut visit_node = |node: &'a AstNode<'a>| {
        fn walk<'a>(
            node: &'a AstNode<'a>,
            heading_labels: &mut HashMap<usize, String>,
            anchor_to_label: &mut HashMap<String, String>,
            slug_counts: &mut HashMap<String, usize>,
            next_id: &mut usize,
        ) {
            if matches!(node.data.borrow().value, NodeValue::Heading(_)) {
                let plain = node_to_plain_text(node);
                let trimmed = plain.trim();
                if !trimmed.is_empty() {
                    let label_id = format!("md-h-{}", *next_id);
                    *next_id += 1;
                    heading_labels.insert(node as *const AstNode<'a> as usize, label_id.clone());

                    let base_slug = slugify_heading(trimmed);
                    let count = slug_counts.get(&base_slug).copied().unwrap_or(0);
                    slug_counts.insert(base_slug.clone(), count + 1);

                    let unique_slug = if count == 0 {
                        base_slug.clone()
                    } else if base_slug.is_empty() {
                        String::new()
                    } else {
                        format!("{base_slug}-{count}")
                    };
                    if !unique_slug.is_empty() {
                        anchor_to_label
                            .entry(unique_slug.clone())
                            .or_insert_with(|| label_id.clone());
                        let collapsed = collapse_hyphens(&unique_slug);
                        if !collapsed.is_empty() && collapsed != unique_slug {
                            anchor_to_label
                                .entry(collapsed)
                                .or_insert_with(|| label_id.clone());
                        }
                    }
                    if count == 0 {
                        let exact = trimmed.to_lowercase();
                        if !exact.is_empty() {
                            anchor_to_label
                                .entry(exact)
                                .or_insert_with(|| label_id.clone());
                        }
                    }
                }
            }
            for child in node.children() {
                walk(child, heading_labels, anchor_to_label, slug_counts, next_id);
            }
        }
        walk(
            node,
            &mut heading_labels,
            &mut anchor_to_label,
            &mut slug_counts,
            &mut next_id,
        );
    };

    let _ = omitted_first_h1_ptr;
    for &block in raw_blocks {
        visit_node(block);
    }

    (heading_labels, anchor_to_label)
}

fn find_omitted_opening_h1<'a>(
    raw_blocks: &[&'a AstNode<'a>],
    opening_title: &OpeningTitle,
) -> Option<usize> {
    if matches!(opening_title, OpeningTitle::Keep) {
        return None;
    }
    let first_content = raw_blocks.iter().copied().find(|block| {
        !matches!(
            &block.data.borrow().value,
            NodeValue::HtmlBlock(hb) if is_html_comment(&hb.literal)
        )
    })?;
    let is_h1 = matches!(
        first_content.data.borrow().value,
        NodeValue::Heading(h) if h.level == 1
    );
    if !is_h1 {
        return None;
    }
    match opening_title {
        OpeningTitle::Keep => None,
        OpeningTitle::Hide => Some(first_content as *const AstNode<'a> as usize),
        OpeningTitle::Auto(expected) => {
            let expected = expected.trim();
            if expected.is_empty() || node_has_rich_inline(first_content) {
                return None;
            }
            let plain = node_to_plain_text(first_content);
            if plain.trim() != expected {
                return None;
            }
            let has_another_h1 = raw_blocks.iter().any(|&b| {
                !std::ptr::eq(b, first_content)
                    && matches!(b.data.borrow().value, NodeValue::Heading(h) if h.level == 1)
            });
            if has_another_h1 {
                return None;
            }
            Some(first_content as *const AstNode<'a> as usize)
        }
    }
}

fn compute_min_heading_level<'a>(raw_blocks: &[&'a AstNode<'a>], omitted_ptr: Option<usize>) -> u8 {
    let mut min_level = u8::MAX;
    fn walk<'a>(node: &'a AstNode<'a>, omitted_ptr: Option<usize>, min_level: &mut u8) {
        if omitted_ptr == Some(node as *const AstNode<'a> as usize) {
            return;
        }
        if let NodeValue::Heading(h) = node.data.borrow().value {
            *min_level = (*min_level).min(h.level);
        }
        for child in node.children() {
            walk(child, omitted_ptr, min_level);
        }
    }
    for &b in raw_blocks {
        walk(b, omitted_ptr, &mut min_level);
    }
    if min_level == u8::MAX { 1 } else { min_level }
}

struct Compiler<'a> {
    source_dir: PathBuf,
    assets_rel_dir: String,
    token_nonce: String,
    in_link: bool,
    shift_headings: bool,
    min_heading_level: u8,
    number_figures: bool,
    table_number: usize,
    mermaid_blocks: Vec<MermaidBlock>,
    local_assets: Vec<LocalAssetCopy>,
    local_images: Vec<LocalImageRef>,
    data_images: Vec<DataImageRef>,
    remote_images: Vec<RemoteImageRef>,
    warnings: Vec<String>,
    asset_map: HashMap<PathBuf, String>,
    used_names: HashSet<String>,
    footnote_defs: HashMap<String, &'a AstNode<'a>>,
    visiting_footnotes: HashSet<String>,
    footnote_id_map: HashMap<String, usize>,
    footnote_defs_emitted: Vec<(usize, String)>,
    heading_labels: HashMap<usize, String>,
    anchor_to_label: HashMap<String, String>,
    referenced_labels: HashSet<String>,
}

impl<'a> Compiler<'a> {
    fn resolve_anchor_label(&self, raw_url: &str) -> Option<&str> {
        let raw_frag = raw_url.trim().strip_prefix('#')?;
        let decoded = percent_decode(raw_frag);
        let trimmed = decoded.trim();
        if trimmed.is_empty() {
            return None;
        }
        let exact = trimmed.to_lowercase();
        if let Some(label) = self.anchor_to_label.get(&exact) {
            return Some(label.as_str());
        }
        let slug = slugify_heading(trimmed);
        if !slug.is_empty() {
            if let Some(label) = self.anchor_to_label.get(&slug) {
                return Some(label.as_str());
            }
            let collapsed = collapse_hyphens(&slug);
            if !collapsed.is_empty()
                && let Some(label) = self.anchor_to_label.get(&collapsed)
            {
                return Some(label.as_str());
            }
        }
        None
    }
    fn format_token(&self, kind: &str, id: &str) -> String {
        placeholder_token(&self.token_nonce, kind, id)
    }

    fn register_remote_image(
        &mut self,
        raw_url: &str,
        raw_alt: &str,
        is_block: bool,
        link_url: Option<String>,
    ) -> String {
        let (alt, width_px) = parse_alt_and_width(raw_alt);
        let id = format!("rimg-{}", self.remote_images.len() + 1);
        self.remote_images.push(RemoteImageRef {
            id: id.clone(),
            url: raw_url.trim().to_string(),
            alt,
            is_block,
            width_px,
            link_url,
        });
        self.format_token("REMOTE_IMG", &id)
    }

    fn register_data_image(
        &mut self,
        raw_url: &str,
        raw_alt: &str,
        is_block: bool,
        link_url: Option<String>,
    ) -> String {
        let (alt, width_px) = parse_alt_and_width(raw_alt);
        let id = format!("dimg-{}", self.data_images.len() + 1);
        self.data_images.push(DataImageRef {
            id: id.clone(),
            data_uri: raw_url.trim().to_string(),
            alt,
            is_block,
            width_px,
            link_url,
        });
        self.format_token("DATA_IMG", &id)
    }

    fn register_local_image(
        &mut self,
        raw_url: &str,
        raw_alt: &str,
        is_block: bool,
        link_url: Option<String>,
    ) -> Option<String> {
        let (abs_path, rel_path) = self.register_local_asset(raw_url)?;
        let (alt, width_px) = parse_alt_and_width(raw_alt);
        let id = format!("limg-{}", self.local_images.len() + 1);
        self.local_images.push(LocalImageRef {
            id: id.clone(),
            src_abs_path: abs_path,
            rel_path,
            alt,
            is_block,
            width_px,
            link_url,
        });
        Some(self.format_token("LOCAL_IMG", &id))
    }

    fn is_supported_local_image_ext(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png"
                        | "jpg"
                        | "jpeg"
                        | "gif"
                        | "webp"
                        | "svg"
                        | "bmp"
                        | "tif"
                        | "tiff"
                        | "ico"
                        | "avif"
                )
            })
    }

    fn resolve_local_asset_path(&self, raw_url: &str) -> Option<PathBuf> {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() || is_ignored_asset_scheme(trimmed) {
            return None;
        }
        let no_angles = trimmed
            .strip_prefix('<')
            .and_then(|s| s.strip_suffix('>'))
            .unwrap_or(trimmed);
        let no_query = no_angles.split(['?', '#']).next().unwrap_or("");
        let candidate = if no_query.to_ascii_lowercase().starts_with("file://") {
            decode_file_url(no_query)?
        } else {
            let decoded = percent_decode(no_query);
            if decoded.is_empty() {
                return None;
            }
            self.source_dir.join(&decoded)
        };
        let norm_base = normalize_path(&self.source_dir);
        let norm_resolved = normalize_path(&candidate);
        if !norm_resolved.starts_with(&norm_base) {
            return None;
        }
        if let (Ok(canon_base), Ok(canon_resolved)) =
            (self.source_dir.canonicalize(), norm_resolved.canonicalize())
            && !canon_resolved.starts_with(&canon_base)
        {
            return None;
        }
        if !Self::is_supported_local_image_ext(&norm_resolved) {
            return None;
        }
        Some(norm_resolved)
    }

    fn register_local_asset(&mut self, raw_url: &str) -> Option<(PathBuf, String)> {
        let abs_path = self.resolve_local_asset_path(raw_url)?;
        if let Some(existing) = self.asset_map.get(&abs_path) {
            return Some((abs_path, existing.clone()));
        }

        let ext = abs_path
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
            .map(|e| format!(".{e}"))
            .unwrap_or_else(|| ".png".to_string());
        let stem = abs_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        let base = sanitize_asset_stem(stem);
        let mut candidate = format!("{base}{ext}");
        let mut idx = 1usize;
        while self.used_names.contains(&candidate.to_ascii_lowercase()) {
            candidate = format!("{base}-{idx}{ext}");
            idx += 1;
        }
        self.used_names.insert(candidate.to_ascii_lowercase());

        let rel = format!(
            "{}/{candidate}",
            self.assets_rel_dir.replace('\\', "/").trim_end_matches('/')
        );
        self.asset_map.insert(abs_path.clone(), rel.clone());
        self.local_assets.push(LocalAssetCopy {
            src_abs_path: abs_path.clone(),
            target_file_name: candidate,
        });
        Some((abs_path, rel))
    }

    fn render_inlines(&mut self, node: &'a AstNode<'a>) -> String {
        let mut out = String::new();
        for child in node.children() {
            out.push_str(&self.render_inline(child));
        }
        out
    }

    fn render_inline(&mut self, node: &'a AstNode<'a>) -> String {
        let val = node.data.borrow().value.clone();
        match val {
            NodeValue::Text(t) => escape_typst_text_with_highlights(&t),
            NodeValue::SoftBreak => " ".to_string(),
            NodeValue::LineBreak => " \\\n".to_string(),
            NodeValue::Strong => format!("#strong[{}]", self.render_inlines(node)),
            NodeValue::Emph => format!("#emph[{}]", self.render_inlines(node)),
            NodeValue::Strikethrough => format!("#strike[{}]", self.render_inlines(node)),
            NodeValue::Code(code) => {
                let s = &code.literal;
                if !s.is_empty() && !s.contains('`') && !s.starts_with(' ') && !s.ends_with(' ') {
                    format!("`{s}`")
                } else {
                    format!("#raw(\"{}\")", escape_typst_string(s))
                }
            }
            NodeValue::HtmlInline(raw) => {
                if is_html_br(&raw) {
                    " \\\n".to_string()
                } else if is_html_comment(&raw) {
                    String::new()
                } else {
                    escape_typst_text(&raw)
                }
            }
            NodeValue::Link(link) => {
                let url = link.url.trim();
                let was_in_link = self.in_link;
                self.in_link = true;
                let mut label = self.render_inlines(node);
                self.in_link = was_in_link;
                if label.is_empty() {
                    label = escape_typst_text(url);
                }
                if was_in_link {
                    return label;
                }
                if url.starts_with('#') {
                    if let Some(label_id) = self.resolve_anchor_label(url) {
                        let label_id = label_id.to_owned();
                        self.referenced_labels.insert(label_id.clone());
                        format!("#link(<{label_id}>)[{label}]")
                    } else if self.number_figures
                        && let Some(raw_frag) = url.trim().strip_prefix('#')
                        && let Some((kind, n)) = object_reference(&percent_decode(raw_frag))
                    {
                        format!("#mt-ref(\"{kind}\", {n})[{label}]")
                    } else {
                        label
                    }
                } else if is_external_link_url(url) {
                    format!("#link(\"{}\")[{label}]", escape_typst_string(url))
                } else {
                    label
                }
            }
            NodeValue::Image(link) => {
                let raw_url = link.url.trim();
                let raw_alt = node_to_plain_text(node);
                if is_remote_url(raw_url) {
                    return self.register_remote_image(raw_url, &raw_alt, false, None);
                }
                if is_data_image_url(raw_url) {
                    return self.register_data_image(raw_url, &raw_alt, false, None);
                }
                self.register_local_image(raw_url, &raw_alt, false, None)
                    .unwrap_or_default()
            }
            NodeValue::Math(math) => {
                let expr = latex_to_typst_math(&math.literal);
                if expr.starts_with("#raw(") {
                    if math.display_math {
                        format!("#align(center)[{expr}]")
                    } else {
                        expr
                    }
                } else if math.display_math {
                    format!("$ {expr} $")
                } else {
                    format!("${expr}$")
                }
            }
            NodeValue::FootnoteReference(fref) => {
                if let Some(&id) = self.footnote_id_map.get(&fref.name) {
                    format!("#footnote(<mt-note-{id}>)")
                } else if let Some(&fn_node) = self.footnote_defs.get(&fref.name)
                    && self.visiting_footnotes.insert(fref.name.clone())
                {
                    let mut parts = Vec::new();
                    for child in fn_node.children() {
                        let rendered = if matches!(child.data.borrow().value, NodeValue::Paragraph)
                        {
                            self.render_inlines(child)
                        } else {
                            self.render_block(child, 0)
                        };
                        if !rendered.trim().is_empty() {
                            parts.push(rendered);
                        }
                    }
                    self.visiting_footnotes.remove(&fref.name);
                    let body = parts.join(" ").trim().to_string();
                    // Only reuse via `#let mt-note-N` when top-level (not nested inside another footnote).
                    if self.visiting_footnotes.is_empty() {
                        let id = self.footnote_defs_emitted.len() + 1;
                        self.footnote_id_map.insert(fref.name.clone(), id);
                        self.footnote_defs_emitted.push((id, body));
                        format!("#footnote(mt-note-{id})<mt-note-{id}>")
                    } else {
                        format!("#footnote[{body}]")
                    }
                } else {
                    escape_typst_text(&format!("[^{}]", fref.name))
                }
            }
            _ => self.render_inlines(node),
        }
    }

    fn render_table(&mut self, node: &'a AstNode<'a>, alignments: &[TableAlignment]) -> String {
        let rows: Vec<&'a AstNode<'a>> = node.children().collect();
        if rows.is_empty() {
            return String::new();
        }
        let ncols = rows
            .iter()
            .map(|r| r.children().count())
            .max()
            .unwrap_or(1)
            .max(1);
        let mut widths = vec![0usize; ncols];
        for &row in &rows {
            for (i, cell) in row.children().enumerate() {
                if i < ncols {
                    let w = char_display_width(&node_to_plain_text(cell));
                    if w > widths[i] {
                        widths[i] = w;
                    }
                }
            }
        }
        let col_specs = compute_table_columns(ncols, &widths);
        let align_specs: Vec<&'static str> = (0..ncols)
            .map(|i| match alignments.get(i).copied() {
                Some(TableAlignment::Center) => "center",
                Some(TableAlignment::Right) => "right",
                _ => "left",
            })
            .collect();

        let render_row = |compiler: &mut Self, row: &'a AstNode<'a>| -> String {
            let cells: Vec<&'a AstNode<'a>> = row.children().collect();
            let mut out = Vec::with_capacity(ncols);
            for i in 0..ncols {
                let inner = cells
                    .get(i)
                    .map(|&cell| escape_paragraph_line_starts(&compiler.render_inlines(cell)))
                    .unwrap_or_default();
                out.push(format!("[{inner}]"));
            }
            out.join(", ")
        };

        let header_cells = render_row(self, rows[0]);
        let mut lines = Vec::new();
        if self.number_figures {
            self.table_number += 1;
            let n = self.table_number;
            lines.push("#mt-numbered-table(mt-table-head-style)[#table(".to_string());
            lines.push(format!("  columns: ({}),", col_specs.join(", ")));
            lines.push(format!("  align: ({}),", align_specs.join(", ")));
            lines.push(format!(
                "  table.header(mt-table-caption({n}, {ncols}), {header_cells}),"
            ));
            for &row in &rows[1..] {
                lines.push(format!("  {},", render_row(self, row)));
            }
            lines.push(format!(") <mt-tbl-{n}>]"));
        } else {
            lines.push("#table(".to_string());
            lines.push(format!("  columns: ({}),", col_specs.join(", ")));
            lines.push(format!("  align: ({}),", align_specs.join(", ")));
            lines.push(format!("  table.header({header_cells}),"));
            for &row in &rows[1..] {
                lines.push(format!("  {},", render_row(self, row)));
            }
            lines.push(")".to_string());
        }
        lines.join("\n")
    }

    fn render_list(
        &mut self,
        node: &'a AstNode<'a>,
        list_type: ListType,
        start: usize,
        indent_level: usize,
    ) -> String {
        let ordered = list_type == ListType::Ordered;
        let pad = "  ".repeat(indent_level);
        let items: Vec<&'a AstNode<'a>> = node.children().collect();

        if ordered && start != 1 {
            let mut out = format!("{pad}#enum(start: {start})");
            for item in items {
                let mut inner_parts = Vec::new();
                for child in item.children() {
                    let rendered = self.render_block(child, 0);
                    if !rendered.is_empty() {
                        inner_parts.push(rendered);
                    }
                }
                out.push_str(&format!("[\n{}\n]", inner_parts.join("\n\n")));
            }
            return out;
        }

        let all_tasks = !ordered
            && !items.is_empty()
            && items
                .iter()
                .all(|item| matches!(item.data.borrow().value, NodeValue::TaskItem(_)));
        if all_tasks {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let checked = matches!(item.data.borrow().value, NodeValue::TaskItem(Some(_)));
                let mut parts = Vec::new();
                for child in item.children() {
                    let rendered = if matches!(child.data.borrow().value, NodeValue::Paragraph) {
                        self.render_paragraph(child)
                    } else {
                        self.render_block(child, 0)
                    };
                    if !rendered.trim().is_empty() {
                        parts.push(rendered);
                    }
                }
                let joined = parts.join("\n\n");
                out.push(format!(
                    "{pad}#block(above: 0.55em, below: 0.55em)[#list(marker: [#mt-task({checked})], body-indent: 0.4em)[{joined}]]"
                ));
            }
            return out.join("\n");
        }

        let marker = if ordered { "+" } else { "-" };
        let mut out = Vec::new();
        for item in items {
            let is_task = matches!(item.data.borrow().value, NodeValue::TaskItem(_));
            let checked = matches!(item.data.borrow().value, NodeValue::TaskItem(Some(_)));
            let item_children: Vec<&'a AstNode<'a>> = item.children().collect();
            if item_children.is_empty() {
                if is_task {
                    if ordered {
                        out.push(format!("{pad}{marker} #mt-task({checked}) "));
                    } else {
                        out.push(format!(
                            "{pad}#block(above: 0.55em, below: 0.55em)[#list(marker: [#mt-task({checked})], body-indent: 0.4em)[]]"
                        ));
                    }
                } else {
                    out.push(format!("{pad}{marker}"));
                }
                continue;
            }
            let first = item_children[0];
            let first_text = if matches!(first.data.borrow().value, NodeValue::Paragraph) {
                let rendered = self.render_paragraph(first);
                let mut lines = rendered.lines();
                let head = lines.next().unwrap_or("");
                let mut combined = head.to_string();
                for line in lines {
                    combined.push('\n');
                    if !line.is_empty() {
                        combined.push_str(&format!("{pad}  {line}"));
                    }
                }
                combined
            } else {
                let b = self.render_block(first, indent_level + 1);
                b.trim_start().to_string()
            };
            if is_task {
                if ordered {
                    out.push(format!("{pad}{marker} #mt-task({checked}) {first_text}"));
                } else {
                    out.push(format!(
                        "{pad}#block(above: 0.55em, below: 0.55em)[#list(marker: [#mt-task({checked})], body-indent: 0.4em)[{first_text}]]"
                    ));
                }
            } else {
                out.push(format!("{pad}{marker} {first_text}"));
            }

            for &sub in &item_children[1..] {
                if matches!(sub.data.borrow().value, NodeValue::List(_)) {
                    out.push(self.render_block(sub, indent_level + 1));
                } else {
                    let rendered = self.render_block(sub, indent_level + 1);
                    let indented: Vec<String> = rendered
                        .lines()
                        .map(|l| {
                            if l.is_empty() {
                                String::new()
                            } else {
                                format!("{pad}  {l}")
                            }
                        })
                        .collect();
                    out.push(indented.join("\n"));
                }
            }
        }
        out.join("\n")
    }

    fn render_blockquote(&mut self, node: &'a AstNode<'a>) -> String {
        let children: Vec<&'a AstNode<'a>> = node.children().collect();
        if let Some(&first_para) = children.first()
            && matches!(first_para.data.borrow().value, NodeValue::Paragraph)
        {
            let para_children: Vec<&'a AstNode<'a>> = first_para.children().collect();
            if let Some(&first_inline) = para_children.first()
                && let NodeValue::Text(ref t) = first_inline.data.borrow().value.clone()
                && let Some((kind, rest_text)) = strip_manual_alert_prefix(t)
            {
                let mut first_line = escape_typst_text(rest_text);
                let mut skip_break = rest_text.is_empty();
                for &inline in &para_children[1..] {
                    if skip_break
                        && matches!(
                            inline.data.borrow().value,
                            NodeValue::SoftBreak | NodeValue::LineBreak
                        )
                    {
                        skip_break = false;
                        continue;
                    }
                    skip_break = false;
                    first_line.push_str(&self.render_inline(inline));
                }
                let mut parts = Vec::new();
                let first_trimmed = escape_paragraph_line_starts(&first_line);
                if !first_trimmed.trim().is_empty() {
                    parts.push(first_trimmed);
                }
                for &child in &children[1..] {
                    let r = self.render_block(child, 0);
                    if !r.trim().is_empty() {
                        parts.push(r);
                    }
                }
                return format!("#callout(kind: \"{kind}\")[\n{}\n]", parts.join("\n\n"));
            }
        }

        let parts: Vec<String> = children
            .iter()
            .map(|&c| self.render_block(c, 0))
            .filter(|s| !s.trim().is_empty())
            .collect();
        format!("#quote(block: true)[\n{}\n]", parts.join("\n\n"))
    }

    fn is_line_break_or_ws(node: &'a AstNode<'a>) -> bool {
        match &node.data.borrow().value {
            NodeValue::SoftBreak | NodeValue::LineBreak => true,
            NodeValue::Text(t) => t.trim().is_empty(),
            _ => false,
        }
    }

    fn extract_single_image(node: &'a AstNode<'a>) -> Option<(&'a AstNode<'a>, Option<String>)> {
        match &node.data.borrow().value {
            NodeValue::Image(_) => Some((node, None)),
            NodeValue::Link(link) => {
                let meaningful: Vec<&'a AstNode<'a>> = node
                    .children()
                    .filter(|c| !Self::is_line_break_or_ws(c))
                    .collect();
                if meaningful.len() != 1 {
                    return None;
                }
                let (img, inner_href) = Self::extract_single_image(meaningful[0])?;
                let outer = link.url.trim();
                let href = if is_external_link_url(outer) {
                    Some(outer.to_string())
                } else {
                    inner_href
                };
                Some((img, href))
            }
            NodeValue::Strong | NodeValue::Emph => {
                let meaningful: Vec<&'a AstNode<'a>> = node
                    .children()
                    .filter(|c| !Self::is_line_break_or_ws(c))
                    .collect();
                if meaningful.len() != 1 {
                    return None;
                }
                Self::extract_single_image(meaningful[0])
            }
            _ => None,
        }
    }

    fn is_standalone_node(children: &[&'a AstNode<'a>], idx: usize) -> bool {
        let mut before_ok = true;
        for &prev in children[..idx].iter().rev() {
            match &prev.data.borrow().value {
                NodeValue::SoftBreak | NodeValue::LineBreak => break,
                NodeValue::Text(t) if t.trim().is_empty() => continue,
                _ => {
                    before_ok = false;
                    break;
                }
            }
        }
        if !before_ok {
            return false;
        }
        for &next in &children[idx + 1..] {
            match &next.data.borrow().value {
                NodeValue::SoftBreak | NodeValue::LineBreak => return true,
                NodeValue::Text(t) if t.trim().is_empty() => continue,
                _ => return false,
            }
        }
        true
    }

    fn should_promote_paragraph_image(&self, children: &[&'a AstNode<'a>], idx: usize) -> bool {
        let Some((img_node, _)) = Self::extract_single_image(children[idx]) else {
            return false;
        };
        let NodeValue::Image(ref link) = img_node.data.borrow().value.clone() else {
            return false;
        };
        let raw_url = link.url.trim();
        let raw_alt = node_to_plain_text(img_node);
        let (_, width_px) = parse_alt_and_width(&raw_alt);
        if is_remote_url(raw_url) && is_inline_badge_url(raw_url) {
            return false;
        }
        if Self::is_standalone_node(children, idx) {
            return true;
        }
        if width_px.is_some_and(|w| w <= 120) {
            return false;
        }
        if is_remote_url(raw_url) || is_data_image_url(raw_url) {
            return true;
        }
        if let Some(path) = self.resolve_local_asset_path(raw_url)
            && path.is_file()
            && let Ok((w, h)) = image::image_dimensions(&path)
            && w <= 120
            && h <= 48
        {
            return false;
        }
        true
    }

    fn render_paragraph(&mut self, node: &'a AstNode<'a>) -> String {
        let children: Vec<&'a AstNode<'a>> = node.children().collect();
        let promoted: Vec<bool> = (0..children.len())
            .map(|i| self.should_promote_paragraph_image(&children, i))
            .collect();
        if !promoted.iter().any(|&p| p) {
            return escape_paragraph_line_starts(&self.render_inlines(node));
        }

        let mut parts = Vec::new();
        let mut seg_start = 0usize;
        let flush_segment =
            |compiler: &mut Self, slice: &[&'a AstNode<'a>], parts: &mut Vec<String>| {
                let mut start = 0;
                let mut end = slice.len();
                while start < end && Self::is_line_break_or_ws(slice[start]) {
                    start += 1;
                }
                while end > start && Self::is_line_break_or_ws(slice[end - 1]) {
                    end -= 1;
                }
                if start < end {
                    let mut text = String::new();
                    for &ch in &slice[start..end] {
                        text.push_str(&compiler.render_inline(ch));
                    }
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        parts.push(escape_paragraph_line_starts(trimmed));
                    }
                }
            };

        for (i, &child) in children.iter().enumerate() {
            if promoted[i] {
                flush_segment(self, &children[seg_start..i], &mut parts);
                seg_start = i + 1;
                if let Some((img_node, link_url)) = Self::extract_single_image(child)
                    && let NodeValue::Image(ref link) = img_node.data.borrow().value.clone()
                {
                    let raw_url = link.url.trim();
                    let raw_alt = node_to_plain_text(img_node);
                    if is_remote_url(raw_url) {
                        parts.push(self.register_remote_image(raw_url, &raw_alt, true, link_url));
                    } else if is_data_image_url(raw_url) {
                        parts.push(self.register_data_image(raw_url, &raw_alt, true, link_url));
                    } else if let Some(tok) =
                        self.register_local_image(raw_url, &raw_alt, true, link_url)
                    {
                        parts.push(tok);
                    }
                }
            }
        }
        flush_segment(self, &children[seg_start..], &mut parts);
        parts.join("\n\n")
    }

    fn render_block(&mut self, node: &'a AstNode<'a>, indent_level: usize) -> String {
        let val = node.data.borrow().value.clone();
        match val {
            NodeValue::Heading(h) => {
                let eff_level = if self.shift_headings {
                    (h.level as usize + 1).saturating_sub(self.min_heading_level as usize)
                } else {
                    h.level as usize
                }
                .clamp(1, 6);
                let hashes = "=".repeat(eff_level);
                let text = self.render_inlines(node);
                let trimmed = text.trim();
                if !trimmed.is_empty()
                    && let Some(label_id) = self
                        .heading_labels
                        .get(&(node as *const AstNode<'a> as usize))
                {
                    format!("{hashes} {trimmed}\n<{label_id}>")
                } else {
                    format!("{hashes} {trimmed}")
                }
            }
            NodeValue::Paragraph => self.render_paragraph(node),
            NodeValue::BlockQuote => self.render_blockquote(node),
            NodeValue::Alert(alert) => {
                let kind = match alert.alert_type {
                    AlertType::Note => "note",
                    AlertType::Tip => "tip",
                    AlertType::Important => "important",
                    AlertType::Warning => "warning",
                    AlertType::Caution => "caution",
                };
                let parts: Vec<String> = node
                    .children()
                    .map(|c| self.render_block(c, 0))
                    .filter(|s| !s.trim().is_empty())
                    .collect();
                if let Some(title) = alert.title.filter(|t| !t.trim().is_empty()) {
                    format!(
                        "#callout(kind: \"{kind}\", title: \"{}\")[\n{}\n]",
                        escape_typst_string(title.trim()),
                        parts.join("\n\n")
                    )
                } else {
                    format!("#callout(kind: \"{kind}\")[\n{}\n]", parts.join("\n\n"))
                }
            }
            NodeValue::CodeBlock(cb) => {
                let lang = cb.info.split_whitespace().next().unwrap_or("");
                if lang.eq_ignore_ascii_case("mermaid") {
                    let id = format!("mmd-{}", self.mermaid_blocks.len() + 1);
                    self.mermaid_blocks.push(MermaidBlock {
                        id: id.clone(),
                        code: cb.literal.clone(),
                    });
                    return self.format_token("MERMAID", &id);
                }
                let mut max_ticks = 0usize;
                let mut run = 0usize;
                for ch in cb.literal.chars() {
                    if ch == '`' {
                        run += 1;
                        if run > max_ticks {
                            max_ticks = run;
                        }
                    } else {
                        run = 0;
                    }
                }
                let fence = "`".repeat((max_ticks + 1).max(3));
                let safe_lang: String = lang
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
                    .collect();
                let body = cb.literal.trim_end_matches(['\r', '\n']);
                format!("{fence}{safe_lang}\n{body}\n{fence}")
            }
            NodeValue::Math(math) => {
                let expr = latex_to_typst_math(&math.literal);
                if expr.starts_with("#raw(") {
                    format!("#align(center)[{expr}]")
                } else {
                    format!("$ {expr} $")
                }
            }
            NodeValue::Table(tbl) => self.render_table(node, &tbl.alignments),
            NodeValue::List(list) => {
                self.render_list(node, list.list_type, list.start, indent_level)
            }
            NodeValue::ThematicBreak => "#line(length: 100%)".to_string(),
            NodeValue::HtmlBlock(hb) => {
                let raw = hb.literal.trim();
                if is_html_comment(raw) {
                    String::new()
                } else if is_html_hr(raw) {
                    "#line(length: 100%)".to_string()
                } else {
                    escape_typst_text(raw)
                }
            }
            _ => {
                let parts: Vec<String> = node
                    .children()
                    .map(|c| self.render_block(c, indent_level))
                    .filter(|s| !s.trim().is_empty())
                    .collect();
                parts.join("\n\n")
            }
        }
    }
}

pub fn placeholder_token(nonce: &str, kind: &str, id: &str) -> String {
    if nonce.is_empty() {
        format!("<<MD2TYPST_{kind}_{id}>>")
    } else {
        format!("<<MD2TYPST_{nonce}_{kind}_{id}>>")
    }
}

#[cfg(test)]
pub fn compile_markdown_to_typst(
    markdown_text: &str,
    options: &CompileMdOptions,
) -> CompiledMarkdown {
    compile_markdown_to_typst_with_nonce(markdown_text, options, "")
}

pub fn compile_markdown_to_typst_with_nonce(
    markdown_text: &str,
    options: &CompileMdOptions,
    token_nonce: &str,
) -> CompiledMarkdown {
    let arena = Arena::new();
    let opts = comrak_options();
    let root = parse_document(&arena, markdown_text, &opts);

    let source_dir = options
        .source_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();

    let mut footnote_defs = HashMap::new();
    let mut raw_blocks = Vec::new();

    for child in root.children() {
        match &child.data.borrow().value {
            NodeValue::FrontMatter(_) => continue,
            NodeValue::FootnoteDefinition(def) => {
                footnote_defs.insert(def.name.clone(), child);
                continue;
            }
            _ => raw_blocks.push(child),
        }
    }

    let omitted_ptr = find_omitted_opening_h1(&raw_blocks, &options.opening_title);
    let min_heading_level = if options.shift_headings {
        compute_min_heading_level(&raw_blocks, omitted_ptr)
    } else {
        1
    };
    let (heading_labels, anchor_to_label) = collect_heading_anchors(&raw_blocks, omitted_ptr);

    let mut compiler = Compiler {
        source_dir,
        assets_rel_dir: options.assets_rel_dir.clone(),
        token_nonce: token_nonce.to_string(),
        in_link: false,
        shift_headings: options.shift_headings,
        min_heading_level,
        number_figures: options.number_figures,
        table_number: 0,
        mermaid_blocks: Vec::new(),
        local_assets: Vec::new(),
        local_images: Vec::new(),
        data_images: Vec::new(),
        remote_images: Vec::new(),
        warnings: Vec::new(),
        asset_map: HashMap::new(),
        used_names: HashSet::new(),
        footnote_defs,
        visiting_footnotes: HashSet::new(),
        footnote_id_map: HashMap::new(),
        footnote_defs_emitted: Vec::new(),
        heading_labels,
        anchor_to_label,
        referenced_labels: HashSet::new(),
    };

    let mut body_parts = Vec::new();
    let mut omitted_title = false;
    let mut omitted_label: Option<String> = None;

    for block in raw_blocks {
        let block_ptr = block as *const AstNode<'_> as usize;
        if omitted_ptr == Some(block_ptr) {
            omitted_title = true;
            omitted_label = compiler.heading_labels.get(&block_ptr).cloned();
            continue;
        }
        let rendered = if options.review_nav_to_quote && is_review_nav_paragraph(block) {
            let inner = compiler.render_block(block, 0);
            format!("#quote(block: true)[\n{inner}\n]")
        } else {
            compiler.render_block(block, 0)
        };
        if !rendered.trim().is_empty() {
            body_parts.push(rendered);
        }
    }

    if let Some(label_id) = omitted_label
        && compiler.referenced_labels.contains(&label_id)
    {
        body_parts.insert(0, format!("#metadata(\"mt-title\") <{label_id}>"));
    }

    let mut typst_body = body_parts.join("\n\n");
    if !compiler.footnote_defs_emitted.is_empty() {
        let mut defs = String::new();
        for (id, body) in &compiler.footnote_defs_emitted {
            defs.push_str(&format!("#let mt-note-{id} = [{body}]\n"));
        }
        defs.push('\n');
        typst_body.insert_str(0, &defs);
    }

    CompiledMarkdown {
        typst_body,
        mermaid_blocks: compiler.mermaid_blocks,
        local_assets: compiler.local_assets,
        local_images: compiler.local_images,
        data_images: compiler.data_images,
        remote_images: compiler.remote_images,
        warnings: compiler.warnings,
        token_nonce: compiler.token_nonce,
        omitted_title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_switch_respects_individual_layout_overrides() {
        let mut inspected = inspect_markdown(
            "---\ntitle: Title\nshow_toc: true\ntocDepth: 4\n---\nBody",
            Path::new("notes.md"),
        );
        let brief = crate::md2typst::TemplateDefaults {
            show_cover: false,
            show_toc: false,
            shift_headings: false,
            ..Default::default()
        };
        let meta = &mut inspected.metadata;
        let overrides = &mut inspected.layout_overrides;
        overrides.apply_defaults(meta, &brief);
        assert!(!meta.show_cover);
        assert!(meta.show_toc);
        assert_eq!(meta.toc_depth, 4);
        assert!(!meta.shift_headings);
        meta.shift_headings = true;
        overrides.shift_headings = true;
        overrides.apply_defaults(meta, &brief);
        assert!(meta.shift_headings);
        overrides.apply_defaults(meta, &Default::default());
        assert!(meta.show_cover);
        assert_eq!(meta.toc_depth, 4);
    }

    #[test]
    fn shifts_headings_and_converts_review_nav() {
        let md = "# 封面大标题\n\n## 第一章\n\n**评审导航**：请核查此节。\n\n### 1.1 小节\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: true,
                review_nav_to_quote: true,
                opening_title: OpeningTitle::Auto("封面大标题".into()),
                number_figures: false,
            },
        );
        assert!(out.omitted_title);
        assert!(!out.typst_body.contains("封面大标题"));
        assert!(out.typst_body.contains("= 第一章"));
        assert!(out.typst_body.contains("== 1.1 小节"));
        assert!(
            out.typst_body
                .contains("#quote(block: true)[\n#strong[评审导航]")
        );
    }

    #[test]
    fn computes_smart_table_columns_and_numbered_table_headers() {
        let md = "| 编号 | 详细说明 |\n| :--- | :--- |\n| A1 | 这是一段非常非常长的中文表格说明文字，用来验证列宽逻辑 |\n\n| ID | Type | Default | Notes |\n|---|---|---|---|\n| foo | bool | true | ok |\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: false,
            },
        );
        assert!(out.typst_body.starts_with("#table("));
        assert!(!out.typst_body.contains("#figure("));
        assert!(!out.typst_body.contains("table.hline()"));
        assert!(out.typst_body.contains("columns: (auto, auto)"));
        assert!(out.typst_body.contains("table.header([编号], [详细说明]),"));
        assert!(out.typst_body.contains("fr,"));

        let numbered = compile_markdown_to_typst(
            "[表 1](#tbl-1)\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: true,
            },
        );
        assert!(numbered.typst_body.contains("#mt-ref(\"tbl\", 1)[表 1]"));
        assert!(
            numbered
                .typst_body
                .contains("#mt-numbered-table(mt-table-head-style)[#table(")
        );
        assert!(
            numbered
                .typst_body
                .contains("table.header(mt-table-caption(1, 2), [A], [B]),")
        );
        assert!(numbered.typst_body.contains("<mt-tbl-1>"));
    }

    #[test]
    fn wraps_standalone_image_in_non_breakable_block_and_dedups_assets() {
        let md = "![图1](./img/图%201.png)\n\n![图2](./other/图%201.png)\n\n![远程](https://example.com/a.png)\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: false,
            },
        );
        assert_eq!(out.local_assets.len(), 2);
        assert_eq!(out.local_assets[0].target_file_name, "图_1.png");
        assert_eq!(out.local_assets[1].target_file_name, "图_1-1.png");
        assert_eq!(out.local_images.len(), 2);
        assert!(out.local_images[0].is_block);
        assert_eq!(out.local_images[0].rel_path, "spec.assets/图_1.png");
        assert!(out.typst_body.contains("<<MD2TYPST_LOCAL_IMG_limg-1>>"));
        assert_eq!(
            format_typst_image(
                &out.local_images[0].rel_path,
                out.local_images[0].is_block,
                out.local_images[0].width_px,
                out.local_images[0].link_url.as_deref()
            ),
            "#block(width: 100%, breakable: false, align(center, image(\"spec.assets/图_1.png\")))"
        );
        assert_eq!(out.remote_images.len(), 1);
        assert!(out.remote_images[0].is_block);
        assert!(out.typst_body.contains("<<MD2TYPST_REMOTE_IMG_rimg-1>>"));
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn splits_single_newline_paragraph_images_and_parses_width_hints() {
        let md = "如下图：\n![gcovr_xxx_detail.png](https://example.com/1.png)\n文件名较之前带上了下划线，如下图：\n![gcovr_xxx_main.png|612](https://example.com/2.png)\n后续说明。[文件](file:///C:/img/test.png)\n![小图|320](file:///C:/docs/img/local%20pic.png)\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: false,
            },
        );
        assert_eq!(out.remote_images.len(), 2);
        assert!(out.remote_images[0].is_block);
        assert_eq!(out.remote_images[0].alt, "gcovr_xxx_detail.png");
        assert_eq!(out.remote_images[0].width_px, None);

        assert!(out.remote_images[1].is_block);
        assert_eq!(out.remote_images[1].alt, "gcovr_xxx_main.png");
        assert_eq!(out.remote_images[1].width_px, Some(612));

        assert!(
            out.typst_body
                .contains("如下图：\n\n<<MD2TYPST_REMOTE_IMG_rimg-1>>\n\n文件名较之前带上了下划线")
        );
        assert!(out.typst_body.contains("<<MD2TYPST_LOCAL_IMG_limg-1>>"));
        assert_eq!(out.local_images.len(), 1);
        assert_eq!(out.local_images[0].width_px, Some(320));
        assert!(out.local_images[0].is_block);
        assert_eq!(
            out.local_assets[0].src_abs_path,
            PathBuf::from("C:/docs/img/local pic.png")
        );
        assert_eq!(
            format_typst_image("spec.assets/a.png", true, Some(612), None),
            "#block(width: 100%, breakable: false, align(center, image(\"spec.assets/a.png\")))"
        );
        assert_eq!(
            format_typst_image(
                "spec.assets/a.png",
                true,
                Some(320),
                Some("https://example.com")
            ),
            "#block(width: 100%, breakable: false, align(center, link(\"https://example.com\", image(\"spec.assets/a.png\", width: 240pt))))"
        );
    }

    #[test]
    fn promotes_inline_paragraph_screenshots_without_stretching_justified_text() {
        let md = "可以发现多了 `xxx.main.c.html`，用浏览器打开 `xxx.html`，如下图： [![gcovr_xxx_detail.png](https://example.com/1.png)](https://example.com/1.png) 文件名较之前带上了下划线，如下图： ![gcovr_xxx_main.png|612](https://example.com/2.png)\n\n状态 [![badge](https://img.shields.io/badge/a-b-green)](https://example.com) 与小图标 ![icon|24](https://example.com/icon.png) 保持行内。\n\n- 列表项说明： ![item.png](https://example.com/item.png)\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: false,
            },
        );
        assert_eq!(out.remote_images.len(), 5);
        assert!(out.remote_images[0].is_block);
        assert_eq!(
            out.remote_images[0].link_url.as_deref(),
            Some("https://example.com/1.png")
        );
        assert!(out.remote_images[1].is_block);
        assert_eq!(out.remote_images[1].link_url, None);
        assert!(!out.remote_images[2].is_block);
        assert!(!out.remote_images[3].is_block);
        assert!(out.remote_images[4].is_block);

        assert!(out.typst_body.contains(
            "如下图：\n\n<<MD2TYPST_REMOTE_IMG_rimg-1>>\n\n文件名较之前带上了下划线，如下图：\n\n<<MD2TYPST_REMOTE_IMG_rimg-2>>"
        ));
        assert!(
            out.typst_body
                .contains("状态 #link(\"https://example.com\")[<<MD2TYPST_REMOTE_IMG_rimg-3>>] 与小图标 <<MD2TYPST_REMOTE_IMG_rimg-4>> 保持行内。")
        );
        assert!(
            out.typst_body
                .contains("- 列表项说明：\n\n  <<MD2TYPST_REMOTE_IMG_rimg-5>>")
        );
    }

    #[test]
    fn resolves_heading_anchors_and_strips_non_clickable_relative_links() {
        let md = "# 文档总标题\n\n试一下：[主题定制](/blog/customize) · [本篇的流程图](#流程图) · [编码跳转](#%E6%B5%81%E7%A8%8B%E5%9B%BE) · [重复节](#小结-1) · [缺失锚点](#不存在) · [官网](https://example.com) · [回顶部](#文档总标题)\n\n## 流程图\n\n内容 A\n\n### 小结\n\n第一个\n\n### 小结\n\n第二个\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: true,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Hide,
                number_figures: false,
            },
        );
        assert!(out.omitted_title);
        assert!(out.typst_body.contains("#metadata(\"mt-title\") <md-h-1>"));
        assert!(out.typst_body.contains("= 流程图\n<md-h-2>"));
        assert!(out.typst_body.contains("== 小结\n<md-h-3>"));
        assert!(out.typst_body.contains("== 小结\n<md-h-4>"));
        assert!(!out.typst_body.contains("/blog/customize"));
        assert!(out.typst_body.contains("试一下：主题定制"));
        assert!(out.typst_body.contains("#link(<md-h-2>)[本篇的流程图]"));
        assert!(out.typst_body.contains("#link(<md-h-2>)[编码跳转]"));
        assert!(out.typst_body.contains("#link(<md-h-4>)[重复节]"));
        assert!(out.typst_body.contains("#link(<md-h-1>)[回顶部]"));
        assert!(out.typst_body.contains("缺失锚点"));
        assert!(!out.typst_body.contains("#不存在"));
        assert!(
            out.typst_body
                .contains("#link(\"https://example.com\")[官网]")
        );
    }

    #[test]
    fn collects_data_image_uris_as_block_or_inline() {
        let md = "前文。\n\n![内嵌图|200](data:image/png;base64,iVBORw0KGgo=)\n\n行内 ![微标|24](data:image/svg+xml,%3Csvg/%3E) 结束。\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: false,
            },
        );
        assert_eq!(out.data_images.len(), 2);
        assert!(out.data_images[0].is_block);
        assert_eq!(out.data_images[0].width_px, Some(200));
        assert!(!out.data_images[1].is_block);
        assert!(out.typst_body.contains("<<MD2TYPST_DATA_IMG_dimg-1>>"));
        assert!(out.typst_body.contains("<<MD2TYPST_DATA_IMG_dimg-2>>"));
    }

    #[test]
    fn renders_callouts_footnotes_tasks_mermaid_and_math() {
        let md = "> [!WARNING]\n> 小心操作\n\n- [x] 完成\n- [ ] 待办\n\n==重点高亮== 参考[^1] 与重复[^1] 与公式 $\\frac{a}{b}$。\n\n```mermaid\ngraph TD;\nA-->B;\n```\n\n---\n\n[^1]: 这是脚注内容。\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: false,
            },
        );
        assert!(
            out.typst_body
                .contains("#callout(kind: \"warning\")[\n小心操作\n]")
        );
        assert!(out.typst_body.contains("#let mt-note-1 = [这是脚注内容。]"));
        assert!(out.typst_body.contains("#footnote(mt-note-1)<mt-note-1>"));
        assert!(out.typst_body.contains("#footnote(<mt-note-1>)"));
        assert!(out.typst_body.contains("#highlight[重点高亮]"));
        assert!(out.typst_body.contains("$frac(a, b)$"));
        assert!(out.typst_body.contains("<<MD2TYPST_MERMAID_mmd-1>>"));
        assert!(out.typst_body.contains("#mt-task(true)"));
        assert!(out.typst_body.contains("#mt-task(false)"));
        assert!(out.typst_body.contains("#line(length: 100%)"));
        assert_eq!(out.mermaid_blocks.len(), 1);
    }

    #[test]
    fn handles_display_math_nested_latex_escaping_and_cyclic_footnotes() {
        let md = "行内 $a\\times b$ 与嵌套 $\\frac{x^{2}}{y} + \\sqrt{\\alpha + \\beta}$。\n\n$$\n\\int_0^\\infty e^{-x} dx\n$$\n\n反引号 `a` 与多行：  \n= 假标题\n\n循环引用[^a] 与多注释 <!-- 1 --> 可见 <!-- 2 -->\n\n[^a]: 前段[^b]\n[^b]: 回指[^a]\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: false,
            },
        );
        assert!(out.typst_body.contains("$a times b$"));
        assert!(
            out.typst_body
                .contains("$frac(x^(2), y) + sqrt(alpha + beta)$")
        );
        assert!(
            out.typst_body.contains("$ integral_0^infinity e^(-x) dx $"),
            "unexpected typst_body:\n{}",
            out.typst_body
        );
        assert!(out.typst_body.contains("\\= 假标题"));
        assert!(out.typst_body.contains("#footnote("));
        assert!(out.typst_body.contains("可见"));
        assert!(!is_html_comment("<!-- a --> text <!-- b -->"));
        assert!(is_html_comment("<!-- a --> <!-- b -->"));
        assert!(escape_typst_text("`code`").contains("\\`code\\`"));
        assert_eq!(
            format_typst_image(
                "spec.assets/icon.png",
                false,
                Some(24),
                Some("https://example.com")
            ),
            "#box(link(\"https://example.com\", image(\"spec.assets/icon.png\", width: 18pt)))"
        );
    }

    #[test]
    fn blocks_local_asset_path_traversal_and_non_images() {
        let md = "![traversal](../../secret.png)\n\n![outside](file:///C:/Windows/win.png)\n\n![notimg](./notes.txt)\n\n![ok](./imgs/ok.png)\n";
        let out = compile_markdown_to_typst(
            md,
            &CompileMdOptions {
                source_path: PathBuf::from("C:/docs/spec.md"),
                assets_rel_dir: "spec.assets".into(),
                shift_headings: false,
                review_nav_to_quote: false,
                opening_title: OpeningTitle::Keep,
                number_figures: false,
            },
        );
        assert_eq!(out.local_assets.len(), 1);
        assert_eq!(
            out.local_assets[0].src_abs_path,
            PathBuf::from("C:/docs/imgs/ok.png")
        );
    }
}
