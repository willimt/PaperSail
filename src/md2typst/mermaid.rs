use super::MermaidThemeId;
use super::parser::MermaidBlock;
use flate2::read::GzDecoder;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tungstenite::Message;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
mod win_job {
    use std::ffi::c_void;
    use std::ptr;

    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;

    #[repr(C)]
    #[derive(Default)]
    struct BasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimitInformation {
        basic_limit_information: BasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(lp_job_attributes: *const c_void, lp_name: *const u16) -> *mut c_void;
        fn SetInformationJobObject(
            h_job: *mut c_void,
            info_class: u32,
            lp_info: *const c_void,
            cb_info_len: u32,
        ) -> i32;
        fn AssignProcessToJobObject(h_job: *mut c_void, h_process: *mut c_void) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    pub(super) struct JobHandle(*mut c_void);
    // Win32 HANDLEs can be sent and closed from any thread.
    unsafe impl Send for JobHandle {}

    impl Drop for JobHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    pub(super) fn attach(child: &std::process::Child) -> Option<JobHandle> {
        use std::os::windows::io::AsRawHandle;
        unsafe {
            let job = CreateJobObjectW(ptr::null(), ptr::null());
            if job.is_null() {
                return None;
            }
            let guard = JobHandle(job);
            let mut info = ExtendedLimitInformation::default();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                (&raw const info).cast(),
                std::mem::size_of::<ExtendedLimitInformation>() as u32,
            ) == 0
            {
                return None;
            }
            if AssignProcessToJobObject(job, child.as_raw_handle()) == 0 {
                return None;
            }
            Some(guard)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedMermaid {
    pub id: String,
    pub file_name: String,
    pub width: u32,
    pub height: u32,
    pub print_width_percent: u8,
}

#[derive(Clone, Debug)]
pub struct MermaidRenderOutput {
    pub rendered: HashMap<String, RenderedMermaid>,
    pub warnings: Vec<String>,
}

pub fn print_width_percent(width: u32, height: u32) -> u8 {
    if width == 0 {
        return 100;
    }
    let ratio = height as f64 / width as f64;
    if ratio > 1.85 {
        72
    } else if ratio > 1.45 {
        86
    } else if ratio > 1.20 {
        94
    } else {
        100
    }
}

pub fn theme_variables(theme: MermaidThemeId) -> Value {
    match theme {
        MermaidThemeId::FormalBlue => json!({
            "fontFamily": "\"Noto Sans CJK SC\", \"Microsoft YaHei\", sans-serif",
            "fontSize": "15px",
            "primaryColor": "#f3f6fa",
            "primaryBorderColor": "#b6c5d6",
            "primaryTextColor": "#1a1a1a",
            "secondaryColor": "#e6eef7",
            "secondaryBorderColor": "#1f4e79",
            "tertiaryColor": "#ffffff",
            "tertiaryBorderColor": "#9fb3c8",
            "lineColor": "#5b6b7c",
            "textColor": "#1a1a1a",
            "edgeLabelBackground": "#ffffff",
            "clusterBkg": "#f7f9fb",
            "clusterBorder": "#9fb3c8"
        }),
        MermaidThemeId::ModernIndigo => json!({
            "fontFamily": "\"PingFang SC\", \"Noto Sans CJK SC\", \"Microsoft YaHei\", \"Segoe UI\", sans-serif",
            "fontSize": "15px",
            "primaryColor": "#eff6ff",
            "primaryBorderColor": "#93c5fd",
            "primaryTextColor": "#0f172a",
            "secondaryColor": "#eef2ff",
            "secondaryBorderColor": "#2563eb",
            "tertiaryColor": "#ffffff",
            "tertiaryBorderColor": "#cbd5e1",
            "lineColor": "#475569",
            "textColor": "#0f172a",
            "edgeLabelBackground": "#ffffff",
            "clusterBkg": "#f8fafc",
            "clusterBorder": "#cbd5e1"
        }),
        MermaidThemeId::ClaudeWarm => json!({
            "fontFamily": "\"PingFang SC\", \"Noto Sans CJK SC\", \"Microsoft YaHei\", \"Segoe UI\", sans-serif",
            "fontSize": "15px",
            "primaryColor": "#f2efe7",
            "primaryBorderColor": "#c5beb3",
            "primaryTextColor": "#1e1d1b",
            "secondaryColor": "#f7e8e1",
            "secondaryBorderColor": "#c96a4b",
            "tertiaryColor": "#faf9f5",
            "tertiaryBorderColor": "#d6cfc3",
            "lineColor": "#6d675f",
            "textColor": "#1e1d1b",
            "edgeLabelBackground": "#faf9f5",
            "clusterBkg": "#f5f2ea",
            "clusterBorder": "#d6cfc3"
        }),
        MermaidThemeId::CleanSlate => json!({
            "fontFamily": "\"PingFang SC\", \"Noto Sans CJK SC\", \"Microsoft YaHei\", \"Segoe UI\", sans-serif",
            "fontSize": "15px",
            "primaryColor": "#eff3f2",
            "primaryBorderColor": "#b8c4c0",
            "primaryTextColor": "#171c1b",
            "secondaryColor": "#e6f0ee",
            "secondaryBorderColor": "#3a6b68",
            "tertiaryColor": "#fafaf7",
            "tertiaryBorderColor": "#d5ddd9",
            "lineColor": "#5c6865",
            "textColor": "#171c1b",
            "edgeLabelBackground": "#fafaf7",
            "clusterBkg": "#f2f4f2",
            "clusterBorder": "#d2dad6"
        }),
        MermaidThemeId::InkVermilion => json!({
            "fontFamily": "\"PingFang SC\", \"Noto Sans CJK SC\", \"Microsoft YaHei\", \"Segoe UI\", sans-serif",
            "fontSize": "15px",
            "primaryColor": "#f4f1e8",
            "primaryBorderColor": "#d6d2c7",
            "primaryTextColor": "#272d2c",
            "secondaryColor": "#f5e8e6",
            "secondaryBorderColor": "#a6392d",
            "tertiaryColor": "#faf8f0",
            "tertiaryBorderColor": "#d6d2c7",
            "lineColor": "#615f56",
            "textColor": "#272d2c",
            "edgeLabelBackground": "#faf8f0",
            "clusterBkg": "#f3f1e9",
            "clusterBorder": "#d6d2c7"
        }),
        MermaidThemeId::ResearchBurgundy => json!({
            "fontFamily": "\"PingFang SC\", \"Noto Sans CJK SC\", \"Microsoft YaHei\", \"Segoe UI\", sans-serif",
            "fontSize": "15px",
            "primaryColor": "#f7f6f7",
            "primaryBorderColor": "#d7d1d4",
            "primaryTextColor": "#211d22",
            "secondaryColor": "#f5eaee",
            "secondaryBorderColor": "#78233f",
            "tertiaryColor": "#ffffff",
            "tertiaryBorderColor": "#d7d1d4",
            "lineColor": "#5f5960",
            "textColor": "#211d22",
            "edgeLabelBackground": "#ffffff",
            "clusterBkg": "#f7f6f7",
            "clusterBorder": "#d7d1d4"
        }),
        MermaidThemeId::FieldMoss => json!({
            "fontFamily": "\"PingFang SC\", \"Noto Sans CJK SC\", \"Microsoft YaHei\", \"Segoe UI\", sans-serif",
            "fontSize": "15px",
            "primaryColor": "#f2f6f0",
            "primaryBorderColor": "#c2d3c4",
            "primaryTextColor": "#233425",
            "secondaryColor": "#eaf2eb",
            "secondaryBorderColor": "#37603a",
            "tertiaryColor": "#fbfbf4",
            "tertiaryBorderColor": "#c2d3c4",
            "lineColor": "#566250",
            "textColor": "#233425",
            "edgeLabelBackground": "#fbfbf4",
            "clusterBkg": "#f2f6f0",
            "clusterBorder": "#c2d3c4"
        }),
    }
}

pub fn theme_postprocess_palette(theme: MermaidThemeId) -> Value {
    match theme {
        MermaidThemeId::ClaudeWarm => json!({
            "accentFill": "#f7e8e1",
            "accentStroke": "#c96a4b",
            "lineColor": "#6d675f",
            "backEdgeColor": "#b85a3a",
            "labelColor": "#b05538",
            "labelBg": "#faf9f5",
            "textColor": "#1e1d1b"
        }),
        MermaidThemeId::CleanSlate => json!({
            "accentFill": "#e6f0ee",
            "accentStroke": "#3a6b68",
            "lineColor": "#5c6865",
            "backEdgeColor": "#a84b42",
            "labelColor": "#2a5250",
            "labelBg": "#fafaf7",
            "textColor": "#171c1b"
        }),
        MermaidThemeId::FormalBlue => json!({
            "accentFill": "#e6eef7",
            "accentStroke": "#1f4e79",
            "lineColor": "#5b6b7c",
            "backEdgeColor": "#9b1c1c",
            "labelColor": "#1f4e79",
            "labelBg": "#ffffff",
            "textColor": "#1a1a1a"
        }),
        MermaidThemeId::ModernIndigo => json!({
            "accentFill": "#eef2ff",
            "accentStroke": "#2563eb",
            "lineColor": "#475569",
            "backEdgeColor": "#dc2626",
            "labelColor": "#1e40af",
            "labelBg": "#ffffff",
            "textColor": "#0f172a"
        }),
        MermaidThemeId::InkVermilion => json!({
            "accentFill": "#f5e8e6",
            "accentStroke": "#a6392d",
            "lineColor": "#615f56",
            "backEdgeColor": "#8c2b22",
            "labelColor": "#a6392d",
            "labelBg": "#faf8f0",
            "textColor": "#272d2c"
        }),
        MermaidThemeId::ResearchBurgundy => json!({
            "accentFill": "#f5eaee",
            "accentStroke": "#78233f",
            "lineColor": "#5f5960",
            "backEdgeColor": "#9b1c1c",
            "labelColor": "#78233f",
            "labelBg": "#ffffff",
            "textColor": "#211d22"
        }),
        MermaidThemeId::FieldMoss => json!({
            "accentFill": "#eaf2eb",
            "accentStroke": "#37603a",
            "lineColor": "#566250",
            "backEdgeColor": "#973c34",
            "labelColor": "#37603a",
            "labelBg": "#fbfbf4",
            "textColor": "#233425"
        }),
    }
}

pub fn theme_init_config(theme: MermaidThemeId) -> Value {
    let vars = theme_variables(theme);
    let pal = theme_postprocess_palette(theme);
    let label_color = pal["labelColor"].as_str().unwrap_or("#1f4e79");
    let text_color = pal["textColor"].as_str().unwrap_or("#1a1a1a");
    let theme_css = format!(
        ".edgeLabel, .edgeLabel p, .edgeLabel span, .edgeLabel .labelBkg, .edgeLabel div {{ \
         color: {label_color} !important; font-size: 14px !important; font-weight: 500 !important; \
         border: none !important; outline: none !important; box-shadow: none !important; }} \
         .edgeLabel rect, .edgeLabel .background {{ \
         stroke: none !important; stroke-width: 0 !important; opacity: 1 !important; }} \
         .flowchart-link {{ stroke-width: 1.35px !important; stroke-linecap: round; stroke-linejoin: round; }} \
         .node .label, .nodeLabel {{ color: {text_color}; font-weight: 400; }}"
    );
    json!({
        "startOnLoad": false,
        "theme": "base",
        "securityLevel": "strict",
        "themeVariables": vars,
        "flowchart": {
            "htmlLabels": true,
            "useMaxWidth": false,
            "curve": "basis",
            "nodeSpacing": 36,
            "rankSpacing": 28,
            "padding": 12,
            "diagramPadding": 12,
            "wrappingWidth": 220
        },
        "themeCSS": theme_css
    })
}

const EMBEDDED_MERMAID_GZ: &[u8] = include_bytes!("../../assets/mermaid/mermaid.min.js.gz");

pub fn load_mermaid_script() -> Result<String, String> {
    let mut candidates = Vec::new();
    if let Some(env_path) = std::env::var_os("PAPERSAIL_MERMAID_JS") {
        candidates.push(PathBuf::from(env_path));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        candidates.push(exe_dir.join("tools").join("mermaid.min.js.gz"));
        candidates.push(
            crate::update::install_root(exe_dir)
                .join("tools")
                .join("mermaid.min.js.gz"),
        );
    }
    if let Ok(data_dir) = crate::preferences::data_dir() {
        candidates.push(data_dir.join("tools").join("mermaid.min.js.gz"));
    }
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("mermaid")
            .join("mermaid.min.js.gz"),
    );

