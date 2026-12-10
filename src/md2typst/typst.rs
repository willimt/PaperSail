use super::{DiagnosticItem, DiagnosticSeverity, TypstSource, TypstStatus};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
#[cfg(windows)]
use zip::ZipArchive;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
const TYPST_BIN_NAME: &str = "typst.exe";
#[cfg(not(windows))]
const TYPST_BIN_NAME: &str = "typst";

#[cfg(windows)]
pub const TYPST_DOWNLOAD_URL: &str =
    "https://github.com/typst/typst/releases/download/v0.14.2/typst-x86_64-pc-windows-msvc.zip";
#[cfg(windows)]
pub const TYPST_EXE_SHA256: &str =
    "1bfcabe2756657587c5f879041b55265c2a954c2ba8125ada842d2a33b371695";

#[cfg(not(windows))]
fn typst_archive_spec() -> Option<(&'static str, &'static str)> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some((
            "https://github.com/typst/typst/releases/download/v0.14.2/typst-aarch64-apple-darwin.tar.xz",
            "470aa49a2298d20b65c119a10e4ff8808550453e0cb4d85625b89caf0cedf048",
        ))
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        Some((
            "https://github.com/typst/typst/releases/download/v0.14.2/typst-x86_64-apple-darwin.tar.xz",
            "4e91d8e1e33ab164f949c5762e01ee3faa585c8615a2a6bd5e3677fa8506b249",
        ))
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some((
            "https://github.com/typst/typst/releases/download/v0.14.2/typst-x86_64-unknown-linux-musl.tar.xz",
            "a6044cbad2a954deb921167e257e120ac0a16b20339ec01121194ff9d394996d",
        ))
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        Some((
            "https://github.com/typst/typst/releases/download/v0.14.2/typst-aarch64-unknown-linux-musl.tar.xz",
            "491b101aa40a3a7ea82a3f8a6232cabb4e6a7e233810082e5ac812d43fdcd47a",
        ))
    }
    #[cfg(not(any(
        all(
            target_os = "macos",
            any(target_arch = "aarch64", target_arch = "x86_64")
        ),
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
    )))]
    {
        None
    }
}

#[derive(Clone, Debug)]
pub struct TypstCompileResult {
    pub success: bool,
    pub diagnostics: Vec<DiagnosticItem>,
}

fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn data_tools_dir() -> Result<PathBuf, String> {
    Ok(crate::preferences::data_dir()?.join("tools"))
}

pub fn data_typst_path() -> Result<PathBuf, String> {
    Ok(data_tools_dir()?.join(TYPST_BIN_NAME))
}

fn find_in_path() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(TYPST_BIN_NAME);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn resolve_typst_binary(configured_path: &str) -> (Option<PathBuf>, TypstSource) {
    if let Some(env_bin) = std::env::var_os("PAPERSAIL_TYPST_BIN") {
        let p = PathBuf::from(env_bin);
        if p.is_file() {
            return (Some(p), TypstSource::Configured);
        }
    }

    let trimmed = configured_path.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return (Some(p), TypstSource::Configured);
        }
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let beside = exe_dir.join("tools").join(TYPST_BIN_NAME);
        if beside.is_file() {
            return (Some(beside), TypstSource::PortableTools);
        }
        let root_tools = crate::update::install_root(exe_dir)
            .join("tools")
            .join(TYPST_BIN_NAME);
        if root_tools.is_file() {
            return (Some(root_tools), TypstSource::PortableTools);
        }
    }

    if let Ok(data_bin) = data_typst_path()
        && data_bin.is_file()
    {
        return (Some(data_bin), TypstSource::DataTools);
    }

    if let Some(from_path) = find_in_path() {
        return (Some(from_path), TypstSource::Path);
    }

    (None, TypstSource::None)
}

pub fn check_typst_version(configured_path: &str) -> TypstStatus {
    let (bin, source) = resolve_typst_binary(configured_path);
    let Some(bin_path) = bin else {
        return TypstStatus {
            available: false,
            path: String::new(),
            version: String::new(),
            source: TypstSource::None,
            #[cfg(windows)]
            error: Some(crate::tr_format!(
                "未找到 Typst（typst.exe），可点击「自动下载」或手动指定路径。",
                "typst.exe not found. Click Download Typst or Browse to locate it."
            )),
            #[cfg(not(windows))]
            error: Some(crate::tr_format!(
                "未找到 Typst（typst），可点击「自动下载」或手动指定路径。",
                "typst not found. Click Download Typst or Browse to locate it."
            )),
        };
    };

    let path_str = bin_path.display().to_string();
    match hidden_command(&bin_path).arg("--version").output() {
        Ok(out) if out.status.success() => {
            let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
            TypstStatus {
                available: true,
                path: path_str,
                version: ver,
                source,
                error: None,
            }
        }
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let msg = if err.trim().is_empty() {
                stdout.trim()
            } else {
                err.trim()
            };
            TypstStatus {
                available: false,
                path: path_str,
                version: String::new(),
                source,
                error: Some(if msg.is_empty() {
                    "Typst 执行失败".into()
                } else {
                    msg.to_string()
                }),
            }
        }
        Err(e) => TypstStatus {
            available: false,
            path: path_str,
            version: String::new(),
            source,
            error: Some(e.to_string()),
        },
    }
}

