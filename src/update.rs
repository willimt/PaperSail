use crate::i18n::tr;
mod github;
pub(crate) mod http;
mod signature;
#[cfg(test)]
mod tests;

pub(crate) use github::ManualRelease;

use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use url::Url;

const BLOCK: usize = 256 * 1024;
const MANIFEST_LIMIT: usize = 2 * 1024 * 1024;
struct ReleaseLayout {
    product: &'static str,
    executable: &'static str,
    marker: &'static str,
    store: &'static str,
    feed: &'static str,
}

#[cfg(windows)]
const CURRENT: ReleaseLayout = ReleaseLayout {
    product: "PaperSail",
    executable: "PaperSail.exe",
    marker: "PaperSail.portable",
    store: "PaperSailVersions",
    feed: "https://raw.githubusercontent.com/willimt/PaperSail/updates/papersail.json",
};
#[cfg(not(windows))]
const CURRENT: ReleaseLayout = ReleaseLayout {
    product: "PaperSail",
    executable: "papersail",
    marker: "PaperSail.portable",
    store: "PaperSailVersions",
    feed: "https://raw.githubusercontent.com/willimt/PaperSail/updates/papersail.json",
};
#[cfg(windows)]
const FOLIO: ReleaseLayout = ReleaseLayout {
    product: "FolioFerry",
    executable: "FolioFerry.exe",
    marker: "FolioFerry.portable",
    store: "FolioFerryVersions",
    feed: "https://raw.githubusercontent.com/willimt/PaperSail/updates/folioferry.json",
};
#[cfg(not(windows))]
const FOLIO: ReleaseLayout = ReleaseLayout {
    product: "FolioFerry",
    executable: "folioferry",
    marker: "FolioFerry.portable",
    store: "FolioFerryVersions",
    feed: "https://raw.githubusercontent.com/willimt/PaperSail/updates/folioferry.json",
};
// Existing root launchers validate the original product, filenames and version store.
#[cfg(windows)]
const LEGACY: ReleaseLayout = ReleaseLayout {
    product: "PaperRipple",
    executable: "PaperRipple.exe",
    marker: "PaperRipple.portable",
    store: "PaperRippleVersions",
    feed: "https://raw.githubusercontent.com/willimt/PaperSail/updates/manifest.json",
};
#[cfg(not(windows))]
const LEGACY: ReleaseLayout = ReleaseLayout {
    product: "PaperRipple",
    executable: "paperripple",
    marker: "PaperRipple.portable",
    store: "PaperRippleVersions",
    feed: "https://raw.githubusercontent.com/willimt/PaperSail/updates/manifest.json",
};

pub(crate) const fn current_target() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "macos-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "macos-x64"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-arm64"
    }
    #[cfg(not(any(
        all(
            target_os = "windows",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "macos",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
    )))]
    {
        "unknown"
    }
}

const LAYOUTS: [&ReleaseLayout; 3] = [&CURRENT, &FOLIO, &LEGACY];

fn installed_layout(root: &Path) -> Option<&'static ReleaseLayout> {
    LAYOUTS
        .into_iter()
        .find(|layout| root.join(layout.marker).is_file())
}

pub(crate) fn launcher_at(root: &Path) -> Option<PathBuf> {
    Some(root.join(installed_layout(root)?.executable))
}

pub(crate) fn default_feed() -> &'static str {
    std::env::current_exe()
        .ok()
        .and_then(|exe| installed_layout(install_root(exe.parent()?)))
        .unwrap_or(&CURRENT)
        .feed
}

pub(crate) const fn supports_incremental_updates() -> bool {
    cfg!(windows)
}

pub(crate) fn is_official_feed(feed: &str) -> bool {
    LAYOUTS.iter().any(|layout| layout.feed == feed)
        || matches!(
            feed,
            "https://raw.githubusercontent.com/willimt/PaperRipple/updates/manifest.json"
                | "https://raw.githubusercontent.com/willimt/PaperRipple/updates/folioferry.json"
                | "https://raw.githubusercontent.com/willimt/FolioFerry/updates/folioferry.json"
                | "https://raw.githubusercontent.com/willimt/FolioFerry/updates/manifest.json"
        )
}

#[derive(Clone, Deserialize, Serialize)]
struct ReleaseFile {
    path: String,
    size: u64,
    sha256: String,
    blocks: Vec<String>,
}
#[derive(Clone, Deserialize, Serialize)]
struct Manifest {
    format: u32,
    product: String,
    target: String,
    version: String,
    block_size: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
    files: Vec<ReleaseFile>,
}
#[derive(Clone)]
pub(crate) struct Release {
    source: Url,
    route: Route,
    manifest: Manifest,
    bytes: Vec<u8>,
    fallback_published_at: Option<String>,
    fallback_notes: Option<String>,
}
impl Release {
    pub fn version(&self) -> &str {
        &self.manifest.version
    }

    pub fn source_str(&self) -> &str {
        self.source.as_str()
    }

    pub fn published_at(&self) -> Option<&str> {
        self.manifest
            .published_at
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(self.fallback_published_at.as_deref())
    }

    pub fn notes(&self) -> Option<&str> {
        self.manifest
            .notes
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(self.fallback_notes.as_deref())
            .filter(|s| !s.trim().is_empty())
    }

    pub fn html_url(&self) -> Option<String> {
        if is_official_feed(self.source.as_str()) {
            Some(format!(
                "{}/releases/tag/v{}",
                env!("CARGO_PKG_REPOSITORY"),
                self.manifest.version
            ))
        } else {
            None
        }
    }
}

#[derive(Clone)]
pub(crate) enum AvailableUpdate {
    Incremental(Release),
    Manual(ManualRelease),
}

impl AvailableUpdate {
    pub fn version(&self) -> &str {
        match self {
            Self::Incremental(rel) => rel.version(),
            Self::Manual(man) => &man.version,
        }
    }

    pub fn published_at(&self) -> Option<&str> {
        match self {
            Self::Incremental(rel) => rel.published_at(),
            Self::Manual(man) => man.published_at.as_deref(),
        }
    }

    pub fn notes(&self) -> Option<&str> {
        match self {
            Self::Incremental(rel) => rel.notes(),
            Self::Manual(man) => (!man.notes.trim().is_empty()).then_some(man.notes.as_str()),
        }
    }

    pub fn html_url(&self) -> Option<String> {
        match self {
            Self::Incremental(rel) => rel.html_url(),
            Self::Manual(man) => Some(man.html_url.clone()),
        }
    }

    pub fn asset_size(&self) -> Option<u64> {
        match self {
            Self::Incremental(_) => None,
            Self::Manual(man) => man.asset_size,
        }
    }

    pub fn is_incremental(&self) -> bool {
        matches!(self, Self::Incremental(_))
    }
}

fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn file_hash(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut digest = Sha256::new();
    std::io::copy(&mut file, &mut digest).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", digest.finalize()))
}

pub fn feed_url(input: &str) -> Result<Url, String> {
    let url = Url::parse(input.trim()).map_err(|_| tr("请输入完整的 HTTPS 清单地址"))?;
    let loopback = url
        .host_str()
        .is_some_and(|s| matches!(s, "localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(tr("更新源须使用 HTTPS，本机回环地址也可使用 HTTP。").into());
    }
    Ok(url)
}
fn allowed_runtime_asset(path: &str) -> bool {
    if matches!(
        path,
        "dictionaries/sumatra-text-v1.pack.gz" | "tools/mermaid.min.js.gz"
    ) {
        return true;
    }
    #[cfg(windows)]
    {
        matches!(path, "pdfium.dll" | "vcruntime140.dll")
    }
    #[cfg(target_os = "macos")]
    {
        path == "libpdfium.dylib"
    }
    #[cfg(target_os = "linux")]
    {
        path == "libpdfium.so"
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        false
    }
}

fn missing_required_files(layout: &ReleaseLayout, seen: &HashSet<String>) -> bool {
    #[cfg(windows)]
    let required = [
        layout.executable,
        "pdfium.dll",
        "vcruntime140.dll",
        layout.marker,
    ];
    #[cfg(target_os = "macos")]
    let required = [layout.executable, "libpdfium.dylib", layout.marker];
    #[cfg(target_os = "linux")]
    let required = [layout.executable, "libpdfium.so", layout.marker];
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let required = [layout.executable, layout.marker];

    !required
        .iter()
        .all(|s| seen.contains(&s.to_ascii_lowercase()))
}

fn allowed_path(path: &str, layout: &ReleaseLayout) -> bool {
    if path == layout.executable || path == layout.marker || allowed_runtime_asset(path) {
        return true;
    }
    path.starts_with("licenses/")
        && path.len() < 240
        && path.split('/').all(|part| {
            let name = part.split('.').next().unwrap_or("").to_ascii_uppercase();
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with('.')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                && !matches!(name.as_str(), "CON" | "NUL" | "PRN" | "AUX")
                && !(name.len() == 4
                    && (name.starts_with("COM") || name.starts_with("LPT"))
                    && name.as_bytes()[3].is_ascii_digit())
        })
}
fn parse(bytes: &[u8]) -> Result<Manifest, String> {
    let mut m: Manifest = serde_json::from_slice(bytes).map_err(|e| {
        crate::tr_format!(
            "无法读取更新清单：{e}",
            "Could not read the update manifest: {e}"
        )
    })?;
    m.published_at = github::normalize_published_date(m.published_at.as_deref());
    m.notes = m.notes.as_deref().and_then(|raw| {
        let clean = github::sanitize_release_notes(raw);
        (!clean.is_empty()).then_some(clean)
    });
    let layout = LAYOUTS
        .into_iter()
        .find(|l| l.product == m.product)
        .ok_or(tr("更新清单与此版本不兼容"))?;
    if !matches!(m.format, 1 | 2)
        || m.target != current_target()
        || m.block_size != BLOCK
        || m.files.len() > 2048
    {
        return Err(tr("更新清单与此版本不兼容").into());
    }
    Version::parse(&m.version).map_err(|_| tr("版本号无效"))?;
    let mut seen = HashSet::new();
    let mut total = 0u64;
    for f in &m.files {
        total = total.checked_add(f.size).ok_or(tr("发布文件过大"))?;
        if total > 1024 * 1024 * 1024
            || !allowed_path(&f.path, layout)
            || !seen.insert(f.path.to_ascii_lowercase())
            || !valid_hash(&f.sha256)
            || f.blocks.len() as u64 != f.size.div_ceil(BLOCK as u64)
            || !f.blocks.iter().all(|b| valid_hash(b))
        {
            return Err(tr("更新文件路径、大小或校验信息无效").into());
        }
    }
    if missing_required_files(layout, &seen) {
        return Err(tr("更新缺少必需文件").into());
    }
    Ok(m)
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    System,
    Direct,
}

#[derive(Debug)]
pub(crate) struct CheckError {
    message: String,
    retry_direct: bool,
    http_status: Option<u32>,
}

impl CheckError {
    pub(crate) fn can_retry_direct(&self) -> bool {
        self.retry_direct
    }
}

impl std::fmt::Display for CheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for CheckError {
    fn from(message: String) -> Self {
        Self {
            message,
            retry_direct: false,
            http_status: None,
        }
    }
}

impl From<CheckError> for String {
    fn from(error: CheckError) -> Self {
        error.message
    }
}

pub(crate) fn check_available(
    feed: &str,
    current: &str,
    route: Route,
) -> Result<Option<AvailableUpdate>, CheckError> {
    let source = feed_url(feed)?;
    if !supports_incremental_updates() && is_official_feed(source.as_str()) {
        return github::check_latest_release(current, route)
            .map(|opt| opt.map(AvailableUpdate::Manual));
    }
    let Some(mut release) = check_with_route(feed, current, route)? else {
        return Ok(None);
    };
    if is_official_feed(release.source_str())
        && (release.notes().is_none() || release.published_at().is_none())
        && let Some((published_at, notes)) =
            github::fetch_release_notes_best_effort(release.version(), route)
    {
        if release.published_at().is_none() {
            release.fallback_published_at = published_at;
        }
        if release.notes().is_none() && !notes.is_empty() {
            release.fallback_notes = Some(notes);
        }
    }
    Ok(Some(AvailableUpdate::Incremental(release)))
}

pub(crate) fn check_with_route(
    feed: &str,
    current: &str,
    route: Route,
) -> Result<Option<Release>, CheckError> {
    let source = feed_url(feed)?;
    let official = is_official_feed(source.as_str());
    if route == Route::Direct && !official {
        return Err(tr("仅官方更新源支持直连重试。").to_owned().into());
    }
    let expected_product = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(installed_layout(install_root(exe.parent()?))?.product));
    http::Client::new(&source, route)
        .and_then(|client| {
            read_release_for_product(
                source,
                current,
                route,
                signature::configured_public_key(),
                expected_product,
                |url| client.get(url, MANIFEST_LIMIT),
            )
        })
        .map_err(|mut error| {
            error.retry_direct &= official && route == Route::System;
            error
        })
}

#[cfg(test)]
fn read_release(
    source: Url,
    current: &str,
    route: Route,
    get: impl Fn(&Url) -> Result<Vec<u8>, CheckError>,
) -> Result<Option<Release>, CheckError> {
    read_release_with_key(
        source,
        current,
        route,
        signature::configured_public_key(),
        get,
    )
}