    for path in candidates {
        if !path.is_file() {
            continue;
        }
        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gz"))
        {
            let mut decoder = GzDecoder::new(&bytes[..]);
            let mut script = String::new();
            decoder
                .read_to_string(&mut script)
                .map_err(|e| format!("解压 mermaid.min.js.gz 失败: {e}"))?;
            return Ok(script);
        }
        return String::from_utf8(bytes).map_err(|e| e.to_string());
    }

    let mut decoder = GzDecoder::new(EMBEDDED_MERMAID_GZ);
    let mut script = String::new();
    decoder
        .read_to_string(&mut script)
        .map_err(|e| format!("解压内置 mermaid.min.js.gz 失败: {e}"))?;
    Ok(script)
}

pub fn resolve_browser_candidates(configured: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if p.is_file() && !candidates.iter().any(|existing: &PathBuf| existing == &p) {
            candidates.push(p);
        }
    };

    if let Some(env_path) = std::env::var_os("PAPERSAIL_MERMAID_BROWSER") {
        push_unique(PathBuf::from(env_path));
    }
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        push_unique(PathBuf::from(trimmed));
    }

    #[cfg(windows)]
    {
        push_unique(PathBuf::from(
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        ));
        push_unique(PathBuf::from(
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        ));
        push_unique(PathBuf::from(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ));
        push_unique(PathBuf::from(
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        ));

        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let base = PathBuf::from(local);
            push_unique(base.join(r"Microsoft\Edge\Application\msedge.exe"));
            push_unique(base.join(r"Google\Chrome\Application\chrome.exe"));
            push_unique(base.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
        }

        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                for bin in ["msedge.exe", "chrome.exe", "brave.exe"] {
                    push_unique(dir.join(bin));
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        const APP_BINS: [&str; 4] = [
            "Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "Applications/Chromium.app/Contents/MacOS/Chromium",
        ];
        for rel in APP_BINS {
            push_unique(PathBuf::from("/").join(rel));
        }
        if let Some(home) = std::env::var_os("HOME") {
            let home_dir = PathBuf::from(home);
            for rel in APP_BINS {
                push_unique(home_dir.join(rel));
            }
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                for bin in ["google-chrome", "chromium", "msedge", "brave-browser"] {
                    push_unique(dir.join(bin));
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        for abs in [
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
            "/usr/bin/brave-browser",
            "/snap/bin/chromium",
        ] {
            push_unique(PathBuf::from(abs));
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                for bin in [
                    "google-chrome",
                    "google-chrome-stable",
                    "chromium",
                    "chromium-browser",
                    "microsoft-edge",
                    "brave-browser",
                ] {
                    push_unique(dir.join(bin));
                }
            }
        }
    }

    candidates
}

struct BrowserGuard {
    child: Child,
    #[cfg(windows)]
    _job: Option<win_job::JobHandle>,
    _profile_dir: tempfile::TempDir,
}

impl Drop for BrowserGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct ActiveCdpSession {
    socket: tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>,
    next_id: u64,
    scale: u8,
    theme: Option<MermaidThemeId>,
    render_seq: u64,
    // Keep `_guard` after `socket` so WebSocket closes before child kill & profile cleanup.
    _guard: BrowserGuard,
}

impl Drop for ActiveCdpSession {
    fn drop(&mut self) {
        let _ = self.socket.close(None);
    }
}

impl ActiveCdpSession {
    fn start(
        browser: &Path,
        mermaid_script: &str,
        scale: u8,
        headless_arg: &str,
        no_sandbox: bool,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        let profile_dir = tempfile::Builder::new()
            .prefix("ps-mmd-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        let profile_path = profile_dir.path().to_path_buf();

        let mut cmd = Command::new(browser);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let mut args = vec![
            headless_arg,
            "--disable-gpu",
            "--disable-extensions",
            "--disable-background-networking",
            "--no-first-run",
            "--no-default-browser-check",
            "--remote-debugging-port=0",
            "--remote-debugging-address=127.0.0.1",
        ];
        if no_sandbox {
            args.push("--no-sandbox");
        }
        cmd.args(&args)
            .arg(format!("--user-data-dir={}", profile_path.display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| format!("启动浏览器失败: {e}"))?;
        #[cfg(windows)]
        let job = win_job::attach(&child);
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "无法读取浏览器调试端口输出。".to_string())?;
        let guard = BrowserGuard {
            child,
            #[cfg(windows)]
            _job: job,
            _profile_dir: profile_dir,
        };

        let port = read_devtools_port(stderr, &profile_path, browser, cancel)?;
        let ws_url = fetch_page_ws_url(port, cancel)?;
        let ws_addr: SocketAddr = ws_url
            .strip_prefix("ws://")
            .and_then(|s| s.split('/').next())
            .and_then(|host_port| host_port.parse::<SocketAddr>().ok())
            .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], port)));
        let ws_stream =
            TcpStream::connect_timeout(&ws_addr, Duration::from_secs(5)).map_err(|e| {
                crate::tr_format!(
                    "连接 CDP WebSocket 失败: {}",
                    "Failed to connect to CDP WebSocket: {}",
                    e
                )
            })?;
        let _ = ws_stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = ws_stream.set_write_timeout(Some(Duration::from_secs(5)));
        let (mut socket, _) = tungstenite::client(
            &ws_url,
            tungstenite::stream::MaybeTlsStream::Plain(ws_stream),
        )
        .map_err(|e| {
            crate::tr_format!(
                "连接 CDP WebSocket 失败: {}",
                "Failed to connect to CDP WebSocket: {}",
                e
            )
        })?;
        if let tungstenite::stream::MaybeTlsStream::Plain(stream) = socket.get_mut() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        }

        let init_timeout = Duration::from_secs(25);
        let mut next_id = 1u64;
        cdp_call(
            &mut socket,
            &mut next_id,
            "Page.enable",
            json!({}),
            cancel,
            init_timeout,
        )?;
        cdp_call(
            &mut socket,
            &mut next_id,
            "Network.enable",
            json!({}),
            cancel,
            init_timeout,
        )?;
        cdp_call(
            &mut socket,
            &mut next_id,
            "Network.setBlockedURLs",
            json!({
                "urls": ["http://*", "https://*", "ws://*", "wss://*", "ftp://*", "file://*"]
            }),
            cancel,
            init_timeout,
        )?;
        cdp_call(
            &mut socket,
            &mut next_id,
            "Runtime.enable",
            json!({}),
            cancel,
            init_timeout,
        )?;
        cdp_call(
            &mut socket,
            &mut next_id,
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": 1600,
                "height": 1200,
                "deviceScaleFactor": scale,
                "mobile": false
            }),
            cancel,
            init_timeout,
        )?;
        cdp_call(
            &mut socket,
            &mut next_id,
            "Emulation.setDefaultBackgroundColorOverride",
            json!({ "color": { "r": 0, "g": 0, "b": 0, "a": 0 } }),
            cancel,
            init_timeout,
        )?;

        let frame_tree = cdp_call(
            &mut socket,
            &mut next_id,
            "Page.getFrameTree",
            json!({}),
            cancel,
            init_timeout,
        )?;
        let frame_id = frame_tree["frameTree"]["frame"]["id"]
            .as_str()
            .ok_or_else(|| {
                crate::tr_format!(
                    "无法获取页面 Frame ID。",
                    "Could not get browser page Frame ID."
                )
            })?
            .to_string();

        let html = "<!doctype html><html style=\"background:transparent;\"><head><meta charset=\"utf-8\"></head><body style=\"margin:0;padding:0;background:transparent;\"><div id=\"c\" style=\"display:inline-block;padding:6px;background:transparent;\"></div></body></html>";
        cdp_call(
            &mut socket,
            &mut next_id,
            "Page.setDocumentContent",
            json!({ "frameId": frame_id, "html": html }),
            cancel,
            init_timeout,
        )?;

        cdp_eval(
            &mut socket,
            &mut next_id,
            &format!("{mermaid_script}\n;true;"),
            false,
            cancel,
            init_timeout,
        )?;

        Ok(Self {
            socket,
            next_id,
            scale,
            theme: None,
            render_seq: 0,
            _guard: guard,
        })
    }

    fn render_blocks(
        &mut self,
        blocks: &[MermaidBlock],
        out_dir: &Path,
        theme: MermaidThemeId,
        scale: u8,
        cancel: &AtomicBool,
        output: &mut MermaidRenderOutput,
    ) -> Result<(), String> {
        let op_timeout = Duration::from_secs(25);
        if self.scale != scale {
            cdp_call(
                &mut self.socket,
                &mut self.next_id,
                "Emulation.setDeviceMetricsOverride",
                json!({
                    "width": 1600,
                    "height": 1200,
                    "deviceScaleFactor": scale,
                    "mobile": false
                }),
                cancel,
                op_timeout,
            )?;
            self.scale = scale;
        }

        if self.theme != Some(theme) {
            let init_cfg = theme_init_config(theme);
            cdp_eval(
                &mut self.socket,
                &mut self.next_id,
                &format!("window.mermaid.initialize({init_cfg}); true;"),
                false,
                cancel,
                op_timeout,
            )?;
            self.theme = Some(theme);
        }

        let palette_json =
            serde_json::to_string(&theme_postprocess_palette(theme)).map_err(|e| e.to_string())?;
        for block in blocks {
            if cancel.load(Ordering::Relaxed) {
                return Err(crate::tr_format!(
                    "用户已取消转换。",
                    "Conversion cancelled by user."
                ));
            }
            self.render_seq += 1;
            let dom_id = format!("{}-{}", block.id, self.render_seq);
            let code_json = serde_json::to_string(&block.code).map_err(|e| e.to_string())?;
            let id_json = serde_json::to_string(&dom_id).map_err(|e| e.to_string())?;
            let expr = format!(
                r#"(async () => {{
  const host = document.getElementById('c');
  const clearStrayMermaidDom = () => {{
    if (host) host.innerHTML = '';
    for (const stray of document.querySelectorAll('body > svg[id], body > div[id^="d"]')) {{
      if (stray.id !== 'c') stray.remove();
    }}
  }};
  try {{
    clearStrayMermaidDom();
    const P = {palette_json};
    const {{ svg }} = await window.mermaid.render({id_json}, {code_json});
    host.innerHTML = svg;
    const el = host.querySelector('svg');
    if (!el) return {{ error: 'missing svg element' }};
    el.removeAttribute('style');
    el.style.background = 'transparent';
    el.style.backgroundColor = 'transparent';
    if (el.viewBox && el.viewBox.baseVal && el.viewBox.baseVal.width > 0) {{
      el.setAttribute('width', el.viewBox.baseVal.width);
      el.setAttribute('height', el.viewBox.baseVal.height);
    }}
    {{
      const svgNs = 'http://www.w3.org/2000/svg';
      const hasCustomStyle = (nodeEl, shape) => {{
        const s1 = (nodeEl && nodeEl.getAttribute('style')) || '';
        const s2 = (shape && shape.getAttribute('style')) || '';
        return /fill\s*:|stroke\s*:/i.test(s1 + ';' + s2);
      }};
      const parseNodeId = (nodeEl) => {{
        const did = nodeEl.getAttribute('data-id');
        if (did) return did;
        let id = nodeEl.getAttribute('id') || '';
        const prefix = {id_json} + '-';
        if (id.startsWith(prefix)) id = id.slice(prefix.length);
        const m = id.match(/^flowchart-(.+)-\d+$/);
        return m ? m[1] : id;
      }};
      const parseTranslate = (tr) => {{
        const m = (tr || '').match(/translate\(\s*([-\d.eE]+)(?:[\s,]+([-\d.eE]+))?\s*\)/);
        return m ? [parseFloat(m[1]) || 0, parseFloat(m[2]) || 0] : [0, 0];
      }};
      const isFlowchart = Boolean(
        el.querySelector('g.edgePaths')
        && el.querySelector('g.nodes')
        && el.querySelectorAll('g.node').length > 0
      );
      const hasClusters = el.querySelectorAll('g.cluster').length > 0;

      // Pass A: Parse nodes & basic styling
      const nodes = new Map();
      for (const n of el.querySelectorAll('g.node')) {{
        const nid = parseNodeId(n);
        if (!nid) continue;
        const [cx, cy] = parseTranslate(n.getAttribute('transform'));
        const rect = n.querySelector(':scope > rect.basic, :scope > rect');
        const poly = n.querySelector(':scope > polygon');
        const shape = rect || poly || n.querySelector(':scope > path, :scope > circle');
        let w = 140;
        let h = 44;
        if (shape) {{
          try {{
            const bb = shape.getBBox();
            if (bb.width > 0 && bb.height > 0) {{
              w = bb.width;
              h = bb.height;
            }}
          }} catch (_) {{}}
        }}
        if (rect && !hasCustomStyle(n, rect)) {{
          const rx = rect.getAttribute('rx');
          if (!rx || rx === '0') {{
            rect.setAttribute('rx', '8');
            rect.setAttribute('ry', '8');
          }}
          rect.setAttribute('stroke-width', '1.15');
        }}
        if (poly && !hasCustomStyle(n, poly)) {{
          poly.style.fill = P.accentFill;
          poly.style.stroke = P.accentStroke;
          poly.style.strokeWidth = '1.2px';
        }}
        nodes.set(nid, {{
          id: nid,
          el: n,
          rect,
          poly,
          isDiamond: Boolean(poly),
          customStyle: hasCustomStyle(n, shape),
          cx,
          cy,
          w,
          h,
          origH: h,
        }});
      }}

      const edgePaths = Array.from(el.querySelectorAll('g.edgePaths path.flowchart-link, g.edgePath path'));
      const edgeLabels = Array.from(el.querySelectorAll('g.edgeLabels > g.edgeLabel'));
      const knownIds = Array.from(nodes.keys()).sort((a, b) => b.length - a.length);
      const parseEdgeEndpoints = (rawId) => {{
        if (!rawId) return null;
        let body = rawId;
        const pfx = {id_json} + '-';
        if (body.startsWith(pfx)) body = body.slice(pfx.length);
        body = body.replace(/^(?:L[-_])/, '').replace(/[-_]\d+$/, '');
        for (const sep of ['_', '-']) {{
          for (const src of knownIds) {{
            if (!body.startsWith(src + sep)) continue;
            const rest = body.slice(src.length + 1);
            if (nodes.has(rest)) return [src, rest];
          }}
        }}
        return null;
      }};
      const labelByEdgeId = new Map();
      const labelElByEdgeId = new Map();
      for (const lbl of edgeLabels) {{
        const inner = lbl.querySelector('[data-id]');
        const lid = lbl.getAttribute('data-id') || (inner ? inner.getAttribute('data-id') : '') || '';
        if (lid) {{
          labelByEdgeId.set(lid, (lbl.textContent || '').trim());
          labelElByEdgeId.set(lid, lbl);
        }}
      }}
      const edges = [];
      const outgoing = new Map();
      const incoming = new Map();
      for (const nid of nodes.keys()) {{
        outgoing.set(nid, []);
        incoming.set(nid, []);
      }}
      edgePaths.forEach((p, idx) => {{
        const eid = p.getAttribute('data-id') || p.getAttribute('id') || '';
        const endpoints = parseEdgeEndpoints(eid);
        const lblEl = labelElByEdgeId.get(eid) || edgeLabels[idx] || null;
        const labelText = (labelByEdgeId.get(eid) || (lblEl ? (lblEl.textContent || '').trim() : '')).trim();
        const edge = {{ pathEl: p, labelEl: lblEl, labelText, src: null, dst: null }};
        if (endpoints) {{
          edge.src = endpoints[0];
          edge.dst = endpoints[1];
          outgoing.get(edge.src).push(edge);
          incoming.get(edge.dst).push(edge);
        }}
        edges.push(edge);
      }});

      const ensureMarker = (idSuffix, color) => {{
        let defs = el.querySelector('defs');
        if (!defs) {{
          defs = document.createElementNS(svgNs, 'defs');
          el.insertBefore(defs, el.firstChild);
        }}
        const mid = `ps-claude-arrow-${{idSuffix}}-${{{id_json}}}`;
        if (!el.querySelector('#' + CSS.escape(mid))) {{
          const marker = document.createElementNS(svgNs, 'marker');
          marker.setAttribute('id', mid);
          marker.setAttribute('viewBox', '0 0 10 10');
          marker.setAttribute('refX', '8');
          marker.setAttribute('refY', '4.5');
          marker.setAttribute('markerUnits', 'userSpaceOnUse');
          marker.setAttribute('markerWidth', '8.5');
          marker.setAttribute('markerHeight', '8.5');
          marker.setAttribute('orient', 'auto');
          const arrow = document.createElementNS(svgNs, 'path');
          arrow.setAttribute('d', 'M 0 1 L 8.5 4.5 L 0 8 z');
          arrow.setAttribute('fill', color);
          arrow.setAttribute('stroke', color);
          marker.appendChild(arrow);
          defs.appendChild(marker);
        }}
        return mid;
      }};

      const rejectRe = /(退回|驳回|打回|失败|拒绝|reject|retry|back)/i;
      const passRe = /^(是|通过|完成|结束|关闭|成功|yes|done|pass|ok)$/i;
      const termTextRe = /(关闭|结束|完成|done|close|finish)/i;

      // Positive terminal / sink node highlight
      const sinks = Array.from(nodes.values()).filter((nd) => {{
        const out = outgoing.get(nd.id) || [];
        const inc = incoming.get(nd.id) || [];
        return out.length === 0 && inc.length > 0;
      }});
      for (const nd of sinks) {{
        if (!nd.rect || nd.customStyle) continue;
        const inc = incoming.get(nd.id) || [];
        const nodeText = (nd.el.textContent || '').trim();
        const highlight = sinks.length === 1
          || inc.some((e) => passRe.test(e.labelText))
          || termTextRe.test(nodeText);
        if (highlight) {{
          nd.rect.style.fill = P.accentFill;
          nd.rect.style.stroke = P.accentStroke;
          nd.rect.style.strokeWidth = '1.15px';
        }}
      }}

      // Pass B & C: Clean orthogonal column alignment + port-to-port re-routing
      const parsedEdges = edges.filter((e) => e.src && e.dst);
      let horizVotes = 0;
      let vertVotes = 0;
      let signedHorizDelta = 0;
      let signedVertDelta = 0;
      for (const e of parsedEdges) {{
        const s = nodes.get(e.src);
        const d = nodes.get(e.dst);
        const sdx = d.cx - s.cx;
        const sdy = d.cy - s.cy;
        const dx = Math.abs(sdx);
        const dy = Math.abs(sdy);
        if (dx > dy * 1.15) {{
          horizVotes++;
          signedHorizDelta += sdx;
        }} else {{
          vertVotes++;
          signedVertDelta += sdy;
        }}
      }}
      const isHorizontal = horizVotes > vertVotes;
      const isForwardFlow = (!isHorizontal && signedVertDelta >= 0) || (isHorizontal && signedHorizDelta >= 0);

      if (isFlowchart && !hasClusters && isForwardFlow && parsedEdges.length > 0 && parsedEdges.length === edges.length) {{
        if (!isHorizontal) {{
          // Snap nearly vertical chains onto exact column X so forward arrows never jog
          for (let pass = 0; pass < 3; pass++) {{
            for (const e of parsedEdges) {{
              const s = nodes.get(e.src);
              const d = nodes.get(e.dst);
              if (s.cy >= d.cy - 4) continue;
              const sOut = (outgoing.get(s.id) || []).filter((x) => nodes.get(x.dst).cy > s.cy);
              const dInc = (incoming.get(d.id) || []).filter((x) => nodes.get(x.src).cy < d.cy);
              if (sOut.length === 1 && dInc.length === 1 && Math.abs(s.cx - d.cx) < 52 && !s.isDiamond && !d.isDiamond) {{
                const midX = (s.cx + d.cx) / 2;
                s.cx = midX;
                d.cx = midX;
              }}
            }}
          }}

          // Align columns & harmonize rect node widths within each column
          const rectNodes = Array.from(nodes.values()).filter((nd) => nd.rect && !nd.isDiamond);
          const cols = [];
          for (const nd of rectNodes.slice().sort((a, b) => a.cx - b.cx)) {{
            let col = cols.find((c) => Math.abs(c.cx - nd.cx) < 42);
            if (!col) {{
              col = {{ cx: nd.cx, nodes: [] }};
              cols.push(col);
            }}
            col.nodes.push(nd);
            col.cx = col.nodes.reduce((acc, x) => acc + x.cx, 0) / col.nodes.length;
          }}
          for (const col of cols) {{
            const maxW = Math.max(186, ...col.nodes.map((x) => x.w));
            for (const nd of col.nodes) {{
              nd.cx = col.cx;
              nd.w = maxW;
              nd.rect.setAttribute('x', (-maxW / 2).toFixed(1));
              nd.rect.setAttribute('width', maxW.toFixed(1));
              nd.el.setAttribute('transform', `translate(${{nd.cx.toFixed(1)}}, ${{nd.cy.toFixed(1)}})`);
            }}
          }}
          // If only 2 main parallel columns plus a center spine/diamond, ensure symmetry around center spine
          const diamonds = Array.from(nodes.values()).filter((nd) => nd.isDiamond);
          if (diamonds.length === 1 && cols.length === 3) {{
            const sortedCols = cols.slice().sort((a, b) => a.cx - b.cx);
            const leftCol = sortedCols[0];
            const midCol = sortedCols[1];
            const rightCol = sortedCols[2];
            const diam = diamonds[0];
            if (Math.abs(midCol.cx - diam.cx) < 35) {{
              const axisX = (midCol.cx + diam.cx) / 2;
              const offset = Math.max(
                Math.abs(axisX - leftCol.cx),
                Math.abs(rightCol.cx - axisX),
                leftCol.nodes[0].w / 2 + 44,
                rightCol.nodes[0].w / 2 + 44
              );
              const targetW = Math.max(leftCol.nodes[0].w, rightCol.nodes[0].w);
              diam.cx = axisX;
              for (const nd of midCol.nodes) {{
                nd.cx = axisX;
                nd.w = Math.max(nd.w, targetW * 0.94);
                nd.rect.setAttribute('x', (-nd.w / 2).toFixed(1));
                nd.rect.setAttribute('width', nd.w.toFixed(1));
                nd.el.setAttribute('transform', `translate(${{nd.cx.toFixed(1)}}, ${{nd.cy.toFixed(1)}})`);
              }}
              for (const nd of leftCol.nodes) {{
                nd.cx = axisX - offset;
                nd.w = targetW;
                nd.rect.setAttribute('x', (-targetW / 2).toFixed(1));
                nd.rect.setAttribute('width', targetW.toFixed(1));
                nd.el.setAttribute('transform', `translate(${{nd.cx.toFixed(1)}}, ${{nd.cy.toFixed(1)}})`);
              }}
              for (const nd of rightCol.nodes) {{
                nd.cx = axisX + offset;
                nd.w = targetW;
                nd.rect.setAttribute('x', (-targetW / 2).toFixed(1));
                nd.rect.setAttribute('width', targetW.toFixed(1));
                nd.el.setAttribute('transform', `translate(${{nd.cx.toFixed(1)}}, ${{nd.cy.toFixed(1)}})`);
              }}
            }}
          }}

          // Reshape diamonds into wide sleek editorial diamonds & close excessive vertical gap below
          for (const nd of diamonds) {{
            const lbl = nd.el.querySelector('g.label');
            let lw = 140;
            let lh = 22;
            if (lbl) {{
              try {{
                const lbb = lbl.getBBox();
                if (lbb.width > 0) lw = lbb.width;
                if (lbb.height > 0) lh = lbb.height;
              }} catch (_) {{}}
            }}
            const halfW = Math.max(lw / 2 + 44, 118);
            const halfH = Math.max(lh / 2 + 22, 42);
            const deltaY = Math.max(0, nd.origH / 2 - halfH);
            nd.poly.removeAttribute('transform');
            nd.poly.setAttribute(
              'points',
              `0,${{(-halfH).toFixed(1)}} ${{halfW.toFixed(1)}},0 0,${{halfH.toFixed(1)}} ${{-halfW.toFixed(1)}},0`
            );
            nd.w = halfW * 2;
            nd.h = halfH * 2;
            if (deltaY > 4) {{
              nd.cy -= deltaY * 0.45;
              for (const other of nodes.values()) {{
                if (other.id !== nd.id && other.cy > nd.cy + 10) {{
                  other.cy -= deltaY * 1.15;
                  other.el.setAttribute('transform', `translate(${{other.cx.toFixed(1)}}, ${{other.cy.toFixed(1)}})`);
                }}
              }}
            }}
            nd.el.setAttribute('transform', `translate(${{nd.cx.toFixed(1)}}, ${{nd.cy.toFixed(1)}})`);
          }}

          // Re-route edges cleanly using node ports
          const stdMarker = ensureMarker('std', P.lineColor);
          const accMarker = ensureMarker('acc', P.backEdgeColor);
          const allX = Array.from(nodes.values()).map((nd) => nd.cx);
          const diagramMidX = (Math.min(...allX) + Math.max(...allX)) / 2;

          const downBySrc = new Map();
          for (const e of parsedEdges) {{
            const s = nodes.get(e.src);
            const d = nodes.get(e.dst);
            if (s.cy <= d.cy + 4) {{
              if (!downBySrc.has(e.src)) downBySrc.set(e.src, []);
              downBySrc.get(e.src).push(e);
            }}
          }}

          let leftLoopLane = 0;
          let rightLoopLane = 0;
          const cleanEdgeLabel = (lblEl, transparentBg) => {{
            if (!lblEl) return;
            for (const r of lblEl.querySelectorAll('rect')) {{
              r.setAttribute('stroke', 'none');
              r.style.stroke = 'none';
              r.style.strokeWidth = '0';
              if (transparentBg) {{
                r.setAttribute('fill', 'none');
                r.style.fill = 'none';
              }} else {{
                r.setAttribute('fill', P.labelBg);
                r.style.fill = P.labelBg;
              }}
            }}
            for (const hEl of lblEl.querySelectorAll('span, div, p, .labelBkg')) {{
              hEl.style.border = 'none';
              hEl.style.outline = 'none';
              hEl.style.boxShadow = 'none';
              hEl.style.padding = '0';
              hEl.style.backgroundColor = transparentBg ? 'transparent' : P.labelBg;
            }}
            if (!transparentBg) {{
              const fo = lblEl.querySelector('foreignObject');
              const innerG = lblEl.querySelector('g.label');
              if (fo && innerG) {{
                const fw = parseFloat(fo.getAttribute('width') || '0');
                const fh = parseFloat(fo.getAttribute('height') || '0');
                if (fw > 0 && fh > 0) {{
                  const ew = fw + 8;
                  const eh = fh + 4;
                  fo.setAttribute('width', ew.toFixed(1));
                  fo.setAttribute('height', eh.toFixed(1));
                  innerG.setAttribute('transform', `translate(${{(-ew / 2).toFixed(1)}}, ${{(-eh / 2).toFixed(1)}})`);
                  const bkg = fo.querySelector('.labelBkg');
                  if (bkg) bkg.style.padding = '2px 4px';
                }}
              }}
            }}
          }};
          const placeLabel = (lblEl, x, y, onLine) => {{
            if (!lblEl) return;
            lblEl.setAttribute('transform', `translate(${{x.toFixed(1)}}, ${{y.toFixed(1)}})`);
            cleanEdgeLabel(lblEl, !onLine);
          }};

          for (const e of parsedEdges) {{
            const s = nodes.get(e.src);
            const d = nodes.get(e.dst);
            const sLeft = s.cx - s.w / 2;
            const sRight = s.cx + s.w / 2;
            const sBottom = s.cy + s.h / 2;
            const dLeft = d.cx - d.w / 2;
            const dRight = d.cx + d.w / 2;
            const dTop = d.cy - d.h / 2;

            const isUpward = s.cy > d.cy + 4;
            const isAccent = isUpward || rejectRe.test(e.labelText);
            let pts = [];
            let lx = (s.cx + d.cx) / 2;
            let ly = (s.cy + d.cy) / 2;
            let onLine = true;

            if (isUpward) {{
              const onLeft = s.cx <= diagramMidX;
              const lane = onLeft ? leftLoopLane++ : rightLoopLane++;
              const gutter = onLeft
                ? Math.min(sLeft, dLeft) - 28 - lane * 24
                : Math.max(sRight, dRight) + 28 + lane * 24;
              const sx = onLeft ? sLeft : sRight;
              const dx = onLeft ? dLeft - 2 : dRight + 2;
              pts = [
                [sx, s.cy],
                [gutter, s.cy],
                [gutter, d.cy],
                [dx, d.cy],
              ];
              lx = gutter;
              ly = (s.cy + d.cy) / 2;
              onLine = true;
            }} else if (d.isDiamond && Math.abs(s.cx - d.cx) > 24) {{
              const fromLeft = s.cx < d.cx;
              const tipX = fromLeft ? dLeft - 2 : dRight + 2;
              pts = [
                [s.cx, sBottom],
                [s.cx, d.cy],
                [tipX, d.cy],
              ];
              lx = s.cx + (fromLeft ? 22 : -22);
              ly = sBottom + (d.cy - sBottom) * 0.52;
              onLine = false;
            }} else {{
              const siblings = downBySrc.get(e.src) || [e];
              if (siblings.length === 1 && Math.abs(s.cx - d.cx) <= 6) {{
                pts = [
                  [s.cx, sBottom],
                  [s.cx, dTop - 2],
                ];
                lx = s.cx;
                ly = (sBottom + dTop) / 2;
                onLine = true;
              }} else if (siblings.length >= 2) {{
                const minChildTop = Math.min(...siblings.map((x) => {{
                  const cd = nodes.get(x.dst);
                  return cd.cy - cd.h / 2;
                }}));
                const forkY = sBottom + Math.max(14, (minChildTop - sBottom) * 0.44);
                pts = [
                  [s.cx, sBottom],
                  [s.cx, forkY],
                  [d.cx, forkY],
                  [d.cx, dTop - 2],
                ];
                lx = d.cx + (d.cx <= s.cx ? 14 : -14);
                ly = forkY + (dTop - forkY) * 0.48;
                onLine = false;
              }} else {{
                const midY = (sBottom + dTop) / 2;
                pts = [
                  [s.cx, sBottom],
                  [s.cx, midY],
                  [d.cx, midY],
                  [d.cx, dTop - 2],
                ];
                lx = (s.cx + d.cx) / 2;
                ly = midY;
                onLine = true;
              }}
            }}

            const dStr = pts
              .map((pt, i) => `${{i === 0 ? 'M' : 'L'}} ${{pt[0].toFixed(1)}} ${{pt[1].toFixed(1)}}`)
              .join(' ');
            e.pathEl.setAttribute('d', dStr);
            if (!/stroke\s*:/i.test(e.pathEl.getAttribute('style') || '')) {{
              if (isAccent) {{
                e.pathEl.style.stroke = P.backEdgeColor;
                e.pathEl.setAttribute('marker-end', `url(#${{accMarker}})`);
              }} else {{
                e.pathEl.style.stroke = P.lineColor;
                e.pathEl.setAttribute('marker-end', `url(#${{stdMarker}})`);
              }}
            }}
            if (e.labelText) {{
              placeLabel(e.labelEl, lx, ly, onLine);
            }}
          }}
        }} else {{
          // Clean horizontal orthogonal routing for LR/RL flowcharts
          const stdMarker = ensureMarker('std', P.lineColor);
          const accMarker = ensureMarker('acc', P.backEdgeColor);
          const rightBySrc = new Map();
          for (const e of parsedEdges) {{
            const s = nodes.get(e.src);
            const d = nodes.get(e.dst);
            if (s.cx <= d.cx + 4) {{
              if (!rightBySrc.has(e.src)) rightBySrc.set(e.src, []);
              rightBySrc.get(e.src).push(e);
            }}
          }}
          const placeLabel = (lblEl, x, y) => {{
            if (!lblEl) return;
            lblEl.setAttribute('transform', `translate(${{x.toFixed(1)}}, ${{y.toFixed(1)}})`);
            for (const r of lblEl.querySelectorAll('rect')) {{
              r.setAttribute('stroke', 'none');
              r.style.stroke = 'none';
              r.style.strokeWidth = '0';
              r.setAttribute('fill', P.labelBg);
              r.style.fill = P.labelBg;
            }}
            for (const hEl of lblEl.querySelectorAll('span, div, p, .labelBkg')) {{
              hEl.style.border = 'none';
              hEl.style.outline = 'none';
              hEl.style.boxShadow = 'none';
              hEl.style.padding = '0';
              hEl.style.backgroundColor = P.labelBg;
            }}
          }};
          for (const e of parsedEdges) {{
            const s = nodes.get(e.src);
            const d = nodes.get(e.dst);
            const sRight = s.cx + s.w / 2;
            const dLeft = d.cx - d.w / 2;
            const isBackward = s.cx > d.cx + 4;
            const isAccent = isBackward || rejectRe.test(e.labelText);
            let pts = [];
            let lx = (s.cx + d.cx) / 2;
            let ly = (s.cy + d.cy) / 2;
            if (isBackward) {{
              const topY = Math.min(s.cy - s.h / 2, d.cy - d.h / 2) - 30;
              pts = [
                [s.cx, s.cy - s.h / 2],
                [s.cx, topY],
                [d.cx, topY],
                [d.cx, d.cy - d.h / 2 - 2],
              ];
              lx = (s.cx + d.cx) / 2;
              ly = topY;
            }} else if (Math.abs(s.cy - d.cy) <= 6) {{
              pts = [
                [sRight, s.cy],
                [dLeft - 2, d.cy],
              ];
              lx = (sRight + dLeft) / 2;
              ly = s.cy;
            }} else {{
              const siblings = rightBySrc.get(e.src) || [e];
              const targetMinLeft = Math.min(...siblings.map((x) => {{
                const cd = nodes.get(x.dst);
                return cd.cx - cd.w / 2;
              }}));
              const midX = siblings.length >= 2
                ? sRight + Math.max(16, (targetMinLeft - sRight) * 0.45)
                : (sRight + dLeft) / 2;
              pts = [
                [sRight, s.cy],
                [midX, s.cy],
                [midX, d.cy],
                [dLeft - 2, d.cy],
              ];
              lx = midX + (dLeft - midX) * 0.48;
              ly = d.cy;
            }}
            const dStr = pts
              .map((pt, i) => `${{i === 0 ? 'M' : 'L'}} ${{pt[0].toFixed(1)}} ${{pt[1].toFixed(1)}}`)
              .join(' ');
            e.pathEl.setAttribute('d', dStr);
            if (!/stroke\s*:/i.test(e.pathEl.getAttribute('style') || '')) {{
              if (isAccent) {{
                e.pathEl.style.stroke = P.backEdgeColor;
                e.pathEl.setAttribute('marker-end', `url(#${{accMarker}})`);
              }} else {{
                e.pathEl.style.stroke = P.lineColor;
                e.pathEl.setAttribute('marker-end', `url(#${{stdMarker}})`);
              }}
            }}
            if (e.labelText) {{
              placeLabel(e.labelEl, lx, ly);
            }}
          }}
        }}

        // Pass D: Recompute tight SVG viewBox so outer loops & reshaped nodes never clip
        try {{
          const pad = 16;
          const bb = el.getBBox();
          if (bb.width > 0 && bb.height > 0) {{
            const vx = bb.x - pad;
            const vy = bb.y - pad;
            const vw = bb.width + pad * 2;
            const vh = bb.height + pad * 2;
            el.setAttribute('viewBox', `${{vx.toFixed(1)}} ${{vy.toFixed(1)}} ${{vw.toFixed(1)}} ${{vh.toFixed(1)}}`);
            el.setAttribute('width', Math.ceil(vw).toString());
            el.setAttribute('height', Math.ceil(vh).toString());
          }}
        }} catch (_) {{}}
      }} else {{
        // Fallback for non-flowchart or subgraph diagrams: tint loopback edges & strip label borders
        const accMarker = ensureMarker('acc', P.backEdgeColor);
        for (const e of edges) {{
          if (e.labelEl) {{
            for (const r of e.labelEl.querySelectorAll('rect')) {{
              r.setAttribute('stroke', 'none');
              r.style.stroke = 'none';
              r.style.strokeWidth = '0';
              r.setAttribute('fill', P.labelBg);
              r.style.fill = P.labelBg;
            }}
            for (const hEl of e.labelEl.querySelectorAll('span, div, p, .labelBkg')) {{
              hEl.style.border = 'none';
              hEl.style.outline = 'none';
              hEl.style.boxShadow = 'none';
              hEl.style.backgroundColor = P.labelBg;
            }}
          }}
          let isLoopback = rejectRe.test(e.labelText);
          if (e.src && e.dst) {{
            const s = nodes.get(e.src);
            const d = nodes.get(e.dst);
            if (s && d && s.cy > d.cy + 8) isLoopback = true;
          }}
          if (isLoopback && !/stroke\s*:/i.test(e.pathEl.getAttribute('style') || '')) {{
            e.pathEl.style.stroke = P.backEdgeColor;
            e.pathEl.setAttribute('marker-end', `url(#${{accMarker}})`);
          }}
        }}
      }}
    }}
    await document.fonts.ready;
    const box = host.getBoundingClientRect();
    return {{
      x: Math.max(0, Math.floor(box.left)),
      y: Math.max(0, Math.floor(box.top)),
      width: Math.max(1, Math.ceil(box.width)),
      height: Math.max(1, Math.ceil(box.height))
    }};
  }} catch (err) {{
    clearStrayMermaidDom();
    return {{ error: err && err.message ? err.message : String(err) }};
  }}
}})()"#
            );

            let val = cdp_eval(
                &mut self.socket,
                &mut self.next_id,
                &expr,
                true,
                cancel,
                op_timeout,
            )?;
            if let Some(err_msg) = val.get("error").and_then(|v| v.as_str()) {
                output.warnings.push(crate::tr_format!(
                    "Mermaid 图表 {} 渲染失败（已回退为代码块）：{}",
                    "Mermaid diagram {} failed to render (kept as code block): {}",
                    block.id,
                    err_msg
                ));
                continue;
            }
            let x = val.get("x").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let y = val.get("y").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let width = val.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let height = val.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            if width == 0 || height == 0 {
                output.warnings.push(crate::tr_format!(
                    "Mermaid 图表 {} 尺寸无效（已回退为代码块）。",
                    "Mermaid diagram {} has invalid size (kept as code block).",
                    block.id
                ));
                continue;
            }

            let shot = cdp_call(
                &mut self.socket,
                &mut self.next_id,
                "Page.captureScreenshot",
                json!({
                    "format": "png",
                    "omitBackground": true,
                    "clip": {
                        "x": x,
                        "y": y,
                        "width": width,
                        "height": height,
                        "scale": 1
                    },
                    "captureBeyondViewport": true
                }),
                cancel,
                op_timeout,
            )?;
            let b64 = shot["data"]
                .as_str()
                .ok_or_else(|| "截图响应缺少 PNG 数据。".to_string())?;
            let png_bytes = decode_base64(b64)?;
            let file_name = super::assets::store_image(
                out_dir,
                &format!("{}.png", block.id),
                std::io::Cursor::new(png_bytes),
            )
            .map_err(|e| e.to_string())?;

            output.rendered.insert(
                block.id.clone(),
                RenderedMermaid {
                    id: block.id.clone(),
                    file_name,
                    width,
                    height,
                    print_width_percent: print_width_percent(width, height),
                },
            );
        }
        Ok(())
    }
}