pub fn parse_typst_diagnostics(stderr: &str) -> Vec<DiagnosticItem> {
    let mut diagnostics = Vec::new();
    let mut current: Option<DiagnosticItem> = None;

    for raw_line in stderr.lines() {
        let line = raw_line.trim_end();
        if let Some(msg) = line.strip_prefix("error:") {
            if let Some(item) = current.take() {
                diagnostics.push(item);
            }
            current = Some(DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: msg.trim().to_string(),
                file: None,
                line: None,
                column: None,
                hint: None,
            });
            continue;
        }
        if let Some(msg) = line.strip_prefix("warning:") {
            if let Some(item) = current.take() {
                diagnostics.push(item);
            }
            current = Some(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: msg.trim().to_string(),
                file: None,
                line: None,
                column: None,
                hint: None,
            });
            continue;
        }
        if let Some(item) = current.as_mut() {
            let trimmed = line.trim();
            if let Some(after_loc) = trimmed.strip_prefix("┌─")
                && let Some((file, line_no, col_no)) = parse_location_suffix(after_loc.trim())
            {
                item.file = Some(file);
                item.line = Some(line_no);
                item.column = Some(col_no);
                continue;
            }
            if let Some(after_eq) = trimmed.strip_prefix('=')
                && let Some(hint) = after_eq.trim_start().strip_prefix("hint:")
            {
                item.hint = Some(hint.trim().to_string());
            }
        }
    }
    if let Some(item) = current {
        diagnostics.push(item);
    }
    diagnostics
}

fn parse_location_suffix(loc: &str) -> Option<(String, u32, u32)> {
    let (before_col, col_str) = loc.rsplit_once(':')?;
    let (file_part, line_str) = before_col.rsplit_once(':')?;
    let line = line_str.trim().parse::<u32>().ok()?;
    let col = col_str.trim().parse::<u32>().ok()?;
    Some((file_part.trim().to_string(), line, col))
}