fn verify_signed_bytes(
    manifest_url: &Url,
    manifest_bytes: &[u8],
    public_key: Option<&str>,
    get: &impl Fn(&Url) -> Result<Vec<u8>, CheckError>,
) -> Result<(), CheckError> {
    let Some(key) = public_key else {
        return Ok(());
    };
    signature::validate_public_key(key).map_err(CheckError::from)?;
    let mut sig_url = manifest_url.clone();
    sig_url.set_path(&format!("{}.sig", manifest_url.path()));
    let sig_bytes = get(&sig_url)?;
    if sig_bytes.len() > 512 {
        return Err(tr("更新签名格式无效").to_owned().into());
    }
    signature::verify_manifest(manifest_bytes, &sig_bytes, key).map_err(CheckError::from)
}

#[cfg_attr(not(test), allow(dead_code))]
fn read_release_with_key(
    source: Url,
    current: &str,
    route: Route,
    public_key: Option<&str>,
    get: impl Fn(&Url) -> Result<Vec<u8>, CheckError>,
) -> Result<Option<Release>, CheckError> {
    read_release_for_product(source, current, route, public_key, None, get)
}

fn read_release_for_product(
    source: Url,
    current: &str,
    route: Route,
    public_key: Option<&str>,
    expected_product: Option<&str>,
    get: impl Fn(&Url) -> Result<Vec<u8>, CheckError>,
) -> Result<Option<Release>, CheckError> {
    let current = Version::parse(current).map_err(|e| e.to_string())?;
    let bytes = match get(&source) {
        Ok(bytes) => bytes,
        // Before the first PaperSail release the published feed still uses the
        // previous filename. It can confirm the version, but its payload names
        // belong to the old launcher and must never be offered for installation.
        Err(error) if error.http_status == Some(404) && source.as_str() == CURRENT.feed => {
            let folio_url = feed_url(FOLIO.feed)?;
            let folio_bytes = get(&folio_url)?;
            verify_signed_bytes(&folio_url, &folio_bytes, public_key, &get)?;
            let previous = parse(&folio_bytes)?;
            if previous.product == FOLIO.product
                && Version::parse(&previous.version).unwrap() <= current
            {
                return Ok(None);
            }
            return Err(error);
        }
        Err(error) => return Err(error),
    };
    verify_signed_bytes(&source, &bytes, public_key, &get)?;
    let manifest = parse(&bytes)?;
    if let Some(expected) = expected_product
        && manifest.product != expected
    {
        return Err(tr("更新清单与此版本不兼容").to_owned().into());
    }
    if Version::parse(&manifest.version).unwrap() <= current {
        return Ok(None);
    }
    Ok(Some(Release {
        source,
        route,
        manifest,
        bytes,
        fallback_published_at: None,
        fallback_notes: None,
    }))
}

pub(crate) fn install_root(binary_dir: &Path) -> &Path {
    if binary_dir
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(valid_hash)
        && let Some(store) = binary_dir.parent()
        && let Some(root) = store.parent()
        && LAYOUTS.into_iter().any(|layout| {
            store.file_name().is_some_and(|s| s == layout.store)
                && root.join(layout.marker).is_file()
        })
    {
        return root;
    }
    binary_dir
}

fn read_block_into(
    file: &mut File,
    offset: u64,
    length: usize,
    out: &mut Vec<u8>,
) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(offset))?;
    out.resize(length, 0);
    file.read_exact(out)
}

fn verify(dir: &Path, m: &Manifest) -> Result<(), String> {
    for f in &m.files {
        let p = dir.join(&f.path);
        if fs::metadata(&p).map_err(|e| e.to_string())?.len() != f.size
            || file_hash(&p)? != f.sha256
        {
            return Err(crate::tr_format!(
                "文件校验失败：{}",
                "File verification failed: {}",
                f.path
            ));
        }
    }
    Ok(())
}

