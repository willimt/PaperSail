use std::{fs, io};

use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "window-state.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct WindowState {
    monitor: String,
    // Outer frame in logical pixels, relative to the monitor's work area.
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    maximized: bool,
    fullscreen: bool,
}

impl WindowState {
    pub(crate) fn load() -> Option<Self> {
        let path = crate::preferences::data_dir().ok()?.join(FILE_NAME);
        let state: Self = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        state.valid().then_some(state)
    }

    pub(crate) fn save(&self) -> io::Result<()> {
        let path = crate::preferences::data_dir()
            .map_err(io::Error::other)?
            .join(FILE_NAME);
        crate::preferences::write_atomic(&path, &serde_json::to_vec(self)?)
    }

    pub(crate) fn fullscreen(&self) -> bool {
        self.fullscreen
    }

    fn valid(&self) -> bool {
        self.left.is_finite()
            && self.top.is_finite()
            && self.width.is_finite()
            && self.width > 0.
            && self.height.is_finite()
            && self.height > 0.
    }
}

#[cfg(windows)]
mod platform {
    use super::WindowState;
    use crate::settings_ui::window::native_handle;
    use gpui::{App, Bounds, Window, WindowBounds, WindowOptions, point, px, size};
    use std::mem::size_of;
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, POINT, PROPERTYKEY, RECT},
            Graphics::Gdi::{
                EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
                MONITOR_DEFAULTTOPRIMARY, MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
            },
            Storage::EnhancedStorage::{
                PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
                PKEY_AppUserModel_RelaunchDisplayNameResource,
                PKEY_AppUserModel_RelaunchIconResource,
            },
            System::Com::StructuredStorage::PROPVARIANT,
            UI::{
                HiDpi::{GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI},
                Shell::{
                    PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
                    SetCurrentProcessExplicitAppUserModelID,
                },
                WindowsAndMessaging::{
                    GetWindowPlacement, GetWindowRect, IsIconic, IsWindow, IsZoomed,
                    SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SW_SHOWMAXIMIZED, SW_SHOWNORMAL,
                    SetWindowPlacement, WINDOWPLACEMENT,
                },
            },
        },
        core::{BOOL, HSTRING},
    };

    pub(crate) fn init_process_app_id() {
        if let Some(identity) = crate::update::taskbar_identity() {
            let _ = unsafe {
                SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(&identity.app_id))
            };
        }
    }

    fn set_window_string_property(store: &IPropertyStore, key: &PROPERTYKEY, value: &str) {
        let propvar = PROPVARIANT::from(value);
        let _ = unsafe { store.SetValue(key, &propvar) };
    }

    pub(super) fn apply_taskbar_identity_to_hwnd(
        hwnd: HWND,
        identity: &crate::update::TaskbarIdentity,
    ) {
        let Ok(store) = (unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) }) else {
            return;
        };
        set_window_string_property(&store, &PKEY_AppUserModel_ID, &identity.app_id);
        set_window_string_property(
            &store,
            &PKEY_AppUserModel_RelaunchCommand,
            &identity.relaunch_command,
        );
        set_window_string_property(
            &store,
            &PKEY_AppUserModel_RelaunchDisplayNameResource,
            &identity.display_name,
        );
        set_window_string_property(
            &store,
            &PKEY_AppUserModel_RelaunchIconResource,
            &identity.icon_resource,
        );
        let _ = unsafe { store.Commit() };
    }

    pub(crate) fn apply_taskbar_identity(window: &Window) {
        if let (Ok(hwnd), Some(identity)) =
            (native_handle(window), crate::update::taskbar_identity())
        {
            apply_taskbar_identity_to_hwnd(hwnd, &identity);
        }
    }

    pub(super) struct Monitor {
        pub(super) name: String,
        pub(super) origin: POINT,
        pub(super) work_origin: POINT,
        pub(super) work_width: i32,
        pub(super) work_height: i32,
        pub(super) frame_margin: i32,
        pub(super) scale: f64,
    }

    impl Monitor {
        fn from_handle(monitor: HMONITOR) -> Option<Self> {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }
                .ok()
                .ok()?;
            let mut dpi_x = 0;
            let mut dpi_y = 0;
            unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.ok()?;
            let area = info.monitorInfo.rcWork;
            if dpi_x == 0 || area.right <= area.left || area.bottom <= area.top {
                return None;
            }
            let device = info.szDevice.split(|value| *value == 0).next()?;
            Some(Self {
                name: String::from_utf16_lossy(device),
                // WINDOWPLACEMENT uses workspace coordinates. The work-area offset
                // from a left/top taskbar has already been removed by Windows.
                origin: POINT {
                    x: info.monitorInfo.rcMonitor.left,
                    y: info.monitorInfo.rcMonitor.top,
                },
                work_origin: POINT {
                    x: area.left,
                    y: area.top,
                },
                work_width: area.right - area.left,
                work_height: area.bottom - area.top,
                frame_margin: unsafe {
                    GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi_x)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi_x)
                },
                scale: f64::from(dpi_x) / 96.0,
            })
        }

        fn for_restore(name: &str) -> Option<Self> {
            unsafe extern "system" fn collect(
                monitor: HMONITOR,
                _: HDC,
                _: *mut RECT,
                data: LPARAM,
            ) -> BOOL {
                // EnumDisplayMonitors is synchronous and the vector lives until it returns.
                unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) }.push(monitor);
                BOOL(1)
            }
            let mut monitors: Vec<HMONITOR> = Vec::new();
            unsafe {
                let _ = EnumDisplayMonitors(
                    None,
                    None,
                    Some(collect),
                    LPARAM(&mut monitors as *mut _ as isize),
                );
            }
            monitors
                .into_iter()
                .filter_map(Self::from_handle)
                .find(|monitor| monitor.name == name)
                .or_else(|| {
                    Self::from_handle(unsafe {
                        MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
                    })
                })
        }
    }

    fn placement(hwnd: HWND) -> Option<WINDOWPLACEMENT> {
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        unsafe { GetWindowPlacement(hwnd, &mut placement) }.ok()?;
        Some(placement)
    }

    fn visible_frame(hwnd: HWND, monitor: &Monitor) -> Option<RECT> {
        // Win+arrow snapping can leave the pre-snap rectangle in WINDOWPLACEMENT.
        let mut rect = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
        let dx = monitor.origin.x - monitor.work_origin.x;
        let dy = monitor.origin.y - monitor.work_origin.y;
        Some(RECT {
            left: rect.left + dx,
            right: rect.right + dx,
            top: rect.top + dy,
            bottom: rect.bottom + dy,
        })
    }

    impl WindowState {
        pub(super) fn from_rect(monitor: &Monitor, rect: RECT, maximized: bool) -> Option<Self> {
            let state = Self {
                monitor: monitor.name.clone(),
                left: (f64::from(rect.left) - f64::from(monitor.origin.x)) / monitor.scale,
                top: (f64::from(rect.top) - f64::from(monitor.origin.y)) / monitor.scale,
                width: (f64::from(rect.right) - f64::from(rect.left)) / monitor.scale,
                height: (f64::from(rect.bottom) - f64::from(rect.top)) / monitor.scale,
                maximized,
                fullscreen: false,
            };
            state.valid().then_some(state)
        }

        pub(crate) fn capture(window: &Window, previous: Option<&Self>) -> Option<Self> {
            let hwnd = native_handle(window).ok()?;
            if unsafe { IsIconic(hwnd).as_bool() } {
                return None;
            }
            if window.is_fullscreen() {
                // GPUI removes the frame and stretches the HWND. Its current placement
                // no longer describes the window to which F11 should return.
                let mut state = previous?.clone();
                state.fullscreen = true;
                return Some(state);
            }
            let monitor =
                Monitor::from_handle(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) })?;
            let maximized = unsafe { IsZoomed(hwnd).as_bool() };
            let rect = if maximized {
                placement(hwnd)?.rcNormalPosition
            } else {
                visible_frame(hwnd, &monitor)?
            };
            Self::from_rect(&monitor, rect, maximized)
        }

        pub(crate) fn configure_window(&self, options: &mut WindowOptions, cx: &App) {
            let Some(monitor) = Monitor::for_restore(&self.monitor) else {
                return;
            };
            let logical = |value: i32| px((f64::from(value) / monitor.scale) as f32);
            let origin = point(logical(monitor.origin.x), logical(monitor.origin.y));
            let Some(display) = cx
                .displays()
                .into_iter()
                .find(|d| d.bounds().origin == origin)
            else {
                return;
            };
            options.display_id = Some(display.id());
            // GPUI accepts a logical client rectangle and adds the window frame.
            // Give the first paint its intended display and reader layout. The native
            // placement below also accounts for exact non-client insets and DPI changes.
            let rect = self.restored_rect(&monitor);
            let margin = monitor.frame_margin;
            let bounds = Bounds::new(
                point(logical(rect.left + margin), logical(rect.top + margin / 2)),
                size(
                    logical(rect.right - rect.left - 2 * margin),
                    logical(rect.bottom - rect.top - margin),
                ),
            );
            options.window_bounds = Some(if self.maximized && !self.fullscreen {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            });
        }

        pub(super) fn restored_rect(&self, monitor: &Monitor) -> RECT {
            let axis = |offset: f64, extent: f64, available: i32, minimum: f64| {
                // Snapped windows extend their invisible resize frame past the work area.
                let margin = if self.monitor == monitor.name {
                    monitor.frame_margin
                } else {
                    0
                };
                let extent = (extent.max(minimum) * monitor.scale)
                    .round()
                    .clamp(1., f64::from(available + 2 * margin))
                    as i32;
                let remaining = available - extent;
                let offset = if self.monitor == monitor.name {
                    (offset * monitor.scale)
                        .round()
                        .clamp(f64::from(-margin), f64::from(remaining + margin))
                        as i32
                } else {
                    remaining / 2
                };
                (offset, extent)
            };
            let (x, width) = axis(self.left, self.width, monitor.work_width, 550.);
            let (y, height) = axis(self.top, self.height, monitor.work_height, 400.);
            let left = monitor.origin.x + x;
            let top = monitor.origin.y + y;
            RECT {
                left,
                top,
                right: left + width,
                bottom: top + height,
            }
        }

        pub(crate) fn restore_frame(&self, window: &Window, cx: &App) {
            let Ok(hwnd) = native_handle(window) else {
                return;
            };
            let Some(monitor) = Monitor::for_restore(&self.monitor) else {
                return;
            };
            let rect = self.restored_rect(&monitor);
            let maximized = self.maximized;
            // SetWindowPlacement sends WM_SIZE and WM_MOVE synchronously. Run it
            // outside the view update so GPUI can process both callbacks.
            cx.foreground_executor()
                .spawn(async move {
                    if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                        return;
                    }
                    let Some(mut placement) = placement(hwnd) else {
                        return;
                    };
                    if unsafe { IsZoomed(hwnd).as_bool() } == maximized {
                        let current = if maximized {
                            Some(placement.rcNormalPosition)
                        } else {
                            visible_frame(hwnd, &monitor)
                        };
                        if current == Some(rect) {
                            return;
                        }
                    }
                    placement.rcNormalPosition = rect;
                    placement.showCmd = if maximized {
                        SW_SHOWMAXIMIZED
                    } else {
                        SW_SHOWNORMAL
                    }
                    .0 as u32;
                    if let Err(error) = unsafe { SetWindowPlacement(hwnd, &placement) } {
                        eprintln!("Could not restore the reader window: {error}");
                    }
                })
                .detach();
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::WindowState;
    use gpui::{App, Bounds, Window, WindowBounds, WindowOptions, point, px, size};

    pub(crate) fn init_process_app_id() {}

    pub(crate) fn apply_taskbar_identity(_window: &Window) {}

    impl WindowState {
        pub(crate) fn capture(window: &Window, previous: Option<&Self>) -> Option<Self> {
            if window.is_fullscreen() {
                let mut state = previous?.clone();
                state.fullscreen = true;
                return Some(state);
            }
            let b = window.bounds();
            let maximized = window.is_maximized();
            let state = Self {
                monitor: String::new(),
                left: f64::from(f32::from(b.origin.x)),
                top: f64::from(f32::from(b.origin.y)),
                width: f64::from(f32::from(b.size.width)),
                height: f64::from(f32::from(b.size.height)),
                maximized,
                fullscreen: false,
            };
            state.valid().then_some(state)
        }

        pub(crate) fn configure_window(&self, options: &mut WindowOptions, cx: &App) {
            let displays = cx.displays();
            let display = displays.first();
            let bounds = if let Some(display) = display {
                let avail = display.bounds();
                let w = px((self.width as f32).max(550.)).min(avail.size.width);
                let h = px((self.height as f32).max(400.)).min(avail.size.height);
                let x =
                    px(self.left as f32).clamp(avail.left(), (avail.right() - w).max(avail.left()));
                let y =
                    px(self.top as f32).clamp(avail.top(), (avail.bottom() - h).max(avail.top()));
                Bounds::new(point(x, y), size(w, h))
            } else {
                Bounds::new(
                    point(px(self.left as f32), px(self.top as f32)),
                    size(
                        px((self.width as f32).max(550.)),
                        px((self.height as f32).max(400.)),
                    ),
                )
            };
            if let Some(d) = display {
                options.display_id = Some(d.id());
            }
            options.window_bounds = Some(if self.maximized && !self.fullscreen {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            });
        }

        pub(crate) fn restore_frame(&self, _window: &Window, _cx: &App) {}
    }
}

