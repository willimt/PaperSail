use crate::i18n::tr;
#[cfg(windows)]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_ERROR_BYTES: usize = 8 * 1024;
const MAX_JSON_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SSE_LINE_BYTES: usize = 1024 * 1024;
const MAX_RAW_SAMPLE_BYTES: usize = 4 * 1024;

#[derive(Default)]
pub(crate) struct CancelToken {
    cancelled: AtomicBool,
    #[cfg(windows)]
    active_handle: Mutex<Option<usize>>,
}

impl CancelToken {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    #[cfg(windows)]
    pub(crate) fn register_handle(&self, handle: *mut std::ffi::c_void) -> bool {
        let mut slot = self.active_handle.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_cancelled() {
            return false;
        }
        *slot = Some(handle as usize);
        true
    }

    #[cfg(windows)]
    pub(crate) fn take_handle(&self) -> Option<*mut std::ffi::c_void> {
        self.active_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .map(|raw| raw as *mut std::ffi::c_void)
    }

    pub(crate) fn cancel(&self) {
        #[cfg(windows)]
        {
            let handle = {
                let mut slot = self.active_handle.lock().unwrap_or_else(|e| e.into_inner());
                self.cancelled.store(true, Ordering::Release);
                slot.take()
            };
            if let Some(raw) = handle {
                unsafe {
                    let _ = windows::Win32::Networking::WinHttp::WinHttpCloseHandle(raw as *mut _);
                }
            }
        }
        #[cfg(not(windows))]
        {
            self.cancelled.store(true, Ordering::Release);
        }
    }
}

#[derive(Debug)]
pub(crate) enum HttpError {
    Cancelled,
    Failed(String),
}

pub(crate) fn validate_api_key_header(api_key: &str) -> Result<&str, String> {
    let trimmed = api_key.trim_matches([' ', '\t']);
    if trimmed.chars().any(|ch| !ch.is_ascii_graphic()) {
        return Err(tr("API 密钥包含无效的空白、非 ASCII 或控制字符。").into());
    }
    Ok(trimmed)
}

#[derive(Default)]
pub(crate) struct SseParser {
    pending: Vec<u8>,
    done: bool,
    saw_sse: bool,
}

impl SseParser {
    pub(crate) fn saw_sse(&self) -> bool {
        self.saw_sse
    }

    pub(crate) fn push_bytes(
        &mut self,
        bytes: &[u8],
        on_delta: &mut dyn FnMut(&str) -> bool,
    ) -> Result<bool, String> {
        if self.done {
            return Ok(true);
        }
        self.pending.extend_from_slice(bytes);
        while let Some(pos) = self.pending.iter().position(|&b| b == b'\n') {
            if pos > MAX_SSE_LINE_BYTES {
                return Err(tr("流式响应单行超出大小限制。").into());
            }
            let mut line_bytes: Vec<u8> = self.pending.drain(..=pos).collect();
            if line_bytes.last() == Some(&b'\n') {
                line_bytes.pop();
            }
            if line_bytes.last() == Some(&b'\r') {
                line_bytes.pop();
            }
            let line = String::from_utf8_lossy(&line_bytes);
            if self.process_line(line.as_ref(), on_delta)? {
                self.done = true;
                return Ok(true);
            }
        }
        if self.pending.len() > MAX_SSE_LINE_BYTES {
            return Err(tr("流式响应单行超出大小限制。").into());
        }
        Ok(false)
    }

    pub(crate) fn finish(&mut self, on_delta: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
        if self.done || self.pending.is_empty() {
            return Ok(());
        }
        if self.pending.len() > MAX_SSE_LINE_BYTES {
            return Err(tr("流式响应单行超出大小限制。").into());
        }
        let mut rest = std::mem::take(&mut self.pending);
        if rest.last() == Some(&b'\r') {
            rest.pop();
        }
        let line = String::from_utf8_lossy(&rest);
        let _ = self.process_line(line.as_ref(), on_delta)?;
        self.done = true;
        Ok(())
    }