pub struct MermaidSession {
    browser_path: String,
    cached_script: Option<String>,
    active: Option<ActiveCdpSession>,
}

impl MermaidSession {
    pub fn new(browser_path: String) -> Self {
        Self {
            browser_path,
            cached_script: None,
            active: None,
        }
    }

    pub fn render(
        &mut self,
        blocks: &[MermaidBlock],
        out_dir: &Path,
        theme: MermaidThemeId,
        scale: u8,
        cancel: &AtomicBool,
    ) -> MermaidRenderOutput {
        let mut output = MermaidRenderOutput {
            rendered: HashMap::new(),
            warnings: Vec::new(),
        };
        if blocks.is_empty() {
            return output;
        }
        if cancel.load(Ordering::Relaxed) {
            output.warnings.push(crate::tr_format!(
                "Mermaid 渲染已取消。",
                "Mermaid rendering cancelled."
            ));
            return output;
        }
        if let Err(e) = fs::create_dir_all(out_dir) {
            output.warnings.push(crate::tr_format!(
                "无法创建 Mermaid 输出目录: {}",
                "Cannot create Mermaid output directory: {}",
                e
            ));
            return output;
        }

        let scale = scale.clamp(1, 4);
        let ensure_session = |active: &mut Option<ActiveCdpSession>,
                              cached_script: &mut Option<String>,
                              warnings: &mut Vec<String>|
         -> bool {
            if active.is_some() {
                return true;
            }
            let browsers = resolve_browser_candidates(&self.browser_path);
            if browsers.is_empty() {
                warnings.push(crate::tr_format!(
                    "未检测到 Edge 或 Chrome 浏览器，Mermaid 图表将保留为代码块。",
                    "Edge or Chrome browser not found; Mermaid diagrams were kept as code blocks."
                ));
                return false;
            }
            if cached_script.is_none() {
                match load_mermaid_script() {
                    Ok(s) => *cached_script = Some(s),
                    Err(e) => {
                        warnings.push(crate::tr_format!(
                            "{} Mermaid 图表将保留为代码块。",
                            "{} Mermaid diagrams were kept as code blocks.",
                            e
                        ));
                        return false;
                    }
                }
            }
            let script = cached_script.as_deref().unwrap_or("");
            let mut last_err = String::new();
            'outer: for browser in &browsers {
                for headless_arg in ["--headless=new", "--headless"] {
                    for no_sandbox in [false, true] {
                        if cancel.load(Ordering::Relaxed) {
                            warnings.push(crate::tr_format!(
                                "Mermaid 渲染已取消。",
                                "Mermaid rendering cancelled."
                            ));
                            return false;
                        }
                        match ActiveCdpSession::start(
                            browser,
                            script,
                            scale,
                            headless_arg,
                            no_sandbox,
                            cancel,
                        ) {
                            Ok(session) => {
                                *active = Some(session);
                                break 'outer;
                            }
                            Err(e) => {
                                last_err = e;
                            }
                        }
                    }
                }
            }
            if active.is_none() {
                warnings.push(crate::tr_format!(
                    "Mermaid 离屏渲染失败（已降级为代码块）：{}",
                    "Mermaid headless rendering failed (kept as code block): {}",
                    last_err
                ));
                return false;
            }
            true
        };

