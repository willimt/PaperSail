use super::frontmatter::{PageMargin, sanitize_doc_lang, sanitize_typst_paper};
use super::parser::{escape_typst_string, escape_typst_text};
use super::{DocumentMetadata, TemplateConfig, TemplateDefaults, TemplateLabels};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::ZipArchive;
use zip::write::SimpleFileOptions;

const MAX_ZIP_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 256;

const PRELUDE: &str = include_str!("../../assets/templates/prelude.typ");

struct BuiltinAsset {
    id: &'static str,
    manifest: &'static str,
    template: &'static str,
    preview: &'static [u8],
}

macro_rules! builtin_asset {
    ($id:literal) => {
        BuiltinAsset {
            id: $id,
            manifest: include_str!(concat!("../../assets/templates/", $id, "/template.json")),
            template: include_str!(concat!("../../assets/templates/", $id, "/template.typ")),
            preview: include_bytes!(concat!("../../assets/templates/", $id, "/preview.png")),
        }
    };
}

const BUILTINS: [BuiltinAsset; 6] = [
    builtin_asset!("formal-spec"),
    builtin_asset!("tech-doc"),
    builtin_asset!("brief-report"),
    builtin_asset!("ink-essay"),
    builtin_asset!("research-paper"),
    builtin_asset!("field-notes"),
];