    fn process_line(
        &mut self,
        line: &str,
        on_delta: &mut dyn FnMut(&str) -> bool,
    ) -> Result<bool, String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Ok(false);
        }
        if trimmed.starts_with(':') || trimmed.starts_with("event:") {
            self.saw_sse = true;
            return Ok(false);
        }
        let Some(data) = trimmed.strip_prefix("data:") else {
            return Ok(false);
        };
        self.saw_sse = true;
        let payload = data.trim_start();
        if payload == "[DONE]" {
            return Ok(true);
        }
        if payload.is_empty() {
            return Ok(false);
        }
        let value: serde_json::Value = serde_json::from_str(payload).map_err(|e| {
            crate::tr_format!("无法解析流式响应：{e}", "Invalid SSE JSON payload: {e}")
        })?;
        if let Some(err) = value
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
        {
            return Err(err.to_owned());
        }
        if let Some(delta) = value
            .get("choices")
            .and_then(|c| c.get(0))
            .and_then(|c| c.get("delta"))
            .and_then(|d| d.get("content"))
            .and_then(extract_content_text)
            && !delta.is_empty()
            && !on_delta(&delta)
        {
            return Ok(true);
        }
        Ok(false)
    }
}

fn extract_content_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Array(parts) => {
            let mut out = String::new();
            let mut found = false;
            for part in parts {
                if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                    out.push_str(text);
                    found = true;
                }
            }
            found.then_some(out)
        }
        _ => None,
    }
}

pub(crate) fn parse_non_stream_response(body: &[u8]) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_slice(body)
        .map_err(|e| crate::tr_format!("无法解析 AI 响应：{e}", "Invalid AI response JSON: {e}"))?;
    if let Some(err) = value
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
    {
        return Err(err.to_owned());
    }
    value
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(extract_content_text)
        .ok_or_else(|| {
            crate::tr_format!(
                "AI 响应中缺少 choices[0].message.content 字段。",
                "AI response is missing choices[0].message.content."
            )
        })
}

pub(crate) fn extract_api_error_message(body: &[u8]) -> Option<String> {
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) {
        if let Some(msg) = value
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(|m| m.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(msg.to_owned());
        }
        if let Some(msg) = value
            .get("message")
            .and_then(|m| m.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(msg.to_owned());
        }
    }
    let text = String::from_utf8_lossy(body);
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.starts_with('<') {
        None
    } else {
        Some(trimmed.chars().take(240).collect())
    }
}

fn format_http_status_error(status: u32, detail: Option<&str>) -> String {
    let suffix = detail
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!(" ({s})"))
        .unwrap_or_default();
    match status {
        401 | 403 => crate::tr_format!(
            "API 密钥无效或无权限（HTTP {status}）{suffix}",
            "Invalid API key or insufficient permissions (HTTP {status}){suffix}"
        ),
        404 => crate::tr_format!(
            "接口地址或模型未找到（HTTP 404）{suffix}",
            "Endpoint or model not found (HTTP 404){suffix}"
        ),
        429 => crate::tr_format!(
            "请求过于频繁或额度不足（HTTP 429）{suffix}",
            "Rate limit exceeded or quota exhausted (HTTP 429){suffix}"
        ),
        500..=599 => crate::tr_format!(
            "AI 服务端内部错误（HTTP {status}）{suffix}",
            "AI server error (HTTP {status}){suffix}"
        ),
        _ => crate::tr_format!(
            "请求失败（HTTP {status}）{suffix}",
            "Request failed (HTTP {status}){suffix}"
        ),
    }
}

pub(crate) enum PostResponse {
    Streamed { raw_sample: Vec<u8>, saw_sse: bool },
    Json(Vec<u8>),
}

#[cfg(windows)]
pub(crate) fn post_json(
    url: &url::Url,
    api_key: &str,
    body: &[u8],
    expect_stream: bool,
    timeout_secs: u16,
    cancel: &CancelToken,
    on_delta: &mut dyn FnMut(&str) -> bool,
) -> Result<PostResponse, HttpError> {
    use windows::Win32::Networking::WinHttp::*;

    let clean_key = validate_api_key_header(api_key).map_err(HttpError::Failed)?;

    let is_loopback = url
        .host_str()
        .map(|h| {
            let clean = h.trim_matches(['[', ']']);
            clean.eq_ignore_ascii_case("localhost") || clean == "127.0.0.1" || clean == "::1"
        })
        .unwrap_or(false);

    if is_loopback {
        return post_winhttp_once(
            url,
            clean_key,
            body,
            expect_stream,
            timeout_secs,
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            cancel,
            on_delta,
        )
        .map_err(|(err, _)| err);
    }

    match post_winhttp_once(
        url,
        clean_key,
        body,
        expect_stream,
        timeout_secs,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        cancel,
        on_delta,
    ) {
        Ok(res) => Ok(res),
        Err((first_err, retryable)) if retryable && !cancel.is_cancelled() => {
            match post_winhttp_once(
                url,
                clean_key,
                body,
                expect_stream,
                timeout_secs,
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                cancel,
                on_delta,
            ) {
                Ok(res) => Ok(res),
                Err((HttpError::Cancelled, _)) => Err(HttpError::Cancelled),
                Err(_) => Err(first_err),
            }
        }
        Err((err, _)) => Err(err),
    }
}