pub fn compile_typst(
    typ_path: &Path,
    pdf_path: &Path,
    root_dir: &Path,
    font_dirs: &[PathBuf],
    configured_path: &str,
    cancel: &AtomicBool,
) -> TypstCompileResult {
    let (bin, _) = resolve_typst_binary(configured_path);
    let Some(bin_path) = bin else {
        return TypstCompileResult {
            success: false,
            #[cfg(windows)]
            diagnostics: vec![DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: crate::tr_format!(
                    "未找到 Typst 可执行文件（typst.exe）",
                    "Typst executable (typst.exe) not found"
                ),
                file: None,
                line: None,
                column: None,
                hint: Some(crate::tr_format!(
                    "请点击「自动下载 Typst」或在设置中指定 typst.exe 路径。",
                    "Click Download Typst or Browse to select typst.exe."
                )),
            }],
            #[cfg(not(windows))]
            diagnostics: vec![DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: crate::tr_format!(
                    "未找到 Typst 可执行文件（typst）",
                    "Typst executable (typst) not found"
                ),
                file: None,
                line: None,
                column: None,
                hint: Some(crate::tr_format!(
                    "请点击「自动下载 Typst」或在设置中指定 typst 路径。",
                    "Click Download Typst or Browse to select typst."
                )),
            }],
        };
    };

    let mut cmd = hidden_command(&bin_path);
    cmd.arg("compile").arg("--root").arg(root_dir);
    for dir in font_dirs {
        cmd.arg("--font-path").arg(dir);
    }
    cmd.arg(typ_path)
        .arg(pdf_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return TypstCompileResult {
                success: false,
                diagnostics: vec![DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: e.to_string(),
                    file: None,
                    line: None,
                    column: None,
                    hint: None,
                }],
            };
        }
    };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    const MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
    let read_capped = |mut pipe: Option<std::process::ChildStdout>| -> String {
        let mut buf = Vec::new();
        if let Some(ref mut p) = pipe {
            let mut chunk = [0u8; 8192];
            while let Ok(n) = p.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let take = (MAX_OUTPUT_BYTES.saturating_sub(buf.len())).min(n);
                if take > 0 {
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    };
    let read_err_capped = |mut pipe: Option<std::process::ChildStderr>| -> String {
        let mut buf = Vec::new();
        if let Some(ref mut p) = pipe {
            let mut chunk = [0u8; 8192];
            while let Ok(n) = p.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let take = (MAX_OUTPUT_BYTES.saturating_sub(buf.len())).min(n);
                if take > 0 {
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    };
    let out_thread = std::thread::spawn(move || read_capped(stdout_pipe));
    let err_thread = std::thread::spawn(move || read_err_capped(stderr_pipe));

    let compile_deadline = std::time::Instant::now() + Duration::from_secs(120);
    let exit_status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_thread.join();
            let _ = err_thread.join();
            return TypstCompileResult {
                success: false,
                diagnostics: vec![DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: crate::tr_format!("已取消转换任务。", "Conversion cancelled."),
                    file: None,
                    line: None,
                    column: None,
                    hint: None,
                }],
            };
        }
        if std::time::Instant::now() >= compile_deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_thread.join();
            let _ = err_thread.join();
            return TypstCompileResult {
                success: false,
                diagnostics: vec![DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: crate::tr_format!(
                        "Typst 编译超时（超过 120 秒）。",
                        "Typst compilation timed out (exceeded 120 seconds)."
                    ),
                    file: None,
                    line: None,
                    column: None,
                    hint: None,
                }],
            };
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => break Err(e),
        }
    };

    let _ = out_thread.join();
    let stderr = err_thread.join().unwrap_or_default();

    match exit_status {
        Ok(status) => {
            let mut diagnostics = parse_typst_diagnostics(&stderr);
            let success = status.success();
            if !success && diagnostics.is_empty() && !stderr.trim().is_empty() {
                diagnostics.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: stderr.trim().to_string(),
                    file: None,
                    line: None,
                    column: None,
                    hint: None,
                });
            }
            TypstCompileResult {
                success,
                diagnostics,
            }
        }
        Err(e) => TypstCompileResult {
            success: false,
            diagnostics: vec![DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: e.to_string(),
                file: None,
                line: None,
                column: None,
                hint: None,
            }],
        },
    }
}

#[cfg(test)]
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