        let mut reused = self.active.is_some();
        if !ensure_session(
            &mut self.active,
            &mut self.cached_script,
            &mut output.warnings,
        ) {
            return output;
        }

        loop {
            let pending: Vec<MermaidBlock> = blocks
                .iter()
                .filter(|b| !output.rendered.contains_key(&b.id))
                .cloned()
                .collect();
            if pending.is_empty() {
                break;
            }
            let Some(session) = self.active.as_mut() else {
                break;
            };
            match session.render_blocks(&pending, out_dir, theme, scale, cancel, &mut output) {
                Ok(()) => break,
                Err(e) => {
                    self.active = None;
                    if reused && !cancel.load(Ordering::Relaxed) {
                        reused = false;
                        if ensure_session(
                            &mut self.active,
                            &mut self.cached_script,
                            &mut output.warnings,
                        ) {
                            continue;
                        }
                    } else {
                        output.warnings.push(crate::tr_format!(
                            "Mermaid 离屏渲染失败（已降级为代码块）：{}",
                            "Mermaid headless rendering failed (kept as code block): {}",
                            e
                        ));
                    }
                    break;
                }
            }
        }
        output
    }
}

pub fn render_mermaid_diagrams(
    blocks: &[MermaidBlock],
    out_dir: &Path,
    theme: MermaidThemeId,
    scale: u8,
    browser_path: &str,
    cancel: &AtomicBool,
) -> MermaidRenderOutput {
    let mut session = MermaidSession::new(browser_path.to_string());
    session.render(blocks, out_dir, theme, scale, cancel)
}