#[cfg(not(windows))]
pub(crate) fn post_json(
    url: &url::Url,
    api_key: &str,
    body: &[u8],
    expect_stream: bool,
    timeout_secs: u16,
    cancel: &CancelToken,
    on_delta: &mut dyn FnMut(&str) -> bool,
) -> Result<PostResponse, HttpError> {
    let clean_key = validate_api_key_header(api_key).map_err(HttpError::Failed)?;
    let is_loopback = url
        .host_str()
        .map(|h| {
            let clean = h.trim_matches(['[', ']']);
            clean.eq_ignore_ascii_case("localhost") || clean == "127.0.0.1" || clean == "::1"
        })
        .unwrap_or(false);

    if is_loopback {
        return post_ureq_once(
            url,
            clean_key,
            body,
            expect_stream,
            timeout_secs,
            false,
            cancel,
            on_delta,
        )
        .map_err(|(err, _)| err);
    }

    match post_ureq_once(
        url,
        clean_key,
        body,
        expect_stream,
        timeout_secs,
        true,
        cancel,
        on_delta,
    ) {
        Ok(res) => Ok(res),
        Err((first_err, retryable)) if retryable && !cancel.is_cancelled() => {
            match post_ureq_once(
                url,
                clean_key,
                body,
                expect_stream,
                timeout_secs,
                false,
                cancel,
                on_delta,
            ) {
                Ok(res) => Ok(res),
                Err((HttpError::Cancelled, _)) => Err(HttpError::Cancelled),
                Err(_) => Err(first_err),
            }
        }
        Err((err, _)) => Err(err),
    }
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
fn post_ureq_once(
    url: &url::Url,
    api_key: &str,
    body: &[u8],
    expect_stream: bool,
    timeout_secs: u16,
    use_proxy: bool,
    cancel: &CancelToken,
    on_delta: &mut dyn FnMut(&str) -> bool,
) -> Result<PostResponse, (HttpError, bool)> {
    use std::io::Read;
    use std::sync::Once;
    use std::time::Duration;
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

    static TLS_INIT: Once = Once::new();
    TLS_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });

    if cancel.is_cancelled() {
        return Err((HttpError::Cancelled, false));
    }

    let wait = Duration::from_secs(u64::from(timeout_secs.clamp(5, 600)));
    let mut cfg = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(12)))
        .timeout_send_body(Some(Duration::from_secs(12)))
        .timeout_recv_response(Some(wait))
        .timeout_recv_body(Some(wait))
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

    let mut req = agent
        .post(url.as_str())
        .header("User-Agent", "PaperSail")
        .header("Content-Type", "application/json")
        .header(
            "Accept",
            if expect_stream {
                "text/event-stream, application/json"
            } else {
                "application/json"
            },
        );
    if !api_key.is_empty() {
        req = req.header("Authorization", &format!("Bearer {api_key}"));
    }

    let mut resp = req.send(body).map_err(|err| {
        if cancel.is_cancelled() {
            return (HttpError::Cancelled, false);
        }
        let retryable = matches!(
            err,
            ureq::Error::HostNotFound
                | ureq::Error::ConnectionFailed
                | ureq::Error::Timeout(_)
                | ureq::Error::Io(_)
                | ureq::Error::InvalidProxyUrl
        );
        (HttpError::Failed(err.to_string()), retryable)
    })?;

    if cancel.is_cancelled() {
        return Err((HttpError::Cancelled, false));
    }

    let status = resp.status().as_u16();
    let mime = resp
        .body()
        .mime_type()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut reader = resp.body_mut().as_reader();
    let mut buf = [0u8; 8192];

    if !(200..300).contains(&status) {
        let mut err_body = Vec::new();
        while err_body.len() < MAX_ERROR_BYTES {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let take = n.min(MAX_ERROR_BYTES - err_body.len());
                    err_body.extend_from_slice(&buf[..take]);
                }
            }
        }
        if cancel.is_cancelled() {
            return Err((HttpError::Cancelled, false));
        }
        let detail = extract_api_error_message(&err_body);
        return Err((
            HttpError::Failed(format_http_status_error(
                u32::from(status),
                detail.as_deref(),
            )),
            false,
        ));
    }

    let is_sse = expect_stream && !mime.contains("application/json");
    if !is_sse {
        let mut out = Vec::new();
        while out.len() < MAX_JSON_RESPONSE_BYTES {
            if cancel.is_cancelled() {
                return Err((HttpError::Cancelled, false));
            }
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let take = n.min(MAX_JSON_RESPONSE_BYTES - out.len());
                    out.extend_from_slice(&buf[..take]);
                }
                Err(e) => {
                    if cancel.is_cancelled() {
                        return Err((HttpError::Cancelled, false));
                    }
                    return Err((HttpError::Failed(e.to_string()), false));
                }
            }
        }
        return Ok(PostResponse::Json(out));
    }

    let mut parser = SseParser::default();
    let mut raw_sample = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err((HttpError::Cancelled, false));
        }
        let read = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                if cancel.is_cancelled() {
                    return Err((HttpError::Cancelled, false));
                }
                return Err((HttpError::Failed(e.to_string()), false));
            }
        };
        let chunk = &buf[..read];
        if raw_sample.len() < MAX_RAW_SAMPLE_BYTES {
            let take = chunk.len().min(MAX_RAW_SAMPLE_BYTES - raw_sample.len());
            raw_sample.extend_from_slice(&chunk[..take]);
        }
        if parser
            .push_bytes(chunk, on_delta)
            .map_err(|e| (HttpError::Failed(e), false))?
        {
            return Ok(PostResponse::Streamed {
                raw_sample,
                saw_sse: parser.saw_sse(),
            });
        }
    }
    parser
        .finish(on_delta)
        .map_err(|e| (HttpError::Failed(e), false))?;
    Ok(PostResponse::Streamed {
        raw_sample,
        saw_sse: parser.saw_sse(),
    })
}

