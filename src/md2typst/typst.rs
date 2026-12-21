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

pub fn installed_typst_fonts(configured_path: &str) -> Option<std::collections::HashSet<String>> {
    use std::collections::HashSet;
    use std::sync::Mutex;

    type FontCache = Mutex<Option<(PathBuf, HashSet<String>)>>;
    static CACHE: std::sync::OnceLock<FontCache> = std::sync::OnceLock::new();
    let (bin, _) = resolve_typst_binary(configured_path);
    let bin_path = bin?;
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock()
        && let Some((cached_bin, cached_fonts)) = guard.as_ref()
        && *cached_bin == bin_path
    {
        return Some(cached_fonts.clone());
    }
    let output = hidden_command(&bin_path)
        .arg("fonts")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let set: HashSet<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim().to_ascii_lowercase())
        .filter(|line| !line.is_empty())
        .collect();
    if set.is_empty() {
        return None;
    }
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((bin_path, set.clone()));
    }
    Some(set)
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

fn check_download_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err(crate::tr_format!("已取消下载。", "Download cancelled."))
    } else {
        Ok(())
    }
}

// Preserve the previous installation on cancellation, checksum errors, and short writes.
// Two overlapping converter windows must never share a staging path.
fn install_entry(
    mut entry: impl Read,
    tools_dir: &Path,
    executable_digest: Option<&str>,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let mut out = tempfile::NamedTempFile::new_in(tools_dir).map_err(|e| e.to_string())?;
    let mut bytes = 0;
    let mut buf = [0; 32768];
    loop {
        check_download_cancel(cancel)?;
        let n = entry.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        bytes += n;
        if bytes > 256 * 1024 * 1024 {
            return Err(crate::tr_format!(
                "解压后的 Typst 可执行文件过大。",
                "Extracted Typst executable is too large."
            ));
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    if bytes == 0 {
        return Err(crate::tr_format!(
            "Typst 可执行文件为空。",
            "Empty Typst executable."
        ));
    }
    out.flush().map_err(|e| e.to_string())?;
    if let Some(digest) = executable_digest {
        verify_sha256_file(out.path(), digest)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        out.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    check_download_cancel(cancel)?;
    let dest = tools_dir.join(TYPST_BIN_NAME);
    out.persist(&dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

pub fn download_typst(
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
) -> Result<PathBuf, String> {
    #[cfg(windows)]
    let url = TYPST_DOWNLOAD_URL;
    #[cfg(not(windows))]
    let Some((url, archive_sha256)) = typst_archive_spec() else {
        return Err(crate::tr_format!(
            "当前平台架构暂不支持自动下载 Typst，请手动安装 typst 并指定路径。",
            "Automatic Typst download is unavailable for this architecture. Please install typst and select its path."
        ));
    };
    check_download_cancel(cancel)?;
    let tools_dir = data_tools_dir()?;
    fs::create_dir_all(&tools_dir).map_err(|e| e.to_string())?;
    let mut archive = tempfile::NamedTempFile::new_in(&tools_dir).map_err(|e| e.to_string())?;
    let http_opts = super::http::HttpRequestOptions {
        user_agent: "PaperSail",
        accept: None,
        max_bytes: 64 * 1024 * 1024,
        timeouts_ms: (10000, 15000, 15000, 30000),
        bypass_proxy_for_loopback: false,
        disallow_private_targets: false,
    };
    super::http::download_to_writer(url, &http_opts, cancel, on_progress, &mut archive)?;
    check_download_cancel(cancel)?;
    #[cfg(windows)]
    {
        install_typst_archive(archive, &tools_dir, TYPST_EXE_SHA256, cancel)
    }
    #[cfg(not(windows))]
    {
        // macOS/Linux digests cover the compressed archive, not the executable.
        verify_sha256_file(archive.path(), archive_sha256)?;
        std::io::Seek::rewind(&mut archive).map_err(|e| e.to_string())?;
        install_typst_archive(archive, &tools_dir, cancel)
    }
}

#[cfg(windows)]
fn install_typst_archive(
    zip: impl Read + std::io::Seek,
    tools_dir: &Path,
    digest: &str,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let mut archive = ZipArchive::new(zip).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        check_download_cancel(cancel)?;
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().replace('\\', "/");
        if !entry.is_dir() && (name == "typst.exe" || name.ends_with("/typst.exe")) {
            return install_entry(entry, tools_dir, Some(digest), cancel);
        }
    }
    Err(crate::tr_format!(
        "下载包中未找到 typst.exe。",
        "typst.exe was not found in the downloaded archive."
    ))
}

#[cfg(not(windows))]
fn install_typst_archive(
    archive: impl Read,
    tools_dir: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let mut tar = tar::Archive::new(xz2::read::XzDecoder::new(archive));
    for item in tar.entries().map_err(|e| e.to_string())? {
        check_download_cancel(cancel)?;
        let entry = item.map_err(|e| e.to_string())?;
        if entry.header().entry_type().is_file()
            && entry.path().map_err(|e| e.to_string())?.file_name()
                == Some(std::ffi::OsStr::new(TYPST_BIN_NAME))
        {
            return install_entry(entry, tools_dir, None, cancel);
        }
    }
    Err(crate::tr_format!(
        "下载包中未找到 typst。",
        "typst was not found in the downloaded archive."
    ))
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
    #[cfg(windows)]
    fn interrupted_or_invalid_download_preserves_the_previous_installation() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let dest = dir.join("typst.exe");
        fs::write(&dest, b"old").unwrap();
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        writer
            .start_file(
                "release/typst.exe",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        writer.write_all(b"updated").unwrap();
        let archive = writer.finish().unwrap();
        let digest = sha256_hex(b"updated");
        let cancel = AtomicBool::new(true);
        assert!(install_typst_archive(archive.clone(), dir, &digest, &cancel).is_err());
        cancel.store(false, Ordering::Relaxed);
        assert!(install_typst_archive(archive.clone(), dir, "bad digest", &cancel).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"old");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        let saved = install_typst_archive(archive, dir, &digest, &cancel).unwrap();
        assert_eq!(saved, dest);
        assert_eq!(fs::read(&dest).unwrap(), b"updated");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    #[test]
    fn interrupted_or_empty_typst_entry_does_not_replace_a_working_binary() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join(TYPST_BIN_NAME);
        fs::write(&dest, b"old").unwrap();
        let cancel = AtomicBool::new(true);
        assert!(install_entry(&b"new"[..], tmp.path(), None, &cancel).is_err());
        cancel.store(false, Ordering::Relaxed);
        assert!(install_entry(&b""[..], tmp.path(), None, &cancel).is_err());
        assert!(install_entry(&b"new"[..], tmp.path(), Some("wrong"), &cancel).is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"old");
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn installs_the_unix_executable_from_a_nested_tar_entry() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let mut builder = tar::Builder::new(xz2::write::XzEncoder::new(Vec::new(), 1));
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o755);
        header.set_size(3);
        header.set_cksum();
        builder
            .append_data(&mut header, "release/typst", &b"new"[..])
            .unwrap();
        let bytes = builder.into_inner().unwrap().finish().unwrap();
        let installed =
            install_typst_archive(bytes.as_slice(), tmp.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!(installed, tmp.path().join("typst"));
        assert_eq!(fs::read(&installed).unwrap(), b"new");
        assert_ne!(
            installed.metadata().unwrap().permissions().mode() & 0o100,
            0
        );
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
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