pub fn verify_sha256_file(path: &Path, expected_hex: &str) -> Result<(), String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut actual = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(actual, "{b:02x}");
    }
    if !actual.eq_ignore_ascii_case(expected_hex) {
        return Err(format!(
            "SHA-256 校验失败：期望 {expected_hex}，实际 {actual}"
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub fn download_typst(
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
) -> Result<PathBuf, String> {
    let tools_dir = data_tools_dir()?;
    fs::create_dir_all(&tools_dir).map_err(|e| e.to_string())?;
    let dest_exe = tools_dir.join("typst.exe");

    let stage_zip = tools_dir.join(format!(".typst-{}.zip.part", std::process::id()));
    let stage_exe = tools_dir.join(format!(".typst-{}.exe.part", std::process::id()));
    let _ = fs::remove_file(&stage_zip);
    let _ = fs::remove_file(&stage_exe);

    let result = (|| -> Result<PathBuf, String> {
        {
            let mut zip_writer = fs::File::create(&stage_zip).map_err(|e| e.to_string())?;
            let http_opts = super::http::HttpRequestOptions {
                user_agent: "PaperSail",
                accept: None,
                max_bytes: 64 * 1024 * 1024,
                timeouts_ms: (10000, 15000, 15000, 30000),
                bypass_proxy_for_loopback: false,
                disallow_private_targets: false,
            };
            super::http::download_to_writer(
                TYPST_DOWNLOAD_URL,
                &http_opts,
                cancel,
                on_progress,
                &mut zip_writer,
            )?;
        }

        let zip_file = fs::File::open(&stage_zip).map_err(|e| e.to_string())?;
        let mut archive = ZipArchive::new(zip_file).map_err(|e| e.to_string())?;
        let mut found = false;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().replace('\\', "/");
            if name == "typst.exe" || name.ends_with("/typst.exe") {
                let mut out = fs::File::create(&stage_exe).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
                out.flush().map_err(|e| e.to_string())?;
                found = true;
                break;
            }
        }
        if !found {
            return Err(crate::tr_format!(
                "下载包中未找到 typst.exe。",
                "typst.exe was not found in the downloaded archive."
            ));
        }

        verify_sha256_file(&stage_exe, TYPST_EXE_SHA256)?;
        if dest_exe.exists() {
            let _ = fs::remove_file(&dest_exe);
        }
        fs::rename(&stage_exe, &dest_exe).map_err(|e| e.to_string())?;
        Ok(dest_exe.clone())
    })();

    let _ = fs::remove_file(&stage_zip);
    let _ = fs::remove_file(&stage_exe);
    result
}

#[cfg(not(windows))]
pub fn download_typst(
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
) -> Result<PathBuf, String> {
    let Some((url, archive_sha256)) = typst_archive_spec() else {
        return Err(crate::tr_format!(
            "当前平台架构暂不支持自动下载 Typst，请手动安装 typst 并指定路径。",
            "Automatic Typst download is unavailable for this architecture. Please install typst and select its path."
        ));
    };

    let tools_dir = data_tools_dir()?;
    fs::create_dir_all(&tools_dir).map_err(|e| e.to_string())?;
    let dest_exe = tools_dir.join(TYPST_BIN_NAME);

    let stage_archive = tools_dir.join(format!(".typst-{}.tar.xz.part", std::process::id()));
    let stage_exe = tools_dir.join(format!(".typst-{}.part", std::process::id()));
    let _ = fs::remove_file(&stage_archive);
    let _ = fs::remove_file(&stage_exe);

    let result = (|| -> Result<PathBuf, String> {
        {
            let mut archive_writer = fs::File::create(&stage_archive).map_err(|e| e.to_string())?;
            let http_opts = super::http::HttpRequestOptions {
                user_agent: "PaperSail",
                accept: None,
                max_bytes: 64 * 1024 * 1024,
                timeouts_ms: (10000, 15000, 15000, 30000),
                bypass_proxy_for_loopback: false,
                disallow_private_targets: false,
            };
            super::http::download_to_writer(
                url,
                &http_opts,
                cancel,
                on_progress,
                &mut archive_writer,
            )?;
        }

        verify_sha256_file(&stage_archive, archive_sha256)?;

        let archive_file = fs::File::open(&stage_archive).map_err(|e| e.to_string())?;
        let xz = xz2::read::XzDecoder::new(archive_file);
        let mut archive = tar::Archive::new(xz);
        let mut found = false;
        let entries = archive.entries().map_err(|e| e.to_string())?;
        for entry_res in entries {
            let mut entry = entry_res.map_err(|e| e.to_string())?;
            if entry.header().entry_type().is_dir() {
                continue;
            }
            let path_str = entry
                .path()
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            if path_str == "typst" || path_str.ends_with("/typst") {
                let mut out = fs::File::create(&stage_exe).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
                out.flush().map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mut perms = out.metadata().map_err(|e| e.to_string())?.permissions();
                    perms.set_mode(0o755);
                    out.set_permissions(perms).map_err(|e| e.to_string())?;
                }
                found = true;
                break;
            }
        }
        if !found {
            return Err(crate::tr_format!(
                "下载包中未找到 typst。",
                "typst was not found in the downloaded archive."
            ));
        }

        if dest_exe.exists() {
            let _ = fs::remove_file(&dest_exe);
        }
        fs::rename(&stage_exe, &dest_exe).map_err(|e| e.to_string())?;
        Ok(dest_exe.clone())
    })();

    let _ = fs::remove_file(&stage_archive);
    let _ = fs::remove_file(&stage_exe);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_typst_errors_warnings_locations_and_hints() {
        let stderr = "\
warning: block may overflow
   ┌─ C:\\docs\\测试 目录\\doc.typ:12:5
   │
12 │   #table(...)
   = hint: adjust column widths

error: unknown variable: foo
   ┌─ doc.typ:44:9
";
        let diags = parse_typst_diagnostics(stderr);
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].severity, DiagnosticSeverity::Warning);
        assert_eq!(diags[0].message, "block may overflow");
        assert_eq!(
            diags[0].file.as_deref(),
            Some("C:\\docs\\测试 目录\\doc.typ")
        );
        assert_eq!(diags[0].line, Some(12));
        assert_eq!(diags[0].column, Some(5));
        assert_eq!(diags[0].hint.as_deref(), Some("adjust column widths"));

        assert_eq!(diags[1].severity, DiagnosticSeverity::Error);
        assert_eq!(diags[1].message, "unknown variable: foo");
        assert_eq!(diags[1].file.as_deref(), Some("doc.typ"));
        assert_eq!(diags[1].line, Some(44));
        assert_eq!(diags[1].column, Some(9));
    }

    #[test]
    fn verifies_sha256_file_digest() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sample.bin");
        fs::write(&file, b"papersail-typst").unwrap();
        let hex = sha256_hex(b"papersail-typst");
        assert!(verify_sha256_file(&file, &hex).is_ok());
        assert!(verify_sha256_file(&file, "0000").is_err());
    }
}