// Publish only a fully reconstructed release. Keep any damaged directory
// in place until staging succeeds, and restore it if the final rename fails.
fn publish_rebuilt(stage: &Path, destination: &Path) -> Result<(), String> {
    if !destination.try_exists().map_err(|e| e.to_string())? {
        return fs::rename(stage, destination).map_err(|e| e.to_string());
    }
    let backup = tempfile::tempdir_in(destination.parent().unwrap()).map_err(|e| e.to_string())?;
    let old = backup.path().join("previous");
    fs::rename(destination, &old).map_err(|e| {
        crate::tr_format!(
            "无法替换损坏的更新目录：{e}",
            "Could not replace the damaged update folder: {e}"
        )
    })?;
    if let Err(error) = fs::rename(stage, destination) {
        if let Err(restore) = fs::rename(&old, destination) {
            return Err(crate::tr_format!(
                "更新目录修复失败：{error}；还原失败：{restore}。旧目录保存在 {}",
                "Could not repair the update folder: {error}. Restore also failed: {restore}. The previous folder is at {}",
                backup.keep().display()
            ));
        }
        return Err(crate::tr_format!(
            "更新目录修复失败：{error}",
            "Could not repair the update folder: {error}"
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InstallProgress {
    pub completed_blocks: usize,
    pub total_blocks: usize,
    pub downloaded_bytes: u64,
}

#[derive(Deserialize, Serialize)]
struct VerifiedFile {
    path: String,
    size: u64,
    mtime_secs: u64,
    mtime_nanos: u32,
}

#[derive(Deserialize, Serialize)]
struct VerificationStamp {
    revision: String,
    files: Vec<VerifiedFile>,
}

fn file_mtime(path: &Path, expected_size: u64) -> Option<(u64, u32)> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() != expected_size {
        return None;
    }
    let duration = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((duration.as_secs(), duration.subsec_nanos()))
}

fn write_verification_stamp(dir: &Path, revision: &str, m: &Manifest) -> Result<(), String> {
    let mut files = Vec::with_capacity(m.files.len());
    for f in &m.files {
        let (mtime_secs, mtime_nanos) =
            file_mtime(&dir.join(&f.path), f.size).ok_or_else(|| {
                crate::tr_format!("文件校验失败：{}", "File verification failed: {}", f.path)
            })?;
        files.push(VerifiedFile {
            path: f.path.clone(),
            size: f.size,
            mtime_secs,
            mtime_nanos,
        });
    }
    let bytes = serde_json::to_vec(&VerificationStamp {
        revision: revision.to_owned(),
        files,
    })
    .map_err(|e| e.to_string())?;
    crate::preferences::write_atomic(&dir.join(".verified"), &bytes).map_err(|e| e.to_string())
}

fn fast_verify(dir: &Path, revision: &str, m: &Manifest) -> bool {
    let Ok(bytes) = fs::read(dir.join(".verified")) else {
        return false;
    };
    let Ok(stamp) = serde_json::from_slice::<VerificationStamp>(&bytes) else {
        return false;
    };
    stamp.revision == revision
        && stamp.files.len() == m.files.len()
        && m.files.iter().zip(&stamp.files).all(|(f, s)| {
            f.path == s.path
                && f.size == s.size
                && file_mtime(&dir.join(&f.path), f.size) == Some((s.mtime_secs, s.mtime_nanos))
        })
}

fn verify_for_launch(dir: &Path, revision: &str, m: &Manifest) -> Result<(), String> {
    if fast_verify(dir, revision, m) {
        return Ok(());
    }
    verify(dir, m)?;
    let _ = write_verification_stamp(dir, revision, m);
    Ok(())
}

/// Prepare a complete immutable version alongside the running program. Only the
/// final pointer swap affects the next launch. PDF and profile files are outside this store.
#[cfg(test)]
pub fn install(release: Release, running: &Path) -> Result<(String, u64), String> {
    install_with_progress(release, running, &AtomicBool::new(false), |_| {})
}

pub(crate) fn install_with_progress(
    release: Release,
    running: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(InstallProgress),
) -> Result<(String, u64), String> {
    const MAX_WORKERS: usize = 4;
    let root = install_root(running);
    let layout = installed_layout(root).ok_or(tr("请从应用目录运行更新。"))?;
    if release.manifest.product != layout.product {
        return Err(tr("更新清单与此版本不兼容").into());
    }
    let store = root.join(layout.store);
    fs::create_dir_all(&store).map_err(|e| {
        crate::tr_format!(
            "无法写入应用目录：{e}",
            "Could not write to the application folder: {e}"
        )
    })?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(store.join("install.lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|_| tr("另一个窗口正在准备更新"))?;
    // A second process can check an older feed while a newer release is staged.
    if let Ok((path, active)) = active_version(root)
        && Version::parse(&active.version).unwrap() > Version::parse(release.version()).unwrap()
    {
        verify(&path, &active)?;
        return Ok((active.version, 0));
    }
    let revision = hash(&release.bytes);
    let version_dir = store.join(&revision);
    let mut downloaded = 0u64;
    if !version_dir.is_dir() || verify(&version_dir, &release.manifest).is_err() {
        let stage = tempfile::tempdir_in(&store).map_err(|e| e.to_string())?;
        let needed: HashSet<&str> = release
            .manifest
            .files
            .iter()
            .flat_map(|f| f.blocks.iter().map(String::as_str))
            .collect();
        let mut local = HashMap::<String, (PathBuf, u64, usize)>::new();
        let mut buf = vec![0; BLOCK];
        let sources = std::iter::once(running).chain(
            (version_dir.is_dir() && version_dir != running).then_some(version_dir.as_path()),
        );
        for path in sources.flat_map(|dir| {
            release
                .manifest
                .files
                .iter()
                .map(move |f| dir.join(&f.path))
        }) {
            if cancel.load(Ordering::Relaxed) {
                return Err(tr("已取消安装增量更新").into());
            }
            let Ok(mut source) = File::open(&path) else {
                continue;
            };
            let Ok(metadata) = source.metadata() else {
                continue;
            };
            let len = metadata.len();
            if len > 1024 * 1024 * 1024 {
                continue;
            }
            let mut offset = 0;
            while offset < len {
                if cancel.load(Ordering::Relaxed) {
                    return Err(tr("已取消安装增量更新").into());
                }
                let n = (len - offset).min(BLOCK as u64) as usize;
                if source.read_exact(&mut buf[..n]).is_err() {
                    break;
                }
                let key = hash(&buf[..n]);
                if needed.contains(key.as_str()) {
                    local
                        .entry(key)
                        .or_insert_with(|| (path.clone(), offset, n));
                }
                offset += n as u64;
            }
        }

        let mut missing_lengths = HashMap::<String, usize>::new();
        let mut missing = Vec::<(String, usize)>::new();
        for f in &release.manifest.files {
            for (i, key) in f.blocks.iter().enumerate() {
                let offset = (i * BLOCK) as u64;
                let len = (f.size - offset).min(BLOCK as u64) as usize;
                if local.get(key).is_some_and(|(_, _, n)| *n == len) {
                    continue;
                }
                if let Some(&prev_len) = missing_lengths.get(key) {
                    if prev_len != len {
                        return Err(tr("更新文件路径、大小或校验信息无效").into());
                    }
                    continue;
                }
                missing_lengths.insert(key.clone(), len);
                missing.push((key.clone(), len));
            }
        }

        let block_dir = stage.path().join(".blocks");
        if !missing.is_empty() {
            fs::create_dir_all(&block_dir).map_err(|e| e.to_string())?;
            let total_blocks = missing.len();
            on_progress(InstallProgress {
                completed_blocks: 0,
                total_blocks,
                downloaded_bytes: 0,
            });
            let queue = Mutex::new(VecDeque::from(missing));
            let compressed = release.manifest.format == 2;
            let workers = MAX_WORKERS.min(total_blocks);
            let completed = AtomicUsize::new(0);
            let total_wire = AtomicU64::new(0);
            let worker_failed = Mutex::new(None::<String>);
            let aborted = AtomicBool::new(false);
            let (prog_tx, prog_rx) = mpsc::channel::<u64>();
            std::thread::scope(|scope| {
                for _ in 0..workers {
                    let queue = &queue;
                    let release_source = &release.source;
                    let route = release.route;
                    let block_dir = &block_dir;
                    let prog_tx = prog_tx.clone();
                    let worker_cancel = cancel;
                    let aborted = &aborted;
                    let worker_failed = &worker_failed;
                    scope.spawn(move || {
                        let run = || -> Result<(), String> {
                            let client = http::Client::new(release_source, route)
                                .map_err(|e| e.to_string())?;
                            loop {
                                if worker_cancel.load(Ordering::Relaxed)
                                    || aborted.load(Ordering::Relaxed)
                                {
                                    return Ok(());
                                }
                                let next = { queue.lock().unwrap().pop_front() };
                                let Some((key, len)) = next else {
                                    return Ok(());
                                };
                                let extension = if compressed { ".gz" } else { "" };
                                let url = release_source
                                    .join(&format!("blocks/{key}{extension}"))
                                    .map_err(|e| e.to_string())?;
                                let (wire_len, b) = download_block_with_retry(
                                    &client,
                                    &url,
                                    &key,
                                    len,
                                    compressed,
                                    worker_cancel,
                                    aborted,
                                )?;
                                fs::write(block_dir.join(&key), &b).map_err(|e| e.to_string())?;
                                let _ = prog_tx.send(wire_len);
                            }
                        };
                        if let Err(err) = run() {
                            aborted.store(true, Ordering::Relaxed);
                            let mut slot = worker_failed.lock().unwrap();
                            if slot.is_none() {
                                *slot = Some(err);
                            }
                        }
                    });
                }
                drop(prog_tx);
                for wire_len in prog_rx {
                    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    let bytes = total_wire.fetch_add(wire_len, Ordering::Relaxed) + wire_len;
                    on_progress(InstallProgress {
                        completed_blocks: done,
                        total_blocks,
                        downloaded_bytes: bytes,
                    });
                }
            });
            if cancel.load(Ordering::Relaxed) {
                return Err(tr("已取消安装增量更新").into());
            }
            if let Some(err) = worker_failed.into_inner().unwrap() {
                return Err(err);
            }
            downloaded = total_wire.load(Ordering::Relaxed);
        }

        // Re-check explicitly by running a tight loop if any missing block wasn't written:
        let mut open_sources = HashMap::<PathBuf, File>::new();
        let mut scratch = Vec::with_capacity(BLOCK);
        for f in &release.manifest.files {
            if cancel.load(Ordering::Relaxed) {
                return Err(tr("已取消安装增量更新").into());
            }
            let dest = stage.path().join(&f.path);
            fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
            let mut out = File::create(&dest).map_err(|e| e.to_string())?;
            let mut digest = Sha256::new();
            for (i, key) in f.blocks.iter().enumerate() {
                let offset = (i * BLOCK) as u64;
                let len = (f.size - offset).min(BLOCK as u64) as usize;
                let reused_local = local
                    .get(key)
                    .filter(|(_, _, n)| *n == len)
                    .and_then(|(p, pos, n)| {
                        let file = match open_sources.entry(p.clone()) {
                            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                            std::collections::hash_map::Entry::Vacant(e) => {
                                e.insert(File::open(p).ok()?)
                            }
                        };
                        read_block_into(file, *pos, *n, &mut scratch).ok()
                    })
                    .is_some_and(|()| hash(&scratch) == *key);
                if !reused_local {
                    // Blocks in private `stage/.blocks/` were already hash-verified when written;
                    // the final per-file SHA-256 check below validates full assembled contents.
                    let cached_path = block_dir.join(key);
                    scratch.clear();
                    File::open(&cached_path)
                        .and_then(|mut file| file.read_to_end(&mut scratch))
                        .map_err(|_| tr("更新分块下载失败，请检查网络后重试。").to_owned())?;
                    if scratch.len() != len {
                        return Err(tr("更新分块校验失败，请稍后重试。").into());
                    }
                }
                digest.update(&scratch);
                out.write_all(&scratch).map_err(|e| e.to_string())?;
                if !local.contains_key(key) {
                    local.insert(key.clone(), (dest.clone(), offset, len));
                }
            }
            if format!("{:x}", digest.finalize()) != f.sha256 {
                return Err(crate::tr_format!(
                    "文件摘要不匹配：{}",
                    "File checksum mismatch: {}",
                    f.path
                ));
            }
            if !f.path.starts_with("licenses/") {
                out.sync_all().map_err(|e| e.to_string())?;
            }
            #[cfg(unix)]
            if f.path == layout.executable
                || matches!(f.path.as_str(), "libpdfium.dylib" | "libpdfium.so")
            {
                use std::os::unix::fs::PermissionsExt;
                let mut perms = out.metadata().map_err(|e| e.to_string())?.permissions();
                perms.set_mode(0o755);
                out.set_permissions(perms).map_err(|e| e.to_string())?;
            }
        }
        drop(open_sources);
        if block_dir.exists() {
            let _ = fs::remove_dir_all(&block_dir);
        }
        crate::preferences::write_atomic(&stage.path().join("release.json"), &release.bytes)
            .map_err(|e| e.to_string())?;
        write_verification_stamp(stage.path(), &revision, &release.manifest)?;
        publish_rebuilt(stage.path(), &version_dir)?;
    } else {
        if file_hash(&version_dir.join("release.json")).as_deref() != Ok(revision.as_str()) {
            // The payload already matches. Restore missing or damaged metadata
            // without replacing binaries that might be in use.
            crate::preferences::write_atomic(&version_dir.join("release.json"), &release.bytes)
                .map_err(|e| e.to_string())?;
        }
        if !fast_verify(&version_dir, &revision, &release.manifest) {
            let _ = write_verification_stamp(&version_dir, &revision, &release.manifest);
        }
    }
    let previous_active = fs::read_to_string(store.join("active"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| valid_hash(s));
    let failed = load_failed_revisions(&store);
    let existing_health = load_launch_health(&store);
    let running_rev = running
        .parent()
        .is_some_and(|p| p == store)
        .then(|| {
            running
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| valid_hash(s))
                .map(str::to_owned)
        })
        .flatten();
    let rollback_revision = previous_active
        .filter(|prev| {
            prev != &revision
                && !failed.contains(prev)
                && existing_health
                    .as_ref()
                    .is_none_or(|h| !(h.revision == *prev && h.attempts > 0))
        })
        .or_else(|| running_rev.filter(|run| run != &revision && !failed.contains(run)));
    remove_failed_revision(&store, &revision);
    let _ = fs::remove_file(store.join(ROLLBACK_NOTICE_FILE));
    let health = LaunchHealth {
        revision: revision.clone(),
        version: release.manifest.version.clone(),
        attempts: 0,
        last_pid: None,
        last_pid_created: None,
        rollback_revision,
    };
    if let Ok(bytes) = serde_json::to_vec(&health) {
        let _ = crate::preferences::write_atomic(&store.join(LAUNCH_HEALTH_FILE), &bytes);
    }
    crate::preferences::write_atomic(&store.join("active"), revision.as_bytes())
        .map_err(|e| e.to_string())?;
    drop(lock);
    prune_old_versions(root, running);
    Ok((release.manifest.version, downloaded))
}

pub(crate) fn prune_old_versions(root: &Path, running: &Path) {
    const KEEP_EXTRA_ROLLBACK: usize = 1;
    let Some(layout) = installed_layout(root) else {
        return;
    };
    let store = root.join(layout.store);
    if !store.is_dir() {
        return;
    }
    let Ok(lock) = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(store.join("install.lock"))
    else {
        return;
    };
    if lock.try_lock().is_err() {
        return;
    }
    let active_name = fs::read_to_string(store.join("active"))
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| valid_hash(s));
    let rollback_name = load_launch_health(&store)
        .and_then(|h| h.rollback_revision)
        .filter(|s| valid_hash(s));
    let running_name = running
        .parent()
        .is_some_and(|p| p == store)
        .then(|| {
            running
                .file_name()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        })
        .flatten();
    let Ok(entries) = fs::read_dir(&store) else {
        return;
    };
    let mut extras: Vec<(SystemTime, PathBuf)> = Vec::new();
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if valid_hash(&name) {
            if active_name.as_deref() == Some(name.as_str())
                || rollback_name.as_deref() == Some(name.as_str())
                || running_name.as_deref() == Some(name.as_str())
            {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(UNIX_EPOCH);
            extras.push((modified, path));
        } else if name.starts_with(".tmp")
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age > Duration::from_secs(3600))
        {
            let _ = fs::remove_dir_all(path);
        }
    }
    let pinned_extras = usize::from(rollback_name.is_some() && rollback_name != active_name)
        + usize::from(
            running_name.is_some() && running_name != active_name && running_name != rollback_name,
        );
    extras.sort_by_key(|item| std::cmp::Reverse(item.0));
    for (_, old_dir) in extras
        .into_iter()
        .skip(KEEP_EXTRA_ROLLBACK.saturating_sub(pinned_extras))
    {
        let _ = fs::remove_dir_all(old_dir);
    }
}

fn download_block_with_retry(
    client: &http::Client,
    url: &Url,
    key: &str,
    len: usize,
    compressed: bool,
    cancel: &AtomicBool,
    aborted: &AtomicBool,
) -> Result<(u64, Vec<u8>), String> {
    const MAX_ATTEMPTS: usize = 3;
    let mut last_err = String::new();
    for attempt in 0..MAX_ATTEMPTS {
        if cancel.load(Ordering::Relaxed) || aborted.load(Ordering::Relaxed) {
            return Err(tr("已取消安装增量更新").into());
        }
        match client.get(url, if compressed { len + 1024 } else { len }) {
            Ok(wire) => {
                let wire_len = wire.len() as u64;
                let decompressed = if compressed {
                    let mut bytes = Vec::with_capacity(len);
                    match flate2::read::GzDecoder::new(wire.as_slice())
                        .take(len as u64 + 1)
                        .read_to_end(&mut bytes)
                    {
                        Ok(_) => Ok(bytes),
                        Err(e) => Err(crate::tr_format!(
                            "更新分块解压失败：{e}",
                            "Could not decompress an update block: {e}"
                        )),
                    }
                } else {
                    Ok(wire)
                };
                match decompressed {
                    Ok(b) if b.len() == len && hash(&b) == key => return Ok((wire_len, b)),
                    Ok(_) => last_err = tr("更新分块校验失败，请稍后重试。").into(),
                    Err(e) => last_err = e,
                }
            }
            Err(e) => {
                let status = e.http_status;
                last_err = e.to_string();
                if status == Some(404) {
                    break;
                }
            }
        }
        if attempt + 1 < MAX_ATTEMPTS
            && !cancel.load(Ordering::Relaxed)
            && !aborted.load(Ordering::Relaxed)
        {
            std::thread::sleep(Duration::from_millis(150 * (attempt as u64 + 1)));
        }
    }
    Err(last_err)
}

fn active_version(root: &Path) -> Result<(PathBuf, Manifest), String> {
    let layout = installed_layout(root).ok_or(tr("请从应用目录运行更新。"))?;
    let store = root.join(layout.store);
    let read_limited = |path, limit: usize| -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes))
            .map_err(|e| e.to_string())?;
        if bytes.len() > limit {
            return Err(tr("无效的更新记录").into());
        }
        Ok(bytes)
    };
    let rev = String::from_utf8(read_limited(store.join("active"), 64)?)
        .map_err(|_| tr("无效的更新记录").to_owned())?;
    if !valid_hash(&rev) {
        return Err(tr("无效的更新记录").into());
    }
    let path = store.join(&rev);
    let bytes = read_limited(path.join("release.json"), MANIFEST_LIMIT)?;
    if hash(&bytes) != rev {
        return Err(tr("本地更新清单校验失败").into());
    }
    let manifest = parse(&bytes)?;
    if manifest.product != layout.product {
        return Err(tr("更新清单与此版本不兼容").into());
    }
    Ok((path, manifest))
}

