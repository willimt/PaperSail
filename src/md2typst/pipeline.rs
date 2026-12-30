use super::mermaid::{MermaidSession, decode_base64, render_mermaid_diagrams};
use super::parser::{
    CompileMdOptions, OpeningTitle, compile_markdown_to_typst_with_nonce, escape_typst_string,
    escape_typst_text, format_missing_local_image_fallback, format_remote_image_fallback,
    format_typst_image, format_typst_image_numbered, percent_decode, placeholder_token,
};
use super::remote_images::{fetch_remote_images, short_sha256_hex10, sniff_image_ext};
use super::templates::{TemplateManager, apply_template_for_config};
use super::typst::compile_typst;
use super::{
    ConversionOptions, ConversionOutcome, ConversionResult, DiagnosticItem, DiagnosticSeverity,
    EventLevel, StageEvent, StageKind,
};
use crate::{pdf::OutputTarget, preferences::MarkdownOutputMode};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

struct PipelineLog<'a> {
    source_path: &'a Path,
    start: Instant,
    diagnostics: Vec<DiagnosticItem>,
    typ_path: Option<PathBuf>,
    assets_dir: Option<PathBuf>,
    on_progress: &'a (dyn Fn(StageEvent) + Send + Sync),
}

impl<'a> PipelineLog<'a> {
    fn emit(&mut self, stage: StageKind, message: String, level: EventLevel) {
        let evt = StageEvent {
            file_path: self.source_path.to_path_buf(),
            stage,
            message,
            level,
        };
        (self.on_progress)(evt);
    }

    fn warn(&mut self, stage: StageKind, message: String) {
        self.diagnostics.push(DiagnosticItem {
            severity: DiagnosticSeverity::Warning,
            message: message.clone(),
            file: None,
            line: None,
            column: None,
            hint: None,
        });
        self.emit(stage, message, EventLevel::Warn);
    }

    fn finish(self, outcome: ConversionOutcome, pdf_path: Option<PathBuf>) -> ConversionResult {
        ConversionResult {
            outcome,
            pdf_path,
            typ_path: self.typ_path,
            assets_dir: self.assets_dir,
            diagnostics: self.diagnostics,
        }
    }

    fn cancelled(mut self) -> ConversionResult {
        self.emit(
            StageKind::Cancelled,
            crate::tr_format!("已取消转换任务。", "Conversion cancelled."),
            EventLevel::Info,
        );
        self.finish(ConversionOutcome::Cancelled, None)
    }

    fn fail(mut self, message: String) -> ConversionResult {
        self.emit(StageKind::Error, message.clone(), EventLevel::Error);
        if !self
            .diagnostics
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Error)
        {
            self.diagnostics.push(DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: message.clone(),
                file: None,
                line: None,
                column: None,
                hint: None,
            });
        }
        self.finish(ConversionOutcome::Failed(message), None)
    }
}

// Preflight and the writer must agree on the PDF, .typ and .assets basename.
pub(crate) fn output_pdf_path(
    source: &Path,
    mode: MarkdownOutputMode,
    custom_dir: &str,
) -> Result<PathBuf, String> {
    let dir = match mode {
        MarkdownOutputMode::SameDir => source.parent().unwrap_or_else(|| Path::new(".")),
        MarkdownOutputMode::CustomDir if custom_dir.trim().is_empty() => {
            return Err(crate::tr_format!(
                "请先选择自定义输出目录。",
                "Choose a custom output folder first."
            ));
        }
        MarkdownOutputMode::CustomDir => Path::new(custom_dir.trim()),
    };
    let name = source
        .file_name()
        .ok_or(crate::i18n::tr("目标文件路径无效"))?;
    Ok(dir.join(name).with_extension("pdf"))
}