#[cfg(windows)]
mod async_winhttp {
    use std::ffi::c_void;
    use std::sync::{Arc, Condvar, Mutex};
    use windows::Win32::Networking::WinHttp::*;
    use windows::core::Error;

    pub(super) enum AsyncEvent {
        SendComplete,
        HeadersAvailable,
        ReadComplete(u32),
        Error(u32),
        Closed,
    }

    pub(super) struct AsyncState {
        event: Mutex<Option<AsyncEvent>>,
        cv: Condvar,
        closed: Mutex<bool>,
        closed_cv: Condvar,
    }

    impl AsyncState {
        pub(super) fn new() -> Arc<Self> {
            Arc::new(Self {
                event: Mutex::new(None),
                cv: Condvar::new(),
                closed: Mutex::new(false),
                closed_cv: Condvar::new(),
            })
        }

        pub(super) fn clear_event(&self) {
            *self.event.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }

        fn push_event(&self, ev: AsyncEvent) {
            let mut slot = self.event.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(*slot, Some(AsyncEvent::Closed)) {
                *slot = Some(ev);
            }
            self.cv.notify_all();
        }

        pub(super) fn wait_event(&self) -> AsyncEvent {
            let mut slot = self.event.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(ev) = slot.take() {
                    if matches!(ev, AsyncEvent::Closed) {
                        *slot = Some(AsyncEvent::Closed);
                        return AsyncEvent::Closed;
                    }
                    return ev;
                }
                if *self.closed.lock().unwrap_or_else(|e| e.into_inner()) {
                    return AsyncEvent::Closed;
                }
                slot = self.cv.wait(slot).unwrap_or_else(|e| e.into_inner());
            }
        }

