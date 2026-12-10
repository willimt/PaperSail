use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};

pub struct HttpRequestOptions<'a> {
    pub user_agent: &'a str,
    pub accept: Option<&'a str>,
    pub max_bytes: u64,
    pub timeouts_ms: (i32, i32, i32, i32),
    pub bypass_proxy_for_loopback: bool,
    pub disallow_private_targets: bool,
}

struct CountingWriter<'a> {
    inner: &'a mut dyn Write,
    written: u64,
}

impl Write for CountingWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.written = self.written.saturating_add(n as u64);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let oct = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || oct[0] == 0
        || (oct[0] == 100 && (oct[1] & 0xc0) == 64)
        || (oct[0] == 192 && oct[1] == 0 && oct[2] == 0)
        || (oct[0] == 192 && oct[1] == 0 && oct[2] == 2)
        || (oct[0] == 198 && (oct[1] & 0xfe) == 18)
        || (oct[0] == 198 && oct[1] == 51 && oct[2] == 100)
        || (oct[0] == 203 && oct[1] == 0 && oct[2] == 113)
        || oct[0] >= 240
}

fn is_blocked_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(v4) = v6.to_ipv4_mapped().or_else(|| v6.to_ipv4()) {
        return is_blocked_ipv4(v4);
    }
    let seg = v6.segments();
    // Reject SIIT IPv4-translated (`::ffff:0:0:0/96`), NAT64 (`64:ff9b::/96` & `64:ff9b:1::/48`),
    // ULA (`fc00::/7`), deprecated site-local (`fec0::/10`), and link-local (`fe80::/10`).
    if seg[0] == 0 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0 && seg[4] == 0xffff && seg[5] == 0 {
        let v4 = Ipv4Addr::new(
            (seg[6] >> 8) as u8,
            (seg[6] & 0xff) as u8,
            (seg[7] >> 8) as u8,
            (seg[7] & 0xff) as u8,
        );
        if is_blocked_ipv4(v4) {
            return true;
        }
    }
    if seg[0] == 0x0064 && seg[1] == 0xff9b {
        if seg[2] == 0x0001 {
            return true;
        }
        let v4 = Ipv4Addr::new(
            (seg[6] >> 8) as u8,
            (seg[6] & 0xff) as u8,
            (seg[7] >> 8) as u8,
            (seg[7] & 0xff) as u8,
        );
        if is_blocked_ipv4(v4) {
            return true;
        }
    }
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00
        || (seg[0] & 0xffc0) == 0xfe80
        || (seg[0] & 0xffc0) == 0xfec0
        || (seg[0] == 0x2001 && seg[1] == 0x0db8)
}

pub fn validate_public_url(parsed: &url::Url) -> Result<(), String> {
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(crate::tr_format!(
            "不支持的协议: {}",
            "Unsupported protocol: {}",
            parsed.scheme()
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| {
            crate::tr_format!("下载地址缺少主机名。", "Download URL is missing a host.")
        })?
        .trim_matches(['[', ']']);
    if host.is_empty() {
        return Err(crate::tr_format!(
            "下载地址缺少主机名。",
            "Download URL is missing a host."
        ));
    }
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
    {
        return Err(crate::tr_format!(
            "已阻止访问本地或内网地址: {}",
            "Blocked private or local address: {}",
            host
        ));
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(crate::tr_format!(
                "已阻止访问内网或回环 IP: {}",
                "Blocked private or loopback IP: {}",
                ip
            ));
        }
        return Ok(());
    }
    let port = parsed.port_or_known_default().ok_or_else(|| {
        crate::tr_format!("下载地址端口无效。", "Download URL has an invalid port.")
    })?;
    let addrs: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolution failed for {host}: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("DNS resolution returned no addresses for {host}"));
    }
    for addr in addrs {
        if is_blocked_ip(addr.ip()) {
            return Err(crate::tr_format!(
                "已阻止解析到内网或回环 IP ({}) 的地址: {}",
                "Blocked host resolving to private or loopback IP ({}): {}",
                addr.ip(),
                host
            ));
        }
    }
    Ok(())
}

fn should_retry_direct(retryable: bool, bytes_written: u64, cancelled: bool) -> bool {
    retryable && bytes_written == 0 && !cancelled
}

