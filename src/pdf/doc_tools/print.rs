#[cfg(windows)]
use super::PdfDocument;
#[cfg(windows)]
use crate::i18n::tr;
#[cfg(not(windows))]
use crate::i18n::tr;

#[cfg(windows)]
pub(crate) struct RenderedPrintPage {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub size_pt: (f64, f64),
}

#[cfg(windows)]
pub(crate) fn render_print_page(
    doc: &PdfDocument,
    page: usize,
    annotations: bool,
) -> Result<RenderedPrintPage, String> {
    doc.permission(4, tr("文档权限不允许打印"))?;
    let quality = if unsafe { (doc.runtime.api.FPDF_GetDocPermissions)(doc.handle.raw) } & 2048 == 0
    {
        150.
    } else {
        300.
    };
    let size_pt = doc.page_size(page)?;
    let width = doc
        .safe_bitmap_width(page, 4096)?
        .min((size_pt.0 * quality / 72.).ceil().max(1.) as u32);
    let img = doc.render_with_flags(page, width, 0x800 | i32::from(annotations))?;
    Ok(RenderedPrintPage {
        width: img.width,
        height: img.height,
        bgra: img.bgra,
        size_pt,
    })
}

#[cfg(any(not(windows), test))]
pub(crate) fn prepare_printable_pdf(
    source: &std::path::Path,
    annotations: bool,
    out_path: &std::path::Path,
) -> Result<(), String> {
    if annotations {
        std::fs::copy(source, out_path)
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else if let Ok(mut doc) = lopdf::Document::load(source) {
        let pages: Vec<lopdf::ObjectId> = doc.get_pages().into_values().collect();
        for page_id in pages {
            if let Ok(lopdf::Object::Dictionary(dict)) = doc.get_object_mut(page_id) {
                dict.remove(b"Annots");
            }
        }
        if doc.save(out_path).is_ok() {
            return Ok(());
        }
        std::fs::copy(source, out_path)
            .map(|_| ())
            .map_err(|e| e.to_string())
    } else {
        std::fs::copy(source, out_path)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
mod platform {
    use super::RenderedPrintPage;
    use crate::i18n::tr;
    use windows::{
        Win32::{
            Foundation::{GlobalFree, HWND},
            Graphics::Gdi::*,
            Storage::Xps::*,
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            UI::Controls::Dialogs::*,
        },
        core::{HSTRING, PCWSTR},
    };

    struct ComStaGuard(bool);
    impl ComStaGuard {
        fn enter() -> Self {
            let ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            Self(ok)
        }
    }
    impl Drop for ComStaGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct PrintDialog(PRINTDLGW);
    impl Drop for PrintDialog {
        fn drop(&mut self) {
            unsafe {
                if !self.0.hDC.is_invalid() {
                    let _ = DeleteDC(self.0.hDC);
                }
                if !self.0.hDevMode.is_invalid() {
                    let _ = GlobalFree(Some(self.0.hDevMode));
                }
                if !self.0.hDevNames.is_invalid() {
                    let _ = GlobalFree(Some(self.0.hDevNames));
                }
            }
        }
    }

    pub(crate) struct PreparedPrint {
        dialog: PrintDialog,
        pages: std::ops::Range<usize>,
        copies: u16,
        collate: bool,
    }

    // PrintDialog owns unique GDI and global-memory handles returned by PrintDlgW and is
    // moved exclusively to the print thread without concurrent access.
    unsafe impl Send for PreparedPrint {}

    pub(crate) fn choose_print(page_count: usize) -> Result<Option<PreparedPrint>, String> {
        if page_count > u16::MAX as usize {
            return Err(tr("系统打印对话框最多处理 65535 页，请先提取需要的页面。").into());
        }
        let _com = ComStaGuard::enter();
        let mut dialog = PrintDialog(PRINTDLGW {
            lStructSize: std::mem::size_of::<PRINTDLGW>() as u32,
            hwndOwner: HWND::default(),
            Flags: PD_RETURNDC
                | PD_NOSELECTION
                | PD_USEDEVMODECOPIESANDCOLLATE
                | PD_HIDEPRINTTOFILE,
            nCopies: 1,
            nMinPage: 1,
            nFromPage: 1,
            nMaxPage: page_count as u16,
            nToPage: page_count as u16,
            ..Default::default()
        });
        if !unsafe { PrintDlgW(&mut dialog.0) }.as_bool() {
            let err = unsafe { CommDlgExtendedError() }.0;
            return if err == 0 {
                Ok(None)
            } else {
                Err(crate::tr_format!(
                    "无法打开系统打印对话框（{err}）",
                    "Could not open the system print dialog ({err})"
                ))
            };
        }
        let (first, last) = if (dialog.0.Flags & PD_PAGENUMS) == PD_PAGENUMS {
            (
                dialog.0.nFromPage.max(1) as usize - 1,
                usize::from(dialog.0.nToPage).min(page_count),
            )
        } else {
            (0, page_count)
        };
        Ok(Some(PreparedPrint {
            copies: dialog.0.nCopies.max(1),
            collate: (dialog.0.Flags & PD_COLLATE) == PD_COLLATE,
            dialog,
            pages: first..last,
        }))
    }

    pub(crate) fn print_with_renderer(
        prepared: PreparedPrint,
        title: &str,
        actual: bool,
        canceled: &impl Fn() -> bool,
        mut render_page: impl FnMut(usize) -> Result<RenderedPrintPage, String>,
    ) -> Result<String, String> {
        let _com = ComStaGuard::enter();
        let dc = prepared.dialog.0.hDC;
        let name = HSTRING::from(title);
        let info = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        spool(
            dc,
            &info,
            prepared.pages,
            prepared.copies,
            prepared.collate,
            actual,
            canceled,
            &mut render_page,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spool(
        dc: HDC,
        info: &DOCINFOW,
        pages: std::ops::Range<usize>,
        copies: u16,
        collate: bool,
        actual: bool,
        canceled: &impl Fn() -> bool,
        render_page: &mut dyn FnMut(usize) -> Result<RenderedPrintPage, String>,
    ) -> Result<String, String> {
        let count = pages.len();
        if count == 0 {
            return Err(tr("打印页码范围无效").into());
        }
        if unsafe { StartDocW(dc, info) } <= 0 {
            return Err(tr("无法启动打印任务，或已取消输出。").into());
        }
        let caps = |index| unsafe { GetDeviceCaps(Some(dc), index) };
        let (aw, ah) = (caps(HORZRES), caps(VERTRES));
        let dpi = (caps(LOGPIXELSX) as f64, caps(LOGPIXELSY) as f64);
        let copies = usize::from(copies.max(1));
        let order: Vec<usize> = if collate || copies == 1 {
            (0..copies).flat_map(|_| pages.clone()).collect()
        } else {
            pages
                .clone()
                .flat_map(|p| std::iter::repeat_n(p, copies))
                .collect()
        };
        let result = (|| {
            for i in order {
                if canceled() {
                    return Err(tr("已取消打印任务").to_owned());
                }
                let img = render_page(i)?;
                let (w, h) = img.size_pt;
                let (pw, ph) = (w * dpi.0 / 72., h * dpi.1 / 72.);
                let scale = if actual {
                    1.
                } else {
                    (f64::from(aw) / pw).min(f64::from(ah) / ph)
                };
                let (dw, dh) = (
                    (pw * scale).round().max(1.) as i32,
                    (ph * scale).round().max(1.) as i32,
                );
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: img.width as i32,
                        biHeight: -(img.height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                unsafe {
                    if StartPage(dc) <= 0 {
                        return Err(tr("打印机无法开始新页面").into());
                    }
                    SetStretchBltMode(dc, HALFTONE);
                    let lines = StretchDIBits(
                        dc,
                        (aw - dw) / 2,
                        (ah - dh) / 2,
                        dw,
                        dh,
                        0,
                        0,
                        img.width as i32,
                        img.height as i32,
                        Some(img.bgra.as_ptr().cast()),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                    if lines <= 0 || EndPage(dc) <= 0 {
                        return Err(crate::tr_format!(
                            "打印第 {} 页失败",
                            "Could not print page {}",
                            i + 1
                        ));
                    }
                }
            }
            if unsafe { EndDoc(dc) } <= 0 {
                return Err(tr("打印任务提交失败").into());
            }
            Ok(crate::tr_format!(
                "{count} 页已发送到打印机",
                "Pages sent to printer: {count}"
            ))
        })();
        if result.is_err() {
            unsafe {
                AbortDoc(dc);
            }
        }
        result
    }

    #[cfg(test)]
    pub(crate) fn check_virtual(doc: &super::PdfDocument, file: &std::path::Path) {
        use super::render_print_page;
        use windows::core::w;
        let _com = ComStaGuard::enter();
        // Always target the built-in PDF driver by name and supply its output file.
        let dc = unsafe {
            CreateDCW(
                w!("WINSPOOL"),
                w!("Microsoft Print to PDF"),
                PCWSTR::null(),
                None,
            )
        };
        assert!(!dc.is_invalid(), "Microsoft Print to PDF is unavailable");
        let _cleanup = PrintDialog(PRINTDLGW {
            hDC: dc,
            ..Default::default()
        });
        let path = HSTRING::from(file.as_os_str());
        let info = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: w!("PaperSail QA"),
            lpszOutput: PCWSTR(path.as_ptr()),
            ..Default::default()
        };
        spool(dc, &info, 1..2, 1, false, false, &|| false, &mut |page| {
            render_print_page(doc, page, true)
        })
        .unwrap();
    }
}

#[cfg(windows)]
pub(crate) use platform::{PreparedPrint, choose_print, print_with_renderer};

#[cfg(all(test, windows))]
pub(super) use platform::check_virtual;

#[cfg(target_os = "macos")]
pub(crate) fn print_pdf_file(
    pdf_path: &std::path::Path,
    title: &str,
    actual_size: bool,
) -> Result<Option<String>, String> {
    use std::ffi::{CStr, CString, c_char, c_int};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn papersail_macos_free_str(ptr: *mut c_char);
        fn papersail_macos_print_pdf(
            pdf_path: *const c_char,
            job_title: *const c_char,
            actual_size: c_int,
            out_err: *mut *mut c_char,
        ) -> c_int;
    }
    let c_path = CString::new(pdf_path.as_os_str().as_bytes())
        .map_err(|_| "Invalid PDF path for printing".to_owned())?;
    let c_title = CString::new(title).unwrap_or_default();
    let mut err_ptr: *mut c_char = std::ptr::null_mut();
    let rc = unsafe {
        papersail_macos_print_pdf(
            c_path.as_ptr(),
            c_title.as_ptr(),
            c_int::from(actual_size),
            &mut err_ptr,
        )
    };
    let err_msg = if !err_ptr.is_null() {
        let s = unsafe { CStr::from_ptr(err_ptr) }
            .to_string_lossy()
            .into_owned();
        unsafe { papersail_macos_free_str(err_ptr) };
        s
    } else {
        String::new()
    };
    match rc {
        1 => Ok(Some(tr("已发送打印任务").into())),
        0 => Ok(None),
        _ => Err(if err_msg.is_empty() {
            tr("打印失败").into()
        } else {
            err_msg
        }),
    }
}

#[cfg(target_os = "linux")]
pub(crate) async fn print_pdf_file_async(
    pdf_path: &std::path::Path,
    title: &str,
    actual_size: bool,
) -> Result<Option<String>, String> {
    use std::os::fd::AsFd;
    let portal_res = async {
        let file = std::fs::File::open(pdf_path).map_err(|e| e.to_string())?;
        let proxy = ashpd::desktop::print::PrintProxy::new()
            .await
            .map_err(|e| e.to_string())?;
        let pre = proxy
            .prepare_print(
                None,
                title,
                Default::default(),
                Default::default(),
                None,
                true,
            )
            .await
            .map_err(|e| e.to_string())?
            .response();
        match pre {
            Ok(prepared) => {
                proxy
                    .print(None, title, &file.as_fd(), Some(prepared.token), true)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok::<Option<String>, String>(Some(tr("已发送打印任务").into()))
            }
            Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    .await;

    if portal_res.is_ok() {
        return portal_res;
    }

    let mut cmd = std::process::Command::new("lp");
    cmd.args(["-t", title]);
    if !actual_size {
        cmd.args(["-o", "fit-to-page"]);
    }
    cmd.arg(pdf_path);
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(Some(tr("已发送打印任务").into())),
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            Err(if stderr.is_empty() {
                portal_res.unwrap_err()
            } else {
                stderr
            })
        }
        Err(_) => Err(portal_res.unwrap_err()),
    }
}

#[cfg(test)]
mod tests {
    use super::prepare_printable_pdf;

    #[test]
    fn prepare_printable_pdf_strips_annotations_when_disabled() {
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/pdf/fixtures/highlight-permissions.pdf");
        let dir = tempfile::tempdir().unwrap();
        let with_annots = dir.path().join("with.pdf");
        let without_annots = dir.path().join("without.pdf");

        prepare_printable_pdf(&fixture, true, &with_annots).unwrap();
        prepare_printable_pdf(&fixture, false, &without_annots).unwrap();

        let doc_with = lopdf::Document::load(&with_annots).unwrap();
        let doc_without = lopdf::Document::load(&without_annots).unwrap();
        assert_eq!(doc_with.get_pages().len(), doc_without.get_pages().len());
        for page_id in doc_without.get_pages().into_values() {
            let dict = doc_without.get_object(page_id).unwrap().as_dict().unwrap();
            assert!(!dict.has(b"Annots"));
        }
    }
}