fn parse_devtools_port_from_line(line: &str) -> Option<u16> {
    for prefix in [
        "ws://127.0.0.1:",
        "ws://localhost:",
        "ws://[::1]:",
        "ws://0.0.0.0:",
    ] {
        if let Some(idx) = line.find(prefix) {
            let rest = &line[idx + prefix.len()..];
            let port_str: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(port) = port_str.parse::<u16>()
                && port > 0
            {
                return Some(port);
            }
        }
    }
    None
}

fn read_devtools_active_port_file(profile_dir: &Path) -> Option<u16> {
    let text = fs::read_to_string(profile_dir.join("DevToolsActivePort")).ok()?;
    let first_line = text.lines().next()?.trim();
    first_line.parse::<u16>().ok().filter(|&p| p > 0)
}

fn scan_devtools_stderr<R: BufRead>(mut reader: R) -> (Option<u16>, Vec<String>) {
    let mut recent = Vec::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf).trim().to_string();
                if !line.is_empty() {
                    if let Some(port) = parse_devtools_port_from_line(&line) {
                        return (Some(port), recent);
                    }
                    if recent.len() >= 3 {
                        recent.remove(0);
                    }
                    recent.push(line);
                }
            }
        }
    }
    (None, recent)
}

fn read_devtools_port(
    stderr: std::process::ChildStderr,
    profile_dir: &Path,
    browser: &Path,
    cancel: &AtomicBool,
) -> Result<u16, String> {
    let (tx, rx) = mpsc::channel::<Result<u16, Vec<String>>>();
    std::thread::spawn(move || {
        let (port, recent) = scan_devtools_stderr(BufReader::new(stderr));
        if let Some(port) = port {
            let _ = tx.send(Ok(port));
        } else {
            let _ = tx.send(Err(recent));
        }
    });

    let browser_name = browser
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("browser");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(crate::tr_format!(
                "用户已取消转换。",
                "Conversion cancelled by user."
            ));
        }
        if let Some(port) = read_devtools_active_port_file(profile_dir) {
            return Ok(port);
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(port)) => return Ok(port),
            Ok(Err(recent)) => {
                for _ in 0..8 {
                    if let Some(port) = read_devtools_active_port_file(profile_dir) {
                        return Ok(port);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                let detail = recent.join(" | ");
                return Err(if detail.is_empty() {
                    crate::tr_format!(
                        "{} 未输出 DevTools 调试端口（可能被策略禁用或进程闪退）。",
                        "{} did not expose a DevTools port (blocked by policy or exited early).",
                        browser_name
                    )
                } else {
                    crate::tr_format!(
                        "{} 未输出 DevTools 调试端口: {}",
                        "{} did not expose a DevTools port: {}",
                        browser_name,
                        detail
                    )
                });
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if Instant::now() >= deadline {
                    return Err(crate::tr_format!(
                        "等待无头浏览器（{}）启动超时。",
                        "Timed out waiting for headless browser ({}) to start.",
                        browser_name
                    ));
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(crate::tr_format!(
                    "无头浏览器（{}）意外退出。",
                    "Headless browser ({}) exited unexpectedly.",
                    browser_name
                ));
            }
        }
    }
}

