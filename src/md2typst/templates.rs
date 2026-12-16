use super::parser::escape_typst_text;
use super::{DocumentMetadata, TemplateConfig, TemplateDefaults};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;
use zip::write::SimpleFileOptions;

const MAX_ZIP_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 256;

struct BuiltinAsset {
    id: &'static str,
    manifest: &'static str,
    template: &'static str,
}

const BUILTINS: [BuiltinAsset; 3] = [
    BuiltinAsset {
        id: "formal-spec",
        manifest: include_str!("../../assets/templates/formal-spec/template.json"),
        template: include_str!("../../assets/templates/formal-spec/template.typ"),
    },
    BuiltinAsset {
        id: "tech-doc",
        manifest: include_str!("../../assets/templates/tech-doc/template.json"),
        template: include_str!("../../assets/templates/tech-doc/template.typ"),
    },
    BuiltinAsset {
        id: "brief-report",
        manifest: include_str!("../../assets/templates/brief-report/template.json"),
        template: include_str!("../../assets/templates/brief-report/template.typ"),
    },
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawManifest {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    name_en: String,
    description: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    description_en: String,
    version: String,
    author: String,
    tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tags_en: Vec<String>,
    entry: String,
    defaults: TemplateDefaults,
}

pub struct TemplateManager {
    user_dir: PathBuf,
}

impl TemplateManager {
    pub fn load_default() -> Result<Self, String> {
        let user_dir = crate::preferences::data_dir()?.join("templates");
        fs::create_dir_all(&user_dir).map_err(|e| e.to_string())?;
        Ok(Self { user_dir })
    }

    #[cfg(test)]
    pub fn with_user_dir(user_dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&user_dir).map_err(|e| e.to_string())?;
        Ok(Self { user_dir })
    }

    pub fn user_dir(&self) -> &Path {
        &self.user_dir
    }

    pub fn list_templates(&self) -> Vec<TemplateConfig> {
        let mut out = Vec::new();
        for b in BUILTINS {
            let manifest: RawManifest = serde_json::from_str(b.manifest).unwrap_or_default();
            out.push(TemplateConfig {
                id: if manifest.id.is_empty() {
                    b.id.to_string()
                } else {
                    manifest.id
                },
                name: if manifest.name.is_empty() {
                    b.id.to_string()
                } else {
                    manifest.name
                },
                name_en: manifest.name_en,
                description: manifest.description,
                description_en: manifest.description_en,
                version: if manifest.version.is_empty() {
                    "1.0.0".into()
                } else {
                    manifest.version
                },
                author: if manifest.author.is_empty() {
                    "PaperSail".into()
                } else {
                    manifest.author
                },
                tags: manifest.tags,
                tags_en: manifest.tags_en,
                builtin: true,
                entry: if manifest.entry.is_empty() {
                    "template.typ".into()
                } else {
                    manifest.entry
                },
                dir_path: None,
                has_placeholders: b.template.contains("$body$"),
                defaults: manifest.defaults,
            });
        }

        let mut customs = self.read_user_templates();
        customs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        out.extend(customs);
        out
    }

    fn read_user_templates(&self) -> Vec<TemplateConfig> {
        let Ok(entries) = fs::read_dir(&self.user_dir) else {
            return Vec::new();
        };
        let mut seen_ids: HashSet<String> = BUILTINS.iter().map(|b| b.id.to_string()).collect();
        let mut list = Vec::new();
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_dir() {
                continue;
            }
            let dir_path = entry.path();
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            if dir_name.starts_with('.') {
                continue;
            }
            let manifest: RawManifest = fs::read_to_string(dir_path.join("template.json"))
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();

            let candidate_id = if manifest.id.trim().is_empty() {
                dir_name.clone()
            } else {
                manifest.id.trim().to_string()
            };
            if !seen_ids.insert(candidate_id.clone()) {
                continue;
            }

            let candidate_entry = sanitize_entry_rel_path(&manifest.entry)
                .unwrap_or_else(|| "template.typ".to_string());
            let resolved_entry = if dir_path.join(&candidate_entry).is_file() {
                candidate_entry
            } else if let Some(first_typ) = find_first_typ_in_dir(&dir_path) {
                first_typ
            } else {
                continue;
            };

            let Ok(typ_content) = fs::read_to_string(dir_path.join(&resolved_entry)) else {
                continue;
            };

            list.push(TemplateConfig {
                id: candidate_id,
                name: if manifest.name.is_empty() {
                    dir_name
                } else {
                    manifest.name
                },
                name_en: manifest.name_en,
                description: manifest.description,
                description_en: manifest.description_en,
                version: if manifest.version.is_empty() {
                    "1.0.0".into()
                } else {
                    manifest.version
                },
                author: if manifest.author.is_empty() {
                    "自定义".into()
                } else {
                    manifest.author
                },
                tags: manifest.tags,
                tags_en: manifest.tags_en,
                builtin: false,
                entry: resolved_entry,
                dir_path: Some(dir_path),
                has_placeholders: typ_content.contains("$body$"),
                defaults: manifest.defaults,
            });
        }
        list
    }

    pub fn get_template(&self, id: &str) -> Result<TemplateConfig, String> {
        self.list_templates()
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("未找到模板: {id}"))
    }

    pub fn read_template_source(&self, id: &str) -> Result<String, String> {
        if let Some(b) = BUILTINS.iter().find(|b| b.id == id) {
            return Ok(b.template.to_string());
        }
        let tpl = self.get_template(id)?;
        let dir = tpl.dir_path.ok_or_else(|| format!("模板目录缺失: {id}"))?;
        fs::read_to_string(dir.join(&tpl.entry)).map_err(|e| e.to_string())
    }

    pub fn copy_template_assets_with_overwrite(
        &self,
        id: &str,
        dest_root: &Path,
        overwrite: bool,
        reserved: &[&Path],
    ) -> Result<Vec<PathBuf>, String> {
        let tpl = self.get_template(id)?;
        let Some(src_dir) = tpl.dir_path else {
            return Ok(Vec::new());
        };
        let mut font_dirs = Vec::new();
        if src_dir.is_dir() {
            fs::create_dir_all(dest_root).map_err(|e| e.to_string())?;
            if dest_root
                .canonicalize()
                .map_err(|e| e.to_string())?
                .starts_with(src_dir.canonicalize().map_err(|e| e.to_string())?)
            {
                return Err(crate::tr_format!(
                    "请将输出目录设在当前模板目录之外。",
                    "Choose an output folder outside the current template folder."
                ));
            }
            font_dirs.push(src_dir.clone());
            copy_dir_filtered(
                &src_dir, &src_dir, dest_root, &tpl.entry, overwrite, reserved,
            )?;
        }
        Ok(font_dirs)
    }

    fn ensure_unique_id(&self, base: &str) -> String {
        let existing: HashSet<String> = self.list_templates().into_iter().map(|t| t.id).collect();
        let slug = sanitize_slug(base);
        let mut candidate = slug.clone();
        let mut idx = 1usize;
        while existing.contains(&candidate) || self.user_dir.join(&candidate).exists() {
            candidate = format!("{slug}-{idx}");
            idx += 1;
        }
        candidate
    }

    pub fn import_typ_file(&self, typ_path: &Path) -> Result<TemplateConfig, String> {
        if !typ_path.is_file() {
            return Err(format!("模板文件不存在: {}", typ_path.display()));
        }
        let content = fs::read_to_string(typ_path).map_err(|e| e.to_string())?;
        let base_name = typ_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("template");
        let id = self.ensure_unique_id(base_name);
        let dest_dir = self.user_dir.join(&id);
        fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
        fs::write(dest_dir.join("template.typ"), content).map_err(|e| e.to_string())?;

        let file_name = typ_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("template.typ");
        let manifest = RawManifest {
            id: id.clone(),
            name: base_name.to_string(),
            name_en: String::new(),
            description: format!("从 {file_name} 导入的自定义模板"),
            description_en: format!("Custom template imported from {file_name}"),
            version: "1.0.0".into(),
            author: "用户导入".into(),
            tags: vec!["自定义".into(), "导入".into()],
            tags_en: vec!["Custom".into(), "Imported".into()],
            entry: "template.typ".into(),
            defaults: TemplateDefaults::default(),
        };
        write_manifest(&dest_dir, &manifest)?;
        self.get_template(&id)
    }

    pub fn import_zip_bundle(&self, zip_path: &Path) -> Result<TemplateConfig, String> {
        if !zip_path.is_file() {
            return Err(format!("压缩包不存在: {}", zip_path.display()));
        }
        let file = fs::File::open(zip_path).map_err(|e| e.to_string())?;
        let mut archive = ZipArchive::new(file).map_err(|e| format!("无法读取压缩包: {e}"))?;
        if archive.is_empty() {
            return Err("模板压缩包为空。".into());
        }
        if archive.len() > MAX_ZIP_ENTRIES {
            return Err(format!("模板压缩包条目过多（上限 {MAX_ZIP_ENTRIES}）。"));
        }

        let stage = tempfile::Builder::new()
            .prefix(".stage-")
            .tempdir_in(&self.user_dir)
            .map_err(|e| e.to_string())?;
        let stage_dir = stage.path();

        let mut total_bytes = 0u64;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let rel_path = sanitize_zip_rel_path(entry.name())?;
            if rel_path.as_os_str().is_empty() {
                continue;
            }
            let target = stage_dir.join(&rel_path);
            if entry.is_dir() {
                fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            } else {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut out = fs::File::create_new(&target).map_err(|e| e.to_string())?;
                let mut buf = [0u8; 16384];
                loop {
                    let n = entry.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    total_bytes = total_bytes
                        .checked_add(n as u64)
                        .ok_or_else(|| "模板压缩包解压体积过大。".to_string())?;
                    if total_bytes > MAX_ZIP_BYTES {
                        return Err("模板压缩包解压体积超过 32 MiB 上限。".into());
                    }
                    out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                }
            }
        }

        let mut content_root = stage_dir.to_owned();
        let top: Vec<_> = fs::read_dir(stage_dir)
            .map_err(|e| e.to_string())?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy() != "__MACOSX")
            .collect();
        if top.len() == 1 && top[0].file_type().is_ok_and(|ft| ft.is_dir()) {
            content_root = top[0].path();
        }

        let mut manifest: RawManifest = fs::read_to_string(content_root.join("template.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if !manifest.id.trim().is_empty() && BUILTINS.iter().any(|b| b.id == manifest.id.trim()) {
            return Err(crate::tr_format!(
                "模板 ID 与内置模板冲突: {}",
                "Template ID collides with built-in template: {}",
                manifest.id.trim()
            ));
        }

        let entry_file = if let Some(safe_entry) = sanitize_entry_rel_path(&manifest.entry)
            && content_root.join(&safe_entry).is_file()
        {
            safe_entry
        } else if content_root.join("template.typ").is_file() {
            "template.typ".to_string()
        } else if let Some(found) = find_first_typ_in_dir(&content_root) {
            found
        } else {
            return Err(crate::tr_format!(
                "模板压缩包中未找到 .typ 模板文件。",
                "No .typ template file found inside the zip archive."
            ));
        };

        let zip_stem = zip_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("template");
        let base_slug = if manifest.id.trim().is_empty() {
            zip_stem
        } else {
            manifest.id.trim()
        };
        let id = self.ensure_unique_id(base_slug);
        let dest_dir = self.user_dir.join(&id);
        // Publish a complete, readable template in one rename. A bad
        // bundle must not leave a broken template or reserve its ID.
        fs::read_to_string(content_root.join(&entry_file)).map_err(|e| e.to_string())?;

        manifest.id = id.clone();
        if manifest.name.trim().is_empty() {
            manifest.name = zip_stem.to_string();
        }
        if manifest.description.trim().is_empty() {
            let zip_name = zip_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("bundle.zip");
            manifest.description = format!("从 {zip_name} 导入的模板包");
            if manifest.description_en.trim().is_empty() {
                manifest.description_en = format!("Template bundle imported from {zip_name}");
            }
        }
        if manifest.version.trim().is_empty() {
            manifest.version = "1.0.0".into();
        }
        if manifest.author.trim().is_empty() {
            manifest.author = "用户导入".into();
        }
        if manifest.tags.is_empty() {
            manifest.tags = vec!["模板包".into()];
            if manifest.tags_en.is_empty() {
                manifest.tags_en = vec!["Bundle".into()];
            }
        }
        manifest.entry = entry_file;
        write_manifest(&content_root, &manifest)?;
        fs::rename(&content_root, &dest_dir).map_err(|e| e.to_string())?;
        self.get_template(&id)
    }

    pub fn duplicate_template(&self, source_id: &str) -> Result<TemplateConfig, String> {
        let src = self.get_template(source_id)?;
        let id = self.ensure_unique_id(&format!("{}-copy", src.id));
        let dest_dir = self.user_dir.join(&id);
        fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;

        if let Some(src_dir) = &src.dir_path {
            copy_dir_recursive(src_dir, &dest_dir)?;
        } else {
            let source = self.read_template_source(&src.id)?;
            fs::write(dest_dir.join(&src.entry), source).map_err(|e| e.to_string())?;
        }

        let mut tags: Vec<String> = src.tags.into_iter().filter(|t| t != "内置").collect();
        if !tags.iter().any(|t| t == "自定义") {
            tags.push("自定义".into());
        }
        let mut tags_en: Vec<String> = src
            .tags_en
            .into_iter()
            .filter(|t| t != "Built-in")
            .collect();
        if !tags_en.is_empty() && !tags_en.iter().any(|t| t == "Custom") {
            tags_en.push("Custom".into());
        }
        let name_en = if src.name_en.is_empty() {
            String::new()
        } else {
            format!("{} (Copy)", src.name_en)
        };
        let manifest = RawManifest {
            id: id.clone(),
            name: format!("{} (副本)", src.name),
            name_en,
            description: src.description,
            description_en: src.description_en,
            version: src.version,
            author: "自定义".into(),
            tags,
            tags_en,
            entry: src.entry,
            defaults: src.defaults,
        };
        write_manifest(&dest_dir, &manifest)?;
        self.get_template(&id)
    }

    pub fn delete_template(&self, id: &str) -> Result<(), String> {
        let tpl = self.get_template(id)?;
        if tpl.builtin {
            return Err("内置模板不可删除。".into());
        }
        let dir = tpl.dir_path.ok_or_else(|| format!("模板目录缺失: {id}"))?;
        fs::remove_dir_all(&dir).map_err(|e| e.to_string())
    }

    pub fn export_template_zip(&self, id: &str, dest_zip: &Path) -> Result<(), String> {
        let tpl = self.get_template(id)?;
        let parent = dest_zip
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        if let Some(dir) = &tpl.dir_path
            && parent
                .canonicalize()
                .map_err(|e| e.to_string())?
                .starts_with(dir.canonicalize().map_err(|e| e.to_string())?)
        {
            return Err(crate::tr_format!(
                "请将压缩包保存到该模板目录之外。",
                "Save the ZIP outside this template folder."
            ));
        }
        let file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        let mut writer = zip::ZipWriter::new(file);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        if let Some(dir) = &tpl.dir_path {
            write_dir_to_zip(dir, dir, &mut writer, opts)?;
        } else if let Some(b) = BUILTINS.iter().find(|b| b.id == id) {
            // The importer reserves built-in IDs. Give the exported copy
            // its own ID so users can customize and re-import it.
            let mut manifest: RawManifest =
                serde_json::from_str(b.manifest).map_err(|e| e.to_string())?;
            manifest.id = format!("{}-copy", b.id);
            manifest.name.push_str(" (副本)");
            manifest.name_en.push_str(" (Copy)");
            writer
                .start_file("template.json", opts)
                .map_err(|e| e.to_string())?;
            serde_json::to_writer_pretty(&mut writer, &manifest).map_err(|e| e.to_string())?;
            writer
                .start_file(&tpl.entry, opts)
                .map_err(|e| e.to_string())?;
            writer
                .write_all(b.template.as_bytes())
                .map_err(|e| e.to_string())?;
        }
        writer
            .finish()
            .map_err(|e| e.to_string())?
            .persist(dest_zip)
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

pub fn apply_template(
    template_source: &str,
    metadata: &DocumentMetadata,
    body_typst: &str,
) -> String {
    let title = if metadata.title.trim().is_empty() {
        "未命名文档"
    } else {
        metadata.title.trim()
    };
    let safe_title = escape_typst_text(title);
    let safe_subtitle = escape_typst_text(&metadata.subtitle);
    let safe_author = escape_typst_text(&metadata.author);
    let safe_date = escape_typst_text(&metadata.date);
    let show_cover = if metadata.show_cover { "true" } else { "false" };
    let show_toc = if metadata.show_toc { "true" } else { "false" };
    let toc_depth = metadata.toc_depth.clamp(1, 4).to_string();

    if template_source.contains("$body$") {
        return template_source
            .replace("$title$", &safe_title)
            .replace("$subtitle$", &safe_subtitle)
            .replace("$author$", &safe_author)
            .replace("$date$", &safe_date)
            .replace("$show_cover$", show_cover)
            .replace("$show_toc$", show_toc)
            .replace("$toc_depth$", &toc_depth)
            .replace("$body$", body_typst);
    }

    let compat_callout = if body_typst.contains("#callout(")
        && !template_source.contains("#let callout")
    {
        "#let callout(kind: \"note\", title: none, body) = block(width: 100%, breakable: true, stroke: (left: 2.5pt + luma(120)), inset: (x: 10pt, y: 8pt), fill: luma(246))[#if title != none [*#title*\\ ]#body]\n\n"
    } else {
        ""
    };

    if let Some(fn_name) = detect_template_entry_fn(template_source) {
        if has_show_directive(template_source, fn_name) {
            return format!("{template_source}\n\n{compat_callout}{body_typst}\n");
        }
        if entry_fn_accepts_title(template_source, fn_name) {
            return format!(
                "{template_source}\n\n#show: {fn_name}.with(\n  title: [{safe_title}],\n)\n\n{compat_callout}{body_typst}\n"
            );
        }
        return format!("{template_source}\n\n#show: {fn_name}\n\n{compat_callout}{body_typst}\n");
    }

    format!("{template_source}\n\n{compat_callout}{body_typst}\n")
}

fn entry_fn_accepts_title(source: &str, fn_name: &str) -> bool {
    let pat = format!("#let {fn_name}");
    let mut offset = 0usize;
    for line in source.split_inclusive('\n') {
        let trimmed_len = line.len() - line.trim_start().len();
        let trimmed = &line[trimmed_len..];
        if let Some(after) = trimmed.strip_prefix(&pat)
            && after.trim_start().starts_with('(')
        {
            let rest = &source[offset + trimmed_len + pat.len()..];
            if let Some(open) = rest.find('(') {
                let params_start = &rest[open + 1..];
                let mut depth = 1usize;
                let mut end_idx = None;
                for (i, ch) in params_start.char_indices() {
                    match ch {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                end_idx = Some(i);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                let params = end_idx.map_or(params_start, |idx| &params_start[..idx]);
                return params
                    .split(',')
                    .map(|p| p.split(':').next().unwrap_or("").trim())
                    .any(|name| name == "title");
            }
        }
        offset += line.len();
    }
    false
}

fn detect_template_entry_fn(source: &str) -> Option<&'static str> {
    for candidate in ["doc", "project", "template", "conf"] {
        let pat = format!("#let {candidate}");
        for line in source.lines() {
            let trimmed = line.trim_start();
            if let Some(after) = trimmed.strip_prefix(&pat)
                && after.trim_start().starts_with('(')
            {
                return Some(candidate);
            }
        }
    }
    None
}

fn has_show_directive(source: &str, fn_name: &str) -> bool {
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(after_show) = trimmed.strip_prefix("#show") {
            let after_colon = after_show.trim_start();
            if let Some(after_fn) = after_colon.strip_prefix(':') {
                let name = after_fn.trim_start();
                if let Some(rest) = name.strip_prefix(fn_name)
                    && rest
                        .chars()
                        .next()
                        .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                {
                    return true;
                }
            }
        }
    }
    false
}

fn sanitize_slug(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        let valid = lower.is_ascii_alphanumeric()
            || matches!(lower, '-' | '_')
            || ('\u{4e00}'..='\u{9fa5}').contains(&lower);
        if valid {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let mut trimmed: String = out
        .trim_matches('-')
        .chars()
        .take(64)
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    if trimmed.is_empty() {
        return format!("template-{}", unique_suffix());
    }
    if is_reserved_windows_name(&trimmed) {
        trimmed = format!("tpl-{trimmed}");
    }
    trimmed
}

fn unique_suffix() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1)
}

