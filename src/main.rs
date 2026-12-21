#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod association;
mod color_picker;
mod dictionary;
mod dpapi;
mod find_input;
mod i18n;
mod icons;
mod instance;
mod md2typst;
mod ocr;
mod pdf;
mod persistence;
mod preferences;
mod reader;
mod session;
mod settings_ui;
mod shortcuts;
mod typography;
mod ui;
mod update;
mod window_state;

use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use std::path::PathBuf;

fn show_error(message: String) {
    eprintln!("{message}");
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::HSTRING;
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(message),
                &HSTRING::from("PaperSail"),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        unsafe extern "C" {
            fn papersail_macos_alert(
                title: *const std::ffi::c_char,
                message: *const std::ffi::c_char,
            );
        }
        let msg = CString::new(message).unwrap_or_default();
        unsafe {
            papersail_macos_alert(c"PaperSail".as_ptr(), msg.as_ptr());
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::process::Command;
        let shown = Command::new("zenity")
            .args(["--error", "--title=PaperSail", "--text", &message])
            .status()
            .is_ok_and(|s| s.success());
        if !shown {
            let _ = Command::new("kdialog")
                .args(["--error", &message, "--title", "PaperSail"])
                .status();
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_menu {
    use crate::i18n::tr;
    use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, actions};

    actions!(papersail, [Quit, Hide, HideOthers, ShowAll]);

    pub(super) fn setup(cx: &mut App) {
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-h", Hide, None),
            KeyBinding::new("cmd-alt-h", HideOthers, None),
        ]);
        cx.set_menus(vec![Menu {
            name: "PaperSail".into(),
            items: vec![
                MenuItem::os_submenu(tr("服务"), SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action(tr("隐藏 PaperSail"), Hide),
                MenuItem::action(tr("隐藏其他"), HideOthers),
                MenuItem::action(tr("全部显示"), ShowAll),
                MenuItem::separator(),
                MenuItem::action(tr("退出 PaperSail"), Quit),
            ],
        }]);
    }
}

fn main() {
    update::wait_for_previous_instance();
    i18n::set_language(preferences::Preferences::peek_language());
    let mut paths: Vec<_> = std::env::args_os()
        .skip(1)
        .filter(|arg| {
            !(cfg!(target_os = "macos") && arg.to_str().is_some_and(|s| s.starts_with("-psn_")))
        })
        .map(PathBuf::from)
        .collect();
    let requests = match instance::connect(&paths, update::launch_active) {
        Ok(Some(requests)) => requests,
        Ok(None) => return,
        Err(error) => {
            show_error(crate::tr_format!(
                "无法连接到阅读窗口：{error}",
                "Could not connect to the reader window: {error}"
            ));
            return;
        }
    };
    // A launch forwarded to an older running reader must not migrate its live profile.
    let prefs = preferences::Preferences::load().unwrap_or_default();
    i18n::set_language(prefs.language);
    window_state::init_process_app_id();

    let (open_url_tx, open_url_rx) = async_channel::unbounded::<Vec<PathBuf>>();
    let app = Application::new().with_assets(icons::IconAssets);
    app.on_open_urls(move |urls| {
        let converted: Vec<PathBuf> = urls
            .into_iter()
            .filter_map(|raw| {
                url::Url::parse(&raw)
                    .ok()
                    .and_then(|u| u.to_file_path().ok())
                    .or_else(|| {
                        let p = PathBuf::from(raw);
                        p.exists().then_some(p)
                    })
            })
            .collect();
        if !converted.is_empty() {
            let _ = open_url_tx.try_send(converted);
        }
    });

    app.run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        macos_menu::setup(cx);
        while let Ok(extra) = open_url_rx.try_recv() {
            paths.extend(extra);
        }
        settings_ui::updates::init(&prefs, cx);
        settings_ui::ai::init(&prefs, cx);
        cx.on_window_closed(|cx| {
            if !cx
                .windows()
                .iter()
                .any(|w| w.downcast::<ui::Workspace>().is_some())
            {
                cx.quit();
            }
        })
        .detach();
        let mut options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1080.), px(760.)),
                cx,
            ))),
            window_min_size: Some(size(px(550.), px(400.))),
            titlebar: Some(TitlebarOptions {
                title: Some("PaperSail".into()),
                appears_transparent: true,
                traffic_light_position: settings_ui::window::macos_traffic_light_position(),
            }),
            ..Default::default()
        };
        let initial = window_state::WindowState::load();
        if let Some(state) = &initial {
            state.configure_window(&mut options, cx);
        }
        match cx.open_window(options, move |window, cx| {
            window_state::apply_taskbar_identity(window);
            if let Some(state) = &initial {
                if state.fullscreen() {
                    window.toggle_fullscreen();
                } else {
                    state.restore_frame(window, cx);
                }
            }
            cx.new(|cx| ui::Workspace::new(paths, initial, window, cx))
        }) {
            Ok(window) => {
                update::confirm_startup_healthy();
                cx.activate(true);
                for rx in [requests, open_url_rx] {
                    cx.spawn(async move |cx| {
                        while let Ok(paths) = rx.recv().await {
                            if window
                                .update(cx, |workspace, window, cx| {
                                    if !paths.is_empty() {
                                        workspace.open_paths(paths, window, cx);
                                    }
                                    window.activate_window();
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                }
            }
            Err(err) => {
                show_error(crate::tr_format!(
                    "无法创建 PaperSail 窗口：{err}",
                    "Could not create the PaperSail window: {err}"
                ));
                cx.quit();
            }
        }
    });
}