pub fn run_conversion_pipeline_with_mermaid(
    source_path: &Path,
    options: &ConversionOptions,
    templates: &TemplateManager,
    mermaid_session: Option<&mut MermaidSession>,
    cancel: &AtomicBool,
    check_target: &(dyn Fn(&Path) -> Result<(), String> + Send + Sync),
    on_progress: &(dyn Fn(StageEvent) + Send + Sync),
) -> ConversionResult {
    let mut ctx = PipelineLog {
        source_path,
        start: Instant::now(),
        diagnostics: Vec::new(),
        typ_path: None,
        assets_dir: None,
        on_progress,
    };

    if cancel.load(Ordering::Relaxed) {
        return ctx.cancelled();
    }
    if !source_path.is_file() {
        return ctx.fail(crate::tr_format!(
            "源文件不存在: {}",
            "Source file not found: {}",
            source_path.display()
        ));
    }

    // A large file, remote images and diagrams can take minutes. Remember
    // which outputs existed before reading the input, not after compiling it.
    let final_pdf_path =
        match output_pdf_path(source_path, options.output_mode, &options.custom_output_dir) {
            Ok(path) => path,
            Err(e) => return ctx.fail(e),
        };
    let pdf_output = match OutputTarget::capture(&final_pdf_path) {
        Ok(target) => target,
        Err(e) => return ctx.fail(e),
    };
    let typ_output = if options.keep_typst {
        match OutputTarget::capture(&final_pdf_path.with_extension("typ")) {
            Ok(target) => Some(target),
            Err(e) => return ctx.fail(e),
        }
    } else {
        None
    };

    let file_name = source_path
        .file_name()
        .unwrap_or(source_path.as_os_str())
        .to_string_lossy()
        .into_owned();
    ctx.emit(
        StageKind::Inspect,
        crate::tr_format!(
            "读取 Markdown 文件: {}",
            "Reading Markdown file: {}",
            file_name
        ),
        EventLevel::Info,
    );

    let markdown_text = match fs::read_to_string(source_path) {
        Ok(s) => s,
        Err(e) => {
            return ctx.fail(crate::tr_format!(
                "读取 Markdown 失败: {}",
                "Failed to read Markdown: {}",
                e
            ));
        }
    };

    let template = match templates.get_template(&options.template_id) {
        Ok(t) => t,
        Err(e) => return ctx.fail(e),
    };
    let template_source = match templates.read_template_source(&options.template_id) {
        Ok(s) => s,
        Err(e) => return ctx.fail(e),
    };

    let final_out_dir = final_pdf_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = final_pdf_path.file_stem().unwrap().to_string_lossy();

    if let Err(e) = fs::create_dir_all(final_out_dir) {
        return ctx.fail(crate::tr_format!(
            "无法创建输出目录: {}",
            "Cannot create output directory: {}",
            e
        ));
    }

    let _temp_work_guard;
    let (work_root_dir, typ_path, assets_rel_dir, assets_abs_dir) = if options.keep_typst {
        let rel = format!("{stem}.assets");
        (
            final_out_dir.to_owned(),
            final_pdf_path.with_extension("typ"),
            rel.clone(),
            final_out_dir.join(rel),
        )
    } else {
        let dir = match tempfile::Builder::new().prefix("ps-md2typst-").tempdir() {
            Ok(d) => d,
            Err(e) => {
                return ctx.fail(crate::tr_format!(
                    "无法创建临时工作目录: {}",
                    "Cannot create temporary workspace: {}",
                    e
                ));
            }
        };
        let rel = format!("{stem}.assets");
        let root = dir.path().to_path_buf();
        _temp_work_guard = Some(dir);
        (
            root.clone(),
            root.join(format!("{stem}.typ")),
            rel.clone(),
            root.join(rel),
        )
    };

    ctx.emit(
        StageKind::Markdown,
        crate::tr_format!(
            "解析 Markdown 语法树并生成 Typst 正文...",
            "Parsing Markdown AST and generating Typst body..."
        ),
        EventLevel::Info,
    );

    let number_figures = template.number_figures_enabled(&options.metadata, &template_source);
    let opening_title = match options
        .metadata
        .title_mode
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "hide" => OpeningTitle::Hide,
        "keep" => OpeningTitle::Keep,
        _ if template.displays_title(&options.metadata, &template_source) => {
            OpeningTitle::Auto(options.metadata.title.clone())
        }
        _ => OpeningTitle::Keep,
    };

    static NONCE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let seq = NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nonce = format!("N{:X}_{seq}", std::process::id());
    let compiled = compile_markdown_to_typst_with_nonce(
        &markdown_text,
        &CompileMdOptions {
            source_path: source_path.to_path_buf(),
            assets_rel_dir: assets_rel_dir.clone(),
            shift_headings: options.metadata.shift_headings,
            review_nav_to_quote: template.defaults.review_nav_to_quote,
            opening_title,
            number_figures,
        },
        &nonce,
    );

    for w in compiled.warnings {
        ctx.warn(StageKind::Markdown, w);
    }

    if cancel.load(Ordering::Relaxed) {
        return ctx.cancelled();
    }
    let mut copied_local_paths = HashMap::new();
    if !compiled.local_assets.is_empty() {
        if let Err(e) = fs::create_dir_all(&assets_abs_dir) {
            return ctx.fail(crate::tr_format!(
                "无法创建图片资源目录: {}",
                "Cannot create image asset directory: {}",
                e
            ));
        }
        for asset in &compiled.local_assets {
            if cancel.load(Ordering::Relaxed) {
                return ctx.cancelled();
            }
            if asset.src_abs_path.is_file() {
                if asset.src_abs_path.parent() == Some(&assets_abs_dir)
                    && let Some(name) = asset.src_abs_path.file_name().and_then(|s| s.to_str())
                {
                    copied_local_paths.insert(&asset.src_abs_path, name.to_owned());
                    continue;
                }
                match fs::File::open(&asset.src_abs_path).and_then(|source| {
                    super::assets::store_image(&assets_abs_dir, &asset.target_file_name, source)
                }) {
                    Ok(name) => {
                        copied_local_paths.insert(&asset.src_abs_path, name);
                    }
                    Err(e) => ctx.warn(
                        StageKind::Markdown,
                        crate::tr_format!(
                            "复制图片资源失败 {}: {}",
                            "Failed to copy local image {}: {}",
                            asset.src_abs_path.display(),
                            e
                        ),
                    ),
                }
            } else {
                ctx.warn(
                    StageKind::Markdown,
                    crate::tr_format!(
                        "本地图片不存在，已跳过: {}",
                        "Local image not found, skipped: {}",
                        asset.src_abs_path.display()
                    ),
                );
            }
        }
    }

    let mut body_typst = compiled.typst_body;
    for img in &compiled.local_images {
        if cancel.load(Ordering::Relaxed) {
            return ctx.cancelled();
        }
        let token = placeholder_token(&compiled.token_nonce, "LOCAL_IMG", &img.id);
        let replacement = if let Some(name) = copied_local_paths.get(&img.src_abs_path) {
            let link = img
                .link_url
                .as_deref()
                .filter(|_| !token_inside_link(&body_typst, &token));
            let rel = format!("{assets_rel_dir}/{name}");
            if number_figures && img.is_block {
                format_typst_image_numbered(&rel, &img.alt, img.width_px, link)
            } else {
                format_typst_image(&rel, img.is_block, img.width_px, link)
            }
        } else {
            format_missing_local_image_fallback(&img.alt, &img.src_abs_path, img.is_block)
        };
        body_typst = body_typst.replace(&token, &replacement);
    }

    if !compiled.data_images.is_empty() {
        if let Err(e) = fs::create_dir_all(&assets_abs_dir) {
            return ctx.fail(crate::tr_format!(
                "无法创建图片资源目录: {}",
                "Cannot create image asset directory: {}",
                e
            ));
        }
        for dimg in &compiled.data_images {
            if cancel.load(Ordering::Relaxed) {
                return ctx.cancelled();
            }
            let token = placeholder_token(&compiled.token_nonce, "DATA_IMG", &dimg.id);
            let replacement =
                match decode_data_image_uri(&dimg.data_uri).and_then(|(bytes, ext)| {
                    let name = format!("data-{}.{ext}", short_sha256_hex10(&bytes));
                    let name = super::assets::store_image(
                        &assets_abs_dir,
                        &name,
                        std::io::Cursor::new(bytes),
                    )
                    .map_err(|e| e.to_string())?;
                    let rel = format!(
                        "{}/{name}",
                        assets_rel_dir.replace('\\', "/").trim_end_matches('/')
                    );
                    let link = dimg
                        .link_url
                        .as_deref()
                        .filter(|_| !token_inside_link(&body_typst, &token));
                    if number_figures && dimg.is_block {
                        Ok(format_typst_image_numbered(
                            &rel,
                            &dimg.alt,
                            dimg.width_px,
                            link,
                        ))
                    } else {
                        Ok(format_typst_image(&rel, dimg.is_block, dimg.width_px, link))
                    }
                }) {
                    Ok(img_typst) => img_typst,
                    Err(e) => {
                        ctx.warn(
                            StageKind::Markdown,
                            crate::tr_format!(
                                "内嵌 Data URI 图片解析失败（{}），已跳过。",
                                "Failed to decode inline Data URI image ({}), skipped.",
                                e
                            ),
                        );
                        let label = if dimg.alt.trim().is_empty() {
                            crate::tr_format!("[内嵌图片无效]", "[Invalid inline image]")
                        } else {
                            crate::tr_format!(
                                "[内嵌图片无效: {}]",
                                "[Invalid inline image: {}]",
                                dimg.alt.trim()
                            )
                        };
                        let escaped = escape_typst_text(&label);
                        if dimg.is_block {
                            format!("#align(center)[#emph[{escaped}]]")
                        } else {
                            format!("#emph[{escaped}]")
                        }
                    }
                };
            body_typst = body_typst.replace(&token, &replacement);
        }
    }

    if !compiled.remote_images.is_empty() {
        if cancel.load(Ordering::Relaxed) {
            return ctx.cancelled();
        }
        let unique_count = compiled
            .remote_images
            .iter()
            .map(|r| r.url.as_str())
            .collect::<HashSet<_>>()
            .len();
        ctx.emit(
            StageKind::Markdown,
            crate::tr_format!(
                "正在下载 {} 张远程图片...",
                "Downloading {} remote image(s)...",
                unique_count
            ),
            EventLevel::Info,
        );
        let fetched = fetch_remote_images(&compiled.remote_images, &assets_abs_dir, cancel);
        for w in fetched.warnings {
            ctx.warn(StageKind::Markdown, w);
        }
        for r in &compiled.remote_images {
            if cancel.load(Ordering::Relaxed) {
                return ctx.cancelled();
            }
            let token = placeholder_token(&compiled.token_nonce, "REMOTE_IMG", &r.id);
            let nested_in_link = token_inside_link(&body_typst, &token);
            let replacement = if let Some(file_name) = fetched.downloaded.get(&r.url) {
                let rel = format!(
                    "{}/{file_name}",
                    assets_rel_dir.replace('\\', "/").trim_end_matches('/')
                );
                let link = r.link_url.as_deref().filter(|_| !nested_in_link);
                if number_figures && r.is_block {
                    format_typst_image_numbered(&rel, &r.alt, r.width_px, link)
                } else {
                    format_typst_image(&rel, r.is_block, r.width_px, link)
                }
            } else if nested_in_link {
                let display = if r.alt.trim().is_empty() {
                    r.url.as_str()
                } else {
                    r.alt.trim()
                };
                escape_typst_text(display)
            } else {
                let target_url = r.link_url.as_deref().unwrap_or(&r.url);
                format_remote_image_fallback(target_url, &r.alt, r.is_block)
            };
            body_typst = body_typst.replace(&token, &replacement);
        }
        if !fetched.downloaded.is_empty() {
            ctx.emit(
                StageKind::Markdown,
                crate::tr_format!(
                    "远程图片下载完成（{} 张）",
                    "Downloaded {} remote image(s)",
                    fetched.downloaded.len()
                ),
                EventLevel::Info,
            );
        }
    }

    if !compiled.mermaid_blocks.is_empty() {
        if cancel.load(Ordering::Relaxed) {
            return ctx.cancelled();
        }
        ctx.emit(
            StageKind::Mermaid,
            crate::tr_format!(
                "正在渲染 {} 个 Mermaid 图表...",
                "Rendering {} Mermaid diagram(s)...",
                compiled.mermaid_blocks.len()
            ),
            EventLevel::Info,
        );
        let mmd_out = match mermaid_session {
            Some(session) => session.render(
                &compiled.mermaid_blocks,
                &assets_abs_dir,
                template.defaults.mermaid_theme,
                options.mermaid_scale,
                cancel,
            ),
            None => render_mermaid_diagrams(
                &compiled.mermaid_blocks,
                &assets_abs_dir,
                template.defaults.mermaid_theme,
                options.mermaid_scale,
                &options.browser_path,
                cancel,
            ),
        };
        if cancel.load(Ordering::Relaxed) {
            return ctx.cancelled();
        }
        for w in mmd_out.warnings {
            ctx.warn(StageKind::Mermaid, w);
        }
        for block in &compiled.mermaid_blocks {
            let token = placeholder_token(&compiled.token_nonce, "MERMAID", &block.id);
            let replacement = if let Some(rendered) = mmd_out.rendered.get(&block.id) {
                let rel = format!(
                    "{}/{}",
                    assets_rel_dir.replace('\\', "/").trim_end_matches('/'),
                    rendered.file_name
                );
                if number_figures {
                    format!(
                        "#block(width: 100%, breakable: false, align(center, figure(image(\"{}\", width: {}%), caption: figure.caption(separator: [])[])))",
                        escape_typst_string(&rel),
                        rendered.print_width_percent
                    )
                } else {
                    format!(
                        "#block(width: 100%, breakable: false, align(center, image(\"{}\", width: {}%)))",
                        escape_typst_string(&rel),
                        rendered.print_width_percent
                    )
                }
            } else {
                dynamic_mermaid_fence(&block.code)
            };
            body_typst = body_typst.replace(&token, &replacement);
        }
        if !mmd_out.rendered.is_empty() {
            ctx.emit(
                StageKind::Mermaid,
                crate::tr_format!(
                    "Mermaid 图表渲染完成（{} 张 PNG）",
                    "Rendered {} Mermaid diagram PNG(s)",
                    mmd_out.rendered.len()
                ),
                EventLevel::Info,
            );
        }
    }

    if options.keep_typst && assets_abs_dir.is_dir() {
        ctx.assets_dir = Some(assets_abs_dir);
    }
    if cancel.load(Ordering::Relaxed) {
        return ctx.cancelled();
    }

    let font_dirs = match templates.copy_template_assets_with_overwrite(
        &options.template_id,
        &work_root_dir,
        !options.keep_typst,
        &[&final_pdf_path, &typ_path],
    ) {
        Ok(dirs) => dirs,
        Err(e) => {
            return ctx.fail(crate::tr_format!(
                "复制模板资源失败: {}",
                "Failed to copy template assets: {}",
                e
            ));
        }
    };

    ctx.emit(
        StageKind::Template,
        crate::tr_format!(
            "套用模板「{}」生成 .typ 源文件...",
            "Applying template \"{}\" to generate .typ source...",
            template.display_name()
        ),
        EventLevel::Info,
    );
    let mut effective_meta = options.metadata.clone();
    if compiled.omitted_title
        && template.layout_family().is_some()
        && effective_meta.chapter_break.is_none()
    {
        effective_meta.chapter_break = Some(false);
    }
    let typst_source = apply_template_for_config(
        &template,
        &template_source,
        &effective_meta,
        &body_typst,
        &options.typst_path,
        crate::i18n::language().is_english(),
    );
    if cancel.load(Ordering::Relaxed) {
        return ctx.cancelled();
    }
    let write_result = if let Some(target) = typ_output {
        target
            .stage_and_publish(
                || cancel.load(Ordering::Relaxed),
                |f| {
                    f.write_all(typst_source.as_bytes())
                        .map_err(|e| e.to_string())
                },
            )
            .map(|_| ())
    } else {
        fs::write(&typ_path, &typst_source).map_err(|e| e.to_string())
    };
    if let Err(e) = write_result {
        if cancel.load(Ordering::Relaxed) {
            return ctx.cancelled();
        }
        return ctx.fail(crate::tr_format!(
            "写入 .typ 源文件失败: {}",
            "Failed to write .typ source file: {}",
            e
        ));
    }

    if options.keep_typst {
        ctx.typ_path = Some(typ_path.clone());
    }
    ctx.emit(
        StageKind::Typst,
        crate::tr_format!(
            "调用 Typst 编译 PDF: {}.pdf",
            "Compiling PDF with Typst: {}.pdf",
            stem
        ),
        EventLevel::Info,
    );
    if cancel.load(Ordering::Relaxed) {
        return ctx.cancelled();
    }
    let staging = match pdf_output.stage() {
        Ok(staging) => staging,
        Err(e) => return ctx.fail(e),
    };
    let compile_res = compile_typst(
        &typ_path,
        staging.path(),
        &work_root_dir,
        &font_dirs,
        &options.typst_path,
        cancel,
    );
    if cancel.load(Ordering::Relaxed) {
        return ctx.cancelled();
    }
    for d in &compile_res.diagnostics {
        ctx.diagnostics.push(d.clone());
        let level = match d.severity {
            DiagnosticSeverity::Error => EventLevel::Error,
            DiagnosticSeverity::Warning => EventLevel::Warn,
        };
        let loc = match (&d.file, d.line, d.column) {
            (Some(f), Some(l), Some(c)) => format!(" ({f}:{l}:{c})"),
            _ => String::new(),
        };
        ctx.emit(StageKind::Typst, format!("{}{loc}", d.message), level);
    }

    if !compile_res.success || !staging.path().is_file() {
        let msg = compile_res
            .diagnostics
            .iter()
            .find(|d| d.severity == DiagnosticSeverity::Error)
            .map(|d| d.message.clone())
            .unwrap_or_else(|| crate::tr_format!("Typst 编译失败。", "Typst compilation failed."));
        return ctx.fail(msg);
    }

    if cancel.load(Ordering::Relaxed) {
        return ctx.cancelled();
    }
    let permitted = check_target(&final_pdf_path);
    if cancel.load(Ordering::Relaxed) {
        return ctx.cancelled();
    }
    if let Err(e) = permitted {
        return ctx.fail(e);
    }
    if let Err(e) = staging.publish() {
        return ctx.fail(crate::tr_format!(
            "保存输出 PDF 失败: {}",
            "Failed to save output PDF: {}",
            e
        ));
    }

    let duration_ms = ctx.start.elapsed().as_millis() as u64;
    ctx.emit(
        StageKind::Done,
        crate::tr_format!(
            "转换完成 ({:.2}s): {}",
            "Conversion complete ({:.2}s): {}",
            duration_ms as f64 / 1000.0,
            final_pdf_path.display()
        ),
        EventLevel::Success,
    );

    ctx.finish(ConversionOutcome::Done, Some(final_pdf_path))
}