        pub(super) fn wait_closed(&self) {
            let mut closed = self.closed.lock().unwrap_or_else(|e| e.into_inner());
            while !*closed {
                closed = self
                    .closed_cv
                    .wait(closed)
                    .unwrap_or_else(|e| e.into_inner());
            }
        }
    }

    pub(super) unsafe extern "system" fn status_callback(
        _handle: *mut c_void,
        context: usize,
        status: u32,
        status_info: *mut c_void,
        status_info_len: u32,
    ) {
        if context == 0 {
            return;
        }
        let state = unsafe { &*(context as *const AsyncState) };
        match status {
            WINHTTP_CALLBACK_STATUS_SENDREQUEST_COMPLETE => {
                state.push_event(AsyncEvent::SendComplete);
            }
            WINHTTP_CALLBACK_STATUS_HEADERS_AVAILABLE => {
                state.push_event(AsyncEvent::HeadersAvailable);
            }
            WINHTTP_CALLBACK_STATUS_READ_COMPLETE => {
                state.push_event(AsyncEvent::ReadComplete(status_info_len));
            }
            WINHTTP_CALLBACK_STATUS_REQUEST_ERROR => {
                let code = if !status_info.is_null() {
                    let info = unsafe { &*(status_info as *const WINHTTP_ASYNC_RESULT) };
                    info.dwError
                } else {
                    0
                };
                state.push_event(AsyncEvent::Error(code));
            }
            WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING => {
                {
                    let mut closed = state.closed.lock().unwrap_or_else(|e| e.into_inner());
                    *closed = true;
                    state.closed_cv.notify_all();
                }
                state.push_event(AsyncEvent::Closed);
                unsafe {
                    drop(Arc::from_raw(context as *const AsyncState));
                }
            }
            _ => {}
        }
    }

    pub(super) fn err_from_win32_code(code: u32) -> Error {
        if code == 0 {
            Error::from_win32()
        } else {
            windows::core::HRESULT::from_win32(code).into()
        }
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn post_winhttp_once(
    url: &url::Url,
    api_key: &str,
    body: &[u8],
    expect_stream: bool,
    timeout_secs: u16,
    access_type: windows::Win32::Networking::WinHttp::WINHTTP_ACCESS_TYPE,
    cancel: &CancelToken,
    on_delta: &mut dyn FnMut(&str) -> bool,
) -> Result<PostResponse, (HttpError, bool)> {
    use async_winhttp::{AsyncEvent, AsyncState, err_from_win32_code, status_callback};
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::Arc;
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

    struct AsyncRequest<'a> {
        handle: *mut c_void,
        cancel: &'a CancelToken,
        state: Arc<AsyncState>,
        callback_installed: bool,
        registered: bool,
    }
    impl Drop for AsyncRequest<'_> {
        fn drop(&mut self) {
            let owned = if self.registered {
                self.cancel.take_handle()
            } else if self.handle.is_null() {
                None
            } else {
                Some(self.handle)
            };
            if let Some(raw) = owned {
                unsafe {
                    let _ = WinHttpCloseHandle(raw);
                }
            }
            if self.callback_installed {
                self.state.wait_closed();
            }
        }
    }

    let retry_code = |err: &Error| -> bool {
        [
            ERROR_WINHTTP_CANNOT_CONNECT,
            ERROR_WINHTTP_CONNECTION_ERROR,
            ERROR_WINHTTP_NAME_NOT_RESOLVED,
            ERROR_WINHTTP_AUTODETECTION_FAILED,
            ERROR_WINHTTP_AUTO_PROXY_SERVICE_ERROR,
            ERROR_WINHTTP_BAD_AUTO_PROXY_SCRIPT,
            ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT,
        ]
        .into_iter()
        .any(|c| err.code() == HRESULT::from_win32(c))
    };
    let map_pre_send_err = |e: Error| -> (HttpError, bool) {
        if cancel.is_cancelled() {
            (HttpError::Cancelled, false)
        } else {
            (HttpError::Failed(e.to_string()), retry_code(&e))
        }
    };
    let map_post_send_err = |e: Error| -> (HttpError, bool) {
        if cancel.is_cancelled() {
            (HttpError::Cancelled, false)
        } else {
            (HttpError::Failed(e.to_string()), false)
        }
    };

    if cancel.is_cancelled() {
        return Err((HttpError::Cancelled, false));
    }

    let body_len = u32::try_from(body.len()).map_err(|_| {
        (
            HttpError::Failed(tr("请求内容过大，超出发送限制。").into()),
            false,
        )
    })?;
    let host = url
        .host_str()
        .ok_or_else(|| {
            (
                HttpError::Failed(crate::tr_format!(
                    "接口地址缺少主机名。",
                    "Endpoint URL is missing a host."
                )),
                false,
            )
        })?
        .trim_matches(['[', ']']);
    let port = url.port_or_known_default().ok_or_else(|| {
        (
            HttpError::Failed(crate::tr_format!(
                "接口地址端口无效。",
                "Endpoint URL has an invalid port."
            )),
            false,
        )
    })?;

    unsafe {
        let ua = HSTRING::from(concat!("PaperSail/", env!("CARGO_PKG_VERSION")));
        let session = HandleGuard(WinHttpOpen(
            &ua,
            access_type,
            PCWSTR::null(),
            PCWSTR::null(),
            WINHTTP_FLAG_ASYNC,
        ));
        if session.0.is_null() {
            return Err(map_pre_send_err(Error::from_win32()));
        }
        let receive_ms = (timeout_secs.clamp(5, 300) as i32) * 1_000;
        WinHttpSetTimeouts(session.0, 10_000, 15_000, 15_000, receive_ms)
            .map_err(map_pre_send_err)?;

        let conn = HandleGuard(WinHttpConnect(session.0, &HSTRING::from(host), port, 0));
        if conn.0.is_null() {
            return Err(map_pre_send_err(Error::from_win32()));
        }

        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        let flags = if url.scheme() == "https" {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS::default()
        };
        let raw_req = WinHttpOpenRequest(
            conn.0,
            w!("POST"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            flags,
        );
        if raw_req.is_null() {
            return Err(map_pre_send_err(Error::from_win32()));
        }

        // Buffers declared before AsyncRequest strictly outlive HANDLE_CLOSING.
        let mut buf = [0u8; 8192];
        let state = AsyncState::new();
        let mut req = AsyncRequest {
            handle: raw_req,
            cancel,
            state: state.clone(),
            callback_installed: false,
            registered: false,
        };

        let ctx_ptr = Arc::into_raw(state.clone());
        let ctx_val = ctx_ptr as usize;
        if let Err(e) = WinHttpSetOption(
            Some(req.handle),
            WINHTTP_OPTION_CONTEXT_VALUE,
            Some(&ctx_val.to_ne_bytes()),
        ) {
            drop(Arc::from_raw(ctx_ptr));
            return Err(map_pre_send_err(e));
        }

        let prev_cb = WinHttpSetStatusCallback(
            req.handle,
            Some(status_callback),
            WINHTTP_CALLBACK_FLAG_ALL_NOTIFICATIONS,
            0,
        );
        if prev_cb.is_some_and(|f| f as usize == usize::MAX) {
            let zero_ctx = 0usize;
            let _ = WinHttpSetOption(
                Some(req.handle),
                WINHTTP_OPTION_CONTEXT_VALUE,
                Some(&zero_ctx.to_ne_bytes()),
            );
            drop(Arc::from_raw(ctx_ptr));
            return Err(map_pre_send_err(Error::from_win32()));
        }
        req.callback_installed = true;

        if !cancel.register_handle(req.handle) {
            return Err((HttpError::Cancelled, false));
        }
        req.registered = true;

        let add_header = |hdr: &str| -> Result<(), (HttpError, bool)> {
            let wide: Vec<u16> = hdr.encode_utf16().chain(Some(0)).collect();
            WinHttpAddRequestHeaders(
                req.handle,
                &wide[..wide.len() - 1],
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            )
            .map_err(map_pre_send_err)
        };
        add_header("Content-Type: application/json; charset=utf-8")?;
        if expect_stream {
            add_header("Accept: text/event-stream, application/json")?;
        } else {
            add_header("Accept: application/json")?;
        }
        if !api_key.is_empty() {
            add_header(&format!("Authorization: Bearer {api_key}"))?;
        }

        if cancel.is_cancelled() {
            return Err((HttpError::Cancelled, false));
        }
        state.clear_event();
        WinHttpSendRequest(
            req.handle,
            None,
            Some(body.as_ptr().cast()),
            body_len,
            body_len,
            ctx_val,
        )
        .map_err(map_pre_send_err)?;
        match state.wait_event() {
            AsyncEvent::SendComplete => {}
            AsyncEvent::Error(code) => {
                return Err(map_pre_send_err(err_from_win32_code(code)));
            }
            AsyncEvent::Closed => return Err((HttpError::Cancelled, false)),
            _ => {
                return Err(map_pre_send_err(err_from_win32_code(
                    ERROR_WINHTTP_OPERATION_CANCELLED,
                )));
            }
        }

        if cancel.is_cancelled() {
            return Err((HttpError::Cancelled, false));
        }
        state.clear_event();
        WinHttpReceiveResponse(req.handle, ptr::null_mut()).map_err(map_post_send_err)?;
        match state.wait_event() {
            AsyncEvent::HeadersAvailable => {}
            AsyncEvent::Error(code) => {
                return Err(map_post_send_err(err_from_win32_code(code)));
            }
            AsyncEvent::Closed => return Err((HttpError::Cancelled, false)),
            _ => {
                return Err(map_post_send_err(err_from_win32_code(
                    ERROR_WINHTTP_OPERATION_CANCELLED,
                )));
            }
        }

        let mut status = 0u32;
        let mut status_len = 4u32;
        WinHttpQueryHeaders(
            req.handle,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_len,
            ptr::null_mut(),
        )
        .map_err(map_post_send_err)?;

        let read_chunk = |buf: &mut [u8]| -> Result<usize, HttpError> {
            if cancel.is_cancelled() {
                return Err(HttpError::Cancelled);
            }
            state.clear_event();
            WinHttpReadData(
                req.handle,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                ptr::null_mut(),
            )
            .map_err(|e| {
                if cancel.is_cancelled() {
                    HttpError::Cancelled
                } else {
                    HttpError::Failed(e.to_string())
                }
            })?;
            match state.wait_event() {
                AsyncEvent::ReadComplete(n) => Ok(n as usize),
                AsyncEvent::Error(code) => {
                    if cancel.is_cancelled() {
                        Err(HttpError::Cancelled)
                    } else {
                        Err(HttpError::Failed(err_from_win32_code(code).to_string()))
                    }
                }
                AsyncEvent::Closed => Err(HttpError::Cancelled),
                _ => Err(HttpError::Cancelled),
            }
        };

        if !(200..300).contains(&status) {
            let mut err_body = Vec::new();
            while err_body.len() < MAX_ERROR_BYTES {
                let Ok(read) = read_chunk(&mut buf) else {
                    break;
                };
                if read == 0 {
                    break;
                }
                let take = read.min(MAX_ERROR_BYTES - err_body.len());
                err_body.extend_from_slice(&buf[..take]);
            }
            if cancel.is_cancelled() {
                return Err((HttpError::Cancelled, false));
            }
            let detail = extract_api_error_message(&err_body);
            return Err((
                HttpError::Failed(format_http_status_error(status, detail.as_deref())),
                false,
            ));
        }

        let content_type = query_header_string(req.handle, WINHTTP_QUERY_CONTENT_TYPE)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_sse = expect_stream && !content_type.contains("application/json");
        if !is_sse {
            let mut out = Vec::new();
            while out.len() < MAX_JSON_RESPONSE_BYTES {
                let read = read_chunk(&mut buf).map_err(|e| (e, false))?;
                if read == 0 {
                    break;
                }
                let take = read.min(MAX_JSON_RESPONSE_BYTES - out.len());
                out.extend_from_slice(&buf[..take]);
            }
            return Ok(PostResponse::Json(out));
        }

        let mut parser = SseParser::default();
        let mut raw_sample = Vec::new();
        loop {
            let read = read_chunk(&mut buf).map_err(|e| (e, false))?;
            if read == 0 {
                break;
            }
            let chunk = &buf[..read];
            if raw_sample.len() < MAX_RAW_SAMPLE_BYTES {
                let take = chunk.len().min(MAX_RAW_SAMPLE_BYTES - raw_sample.len());
                raw_sample.extend_from_slice(&chunk[..take]);
            }
            if parser
                .push_bytes(chunk, on_delta)
                .map_err(|e| (HttpError::Failed(e), false))?
            {
                return Ok(PostResponse::Streamed {
                    raw_sample,
                    saw_sse: parser.saw_sse(),
                });
            }
        }
        parser
            .finish(on_delta)
            .map_err(|e| (HttpError::Failed(e), false))?;
        Ok(PostResponse::Streamed {
            raw_sample,
            saw_sse: parser.saw_sse(),
        })
    }
}