pub(crate) fn builtin_previews() -> impl Iterator<Item = (&'static str, &'static [u8])> {
    BUILTINS.iter().map(|asset| (asset.id, asset.preview))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawManifest {
    id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    base_template: String,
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
    labels: TemplateLabels,
    labels_en: TemplateLabels,
}

impl TemplateConfig {
    /// Editable copies opt in to the same layout rules as their base built-in.
    pub fn layout_family(&self) -> Option<&str> {
        let id = if self.builtin {
            &self.id
        } else {
            &self.base_template
        };
        BUILTINS.iter().find(|b| b.id == id).map(|b| b.id)
    }

    pub fn displays_title(&self, meta: &DocumentMetadata, source: &str) -> bool {
        if let Some(family) = self.layout_family() {
            let cover_only = matches!(family, "tech-doc" | "formal-spec");
            let compact = meta.compact == Some(true);
            if cover_only && !compact && !meta.show_cover {
                return false;
            }
            if self.builtin {
                return true;
            }
            let header = template_header(source);
            let marker = if cover_only && compact {
                "mt-title-block(doc-title"
            } else {
                "mt-balanced-title("
            };
            return header.contains("{{DOC_TITLE}}")
                && code_parts(header).any(|(_, code)| code.contains(marker));
        }
        source.contains("$body$") && source.contains("$title$")
    }

    pub fn supports_numbered_tables(&self, source: &str) -> bool {
        self.builtin
            || code_parts(template_header(source))
                .any(|(_, code)| code.contains("#let mt-table-head-style"))
    }

    pub fn number_figures_enabled(&self, meta: &DocumentMetadata, source: &str) -> bool {
        self.layout_family().is_some_and(|family| {
            meta.layout
                .number_figures
                .unwrap_or(matches!(family, "formal-spec" | "research-paper"))
                && self.supports_numbered_tables(source)
        })
    }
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
        for b in &BUILTINS {
            let manifest: RawManifest = serde_json::from_str(b.manifest).unwrap_or_default();
            out.push(TemplateConfig {
                id: if manifest.id.is_empty() {
                    b.id.to_string()
                } else {
                    manifest.id
                },
                base_template: String::new(),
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
                has_placeholders: has_template_placeholders(b.template),
                defaults: manifest.defaults,
                labels: manifest.labels,
                labels_en: manifest.labels_en,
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
                base_template: manifest.base_template,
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
                has_placeholders: has_template_placeholders(&typ_content),
                defaults: manifest.defaults,
                labels: manifest.labels,
                labels_en: manifest.labels_en,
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
            base_template: String::new(),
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
            labels: TemplateLabels::default(),
            labels_en: TemplateLabels::default(),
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
        let base_template = if src.builtin {
            src.id.clone()
        } else {
            src.base_template.clone()
        };
        let manifest = RawManifest {
            id: id.clone(),
            base_template,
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
            labels: src.labels,
            labels_en: src.labels_en,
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

fn has_template_placeholders(source: &str) -> bool {
    body_slots(source).next().is_some() || source.contains("$body$")
}

/// Byte offsets in the original source for active `{{BODY}}` slots.
fn body_slots(source: &str) -> impl Iterator<Item = usize> + '_ {
    code_parts(source)
        .flat_map(|(base, code)| code.match_indices("{{BODY}}").map(move |(at, _)| base + at))
}

fn template_header(source: &str) -> &str {
    &source[..body_slots(source).next().unwrap_or(source.len())]
}

/// Yield active Typst spans skipping comments, quoted strings, and raw backtick blocks.
fn code_parts(source: &str) -> impl Iterator<Item = (usize, &str)> {
    let bytes = source.as_bytes();
    let mut start = 0;
    let mut pos = 0;
    std::iter::from_fn(move || {
        while pos < bytes.len() {
            let end = pos;
            match &bytes[pos..] {
                [b'/', b'/', ..] if pos == 0 || bytes[pos - 1] != b':' => {
                    pos += bytes[pos..]
                        .iter()
                        .position(|b| matches!(b, b'\r' | b'\n'))
                        .unwrap_or(bytes.len() - pos);
                }
                [b'/', b'*', ..] => {
                    pos += 2;
                    let mut depth = 1usize;
                    while depth > 0 && pos < bytes.len() {
                        match &bytes[pos..] {
                            [b'/', b'*', ..] => {
                                depth += 1;
                                pos += 2;
                            }
                            [b'*', b'/', ..] => {
                                depth -= 1;
                                pos += 2;
                            }
                            _ => pos += 1,
                        }
                    }
                }
                [b'"', ..] => {
                    pos += 1;
                    while pos < bytes.len() {
                        let ch = bytes[pos];
                        pos += 1;
                        if ch == b'"' {
                            break;
                        }
                        if ch == b'\\' && pos < bytes.len() {
                            pos += 1;
                        }
                    }
                }
                [b'`', ..] => {
                    let ticks = |at: usize| bytes[at..].iter().take_while(|&&b| b == b'`').count();
                    let size = ticks(pos);
                    pos += size;
                    while size != 2 && pos < bytes.len() {
                        let count = ticks(pos);
                        pos += count.max(1);
                        if count == size {
                            break;
                        }
                    }
                }
                [b'\\', ..] => {
                    pos += 1;
                    pos += source[pos..].chars().next().map_or(0, char::len_utf8);
                }
                _ => {
                    pos += 1;
                    continue;
                }
            }
            let from = start;
            start = pos;
            if from != end {
                return Some((from, &source[from..end]));
            }
        }
        let from = start;
        start = bytes.len();
        (from < start).then(|| (from, &source[from..]))
    })
}

fn has_let_binding(source: &str, name: &str) -> bool {
    code_parts(source).any(|(_, code)| {
        code.lines().any(|line| {
            let trimmed = line.trim_start();
            let Some(after_hash) = trimmed.strip_prefix("#let") else {
                return false;
            };
            let after_ws = after_hash.trim_start();
            if after_ws.len() == after_hash.len() {
                return false;
            }
            let Some(rest) = after_ws.strip_prefix(name) else {
                return false;
            };
            let rest_trimmed = rest.trim_start();
            rest_trimmed.starts_with('(') || rest_trimmed.starts_with('=')
        })
    })
}

fn uses_marktype_prelude(template: &TemplateConfig, source: &str) -> bool {
    template.builtin || code_parts(source).any(|(_, code)| code.contains("mt-"))
}

const DEFAULT_CALLOUT: &str = r#"#let callout(kind: "note", title: none, body) = {
  let labels = (
    note: "{{NOTE_LABEL}}", tip: "{{TIP_LABEL}}", important: "{{IMPORTANT_LABEL}}",
    warning: "{{WARNING_LABEL}}", caution: "{{CAUTION_LABEL}}",
  )
  let heading = if title != none and title != "" { title } else { labels.at(kind, default: labels.note) }
  block(width: 100%, inset: 8pt, stroke: (left: 2pt + gray), breakable: true)[
    #strong[#heading]
    #linebreak()
    #body
  ]
}
"#;

const DEFAULT_TASK: &str = r##"#let mt-task(checked) = box(
  width: 0.82em, height: 0.82em, baseline: 0.12em, radius: 1.6pt,
  fill: if checked { rgb("#4A6B8A") } else { white },
  stroke: 0.75pt + if checked { rgb("#4A6B8A") } else { rgb("#9AA4B2") },
  if checked {
    place(dx: 0.16em, dy: 0.17em, curve(
      stroke: (paint: white, thickness: 1.1pt, cap: "round", join: "round"),
      curve.move((0em, 0.24em)), curve.line((0.18em, 0.42em)), curve.line((0.48em, 0.06em)),
    ))
  },
)
"##;

const COMPAT_CALLOUT: &str = "#let callout(kind: \"note\", title: none, body) = block(width: 100%, breakable: true, stroke: (left: 2.5pt + luma(120)), inset: (x: 10pt, y: 8pt), fill: luma(246))[#if title != none and title != \"\" [*#title*\\ ]#body]\n\n";

fn format_typst_font_tuple(fonts: &[&str]) -> String {
    let mut out = String::from("(");
    for font in fonts {
        out.push('"');
        out.push_str(&escape_typst_string(font));
        out.push_str("\", ");
    }
    out.push(')');
    out
}

fn resolve_font_stack(
    installed: Option<&HashSet<String>>,
    candidates: &[&str],
    os_default: &[&str],
    embedded_fallback: &str,
) -> String {
    if let Some(set) = installed {
        let filtered: Vec<&str> = candidates
            .iter()
            .copied()
            .filter(|name| set.contains(&name.to_ascii_lowercase()))
            .collect();
        if !filtered.is_empty() {
            return format_typst_font_tuple(&filtered);
        }
        return format_typst_font_tuple(&[embedded_fallback]);
    }
    format_typst_font_tuple(os_default)
}

struct ResolvedFonts {
    serif: String,
    sans: String,
    mono: String,
    strong_serif: String,
    emph_serif: String,
    song: String,
    hei: String,
    strong_song: String,
    emph_song: String,
    emph_sans: String,
}

fn resolve_platform_fonts(configured_typst_path: &str) -> ResolvedFonts {
    let installed = super::typst::installed_typst_fonts(configured_typst_path);
    let set = installed.as_ref();
    if cfg!(target_os = "macos") {
        ResolvedFonts {
            serif: resolve_font_stack(
                set,
                &[
                    "Georgia",
                    "PingFang SC",
                    "Songti SC",
                    "Noto Serif CJK SC",
                    "Source Han Serif SC",
                    "STSong",
                    "New Computer Modern",
                ],
                &["Georgia", "Songti SC", "PingFang SC", "Noto Serif CJK SC"],
                "New Computer Modern",
            ),
            sans: resolve_font_stack(
                set,
                &[
                    "Helvetica Neue",
                    "SF Pro Text",
                    "PingFang SC",
                    "Noto Sans CJK SC",
                    "Source Han Sans SC",
                    "Heiti SC",
                    "DejaVu Sans",
                ],
                &["Helvetica Neue", "PingFang SC", "Noto Sans CJK SC"],
                "New Computer Modern",
            ),
            mono: resolve_font_stack(
                set,
                &[
                    "Menlo",
                    "SF Mono",
                    "Monaco",
                    "DejaVu Sans Mono",
                    "PingFang SC",
                    "Noto Sans CJK SC",
                ],
                &["Menlo", "DejaVu Sans Mono", "PingFang SC"],
                "DejaVu Sans Mono",
            ),
            strong_serif: resolve_font_stack(
                set,
                &[
                    "Georgia",
                    "Noto Serif CJK SC",
                    "Source Han Serif SC",
                    "PingFang SC",
                    "Heiti SC",
                ],
                &["Georgia", "PingFang SC", "Heiti SC", "Noto Serif CJK SC"],
                "New Computer Modern",
            ),
            emph_serif: resolve_font_stack(
                set,
                &[
                    "Georgia",
                    "Kaiti SC",
                    "STKaiti",
                    "Songti SC",
                    "Noto Serif CJK SC",
                ],
                &["Georgia", "Kaiti SC", "STKaiti", "Songti SC"],
                "New Computer Modern",
            ),
            song: resolve_font_stack(
                set,
                &[
                    "Times New Roman",
                    "Songti SC",
                    "STSong",
                    "Noto Serif CJK SC",
                    "PingFang SC",
                ],
                &["Times New Roman", "Songti SC", "STSong", "PingFang SC"],
                "New Computer Modern",
            ),
            hei: resolve_font_stack(
                set,
                &[
                    "Helvetica Neue",
                    "Heiti SC",
                    "PingFang SC",
                    "Noto Sans CJK SC",
                ],
                &["Helvetica Neue", "Heiti SC", "PingFang SC"],
                "New Computer Modern",
            ),
            strong_song: resolve_font_stack(
                set,
                &[
                    "Times New Roman",
                    "Heiti SC",
                    "PingFang SC",
                    "Noto Sans CJK SC",
                ],
                &["Times New Roman", "Heiti SC", "PingFang SC"],
                "New Computer Modern",
            ),
            emph_song: resolve_font_stack(
                set,
                &["Times New Roman", "Kaiti SC", "STKaiti", "Songti SC"],
                &["Times New Roman", "Kaiti SC", "STKaiti", "Songti SC"],
                "New Computer Modern",
            ),
            emph_sans: resolve_font_stack(
                set,
                &["Helvetica Neue", "Kaiti SC", "STKaiti", "PingFang SC"],
                &["Helvetica Neue", "Kaiti SC", "PingFang SC"],
                "New Computer Modern",
            ),
        }
    } else if cfg!(windows) {
        ResolvedFonts {
            serif: resolve_font_stack(
                set,
                &[
                    "Georgia",
                    "Noto Serif CJK SC",
                    "Source Han Serif SC",
                    "SimSun",
                    "Microsoft YaHei",
                    "New Computer Modern",
                ],
                &["Georgia", "Noto Serif CJK SC", "SimSun", "Microsoft YaHei"],
                "New Computer Modern",
            ),
            sans: resolve_font_stack(
                set,
                &[
                    "Segoe UI",
                    "Noto Sans CJK SC",
                    "Source Han Sans SC",
                    "Microsoft YaHei",
                    "DengXian",
                    "DejaVu Sans",
                ],
                &[
                    "Segoe UI",
                    "Noto Sans CJK SC",
                    "Microsoft YaHei",
                    "DengXian",
                ],
                "New Computer Modern",
            ),
            mono: resolve_font_stack(
                set,
                &[
                    "Consolas",
                    "DejaVu Sans Mono",
                    "Noto Sans CJK SC",
                    "Microsoft YaHei",
                ],
                &["Consolas", "Noto Sans CJK SC", "Microsoft YaHei"],
                "DejaVu Sans Mono",
            ),
            strong_serif: resolve_font_stack(
                set,
                &[
                    "Georgia",
                    "Noto Serif CJK SC",
                    "Source Han Serif SC",
                    "Microsoft YaHei",
                    "SimHei",
                ],
                &["Georgia", "Noto Serif CJK SC", "Microsoft YaHei", "SimHei"],
                "New Computer Modern",
            ),
            emph_serif: resolve_font_stack(
                set,
                &["Georgia", "KaiTi", "STKaiti", "Noto Serif CJK SC", "SimSun"],
                &["Georgia", "KaiTi", "Noto Serif CJK SC", "SimSun"],
                "New Computer Modern",
            ),
            song: resolve_font_stack(
                set,
                &[
                    "Times New Roman",
                    "SimSun",
                    "Noto Serif CJK SC",
                    "Source Han Serif SC",
                    "Microsoft YaHei",
                ],
                &[
                    "Times New Roman",
                    "SimSun",
                    "Noto Serif CJK SC",
                    "Microsoft YaHei",
                ],
                "New Computer Modern",
            ),
            hei: resolve_font_stack(
                set,
                &[
                    "Segoe UI",
                    "SimHei",
                    "Noto Sans CJK SC",
                    "Source Han Sans SC",
                    "Microsoft YaHei",
                ],
                &["Segoe UI", "SimHei", "Noto Sans CJK SC", "Microsoft YaHei"],
                "New Computer Modern",
            ),
            strong_song: resolve_font_stack(
                set,
                &[
                    "Times New Roman",
                    "SimHei",
                    "Noto Sans CJK SC",
                    "Microsoft YaHei",
                ],
                &[
                    "Times New Roman",
                    "SimHei",
                    "Noto Sans CJK SC",
                    "Microsoft YaHei",
                ],
                "New Computer Modern",
            ),
            emph_song: resolve_font_stack(
                set,
                &["Times New Roman", "KaiTi", "STKaiti", "SimSun"],
                &["Times New Roman", "KaiTi", "SimSun"],
                "New Computer Modern",
            ),
            emph_sans: resolve_font_stack(
                set,
                &["Segoe UI", "KaiTi", "STKaiti", "Microsoft YaHei"],
                &["Segoe UI", "KaiTi", "Microsoft YaHei"],
                "New Computer Modern",
            ),
        }
    } else {
        ResolvedFonts {
            serif: resolve_font_stack(
                set,
                &[
                    "Noto Serif",
                    "DejaVu Serif",
                    "Liberation Serif",
                    "Noto Serif CJK SC",
                    "Source Han Serif SC",
                    "Noto Sans CJK SC",
                    "WenQuanYi Micro Hei",
                    "New Computer Modern",
                ],
                &[
                    "Noto Serif",
                    "DejaVu Serif",
                    "Noto Serif CJK SC",
                    "Noto Sans CJK SC",
                ],
                "New Computer Modern",
            ),
            sans: resolve_font_stack(
                set,
                &[
                    "Noto Sans",
                    "DejaVu Sans",
                    "Liberation Sans",
                    "Noto Sans CJK SC",
                    "Source Han Sans SC",
                    "WenQuanYi Micro Hei",
                    "New Computer Modern",
                ],
                &[
                    "Noto Sans",
                    "DejaVu Sans",
                    "Noto Sans CJK SC",
                    "WenQuanYi Micro Hei",
                ],
                "New Computer Modern",
            ),
            mono: resolve_font_stack(
                set,
                &[
                    "DejaVu Sans Mono",
                    "Liberation Mono",
                    "Noto Sans Mono",
                    "Noto Sans CJK SC",
                    "WenQuanYi Micro Hei",
                ],
                &["DejaVu Sans Mono", "Noto Sans CJK SC"],
                "DejaVu Sans Mono",
            ),
            strong_serif: resolve_font_stack(
                set,
                &[
                    "Noto Serif",
                    "DejaVu Serif",
                    "Noto Serif CJK SC",
                    "Source Han Serif SC",
                    "Noto Sans CJK SC",
                    "WenQuanYi Micro Hei",
                ],
                &["Noto Serif", "Noto Serif CJK SC", "Noto Sans CJK SC"],
                "New Computer Modern",
            ),
            emph_serif: resolve_font_stack(
                set,
                &[
                    "Noto Serif",
                    "DejaVu Serif",
                    "AR PL UKai CN",
                    "Noto Serif CJK SC",
                    "WenQuanYi Micro Hei",
                ],
                &["Noto Serif", "AR PL UKai CN", "Noto Serif CJK SC"],
                "New Computer Modern",
            ),
            song: resolve_font_stack(
                set,
                &[
                    "Noto Serif",
                    "Liberation Serif",
                    "Noto Serif CJK SC",
                    "Source Han Serif SC",
                    "AR PL UMing CN",
                    "Noto Sans CJK SC",
                ],
                &["Noto Serif", "Noto Serif CJK SC", "AR PL UMing CN"],
                "New Computer Modern",
            ),
            hei: resolve_font_stack(
                set,
                &[
                    "Noto Sans",
                    "Liberation Sans",
                    "Noto Sans CJK SC",
                    "Source Han Sans SC",
                    "WenQuanYi Micro Hei",
                ],
                &["Noto Sans", "Noto Sans CJK SC", "WenQuanYi Micro Hei"],
                "New Computer Modern",
            ),
            strong_song: resolve_font_stack(
                set,
                &[
                    "Noto Serif",
                    "Noto Sans CJK SC",
                    "Source Han Sans SC",
                    "WenQuanYi Micro Hei",
                ],
                &["Noto Serif", "Noto Sans CJK SC", "WenQuanYi Micro Hei"],
                "New Computer Modern",
            ),
            emph_song: resolve_font_stack(
                set,
                &["Noto Serif", "AR PL UKai CN", "Noto Serif CJK SC"],
                &["Noto Serif", "AR PL UKai CN", "Noto Serif CJK SC"],
                "New Computer Modern",
            ),
            emph_sans: resolve_font_stack(
                set,
                &[
                    "Noto Sans",
                    "AR PL UKai CN",
                    "Noto Sans CJK SC",
                    "WenQuanYi Micro Hei",
                ],
                &["Noto Sans", "AR PL UKai CN", "Noto Sans CJK SC"],
                "New Computer Modern",
            ),
        }
    }
}

fn is_cjk_ideograph(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2CEAF
    )
}

fn accumulate_plain_scripts(s: &str, cjk: &mut usize, latin: &mut usize) {
    for ch in s.chars() {
        if is_cjk_ideograph(ch) {
            *cjk += 1;
        } else if ch.is_ascii_alphabetic() {
            *latin += 1;
        }
    }
}

fn accumulate_typst_prose_scripts(typst_body: &str, cjk: &mut usize, latin: &mut usize) {
    let mut chars = typst_body.chars().peekable();
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let _ = chars.next();
            continue;
        }
        if paren_depth > 0 {
            match ch {
                '"' => {
                    while let Some(sc) = chars.next() {
                        if sc == '\\' {
                            let _ = chars.next();
                        } else if sc == '"' {
                            break;
                        }
                    }
                }
                '(' => paren_depth += 1,
                ')' => {
                    paren_depth -= 1;
                    if paren_depth == 0 {
                        bracket_depth = 0;
                    }
                }
                '[' => bracket_depth += 1,
                ']' => bracket_depth = bracket_depth.saturating_sub(1),
                _ if bracket_depth > 0 => {
                    if is_cjk_ideograph(ch) {
                        *cjk += 1;
                    } else if ch.is_ascii_alphabetic() {
                        *latin += 1;
                    }
                }
                _ => {}
            }
            continue;
        }
        if ch == '#' {
            while chars
                .peek()
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
            {
                let _ = chars.next();
            }
            if chars.peek() == Some(&'(') {
                let _ = chars.next();
                paren_depth = 1;
                bracket_depth = 0;
            }
            continue;
        }
        if ch == '<' {
            for lc in chars.by_ref() {
                if lc == '>' || lc == '\n' {
                    break;
                }
            }
            continue;
        }
        if is_cjk_ideograph(ch) {
            *cjk += 1;
        } else if ch.is_ascii_alphabetic() {
            *latin += 1;
        }
    }
}