fn check_content_length(content_len: u64, max_bytes: u64) -> Result<(), String> {
    if content_len > max_bytes {
        return Err(crate::tr_format!(
            "下载文件超出大小限制。",
            "Downloaded file exceeds the size limit."
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub fn download_to_writer(
    raw_url: &str,
    opts: &HttpRequestOptions<'_>,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    writer: &mut dyn Write,
) -> Result<(), String> {
    use windows::Win32::Networking::WinHttp::*;

    let parsed = url::Url::parse(raw_url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(crate::tr_format!(
            "不支持的协议: {}",
            "Unsupported protocol: {}",
            parsed.scheme()
        ));
    }
    if opts.disallow_private_targets {
        validate_public_url(&parsed)?;
    }

    let is_loopback = opts.bypass_proxy_for_loopback
        && parsed
            .host_str()
            .map(|h| {
                let clean = h.trim_matches(['[', ']']);
                clean.eq_ignore_ascii_case("localhost") || clean == "127.0.0.1" || clean == "::1"
            })
            .unwrap_or(false);

    let mut cw = CountingWriter {
        inner: writer,
        written: 0,
    };

    if is_loopback {
        return download_winhttp_once(
            &parsed,
            opts,
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            cancel,
            on_progress,
            &mut cw,
        )
        .map_err(|(e, _)| e);
    }

    match download_winhttp_once(
        &parsed,
        opts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        cancel,
        on_progress,
        &mut cw,
    ) {
        Ok(()) => Ok(()),
        Err((_, retryable))
            if should_retry_direct(retryable, cw.written, cancel.load(Ordering::Relaxed)) =>
        {
            download_winhttp_once(
                &parsed,
                opts,
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                cancel,
                on_progress,
                &mut cw,
            )
            .map_err(|(e, _)| e)
        }
        Err((e, _)) => Err(e),
    }
}

#[cfg(not(windows))]
pub fn download_to_writer(
    raw_url: &str,
    opts: &HttpRequestOptions<'_>,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    writer: &mut dyn Write,
) -> Result<(), String> {
    let parsed = url::Url::parse(raw_url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(crate::tr_format!(
            "不支持的协议: {}",
            "Unsupported protocol: {}",
            parsed.scheme()
        ));
    }
    if opts.disallow_private_targets {
        validate_public_url(&parsed)?;
    }

    let is_loopback = opts.bypass_proxy_for_loopback
        && parsed
            .host_str()
            .map(|h| {
                let clean = h.trim_matches(['[', ']']);
                clean.eq_ignore_ascii_case("localhost") || clean == "127.0.0.1" || clean == "::1"
            })
            .unwrap_or(false);

    let mut cw = CountingWriter {
        inner: writer,
        written: 0,
    };

    if is_loopback {
        return download_ureq_once(&parsed, opts, false, cancel, on_progress, &mut cw)
            .map_err(|(e, _)| e);
    }

    match download_ureq_once(&parsed, opts, true, cancel, on_progress, &mut cw) {
        Ok(()) => Ok(()),
        Err((_, retryable))
            if should_retry_direct(retryable, cw.written, cancel.load(Ordering::Relaxed)) =>
        {
            download_ureq_once(&parsed, opts, false, cancel, on_progress, &mut cw)
                .map_err(|(e, _)| e)
        }
        Err((e, _)) => Err(e),
    }
}

#[cfg(not(windows))]
fn download_ureq_once(
    initial_url: &url::Url,
    opts: &HttpRequestOptions<'_>,
    use_proxy: bool,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    writer: &mut CountingWriter<'_>,
) -> Result<(), (String, bool)> {
    use std::io::Read;
    use std::sync::Once;
    use std::time::Duration;
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

    static TLS_INIT: Once = Once::new();
    TLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });

    let ms = |v: i32, fallback: u64| {
        if v > 0 {
            Duration::from_millis(v as u64)
        } else {
            Duration::from_millis(fallback)
        }
    };
    let mut cfg = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_resolve(Some(ms(opts.timeouts_ms.0, 10_000)))
        .timeout_connect(Some(ms(opts.timeouts_ms.1, 15_000)))
        .timeout_send_body(Some(ms(opts.timeouts_ms.2, 15_000)))
        .timeout_recv_response(Some(ms(opts.timeouts_ms.3, 30_000)))
        .timeout_recv_body(Some(ms(opts.timeouts_ms.3, 30_000)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::Rustls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        );
    cfg = if use_proxy {
        cfg.proxy(ureq::Proxy::try_from_env())
    } else {
        cfg.proxy(None)
    };
    let agent = ureq::Agent::new_with_config(cfg.build());

    let mut current = initial_url.clone();
    let mut resp = None;
    for _ in 0..=5 {
        if cancel.load(Ordering::Relaxed) {
            return Err(("已取消下载。".into(), false));
        }
        if opts.disallow_private_targets {
            validate_public_url(&current).map_err(|e| (e, false))?;
        }
        let mut req = agent
            .get(current.as_str())
            .header("User-Agent", opts.user_agent);
        if let Some(accept) = opts.accept {
            let val = accept.trim();
            let val = val
                .strip_prefix("Accept:")
                .or_else(|| val.strip_prefix("accept:"))
                .unwrap_or(val)
                .trim();
            if !val.is_empty() {
                req = req.header("Accept", val);
            }
        }
        let r = req.call().map_err(|err| {
            let retryable = matches!(
                err,
                ureq::Error::HostNotFound
                    | ureq::Error::ConnectionFailed
                    | ureq::Error::Timeout(_)
                    | ureq::Error::Io(_)
                    | ureq::Error::InvalidProxyUrl
            );
            (err.to_string(), retryable)
        })?;
        let code = r.status().as_u16();
        if matches!(code, 301 | 302 | 303 | 307 | 308) {
            let Some(loc) = r.headers().get("location").and_then(|v| v.to_str().ok()) else {
                return Err(("Redirect response missing Location header".into(), false));
            };
            let next = current.join(loc).map_err(|e| (e.to_string(), false))?;
            if !matches!(next.scheme(), "http" | "https") {
                return Err((
                    crate::tr_format!(
                        "不支持的协议: {}",
                        "Unsupported protocol: {}",
                        next.scheme()
                    ),
                    false,
                ));
            }
            current = next;
            continue;
        }
        resp = Some(r);
        break;
    }

    let mut resp = resp.ok_or_else(|| ("Too many HTTP redirects".to_owned(), false))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err((format!("HTTP {status}"), false));
    }

    let total = resp.body().content_length();
    if let Some(len) = total {
        check_content_length(len, opts.max_bytes).map_err(|e| (e, false))?;
    }
    on_progress(0, total);

    let mut reader = resp.body_mut().as_reader();
    let mut buf = [0u8; 32768];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(("已取消下载。".into(), false));
        }
        let read = reader.read(&mut buf).map_err(|e| (e.to_string(), false))?;
        if read == 0 {
            break;
        }
        let next_written = writer
            .written
            .checked_add(read as u64)
            .ok_or_else(|| ("Size overflow".to_owned(), false))?;
        check_content_length(next_written, opts.max_bytes).map_err(|e| (e, false))?;
        writer
            .write_all(&buf[..read])
            .map_err(|e| (e.to_string(), false))?;
        on_progress(writer.written, total);
    }
    writer.flush().map_err(|e| (e.to_string(), false))?;
    Ok(())
}

