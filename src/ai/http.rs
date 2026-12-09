use crate::i18n::tr;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_ERROR_BYTES: usize = 8 * 1024;
const MAX_JSON_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SSE_LINE_BYTES: usize = 1024 * 1024;
const MAX_RAW_SAMPLE_BYTES: usize = 4 * 1024;

#[derive(Default)]
pub(crate) struct CancelToken {
    cancelled: AtomicBool,
}

impl CancelToken {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

#[derive(Debug)]
pub(crate) enum HttpError {
    Cancelled,
    Failed(String),
}

pub(crate) fn validate_api_key_header(api_key: &str) -> Result<&str, String> {
    if api_key.chars().any(|ch| matches!(ch, '\r' | '\n' | '\0')) {
        return Err(tr("API 密钥包含无效的换行或控制字符。").into());
    }
    Ok(api_key.trim())
}

#[derive(Default)]
pub(crate) struct SseParser {
    pending: Vec<u8>,
    done: bool,
}

impl SseParser {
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
        &self,
        line: &str,
        on_delta: &mut dyn FnMut(&str) -> bool,
    ) -> Result<bool, String> {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(':') {
            return Ok(false);
        }
        let Some(data) = trimmed.strip_prefix("data:") else {
            return Ok(false);
        };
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
    Streamed(Vec<u8>),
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
        Err((_, retryable)) if retryable && !cancel.is_cancelled() => post_winhttp_once(
            url,
            clean_key,
            body,
            expect_stream,
            timeout_secs,
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            cancel,
            on_delta,
        )
        .map_err(|(err, _)| err),
        Err((err, _)) => Err(err),
    }
}