pub fn detect_document_lang(
    meta: &DocumentMetadata,
    typst_body: &str,
    fallback_english: bool,
) -> String {
    if let Some(explicit) = sanitize_doc_lang(&meta.lang) {
        return explicit;
    }
    let mut cjk = 0usize;
    let mut latin = 0usize;
    accumulate_plain_scripts(&meta.title, &mut cjk, &mut latin);
    accumulate_plain_scripts(&meta.subtitle, &mut cjk, &mut latin);
    accumulate_typst_prose_scripts(typst_body, &mut cjk, &mut latin);

    if cjk > 0 && cjk * 8 >= latin {
        "zh".to_owned()
    } else if fallback_english || (latin > cjk * 8 && latin >= 20) {
        "en".to_owned()
    } else {
        "zh".to_owned()
    }
}

fn resolve_label(custom: &str, fallback: &str) -> String {
    let raw = if custom.trim().is_empty() {
        fallback
    } else {
        custom
    };
    escape_typst_string(raw)
}

fn revision_rows(rows: &[[String; 4]]) -> String {
    let mut out = String::from("(");
    for fields in rows {
        out.push('(');
        for field in fields {
            out.push('"');
            out.push_str(&escape_typst_string(field));
            out.push_str("\", ");
        }
        out.push_str("), ");
    }
    out.push(')');
    out
}

