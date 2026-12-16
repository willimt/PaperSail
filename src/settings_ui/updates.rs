use super::*;
use crate::{
    find_input::{FindInput, QueryChanged},
    update,
};
use gpui::{App, AppContext, Entity, Focusable, Global};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct State {
    url: Entity<FindInput>,
    install_from: Option<PathBuf>,
    next: Option<update::Release>,
    busy: bool,
    cancel_install: Option<Arc<AtomicBool>>,
    status: UpdateStatus,
    input_error: Option<InputError>,
    staged_version: Option<String>,
    feed: String,
    automatic: bool,
    last_check: u64,
    timer: Option<gpui::Task<()>>,
}
struct Center(Entity<State>);
impl Global for Center {}

enum InputError {
    InvalidUrl,
    Save(String),
    Unchecked,
}

enum UpdateStatus {
    Idle,
    Checking,
    Available(String),
    Current,
    Prepared(String, Option<u64>),
    CheckFailed { error: String, retry_direct: bool },
    Installing(Option<update::InstallProgress>),
    InstallFailed(String),
    RestartFailed(String),
    ManualReleaseOnly,
}

impl UpdateStatus {
    fn can_retry_direct(&self) -> bool {
        matches!(
            self,
            Self::CheckFailed {
                retry_direct: true,
                ..
            }
        )
    }

    fn label(&self) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Checking => tr("正在检查版本…").into(),
            Self::Available(version) => {
                crate::tr_format!("发现新版本 {version}。", "Version {version} is available.")
            }
            Self::Current => tr("当前已是最新版本。").into(),
            Self::Prepared(version, None) => crate::tr_format!(
                "已准备 {version}，下次启动时生效。",
                "Version {version} is ready. Restart PaperSail to apply it."
            ),
            Self::Prepared(version, Some(bytes)) => crate::tr_format!(
                "已准备 {version}，实际下载 {:.2} MiB。下次启动时生效。",
                "Version {version} is ready ({:.2} MiB downloaded). Restart PaperSail to apply it.",
                *bytes as f64 / 1_048_576.
            ),
            Self::CheckFailed {
                error,
                retry_direct: true,
            } => crate::tr_format!(
                "无法检查更新：{error}。点「直连重试」可仅在本次更新时跳过系统代理。",
                "Could not check for updates: {error}. Choose Retry directly to bypass the system proxy for this update."
            ),
            Self::CheckFailed { error, .. } => crate::tr_format!(
                "无法检查更新：{error}。可更改更新源或稍后重试。",
                "Could not check for updates: {error}. Check the URL or try again later."
            ),
            Self::Installing(Some(progress)) if progress.total_blocks > 0 => crate::tr_format!(
                "正在下载差异分块 {}/{}（{:.2} MiB）…",
                "Downloading update blocks {}/{} ({:.2} MiB)…",
                progress.completed_blocks,
                progress.total_blocks,
                progress.downloaded_bytes as f64 / 1_048_576.
            ),
            Self::Installing(_) => tr("正在校验本机文件并下载差异分块…").into(),
            Self::InstallFailed(error) => crate::tr_format!(
                "安装失败：{error}。当前版本仍可使用。",
                "Could not install the update: {error}. The current version is still available."
            ),
            Self::RestartFailed(error) => crate::tr_format!(
                "无法重启以应用更新：{error}。请手动关闭并重新打开 PaperSail。",
                "Could not restart to apply the update: {error}. Close and reopen PaperSail manually."
            ),
            Self::ManualReleaseOnly => tr(
                "当前平台暂未提供应用内增量更新源，请点击「下载官方发行版」前往 GitHub Releases 获取最新版本。",
            )
            .into(),
        }
    }
}

pub(super) fn is_composing(window: &Window, cx: &App) -> bool {
    let input = cx.global::<Center>().0.read(cx).url.read(cx);
    input.focus_handle(cx).is_focused(window) && input.is_composing()
}

