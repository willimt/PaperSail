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

struct OfferNotes {
    scroll: gpui::ScrollHandle,
    version: String,
    published_at: Option<String>,
    notes: Option<String>,
    html_url: Option<String>,
    asset_size: Option<u64>,
}

impl OfferNotes {
    fn from_offer(offer: &update::AvailableUpdate) -> Self {
        Self {
            scroll: gpui::ScrollHandle::new(),
            version: offer.version().to_owned(),
            published_at: offer.published_at().map(str::to_owned),
            notes: offer.notes().map(str::to_owned),
            html_url: offer.html_url(),
            asset_size: offer.asset_size(),
        }
    }
}

pub(crate) enum HeaderUpdateHint {
    Available { version: String },
    Prepared { version: String },
}

struct State {
    url: Entity<FindInput>,
    install_from: Option<PathBuf>,
    next: Option<update::AvailableUpdate>,
    offer_notes: Option<OfferNotes>,
    busy: bool,
    cancel_install: Option<Arc<AtomicBool>>,
    status: UpdateStatus,
    input_error: Option<InputError>,
    staged_version: Option<String>,
    skipped_version: Option<String>,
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
    Available {
        version: String,
        incremental: bool,
    },
    Skipped {
        version: String,
        incremental: bool,
    },
    Current,
    Prepared(String, Option<u64>),
    RolledBack {
        failed_version: String,
        rolled_back_to: Option<String>,
    },
    CheckFailed {
        error: String,
        retry_direct: bool,
    },
    Installing(Option<update::InstallProgress>),
    InstallFailed(String),
    RestartFailed(String),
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

    fn shows_release_notes(&self) -> bool {
        matches!(
            self,
            Self::Available { .. }
                | Self::Skipped { .. }
                | Self::Installing(_)
                | Self::Prepared(_, _)
                | Self::InstallFailed(_)
        )
    }

    fn label(&self) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Checking => tr("正在检查版本…").into(),
            Self::Available {
                version,
                incremental: true,
            } => crate::tr_format!("发现新版本 {version}。", "Version {version} is available."),
            Self::Available {
                version,
                incremental: false,
            } => crate::tr_format!(
                "发现新版本 {version}，可前往 GitHub Releases 下载更新。",
                "Version {version} is available. Download it from GitHub Releases."
            ),
            Self::Skipped { version, .. } => crate::tr_format!(
                "已跳过版本 {version}。你仍可随时查看说明或安装更新。",
                "Version {version} is skipped. You can still review its notes or install it."
            ),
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
            Self::RolledBack {
                failed_version,
                rolled_back_to: Some(prev),
            } => crate::tr_format!(
                "新版本 {failed_version} 未能正常启动，已自动回退到 {prev}。",
                "Version {failed_version} failed to start and was rolled back to {prev}."
            ),
            Self::RolledBack {
                failed_version,
                rolled_back_to: None,
            } => crate::tr_format!(
                "新版本 {failed_version} 未能正常启动，已自动回退到上一可用版本。",
                "Version {failed_version} failed to start and was rolled back to the previous working version."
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
        }
    }
}