#[cfg(windows)]
unsafe fn query_header_string(req: *mut std::ffi::c_void, info_level: u32) -> Option<String> {
    use std::ptr;
    use windows::Win32::Networking::WinHttp::WinHttpQueryHeaders;
    use windows::core::PCWSTR;

    let mut byte_len = 0u32;
    let _ = unsafe {
        WinHttpQueryHeaders(
            req,
            info_level,
            PCWSTR::null(),
            None,
            &mut byte_len,
            ptr::null_mut(),
        )
    };
    if byte_len == 0 || byte_len > 8192 {
        return None;
    }
    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2) + 1];
    unsafe {
        WinHttpQueryHeaders(
            req,
            info_level,
            PCWSTR::null(),
            Some(buf.as_mut_ptr().cast()),
            &mut byte_len,
            ptr::null_mut(),
        )
        .ok()?;
    }
    let chars = (byte_len as usize / 2).min(buf.len());
    Some(
        String::from_utf16_lossy(&buf[..chars])
            .trim_end_matches('\0')
            .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parser_handles_split_utf8_comments_null_deltas_and_done() {
        let mut parser = SseParser::default();
        let stream = concat!(
            ": keep-alive\n",
            "event: message\n",
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":null}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"你好，\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\n\n",
            "data: [DONE]\n"
        )
        .as_bytes();

        let mut collected = String::new();
        let mut finished = false;
        for chunk in stream.chunks(5) {
            if parser
                .push_bytes(chunk, &mut |delta| {
                    collected.push_str(delta);
                    true
                })
                .unwrap()
            {
                finished = true;
                break;
            }
        }
        assert!(finished);
        assert!(parser.saw_sse());
        assert_eq!(collected, "你好，世界");
    }

    #[test]
    fn sse_parser_rejects_oversized_lines() {
        let mut parser = SseParser::default();
        let big = vec![b'a'; MAX_SSE_LINE_BYTES + 1];
        assert!(parser.push_bytes(&big, &mut |_| true).is_err());
    }

    #[test]
    fn validates_api_key_header_against_control_and_non_ascii_chars() {
        assert_eq!(validate_api_key_header("  sk-123  ").unwrap(), "sk-123");
        assert!(validate_api_key_header("sk-123\r\nX-Evil: 1").is_err());
        assert!(validate_api_key_header("sk-123\n").is_err());
        assert!(validate_api_key_header("sk-123\0").is_err());
        assert!(validate_api_key_header("sk-123\x07").is_err());
        assert!(validate_api_key_header("sk-123 456").is_err());
        assert!(validate_api_key_header("sk-密钥").is_err());
    }

    #[test]
    fn parses_non_stream_json_and_extracts_error_messages() {
        let ok_body = br#"{"choices":[{"message":{"content":"Translated text"}}]}"#;
        assert_eq!(
            parse_non_stream_response(ok_body).unwrap(),
            "Translated text"
        );

        let err_body =
            br#"{"error":{"message":"Incorrect API key provided","type":"invalid_request_error"}}"#;
        assert_eq!(
            extract_api_error_message(err_body).as_deref(),
            Some("Incorrect API key provided")
        );
        assert!(parse_non_stream_response(err_body).is_err());

        let array_body = br#"{"choices":[{"message":{"content":[{"type":"text","text":"Part 1 "},{"type":"text","text":"Part 2"}]}}]}"#;
        assert_eq!(
            parse_non_stream_response(array_body).unwrap(),
            "Part 1 Part 2"
        );
    }

    #[test]
    fn sse_parser_supports_array_content_parts() {
        let mut parser = SseParser::default();
        let stream = b"data: {\"choices\":[{\"delta\":{\"content\":[{\"type\":\"text\",\"text\":\"Hello \"},{\"type\":\"text\",\"text\":\"world\"}]}}]}\n\ndata: [DONE]\n";
        let mut collected = String::new();
        assert!(
            parser
                .push_bytes(stream, &mut |delta| {
                    collected.push_str(delta);
                    true
                })
                .unwrap()
        );
        assert!(parser.saw_sse());
        assert_eq!(collected, "Hello world");
    }

    #[test]
    fn sse_parser_marks_empty_content_stream_as_sse() {
        let mut parser = SseParser::default();
        let stream =
            b"data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\ndata: [DONE]\n";
        let mut collected = String::new();
        assert!(
            parser
                .push_bytes(stream, &mut |delta| {
                    collected.push_str(delta);
                    true
                })
                .unwrap()
        );
        assert!(parser.saw_sse());
        assert!(collected.is_empty());
    }

    #[test]
    fn cancel_token_rejects_registration_after_cancel_and_tracks_ownership() {
        let token = CancelToken::new();
        assert!(!token.is_cancelled());

        #[cfg(windows)]
        {
            let fake_ptr = std::ptr::dangling_mut::<std::ffi::c_void>();
            assert!(token.register_handle(fake_ptr));
            assert_eq!(token.take_handle(), Some(fake_ptr));
            assert_eq!(token.take_handle(), None);

            token.cancel();
            assert!(token.is_cancelled());
            assert!(!token.register_handle(fake_ptr));
            assert_eq!(token.take_handle(), None);
        }
        #[cfg(not(windows))]
        {
            token.cancel();
            assert!(token.is_cancelled());
        }
    }
}