const RESTART_WAIT_PID_ENV: &str = "PAPERSAIL_RESTART_WAIT_PID";
const LAUNCH_HEALTH_FILE: &str = "launch-health.json";
const FAILED_REVISIONS_FILE: &str = "failed-revisions.json";
const ROLLBACK_NOTICE_FILE: &str = "rollback-notice.json";
const MAX_UNCONFIRMED_ATTEMPTS: u32 = 2;
const MAX_FAILED_REVISIONS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LaunchHealth {
    revision: String,
    version: String,
    attempts: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_pid_created: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rollback_revision: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RollbackNotice {
    pub failed_version: String,
    pub rolled_back_to: Option<String>,
}

fn load_launch_health(store: &Path) -> Option<LaunchHealth> {
    let bytes = fs::read(store.join(LAUNCH_HEALTH_FILE)).ok()?;
    let health: LaunchHealth = serde_json::from_slice(&bytes).ok()?;
    valid_hash(&health.revision).then_some(health)
}

fn load_failed_revisions(store: &Path) -> HashSet<String> {
    let Ok(bytes) = fs::read(store.join(FAILED_REVISIONS_FILE)) else {
        return HashSet::new();
    };
    serde_json::from_slice::<Vec<String>>(&bytes)
        .unwrap_or_default()
        .into_iter()
        .filter(|s| valid_hash(s))
        .collect()
}

fn save_failed_revisions(store: &Path, items: Vec<String>) {
    if let Ok(bytes) = serde_json::to_vec(&items) {
        let _ = crate::preferences::write_atomic(&store.join(FAILED_REVISIONS_FILE), &bytes);
    }
}

fn record_failed_revision(store: &Path, rev: &str) {
    if !valid_hash(rev) {
        return;
    }
    let mut items: Vec<String> = fs::read(store.join(FAILED_REVISIONS_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|s| valid_hash(s) && s != rev)
        .collect();
    items.push(rev.to_owned());
    if items.len() > MAX_FAILED_REVISIONS {
        let drop_count = items.len() - MAX_FAILED_REVISIONS;
        items.drain(0..drop_count);
    }
    save_failed_revisions(store, items);
}

fn remove_failed_revision(store: &Path, rev: &str) {
    let Ok(bytes) = fs::read(store.join(FAILED_REVISIONS_FILE)) else {
        return;
    };
    let Ok(mut items) = serde_json::from_slice::<Vec<String>>(&bytes) else {
        return;
    };
    let before = items.len();
    items.retain(|s| s != rev);
    if items.len() != before {
        if items.is_empty() {
            let _ = fs::remove_file(store.join(FAILED_REVISIONS_FILE));
        } else {
            save_failed_revisions(store, items);
        }
    }
}

fn lock_health_file(store: &Path) -> Option<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(store.join("health.lock"))
        .ok()?;
    file.try_lock().ok()?;
    Some(file)
}

fn versioned_revision_for_exe(exe: &Path, root: &Path, layout: &ReleaseLayout) -> Option<String> {
    let parent = exe.parent()?;
    let store = root.join(layout.store);
    if parent.parent() != Some(store.as_path()) {
        return None;
    }
    parent
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| valid_hash(s))
        .map(str::to_owned)
}

