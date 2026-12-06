use super::{CheckError, Route};
use crate::i18n::tr;
use std::{ffi::c_void, ptr};
use url::Url;
use windows::{
    Win32::Networking::WinHttp::*,
    core::{Error, HRESULT, HSTRING, PCWSTR, w},
};

impl From<Error> for CheckError {
    fn from(error: Error) -> Self {
        let retry_direct = [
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
        .any(|code| error.code() == HRESULT::from_win32(code));
        let message = if retry_direct {
            crate::tr_format!(
                "无法连接更新服务器（0x{:08X}）",
                "Could not connect to the update server (0x{:08X})",
                error.code().0 as u32
            )
        } else {
            error.to_string()
        };
        Self {
            message,
            retry_direct,
            http_status: None,
        }
    }
}

struct Internet(*mut c_void);

impl Internet {
    fn new(raw: *mut c_void) -> Result<Self, Error> {
        if raw.is_null() {
            Err(Error::from_win32())
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

pub(crate) struct Client {
    connection: Internet,
    _session: Internet,
    secure: bool,
    origin: (String, String, Option<u16>),
}

impl Client {
    pub(crate) fn new(url: &Url, route: Route) -> Result<Self, CheckError> {
        unsafe {
            let session = Internet::new(WinHttpOpen(
                w!("PaperSail"),
                match route {
                    Route::System => WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    Route::Direct => WINHTTP_ACCESS_TYPE_NO_PROXY,
                },
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 8000, 12000, 12000, 20000)?;
            let host = url
                .host_str()
                .ok_or_else(|| tr("更新源缺少主机名").to_owned())?
                .trim_matches(['[', ']']);
            let port = url
                .port_or_known_default()
                .ok_or_else(|| tr("无效的更新端口").to_owned())?;
            let connection =
                Internet::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
            Ok(Self {
                connection,
                _session: session,
                secure: url.scheme() == "https",
                origin: (
                    url.scheme().to_ascii_lowercase(),
                    host.to_ascii_lowercase(),
                    Some(port),
                ),
            })
        }
    }

    pub(crate) fn matches_origin(&self, url: &Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
        let port = url.port_or_known_default();
        self.origin.0 == url.scheme().to_ascii_lowercase()
            && self.origin.1 == host
            && self.origin.2 == port
    }

    pub(super) fn get(&self, url: &Url, limit: usize) -> Result<Vec<u8>, CheckError> {
        let mut out = Vec::new();
        self.get_chunks(url, limit, |chunk| {
            out.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(out)
    }

    pub(crate) fn get_chunks(
        &self,
        url: &Url,
        limit: usize,
        mut consume: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), CheckError> {
        if !self.matches_origin(url) {
            return Err(tr("更新资源地址超出允许的源范围。").to_owned().into());
        }
        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        unsafe {
            let flags = if self.secure {
                WINHTTP_FLAG_SECURE
            } else {
                WINHTTP_OPEN_REQUEST_FLAGS::default()
            };
            let request = Internet::new(WinHttpOpenRequest(
                self.connection.0,
                w!("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                flags,
            ))?;
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_REDIRECT_POLICY,
                Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()),
            )?;
            WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(request.0, ptr::null_mut())?;
            let mut status = 0u32;
            let mut size = 4u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut status as *mut u32).cast()),
                &mut size,
                ptr::null_mut(),
            )?;
            if status != 200 {
                let message = if status == 404 {
                    tr("仓库尚未提供请求的文件（HTTP 404）").to_owned()
                } else {
                    crate::tr_format!(
                        "下载服务器返回 HTTP {status}",
                        "Download server returned HTTP {status}"
                    )
                };
                return Err(CheckError {
                    message,
                    retry_direct: false,
                    http_status: Some(status),
                });
            }
            let mut received = 0;
            let mut buf = [0u8; 32768];
            loop {
                let mut read = 0;
                WinHttpReadData(
                    request.0,
                    buf.as_mut_ptr().cast(),
                    buf.len() as u32,
                    &mut read,
                )?;
                if read == 0 {
                    return Ok(());
                }
                received += read as usize;
                if received > limit {
                    return Err(tr("下载超过声明的大小").to_owned().into());
                }
                consume(&buf[..read as usize])?;
            }
        }
    }
}