fn decode_data_image_uri(uri: &str) -> Result<(Vec<u8>, &'static str), String> {
    let trimmed = uri.trim();
    let (meta, payload) = trimmed
        .split_once(',')
        .ok_or_else(|| "missing data URI comma".to_string())?;
    let meta_lower = meta.to_ascii_lowercase();
    if !meta_lower.starts_with("data:image/") {
        return Err("unsupported data URI scheme".into());
    }
    let bytes = if meta_lower.ends_with(";base64") || meta_lower.contains(";base64;") {
        decode_base64(payload)?
    } else if meta_lower.contains("svg") {
        percent_decode(payload).into_bytes()
    } else {
        return Err("unsupported data URI encoding".into());
    };
    let ext = sniff_image_ext(&bytes).ok_or_else(|| "unrecognized image payload".to_string())?;
    Ok((bytes, ext))
}

fn token_inside_link(body: &str, token: &str) -> bool {
    let Some(pos) = body.find(token) else {
        return false;
    };
    let prefix = &body[..pos];
    if let Some(link_start) = prefix.rfind("#link(") {
        let slice = &prefix[link_start..];
        let mut depth = 0isize;
        let mut escaped = false;
        let mut saw_bracket = false;
        for ch in slice.chars() {
            if escaped {
                escaped = false;
                continue;
            }
            if ch == '\\' {
                escaped = true;
                continue;
            }
            match ch {
                '[' => {
                    saw_bracket = true;
                    depth += 1;
                }
                ']' => depth -= 1,
                _ => {}
            }
        }
        return saw_bracket && depth > 0;
    }
    false
}

