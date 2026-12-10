use gpui::{Context, Subscription, Window};

pub(crate) const RADIUS: f32 = 4.0;

#[cfg(windows)]
pub(crate) fn apply<T: 'static>(
    hwnd: crate::settings_ui::window::NativeOwner,
    window: &mut Window,
    cx: &Context<T>,
) -> Option<Subscription> {
    use std::mem::size_of_val;
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL, DwmSetWindowAttribute},
            Gdi::{ClientToScreen, CreateRoundRectRgn, DeleteObject, ScreenToClient, SetWindowRgn},
        },
        UI::{
            HiDpi::GetDpiForWindow,
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GWL_STYLE, GetClientRect, GetWindowLongW, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT,
                HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsIconic, IsZoomed,
                WM_NCDESTROY, WM_NCHITTEST, WS_THICKFRAME,
            },
        },
    };

    // Cropping a Windows 10 window to its client area also clips its nonclient
    // resize grips. Expose the same native sizing commands along the inner edge.
    unsafe extern "system" fn resize_edges(
        hwnd: HWND,
        message: u32,
        wp: WPARAM,
        lp: LPARAM,
        id: usize,
        _: usize,
    ) -> LRESULT {
        unsafe {
            if message == WM_NCDESTROY {
                let _ = RemoveWindowSubclass(hwnd, Some(resize_edges), id);
            } else if message == WM_NCHITTEST && !IsZoomed(hwnd).as_bool() {
                let mut client = RECT::default();
                let mut point = POINT {
                    x: lp.0 as i16 as i32,
                    y: (lp.0 >> 16) as i16 as i32,
                };
                let grip = (GetDpiForWindow(hwnd) as f32 / 96. * RADIUS).round() as i32;
                if ScreenToClient(hwnd, &mut point).as_bool()
                    && GetClientRect(hwnd, &mut client).is_ok()
                {
                    let left = point.x < grip;
                    let right = point.x >= client.right - grip;
                    let top = point.y < grip;
                    let bottom = point.y >= client.bottom - grip;
                    let edge = match (left, right, top, bottom) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => return DefSubclassProc(hwnd, message, wp, lp),
                    };
                    return LRESULT(edge as isize);
                }
            }
            DefSubclassProc(hwnd, message, wp, lp)
        }
    }

    let preference = DWMWCP_ROUNDSMALL;
    if unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const preference).cast(),
            size_of_val(&preference) as u32,
        )
    }
    .is_ok()
    {
        return None;
    }

    let resizable = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & WS_THICKFRAME.0 != 0;
    if resizable && !unsafe { SetWindowSubclass(hwnd, Some(resize_edges), 1, 0) }.as_bool() {
        return None;
    }
    let mut applied = None;
    let mut update = move |scale: f32| unsafe {
        if IsIconic(hwnd).as_bool() {
            return;
        }
        if IsZoomed(hwnd).as_bool() {
            if applied.is_some() && SetWindowRgn(hwnd, None, true) != 0 {
                applied = None;
            }
            return;
        }
        let mut outer = RECT::default();
        let mut client = RECT::default();
        let mut origin = POINT::default();
        if GetWindowRect(hwnd, &mut outer).is_err()
            || GetClientRect(hwnd, &mut client).is_err()
            || !ClientToScreen(hwnd, &mut origin).as_bool()
        {
            return;
        }
        let left = origin.x - outer.left;
        let top = origin.y - outer.top;
        let diameter = (2. * RADIUS * scale).round().max(2.) as i32;
        let shape = (left, top, client.right, client.bottom, diameter);
        if applied == Some(shape) || client.right <= diameter || client.bottom <= diameter {
            return;
        }
        // Installing a region exposes the old nonclient frame on Windows 10.
        // Crop to the GPUI client surface so that frame cannot form a grey rim.
        let region = CreateRoundRectRgn(
            left,
            top,
            left + client.right + 1,
            top + client.bottom + 1,
            diameter,
            diameter,
        );
        if !region.is_invalid() {
            if SetWindowRgn(hwnd, Some(region), true) != 0 {
                applied = Some(shape); // Windows owns the region after success.
            } else {
                let _ = DeleteObject(region.into());
            }
        }
    };
    update(window.scale_factor());
    Some(cx.observe_window_bounds(window, move |_, w, _| update(w.scale_factor())))
}

#[cfg(not(windows))]
pub(crate) fn apply<T: 'static>(
    _hwnd: crate::settings_ui::window::NativeOwner,
    _window: &mut Window,
    _cx: &Context<T>,
) -> Option<Subscription> {
    None
}
