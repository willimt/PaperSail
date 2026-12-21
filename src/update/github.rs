use super::{CheckError, Route, current_target, http};
use crate::i18n::tr;
use semver::Version;
use serde::Deserialize;
use url::Url;

pub(crate) const RELEASES_PAGE_URL: &str = "https://github.com/willimt/PaperSail/releases";
const RELEASES_API_URL: &str = "https://api.github.com/repos/willimt/PaperSail/releases/latest";
const RELEASES_LATEST_WEB_URL: &str = "https://github.com/willimt/PaperSail/releases/latest";
const RELEASES_TAG_API_PREFIX: &str =
    "https://api.github.com/repos/willimt/PaperSail/releases/tags/";
const MAX_API_BYTES: usize = 512 * 1024;
const MAX_NOTES_BYTES: usize = 64 * 1024;

const GITHUB_API_HEADERS: &[(&str, &str)] = &[
    ("Accept", "application/vnd.github+json"),
    ("X-GitHub-Api-Version", "2022-11-28"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ManualRelease {
    pub version: String,
    pub tag_name: String,
    pub title: String,
    pub notes: String,
    pub published_at: Option<String>,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawGitHubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawGitHubRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: Option<String>,
    published_at: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<RawGitHubAsset>,
}

fn parse_release_version(raw: &str) -> Result<Version, String> {
    let trimmed = raw.trim();
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    Version::parse(without_v).map_err(|_| tr("版本号无效").to_owned())
}

pub(crate) fn is_allowed_github_url(raw: &str, allow_localhost: bool) -> bool {
    let Ok(url) = Url::parse(raw.trim()) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    if allow_localhost
        && url.scheme() == "http"
        && matches!(host, "localhost" | "127.0.0.1" | "[::1]")
    {
        return true;
    }
    url.scheme() == "https"
        && host.eq_ignore_ascii_case("github.com")
        && url.path().starts_with("/willimt/PaperSail/releases")
}

pub(crate) fn sanitize_release_notes(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let head = &trimmed[..trimmed.floor_char_boundary(32)];
    let lower = head.to_ascii_lowercase();
    if lower.starts_with("<!doctype") || lower.starts_with("<html") {
        return String::new();
    }
    if trimmed.len() <= MAX_NOTES_BYTES {
        trimmed.to_owned()
    } else {
        let end = trimmed.floor_char_boundary(MAX_NOTES_BYTES);
        trimmed[..end].trim_end().to_owned()
    }
}

pub(crate) fn normalize_published_date(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.len() < 10 || !trimmed.is_ascii() {
        return None;
    }
    let date = &trimmed[..10];
    let bytes = date.as_bytes();
    let valid = bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    valid.then(|| date.to_owned())
}

pub(crate) fn expected_asset_candidates(target: &str) -> &'static [&'static str] {
    match target {
        "macos-arm64" => &["PaperSail-macos-arm64.dmg", "PaperSail-macos-arm64.tar.gz"],
        "macos-x64" => &["PaperSail-macos-x64.dmg", "PaperSail-macos-x64.tar.gz"],
        "linux-x64" => &["PaperSail-linux-x64.tar.gz"],
        "linux-arm64" => &["PaperSail-linux-arm64.tar.gz"],
        "windows-x64" => &[
            "PaperSail-windows-x64-setup.exe",
            "PaperSail-windows-x64.zip",
        ],
        _ => &[],
    }
}

pub(crate) fn parse_github_release(
    json: &[u8],
    target: &str,
    allow_localhost: bool,
) -> Result<ManualRelease, String> {
    let raw: RawGitHubRelease = serde_json::from_slice(json).map_err(|e| {
        crate::tr_format!(
            "无法读取发布信息：{e}",
            "Could not read release information: {e}"
        )
    })?;
    if raw.draft {
        return Err(tr("发布版本尚未公开").to_owned());
    }
    let version = parse_release_version(&raw.tag_name)?;
    if raw.prerelease || !version.pre.is_empty() {
        return Err(tr("跳过预发布版本").to_owned());
    }
    let candidates = expected_asset_candidates(target);
    let matched_asset = candidates.iter().find_map(|candidate| {
        raw.assets.iter().find(|asset| {
            asset.name.eq_ignore_ascii_case(candidate)
                && is_allowed_github_url(&asset.browser_download_url, allow_localhost)
        })
    });
    let raw_html = raw.html_url.as_deref().unwrap_or("");
    let html_url = if is_allowed_github_url(raw_html, allow_localhost) {
        raw_html.trim().to_owned()
    } else {
        RELEASES_PAGE_URL.to_owned()
    };
    let raw_title = raw.name.as_deref().unwrap_or("").trim();
    let title = if raw_title.is_empty() {
        format!("PaperSail v{version}")
    } else {
        raw_title.to_owned()
    };
    Ok(ManualRelease {
        version: version.to_string(),
        tag_name: raw.tag_name.trim().to_owned(),
        title,
        notes: sanitize_release_notes(raw.body.as_deref().unwrap_or("")),
        published_at: normalize_published_date(raw.published_at.as_deref()),
        html_url,
        download_url: matched_asset.map(|a| a.browser_download_url.clone()),
        asset_name: matched_asset.map(|a| a.name.clone()),
        asset_size: matched_asset.map(|a| a.size),
    })
}

pub(crate) fn parse_release_tag_from_redirect(location: &str) -> Result<Option<String>, String> {
    let trimmed = location.trim();
    let without_frag = trimmed.split('#').next().unwrap_or(trimmed);
    let without_query = without_frag.split('?').next().unwrap_or(without_frag);
    let clean = without_query.trim_end_matches('/');

    if let Some((_, after_tag)) = clean.split_once("/releases/tag/") {
        let lower = after_tag.to_ascii_lowercase();
        if after_tag.is_empty()
            || after_tag.contains('/')
            || after_tag.contains('\\')
            || after_tag.contains("..")
            || after_tag
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
            || lower.contains("%2f")
            || lower.contains("%5c")
        {
            return Err(tr("无法解析发布标签").to_owned());
        }
        return Ok(Some(after_tag.to_owned()));
    }
    if clean.ends_with("/releases") {
        return Ok(None);
    }
    Err(tr("无法解析发布重定向地址").to_owned())
}

pub(crate) fn build_fallback_release(
    tag_name: &str,
    target: &str,
    base_releases_url: &str,
    allow_localhost: bool,
) -> Result<ManualRelease, String> {
    let version = parse_release_version(tag_name)?;
    if !version.pre.is_empty() {
        return Err(tr("跳过预发布版本").to_owned());
    }
    let clean_tag = tag_name.trim();
    let base = base_releases_url.trim_end_matches('/');
    let tag_url = format!("{base}/tag/{clean_tag}");
    let html_url = if is_allowed_github_url(&tag_url, allow_localhost) {
        tag_url
    } else {
        RELEASES_PAGE_URL.to_owned()
    };
    let asset_name = expected_asset_candidates(target).first().copied();
    let download_url = asset_name.and_then(|name| {
        let candidate = format!("{base}/download/{clean_tag}/{name}");
        is_allowed_github_url(&candidate, allow_localhost).then_some(candidate)
    });
    Ok(ManualRelease {
        version: version.to_string(),
        tag_name: clean_tag.to_owned(),
        title: format!("PaperSail v{version}"),
        notes: String::new(),
        published_at: None,
        html_url,
        download_url: download_url.clone(),
        asset_name: download_url.and(asset_name).map(str::to_owned),
        asset_size: None,
    })
}

pub(crate) fn check_latest_release(
    current: &str,
    route: Route,
) -> Result<Option<ManualRelease>, CheckError> {
    check_latest_with_urls(
        current,
        current_target(),
        RELEASES_API_URL,
        RELEASES_LATEST_WEB_URL,
        RELEASES_PAGE_URL,
        route,
        false,
    )
}

pub(crate) fn check_latest_with_urls(
    current: &str,
    target: &str,
    api_url: &str,
    latest_web_url: &str,
    base_releases_url: &str,
    route: Route,
    allow_localhost: bool,
) -> Result<Option<ManualRelease>, CheckError> {
    let current_ver = Version::parse(current).map_err(|e| CheckError::from(e.to_string()))?;
    let api_parsed = Url::parse(api_url).map_err(|e| CheckError::from(e.to_string()))?;
    let api_result = http::Client::new(&api_parsed, route)
        .and_then(|client| client.get_with_headers(&api_parsed, MAX_API_BYTES, GITHUB_API_HEADERS));

    let manual = match api_result {
        Ok(bytes) => parse_github_release(&bytes, target, allow_localhost)?,
        Err(err) if matches!(err.http_status, Some(403 | 429)) => {
            let web_parsed =
                Url::parse(latest_web_url).map_err(|e| CheckError::from(e.to_string()))?;
            let location = http::Client::new(&web_parsed, route)
                .and_then(|client| client.get_redirect_location(&web_parsed))
                .map_err(|mut e| {
                    e.retry_direct &= route == Route::System;
                    e
                })?;
            let Some(location) = location else {
                return Err(err);
            };
            let Some(tag_name) = parse_release_tag_from_redirect(&location)? else {
                return Ok(None);
            };
            build_fallback_release(&tag_name, target, base_releases_url, allow_localhost)?
        }
        Err(mut err) => {
            err.retry_direct &= route == Route::System;
            return Err(err);
        }
    };

    let release_ver = parse_release_version(&manual.version)?;
    if release_ver <= current_ver {
        return Ok(None);
    }
    Ok(Some(manual))
}

pub(crate) fn fetch_release_notes_best_effort(
    version: &str,
    route: Route,
) -> Option<(Option<String>, String)> {
    let parsed_ver = parse_release_version(version).ok()?;
    let url_str = format!("{RELEASES_TAG_API_PREFIX}v{parsed_ver}");
    let url = Url::parse(&url_str).ok()?;
    let client = http::Client::new(&url, route).ok()?;
    let bytes = client
        .get_with_headers(&url, MAX_API_BYTES, GITHUB_API_HEADERS)
        .ok()?;
    let raw: RawGitHubRelease = serde_json::from_slice(&bytes).ok()?;
    let published_at = normalize_published_date(raw.published_at.as_deref());
    let notes = sanitize_release_notes(raw.body.as_deref().unwrap_or(""));
    if published_at.is_none() && notes.is_empty() {
        None
    } else {
        Some((published_at, notes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
        time::Duration,
    };

    struct MockServer {
        base_url: String,
        stop: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<()>>,
    }

    impl MockServer {
        fn start(
            handler: impl Fn(&str) -> (u16, &'static str, Vec<(String, String)>, Vec<u8>)
            + Send
            + Sync
            + 'static,
        ) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let stop = Arc::new(AtomicBool::new(false));
            let done = stop.clone();
            let handler = Arc::new(handler);
            let worker = thread::spawn(move || {
                while !done.load(Ordering::Relaxed) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    };
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut line = String::new();
                    let mut reader = BufReader::new(&stream);
                    if reader.read_line(&mut line).is_err() {
                        continue;
                    }
                    let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
                    while !line.trim().is_empty() {
                        line.clear();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            break;
                        }
                    }
                    let (code, reason, headers, body) = handler(&path);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {code} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (k, v) in headers {
                        let _ = write!(stream, "{k}: {v}\r\n");
                    }
                    let _ = stream.write_all(b"\r\n");
                    let _ = stream.write_all(&body);
                }
            });
            Self {
                base_url,
                stop,
                worker: Some(worker),
            }
        }
    }

    impl Drop for MockServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    #[test]
    fn parses_github_release_and_selects_platform_asset() {
        let json = serde_json::json!({
            "tag_name": "v2.1.0",
            "name": "PaperSail v2.1.0",
            "body": "## What's New\n- Faster rendering\n",
            "html_url": "https://github.com/willimt/PaperSail/releases/tag/v2.1.0",
            "published_at": "2026-12-20T08:30:00Z",
            "draft": false,
            "prerelease": false,
            "assets": [
                {
                    "name": "PaperSail-macos-arm64.tar.gz",
                    "browser_download_url": "https://github.com/willimt/PaperSail/releases/download/v2.1.0/PaperSail-macos-arm64.tar.gz",
                    "size": 111
                },
                {
                    "name": "PaperSail-macos-arm64.dmg",
                    "browser_download_url": "https://github.com/willimt/PaperSail/releases/download/v2.1.0/PaperSail-macos-arm64.dmg",
                    "size": 222
                },
                {
                    "name": "PaperSail-linux-x64.tar.gz",
                    "browser_download_url": "https://evil.example.com/PaperSail-linux-x64.tar.gz",
                    "size": 333
                }
            ]
        });
        let raw = serde_json::to_vec(&json).unwrap();
        let mac = parse_github_release(&raw, "macos-arm64", false).unwrap();
        assert_eq!(mac.version, "2.1.0");
        assert_eq!(mac.published_at.as_deref(), Some("2026-12-20"));
        assert_eq!(mac.notes, "## What's New\n- Faster rendering");
        assert_eq!(mac.asset_name.as_deref(), Some("PaperSail-macos-arm64.dmg"));
        assert_eq!(mac.asset_size, Some(222));

        // Untrusted asset URLs must be ignored.
        let linux = parse_github_release(&raw, "linux-x64", false).unwrap();
        assert_eq!(linux.download_url, None);
        assert_eq!(linux.asset_name, None);

        // Drafts and prereleases are rejected.
        let draft = serde_json::json!({"tag_name": "v2.2.0", "draft": true});
        assert!(
            parse_github_release(&serde_json::to_vec(&draft).unwrap(), "macos-arm64", false)
                .is_err()
        );
        let pre = serde_json::json!({"tag_name": "v2.2.0-rc.1", "prerelease": true});
        assert!(
            parse_github_release(&serde_json::to_vec(&pre).unwrap(), "macos-arm64", false).is_err()
        );

        // Untrusted html_url falls back to official releases page.
        let bad_html = serde_json::json!({
            "tag_name": "v2.1.0",
            "html_url": "https://evil.example.com/releases"
        });
        let parsed = parse_github_release(
            &serde_json::to_vec(&bad_html).unwrap(),
            "macos-arm64",
            false,
        )
        .unwrap();
        assert_eq!(parsed.html_url, RELEASES_PAGE_URL);
    }

    #[test]
    fn parses_redirect_tags_and_rejects_traversal() {
        assert_eq!(
            parse_release_tag_from_redirect(
                "https://github.com/willimt/PaperSail/releases/tag/v1.9.0"
            )
            .unwrap(),
            Some("v1.9.0".into())
        );
        assert_eq!(
            parse_release_tag_from_redirect(
                "https://github.com/willimt/PaperSail/releases/tag/v1.9.0?ref=web#notes"
            )
            .unwrap(),
            Some("v1.9.0".into())
        );
        assert_eq!(
            parse_release_tag_from_redirect("https://github.com/willimt/PaperSail/releases/")
                .unwrap(),
            None
        );
        for bad in [
            "https://github.com/willimt/PaperSail/releases/tag/v1.0/../evil",
            "https://github.com/willimt/PaperSail/releases/tag/v1.0%2fextra",
            "https://github.com/willimt/PaperSail/releases/tag/v1.0 bad",
            "https://github.com/willimt/PaperSail/other",
        ] {
            assert!(
                parse_release_tag_from_redirect(bad).is_err(),
                "expected err for {bad}"
            );
        }
    }

    #[test]
    fn sanitizes_notes_and_normalizes_dates() {
        assert_eq!(
            sanitize_release_notes("  <!DOCTYPE html><html>err</html>  "),
            ""
        );
        assert_eq!(sanitize_release_notes("  <html>login</html>"), "");
        assert_eq!(sanitize_release_notes("  - fix crash  "), "- fix crash");
        assert_eq!(
            normalize_published_date(Some("2026-12-21T10:00:00Z")),
            Some("2026-12-21".into())
        );
        assert_eq!(normalize_published_date(Some("invalid")), None);
        assert_eq!(normalize_published_date(None), None);
    }

    #[test]
    fn checks_api_and_falls_back_to_redirect_when_rate_limited() {
        let server = MockServer::start(|path| match path {
            "/api/ok" => (
                200,
                "OK",
                vec![("Content-Type".into(), "application/json".into())],
                serde_json::to_vec(&serde_json::json!({
                    "tag_name": "v2.0.0",
                    "body": "Release notes body",
                    "published_at": "2026-12-19T00:00:00Z",
                    "assets": []
                }))
                .unwrap(),
            ),
            "/api/limited" => (403, "Forbidden", vec![], b"rate limited".to_vec()),
            "/api/too-many" => (429, "Too Many Requests", vec![], b"rate limited".to_vec()),
            "/releases/latest" => (
                302,
                "Found",
                vec![(
                    "Location".into(),
                    "https://github.com/willimt/PaperSail/releases/tag/v2.3.4".into(),
                )],
                vec![],
            ),
            _ => (404, "Not Found", vec![], vec![]),
        });
        let base_releases = format!("{}/releases", server.base_url);

        // Normal API response returns release notes and date.
        let ok = check_latest_with_urls(
            "1.8.3",
            "macos-arm64",
            &format!("{}/api/ok", server.base_url),
            &format!("{base_releases}/latest"),
            &base_releases,
            Route::System,
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(ok.version, "2.0.0");
        assert_eq!(ok.notes, "Release notes body");
        assert_eq!(ok.published_at.as_deref(), Some("2026-12-19"));

        // Older or equal version returns None.
        let current = check_latest_with_urls(
            "2.0.0",
            "macos-arm64",
            &format!("{}/api/ok", server.base_url),
            &format!("{base_releases}/latest"),
            &base_releases,
            Route::System,
            true,
        )
        .unwrap();
        assert!(current.is_none());

        // 403 and 429 trigger 302 redirect fallback.
        for limited_path in ["/api/limited", "/api/too-many"] {
            let fallback = check_latest_with_urls(
                "1.8.3",
                "linux-x64",
                &format!("{}{limited_path}", server.base_url),
                &format!("{base_releases}/latest"),
                &base_releases,
                Route::System,
                true,
            )
            .unwrap()
            .unwrap();
            assert_eq!(fallback.version, "2.3.4");
            assert_eq!(
                fallback.asset_name.as_deref(),
                Some("PaperSail-linux-x64.tar.gz")
            );
            assert!(fallback.download_url.is_some());
            assert_eq!(fallback.notes, "");
        }
    }
}