#[cfg(not(windows))]
pub(crate) fn post_json(
    _url: &url::Url,
    _api_key: &str,
    _body: &[u8],
    _expect_stream: bool,
    _timeout_secs: u16,
    _cancel: &CancelToken,
    _on_delta: &mut dyn FnMut(&str) -> bool,
) -> Result<PostResponse, HttpError> {
    Err(HttpError::Failed(crate::tr_format!(
        "当前仅支持在 Windows 上使用 WinHTTP 请求 AI 接口。",
        "AI requests via WinHTTP are only supported on Windows."
    )))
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
    let map_err = |e: Error| -> (HttpError, bool) {
        if cancel.is_cancelled() {
            (HttpError::Cancelled, false)
        } else {
            (HttpError::Failed(e.to_string()), retry_code(&e))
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
            0,
        ));
        if session.0.is_null() {
            return Err(map_err(Error::from_win32()));
        }
        let receive_ms = (timeout_secs.clamp(5, 300) as i32) * 1_000;
        WinHttpSetTimeouts(session.0, 10_000, 15_000, 15_000, receive_ms).map_err(map_err)?;

        let conn = HandleGuard(WinHttpConnect(session.0, &HSTRING::from(host), port, 0));
        if conn.0.is_null() {
            return Err(map_err(Error::from_win32()));
        }

        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        let flags = if url.scheme() == "https" {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS::default()
        };
        let req = HandleGuard(WinHttpOpenRequest(
            conn.0,
            w!("POST"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            flags,
        ));
        if req.0.is_null() {
            return Err(map_err(Error::from_win32()));
        }

        let add_header = |hdr: &str| {
            let wide: Vec<u16> = hdr.encode_utf16().chain(Some(0)).collect();
            let _ = WinHttpAddRequestHeaders(
                req.0,
                &wide[..wide.len() - 1],
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        };
        add_header("Content-Type: application/json; charset=utf-8");
        if expect_stream {
            add_header("Accept: text/event-stream, application/json");
        } else {
            add_header("Accept: application/json");
        }
        if !api_key.is_empty() {
            add_header(&format!("Authorization: Bearer {api_key}"));
        }

        if cancel.is_cancelled() {
            return Err((HttpError::Cancelled, false));
        }
        WinHttpSendRequest(
            req.0,
            None,
            Some(body.as_ptr().cast()),
            body_len,
            body_len,
            0,
        )
        .map_err(map_err)?;
        if cancel.is_cancelled() {
            return Err((HttpError::Cancelled, false));
        }
        WinHttpReceiveResponse(req.0, ptr::null_mut()).map_err(map_err)?;
        if cancel.is_cancelled() {
            return Err((HttpError::Cancelled, false));
        }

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

        if !(200..300).contains(&status) {
            let err_body = read_bounded(req.0, MAX_ERROR_BYTES, cancel).unwrap_or_default();
            if cancel.is_cancelled() {
                return Err((HttpError::Cancelled, false));
            }
            let detail = extract_api_error_message(&err_body);
            return Err((
                HttpError::Failed(format_http_status_error(status, detail.as_deref())),
                false,
            ));
        }

        let content_type = query_header_string(req.0, WINHTTP_QUERY_CONTENT_TYPE)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_sse = expect_stream && !content_type.contains("application/json");
        if !is_sse {
            let bytes =
                read_bounded(req.0, MAX_JSON_RESPONSE_BYTES, cancel).map_err(|e| (e, false))?;
            return Ok(PostResponse::Json(bytes));
        }

        let mut parser = SseParser::default();
        let mut raw_sample = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            if cancel.is_cancelled() {
                return Err((HttpError::Cancelled, false));
            }
            let mut read = 0u32;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read).map_err(
                |e| {
                    if cancel.is_cancelled() {
                        (HttpError::Cancelled, false)
                    } else {
                        (HttpError::Failed(e.to_string()), false)
                    }
                },
            )?;
            if read == 0 {
                break;
            }
            let chunk = &buf[..read as usize];
            if raw_sample.len() < MAX_RAW_SAMPLE_BYTES {
                let take = chunk.len().min(MAX_RAW_SAMPLE_BYTES - raw_sample.len());
                raw_sample.extend_from_slice(&chunk[..take]);
            }
            if parser
                .push_bytes(chunk, on_delta)
                .map_err(|e| (HttpError::Failed(e), false))?
            {
                return Ok(PostResponse::Streamed(raw_sample));
            }
        }
        parser
            .finish(on_delta)
            .map_err(|e| (HttpError::Failed(e), false))?;
        Ok(PostResponse::Streamed(raw_sample))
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

#[cfg(windows)]
unsafe fn read_bounded(
    req: *mut std::ffi::c_void,
    limit: usize,
    cancel: &CancelToken,
) -> Result<Vec<u8>, HttpError> {
    use windows::Win32::Networking::WinHttp::WinHttpReadData;

    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    while out.len() < limit {
        if cancel.is_cancelled() {
            return Err(HttpError::Cancelled);
        }
        let mut read = 0u32;
        unsafe {
            WinHttpReadData(req, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read).map_err(
                |e| {
                    if cancel.is_cancelled() {
                        HttpError::Cancelled
                    } else {
                        HttpError::Failed(e.to_string())
                    }
                },
            )?;
        }
        if read == 0 {
            break;
        }
        let take = (read as usize).min(limit - out.len());
        out.extend_from_slice(&buf[..take]);
    }
    Ok(out)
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
        assert_eq!(collected, "你好，世界");
    }

    #[test]
    fn sse_parser_rejects_oversized_lines() {
        let mut parser = SseParser::default();
        let big = vec![b'a'; MAX_SSE_LINE_BYTES + 1];
        assert!(parser.push_bytes(&big, &mut |_| true).is_err());
    }

    #[test]
    fn validates_api_key_header_against_control_chars() {
        assert_eq!(validate_api_key_header("  sk-123  ").unwrap(), "sk-123");
        assert!(validate_api_key_header("sk-123\r\nX-Evil: 1").is_err());
        assert!(validate_api_key_header("sk-123\n").is_err());
        assert!(validate_api_key_header("sk-123\0").is_err());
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
        assert_eq!(collected, "Hello world");
    }
}