fn read_verified_manifest_for_revision(
    root: &Path,
    layout: &ReleaseLayout,
    rev: &str,
) -> Option<Manifest> {
    if !valid_hash(rev) {
        return None;
    }
    let dir = root.join(layout.store).join(rev);
    let bytes = fs::read(dir.join("release.json")).ok()?;
    if bytes.len() > MANIFEST_LIMIT || hash(&bytes) != rev {
        return None;
    }
    let manifest = parse(&bytes).ok()?;
    if manifest.product != layout.product {
        return None;
    }
    verify_for_launch(&dir, rev, &manifest).ok()?;
    Some(manifest)
}

/// Evaluates whether a newly activated revision has exceeded its crash budget.
/// Returns `true` to continue launching `rev`, or `false` if it was rolled back.
fn evaluate_launch_health(
    root: &Path,
    rev: &str,
    is_alive: impl Fn(u32, Option<u64>) -> bool,
) -> bool {
    let Some(layout) = installed_layout(root) else {
        return true;
    };
    let store = root.join(layout.store);
    let Some(_guard) = lock_health_file(&store) else {
        return true;
    };
    let Some(health) = load_launch_health(&store) else {
        return true;
    };
    if health.revision != rev {
        return true;
    }
    if health
        .last_pid
        .is_some_and(|pid| is_alive(pid, health.last_pid_created))
    {
        return true;
    }
    if health.attempts < MAX_UNCONFIRMED_ATTEMPTS {
        return true;
    }
    record_failed_revision(&store, rev);
    let rolled_back_to = health.rollback_revision.as_deref().and_then(|prev| {
        let prev_manifest = read_verified_manifest_for_revision(root, layout, prev)?;
        crate::preferences::write_atomic(&store.join("active"), prev.as_bytes()).ok()?;
        Some(prev_manifest.version)
    });
    if rolled_back_to.is_none() {
        let _ = fs::remove_file(store.join("active"));
    }
    let notice = RollbackNotice {
        failed_version: health.version,
        rolled_back_to,
    };
    if let Ok(bytes) = serde_json::to_vec(&notice) {
        let _ = crate::preferences::write_atomic(&store.join(ROLLBACK_NOTICE_FILE), &bytes);
    }
    let _ = fs::remove_file(store.join(LAUNCH_HEALTH_FILE));
    false
}