pub fn apply_template_for_config(
    template: &TemplateConfig,
    template_source: &str,
    metadata: &DocumentMetadata,
    body_typst: &str,
    configured_typst_path: &str,
    english_ui: bool,
) -> String {
    let title_raw = if metadata.title.trim().is_empty() {
        if english_ui {
            "Untitled"
        } else {
            "未命名文档"
        }
    } else {
        metadata.title.trim()
    };

    // Path A: MarkType `{{BODY}}` template engine (with shared prelude.typ)
    if let Some(raw_body_slot) = body_slots(template_source).next() {
        let title = escape_typst_string(title_raw);
        let subtitle = escape_typst_string(&metadata.subtitle);
        let author = escape_typst_string(&metadata.author);
        let date = escape_typst_string(&metadata.date);
        let version = escape_typst_string(&metadata.version);
        let org = escape_typst_string(&metadata.organization);
        let status = escape_typst_string(&metadata.status);
        let doc_id = escape_typst_string(&metadata.layout.document_id);
        let has_body = !body_typst.trim().is_empty();
        let has_history =
            !metadata.layout.revisions.is_empty() && template_source.contains("{{REVISIONS}}");
        let revisions = has_history.then(|| revision_rows(&metadata.layout.revisions));
        let compact = template.layout_family().is_some() && metadata.compact == Some(true);
        let header = match metadata.layout.header.as_str() {
            "none" | "title" | "chapter" | "date" => metadata.layout.header.as_str(),
            _ => "auto",
        };
        let show_cover = if metadata.show_cover && !compact {
            "true"
        } else {
            "false"
        };
        let show_toc = if metadata.show_toc && !compact {
            "true"
        } else {
            "false"
        };
        let toc_depth = metadata.toc_depth.clamp(1, 5).to_string();
        let doc_lang = detect_document_lang(metadata, body_typst, english_ui);
        let labels_english = sanitize_doc_lang(&metadata.lang)
            .map(|l| l != "zh")
            .unwrap_or(doc_lang != "zh");

        let paper = sanitize_typst_paper(&metadata.paper)
            .or_else(|| sanitize_typst_paper(&template.defaults.paper))
            .unwrap_or_else(|| "a4".to_owned());
        let page_margin = metadata
            .margin
            .as_ref()
            .and_then(PageMargin::to_typst_expr)
            .or_else(|| {
                template
                    .defaults
                    .margin
                    .as_ref()
                    .and_then(PageMargin::to_typst_expr)
            })
            .unwrap_or_else(|| "2.4cm".to_owned());
        let print_friendly = if metadata.layout.monochrome
            || metadata
                .print_friendly
                .unwrap_or(template.defaults.print_friendly)
        {
            "true"
        } else {
            "false"
        };
        let chapter_break = if metadata
            .chapter_break
            .unwrap_or(!compact && template.defaults.chapter_break)
        {
            "true"
        } else {
            "false"
        };

        let (
            toc_title,
            note,
            tip,
            important,
            warning,
            caution,
            author_label,
            date_label,
            version_label,
            org_label,
            status_label,
        ) = if labels_english {
            let l = &template.labels_en;
            (
                resolve_label(&l.toc, "Table of Contents"),
                resolve_label(&l.note, "Note"),
                resolve_label(&l.tip, "Tip"),
                resolve_label(&l.important, "Important"),
                resolve_label(&l.warning, "Warning"),
                resolve_label(&l.caution, "Caution"),
                resolve_label(&l.author, "Author: "),
                resolve_label(&l.date, "Date: "),
                resolve_label(&l.version, "Version: "),
                resolve_label(&l.organization, "Organization: "),
                resolve_label(&l.status, "Status: "),
            )
        } else {
            let l = &template.labels;
            (
                resolve_label(&l.toc, "目录"),
                resolve_label(&l.note, "说明"),
                resolve_label(&l.tip, "提示"),
                resolve_label(&l.important, "重要"),
                resolve_label(&l.warning, "注意"),
                resolve_label(&l.caution, "警告"),
                resolve_label(&l.author, "编写："),
                resolve_label(&l.date, "日期："),
                resolve_label(&l.version, "版本："),
                resolve_label(&l.organization, "单位："),
                resolve_label(&l.status, "状态："),
            )
        };

        let fonts = resolve_platform_fonts(configured_typst_path);
        let mut prefix = String::new();
        let use_prelude = uses_marktype_prelude(template, template_source);
        if use_prelude {
            prefix.push_str(PRELUDE);
        }
        let header_slice = template_header(template_source);
        if !template.builtin
            && body_typst.contains("#callout(")
            && !has_let_binding(header_slice, "callout")
        {
            prefix.push_str(DEFAULT_CALLOUT);
        }
        if body_typst.contains("#mt-task(")
            && !use_prelude
            && !has_let_binding(header_slice, "mt-task")
        {
            prefix.push_str(DEFAULT_TASK);
        }

        let body_slot = prefix.len() + raw_body_slot;
        let combined;
        let src = if prefix.is_empty() {
            template_source
        } else {
            combined = format!("{prefix}{template_source}");
            &combined
        };

        let boolean = |v: bool| if v { "true" } else { "false" };
        let number_figures = boolean(template.number_figures_enabled(metadata, template_source));
        let mut out = String::with_capacity(src.len() + body_typst.len());
        let mut i = 0usize;
        while i < src.len() {
            let rest = &src[i..];
            if let Some(after) = rest.strip_prefix("{{")
                && let Some(end) = after.find(|ch: char| !ch.is_ascii_uppercase() && ch != '_')
                && after[end..].starts_with("}}")
            {
                let token = &after[..end];
                let replacement = match token {
                    "DOC_TITLE" => Some(title.as_str()),
                    "DOC_SUBTITLE" => Some(subtitle.as_str()),
                    "DOC_AUTHOR" => Some(author.as_str()),
                    "DOC_DATE" => Some(date.as_str()),
                    "DOC_VERSION" => Some(version.as_str()),
                    "DOC_ORG" => Some(org.as_str()),
                    "DOC_STATUS" => Some(status.as_str()),
                    "DOCUMENT_ID" => Some(doc_id.as_str()),
                    "REVISIONS" => Some(revisions.as_deref().unwrap_or("()")),
                    "HAS_BODY" => Some(boolean(has_body)),
                    "COMPACT" => Some(boolean(compact)),
                    "SPACIOUS" => Some(boolean(!compact && metadata.layout.spacious)),
                    "DUPLEX" => Some(boolean(metadata.layout.duplex)),
                    "HEADER" => Some(header),
                    "PAGE_NUMBERS" => Some(metadata.layout.page_numbers.map_or("auto", boolean)),
                    "DOC_LANG" => Some(doc_lang.as_str()),
                    "PAPER" => Some(paper.as_str()),
                    "PAGE_MARGIN" => Some(page_margin.as_str()),
                    "PRINT_FRIENDLY" => Some(print_friendly),
                    "MONOCHROME" => Some(boolean(metadata.layout.monochrome)),
                    "NUMBER_FIGURES" => Some(number_figures),
                    "WRAP_CODE" => Some(boolean(metadata.layout.wrap_code.unwrap_or(true))),
                    "CODE_LANGUAGE" => Some(boolean(metadata.layout.code_language.unwrap_or(true))),
                    "LINE_NUMBERS" => Some(boolean(metadata.layout.line_numbers)),
                    "CHAPTER_BREAK" => Some(chapter_break),
                    "TOC_TITLE" => Some(toc_title.as_str()),
                    "AUTHOR_LABEL" => Some(author_label.as_str()),
                    "DATE_LABEL" => Some(date_label.as_str()),
                    "VERSION_LABEL" => Some(version_label.as_str()),
                    "ORG_LABEL" => Some(org_label.as_str()),
                    "STATUS_LABEL" => Some(status_label.as_str()),
                    "NOTE_LABEL" => Some(note.as_str()),
                    "TIP_LABEL" => Some(tip.as_str()),
                    "IMPORTANT_LABEL" => Some(important.as_str()),
                    "WARNING_LABEL" => Some(warning.as_str()),
                    "CAUTION_LABEL" => Some(caution.as_str()),
                    "FONT_SERIF" => Some(fonts.serif.as_str()),
                    "FONT_SANS" => Some(fonts.sans.as_str()),
                    "FONT_MONO" => Some(fonts.mono.as_str()),
                    "FONT_STRONG_SERIF" => Some(fonts.strong_serif.as_str()),
                    "FONT_EMPH_SERIF" => Some(fonts.emph_serif.as_str()),
                    "FONT_SONG" => Some(fonts.song.as_str()),
                    "FONT_HEI" => Some(fonts.hei.as_str()),
                    "FONT_STRONG_SONG" => Some(fonts.strong_song.as_str()),
                    "FONT_EMPH_SONG" => Some(fonts.emph_song.as_str()),
                    "FONT_EMPH_SANS" => Some(fonts.emph_sans.as_str()),
                    "SHOW_COVER" => Some(show_cover),
                    "COVER_ONLY" => {
                        Some(boolean(show_cover == "true" && !has_body && !has_history))
                    }
                    "SHOW_TOC" => Some(show_toc),
                    "TOC_DEPTH" => Some(toc_depth.as_str()),
                    "BODY" if body_slot == i => Some(body_typst),
                    _ => None,
                };
                if let Some(val) = replacement {
                    out.push_str(val);
                    i += 2 + end + 2;
                    continue;
                }
            }
            let ch = rest.chars().next().unwrap_or_default();
            out.push(ch);
            i += ch.len_utf8();
        }
        return out;
    }

    // Path B: Legacy PaperSail `$body$` template placeholders
    let safe_title = escape_typst_text(title_raw);
    let safe_subtitle = escape_typst_text(&metadata.subtitle);
    let safe_author = escape_typst_text(&metadata.author);
    let safe_date = escape_typst_text(&metadata.date);
    let show_cover = if metadata.show_cover { "true" } else { "false" };
    let show_toc = if metadata.show_toc { "true" } else { "false" };
    let toc_depth = metadata.toc_depth.clamp(1, 5).to_string();

    let compat_task =
        if body_typst.contains("#mt-task(") && !has_let_binding(template_source, "mt-task") {
            DEFAULT_TASK
        } else {
            ""
        };

    if template_source.contains("$body$") {
        let rendered = template_source
            .replace("$title$", &safe_title)
            .replace("$subtitle$", &safe_subtitle)
            .replace("$author$", &safe_author)
            .replace("$date$", &safe_date)
            .replace("$show_cover$", show_cover)
            .replace("$show_toc$", show_toc)
            .replace("$toc_depth$", &toc_depth)
            .replace("$body$", body_typst);
        if compat_task.is_empty() {
            return rendered;
        }
        return format!("{compat_task}{rendered}");
    }

    // Path C: Compat mode for bare Typst entry functions (`#let doc/project/template/conf(...)`)
    let compat_callout =
        if body_typst.contains("#callout(") && !template_source.contains("#let callout") {
            COMPAT_CALLOUT
        } else {
            ""
        };

    if let Some(fn_name) = detect_template_entry_fn(template_source) {
        if has_show_directive(template_source, fn_name) {
            return format!("{template_source}\n\n{compat_task}{compat_callout}{body_typst}\n");
        }
        if entry_fn_accepts_title(template_source, fn_name) {
            return format!(
                "{template_source}\n\n#show: {fn_name}.with(\n  title: [{safe_title}],\n)\n\n{compat_task}{compat_callout}{body_typst}\n"
            );
        }
        return format!(
            "{template_source}\n\n#show: {fn_name}\n\n{compat_task}{compat_callout}{body_typst}\n"
        );
    }

    format!("{template_source}\n\n{compat_task}{compat_callout}{body_typst}\n")
}

