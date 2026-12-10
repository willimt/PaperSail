use super::mermaid::{MermaidSession, decode_base64, render_mermaid_diagrams};
use super::parser::{
    CompileMdOptions, compile_markdown_to_typst_with_nonce, escape_typst_string, escape_typst_text,
    format_missing_local_image_fallback, format_remote_image_fallback, format_typst_image,
    percent_decode, placeholder_token,
};
use super::remote_images::{fetch_remote_images, short_sha256_hex10, sniff_image_ext};
use super::templates::{TemplateManager, apply_template};
use super::typst::compile_typst;
use super::{
    ConversionOptions, ConversionResult, DiagnosticItem, DiagnosticSeverity, EventLevel,
    StageEvent, StageKind,
};
use crate::preferences::MarkdownOutputMode;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

struct PipelineLog<'a> {
    source_path: &'a Path,
    start: Instant,
    diagnostics: Vec<DiagnosticItem>,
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
        ConversionResult {
            success: false,
            typ_path: None,
            pdf_path: None,
            assets_dir: None,
            diagnostics: self.diagnostics,
            error_message: Some(message),
        }
    }
}

pub fn run_conversion_pipeline_with_mermaid(
    source_path: &Path,
    options: &ConversionOptions,
    templates: &TemplateManager,
    mermaid_session: Option<&mut MermaidSession>,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(StageEvent) + Send + Sync),
) -> ConversionResult {
    let mut ctx = PipelineLog {
        source_path,
        start: Instant::now(),
        diagnostics: Vec::new(),
        on_progress,
    };

    if !source_path.is_file() {
        return ctx.fail(crate::tr_format!(
            "源文件不存在: {}",
            "Source file not found: {}",
            source_path.display()
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return ctx.fail(crate::tr_format!(
            "已取消转换任务。",
            "Conversion cancelled."
        ));
    }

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

    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("document");
    let final_out_dir = match options.output_mode {
        MarkdownOutputMode::CustomDir if !options.custom_output_dir.trim().is_empty() => {
            PathBuf::from(options.custom_output_dir.trim())
        }
        _ => source_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf(),
    };

    if let Err(e) = fs::create_dir_all(&final_out_dir) {
        return ctx.fail(crate::tr_format!(
            "无法创建输出目录: {}",
            "Cannot create output directory: {}",
            e
        ));
    }

    let final_pdf_path = final_out_dir.join(format!("{stem}.pdf"));
    let _temp_work_guard;
    let (work_root_dir, typ_path, assets_rel_dir, assets_abs_dir) = if options.keep_typst {
        let rel = format!("{stem}.assets");
        (
            final_out_dir.clone(),
            final_out_dir.join(format!("{stem}.typ")),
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
        },
        &nonce,
    );

    for w in compiled.warnings {
        ctx.warn(StageKind::Markdown, w);
    }

    let mut copied_local_paths = HashSet::new();
    if !compiled.local_assets.is_empty() {
        if let Err(e) = fs::create_dir_all(&assets_abs_dir) {
            return ctx.fail(crate::tr_format!(
                "无法创建图片资源目录: {}",
                "Cannot create image asset directory: {}",
                e
            ));
        }
        for asset in &compiled.local_assets {
            if asset.src_abs_path.is_file() {
                let dst = assets_abs_dir.join(&asset.target_file_name);
                if same_file::is_same_file(&asset.src_abs_path, &dst).unwrap_or(false) {
                    copied_local_paths.insert(asset.src_abs_path.clone());
                } else {
                    match fs::copy(&asset.src_abs_path, &dst) {
                        Ok(_) => {
                            copied_local_paths.insert(asset.src_abs_path.clone());
                        }
                        Err(e) => {
                            ctx.warn(
                                StageKind::Markdown,
                                crate::tr_format!(
                                    "复制图片资源失败 {}: {}",
                                    "Failed to copy local image {}: {}",
                                    asset.src_abs_path.display(),
                                    e
                                ),
                            );
                        }
                    }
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
        let token = placeholder_token(&compiled.token_nonce, "LOCAL_IMG", &img.id);
        let replacement = if copied_local_paths.contains(&img.src_abs_path) {
            let link = img
                .link_url
                .as_deref()
                .filter(|_| !token_inside_link(&body_typst, &token));
            format_typst_image(&img.rel_path, img.is_block, img.width_px, link)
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
            let token = placeholder_token(&compiled.token_nonce, "DATA_IMG", &dimg.id);
            let replacement =
                match decode_data_image_uri(&dimg.data_uri).and_then(|(bytes, ext)| {
                    let name = format!("data-{}.{ext}", short_sha256_hex10(&bytes));
                    fs::write(assets_abs_dir.join(&name), &bytes).map_err(|e| e.to_string())?;
                    let rel = format!(
                        "{}/{name}",
                        assets_rel_dir.replace('\\', "/").trim_end_matches('/')
                    );
                    let link = dimg
                        .link_url
                        .as_deref()
                        .filter(|_| !token_inside_link(&body_typst, &token));
                    Ok(format_typst_image(&rel, dimg.is_block, dimg.width_px, link))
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
            return ctx.fail(crate::tr_format!(
                "已取消转换任务。",
                "Conversion cancelled."
            ));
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
            let token = placeholder_token(&compiled.token_nonce, "REMOTE_IMG", &r.id);
            let nested_in_link = token_inside_link(&body_typst, &token);
            let replacement = if let Some(file_name) = fetched.downloaded.get(&r.url) {
                let rel = format!(
                    "{}/{file_name}",
                    assets_rel_dir.replace('\\', "/").trim_end_matches('/')
                );
                let link = r.link_url.as_deref().filter(|_| !nested_in_link);
                format_typst_image(&rel, r.is_block, r.width_px, link)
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
                format!(
                    "#block(width: 100%, breakable: false, align(center, image(\"{}\", width: {}%)))",
                    escape_typst_string(&rel),
                    rendered.print_width_percent
                )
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

    if cancel.load(Ordering::Relaxed) {
        return ctx.fail(crate::tr_format!(
            "已取消转换任务。",
            "Conversion cancelled."
        ));
    }

    let font_dirs = match templates.copy_template_assets_with_overwrite(
        &options.template_id,
        &work_root_dir,
        !options.keep_typst,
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
    let typst_source = apply_template(&template_source, &options.metadata, &body_typst);
    if let Err(e) = fs::write(&typ_path, &typst_source) {
        return ctx.fail(crate::tr_format!(
            "写入 .typ 源文件失败: {}",
            "Failed to write .typ source file: {}",
            e
        ));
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
    let staged_pdf = final_out_dir.join(format!(".{stem}.{}.staged.pdf", nonce));
    let _ = fs::remove_file(&staged_pdf);

    let compile_res = compile_typst(
        &typ_path,
        &staged_pdf,
        &work_root_dir,
        &font_dirs,
        &options.typst_path,
        cancel,
    );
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

    if !compile_res.success || !staged_pdf.is_file() {
        let _ = fs::remove_file(&staged_pdf);
        let msg = compile_res
            .diagnostics
            .iter()
            .find(|d| d.severity == DiagnosticSeverity::Error)
            .map(|d| d.message.clone())
            .unwrap_or_else(|| crate::tr_format!("Typst 编译失败。", "Typst compilation failed."));
        ctx.emit(StageKind::Error, msg.clone(), EventLevel::Error);
        return ConversionResult {
            success: false,
            typ_path: options.keep_typst.then_some(typ_path),
            pdf_path: None,
            assets_dir: (options.keep_typst && assets_abs_dir.exists()).then_some(assets_abs_dir),
            diagnostics: ctx.diagnostics,
            error_message: Some(msg),
        };
    }

    if let Err(e) = commit_pdf_file(&staged_pdf, &final_pdf_path, &nonce) {
        let _ = fs::remove_file(&staged_pdf);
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

    ConversionResult {
        success: true,
        typ_path: options.keep_typst.then_some(typ_path),
        pdf_path: Some(final_pdf_path),
        assets_dir: (options.keep_typst && assets_abs_dir.exists()).then_some(assets_abs_dir),
        diagnostics: ctx.diagnostics,
        error_message: None,
    }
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

fn commit_pdf_file(staged: &Path, dest: &Path, nonce: &str) -> Result<(), String> {
    if !dest.exists() {
        return fs::rename(staged, dest).map_err(|e| e.to_string());
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::{REPLACE_FILE_FLAGS, ReplaceFileW};
        use windows::core::PCWSTR;

        let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
        let backup = dest.with_extension(format!("papersail-prev-{nonce}.pdf"));
        let _ = fs::remove_file(&backup);
        let (dst_w, src_w, bak_w) = (wide(dest), wide(staged), wide(&backup));
        let res = unsafe {
            ReplaceFileW(
                PCWSTR(dst_w.as_ptr()),
                PCWSTR(src_w.as_ptr()),
                PCWSTR(bak_w.as_ptr()),
                REPLACE_FILE_FLAGS(0),
                None,
                None,
            )
        };
        if let Err(e) = res {
            return Err(e.to_string());
        }
        if backup.exists() {
            let _ = fs::remove_file(&backup);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = nonce;
        fs::rename(staged, dest).map_err(|e| e.to_string())
    }
}

pub fn cleanup_stale_backup_for(pdf_path: &Path) {
    let Some(parent) = pdf_path.parent() else {
        return;
    };
    let Some(stem) = pdf_path.file_stem().and_then(|s| s.to_str()) else {
        return;
    };
    let prefix = format!("{stem}.papersail-prev-");
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) && name.ends_with(".pdf") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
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
    use crate::md2typst::typst::resolve_typst_binary;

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
        let res =
            run_conversion_pipeline_with_mermaid(&md_path, &opts, &mgr, None, &cancel, &|_| {});
        assert!(!res.success); // stops at missing typst.exe, after writing .typ + assets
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
    #[ignore = "requires local typst.exe, Edge/Chrome, and reference markdown file"]
    fn converts_real_spec_across_all_three_templates_with_zero_warnings() {
        let md_path = Path::new(r"D:\work\project\客户反馈流程\客户质量反馈处理系统需求说明书.md");
        if !md_path.is_file() || resolve_typst_binary("").0.is_none() {
            return;
        }
        let md_text = fs::read_to_string(md_path).unwrap();
        let inspection = inspect_markdown(&md_text, md_path);
        assert_eq!(inspection.mermaid_count, 2);

        let tmp = tempfile::tempdir().unwrap();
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
                &|_| {},
            );
            assert!(
                res.success,
                "{tpl_id} failed: {:?} | diags: {:?}",
                res.error_message, res.diagnostics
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