#[cfg(windows)]
fn download_winhttp_once(
    url: &url::Url,
    opts: &HttpRequestOptions<'_>,
    access_type: windows::Win32::Networking::WinHttp::WINHTTP_ACCESS_TYPE,
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    writer: &mut dyn Write,
) -> Result<(), (String, bool)> {
    use std::ffi::c_void;
    use std::ptr;
    use windows::Win32::Networking::WinHttp::*;
    use windows::core::{Error, HRESULT, HSTRING, PCWSTR, w};

    struct HandleGuard(*mut c_void);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let retry_code = |err: &Error| -> bool {
        [
            ERROR_WINHTTP_CANNOT_CONNECT,
            ERROR_WINHTTP_CONNECTION_ERROR,
            ERROR_WINHTTP_TIMEOUT,
            ERROR_WINHTTP_NAME_NOT_RESOLVED,
            ERROR_WINHTTP_AUTODETECTION_FAILED,
            ERROR_WINHTTP_AUTO_PROXY_SERVICE_ERROR,
            ERROR_WINHTTP_BAD_AUTO_PROXY_SCRIPT,
            ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT,
        ]
        .into_iter()
        .any(|c| err.code() == HRESULT::from_win32(c))
    };
    let map_err = |e: Error| -> (String, bool) { (e.to_string(), retry_code(&e)) };

    if cancel.load(Ordering::Relaxed) {
        return Err((
            crate::tr_format!("已取消下载。", "Download cancelled."),
            false,
        ));
    }

    unsafe {
        let ua = HSTRING::from(opts.user_agent);
        let session = HandleGuard(WinHttpOpen(
            &ua,
            access_type,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(map_err(Error::from_win32()));
        }
        let (resolve_ms, connect_ms, send_ms, receive_ms) = opts.timeouts_ms;
        WinHttpSetTimeouts(session.0, resolve_ms, connect_ms, send_ms, receive_ms)
            .map_err(map_err)?;

        let mut current_url = url.clone();
        let req = 'request: {
            const MAX_REDIRECTS: usize = 5;
            for hop in 0..=MAX_REDIRECTS {
                if cancel.load(Ordering::Relaxed) {
                    return Err((
                        crate::tr_format!("已取消下载。", "Download cancelled."),
                        false,
                    ));
                }
                let host = current_url
                    .host_str()
                    .ok_or_else(|| {
                        (
                            crate::tr_format!(
                                "下载地址缺少主机名。",
                                "Download URL is missing a host."
                            ),
                            false,
                        )
                    })?
                    .trim_matches(['[', ']']);
                let port = current_url.port_or_known_default().ok_or_else(|| {
                    (
                        crate::tr_format!(
                            "下载地址端口无效。",
                            "Download URL has an invalid port."
                        ),
                        false,
                    )
                })?;
                let conn = HandleGuard(WinHttpConnect(session.0, &HSTRING::from(host), port, 0));
                if conn.0.is_null() {
                    return Err(map_err(Error::from_win32()));
                }

                let path = &current_url[url::Position::BeforePath..url::Position::AfterQuery];
                let flags = if current_url.scheme() == "https" {
                    WINHTTP_FLAG_SECURE
                } else {
                    WINHTTP_OPEN_REQUEST_FLAGS::default()
                };
                let req = HandleGuard(WinHttpOpenRequest(
                    conn.0,
                    w!("GET"),
                    &HSTRING::from(path),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    ptr::null(),
                    flags,
                ));
                if req.0.is_null() {
                    return Err(map_err(Error::from_win32()));
                }

                let policy_val = if opts.disallow_private_targets {
                    WINHTTP_OPTION_REDIRECT_POLICY_NEVER
                } else {
                    WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
                };
                let policy = policy_val.to_ne_bytes();
                WinHttpSetOption(Some(req.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy))
                    .map_err(map_err)?;

                if let Some(accept_hdr) = opts.accept {
                    let hdr_wide: Vec<u16> = accept_hdr.encode_utf16().chain(Some(0)).collect();
                    let _ = WinHttpAddRequestHeaders(
                        req.0,
                        &hdr_wide[..hdr_wide.len() - 1],
                        WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                    );
                }

                WinHttpSendRequest(req.0, None, None, 0, 0, 0).map_err(map_err)?;
                WinHttpReceiveResponse(req.0, ptr::null_mut()).map_err(map_err)?;

                let mut status = 0u32;
                let mut status_len = 4u32;
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    Some((&mut status as *mut u32).cast()),
                    &mut status_len,
                    ptr::null_mut(),
                )
                .map_err(map_err)?;

                if opts.disallow_private_targets && matches!(status, 301 | 302 | 303 | 307 | 308) {
                    if hop == MAX_REDIRECTS {
                        return Err((
                            crate::tr_format!("重定向次数过多。", "Too many HTTP redirects."),
                            false,
                        ));
                    }
                    let mut byte_len = 0u32;
                    let _ = WinHttpQueryHeaders(
                        req.0,
                        WINHTTP_QUERY_LOCATION,
                        PCWSTR::null(),
                        None,
                        &mut byte_len,
                        ptr::null_mut(),
                    );
                    if byte_len == 0 {
                        return Err((format!("HTTP {status}"), false));
                    }
                    let mut loc_buf = vec![0u16; (byte_len as usize).div_ceil(2) + 1];
                    WinHttpQueryHeaders(
                        req.0,
                        WINHTTP_QUERY_LOCATION,
                        PCWSTR::null(),
                        Some(loc_buf.as_mut_ptr().cast()),
                        &mut byte_len,
                        ptr::null_mut(),
                    )
                    .map_err(map_err)?;
                    let chars = (byte_len as usize / 2).min(loc_buf.len());
                    let location = String::from_utf16_lossy(&loc_buf[..chars]);
                    let next_url = current_url
                        .join(location.trim_end_matches('\0').trim())
                        .map_err(|e| (e.to_string(), false))?;
                    if current_url.scheme() == "https" && next_url.scheme() == "http" {
                        return Err((
                            crate::tr_format!(
                                "已阻止从 HTTPS 降级重定向到 HTTP。",
                                "Blocked HTTPS to HTTP redirect downgrade."
                            ),
                            false,
                        ));
                    }
                    validate_public_url(&next_url).map_err(|e| (e, false))?;
                    current_url = next_url;
                    continue;
                }

                if status != 200 {
                    return Err((format!("HTTP {status}"), false));
                }
                break 'request (conn, req);
            }
            unreachable!();
        };
        let (_conn_guard, req) = req;

        let mut content_len = 0u64;
        let mut cl_len = 8u32;
        let total = if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64,
            PCWSTR::null(),
            Some((&mut content_len as *mut u64).cast()),
            &mut cl_len,
            ptr::null_mut(),
        )
        .is_ok()
            && content_len > 0
        {
            check_content_length(content_len, opts.max_bytes).map_err(|e| (e, false))?;
            Some(content_len)
        } else {
            None
        };

        let mut received = 0u64;
        let mut wrote_any = false;
        let mut buf = [0u8; 32768];
        on_progress(0, total);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err((
                    crate::tr_format!("已取消下载。", "Download cancelled."),
                    false,
                ));
            }
            let mut read = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read).map_err(
                |e| {
                    let (msg, retryable) = map_err(e);
                    (msg, retryable && !wrote_any)
                },
            )?;
            if read == 0 {
                break;
            }
            received += read as u64;
            if received > opts.max_bytes {
                return Err((
                    crate::tr_format!(
                        "下载文件超出大小限制。",
                        "Downloaded file exceeds the size limit."
                    ),
                    false,
                ));
            }
            writer
                .write_all(&buf[..read as usize])
                .map_err(|e| (e.to_string(), false))?;
            wrote_any = true;
            on_progress(received, total);
        }
        writer.flush().map_err(|e| (e.to_string(), false))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_oversized_content_length_and_only_retries_at_zero_bytes() {
        assert!(check_content_length(1024, 1024).is_ok());
        assert!(check_content_length(1025, 1024).is_err());

        assert!(should_retry_direct(true, 0, false));
        assert!(!should_retry_direct(true, 16, false));
        assert!(!should_retry_direct(false, 0, false));
        assert!(!should_retry_direct(true, 0, true));
    }

    #[test]
    fn validates_public_urls_and_blocks_private_targets() {
        for bad in [
            "ftp://example.com/a.png",
            "http://localhost/a.png",
            "http://localhost./a.png",
            "http://sub.localhost./a.png",
            "http://printer.local./a.png",
            "http://127.0.0.1/a.png",
            "http://10.0.0.1/a.png",
            "http://172.16.5.4/a.png",
            "http://192.168.1.1/a.png",
            "http://169.254.169.254/latest/meta-data",
            "http://100.64.0.1/a.png",
            "http://0.0.0.0/a.png",
            "http://[::1]/a.png",
            "http://[::127.0.0.1]/a.png",
            "http://[::ffff:127.0.0.1]/a.png",
            "http://[::ffff:0:127.0.0.1]/a.png",
            "http://[64:ff9b:1::1]/a.png",
            "http://[fec0::1]/a.png",
            "http://[fe80::1]/a.png",
            "http://[fc00::1]/a.png",
        ] {
            let url = url::Url::parse(bad).unwrap();
            assert!(validate_public_url(&url).is_err(), "should block {bad}");
        }
        let ok = url::Url::parse("https://8.8.8.8/icon.png").unwrap();
        assert!(validate_public_url(&ok).is_ok());
    }
}