pub(super) fn check_from_input(window: &Window, cx: &mut App) -> bool {
    let state = cx.global::<Center>().0.clone();
    if !state.read(cx).url.focus_handle(cx).is_focused(window) {
        return false;
    }
    state.update(cx, |s, cx| s.check(true, update::Route::System, cx));
    true
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn packaged_directory(exe: &Path) -> Option<PathBuf> {
    let running = exe.parent()?;
    let launcher = update::launcher_at(update::install_root(running))?;
    launcher.is_file().then(|| running.to_path_buf())
}

pub(crate) fn init(prefs: &Preferences, cx: &mut App) {
    let feed = prefs.update_feed.clone();
    let last_check = data_dir()
        .ok()
        .and_then(|dir| fs::read_to_string(dir.join("last-update-check")).ok())
        .and_then(|text| text.trim().parse::<u64>().ok())
        .unwrap_or(0)
        .min(now());
    let state = cx.new(|cx: &mut Context<State>| {
        let url = cx.new(|cx| FindInput::field(feed.clone(), "HTTPS 更新清单地址", false, cx));
        cx.subscribe(&url, |state, _, _: &QueryChanged, cx| {
            state.input_error = None;
            cx.notify();
        })
        .detach();
        let install_from = std::env::current_exe()
            .ok()
            .and_then(|p| packaged_directory(&p));
        cx.background_executor()
            .spawn(async move {
                if let Some(running) = install_from {
                    update::prune_old_versions(update::install_root(&running), &running);
                }
                crate::ui::prune_stale_drafts(Duration::from_secs(90 * 24 * 60 * 60));
            })
            .detach();
        State {
            url,
            install_from: std::env::current_exe()
                .ok()
                .and_then(|p| packaged_directory(&p)),
            next: None,
            busy: false,
            cancel_install: None,
            status: UpdateStatus::Idle,
            input_error: None,
            staged_version: None,
            feed,
            automatic: prefs.auto_check_updates,
            last_check,
            timer: None,
        }
    });
    cx.set_global(Center(state.clone()));
    state.update(cx, |s, cx| s.schedule(cx));
}

fn next_check_delay(last: u64, current: u64) -> Duration {
    const DAY: u64 = 24 * 60 * 60;
    Duration::from_secs(DAY.saturating_sub(current.saturating_sub(last)))
}

pub(super) fn set_automatic(enabled: bool, cx: &mut App) {
    let state = cx.global::<Center>().0.clone();
    state.update(cx, |s, cx| {
        if s.automatic != enabled {
            s.automatic = enabled;
            s.schedule(cx);
        }
    });
}
pub(crate) fn observe(cx: &mut Context<Reader>) {
    let entity = cx.global::<Center>().0.clone();
    cx.observe(&entity, |_, _, cx| cx.notify()).detach();
}
impl State {
    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        if self.automatic
            && !self.busy
            && (update::supports_incremental_updates() || !update::is_official_feed(&self.feed))
        {
            let delay = cx
                .background_executor()
                .timer(next_check_delay(self.last_check, now()));
            self.timer = Some(cx.spawn(async move |this, cx| {
                delay.await;
                let _ = this.update(cx, |s, cx| {
                    if s.automatic {
                        s.check(false, update::Route::System, cx);
                    }
                });
            }));
        }
    }

    fn check(&mut self, save: bool, route: update::Route, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if matches!(route, update::Route::Direct)
            && (!self.status.can_retry_direct() || self.url.read(cx).value().trim() != self.feed)
        {
            return;
        }
        let value = if save {
            self.url.read(cx).value().trim().to_owned()
        } else {
            self.feed.clone()
        };
        if let Err(e) = update::feed_url(&value) {
            if save {
                self.input_error = Some(InputError::InvalidUrl);
            } else {
                self.status = UpdateStatus::CheckFailed {
                    error: e,
                    retry_direct: false,
                };
            }
            cx.notify();
            return;
        }
        if save && let Err(e) = Preferences::update(|p| p.update_feed = value.clone()) {
            self.input_error = Some(InputError::Save(e));
            cx.notify();
            return;
        }
        self.input_error = None;
        self.next = None;
        self.feed = value.clone();
        self.timer = None;
        if !update::supports_incremental_updates() && update::is_official_feed(&value) {
            self.status = UpdateStatus::ManualReleaseOnly;
            cx.notify();
            return;
        }
        let checked_at = now();
        let current = self
            .staged_version
            .clone()
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
        self.busy = true;
        self.status = UpdateStatus::Checking;
        cx.notify();
        cx.spawn(async move |state, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let outcome = update::check_with_route(&value, &current, route);
                    if outcome.is_ok()
                        && let Ok(dir) = data_dir()
                    {
                        let _ = crate::preferences::write_atomic(
                            &dir.join("last-update-check"),
                            checked_at.to_string().as_bytes(),
                        );
                    }
                    outcome
                })
                .await;
            let _ = state.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(Some(release)) => {
                        s.last_check = checked_at;
                        s.status = UpdateStatus::Available(release.version().to_string());
                        s.next = s.install_from.as_ref().map(|_| release);
                    }
                    Ok(None) => {
                        s.last_check = checked_at;
                        s.status = s
                            .staged_version
                            .as_ref()
                            .map_or(UpdateStatus::Current, |v| {
                                UpdateStatus::Prepared(v.clone(), None)
                            })
                    }
                    Err(e) => {
                        // Retry automatically in ~1 hour instead of waiting a full 24h after transient errors.
                        s.last_check = checked_at.saturating_sub(23 * 60 * 60);
                        s.status = UpdateStatus::CheckFailed {
                            retry_direct: e.can_retry_direct(),
                            error: e.to_string(),
                        }
                    }
                }
                s.schedule(cx);
                cx.notify();
            });
        })
        .detach();
    }
    fn install(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.url.read(cx).value().trim() != self.feed {
            self.input_error = Some(InputError::Unchecked);
            cx.notify();
            return;
        }
        let (Some(release), Some(running)) = (self.next.take(), self.install_from.clone()) else {
            return;
        };
        let fallback_release = release.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        self.timer = None;
        self.busy = true;
        self.cancel_install = Some(cancel);
        self.status = UpdateStatus::Installing(None);
        cx.notify();
        let (prog_tx, prog_rx) = async_channel::unbounded();
        cx.spawn(async move |state, cx| {
            while let Ok(progress) = prog_rx.recv().await {
                if state
                    .update(cx, |s, cx| {
                        if matches!(s.status, UpdateStatus::Installing(_)) {
                            s.status = UpdateStatus::Installing(Some(progress));
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |state, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    update::install_with_progress(release, &running, &worker_cancel, |p| {
                        let _ = prog_tx.try_send(p);
                    })
                })
                .await;
            let _ = state.update(cx, |s, cx| {
                s.busy = false;
                s.cancel_install = None;
                s.status = match result {
                    Ok((version, n)) => {
                        s.staged_version = Some(version.clone());
                        UpdateStatus::Prepared(version, Some(n))
                    }
                    Err(e) => {
                        if s.next.is_none()
                            && update::feed_url(&s.feed).ok().as_ref().map(|u| u.as_str())
                                == Some(fallback_release.source_str())
                        {
                            s.next = Some(fallback_release);
                        }
                        UpdateStatus::InstallFailed(e)
                    }
                };
                s.schedule(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
pub(super) fn section(c: Colors, auto_check: bool, window: &Window, cx: &Context<Reader>) -> Div {
    let center = cx.global::<Center>().0.clone();
    let s = center.read(cx);
    let edited = s.url.read(cx).value().trim() != s.feed;
    let input_focused = s.url.focus_handle(cx).is_focused(window);
    let mut section = div()
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .child(section_label("版本更新", c))
        .child(toggle(
            c,
            "自动检查更新",
            if !update::supports_incremental_updates() {
                "当前平台暂不支持官方应用内增量更新，可前往 GitHub Releases 下载新版，或配置自定义更新源。"
            } else if s.install_from.is_some() {
                "每 24 小时检查一次，有新版本时可在此下载安装。"
            } else {
                "每 24 小时检查一次。安装版和便携版支持应用内增量更新。"
            },
            auto_check,
            true,
            cx,
            |p, on| p.auto_check_updates = on,
        ))
        .child(
            div()
                .pt_3()
                .pb_1()
                .text_size(gpui::rems(13. / 16.))
                .font_weight(FontWeight::MEDIUM)
                .child(tr("更新清单地址")),
        )
        .child(
            div()
                .px_2()
                .py(px(2.))
                .bg(rgb(c.panel))
                .border_1()
                .rounded(px(4.))
                .border_color(rgb(if input_focused { c.accent } else { c.line }))
                .text_size(gpui::rems(13. / 16.))
                .child(s.url.clone()),
        );
    let check = center.clone();
    if s.busy
        && let Some(cancel) = s.cancel_install.clone()
    {
        section = section.child(
            div()
                .w_full()
                .flex_none()
                .flex()
                .items_center()
                .pt(px(9.))
                .child(button_style("取消安装", false, c).on_click(move |_, _, _| {
                    cancel.store(true, Ordering::Relaxed);
                })),
        );
    } else if !s.busy {
        let mut actions = div()
            .w_full()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .pt(px(9.))
            .child(
                button_style("检查更新", false, c).on_click(move |_, window, cx| {
                    window.focus(&check.read(cx).url.focus_handle(cx));
                    check.update(cx, |s, cx| s.check(true, update::Route::System, cx));
                }),
            );
        if !edited && s.status.can_retry_direct() {
            let retry = center.clone();
            actions = actions.child(button_style("直连重试", false, c).on_click(
                move |_, _, cx| retry.update(cx, |s, cx| s.check(false, update::Route::Direct, cx)),
            ));
        }
        if s.next.is_some() && !edited {
            let apply = center.clone();
            actions = actions.child(button_style("安装增量更新", true, c).on_click(
                move |_, window, cx| {
                    window.focus(&apply.read(cx).url.focus_handle(cx));
                    apply.update(cx, |s, cx| s.install(cx));
                },
            ));
        } else if !edited && s.staged_version.is_some() {
            actions = actions.child(button_style("立即重启", true, c).on_click(cx.listener(
                |reader, _, _, cx| match update::restart_target() {
                    Ok(target) => reader.request_update_restart(target, cx),
                    Err(error) => {
                        let center = cx.global::<Center>().0.clone();
                        center.update(cx, |s, cx| {
                            s.status = UpdateStatus::RestartFailed(error);
                            cx.notify();
                        });
                    }
                },
            )));
        }
        if !edited
            && update::is_official_feed(&s.feed)
            && (!update::supports_incremental_updates()
                || s.install_from.is_none()
                || matches!(
                    s.status,
                    UpdateStatus::CheckFailed { .. } | UpdateStatus::InstallFailed(_)
                ))
        {
            actions = actions.child(button_style("下载官方发行版", false, c).on_click(
                |_, _, cx| cx.open_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest")),
            ));
        }
        section = section.child(actions);
    }
    let validation = match &s.input_error {
        Some(InputError::InvalidUrl) => update::feed_url(s.url.read(cx).value()).err(),
        Some(InputError::Save(error)) => Some(error.clone()),
        Some(InputError::Unchecked) => Some(tr("请先检查新地址的版本。").to_owned()),
        None => None,
    };
    let message = validation.unwrap_or_else(|| {
        if edited && s.busy {
            tr("正在处理上一个更新源，完成后可检查新地址。").into()
        } else if edited {
            tr("点击「检查更新」验证并保存此地址。").into()
        } else if matches!(s.status, UpdateStatus::Idle)
            && !update::supports_incremental_updates()
            && update::is_official_feed(&s.feed)
        {
            UpdateStatus::ManualReleaseOnly.label()
        } else {
            s.status.label()
        }
    });
    if !message.is_empty() {
        section = section.child(
            div()
                .pt(px(6.))
                .w_full()
                .flex_none()
                .min_w_0()
                .text_size(gpui::rems(12. / 16.))
                .text_color(rgb(c.muted))
                .child(message),
        );
    }
    section
}

pub(super) fn licenses(c: Colors, cx: &Context<Reader>) -> Div {
    let path = std::env::current_exe()
        .ok()
        .and_then(|p| {
            let dir = p.parent()?;
            let direct = dir.join("licenses");
            #[cfg(target_os = "macos")]
            if !direct.exists() {
                let resources = dir.join("../Resources/licenses");
                if resources.exists() {
                    return Some(resources);
                }
            }
            Some(direct)
        })
        .unwrap_or_else(|| PathBuf::from("licenses"));
    row(c, "第三方许可", "PDFium、Rust 依赖与词典数据的来源和授权。").child(button(
        "查看许可",
        false,
        c,
        cx,
        move |_, cx| cx.open_with_system(&path),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_check_waits_only_for_the_remaining_interval() {
        let last = 200_000;
        assert_eq!(next_check_delay(last, last), Duration::from_secs(86_400));
        assert_eq!(
            next_check_delay(last, last + 86_397),
            Duration::from_secs(3)
        );
        assert_eq!(next_check_delay(last, last + 90_000), Duration::ZERO);
        assert_eq!(next_check_delay(0, last), Duration::ZERO);
    }

    #[test]
    fn incremental_updates_require_a_packaged_launcher() {
        let exe_name = if cfg!(windows) {
            "PaperSail.exe"
        } else {
            "papersail"
        };
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let exe = root.join(exe_name);
        fs::write(&exe, []).unwrap();
        assert_eq!(packaged_directory(&exe), None);
        fs::write(root.join("PaperSail.portable"), []).unwrap();
        assert_eq!(packaged_directory(&exe).as_deref(), Some(root));
        let active = root.join("PaperSailVersions").join("a".repeat(64));
        assert_eq!(
            packaged_directory(&active.join(exe_name)).as_deref(),
            Some(active.as_path())
        );
    }
}