fn http_request_local(method: &str, port: u16, path: &str) -> Result<String, String> {
    const MAX_LOCAL_HTTP_BYTES: usize = 4 * 1024 * 1024;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| format!("连接本地 CDP 失败: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| e.to_string())?;

    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end;
    loop {
        if Instant::now() >= deadline {
            return Err("本地 CDP HTTP 请求超时。".into());
        }
        let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            header_end = raw.windows(4).position(|w| w == b"\r\n\r\n");
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if raw.len() > MAX_LOCAL_HTTP_BYTES {
            return Err("本地 CDP HTTP 响应过大。".into());
        }
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = Some(pos);
            break;
        }
    }

    let pos = header_end.ok_or_else(|| "无效的本地 HTTP 响应。".to_string())?;
    let headers = String::from_utf8_lossy(&raw[..pos]);
    let content_len = headers.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| v.trim().parse::<usize>().ok())
            .flatten()
    });

    let body_start = pos + 4;
    if let Some(len) = content_len {
        let cap = len.min(MAX_LOCAL_HTTP_BYTES);
        while raw.len() < body_start + cap {
            if Instant::now() >= deadline {
                return Err("本地 CDP HTTP 响应体超时。".into());
            }
            let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        let end = (body_start + cap).min(raw.len());
        return Ok(String::from_utf8_lossy(&raw[body_start..end]).into_owned());
    }

    loop {
        if Instant::now() >= deadline || raw.len() >= MAX_LOCAL_HTTP_BYTES {
            break;
        }
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(_) => break,
        }
    }
    let end = raw.len().min(MAX_LOCAL_HTTP_BYTES);
    Ok(String::from_utf8_lossy(&raw[body_start..end]).into_owned())
}