fn find_first_typ_in_dir(dir: &Path) -> Option<String> {
    let entries = fs::read_dir(dir).ok()?;
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|ft| ft.is_file()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with(".typ").then_some(name)
        })
        .collect();
    names.sort();
    names.into_iter().next()
}

fn write_manifest(dir: &Path, manifest: &RawManifest) -> Result<(), String> {
    let json = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    fs::write(dir.join("template.json"), json).map_err(|e| e.to_string())
}

fn is_reserved_windows_name(name: &str) -> bool {
    let cleaned = name.trim_end_matches([' ', '.']);
    if cleaned.is_empty() || cleaned.len() != name.len() {
        return true;
    }
    let stem = cleaned.split('.').next().unwrap_or("").to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
}

fn sanitize_entry_rel_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let rel = sanitize_zip_rel_path(trimmed).ok()?;
    let is_typ = rel
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("typ"));
    if rel.as_os_str().is_empty() || !is_typ {
        return None;
    }
    Some(rel.to_string_lossy().replace('\\', "/"))
}

fn sanitize_zip_rel_path(name: &str) -> Result<PathBuf, String> {
    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains(':') {
        return Err(format!("压缩包包含不安全路径: {name}"));
    }
    let mut rel = PathBuf::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || is_reserved_windows_name(seg) {
            return Err(format!("压缩包包含不安全路径: {name}"));
        }
        rel.push(seg);
    }
    for comp in rel.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(format!("压缩包路径越界: {name}"));
        }
    }
    Ok(rel)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn copy_dir_filtered(
    root: &Path,
    src: &Path,
    dst: &Path,
    skip_entry: &str,
    overwrite: bool,
    reserved: &[&Path],
) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "template.json" || rel == skip_entry {
            continue;
        }
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let target = dst.join(entry.file_name());
        // A bundle can include a sample PDF or Typst source. It must not
        // populate this document's destinations before the compiler runs.
        if reserved.iter().any(|p| super::same_output_path(p, &target)) {
            continue;
        }
        if ty.is_dir() {
            if target.is_symlink() {
                return Err(crate::tr_format!(
                    "模板资源目录不能是符号链接：{}",
                    "Template asset folder cannot be a symbolic link: {}",
                    target.display()
                ));
            }
            copy_dir_filtered(root, &path, &target, skip_entry, overwrite, reserved)?;
        } else if ty.is_file() {
            if overwrite {
                fs::copy(&path, &target).map_err(|e| e.to_string())?;
            } else if !target.exists() {
                // Existing output folders may be shared with source assets. Avoid
                // truncating another writer's file or following a dangling symlink.
                let mut file = tempfile::NamedTempFile::new_in(dst).map_err(|e| e.to_string())?;
                let mut source = fs::File::open(&path).map_err(|e| e.to_string())?;
                std::io::copy(&mut source, &mut file).map_err(|e| e.to_string())?;
                file.persist_noclobber(&target).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

fn write_dir_to_zip<W: Write + std::io::Seek>(
    root: &Path,
    cur: &Path,
    writer: &mut zip::ZipWriter<W>,
    opts: SimpleFileOptions,
) -> Result<(), String> {
    for entry in fs::read_dir(cur).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let path = entry.path();
        if ty.is_dir() {
            write_dir_to_zip(root, &path, writer, opts)?;
        } else if ty.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            writer.start_file(rel, opts).map_err(|e| e.to_string())?;
            let mut file = fs::File::open(&path).map_err(|e| e.to_string())?;
            std::io::copy(&mut file, writer).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_three_builtins_and_applies_placeholders_and_compat_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().to_path_buf()).unwrap();
        let list = mgr.list_templates();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].id, "formal-spec");
        assert_eq!(list[1].id, "tech-doc");
        assert_eq!(list[2].id, "brief-report");

        let meta = DocumentMetadata {
            title: "测试 #标题".into(),
            subtitle: "V1".into(),
            author: "Alice".into(),
            date: "2026-12-03".into(),
            show_cover: true,
            show_toc: false,
            toc_depth: 3,
            shift_headings: true,
        };
        let src = mgr.read_template_source("formal-spec").unwrap();
        let applied = apply_template(&src, &meta, "= 章节\n正文");
        assert!(applied.contains("title: [测试 \\#标题]"));
        assert!(applied.contains("show-toc: false"));
        assert!(applied.contains("toc-depth: 3"));
        assert!(applied.contains("= 章节\n正文"));

        let compat = apply_template("#let project(title: \"\", body) = { body }", &meta, "正文");
        assert!(compat.contains("#show: project.with(\n  title: [测试 \\#标题],\n)"));

        let multiline = apply_template(
            "#let project(\n  title: \"\",\n  body,\n) = {\n  body\n}",
            &meta,
            "正文",
        );
        assert!(multiline.contains("#show: project.with(\n  title: [测试 \\#标题],\n)"));

        let prefix_fn = apply_template(
            "#let doc-header(title: none) = []\n#let doc(body) = { body }",
            &meta,
            "正文",
        );
        assert!(prefix_fn.contains("#show: doc\n"));
        assert!(!prefix_fn.contains("doc.with("));

        assert_eq!(sanitize_slug("CON"), "tpl-con");
        assert_eq!(sanitize_slug("nul"), "tpl-nul");
    }

    #[test]
    fn builtins_round_trip_as_custom_templates_and_export_never_includes_itself() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let exported = tmp.path().join("template.zip");
        for tpl in mgr.list_templates() {
            mgr.export_template_zip(&tpl.id, &exported).unwrap();
            let copy = mgr.import_zip_bundle(&exported).unwrap();
            assert!(!copy.builtin);
            assert_ne!(copy.id, tpl.id);
            assert_eq!(copy.defaults, tpl.defaults);
            assert_eq!(
                mgr.read_template_source(&copy.id).unwrap(),
                mgr.read_template_source(&tpl.id).unwrap()
            );
            let internal = copy.dir_path.as_ref().unwrap().join("keep.zip");
            fs::write(&internal, b"existing ZIP").unwrap();
            assert!(mgr.export_template_zip(&copy.id, &internal).is_err());
            assert_eq!(fs::read(internal).unwrap(), b"existing ZIP");
        }
    }

    #[test]
    fn copying_a_template_skips_existing_assets_and_rejects_recursive_destinations() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let template = mgr.duplicate_template("brief-report").unwrap();
        let folder = template.dir_path.unwrap();
        let dest = tmp.path().join("out");
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("logo.svg"), "original").unwrap();
        fs::write(folder.join("logo.svg"), "sample").unwrap();
        fs::write(folder.join("other.svg"), "additional").unwrap();
        mgr.copy_template_assets_with_overwrite(&template.id, &dest, false, &[])
            .unwrap();
        assert_eq!(fs::read(dest.join("logo.svg")).unwrap(), b"original");
        assert_eq!(fs::read(dest.join("other.svg")).unwrap(), b"additional");
        let nested = folder.join("out");
        assert!(
            mgr.copy_template_assets_with_overwrite(&template.id, &nested, false, &[])
                .is_err()
        );
        assert!(!nested.join("out").exists());
    }

    #[test]
    fn invalid_template_source_does_not_leave_a_partial_import() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let zip = tmp.path().join("bad.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&zip).unwrap());
        writer
            .start_file("bundle/template.typ", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&[0xff]).unwrap();
        writer.finish().unwrap();
        assert!(mgr.import_zip_bundle(&zip).is_err());
        assert_eq!(fs::read_dir(mgr.user_dir()).unwrap().count(), 0);
    }

    #[test]
    fn imports_exports_duplicates_deletes_and_blocks_zip_slip() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();

        let dup = mgr.duplicate_template("brief-report").unwrap();
        assert!(!dup.builtin);
        let zip_out = tmp.path().join("exported.zip");
        mgr.export_template_zip(&dup.id, &zip_out).unwrap();
        let imported = mgr.import_zip_bundle(&zip_out).unwrap();
        assert_ne!(imported.id, dup.id);
        assert!(mgr.delete_template("formal-spec").is_err());
        mgr.delete_template(&dup.id).unwrap();
        mgr.delete_template(&imported.id).unwrap();

        // Zip Slip rejection
        let bad_zip = tmp.path().join("evil.zip");
        {
            let file = fs::File::create(&bad_zip).unwrap();
            let mut w = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            w.start_file("../escape.typ", opts).unwrap();
            w.write_all(b"// bad").unwrap();
            w.finish().unwrap();
        }
        assert!(mgr.import_zip_bundle(&bad_zip).is_err());
    }

    #[test]
    fn builtin_templates_expose_bilingual_metadata_and_preserve_on_duplicate() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let list = mgr.list_templates();
        for tpl in &list {
            assert!(!tpl.name_en.is_empty(), "missing nameEn for {}", tpl.id);
            assert!(
                !tpl.description_en.is_empty(),
                "missing descriptionEn for {}",
                tpl.id
            );
            assert!(!tpl.tags_en.is_empty(), "missing tagsEn for {}", tpl.id);
            assert_eq!(tpl.display_name_for(false), tpl.name);
            assert_eq!(tpl.display_name_for(true), tpl.name_en);
            assert_eq!(tpl.display_description_for(false), tpl.description);
            assert_eq!(tpl.display_description_for(true), tpl.description_en);
            assert_eq!(tpl.display_tags_for(false), tpl.tags.as_slice());
            assert_eq!(tpl.display_tags_for(true), tpl.tags_en.as_slice());
        }

        let dup = mgr.duplicate_template("tech-doc").unwrap();
        assert_eq!(dup.display_name_for(true), "Modern Tech Doc (Copy)");
        assert_eq!(dup.display_author_for(true), "Custom");
        assert!(dup.display_tags_for(true).iter().any(|t| t == "Custom"));
        mgr.delete_template(&dup.id).unwrap();
    }

    #[test]
    fn blocks_path_traversal_in_template_manifest_entry() {
        assert_eq!(sanitize_entry_rel_path("../../escape.typ"), None);
        assert_eq!(sanitize_entry_rel_path("C:\\evil.typ"), None);
        assert_eq!(sanitize_entry_rel_path("sub/readme.txt"), None);
        assert_eq!(
            sanitize_entry_rel_path("sub\\custom.typ").as_deref(),
            Some("sub/custom.typ")
        );

        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let zip_path = tmp.path().join("traversal-entry.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut w = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            w.start_file("template.json", opts).unwrap();
            w.write_all(br#"{"name":"Safe","entry":"../../evil.typ"}"#)
                .unwrap();
            w.start_file("template.typ", opts).unwrap();
            w.write_all(b"= OK\n$body$").unwrap();
            w.finish().unwrap();
        }
        let tpl = mgr.import_zip_bundle(&zip_path).unwrap();
        assert_eq!(tpl.entry, "template.typ");
        mgr.delete_template(&tpl.id).unwrap();

        let collide_zip = tmp.path().join("collide.zip");
        {
            let file = fs::File::create(&collide_zip).unwrap();
            let mut w = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            w.start_file("template.json", opts).unwrap();
            w.write_all(br#"{"id":"formal-spec","name":"Hijack"}"#)
                .unwrap();
            w.start_file("template.typ", opts).unwrap();
            w.write_all(b"= Hijack\n$body$").unwrap();
            w.finish().unwrap();
        }
        assert!(mgr.import_zip_bundle(&collide_zip).is_err());

        let reserved_zip = tmp.path().join("reserved.zip");
        {
            let file = fs::File::create(&reserved_zip).unwrap();
            let mut w = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            w.start_file("trail ./bad.typ", opts).unwrap();
            w.write_all(b"= Bad").unwrap();
            w.finish().unwrap();
        }
        assert!(mgr.import_zip_bundle(&reserved_zip).is_err());

        let meta = DocumentMetadata::default();
        let compat_no_title = apply_template(
            "#let project(body) = { body }",
            &meta,
            "#callout(kind: \"note\")[Hi]",
        );
        assert!(compat_no_title.contains("#show: project\n"));
        assert!(!compat_no_title.contains("project.with("));
        assert!(compat_no_title.contains("#let callout("));
    }
}