fn dynamic_mermaid_fence(code: &str) -> String {
    let mut max_ticks = 0usize;
    let mut run = 0usize;
    for ch in code.chars() {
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
    format!("{fence}mermaid\n{}\n{fence}", code.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::md2typst::parser::inspect_markdown;

    #[test]
    fn cancellation_keeps_the_pdf_and_reports_only_outputs_already_written() {
        let tmp = tempfile::tempdir().unwrap();
        let md = tmp.path().join("notes.md");
        let typ = md.with_extension("typ");
        let pdf = md.with_extension("pdf");
        fs::write(&md, "# Title\nBody").unwrap();
        fs::write(&pdf, b"original PDF").unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let opts = ConversionOptions {
            template_id: "brief-report".into(),
            metadata: Default::default(),
            output_mode: MarkdownOutputMode::SameDir,
            custom_output_dir: String::new(),
            keep_typst: true,
            mermaid_scale: 2,
            typst_path: String::new(),
            browser_path: String::new(),
        };
        for stop_at in [StageKind::Markdown, StageKind::Template, StageKind::Typst] {
            fs::write(&typ, b"original Typst").unwrap();
            let cancel = AtomicBool::new(false);
            let reported = AtomicBool::new(false);
            let result = run_conversion_pipeline_with_mermaid(
                &md,
                &opts,
                &mgr,
                None,
                &cancel,
                &|_| Ok(()),
                &|evt| {
                    assert_ne!(evt.level, EventLevel::Error);
                    if evt.stage == stop_at {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    if evt.stage == StageKind::Cancelled {
                        reported.store(true, Ordering::Relaxed);
                    }
                },
            );
            assert!(reported.load(Ordering::Relaxed));
            assert_eq!(result.outcome, ConversionOutcome::Cancelled);
            assert!(result.pdf_path.is_none());
            assert_eq!(fs::read(&pdf).unwrap(), b"original PDF");
            if stop_at == StageKind::Typst {
                assert_eq!(result.typ_path.as_ref(), Some(&typ));
                assert!(fs::read_to_string(&typ).unwrap().contains("Body"));
            } else {
                assert!(result.typ_path.is_none());
                assert_eq!(fs::read(&typ).unwrap(), b"original Typst");
            }
        }
    }

    #[test]
    fn conversion_replaces_only_its_destination_even_with_legacy_backup_names() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("manual.pdf");
        let other = dir
            .path()
            .join(format!("manual.papersail-prev-{}.pdf", std::process::id()));
        fs::write(&other, b"unrelated").unwrap();
        for bytes in [b"initial", b"updated"] {
            let stage = OutputTarget::capture(&dest).unwrap().stage().unwrap();
            let work_path = stage.path().parent().unwrap().to_owned();
            fs::write(stage.path(), bytes).unwrap();
            stage.publish().unwrap();
            assert_eq!(fs::read(&dest).unwrap(), bytes);
            assert_eq!(fs::read(&other).unwrap(), b"unrelated");
            assert!(!work_path.exists());
        }
    }

    #[test]
    fn conversion_keeps_files_created_or_replaced_while_typst_runs() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("report.pdf");
        for original_exists in [false, true] {
            let target = OutputTarget::capture(&dest).unwrap();
            if original_exists {
                let replacement = dir.path().join("edited.pdf");
                fs::write(&replacement, b"edited").unwrap();
                fs::rename(replacement, &dest).unwrap();
            } else {
                fs::write(&dest, b"new").unwrap();
            }
            let stage = target.stage().unwrap();
            let work_path = stage.path().parent().unwrap().to_owned();
            fs::write(stage.path(), b"compiled").unwrap();
            assert!(stage.publish().is_err());
            let expected: &[u8] = if original_exists { b"edited" } else { b"new" };
            assert_eq!(fs::read(&dest).unwrap(), expected);
            assert!(!work_path.exists());
        }
    }

    #[test]
    fn template_examples_and_concurrent_typst_edits_cannot_take_over_output_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let md = tmp.path().join("notes.md");
        let typ = md.with_extension("typ");
        let pdf = md.with_extension("pdf");
        fs::write(&md, "# Title\nBody").unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let template = mgr.duplicate_template("brief-report").unwrap();
        let folder = template.dir_path.unwrap();
        fs::write(folder.join("notes.PDF"), b"sample").unwrap();
        fs::write(folder.join("notes.typ"), b"sample").unwrap();
        let opts = ConversionOptions {
            template_id: template.id,
            metadata: Default::default(),
            output_mode: MarkdownOutputMode::SameDir,
            custom_output_dir: String::new(),
            keep_typst: true,
            mermaid_scale: 2,
            typst_path: String::new(),
            browser_path: String::new(),
        };
        let result = run_conversion_pipeline_with_mermaid(
            &md,
            &opts,
            &mgr,
            None,
            &AtomicBool::new(false),
            &|_| Ok(()),
            &|evt| {
                if evt.stage == StageKind::Template {
                    assert!(!typ.exists() && !pdf.exists());
                    fs::write(&typ, b"edited elsewhere").unwrap();
                }
            },
        );
        assert!(matches!(result.outcome, ConversionOutcome::Failed(_)));
        assert!(result.typ_path.is_none());
        assert_eq!(fs::read(&typ).unwrap(), b"edited elsewhere");
        assert!(!pdf.exists());
    }

    #[test]
    fn local_assets_never_overwrite_referenced_images_or_accumulate_on_repeat() {
        let tmp = tempfile::tempdir().unwrap();
        let md = tmp.path().join("doc.md");
        let folder = tmp.path().join("doc.assets");
        fs::create_dir(&folder).unwrap();
        fs::write(
            &md,
            "![first](cover.png)\n\n![second](doc.assets/cover.png)",
        )
        .unwrap();
        fs::write(tmp.path().join("cover.png"), b"first").unwrap();
        fs::write(folder.join("cover.png"), b"second").unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let options = ConversionOptions {
            template_id: "brief-report".into(),
            metadata: Default::default(),
            output_mode: MarkdownOutputMode::SameDir,
            custom_output_dir: String::new(),
            keep_typst: true,
            mermaid_scale: 2,
            typst_path: tmp.path().join("missing.exe").display().to_string(),
            browser_path: String::new(),
        };
        for _ in 0..2 {
            let result = run_conversion_pipeline_with_mermaid(
                &md,
                &options,
                &mgr,
                None,
                &AtomicBool::new(false),
                &|_| Ok(()),
                &|_| {},
            );
            let typ = fs::read_to_string(result.typ_path.unwrap()).unwrap();
            assert_eq!(fs::read(folder.join("cover.png")).unwrap(), b"second");
            let images = fs::read_dir(&folder)
                .unwrap()
                .map(Result::unwrap)
                .collect::<Vec<_>>();
            assert_eq!(images.len(), 2);
            let first = images
                .iter()
                .find(|e| e.file_name() != "cover.png")
                .unwrap();
            assert_eq!(fs::read(first.path()).unwrap(), b"first");
            assert!(typ.contains("doc.assets/cover.png"));
            assert!(typ.contains(&format!(
                "doc.assets/{}",
                first.file_name().to_string_lossy()
            )));
        }
    }

    #[test]
    fn decodes_base64_and_svg_data_image_uris() {
        let (png_bytes, png_ext) =
            decode_data_image_uri("data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==").unwrap();
        assert_eq!(png_ext, "png");
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let (svg_bytes, svg_ext) = decode_data_image_uri(
            "data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%2F%3E",
        )
        .unwrap();
        assert_eq!(svg_ext, "svg");
        assert!(String::from_utf8(svg_bytes).unwrap().starts_with("<svg"));
        assert!(decode_data_image_uri("data:text/plain,hello").is_err());
    }

    #[test]
    fn missing_local_image_degrades_gracefully_without_emitting_broken_typst_image() {
        let tmp = tempfile::tempdir().unwrap();
        let md_path = tmp.path().join("doc.md");
        let other = tmp
            .path()
            .join(format!(".doc.{}.staged.pdf", std::process::id()));
        fs::write(&other, b"unrelated").unwrap();
        fs::write(
            &md_path,
            "# 标题\n\n![缺失的截图](./not-exists.png)\n\n![内嵌图](data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==)\n",
        )
        .unwrap();

        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let cancel = AtomicBool::new(false);
        let opts = ConversionOptions {
            template_id: "brief-report".into(),
            metadata: Default::default(),
            output_mode: MarkdownOutputMode::SameDir,
            custom_output_dir: String::new(),
            keep_typst: true,
            mermaid_scale: 2,
            typst_path: tmp
                .path()
                .join("nonexistent-typst.exe")
                .display()
                .to_string(),
            browser_path: String::new(),
        };
        let res = run_conversion_pipeline_with_mermaid(
            &md_path,
            &opts,
            &mgr,
            None,
            &cancel,
            &|_| Ok(()),
            &|_| {},
        );
        assert!(matches!(res.outcome, ConversionOutcome::Failed(_)));
        assert_eq!(fs::read(other).unwrap(), b"unrelated");
        let typ_text = fs::read_to_string(res.typ_path.unwrap()).unwrap();
        assert!(!typ_text.contains("not-exists.png\")"));
        assert!(typ_text.contains("缺失的截图"));
        assert!(typ_text.contains("image(\"doc.assets/data-"));
        assert!(
            res.diagnostics
                .iter()
                .any(|d| d.message.contains("not-exists"))
        );
    }

    #[test]
    fn dynamic_fence_handles_nested_backticks_and_spoofed_placeholders() {
        let fenced = dynamic_mermaid_fence("graph TD\nA[\"```inner```\"]-->B");
        assert!(fenced.starts_with("````mermaid\n"));
        assert!(fenced.ends_with("\n````"));
        assert!(!token_inside_link("before <<TOK>>", "<<TOK>>"));
        assert!(token_inside_link(
            "#link(\"https://example.com\")[<<TOK>>]",
            "<<TOK>>"
        ));
        assert!(!token_inside_link(
            "#link(\"https://example.com\")[ok] <<TOK>>",
            "<<TOK>>"
        ));
    }

    #[test]
    #[ignore = "requires an installed Typst CLI"]
    fn conversion_rechecks_live_edits_and_cancellation_after_compilation() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("report.md");
        let pdf = source.with_extension("pdf");
        fs::write(&source, "# Report\n\nText.").unwrap();
        fs::write(&pdf, b"annotated").unwrap();
        let mgr = TemplateManager::with_user_dir(tmp.path().join("tpls")).unwrap();
        let opts = ConversionOptions {
            template_id: "brief-report".into(),
            metadata: Default::default(),
            output_mode: MarkdownOutputMode::SameDir,
            custom_output_dir: String::new(),
            keep_typst: false,
            mermaid_scale: 2,
            typst_path: String::new(),
            browser_path: String::new(),
        };
        for stop in [false, true] {
            let cancel = AtomicBool::new(false);
            let result = run_conversion_pipeline_with_mermaid(
                &source,
                &opts,
                &mgr,
                None,
                &cancel,
                &|target| {
                    assert_eq!(target, pdf);
                    if stop {
                        cancel.store(true, Ordering::Relaxed);
                        Ok(())
                    } else {
                        Err("unsaved edits".to_owned())
                    }
                },
                &|_| {},
            );
            let expected = if stop {
                ConversionOutcome::Cancelled
            } else {
                ConversionOutcome::Failed("unsaved edits".into())
            };
            assert_eq!(result.outcome, expected);
            assert!(result.pdf_path.is_none());
            assert_eq!(fs::read(&pdf).unwrap(), b"annotated");
        }
    }

    #[test]
    #[ignore = "requires an installed Typst CLI"]
    fn exports_local_markdown_through_all_builtin_templates() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("示例 v1.0.md");
        let text = "---\nauthor: PaperSail\n---\n# 会议纪要\n\n## 示例\n\n[回到示例](#示例)\n\n![sample](diagram.svg)\n\n| 标题 | Value |\n| --- | --- |\n| 数量 | 42 |\n";
        fs::write(&path, text).unwrap();
        fs::write(
            tmp.path().join("diagram.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><circle cx="16" cy="16" r="12" fill="teal"/></svg>"#,
        ).unwrap();

        let mgr = TemplateManager::with_user_dir(tmp.path().join("templates")).unwrap();
        let inspected = inspect_markdown(text, &path);
        for template in mgr.list_templates() {
            let mut metadata = inspected.metadata.clone();
            inspected
                .layout_overrides
                .apply_defaults(&mut metadata, &template.defaults);
            let output = tmp.path().join(&template.id);
            let opts = ConversionOptions {
                template_id: template.id,
                metadata,
                output_mode: MarkdownOutputMode::CustomDir,
                custom_output_dir: output.display().to_string(),
                keep_typst: template.defaults.show_cover,
                mermaid_scale: 2,
                typst_path: String::new(),
                browser_path: String::new(),
            };
            let res = run_conversion_pipeline_with_mermaid(
                &path,
                &opts,
                &mgr,
                None,
                &AtomicBool::new(false),
                &|_| Ok(()),
                &|_| {},
            );
            assert_eq!(
                res.outcome,
                ConversionOutcome::Done,
                "{:?}",
                res.diagnostics
            );
            let pdf = res.pdf_path.unwrap();
            assert_eq!(pdf, output.join("示例 v1.0.pdf"));
            assert!(!lopdf::Document::load(&pdf).unwrap().get_pages().is_empty());
            assert_eq!(pdf.with_extension("typ").exists(), opts.keep_typst);
            assert_eq!(
                pdf.with_extension("assets").join("diagram.svg").exists(),
                opts.keep_typst
            );
        }
    }

    #[test]
    #[ignore = "requires a local Typst CLI and Chromium-based browser"]
    fn converts_multi_page_spec_with_mermaid_without_warnings() {
        // Exercise a real browser and compiler without depending on a developer's
        // private documents or silently passing when the input is missing.
        let tmp = tempfile::tempdir().unwrap();
        let md_path = &tmp.path().join("阅读流程 v1.md");
        let mut md_text = String::from(
            r#"---
title: PaperSail 阅读流程
author: PaperSail
---

# 阅读文档

```mermaid
flowchart LR
  A[打开文档] --> B[查找章节]
  B --> C[添加批注]
  C --> D[保存副本]
```

# 阅读进度

```mermaid
sequenceDiagram
  Reader->>Session: Save page and zoom
  Session-->>Reader: Restore position
```

"#,
        );
        for chapter in 1..=12 {
            md_text.push_str(&format!("## Chapter {chapter} · 回归检查\n\n"));
            for page in 1..=10 {
                md_text.push_str(&format!(
                    "Page {page}. Open the document, select the destination in the outline, and check that the correct page is shown. Return to the previous location.\n\n"
                ));
            }
        }
        fs::write(md_path, &md_text).unwrap();
        let inspection = inspect_markdown(&md_text, md_path);
        assert_eq!(inspection.mermaid_count, 2);

        let tpl_mgr = TemplateManager::with_user_dir(tmp.path().join("user-tpls")).unwrap();
        let engine = crate::pdf::PdfEngine::load().unwrap();
        let mut mermaid_session = MermaidSession::new(String::new());

        for tpl_id in ["formal-spec", "tech-doc", "brief-report"] {
            let out_dir = tmp.path().join(tpl_id);
            let cancel = AtomicBool::new(false);
            let opts = ConversionOptions {
                template_id: tpl_id.into(),
                metadata: inspection.metadata.clone(),
                output_mode: MarkdownOutputMode::CustomDir,
                custom_output_dir: out_dir.display().to_string(),
                keep_typst: true,
                mermaid_scale: 2,
                typst_path: String::new(),
                browser_path: String::new(),
            };
            let res = run_conversion_pipeline_with_mermaid(
                md_path,
                &opts,
                &tpl_mgr,
                Some(&mut mermaid_session),
                &cancel,
                &|_| Ok(()),
                &|_| {},
            );
            assert!(
                res.outcome == ConversionOutcome::Done,
                "{tpl_id} failed: {:?} | diags: {:?}",
                res.outcome,
                res.diagnostics
            );
            assert!(
                res.diagnostics.is_empty(),
                "{tpl_id} produced diagnostics: {:?}",
                res.diagnostics
            );
            let pdf = res.pdf_path.as_ref().unwrap();
            assert!(pdf.is_file());
            let doc = engine.open(pdf, None).unwrap();
            let pages = doc.page_count();
            assert!(pages >= 5, "{tpl_id} unexpected page count {pages}");

            let assets = res.assets_dir.as_ref().unwrap();
            assert!(assets.join("mmd-1.png").is_file());
            assert!(assets.join("mmd-2.png").is_file());
        }
    }
}
