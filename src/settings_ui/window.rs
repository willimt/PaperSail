use crate::{
    find_input::{FindInput, QueryChanged},
    i18n::{Language, language, tr},
    ui::Reader,
};
use gpui::{prelude::*, *};
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(windows)]
use windows::Win32::{
    Foundation::{GetLastError, HWND, SetLastError, WIN32_ERROR},
    UI::{
        Input::KeyboardAndMouse::EnableWindow,
        WindowsAndMessaging::{
            GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindowLongW, SWP_FRAMECHANGED, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
            SetWindowPos, WINDOW_LONG_PTR_INDEX, WS_EX_APPWINDOW,
        },
    },
};

#[cfg(windows)]
pub(crate) type NativeOwner = HWND;
#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct NativeOwner;

#[cfg(windows)]
pub(crate) fn native_handle(window: &Window) -> Result<NativeOwner> {
    let handle = HasWindowHandle::window_handle(window)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win) => Ok(HWND(win.hwnd.get() as *mut _)),
        _ => Err(std::io::Error::other(tr("无法获取 Windows 窗口句柄")).into()),
    }
}

#[cfg(not(windows))]
pub(crate) fn native_handle(_window: &Window) -> Result<NativeOwner> {
    Ok(NativeOwner)
}

#[cfg(windows)]
fn set_window_value(hwnd: HWND, index: WINDOW_LONG_PTR_INDEX, value: isize) -> Result<()> {
    // A zero previous value is valid for a window with no previous owner.
    unsafe {
        SetLastError(WIN32_ERROR(0));
        if SetWindowLongPtrW(hwnd, index, value as _) == 0 {
            let error = GetLastError();
            if error.0 != 0 {
                return Err(std::io::Error::from_raw_os_error(error.0 as i32).into());
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn attach_to_owner(window: &Window, owner: NativeOwner) -> Result<NativeOwner> {
    let hwnd = native_handle(window)?;
    set_window_value(hwnd, GWLP_HWNDPARENT, owner.0 as isize)?;
    // GPUI gives floating windows WS_EX_APPWINDOW. An owned window without
    // that bit shares its owner's taskbar button and keeps its normal frame.
    let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    set_window_value(hwnd, GWL_EXSTYLE, (style & !WS_EX_APPWINDOW.0) as isize)?;
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED
                | SWP_NOACTIVATE
                | SWP_NOMOVE
                | SWP_NOOWNERZORDER
                | SWP_NOSIZE
                | SWP_NOZORDER,
        )?;
    }
    Ok(hwnd)
}

#[cfg(not(windows))]
pub(crate) fn attach_to_owner(_window: &Window, _owner: NativeOwner) -> Result<NativeOwner> {
    Ok(NativeOwner)
}

#[cfg(windows)]
pub(crate) fn set_owner_enabled(owner: NativeOwner, enabled: bool) {
    unsafe {
        let _ = EnableWindow(owner, enabled);
    }
}

#[cfg(not(windows))]
pub(crate) fn set_owner_enabled(_owner: NativeOwner, _enabled: bool) {}

pub(crate) fn macos_traffic_light_position() -> Option<Point<Pixels>> {
    if cfg!(target_os = "macos") {
        Some(point(px(12.), px(10.)))
    } else {
        None
    }
}

pub(crate) struct SettingsWindow {
    pub(super) reader: Entity<Reader>,
    pub(super) picking_color: bool,
    draft_summary: Option<(usize, u64)>,
    filter: Entity<FindInput>,
    shortcut_editor: Entity<super::shortcuts::ShortcutEditor>,
    section_scroll: [ScrollHandle; super::CATEGORIES.len()],
    navigation_scroll: ScrollHandle,
    category_layout: Option<(Size<Pixels>, Pixels, usize)>,
    owner: AnyWindowHandle,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
    corner_subscription: Option<Subscription>,
    title_language: Language,
}

impl SettingsWindow {
    fn reveal_selected_category(&self, cx: &App) {
        let reader = self.reader.read(cx);
        let index = reader.settings_tab;
        let query = self.filter.read(cx).value().trim().to_lowercase();
        let item = if query.is_empty() {
            // Headings precede Preferences and Application.
            index + 1 + usize::from(index >= 5)
        } else {
            super::matching_categories(&query, &reader.prefs.shortcuts)
                .position(|(tab, _)| tab == index)
                .unwrap_or_default()
        };
        self.navigation_scroll.scroll_to_item(item);
    }

    pub(crate) fn open(
        reader: Entity<Reader>,
        section: Option<usize>,
        owner: &Window,
        cx: &mut App,
    ) -> Result<WindowHandle<Self>> {
        let display = owner.display(cx);
        let available = display.as_ref().map_or(owner.bounds(), |d| d.bounds());
        super::ai::ensure_ocr_languages(cx);
        let width = px(880.).min(available.size.width);
        let height = px(620.).min(available.size.height);
        let center = owner.bounds().center();
        let origin = point(
            (center.x - width * 0.5).clamp(available.left(), available.right() - width),
            (center.y - height * 0.5).clamp(available.top(), available.bottom() - height),
        );
        let options = WindowOptions {
            kind: WindowKind::Floating,
            show: !cfg!(windows),
            focus: !cfg!(windows),
            display_id: display.map(|d| d.id()),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                origin,
                size(width, height),
            ))),
            window_min_size: Some(size(px(520.).min(width), px(360.).min(height))),
            titlebar: Some(TitlebarOptions {
                title: Some(tr("PaperSail 设置").into()),
                appears_transparent: true,
                traffic_light_position: macos_traffic_light_position(),
            }),
            ..Default::default()
        };
        let native_owner = native_handle(owner)?;
        let owner = owner.window_handle();
        let reader_close = reader.clone();
        let handle = cx.open_window(options, move |window, cx| {
            window.on_window_should_close(cx, move |_, cx| {
                super::ai::flush_on_close(&reader_close, cx);
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |_, w, _| w.activate_window());
                });
                true
            });
            cx.new(|cx: &mut Context<Self>| {
                let filter = cx.new(|cx| FindInput::with_hint("搜索设置", cx));
                let shortcut_editor = cx.new(|_| super::shortcuts::ShortcutEditor::default());
                let subscriptions = vec![
                    cx.observe(&reader, |_, _, cx| cx.notify()),
                    cx.observe(&shortcut_editor, |_, _, cx| cx.notify()),
                    // Conditional actions such as removing a saved signature can remove their own tab stop.
                    cx.on_focus_lost(window, |this, window, _| window.focus(&this.focus)),
                    cx.subscribe(&filter, |this, _, _: &QueryChanged, cx| {
                        this.section_scroll[super::SHORTCUTS_SECTION].set_offset(Point::default());
                        this.navigation_scroll.set_offset(Point::default());
                        this.reveal_selected_category(cx);
                        this.shortcut_editor.update(cx, |e, cx| {
                            e.cancel(cx);
                        });
                        if !this.reader.read(cx).message.is_empty() {
                            this.reader.update(cx, |r, cx| {
                                r.message.clear();
                                cx.notify();
                            });
                        }
                        cx.notify();
                    }),
                    cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
                    cx.observe_window_activation(window, |this, w, cx| {
                        if w.is_window_active() {
                            this.reader.update(cx, |r, cx| r.refresh_shared_data(cx));
                        } else {
                            this.shortcut_editor.update(cx, |e, cx| {
                                e.cancel(cx);
                            });
                        }
                        cx.notify();
                    }),
                ];
                Self {
                    reader,
                    filter,
                    shortcut_editor,
                    section_scroll: std::array::from_fn(|_| ScrollHandle::new()),
                    navigation_scroll: ScrollHandle::new(),
                    category_layout: None,
                    owner,
                    picking_color: false,
                    draft_summary: None,
                    focus: cx.focus_handle(),
                    _subscriptions: subscriptions,
                    corner_subscription: None,
                    title_language: language(),
                }
            })
        })?;
        handle.update(cx, |this, window, cx| {
            let hwnd = match attach_to_owner(window, native_owner) {
                Ok(hwnd) => hwnd,
                Err(error) => {
                    window.remove_window();
                    return Err(error);
                }
            };
            this.reveal(section, window, cx);
            this.corner_subscription = super::corners::apply(hwnd, window, cx);
            Ok(())
        })??;
        Ok(handle)
    }

    pub(crate) fn refresh_draft_summary(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let summary = cx
                .background_executor()
                .spawn(async move { crate::ui::draft_summary() })
                .await;
            let _ = this.update(cx, |win, cx| {
                win.draft_summary = Some(summary);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        super::ai::flush_on_close(&self.reader, cx);
        window.remove_window();
        let owner = self.owner;
        App::defer(cx, move |cx| {
            let _ = owner.update(cx, |_, w, _| w.activate_window());
        });
    }

    pub(crate) fn reveal(
        &mut self,
        section: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reader.update(cx, |r, cx| {
            r.message.clear();
            if let Some(section) = section {
                r.settings_tab = section;
            }
            r.refresh_shared_data(cx);
        });
        self.shortcut_editor.update(cx, |e, cx| {
            e.cancel(cx);
        });
        self.refresh_draft_summary(cx);
        if section.is_some() && !self.filter.read(cx).value().is_empty() {
            self.filter.update(cx, |f, cx| f.clear(cx));
        }
        self.reveal_selected_category(cx);
        window.activate_window();
        window.focus(&self.filter.focus_handle(cx));
        cx.notify();
    }

    fn capture_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.shortcut_editor.read(cx).recording else {
            return;
        };
        window.prevent_default();
        cx.stop_propagation();
        if event.is_held {
            return;
        }
        match crate::shortcuts::KeyChord::from_keystroke(&event.keystroke) {
            Ok(chord) => {
                let pending = vec![chord];
                let conflicts = self
                    .reader
                    .read(cx)
                    .prefs
                    .shortcuts
                    .find_conflicts(action, &pending);
                if conflicts.is_empty() {
                    self.reader.update(cx, |r, cx| {
                        r.set_preference(cx, |p| p.shortcuts.set_bindings(action, pending));
                    });
                    self.shortcut_editor.update(cx, |e, cx| {
                        e.cancel(cx);
                    });
                } else {
                    self.shortcut_editor.update(cx, |e, cx| {
                        e.set_conflict(
                            super::shortcuts::ConflictPrompt {
                                action,
                                pending,
                                conflicts,
                            },
                            cx,
                        );
                    });
                }
            }
            Err(crate::shortcuts::CaptureError::Cancelled) => {
                self.shortcut_editor.update(cx, |e, cx| {
                    e.cancel(cx);
                });
            }
            Err(crate::shortcuts::CaptureError::ModifierOnly) => {}
            Err(err) => {
                self.shortcut_editor.update(cx, |e, cx| {
                    e.set_notice(action, err.message(), cx);
                });
            }
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let m = key.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        };
        let searching = self.filter.focus_handle(cx).is_focused(window);
        if m.alt
            || (if cfg!(target_os = "macos") {
                m.control
            } else {
                m.platform
            })
            || (searching && self.filter.read(cx).is_composing())
            || super::updates::is_composing(window, cx)
            || super::ai::is_composing(window, cx)
        {
            return;
        }
        if super::ai::is_input_focused(window, cx) && !primary && !m.shift && key.key == "escape" {
            window.focus(&self.focus);
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        match (primary, m.shift, key.key.as_str()) {
            (false, false, "up" | "down" | "enter") if searching => {
                let query = self.filter.read(cx).value().trim().to_lowercase();
                let matches: Vec<_> =
                    super::matching_categories(&query, &self.reader.read(cx).prefs.shortcuts)
                        .map(|(index, _)| index)
                        .collect();
                if !matches.is_empty() {
                    let selected = self.reader.read(cx).settings_tab;
                    let current = matches
                        .iter()
                        .position(|index| *index == selected)
                        .unwrap_or(0);
                    let next = match key.key.as_str() {
                        "up" => current.saturating_sub(1),
                        "down" => (current + 1).min(matches.len() - 1),
                        _ => current,
                    };
                    if selected != matches[next] {
                        self.shortcut_editor.update(cx, |e, cx| {
                            e.cancel(cx);
                        });
                    }
                    self.reader.update(cx, |r, cx| {
                        if r.settings_tab != matches[next] {
                            r.message.clear();
                        }
                        r.settings_tab = matches[next];
                        cx.notify();
                    });
                    if key.key == "enter" {
                        if matches[next] != super::SHORTCUTS_SECTION {
                            self.filter.update(cx, |input, cx| input.clear(cx));
                        }
                        window.focus(&self.focus);
                    }
                    self.reveal_selected_category(cx);
                }
            }
            (false, false, "enter") if super::updates::check_from_input(window, cx) => {}
            (false, false, "escape") if self.shortcut_editor.read(cx).has_conflict() => {
                self.shortcut_editor.update(cx, |e, cx| {
                    e.cancel(cx);
                });
            }
            (false, false, "escape") if !self.filter.read(cx).value().is_empty() => {
                self.filter.update(cx, |field, cx| field.clear(cx));
                window.focus(&self.filter.focus_handle(cx));
            }
            (false, false, "escape") | (true, false, "w") => {
                if !event.is_held {
                    self.close_window(window, cx);
                }
            }
            (true, false, "f" | ",") => {
                window.focus(&self.filter.focus_handle(cx));
                self.filter.update(cx, |field, cx| field.select_all(cx));
            }
            (false, false, "tab") => window.focus_next(),
            (false, true, "tab") => window.focus_prev(),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language_changed = self.title_language != language();
        if language_changed {
            self.title_language = language();
            window.set_window_title(tr("PaperSail 设置"));
        }
        let prefs = &self.reader.read(cx).prefs;
        let family = prefs.ui_font.clone();
        crate::typography::apply_size(window, prefs.ui_font_size);
        let layout = (
            window.viewport_size(),
            window.rem_size(),
            self.reader.read(cx).settings_tab,
        );
        if self.category_layout != Some(layout) || language_changed {
            self.category_layout = Some(layout);
            // GPUI updates the scroll viewport during prepaint. Reveal the
            // selection after that update so a smaller window uses its new bounds.
            let settings = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                if let Some(settings) = settings.upgrade() {
                    settings.read(cx).reveal_selected_category(cx);
                    window.refresh();
                }
            });
        }
        let windowed_border = self.corner_subscription.is_some() && !window.is_maximized();
        let (titlebar, body, border) = self.reader.update(cx, |r, cx| {
            (
                r.settings_titlebar(window, cx),
                r.settings_view(
                    window,
                    cx,
                    super::SettingsViewArgs {
                        filter: &self.filter,
                        shortcut_editor: &self.shortcut_editor,
                        section_scroll: &self.section_scroll,
                        navigation_scroll: &self.navigation_scroll,
                        settings_focus: &self.focus,
                        draft_summary: self.draft_summary,
                    },
                ),
                windowed_border.then(|| rgb(super::Colors::new(&r.prefs, window).line)),
            )
        });
        div()
            .id("settings-window")
            .capture_key_down(cx.listener(Self::capture_key))
            .on_key_down(cx.listener(Self::key))
            .font_family(family)
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when_some(border, |d, color| {
                d.rounded(px(super::corners::RADIUS))
                    .border_1()
                    .border_color(color)
                    .bg(color)
            })
            .child(titlebar)
            // GPUI's focus handler consumes mouse presses. Keep it below the
            // native caption so Windows can handle caption buttons and drags.
            .child(
                body.id("settings-content")
                    .tab_group()
                    .track_focus(&self.focus),
            )
    }
}
