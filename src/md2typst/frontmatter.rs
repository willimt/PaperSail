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

fn split_frontmatter(markdown: &str) -> Option<(&str, &str)> {
    let clean = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let after_open = clean
        .strip_prefix("---\r\n")
        .or_else(|| clean.strip_prefix("---\n"))?;

    let mut offset = 0usize;
    for segment in after_open.split_inclusive('\n') {
        let trimmed = segment.trim_end_matches(['\r', '\n']);
        if trimmed == "---" {
            let yaml = &after_open[..offset];
            let body = &after_open[offset + segment.len()..];
            return Some((yaml, body));
        }
        offset += segment.len();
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
        .replace('\t', "\\t")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

pub fn parse_frontmatter(markdown: &str) -> FrontmatterData {
    let Some((yaml, _)) = split_frontmatter(markdown) else {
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
                if let Some(n) = parse_toc_depth(&scalar) {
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

// Only the YAML header participates in conflict detection. Edits to the body
// made in another editor are copied from disk at the time of write-back.
pub(crate) type HeaderRevision = Option<[u8; 32]>;

pub(crate) fn header_revision(markdown: &str) -> HeaderRevision {
    use sha2::{Digest, Sha256};
    split_frontmatter(markdown).map(|(yaml, _)| Sha256::digest(yaml).into())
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
    let (yaml, body) = split_frontmatter(markdown).unwrap_or(("", clean));
    let mut output = format!("{bom}---{eol}");
    let fields = [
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
        ("cover", Some(meta.show_cover.to_string())),
        ("toc", Some(meta.show_toc.to_string())),
        ("tocDepth", Some(meta.toc_depth.clamp(1, 4).to_string())),
        ("shiftHeadings", Some(meta.shift_headings.to_string())),
    ];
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
            other => other,
        };
        let Some((key, value)) = fields.iter().find(|(field, _)| *field == key) else {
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
            "cover" | "toc" | "shiftHeadings"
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
    for (key, value) in fields {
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
        let updated = update_frontmatter(md, &meta).unwrap();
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
        let updated = update_frontmatter(md, &meta).unwrap();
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