pub(crate) use platform::{apply_taskbar_identity, init_process_app_id};

#[cfg(all(test, windows))]
mod tests {
    use super::platform::Monitor;
    use super::*;
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Storage::EnhancedStorage::{
        PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::{
        IPropertyStore, SHGetPropertyStoreForWindow,
    };

    fn monitor(name: &str, left: i32, width: i32, height: i32, scale: f64) -> Monitor {
        Monitor {
            name: name.into(),
            origin: POINT { x: left, y: 0 },
            work_origin: POINT { x: left, y: 0 },
            work_width: width,
            work_height: height,
            frame_margin: 8,
            scale,
        }
    }

    #[test]
    fn normal_frame_round_trips_on_a_secondary_display() {
        let display = monitor("left", -2560, 2560, 1440, 1.5);
        let rect = RECT {
            left: -2240,
            top: 124,
            right: -501,
            bottom: 1288,
        };
        let state = WindowState::from_rect(&display, rect, true).unwrap();
        assert!(state.maximized);
        assert_eq!(state.restored_rect(&display), rect);
        let rescaled = monitor("left", -1920, 1920, 1080, 1.);
        assert_eq!(
            state.restored_rect(&rescaled),
            RECT {
                left: -1707,
                top: 83,
                right: -548,
                bottom: 859
            }
        );
    }

    #[test]
    fn disconnected_monitor_rehomes_window_within_primary_work_area() {
        let removed = monitor("old", 1920, 2000, 1200, 1.);
        let state = WindowState::from_rect(
            &removed,
            RECT {
                left: 2040,
                top: 10,
                right: 3640,
                bottom: 610,
            },
            false,
        )
        .unwrap();
        let primary = monitor("new", 0, 1280, 720, 1.);
        assert_eq!(
            state.restored_rect(&primary),
            RECT {
                left: 0,
                top: 60,
                right: 1280,
                bottom: 660
            }
        );
        assert!(WindowState::from_rect(&primary, RECT::default(), false).is_none());
    }

    #[test]
    fn taskbar_identity_properties_round_trip_on_win32_window() {
        use windows::Win32::{
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            UI::WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE,
            },
        };
        use windows::core::{BSTR, w};

        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("PaperSailIdentityTest"),
                WINDOW_STYLE::default(),
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let identity = crate::update::TaskbarIdentity {
            app_id: "willimt.PaperSail".into(),
            relaunch_command: r#""C:\Program Files\PaperSail\PaperSail.exe""#.into(),
            display_name: "PaperSail".into(),
            icon_resource: r"C:\Program Files\PaperSail\PaperSail.exe,0".into(),
        };
        platform::apply_taskbar_identity_to_hwnd(hwnd, &identity);

        let store = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) }.unwrap();
        let app_id = unsafe { store.GetValue(&PKEY_AppUserModel_ID) }.unwrap();
        assert_eq!(BSTR::try_from(&app_id).unwrap(), "willimt.PaperSail");
        let relaunch = unsafe { store.GetValue(&PKEY_AppUserModel_RelaunchCommand) }.unwrap();
        assert_eq!(
            BSTR::try_from(&relaunch).unwrap(),
            r#""C:\Program Files\PaperSail\PaperSail.exe""#
        );
        drop(store);
        unsafe { DestroyWindow(hwnd) }.unwrap();
    }
}