fn record_launch_attempt(
    root: &Path,
    rev: &str,
    pid: u32,
    created: Option<u64>,
    is_alive: impl Fn(u32, Option<u64>) -> bool,
) {
    let Some(layout) = installed_layout(root) else {
        return;
    };
    let store = root.join(layout.store);
    let Some(_guard) = lock_health_file(&store) else {
        return;
    };
    let Some(mut health) = load_launch_health(&store) else {
        return;
    };
    if health.revision != rev {
        return;
    }
    if health
        .last_pid
        .is_some_and(|prev_pid| prev_pid != pid && is_alive(prev_pid, health.last_pid_created))
    {
        return;
    }
    health.attempts = health.attempts.saturating_add(1);
    health.last_pid = Some(pid);
    health.last_pid_created = created;
    if let Ok(bytes) = serde_json::to_vec(&health) {
        let _ = crate::preferences::write_atomic(&store.join(LAUNCH_HEALTH_FILE), &bytes);
    }
}

pub(crate) fn confirm_startup_healthy_at(running_dir: &Path) {
    let root = install_root(running_dir);
    let Some(layout) = installed_layout(root) else {
        return;
    };
    let store = root.join(layout.store);
    let Some(_guard) = lock_health_file(&store) else {
        return;
    };
    let Some(health) = load_launch_health(&store) else {
        return;
    };
    let running_rev = running_dir
        .parent()
        .is_some_and(|p| p == store)
        .then(|| {
            running_dir
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| valid_hash(s))
        })
        .flatten();
    if running_rev == Some(health.revision.as_str()) {
        let _ = fs::remove_file(store.join(LAUNCH_HEALTH_FILE));
    }
}

pub(crate) fn confirm_startup_healthy() {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        confirm_startup_healthy_at(dir);
    }
}

pub(crate) fn take_rollback_notice_at(running_dir: &Path) -> Option<RollbackNotice> {
    let root = install_root(running_dir);
    let layout = installed_layout(root)?;
    let path = root.join(layout.store).join(ROLLBACK_NOTICE_FILE);
    let bytes = fs::read(&path).ok()?;
    let _ = fs::remove_file(&path);
    serde_json::from_slice(&bytes).ok()
}

pub(crate) fn take_rollback_notice() -> Option<RollbackNotice> {
    let exe = std::env::current_exe().ok()?;
    take_rollback_notice_at(exe.parent()?)
}

#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TaskbarIdentity {
    pub app_id: String,
    pub relaunch_command: String,
    pub display_name: String,
    pub icon_resource: String,
}

#[cfg(any(windows, test))]
pub(crate) fn taskbar_identity_for(current_exe: &Path) -> Option<TaskbarIdentity> {
    let running_dir = current_exe.parent()?;
    let root = install_root(running_dir);
    let layout = installed_layout(root)?;
    let launcher = root.join(layout.executable);
    if !launcher.is_file() {
        return None;
    }
    Some(TaskbarIdentity {
        app_id: format!("willimt.{}", layout.product),
        relaunch_command: format!("\"{}\"", launcher.display()),
        display_name: layout.product.to_owned(),
        icon_resource: format!("{},0", launcher.display()),
    })
}

#[cfg(windows)]
pub(crate) fn taskbar_identity() -> Option<TaskbarIdentity> {
    let exe = std::env::current_exe().ok()?;
    taskbar_identity_for(&exe)
}

fn active_launch_target(current_exe: &Path, current_version: &str) -> Option<PathBuf> {
    let running_dir = current_exe.parent()?;
    let root = install_root(running_dir);
    let layout = installed_layout(root)?;
    let current_ver = Version::parse(current_version).ok()?;
    let store = root.join(layout.store);
    let failed = load_failed_revisions(&store);
    let mut active_rev = None;
    if let Ok((active_dir, manifest)) = active_version(root) {
        if same_file::is_same_file(running_dir, &active_dir).unwrap_or(running_dir == active_dir) {
            return None;
        }
        let rev = active_dir.file_name().and_then(|s| s.to_str())?.to_owned();
        if !failed.contains(&rev)
            && Version::parse(&manifest.version).is_ok_and(|v| v > current_ver)
            && verify_for_launch(&active_dir, &rev, &manifest).is_ok()
        {
            return Some(active_dir.join(layout.executable));
        }
        active_rev = Some(rev);
    }

    // Active version was missing, failed verification, or rolled back; fall back to any verified extra rollback version.
    let Ok(entries) = fs::read_dir(&store) else {
        return None;
    };
    let mut candidates: Vec<(Version, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = entry.path();
        if same_file::is_same_file(running_dir, &path).unwrap_or(running_dir == path) {
            continue;
        }
        let Some(rev) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if active_rev.as_deref() == Some(rev.as_str()) || !valid_hash(&rev) || failed.contains(&rev)
        {
            continue;
        }
        let Ok(bytes) = fs::read(path.join("release.json")) else {
            continue;
        };
        if bytes.len() > MANIFEST_LIMIT || hash(&bytes) != rev {
            continue;
        }
        let Ok(manifest) = parse(&bytes) else {
            continue;
        };
        if manifest.product != layout.product {
            continue;
        }
        let Ok(ver) = Version::parse(&manifest.version) else {
            continue;
        };
        if ver > current_ver && verify_for_launch(&path, &rev, &manifest).is_ok() {
            candidates.push((ver, path.join(layout.executable)));
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, exe)| exe)
}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcessTimes(
        h_process: *mut std::ffi::c_void,
        lp_creation_time: *mut FileTime,
        lp_exit_time: *mut FileTime,
        lp_kernel_time: *mut FileTime,
        lp_user_time: *mut FileTime,
    ) -> i32;
}