fn fetch_page_ws_url(port: u16, cancel: &AtomicBool) -> Result<String, String> {
    let mut last_err = String::new();
    for _ in 0..30 {
        if cancel.load(Ordering::Relaxed) {
            return Err("用户已取消转换。".into());
        }
        match http_request_local("GET", port, "/json/list") {
            Ok(body) => {
                if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&body) {
                    for item in items {
                        if item.get("type").and_then(|v| v.as_str()) == Some("page")
                            && let Some(ws) =
                                item.get("webSocketDebuggerUrl").and_then(|v| v.as_str())
                        {
                            return Ok(ws.to_string());
                        }
                    }
                }
            }
            Err(e) => last_err = e,
        }
        if let Ok(body) = http_request_local("PUT", port, "/json/new?about:blank")
            && let Ok(item) = serde_json::from_str::<Value>(&body)
            && let Some(ws) = item.get("webSocketDebuggerUrl").and_then(|v| v.as_str())
        {
            return Ok(ws.to_string());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(if last_err.is_empty() {
        "未能获取无头浏览器页面调试地址。".into()
    } else {
        format!("未能获取无头浏览器页面调试地址: {last_err}")
    })
}

fn cdp_call(
    socket: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>,
    next_id: &mut u64,
    method: &str,
    params: Value,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<Value, String> {
    let id = *next_id;
    *next_id += 1;
    let payload = json!({ "id": id, "method": method, "params": params });
    socket
        .send(Message::Text(payload.to_string().into()))
        .map_err(|e| {
            crate::tr_format!("发送 CDP 请求失败: {}", "Failed to send CDP request: {}", e)
        })?;

    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(crate::tr_format!(
                "用户已取消转换。",
                "Conversion cancelled by user."
            ));
        }
        if Instant::now() >= deadline {
            return Err(crate::tr_format!(
                "等待 CDP {} 响应超时。",
                "Timed out waiting for CDP {}.",
                method
            ));
        }
        let msg = match socket.read() {
            Ok(msg) => msg,
            Err(tungstenite::Error::Io(ref e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(e) => {
                return Err(crate::tr_format!(
                    "读取 CDP 响应失败: {}",
                    "Failed to read CDP response: {}",
                    e
                ));
            }
        };
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => {
                return Err(crate::tr_format!(
                    "CDP 连接已关闭。",
                    "CDP connection closed."
                ));
            }
            _ => continue,
        };
        let Ok(val) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        if val.get("id").and_then(|v| v.as_u64()) != Some(id) {
            continue;
        }
        if let Some(err) = val.get("error") {
            return Err(format!("CDP {method} error: {err}"));
        }
        return Ok(val.get("result").cloned().unwrap_or(Value::Null));
    }
}

fn cdp_eval(
    socket: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>,
    next_id: &mut u64,
    expression: &str,
    await_promise: bool,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<Value, String> {
    let res = cdp_call(
        socket,
        next_id,
        "Runtime.evaluate",
        json!({
            "expression": expression,
            "awaitPromise": await_promise,
            "returnByValue": true
        }),
        cancel,
        timeout,
    )?;
    if let Some(details) = res.get("exceptionDetails") {
        return Err(crate::tr_format!(
            "JS 执行异常: {}",
            "JavaScript evaluation error: {}",
            details
        ));
    }
    Ok(res["result"]["value"].clone())
}

pub fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return Err("无效的 Base64 数据长度。".into());
    }
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let (chunks, _) = clean.as_chunks::<4>();
    let last_idx = chunks.len().saturating_sub(1);
    for (i, chunk) in chunks.iter().enumerate() {
        let a = val(chunk[0]).ok_or_else(|| "无效的 Base64 字符。".to_string())?;
        let b = val(chunk[1]).ok_or_else(|| "无效的 Base64 字符。".to_string())?;
        if chunk[2] == b'=' && chunk[3] != b'=' {
            return Err("无效的 Base64 填充。".into());
        }
        if (chunk[2] == b'=' || chunk[3] == b'=') && i != last_idx {
            return Err("无效的 Base64 填充位置。".into());
        }
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or_else(|| "无效的 Base64 字符。".to_string())?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or_else(|| "无效的 Base64 字符。".to_string())?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_print_width_by_aspect_ratio() {
        assert_eq!(print_width_percent(531, 1004), 72);
        assert_eq!(print_width_percent(500, 750), 86);
        assert_eq!(print_width_percent(500, 650), 94);
        assert_eq!(print_width_percent(500, 550), 100);
        assert_eq!(print_width_percent(1304, 432), 100);
        assert_eq!(print_width_percent(0, 100), 100);
    }

    #[test]
    fn decodes_base64_cleanly() {
        assert_eq!(decode_base64("SGVsbG8=").unwrap(), b"Hello");
        assert_eq!(decode_base64("YWJj").unwrap(), b"abc");
        assert!(decode_base64("bad").is_err());
        assert!(decode_base64("AA=A").is_err());
        assert!(decode_base64("AA==BBBB").is_err());
    }

    #[test]
    fn loads_bundled_mermaid_js_gz() {
        let script = load_mermaid_script().unwrap();
        assert!(script.len() > 100_000);
        assert!(script.contains("mermaid"));
    }

    #[test]
    fn claude_warm_mermaid_theme_uses_orthogonal_curves_and_warm_palette() {
        let vars = theme_variables(MermaidThemeId::ClaudeWarm);
        assert_eq!(vars["primaryColor"], "#f2efe7");
        assert_eq!(vars["primaryBorderColor"], "#c5beb3");
        assert_eq!(vars["secondaryColor"], "#f7e8e1");
        assert_eq!(vars["secondaryBorderColor"], "#c96a4b");
        assert_eq!(vars["edgeLabelBackground"], "#faf9f5");

        let cfg = theme_init_config(MermaidThemeId::ClaudeWarm);
        assert_eq!(cfg["securityLevel"], "strict");
        assert_eq!(cfg["flowchart"]["curve"], "basis");
        assert!(
            cfg["themeCSS"]
                .as_str()
                .is_some_and(|css| css.contains("#b05538"))
        );

        let slate = theme_postprocess_palette(MermaidThemeId::CleanSlate);
        assert_eq!(slate["accentStroke"], "#3a6b68");
        assert_eq!(slate["labelBg"], "#fafaf7");
        let formal = theme_init_config(MermaidThemeId::FormalBlue);
        assert!(
            formal["themeCSS"]
                .as_str()
                .is_some_and(|css| css.contains("#1f4e79"))
        );

        let ink = theme_postprocess_palette(MermaidThemeId::InkVermilion);
        assert_eq!(ink["accentStroke"], "#a6392d");
        assert_eq!(ink["labelBg"], "#faf8f0");
        assert_eq!(
            theme_variables(MermaidThemeId::InkVermilion)["primaryTextColor"],
            "#272d2c"
        );

        let research = theme_postprocess_palette(MermaidThemeId::ResearchBurgundy);
        assert_eq!(research["accentStroke"], "#78233f");
        assert_eq!(research["labelBg"], "#ffffff");
        assert_eq!(
            theme_variables(MermaidThemeId::ResearchBurgundy)["primaryTextColor"],
            "#211d22"
        );

        let moss = theme_postprocess_palette(MermaidThemeId::FieldMoss);
        assert_eq!(moss["accentStroke"], "#37603a");
        assert_eq!(moss["labelBg"], "#fbfbf4");
        assert_eq!(
            theme_variables(MermaidThemeId::FieldMoss)["primaryTextColor"],
            "#233425"
        );
    }

    #[test]
    fn degrades_gracefully_when_browser_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let blocks = vec![MermaidBlock {
            id: "mmd-1".into(),
            code: "graph TD; A-->B;".into(),
        }];
        let cancel = AtomicBool::new(false);
        let out = render_mermaid_diagrams(
            &blocks,
            tmp.path(),
            MermaidThemeId::FormalBlue,
            2,
            r"Z:\nonexistent\browser.exe",
            &cancel,
        );
        // Only assert graceful degradation if no system browser is found OR warnings handle it
        if resolve_browser_candidates("").is_empty() {
            assert!(out.rendered.is_empty());
            assert!(!out.warnings.is_empty());
        }
    }

    #[test]
    fn parses_devtools_ports_across_hosts_and_gbk_noise() {
        assert_eq!(
            parse_devtools_port_from_line(
                "DevTools listening on ws://127.0.0.1:54321/devtools/browser/abc"
            ),
            Some(54321)
        );
        assert_eq!(
            parse_devtools_port_from_line(
                "DevTools listening on ws://localhost:9222/devtools/browser/abc"
            ),
            Some(9222)
        );
        assert_eq!(
            parse_devtools_port_from_line(
                "DevTools listening on ws://[::1]:61234/devtools/browser/abc"
            ),
            Some(61234)
        );
        assert_eq!(parse_devtools_port_from_line("ws://127.0.0.1:0/bad"), None);

        // Simulate Windows GBK/non-UTF-8 bytes in a line before DevTools output.
        let mut raw = Vec::new();
        raw.extend_from_slice(b"C:\\Users\\\xD5\xC5\xC8\xFD\\AppData local warning\r\n");
        raw.extend_from_slice(
            b"\r\nDevTools listening on ws://127.0.0.1:49999/devtools/browser/xyz\r\n",
        );
        let (port, recent) = scan_devtools_stderr(BufReader::new(&raw[..]));
        assert_eq!(port, Some(49999));
        assert_eq!(recent.len(), 1);
    }

    #[test]
    fn reads_devtools_active_port_file() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(read_devtools_active_port_file(tmp.path()), None);
        fs::write(
            tmp.path().join("DevToolsActivePort"),
            "58888\n/devtools/browser/id\n",
        )
        .unwrap();
        assert_eq!(read_devtools_active_port_file(tmp.path()), Some(58888));
        fs::write(tmp.path().join("DevToolsActivePort"), "not-a-port\n").unwrap();
        assert_eq!(read_devtools_active_port_file(tmp.path()), None);
    }
}
