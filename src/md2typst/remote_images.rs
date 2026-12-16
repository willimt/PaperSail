use super::http::{HttpRequestOptions, download_to_writer};
use super::parser::RemoteImageRef;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MAX_REMOTE_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_DOWNLOAD_WORKERS: usize = 4;
const MAX_DISK_CACHE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_DISK_CACHE_FILES: usize = 256;

fn sha256_hex_full(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

fn default_image_cache_dir() -> Option<std::path::PathBuf> {
    crate::preferences::data_dir()
        .ok()
        .map(|d| d.join("cache").join("md2typst-images"))
}

fn read_cached_image(cache_dir: &Path, url: &str) -> Option<(Vec<u8>, &'static str)> {
    let key = sha256_hex_full(url.as_bytes());
    for ext in ["png", "jpg", "gif", "webp", "svg"] {
        let p = cache_dir.join(format!("{key}.{ext}"));
        if p.is_file()
            && let Ok(bytes) = fs::read(&p)
            && let Some(sniffed) = sniff_image_ext(&bytes)
        {
            return Some((bytes, sniffed));
        }
    }
    None
}

fn write_cached_image(cache_dir: &Path, url: &str, ext: &str, bytes: &[u8]) {
    if bytes.is_empty() || bytes.len() as u64 > MAX_REMOTE_IMAGE_BYTES {
        return;
    }
    if fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let key = sha256_hex_full(url.as_bytes());
    let final_path = cache_dir.join(format!("{key}.{ext}"));
    static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let tmp_path = cache_dir.join(format!(
        ".tmp-{}-{}.part",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    if fs::write(&tmp_path, bytes).is_ok() {
        if final_path.exists() {
            let _ = fs::remove_file(&final_path);
        }
        let _ = fs::rename(&tmp_path, &final_path);
    } else {
        let _ = fs::remove_file(&tmp_path);
    }
    prune_disk_cache(cache_dir);
}

fn prune_disk_cache(cache_dir: &Path) {
    let Ok(rd) = fs::read_dir(cache_dir) else {
        return;
    };
    let mut entries = Vec::new();
    let mut total_bytes = 0u64;
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let len = meta.len();
        total_bytes = total_bytes.saturating_add(len);
        let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        entries.push((modified, len, entry.path()));
    }
    if entries.len() <= MAX_DISK_CACHE_FILES && total_bytes <= MAX_DISK_CACHE_BYTES {
        return;
    }
    entries.sort_by_key(|(modified, _, _)| *modified);
    let mut remaining_count = entries.len();
    for (_, len, path) in entries {
        if remaining_count <= MAX_DISK_CACHE_FILES && total_bytes <= MAX_DISK_CACHE_BYTES {
            break;
        }
        if fs::remove_file(path).is_ok() {
            remaining_count = remaining_count.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RemoteImagesOutput {
    pub downloaded: HashMap<String, String>,
    pub warnings: Vec<String>,
}

pub fn sniff_image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("jpg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }

    let no_bom = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let prefix = &no_bom[..no_bom.len().min(512)];
    if let Ok(text) = std::str::from_utf8(prefix) {
        let lower = text.trim_start().to_ascii_lowercase();
        if lower.starts_with("<svg")
            || ((lower.starts_with("<?xml")
                || lower.starts_with("<!--")
                || lower.starts_with("<!doctype svg"))
                && lower.contains("<svg"))
        {
            return Some("svg");
        }
    }
    None
}

pub fn short_sha256_hex10(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(10);
    for b in &digest[..5] {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

fn sanitize_url_stem(raw_url: &str) -> String {
    let base = raw_url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    let segment = base.rsplit('/').next().unwrap_or("");
    let stem = segment.rsplit_once('.').map(|(s, _)| s).unwrap_or(segment);
    stem.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(24)
        .collect()
}

pub fn deterministic_remote_name(raw_url: &str, ext: &str) -> String {
    let hash10 = short_sha256_hex10(raw_url.as_bytes());
    let stem = sanitize_url_stem(raw_url);
    if stem.is_empty() {
        format!("remote-{hash10}.{ext}")
    } else {
        format!("remote-{stem}-{hash10}.{ext}")
    }
}

pub fn fetch_remote_images(
    refs: &[RemoteImageRef],
    assets_abs_dir: &Path,
    cancel: &AtomicBool,
) -> RemoteImagesOutput {
    let cache_dir = default_image_cache_dir();
    fetch_remote_images_inner(refs, assets_abs_dir, cancel, false, cache_dir.as_deref())
}

fn fetch_remote_images_inner(
    refs: &[RemoteImageRef],
    assets_abs_dir: &Path,
    cancel: &AtomicBool,
    allow_private_for_test: bool,
    cache_dir: Option<&Path>,
) -> RemoteImagesOutput {
    let mut seen = HashSet::new();
    let mut unique_urls = Vec::new();
    for r in refs {
        if seen.insert(r.url.clone()) {
            unique_urls.push(r.url.clone());
        }
    }
    if unique_urls.is_empty() {
        return RemoteImagesOutput::default();
    }

    if let Err(e) = fs::create_dir_all(assets_abs_dir) {
        return RemoteImagesOutput {
            downloaded: HashMap::new(),
            warnings: vec![crate::tr_format!(
                "创建远程图片缓存目录失败: {}",
                "Failed to create remote image cache directory: {}",
                e
            )],
        };
    }

    let next_idx = AtomicUsize::new(0);
    let downloaded = Mutex::new(HashMap::<String, String>::new());
    let warnings = Mutex::new(Vec::<String>::new());
    let worker_count = unique_urls.len().clamp(1, MAX_DOWNLOAD_WORKERS);

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                    let Some(url) = unique_urls.get(idx) else {
                        break;
                    };
                    if !allow_private_for_test
                        && let Some(dir) = cache_dir
                        && let Some((cached_bytes, ext)) = read_cached_image(dir, url)
                    {
                        let file_name = deterministic_remote_name(url, ext);
                        if let Ok(saved) = super::assets::store_image(
                            assets_abs_dir,
                            &file_name,
                            std::io::Cursor::new(cached_bytes),
                        ) {
                            downloaded
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(url.clone(), saved);
                            continue;
                        }
                    }
                    match fetch_bytes(url, cancel, allow_private_for_test) {
                        Ok(bytes) => match sniff_image_ext(&bytes) {
                            Some(ext) => {
                                if !allow_private_for_test
                                    && let Some(dir) = cache_dir
                                {
                                    write_cached_image(dir, url, ext, &bytes);
                                }
                                let file_name = deterministic_remote_name(url, ext);
                                match super::assets::store_image(
                                    assets_abs_dir,
                                    &file_name,
                                    std::io::Cursor::new(bytes),
                                ) {
                                    Ok(saved) => {
                                        downloaded
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .insert(url.clone(), saved);
                                    }
                                    Err(e) => {
                                        warnings
                                            .lock()
                                            .unwrap_or_else(|e| e.into_inner())
                                            .push(crate::tr_format!(
                                                "保存远程图片失败（{}），已降级为链接: {}",
                                                "Failed to save remote image ({}), fell back to link: {}",
                                                e,
                                                url
                                            ));
                                    }
                                }
                            }
                            None => {
                                warnings
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push(crate::tr_format!(
                                        "远程图片下载成功但不是 Typst 支持的图片格式，已降级为链接: {}",
                                        "Remote resource is not a Typst-supported image format, fell back to link: {}",
                                        url
                                    ));
                            }
                        },
                        Err(err) => {
                            if !cancel.load(Ordering::Relaxed) {
                                warnings
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push(crate::tr_format!(
                                        "下载远程图片失败（{}），已降级为链接: {}",
                                        "Failed to download remote image ({}), fell back to link: {}",
                                        err,
                                        url
                                    ));
                            }
                        }
                    }
                }
            });
        }
    });

    RemoteImagesOutput {
        downloaded: downloaded.into_inner().unwrap_or_default(),
        warnings: warnings.into_inner().unwrap_or_default(),
    }
}

fn fetch_bytes(
    raw_url: &str,
    cancel: &AtomicBool,
    allow_private_for_test: bool,
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let opts = HttpRequestOptions {
        user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        accept: Some(
            "Accept: image/webp,image/png,image/jpeg,image/gif,image/svg+xml,image/*,*/*;q=0.8\r\n",
        ),
        max_bytes: MAX_REMOTE_IMAGE_BYTES,
        timeouts_ms: (8000, 10000, 10000, 20000),
        bypass_proxy_for_loopback: allow_private_for_test,
        disallow_private_targets: !allow_private_for_test,
    };
    download_to_writer(raw_url, &opts, cancel, &|_, _| {}, &mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn sniffs_supported_image_formats_and_rejects_html() {
        assert_eq!(
            sniff_image_ext(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"),
            Some("png")
        );
        assert_eq!(sniff_image_ext(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(sniff_image_ext(b"GIF89a\x01\x00"), Some("gif"));
        assert_eq!(sniff_image_ext(b"RIFF\x10\x00\x00\x00WEBP"), Some("webp"));
        assert_eq!(
            sniff_image_ext(b"\xef\xbb\xbf<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
            Some("svg")
        );
        assert_eq!(
            sniff_image_ext(b"<?xml version=\"1.0\"?><svg viewBox=\"0 0 10 10\"/>"),
            Some("svg")
        );
        assert_eq!(sniff_image_ext(b"<!DOCTYPE html><html>login</html>"), None);
    }

    #[test]
    fn downloads_loopback_images_dedups_and_reuses_deterministic_names() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let png_bytes: Vec<u8> = vec![
            0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n', 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R',
        ];
        let png_clone = png_bytes.clone();

        let server = std::thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut req_buf = [0u8; 2048];
                let n = stream.read(&mut req_buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&req_buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                if first_line.contains("/img-no-ext") {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        png_clone.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(&png_clone);
                } else {
                    let body = b"<html><body>Please login</body></html>";
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                }
            }
        });

        let ok_url = format!("http://{addr}/img-no-ext?token=1");
        let html_url = format!("http://{addr}/login.png");
        let refs = vec![
            RemoteImageRef {
                id: "rimg-1".into(),
                url: ok_url.clone(),
                alt: "ok".into(),
                is_block: true,
                width_px: None,
                link_url: None,
            },
            RemoteImageRef {
                id: "rimg-2".into(),
                url: ok_url.clone(),
                alt: "dup".into(),
                is_block: true,
                width_px: None,
                link_url: None,
            },
            RemoteImageRef {
                id: "rimg-3".into(),
                url: html_url.clone(),
                alt: "bad".into(),
                is_block: true,
                width_px: None,
                link_url: None,
            },
        ];

        let tmp = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let out1 = fetch_remote_images_inner(&refs, tmp.path(), &cancel, true, None);
        let saved1 = out1
            .downloaded
            .get(&ok_url)
            .expect("should save PNG")
            .clone();
        assert!(saved1.ends_with(".png"), "saved file: {saved1}");
        assert_eq!(fs::read(tmp.path().join(&saved1)).unwrap(), png_bytes);
        assert!(!out1.downloaded.contains_key(&html_url));
        assert_eq!(out1.warnings.len(), 1);

        // Second conversion into the same directory reuses the exact filename without creating -1 copies.
        let out2 = fetch_remote_images_inner(&refs[..1], tmp.path(), &cancel, true, None);
        let _ = server.join();
        let saved2 = out2.downloaded.get(&ok_url).expect("should save PNG again");
        assert_eq!(&saved1, saved2);
        let count = fs::read_dir(tmp.path()).unwrap().count();
        assert_eq!(count, 1, "expected 1 deterministic file in cache dir");
    }

    #[test]
    fn ssrf_blocks_loopback_private_and_link_local_urls() {
        let tmp = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let refs: Vec<RemoteImageRef> = [
            "http://127.0.0.1:8080/a.png",
            "http://localhost/a.png",
            "http://169.254.169.254/latest/meta-data",
            "http://10.0.0.5/secret.png",
            "http://192.168.1.2/router.png",
            "http://[::ffff:127.0.0.1]/v6.png",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, url)| RemoteImageRef {
            id: format!("rimg-{i}"),
            url: url.into(),
            alt: "bad".into(),
            is_block: true,
            width_px: None,
            link_url: None,
        })
        .collect();
        let out = fetch_remote_images_inner(&refs, tmp.path(), &cancel, false, None);
        assert!(out.downloaded.is_empty());
        assert_eq!(out.warnings.len(), refs.len());
    }
}
