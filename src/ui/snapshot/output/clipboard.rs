use crate::pdf::snapshot::Snapshot;
use gpui::{App, Window};
use std::io;

pub(super) fn dib(image: &Snapshot, ppm: u32) -> Vec<u8> {
    // CF_DIB expects a BITMAPINFOHEADER followed by bottom-up, DWORD-aligned rows.
    let mut out = Vec::with_capacity(40 + image.bgra.len());
    for field in [40, image.width, image.height] {
        out.extend_from_slice(&field.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    for field in [0, image.bgra.len() as u32, ppm, ppm, 0, 0] {
        out.extend_from_slice(&field.to_le_bytes());
    }
    for row in image.bgra.rchunks_exact(image.width as usize * 4) {
        out.extend_from_slice(row);
    }
    out
}

#[cfg(windows)]
pub(super) fn write_image(
    window: &mut Window,
    _cx: &mut App,
    dib: &[u8],
    png: &[u8],
    _rgba: &[u8],
    _width: u32,
    _height: u32,
) -> io::Result<()> {
    use std::{mem, ptr};
    use windows::{
        Win32::{
            Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
            System::{
                DataExchange::{
                    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
                    SetClipboardData,
                },
                Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
                Ole::CF_DIB,
            },
        },
        core::w,
    };

    struct Block(HGLOBAL);

    impl Block {
        fn new(bytes: &[u8]) -> windows::core::Result<Self> {
            unsafe {
                let block = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
                let ptr = GlobalLock(block.0);
                if ptr.is_null() {
                    return Err(windows::core::Error::from_win32());
                }
                ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
                let _ = GlobalUnlock(block.0);
                Ok(block)
            }
        }

        fn publish(self, format: u32) -> windows::core::Result<()> {
            unsafe {
                SetClipboardData(format, Some(HANDLE(self.0.0)))?;
            }
            mem::forget(self); // The clipboard owns this HGLOBAL after SetClipboardData succeeds.
            Ok(())
        }
    }

    impl Drop for Block {
        fn drop(&mut self) {
            unsafe {
                let _ = GlobalFree(Some(self.0));
            }
        }
    }

    let owner: HWND = crate::settings_ui::window::native_handle(window)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if format == 0 {
        return Err(io::Error::last_os_error());
    }
    // Allocate everything first. A failed allocation must leave the previous clipboard intact.
    let dib = Block::new(dib)?;
    let png = Block::new(png)?;
    unsafe {
        OpenClipboard(Some(owner))
            .map_err(|_| io::Error::other(crate::i18n::tr("剪贴板正被占用，请重试。")))?;
        let result = EmptyClipboard()
            .and_then(|()| dib.publish(u32::from(CF_DIB.0)))
            .and_then(|()| png.publish(format));
        let close = CloseClipboard();
        result.and(close)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn write_image(
    _window: &mut Window,
    cx: &mut App,
    _dib: &[u8],
    png: &[u8],
    _rgba: &[u8],
    _width: u32,
    _height: u32,
) -> io::Result<()> {
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, png.to_vec());
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(super) fn write_image(
    _window: &mut Window,
    _cx: &mut App,
    _dib: &[u8],
    png: &[u8],
    rgba: &[u8],
    width: u32,
    height: u32,
) -> io::Result<()> {
    use std::borrow::Cow;
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::Mutex;

    // Keep the Clipboard instance alive so X11 selection ownership persists after return.
    static LINUX_CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

    let arboard_result = (|| -> Result<(), String> {
        let mut guard = LINUX_CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
        }
        let cb = guard.as_mut().expect("clipboard initialized");
        let data = arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: Cow::Borrowed(rgba),
        };
        if let Err(err) = cb.set_image(data) {
            *guard = None;
            return Err(err.to_string());
        }
        Ok(())
    })();

    if arboard_result.is_ok() {
        return Ok(());
    }

    let try_pipe = |program: &str, args: &[&str]| -> bool {
        let Ok(mut child) = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take()
            && stdin.write_all(png).is_err()
        {
            return false;
        }
        child.wait().is_ok_and(|s| s.success())
    };

    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && try_pipe("wl-copy", &["--type", "image/png"])
    {
        return Ok(());
    }
    if try_pipe("xclip", &["-selection", "clipboard", "-t", "image/png"]) {
        return Ok(());
    }

    Err(io::Error::other(arboard_result.unwrap_err()))
}