#[cfg(windows)]
fn process_creation_time(handle: *mut std::ffi::c_void) -> Option<u64> {
    let mut creation = FileTime::default();
    let mut exit = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    let ok = unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) };
    if ok == 0 {
        return None;
    }
    Some((u64::from(creation.high) << 32) | u64::from(creation.low))
}

fn encode_wait_env_value(pid: u32, creation: Option<u64>) -> String {
    match creation {
        Some(ts) => format!("{pid}:{ts}"),
        None => pid.to_string(),
    }
}

fn parse_wait_env_value(raw: &str) -> Option<(u32, Option<u64>)> {
    let trimmed = raw.trim();
    if let Some((pid_str, ts_str)) = trimmed.split_once(':') {
        let pid = pid_str.parse::<u32>().ok()?;
        let ts = ts_str.parse::<u64>().ok()?;
        Some((pid, Some(ts)))
    } else {
        let pid = trimmed.parse::<u32>().ok()?;
        Some((pid, None))
    }
}

fn is_process_alive(pid: u32, expected_created: Option<u64>) -> bool {
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::{CloseHandle, WAIT_TIMEOUT},
            System::Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                WaitForSingleObject,
            },
        };
        unsafe {
            let Ok(handle) = OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) else {
                return false;
            };
            let same_instance = match expected_created {
                Some(expected) => process_creation_time(handle.0) == Some(expected),
                None => true,
            };
            let alive = same_instance && WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
            let _ = CloseHandle(handle);
            alive
        }
    }
    #[cfg(unix)]
    {
        let _ = expected_created;
        let Ok(pid_t) = libc::pid_t::try_from(pid) else {
            return false;
        };
        unsafe {
            let rc = libc::kill(pid_t, 0);
            rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = expected_created;
        false
    }
}

fn spawned_process_created(child: &std::process::Child) -> Option<u64> {
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::CloseHandle,
            System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        };
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, child.id()).ok()?;
            let created = process_creation_time(handle.0);
            let _ = CloseHandle(handle);
            created
        }
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        None
    }
}

pub fn launch_active() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(running_dir) = exe.parent() else {
        return false;
    };
    let root = install_root(running_dir);
    let Some(layout) = installed_layout(root) else {
        return false;
    };
    let mut target = active_launch_target(&exe, env!("CARGO_PKG_VERSION"));
    if let Some(ref candidate) = target
        && let Some(rev) = versioned_revision_for_exe(candidate, root, layout)
        && !evaluate_launch_health(root, &rev, is_process_alive)
    {
        target = active_launch_target(&exe, env!("CARGO_PKG_VERSION"));
    }
    let Some(target) = target else {
        return false;
    };
    let target_rev = versioned_revision_for_exe(&target, root, layout);
    let Ok(child) = Command::new(&target)
        .env_remove(RESTART_WAIT_PID_ENV)
        .args(std::env::args_os().skip(1))
        .spawn()
    else {
        return false;
    };
    if let Some(rev) = target_rev {
        record_launch_attempt(
            root,
            &rev,
            child.id(),
            spawned_process_created(&child),
            is_process_alive,
        );
    }
    true
}

pub fn wait_for_previous_instance() {
    let raw = std::env::var(RESTART_WAIT_PID_ENV).ok();
    unsafe {
        std::env::remove_var(RESTART_WAIT_PID_ENV);
    }
    let Some((pid, expected_created)) = raw
        .as_deref()
        .and_then(parse_wait_env_value)
        .filter(|&(pid, _)| pid != 0 && pid != std::process::id())
    else {
        return;
    };
    #[cfg(windows)]
    {
        use windows::Win32::{
            Foundation::CloseHandle,
            System::Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                WaitForSingleObject,
            },
        };
        unsafe {
            if let Ok(handle) = OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                let same_instance = match expected_created {
                    Some(expected) => process_creation_time(handle.0) == Some(expected),
                    None => true,
                };
                if same_instance {
                    let _ = WaitForSingleObject(handle, 15_000);
                }
                let _ = CloseHandle(handle);
            }
        }
    }
    #[cfg(unix)]
    {
        let _ = expected_created;
        let Ok(pid_t) = libc::pid_t::try_from(pid) else {
            return;
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while std::time::Instant::now() < deadline {
            let alive = unsafe {
                let rc = libc::kill(pid_t, 0);
                rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
            };
            if !alive {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

pub(crate) fn restart_target() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    active_launch_target(&exe, env!("CARGO_PKG_VERSION"))
        .ok_or_else(|| tr("未找到已准备的新版本，请重新检查并安装更新。").into())
}

pub(crate) fn spawn_restart(target: &Path, paths: &[PathBuf]) -> Result<(), String> {
    #[cfg(windows)]
    let created = {
        use windows::Win32::System::Threading::GetCurrentProcess;
        unsafe { process_creation_time(GetCurrentProcess().0) }
    };
    #[cfg(not(windows))]
    let created: Option<u64> = None;
    let child = Command::new(target)
        .env(
            RESTART_WAIT_PID_ENV,
            encode_wait_env_value(std::process::id(), created),
        )
        .args(paths)
        .spawn()
        .map_err(|e| {
            crate::tr_format!(
                "无法启动新版本：{e}",
                "Could not start the updated version: {e}"
            )
        })?;
    if let Ok(exe) = std::env::current_exe()
        && let Some(running_dir) = exe.parent()
    {
        let root = install_root(running_dir);
        if let Some(layout) = installed_layout(root)
            && let Some(rev) = versioned_revision_for_exe(target, root, layout)
        {
            record_launch_attempt(
                root,
                &rev,
                child.id(),
                spawned_process_created(&child),
                is_process_alive,
            );
        }
    }
    Ok(())
}
