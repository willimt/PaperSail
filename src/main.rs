#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod association;
mod dictionary;
mod dpapi;
mod find_input;
mod i18n;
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
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::HSTRING;

fn show_error(message: String) {
    eprintln!("{message}");
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            &HSTRING::from("PaperSail"),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn main() {
    update::wait_for_previous_instance();
    i18n::set_language(preferences::Preferences::peek_language());
    let paths: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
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
    Application::new().run(move |cx: &mut App| {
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
                ..Default::default()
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
                cx.activate(true);
                cx.spawn(async move |cx| {
                    while let Ok(paths) = requests.recv().await {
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