#[cfg(test)]
pub fn apply_template(
    template_source: &str,
    metadata: &DocumentMetadata,
    body_typst: &str,
) -> String {
    let dummy = TemplateConfig {
        id: "custom".into(),
        base_template: String::new(),
        name: "Custom".into(),
        name_en: String::new(),
        description: String::new(),
        description_en: String::new(),
        version: "1.0.0".into(),
        author: "Custom".into(),
        tags: Vec::new(),
        tags_en: Vec::new(),
        builtin: false,
        entry: "template.typ".into(),
        dir_path: None,
        has_placeholders: has_template_placeholders(template_source),
        defaults: TemplateDefaults::default(),
        labels: TemplateLabels::default(),
        labels_en: TemplateLabels::default(),
    };
    apply_template_for_config(&dummy, template_source, metadata, body_typst, "", false)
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
    use crate::md2typst::typst::{compile_typst, resolve_typst_binary};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn lists_six_builtins_and_applies_prelude_legacy_and_compat_modes() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().to_path_buf()).unwrap();
        let list = mgr.list_templates();
        assert_eq!(list.len(), 6);
        assert_eq!(list[0].id, "formal-spec");
        assert_eq!(list[1].id, "tech-doc");
        assert_eq!(list[2].id, "brief-report");
        assert_eq!(list[3].id, "ink-essay");
        assert_eq!(list[4].id, "research-paper");
        assert_eq!(list[5].id, "field-notes");

        for tpl in &list {
            assert!(tpl.has_placeholders, "missing placeholder for {}", tpl.id);
            assert_eq!(tpl.layout_family(), Some(tpl.id.as_str()));
            assert_eq!(tpl.author, "PaperSail");
        }

        let meta = DocumentMetadata {
            title: "Literal {{BODY}} #标题".into(),
            subtitle: "V1".into(),
            author: "Alice".into(),
            date: "2026-12-03".into(),
            version: "v2.0".into(),
            organization: "PaperSail Lab".into(),
            status: "评审稿".into(),
            show_cover: true,
            show_toc: false,
            toc_depth: 3,
            shift_headings: true,
            ..Default::default()
        };
        let src = mgr.read_template_source("formal-spec").unwrap();
        let applied = apply_template_for_config(&list[0], &src, &meta, "= 章节\n正文", "", false);
        assert!(applied.contains("MarkType shared prelude"));
        assert!(applied.contains("#let doc-title = \"Literal {{BODY}} #标题\""));
        assert!(applied.contains("#let doc-version = \"v2.0\""));
        assert!(applied.contains("#let doc-org = \"PaperSail Lab\""));
        assert!(applied.contains("#let doc-status = \"评审稿\""));
        assert!(applied.contains("#let show-toc = false"));
        assert!(applied.contains("#let toc-depth = 3"));
        assert_eq!(applied.matches("= 章节\n正文").count(), 1);

        // Legacy `$body$` placeholder template remains supported
        let legacy = apply_template(
            "#let doc(title: [], body) = body\n#show: doc.with(title: [$title$])\n$body$",
            &meta,
            "= 旧模板正文",
        );
        assert!(legacy.contains("title: [Literal {{BODY}} \\#标题]"));
        assert!(legacy.contains("= 旧模板正文"));

        // Compat mode remains supported
        let compat = apply_template("#let project(title: \"\", body) = { body }", &meta, "正文");
        assert!(compat.contains("#show: project.with(\n  title: [Literal {{BODY}} \\#标题],\n)"));

        let multiline = apply_template(
            "#let project(\n  title: \"\",\n  body,\n) = {\n  body\n}",
            &meta,
            "正文",
        );
        assert!(
            multiline.contains("#show: project.with(\n  title: [Literal {{BODY}} \\#标题],\n)")
        );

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
        assert_eq!(dup.base_template, "brief-report");
        assert_eq!(dup.layout_family(), Some("brief-report"));
        let zip_out = tmp.path().join("exported.zip");
        mgr.export_template_zip(&dup.id, &zip_out).unwrap();
        let imported = mgr.import_zip_bundle(&zip_out).unwrap();
        assert_ne!(imported.id, dup.id);
        assert_eq!(imported.base_template, "brief-report");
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
    fn builtin_samples_are_small_decodable_portrait_pages() {
        for (id, png) in builtin_previews() {
            let page = image::load_from_memory_with_format(png, image::ImageFormat::Png)
                .unwrap_or_else(|err| panic!("{id}: {err}"));
            assert!(page.width() >= 160 && page.height() > page.width(), "{id}");
            assert!(png.len() < 128 * 1024, "{id}");
        }
    }

    #[test]
    #[ignore = "regenerate template sample pages using the local Typst CLI"]
    fn render_template_samples() {
        let (typst, _) = crate::md2typst::typst::resolve_typst_binary("");
        let typst = typst.expect("Set PAPERSAIL_TYPST_BIN to regenerate the template samples");
        let tmp = tempfile::tempdir().unwrap();
        let manager = TemplateManager::with_user_dir(tmp.path().join("user")).unwrap();
        let output = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/template-samples");
        fs::create_dir_all(&output).unwrap();
        for tpl in manager.list_templates() {
            let src = manager.read_template_source(&tpl.id).unwrap();
            let meta = DocumentMetadata {
                title: "PaperSail".into(),
                subtitle: "A field guide to reading".into(),
                author: "PaperSail".into(),
                date: "2026".into(),
                show_cover: tpl.defaults.show_cover,
                show_toc: tpl.defaults.show_toc,
                toc_depth: tpl.defaults.toc_depth,
                lang: "en".into(),
                ..Default::default()
            };
            let sample = "= Introduction\n\n#lorem(56)\n\n== Observations\n\n#lorem(60)\n\n= Results\n\n#lorem(37)\n\n#table(columns: (1fr,1fr,1fr), table.header([Edition], [Chapters], [Pages]), [First], [8], [256], [Second], [10], [328])\n\n#lorem(47)";
            let source = apply_template_for_config(&tpl, &src, &meta, sample, "", true);
            let path = tmp.path().join("sample.typ");
            fs::write(&path, source).unwrap();
            let status = std::process::Command::new(&typst)
                .args(["compile", "--pages", "1", "--ppi", "24"])
                .arg(&path)
                .arg(output.join(format!("{}.png", tpl.id)))
                .status()
                .unwrap();
            assert!(status.success(), "{}", tpl.id);
        }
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
        assert_eq!(dup.labels.note, "说明 · NOTE");
        assert_eq!(dup.labels_en.note, "Note");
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

    #[test]
    fn detects_document_lang_from_content_instead_of_ui_locale() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let tpl = mgr.get_template("tech-doc").unwrap();
        let src = mgr.read_template_source("tech-doc").unwrap();

        let zh_meta = DocumentMetadata {
            title: "系统架构设计指南".into(),
            ..Default::default()
        };
        let zh_rendered = apply_template_for_config(
            &tpl,
            &src,
            &zh_meta,
            "本文介绍核心渲染管线。\n\n```rust\nfn main() { println!(\"hello\"); }\n```",
            "",
            true,
        );
        assert!(zh_rendered.contains("#let mt-lang = \"zh\""));

        let en_meta = DocumentMetadata {
            title: "Architecture Overview".into(),
            ..Default::default()
        };
        let en_rendered = apply_template_for_config(
            &tpl,
            &src,
            &en_meta,
            "This specification describes the rendering pipeline and export architecture in detail.",
            "",
            false,
        );
        assert!(en_rendered.contains("#let mt-lang = \"en\""));
    }

    #[test]
    fn compiles_all_six_templates_end_to_end_when_typst_available() {
        if resolve_typst_binary("").0.is_none() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let md_path = tmp.path().join("sample.md");
        let md = r#"---
title: 排版迁移综合验收
subtitle: 六款模板与扩展参数验证
author: PaperSail Team
organization: 文档工程组
version: v2.0
status: 评审稿
documentId: DOC-2026-06
date: 2026-12-21
revisions:
  - "v1.0 | 2026-12-01 | 张三 | 初始版本"
  - "v2.0 | 2026-12-21 | 李四 | 迁入全部六款模板"
---

# 排版迁移综合验收

本文包含 ==高亮重点==、参考脚注[^n1] 与重复脚注[^n1]。参见 [表 1](#tbl-1) 与 [式 1](#eq-1)。

> [!NOTE]
> 这是默认标题的提示框。

> [!WARNING] 自定义告警标题
> 这是带自定义标题的提示框，用来验证 PaperSail 与 MarkType 模板兼容性。

## 功能对比

| 模块 | 状态 | 负责人 | 说明 |
| :--- | :---: | :---: | :--- |
| 模板引擎 | 已完成 | PaperSail | 共享 prelude 与六款内置模板 |
| Mermaid | 已完成 | PaperSail | 无头浏览器渲染与主题配色 |
| 图表编号 | 已完成 | PaperSail | 跨页续表与独立公式编号 |

- [x] 迁移 prelude.typ
- [ ] 完成真机导出检查

## 代码与公式

```rust
fn render_all_templates(count: usize) -> &'static str {
    let long_identifier = "veryLongIdentifierWithoutAnySpacesAtAllForWrappingVerification";
    let _ = (count, long_identifier);
    "ok"
}
```

$$
\frac{x^2 + 1}{\sqrt{\alpha + \beta}} = \int_0^\infty e^{-t} d t
$$

---

[^n1]: 这是会被引用两次的共享脚注。
"#;
        fs::write(&md_path, md).unwrap();
        let cancel = AtomicBool::new(false);

        for tpl in mgr.list_templates() {
            let mut inspection = crate::md2typst::parser::inspect_markdown(md, &md_path);
            inspection.metadata.show_cover = true;
            inspection.metadata.show_toc = true;
            let opts = crate::md2typst::ConversionOptions {
                template_id: tpl.id.clone(),
                metadata: inspection.metadata,
                output_mode: crate::preferences::MarkdownOutputMode::CustomDir,
                custom_output_dir: tmp.path().join(&tpl.id).display().to_string(),
                keep_typst: true,
                mermaid_scale: 2,
                typst_path: String::new(),
                browser_path: String::new(),
            };
            let res = crate::md2typst::pipeline::run_conversion_pipeline_with_mermaid(
                &md_path,
                &opts,
                &mgr,
                None,
                &cancel,
                &|_| Ok(()),
                &|_| {},
            );
            assert_eq!(
                res.outcome,
                crate::md2typst::ConversionOutcome::Done,
                "template {} failed: {:?} / {:?}",
                tpl.id,
                res.outcome,
                res.diagnostics
            );
            let pdf_path = res.pdf_path.unwrap();
            let pdf_bytes = fs::read(&pdf_path).unwrap();
            assert!(
                pdf_bytes.starts_with(b"%PDF-"),
                "invalid PDF for {}",
                tpl.id
            );
        }

        // Also test compact, monochrome, A5, line-numbers, and numbered-figures variants
        let tpl = mgr.get_template("tech-doc").unwrap();
        let src = mgr.read_template_source("tech-doc").unwrap();
        let mut meta = crate::md2typst::parser::inspect_markdown(md, &md_path).metadata;
        meta.paper = "a5".into();
        meta.compact = Some(true);
        meta.layout.monochrome = true;
        meta.layout.line_numbers = true;
        meta.layout.number_figures = Some(true);
        let typ_text = apply_template_for_config(
            &tpl,
            &src,
            &meta,
            "= Scope\n\n#callout(kind: \"tip\", title: \"Custom\")[Body]\n\n- #mt-task(true) Done\n",
            "",
            false,
        );
        let variant_typ = tmp.path().join("variant.typ");
        let variant_pdf = tmp.path().join("variant.pdf");
        fs::write(&variant_typ, typ_text).unwrap();
        let compile_res = compile_typst(&variant_typ, &variant_pdf, tmp.path(), &[], "", &cancel);
        assert!(
            compile_res.success,
            "variant failed: {:?}",
            compile_res.diagnostics
        );
        assert!(fs::read(&variant_pdf).unwrap().starts_with(b"%PDF-"));
    }
}