pub(crate) fn header_hint(cx: &App) -> Option<HeaderUpdateHint> {
    let s = cx.try_global::<Center>()?.0.read(cx);
    if let Some(version) = &s.staged_version {
        return Some(HeaderUpdateHint::Prepared {
            version: version.clone(),
        });
    }
    match &s.status {
        UpdateStatus::Available { version, .. } => Some(HeaderUpdateHint::Available {
            version: version.clone(),
        }),
        _ => None,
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
    let skipped_version = prefs.skipped_update_version.clone();
    let rollback_notice = update::take_rollback_notice();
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
        let initial_status = match rollback_notice {
            Some(notice) => UpdateStatus::RolledBack {
                failed_version: notice.failed_version,
                rolled_back_to: notice.rolled_back_to,
            },
            None => UpdateStatus::Idle,
        };
        State {
            url,
            install_from: std::env::current_exe()
                .ok()
                .and_then(|p| packaged_directory(&p)),
            next: None,
            offer_notes: None,
            busy: false,
            cancel_install: None,
            status: initial_status,
            input_error: None,
            staged_version: None,
            skipped_version,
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
        if self.automatic && !self.busy {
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
                    let outcome = update::check_available(&value, &current, route);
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
                    Ok(Some(offer)) => {
                        s.last_check = checked_at;
                        let version = offer.version().to_owned();
                        let incremental = offer.is_incremental();
                        s.offer_notes = Some(OfferNotes::from_offer(&offer));
                        let skipped = s.skipped_version.as_deref() == Some(version.as_str());
                        s.status = if skipped {
                            UpdateStatus::Skipped {
                                version,
                                incremental,
                            }
                        } else {
                            UpdateStatus::Available {
                                version,
                                incremental,
                            }
                        };
                        s.next = if incremental {
                            s.install_from.as_ref().map(|_| offer)
                        } else {
                            Some(offer)
                        };
                    }
                    Ok(None) => {
                        s.last_check = checked_at;
                        if s.staged_version.is_none() {
                            s.offer_notes = None;
                        }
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

    fn skip_current_version(&mut self, cx: &mut Context<Self>) {
        let UpdateStatus::Available {
            version,
            incremental,
        } = &self.status
        else {
            return;
        };
        let version = version.clone();
        let incremental = *incremental;
        if let Err(error) =
            Preferences::update(|p| p.skipped_update_version = Some(version.clone()))
        {
            self.input_error = Some(InputError::Save(error));
            cx.notify();
            return;
        }
        self.input_error = None;
        self.skipped_version = Some(version.clone());
        self.status = UpdateStatus::Skipped {
            version,
            incremental,
        };
        cx.notify();
    }

    fn clear_skipped_version(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = Preferences::update(|p| p.skipped_update_version = None) {
            self.input_error = Some(InputError::Save(error));
            cx.notify();
            return;
        }
        self.input_error = None;
        self.skipped_version = None;
        if let UpdateStatus::Skipped {
            version,
            incremental,
        } = &self.status
        {
            self.status = UpdateStatus::Available {
                version: version.clone(),
                incremental: *incremental,
            };
        }
        cx.notify();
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
        let Some(running) = self.install_from.clone() else {
            return;
        };
        let Some(update::AvailableUpdate::Incremental(release)) = self.next.take() else {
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
                        if s.skipped_version.as_deref() == Some(version.as_str()) {
                            let _ = Preferences::update(|p| p.skipped_update_version = None);
                            s.skipped_version = None;
                        }
                        s.staged_version = Some(version.clone());
                        UpdateStatus::Prepared(version, Some(n))
                    }
                    Err(e) => {
                        if s.next.is_none()
                            && update::feed_url(&s.feed).ok().as_ref().map(|u| u.as_str())
                                == Some(fallback_release.source_str())
                        {
                            s.next = Some(update::AvailableUpdate::Incremental(fallback_release));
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

fn format_asset_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.)
    } else if bytes >= 1024 {
        format!("{:.0} KiB", bytes as f64 / 1024.)
    } else {
        format!("{bytes} B")
    }
}

// Our tagged notes have two language sections. Keep arbitrary feeds intact
// and put the matching section first without hiding the other language.
fn release_note_sections(notes: &str, language: Language) -> [&str; 2] {
    if language.is_english()
        && notes.lines().next() == Some("## 中文")
        && let Some(offset) = notes.find("\n## English")
    {
        let (zh, en) = notes.split_at(offset + 1);
        if en.lines().next() == Some("## English")
            && notes.lines().filter(|line| line.starts_with("## ")).count() == 2
        {
            return [en, zh.trim_end()];
        }
    }
    [notes, ""]
}

fn release_notes_card(meta: &OfferNotes, c: Colors) -> Div {
    let mut header = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .pb(px(8.))
        .border_b_1()
        .border_color(rgb(c.line));

    let mut title_row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(
            div()
                .text_size(BODY)
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("v{}", meta.version)),
        );
    if let Some(date) = &meta.published_at {
        title_row = title_row.child(
            div()
                .text_size(LABEL)
                .text_color(rgb(c.muted))
                .child(date.clone()),
        );
    }
    if let Some(size) = meta.asset_size {
        title_row = title_row.child(
            div()
                .text_size(LABEL)
                .text_color(rgb(c.muted))
                .child(format_asset_size(size)),
        );
    }
    header = header.child(title_row);

    if let Some(url) = meta.html_url.clone() {
        header = header.child(
            div()
                .id("open-release-page")
                .text_size(LABEL)
                .text_color(rgb(c.accent))
                .cursor_pointer()
                .hover(|d| d.underline())
                .child(tr("查看发布页"))
                .on_click(move |_, _, cx| cx.open_url(&url)),
        );
    }

    let mut body = div()
        .id("update-release-notes")
        .w_full()
        .max_h(px(220.))
        .pr(px(12.))
        .pt(px(8.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(LABEL);

    match meta.notes.as_deref().map(str::trim) {
        Some(notes) if !notes.is_empty() => {
            let sections = release_note_sections(notes, crate::i18n::language());
            for raw_line in sections.into_iter().flat_map(str::lines) {
                let line = raw_line.trim();
                if line.is_empty() {
                    body = body.child(div().flex_none().h(px(4.)));
                    continue;
                }
                if let Some(heading) = line
                    .strip_prefix("### ")
                    .or_else(|| line.strip_prefix("## "))
                    .or_else(|| line.strip_prefix("# "))
                {
                    body = body.child(
                        div()
                            .flex_none()
                            .pt(px(3.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(c.text))
                            .child(heading.trim().to_owned()),
                    );
                } else if let Some(item) =
                    line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
                {
                    body = body.child(
                        div()
                            .flex_none()
                            .flex()
                            .items_start()
                            .gap(px(6.))
                            .text_color(rgb(c.text))
                            .child(div().flex_none().text_color(rgb(c.muted)).child("•"))
                            .child(div().flex_1().min_w_0().child(item.trim().to_owned())),
                    );
                } else {
                    body = body.child(
                        div()
                            .flex_none()
                            .text_color(rgb(c.text))
                            .child(line.to_owned()),
                    );
                }
            }
        }
        _ => {
            body = body.child(
                div()
                    .text_color(rgb(c.muted))
                    .child(tr("该版本未附带更新说明，可前往发布页查看详情。")),
            );
        }
    }

    // GPUI scrolls every ancestor under the pointer. Hand the wheel back to
    // Settings only at the ends of the notes, or when they fit without scrolling.
    let scroll = meta.scroll.clone();
    let previous = scroll.offset().y;
    let notes = ScrollBar::auto_height("update-notes-scrollbar", &scroll, rgb(c.muted), body)
        .on_scroll_wheel(move |_, _, cx| {
            let bottom = -scroll.max_offset().height;
            if previous.clamp(bottom, px(0.)) != scroll.offset().y.clamp(bottom, px(0.)) {
                cx.stop_propagation();
            }
        });

    div()
        .mt(px(10.))
        .w_full()
        .flex_none()
        .p(px(10.))
        .bg(rgb(c.panel))
        .border_1()
        .border_color(rgb(c.line))
        .rounded(px(6.))
        .flex()
        .flex_col()
        .child(header)
        .child(notes)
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
                "每 24 小时检查一次，发现新版本时显示更新说明与下载链接。"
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
                .text_size(BODY)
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
                .text_size(BODY)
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
        if !edited {
            match &s.next {
                Some(update::AvailableUpdate::Incremental(_)) => {
                    let apply = center.clone();
                    actions = actions.child(button_style("安装增量更新", true, c).on_click(
                        move |_, window, cx| {
                            window.focus(&apply.read(cx).url.focus_handle(cx));
                            apply.update(cx, |s, cx| s.install(cx));
                        },
                    ));
                }
                Some(update::AvailableUpdate::Manual(manual)) => {
                    let url = manual
                        .download_url
                        .clone()
                        .unwrap_or_else(|| manual.html_url.clone());
                    let label = if manual.asset_name.is_some() {
                        "下载新版本"
                    } else {
                        "打开发布页"
                    };
                    actions = actions.child(
                        button_style(label, true, c).on_click(move |_, _, cx| cx.open_url(&url)),
                    );
                }
                None if s.staged_version.is_some() => {
                    actions = actions.child(button_style("立即重启", true, c).on_click(
                        cx.listener(|reader, _, _, cx| match update::restart_target() {
                            Ok(target) => reader.request_update_restart(target, cx),
                            Err(error) => {
                                let center = cx.global::<Center>().0.clone();
                                center.update(cx, |s, cx| {
                                    s.status = UpdateStatus::RestartFailed(error);
                                    cx.notify();
                                });
                            }
                        }),
                    ));
                }
                None => {}
            }
            if matches!(s.status, UpdateStatus::Available { .. }) && s.staged_version.is_none() {
                let skip = center.clone();
                actions =
                    actions.child(button_style("跳过此版本", false, c).on_click(
                        move |_, _, cx| skip.update(cx, |s, cx| s.skip_current_version(cx)),
                    ));
            } else if matches!(s.status, UpdateStatus::Skipped { .. }) && s.staged_version.is_none()
            {
                let unskip = center.clone();
                actions = actions.child(button_style("取消跳过", false, c).on_click(
                    move |_, _, cx| unskip.update(cx, |s, cx| s.clear_skipped_version(cx)),
                ));
            }
        }
        if !edited
            && update::is_official_feed(&s.feed)
            && !matches!(s.next, Some(update::AvailableUpdate::Manual(_)))
            && (s.install_from.is_none()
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
                .text_size(LABEL)
                .text_color(rgb(c.muted))
                .child(message),
        );
    }
    if !edited
        && s.status.shows_release_notes()
        && let Some(meta) = &s.offer_notes
    {
        section = section.child(release_notes_card(meta, c));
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
    fn bilingual_notes_start_in_the_interface_language() {
        for eol in ["\n", "\r\n"] {
            let zh = format!("## 中文{eol}- 上手练习");
            let en = format!("## English{eol}- Sample PDF");
            let notes = format!("{zh}{eol}{eol}{en}");
            assert_eq!(
                release_note_sections(&notes, Language::En),
                [en.as_str(), zh.as_str()]
            );
            assert_eq!(
                release_note_sections(&notes, Language::ZhCn),
                [notes.as_str(), ""]
            );
        }
    }

    #[test]
    fn other_release_note_formats_keep_their_order() {
        for notes in [
            "Release notes",
            "## 中文\n- 练习",
            "## 中文\n## English summary",
            "## 中文\n## English\n## Changes",
            "# Welcome\n## 中文\n## English",
        ] {
            assert_eq!(release_note_sections(notes, Language::En), [notes, ""]);
        }
    }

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
