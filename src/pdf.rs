//! Windows PDFium backend. Create one engine on the PDF worker and keep it there.
//! Documents retain the library and a read-only file mapping for their entire life.
use crate::i18n::tr;

pub(crate) mod doc_tools;
pub(crate) mod graphics;
pub(crate) mod highlights;
pub(crate) mod links;
pub(crate) mod notes;
mod original;
mod output;
pub(crate) use output::OutputTarget;
pub(crate) mod outline;
pub(crate) mod properties;
mod screen_text;
pub(crate) mod snapshot;
pub(crate) use snapshot::snapshot_region;
pub(crate) mod selection;

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::File;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::{self, NonNull};
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard};

type Raw = *mut c_void;
type Close = unsafe extern "system" fn(Raw);

mod search;
pub(crate) use search::{
    MAX_SEARCH_HITS, PageMatches, SearchBatch, SearchHit, SearchOptions, SearchRect,
};

#[repr(C)]
#[derive(Default)]
struct PageSize {
    width: f32,
    height: f32,
}

impl PageSize {
    fn points(self) -> Result<(f64, f64), String> {
        if self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
        {
            Ok((self.width.into(), self.height.into()))
        } else {
            Err(tr("PDF 页面尺寸无效").into())
        }
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, reserved: Raw, flags: u32) -> Raw;
    fn GetProcAddress(library: Raw, name: *const c_char) -> Raw;
    fn FreeLibrary(library: Raw) -> i32;
    fn CreateFileMappingW(
        file: Raw,
        security: Raw,
        protect: u32,
        hi: u32,
        lo: u32,
        name: *const u16,
    ) -> Raw;
    fn MapViewOfFile(mapping: Raw, access: u32, hi: u32, lo: u32, bytes: usize) -> Raw;
    fn UnmapViewOfFile(view: Raw) -> i32;
    fn CloseHandle(handle: Raw) -> i32;
}

pub(super) struct Module(NonNull<c_void>);

impl Module {
    #[cfg(windows)]
    fn open(path: &Path) -> Result<Self, String> {
        let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32
        let raw = unsafe { LoadLibraryExW(wide.as_ptr(), ptr::null_mut(), 0x100 | 0x800) };
        NonNull::new(raw).map(Self).ok_or_else(|| {
            crate::tr_format!(
                "无法加载 {}：{}",
                "Could not load {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            )
        })
    }

    #[cfg(unix)]
    fn open(path: &Path) -> Result<Self, String> {
        use std::os::unix::ffi::OsStrExt;
        let cpath = CString::new(path.as_os_str().as_bytes()).map_err(|_| {
            crate::tr_format!(
                "无法加载 {}：路径包含空字节",
                "Could not load {}: path contains interior NUL",
                path.display()
            )
        })?;
        let raw = unsafe { libc::dlopen(cpath.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        NonNull::new(raw).map(Self).ok_or_else(|| {
            let err = unsafe {
                let ptr = libc::dlerror();
                if ptr.is_null() {
                    "dlopen failed".to_owned()
                } else {
                    CStr::from_ptr(ptr).to_string_lossy().into_owned()
                }
            };
            crate::tr_format!(
                "无法加载 {}：{}",
                "Could not load {}: {}",
                path.display(),
                err
            )
        })
    }

    pub(super) fn symbol(&self, name: &CStr) -> Raw {
        #[cfg(windows)]
        unsafe {
            GetProcAddress(self.0.as_ptr(), name.as_ptr())
        }
        #[cfg(unix)]
        unsafe {
            libc::dlsym(self.0.as_ptr(), name.as_ptr())
        }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            FreeLibrary(self.0.as_ptr());
        }
        #[cfg(unix)]
        unsafe {
            libc::dlclose(self.0.as_ptr());
        }
    }
}

// The symbol names and C ABI match PDFium's public/fpdf{view,_text}.h.
macro_rules! pdf_symbols {
    ($($name:ident : fn($($arg:ty),*) $(-> $ret:ty)?),+ $(,)?) => {
        #[allow(non_snake_case, dead_code)]
        struct Api { $($name: unsafe extern "system" fn($($arg),*) $(-> $ret)?),+ }

        impl Api {
            fn load(module: &Module) -> Result<Self, String> {
                Ok(Self {
                    $($name: {
                        let sym = CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes())
                            .expect("symbol name");
                        let proc = module.symbol(sym);
                        if proc.is_null() { return Err(crate::tr_format!("PDFium 缺少接口 {}", "PDFium is missing the {} interface", stringify!($name))); }
                        unsafe { std::mem::transmute::<Raw, unsafe extern "system" fn($($arg),*) $(-> $ret)?>(proc) }
                    }),+
                })
            }
        }
    };
}

pdf_symbols! {
    FPDF_GetMetaText: fn(Raw,*const c_char,*mut c_void,u32)->u32,
    FPDF_GetFileVersion: fn(Raw,*mut c_int)->c_int,
    FPDF_GetPageLabel: fn(Raw,c_int,*mut c_void,u32)->u32,
    FPDFAction_GetURIPath: fn(Raw,Raw,*mut c_void,u32)->u32,
    FPDF_CreateNewDocument: fn() -> Raw,
    FPDF_ImportPagesByIndex: fn(Raw,Raw,*const c_int,u32,c_int) -> c_int,
    FPDFPage_CountObjects: fn(Raw) -> c_int,
    FPDFPage_GetObject: fn(Raw,c_int) -> Raw,
    FPDFPageObj_GetType: fn(Raw) -> c_int,
    FPDFFormObj_CountObjects: fn(Raw) -> c_int,
    FPDFFormObj_GetObject: fn(Raw,c_int) -> Raw,
    FPDFPage_SetRotation: fn(Raw,c_int),
    FPDF_GetSecurityHandlerRevision: fn(Raw) -> c_int,
    FPDFDOC_InitFormFillEnvironment: fn(Raw,*mut doc_tools::forms::FormInfo) -> Raw,
    FPDFDOC_ExitFormFillEnvironment: fn(Raw),
    FORM_OnAfterLoadPage: fn(Raw,Raw),
    FORM_OnBeforeClosePage: fn(Raw,Raw),
    FORM_SetFocusedAnnot: fn(Raw,Raw) -> c_int,
    FORM_ForceToKillFocus: fn(Raw) -> c_int,
    FORM_SelectAllText: fn(Raw,Raw) -> c_int,
    FORM_ReplaceSelection: fn(Raw,Raw,*const u16),
    FORM_OnChar: fn(Raw,Raw,c_int,c_int) -> c_int,
    FORM_SetIndexSelected: fn(Raw,Raw,c_int,c_int) -> c_int,
    FPDFAnnot_GetFormFieldType: fn(Raw,Raw) -> c_int,
    FPDFAnnot_GetFormFieldFlags: fn(Raw,Raw) -> c_int,
    FPDFAnnot_GetFormFieldName: fn(Raw,Raw,*mut u16,u32) -> u32,
    FPDFAnnot_GetFormFieldValue: fn(Raw,Raw,*mut u16,u32) -> u32,
    FPDFAnnot_GetOptionCount: fn(Raw,Raw) -> c_int,
    FPDFAnnot_IsOptionSelected: fn(Raw,Raw,c_int) -> c_int,
    FPDFAnnot_GetOptionLabel: fn(Raw,Raw,c_int,*mut u16,u32) -> u32,
    FPDFAnnot_IsChecked: fn(Raw,Raw) -> c_int,
    FPDF_FFLDraw: fn(Raw,Raw,Raw,c_int,c_int,c_int,c_int,c_int,c_int),
    FPDF_GetFormType: fn(Raw) -> c_int,
    FPDFLink_Enumerate: fn(Raw, *mut c_int, *mut Raw) -> c_int,
    FPDFLink_GetAnnot: fn(Raw, Raw) -> Raw,
    FPDFPage_CloseAnnot: fn(Raw),
    FPDFPage_CreateAnnot: fn(Raw, c_int) -> Raw,
    FPDFPage_GetAnnotCount: fn(Raw) -> c_int,
    FPDFPage_GetAnnot: fn(Raw, c_int) -> Raw,
    FPDFAnnot_GetSubtype: fn(Raw) -> c_int,
    FPDFPage_RemoveAnnot: fn(Raw, c_int) -> c_int,
    FPDFAnnot_CountAttachmentPoints: fn(Raw) -> usize,
    FPDFAnnot_GetAttachmentPoints: fn(Raw, usize, *mut [f32; 8]) -> c_int,
    FPDFAnnot_GetColor: fn(Raw, c_int, *mut u32, *mut u32, *mut u32, *mut u32) -> c_int,
    FPDFAnnot_GetNumberValue: fn(Raw, *const c_char, *mut f32) -> c_int,
    FPDFAnnot_GetObject: fn(Raw, c_int) -> Raw,
    FPDFPageObj_GetStrokeColor: fn(Raw, *mut u32, *mut u32, *mut u32, *mut u32) -> c_int,
    FPDFPageObj_GetFillColor: fn(Raw, *mut u32, *mut u32, *mut u32, *mut u32) -> c_int,
    FPDFAnnot_GetRect: fn(Raw, *mut [f32; 4]) -> c_int,
    FPDFAnnot_GetStringValue: fn(Raw, *const c_char, *mut u16, u32) -> u32,
    FPDFAnnot_SetStringValue: fn(Raw, *const c_char, *const u16) -> c_int,
    FPDFAnnot_SetRect: fn(Raw, *const [f32; 4]) -> c_int,
    FPDFAnnot_SetFlags: fn(Raw, c_int) -> c_int,
    FPDFAnnot_SetColor: fn(Raw, c_int, u32, u32, u32, u32) -> c_int,
    FPDFAnnot_AppendAttachmentPoints: fn(Raw, *const [f32; 8]) -> c_int,
    FPDFAnnot_SetAP: fn(Raw, c_int, *const u16) -> c_int,
    FPDFAnnot_GetAP: fn(Raw, c_int, *mut u16, u32) -> u32,
    FPDFAnnot_AddInkStroke: fn(Raw, *const [f32; 2], usize) -> c_int,
    FPDFPageObj_NewImageObj: fn(Raw) -> Raw,
    FPDFImageObj_SetBitmap: fn(*mut Raw, c_int, Raw, Raw) -> c_int,
    FPDFPageObj_SetMatrix: fn(Raw, *const [f32; 6]) -> c_int,
    FPDFAnnot_AppendObject: fn(Raw, Raw) -> c_int,
    FPDFPageObj_Destroy: fn(Raw),
    FPDF_SaveAsCopy: fn(Raw, *mut highlights::PdfWriter<'_>, u32) -> c_int,
    FPDFAnnot_GetFlags: fn(Raw) -> c_int,
    FPDFLink_GetAnnotRect: fn(Raw, *mut [f32; 4]) -> c_int,
    FPDFLink_CountQuadPoints: fn(Raw) -> c_int,
    FPDFLink_GetQuadPoints: fn(Raw, c_int, *mut [f32; 8]) -> c_int,
    FPDFLink_GetDest: fn(Raw, Raw) -> Raw,
    FPDFLink_GetAction: fn(Raw) -> Raw,
    FPDFDest_GetView: fn(Raw, *mut u32, *mut f32) -> u32,
    FPDFDest_GetLocationInPage: fn(Raw, *mut c_int, *mut c_int, *mut c_int, *mut f32, *mut f32, *mut f32) -> c_int,
    FPDFPage_GetRotation: fn(Raw) -> c_int,
    FPDFBookmark_GetFirstChild: fn(Raw, Raw) -> Raw,
    FPDFBookmark_GetCount: fn(Raw) -> i32,
    FPDFBookmark_GetNextSibling: fn(Raw, Raw) -> Raw,
    FPDFBookmark_GetTitle: fn(Raw, Raw, u32) -> u32,
    FPDFBookmark_GetDest: fn(Raw, Raw) -> Raw,
    FPDFBookmark_GetAction: fn(Raw) -> Raw,
    FPDFAction_GetType: fn(Raw) -> u32,
    FPDFAction_GetDest: fn(Raw, Raw) -> Raw,
    FPDFDest_GetDestPageIndex: fn(Raw, Raw) -> c_int,
    FPDF_InitLibrary: fn(),
    FPDF_DestroyLibrary: fn(),
    FPDF_LoadMemDocument64: fn(*const c_void, usize, *const c_char) -> Raw,
    FPDF_GetLastError: fn() -> u32,
    FPDF_GetPageCount: fn(Raw) -> c_int,
    FPDF_GetDocPermissions: fn(Raw) -> u32,
    FPDF_GetPageSizeByIndexF: fn(Raw, c_int, *mut PageSize) -> c_int,
    FPDF_CloseDocument: fn(Raw),
    FPDF_LoadPage: fn(Raw, c_int) -> Raw,
    FPDF_ClosePage: fn(Raw),
    FPDF_GetPageWidthF: fn(Raw) -> f32,
    FPDF_GetPageHeightF: fn(Raw) -> f32,
    FPDFBitmap_CreateEx: fn(c_int, c_int, c_int, Raw, c_int) -> Raw,
    FPDFBitmap_Destroy: fn(Raw),
    FPDF_RenderPageBitmap: fn(Raw, Raw, c_int, c_int, c_int, c_int, c_int, c_int),
    FPDF_DeviceToPage: fn(Raw, c_int, c_int, c_int, c_int, c_int, c_int, c_int, *mut f64, *mut f64) -> c_int,
    FPDFText_LoadPage: fn(Raw) -> Raw,
    FPDFText_ClosePage: fn(Raw),
    FPDFText_CountChars: fn(Raw) -> c_int,
    FPDFText_GetUnicode: fn(Raw, c_int) -> u32,
    FPDFText_GetCharIndexAtPos: fn(Raw, f64, f64, f64, f64) -> c_int,
    FPDF_PageToDevice: fn(Raw, c_int, c_int, c_int, c_int, c_int, f64, f64, *mut c_int, *mut c_int) -> c_int,
    FPDFText_FindStart: fn(Raw, *const u16, u32, c_int) -> Raw,
    FPDFText_FindNext: fn(Raw) -> c_int,
    FPDFText_FindClose: fn(Raw),
    FPDFText_GetSchResultIndex: fn(Raw) -> c_int,
    FPDFText_GetSchCount: fn(Raw) -> c_int,
    FPDFText_CountRects: fn(Raw, c_int, c_int) -> c_int,
    FPDFText_GetRect: fn(Raw, c_int, *mut f64, *mut f64, *mut f64, *mut f64) -> c_int,
    FPDF_GetPageBoundingBox: fn(Raw, *mut search::PageBounds) -> c_int,
    FPDFText_GetCharBox: fn(Raw, c_int, *mut f64, *mut f64, *mut f64, *mut f64) -> c_int,
    FPDFText_GetLooseCharBox: fn(Raw, c_int, *mut search::PageBounds) -> c_int,
    FPDFText_GetCharAngle: fn(Raw, c_int) -> f32,
}

static ENGINE_LOCK: Mutex<()> = Mutex::new(());

struct Runtime {
    api: Api,
    screen_text: Option<screen_text::TextApi>,
    _module: Module,
    _owner: MutexGuard<'static, ()>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { (self.api.FPDF_DestroyLibrary)() }
    }
}

pub struct PdfEngine(Rc<Runtime>);

fn pdfium_library_name() -> &'static str {
    if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    }
}

fn library_path() -> Result<PathBuf, String> {
    if let Some(value) = std::env::var_os("PAPERSAIL_PDFIUM_LIB")
        .or_else(|| std::env::var_os("PAPERSAIL_PDFIUM_DLL"))
        .or_else(|| std::env::var_os("FOLIOFERRY_PDFIUM_DLL"))
        .or_else(|| std::env::var_os("PAPERRIPPLE_PDFIUM_DLL"))
    {
        let path = PathBuf::from(value);
        if !path.is_absolute() {
            return Err(tr("PAPERSAIL_PDFIUM_LIB 必须是动态库的绝对路径").into());
        }
        return Ok(path);
    }
    let lib_name = pdfium_library_name();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut path = exe.clone();
    path.set_file_name(lib_name);
    if path.is_file() {
        return Ok(path);
    }
    #[cfg(unix)]
    if let Some(exe_dir) = exe.parent()
        && let Some(parent) = exe_dir.parent()
    {
        #[cfg(target_os = "macos")]
        {
            let frameworks = parent.join("Frameworks").join(lib_name);
            if frameworks.is_file() {
                return Ok(frameworks);
            }
        }
        #[cfg(target_os = "linux")]
        {
            let lib_dir = parent.join("lib").join(lib_name);
            if lib_dir.is_file() {
                return Ok(lib_dir);
            }
        }
    }
    if cfg!(any(debug_assertions, test))
        && let Some(root) = option_env!("CARGO_MANIFEST_DIR")
    {
        for candidate in [
            Path::new(root).join("vendor/pdfium").join(lib_name),
            Path::new(root).join("vendor/pdfium/lib").join(lib_name),
        ] {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(crate::tr_format!(
        "找不到 PDF 引擎（{lib_name}），请将其放在应用程序旁边。",
        "PDF engine ({lib_name}) not found. Place it next to the application."
    ))
}

pub(crate) const PASSWORD_REQUIRED: &str = "请输入此 PDF 的打开密码";

impl PdfEngine {
    pub fn load() -> Result<Self, String> {
        // The optional Typst fixture verification and the PDF integration
        // suite run in parallel in the Rust test harness. PDFium is process-global.
        #[cfg(test)]
        let owner = ENGINE_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        #[cfg(not(test))]
        let owner = ENGINE_LOCK
            .try_lock()
            .map_err(|_| tr("PDF 引擎已被另一个工作线程占用"))?;
        let path = library_path()?;
        let module = Module::open(&path)?;
        let api = Api::load(&module)?;
        let screen_text = screen_text::TextApi::load(&module);
        unsafe {
            (api.FPDF_InitLibrary)();
        }
        Ok(Self(Rc::new(Runtime {
            api,
            screen_text,
            _module: module,
            _owner: owner,
        })))
    }

    pub(crate) fn clear_backdrop(&self) {
        if let Some(text) = &self.0.screen_text {
            text.clear_backdrop();
        }
    }

    #[cfg(windows)]
    pub(crate) fn load_or_reuse(
        slot: &mut Option<Self>,
        path: &Path,
        password: Option<&str>,
    ) -> Result<PdfDocument, String> {
        if slot.is_none() {
            *slot = Some(Self::load()?);
        }
        slot.as_ref().unwrap().open(path, password)
    }

    pub fn open(&self, path: &Path, password: Option<&str>) -> Result<PdfDocument, String> {
        let memory = Rc::new(FileView::open(path)?);
        let password = password
            .map(CString::new)
            .transpose()
            .map_err(|_| tr("密码含有无效字符"))?;
        self.open_mapped(path, password, memory)
    }

    fn open_mapped(
        &self,
        path: &Path,
        password: Option<CString>,
        memory: Rc<FileView>,
    ) -> Result<PdfDocument, String> {
        let api = &self.0.api;
        let raw = unsafe {
            (api.FPDF_LoadMemDocument64)(
                memory.start.as_ptr(),
                memory.len,
                password.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
            )
        };
        if raw.is_null() {
            let reason = match unsafe { (api.FPDF_GetLastError)() } {
                2 => tr("无法读取文件"),
                3 => tr("格式无效或文件损坏"),
                4 => return Err(PASSWORD_REQUIRED.into()),
                5 => tr("不支持的加密方式"),
                _ => tr("解析文档失败"),
            };
            return Err(crate::tr_format!(
                "无法打开 PDF：{reason}",
                "Could not open the PDF: {reason}"
            ));
        }
        let handle = OwnedHandle {
            raw,
            close: api.FPDF_CloseDocument,
        };
        let count = unsafe { (api.FPDF_GetPageCount)(raw) };
        if count <= 0 {
            return Err(tr("PDF 中没有可读取的页面").into());
        }
        Ok(PdfDocument {
            selection_pages: Default::default(),
            form_env: Default::default(),
            editable_annotation_indices: Default::default(),
            handle,
            path: path.to_owned(),
            password,
            _memory: memory,
            runtime: self.0.clone(),
            count: count as usize,
        })
    }
}

struct FileView {
    start: NonNull<c_void>,
    len: usize,
    // Retain the file's share mode while PDFium may read lazily from the mapping.
    _file: File,
    #[cfg(unix)]
    version: original::FileVersion,
}

impl FileView {
    #[cfg(unix)]
    fn check_contents(&self) -> Result<(), String> {
        let current = original::FileVersion::read(&self._file).map_err(|e| e.to_string())?;
        if self.version.same_contents(current) {
            Ok(())
        } else {
            Err(crate::tr_format!(
                "原文件已被其他程序修改，请重新打开后重试。",
                "Another application modified the source file. Reopen it and try again."
            ))
        }
    }

    #[cfg(windows)]
    fn open(path: &Path) -> Result<Self, String> {
        // Permit rename/replace; prevent concurrent writes to the mapped bytes.
        let file = File::options()
            .read(true)
            .share_mode(0x1 | 0x4)
            .open(path)
            .map_err(|e| {
                crate::tr_format!("无法读取 {}：{e}", "Could not read {}: {e}", path.display())
            })?;
        let len = usize::try_from(file.metadata().map_err(|e| e.to_string())?.len())
            .map_err(|_| tr("文件超出进程地址空间"))?;
        if len == 0 {
            return Err(tr("PDF 文件为空").into());
        }
        let mapping = unsafe {
            CreateFileMappingW(
                file.as_raw_handle(),
                ptr::null_mut(),
                0x02,
                0,
                0,
                ptr::null(),
            )
        };
        if mapping.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let raw = unsafe { MapViewOfFile(mapping, 0x04, 0, 0, len) };
        let start = NonNull::new(raw).ok_or_else(|| std::io::Error::last_os_error().to_string());
        // The mapped view keeps its own reference to the mapping object.
        unsafe {
            CloseHandle(mapping);
        }
        Ok(Self {
            start: start?,
            len,
            _file: file,
        })
    }

    #[cfg(unix)]
    fn open(path: &Path) -> Result<Self, String> {
        use std::os::unix::io::AsRawFd;
        let file = File::open(path).map_err(|e| {
            crate::tr_format!("无法读取 {}：{e}", "Could not read {}: {e}", path.display())
        })?;
        let version = original::FileVersion::read(&file).map_err(|e| e.to_string())?;
        let len = usize::try_from(version.len).map_err(|_| tr("文件超出进程地址空间"))?;
        if len == 0 {
            return Err(tr("PDF 文件为空").into());
        }
        let raw = unsafe {
            libc::mmap(
                ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                file.as_raw_fd(),
                0,
            )
        };
        if raw == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let start = NonNull::new(raw).ok_or_else(|| tr("无法映射 PDF 文件").to_owned())?;
        Ok(Self {
            start,
            len,
            _file: file,
            version,
        })
    }
}

impl Drop for FileView {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            UnmapViewOfFile(self.start.as_ptr());
        }
        #[cfg(unix)]
        unsafe {
            libc::munmap(self.start.as_ptr(), self.len);
        }
    }
}

struct OwnedHandle {
    raw: Raw,
    close: Close,
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.raw);
        }
    }
}

pub struct PdfDocument {
    // Release text pages and form environment first, then the document, its mapped bytes and its DLL.
    selection_pages: std::cell::RefCell<std::collections::VecDeque<Rc<selection::SelectionPage>>>,
    form_env: std::cell::RefCell<Option<doc_tools::forms::FormEnv>>,
    // Only used for pages being edited. Entries identify editable annotations, independent of the render mask.
    editable_annotation_indices:
        std::cell::RefCell<std::collections::VecDeque<(usize, Rc<[usize]>)>>,
    handle: OwnedHandle,
    path: PathBuf,
    password: Option<CString>,
    _memory: Rc<FileView>,
    runtime: Rc<Runtime>,
    count: usize,
}

pub struct RenderedPage {
    pub label: String,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub links: Vec<links::PageLink>,
    pub notes: Vec<notes::EmbeddedNote>,
    pub marks: Vec<highlights::EmbeddedMark>,
    pub text_boxes: Vec<graphics::Graphic>,
}

/// Extent of the entire page on the output device and the subrectangle to paint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RasterRegion {
    pub page_width: u32,
    pub page_height: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Inverse of the normalized device projection used for selection and search geometry.
fn page_point(api: &Api, page: Raw, x: f64, y: f64) -> Result<(f64, f64), String> {
    const GRID: i32 = 1 << 16;
    if !x.is_finite() || !y.is_finite() {
        return Err(tr("页面坐标无效").into());
    }
    let device = |v: f64| (v.clamp(0., 1.) * f64::from(GRID)).round() as i32;
    let (mut px, mut py) = (0., 0.);
    let ok = unsafe {
        (api.FPDF_DeviceToPage)(
            page,
            0,
            0,
            GRID,
            GRID,
            0,
            device(x),
            device(y),
            &mut px,
            &mut py,
        )
    };
    if ok == 0 || !px.is_finite() || !py.is_finite() {
        return Err(tr("无法换算页面坐标").into());
    }
    Ok((px, py))
}

const FPDF_ANNOT: i32 = 0x01;
const FPDF_LCD_TEXT: i32 = 0x02;

impl PdfDocument {
    /// Give an export its own mutable PDFium document, backed by exactly
    /// the immutable bytes the reader has open even after a file rename.
    fn working_copy(&self) -> Result<Self, String> {
        #[cfg(unix)]
        self._memory.check_contents()?;
        PdfEngine(self.runtime.clone()).open_mapped(
            &self.path,
            self.password.clone(),
            self._memory.clone(),
        )
    }

    pub(crate) fn password_str(&self) -> Option<&str> {
        self.password.as_ref().and_then(|p| p.to_str().ok())
    }

    pub fn page_count(&self) -> usize {
        self.count
    }

    pub fn can_annotate(&self) -> bool {
        // Permission bit 6 permits adding or modifying annotations.
        unsafe { (self.runtime.api.FPDF_GetDocPermissions)(self.handle.raw) & 0x20 != 0 }
    }

    fn page(&self, index: usize) -> Result<OwnedHandle, String> {
        if index >= self.count {
            return Err(tr("页码超出范围").into());
        }
        let api = &self.runtime.api;
        let raw = unsafe { (api.FPDF_LoadPage)(self.handle.raw, index as i32) };
        if raw.is_null() {
            return Err(tr("PDFium 无法载入当前页").into());
        }
        Ok(OwnedHandle {
            raw,
            close: api.FPDF_ClosePage,
        })
    }

    pub fn page_size(&self, index: usize) -> Result<(f64, f64), String> {
        if index >= self.count {
            return Err(tr("页码超出范围").into());
        }
        let mut size = PageSize::default();
        let ok = unsafe {
            (self.runtime.api.FPDF_GetPageSizeByIndexF)(self.handle.raw, index as c_int, &mut size)
        };
        if ok == 0 {
            return Err(crate::tr_format!(
                "无法读取第 {} 页的尺寸",
                "Could not read the dimensions of page {}",
                index + 1
            ));
        }
        size.points()
    }

    #[cfg(test)]
    pub fn render(&self, index: usize, width: u32) -> Result<RenderedPage, String> {
        let (pw, ph) = self.page_size(index)?;
        let height = (width as f64 * ph / pw).round().max(1.) as u32;
        self.render_for_screen(index, (width, height), false, false, &[])
    }

    pub(crate) fn render_for_screen(
        &self,
        index: usize,
        size: (u32, u32),
        enhanced_text: bool,
        lcd_text: bool,
        hidden: &[usize],
    ) -> Result<RenderedPage, String> {
        let page = self.page(index)?;
        let boxes = self.editable_text_boxes(page.raw, index);
        let marks = self.page_marks(page.raw);
        let _hidden =
            self.hide_requested_annotations(page.raw, index, hidden, Some((&boxes, &marks)))?;
        let flags = if lcd_text {
            FPDF_ANNOT | FPDF_LCD_TEXT
        } else {
            FPDF_ANNOT
        };
        let mut rendered =
            self.render_page(index, page.raw, size, flags, enhanced_text && !lcd_text)?;
        rendered.label = self.page_label(index);
        rendered.links = self.page_links(page.raw);
        rendered.notes = self.page_notes(page.raw);
        rendered.marks = marks;
        rendered.text_boxes = boxes;
        Ok(rendered)
    }

    pub(crate) fn render_thumbnail(
        &self,
        index: usize,
        size: (u32, u32),
    ) -> Result<RenderedPage, String> {
        let page = self.page(index)?;
        self.render_page(index, page.raw, size, 1, false)
    }

    #[cfg(windows)]
    fn render_with_flags(
        &self,
        index: usize,
        width: u32,
        flags: i32,
    ) -> Result<RenderedPage, String> {
        let api = &self.runtime.api;
        let page = self.page(index)?;
        let (pw, ph) = PageSize {
            width: unsafe { (api.FPDF_GetPageWidthF)(page.raw) },
            height: unsafe { (api.FPDF_GetPageHeightF)(page.raw) },
        }
        .points()?;
        let height = (width as f64 * ph / pw).round().max(1.0) as u32;
        self.render_page(index, page.raw, (width, height), flags, false)
    }

    fn render_page(
        &self,
        index: usize,
        page: Raw,
        (width, height): (u32, u32),
        flags: i32,
        enhanced_text: bool,
    ) -> Result<RenderedPage, String> {
        // Bound a single whole-page raster to 128 MiB, including atypical CAD page sizes.
        if width == 0
            || height == 0
            || width > 16_384
            || height > 32_768
            || u64::from(width) * u64::from(height) > 33_554_432
        {
            return Err(tr("当前缩放的页面过大，请降低缩放比例").into());
        }
        let area = RasterRegion {
            page_width: width,
            page_height: height,
            x: 0,
            y: 0,
            width,
            height,
        };
        Ok(RenderedPage {
            label: String::new(),
            width,
            height,
            bgra: self.paint_region(page, index, area, flags, enhanced_text)?,
            links: Vec::new(),
            notes: Vec::new(),
            marks: Vec::new(),
            text_boxes: Vec::new(),
        })
    }

    pub(crate) fn render_tile(
        &self,
        index: usize,
        area: RasterRegion,
        enhanced_text: bool,
        lcd_text: bool,
        hidden: &[usize],
    ) -> Result<Vec<u8>, String> {
        let page = self.page(index)?;
        let _hidden = self.hide_requested_annotations(page.raw, index, hidden, None)?;
        let flags = if lcd_text {
            FPDF_ANNOT | FPDF_LCD_TEXT
        } else {
            FPDF_ANNOT
        };
        self.paint_region(page.raw, index, area, flags, enhanced_text && !lcd_text)
    }

    fn paint_region(
        &self,
        page: Raw,
        index: usize,
        area: RasterRegion,
        flags: i32,
        enhanced_text: bool,
    ) -> Result<Vec<u8>, String> {
        let api = &self.runtime.api;
        let RasterRegion {
            page_width,
            page_height,
            x,
            y,
            width,
            height,
        } = area;
        if width == 0
            || height == 0
            || page_width > i32::MAX as u32
            || page_height > i32::MAX as u32
            || width > page_width
            || height > page_height
            || x > page_width - width
            || y > page_height - height
            || u64::from(width) * u64::from(height) > 33_554_432
        {
            return Err(tr("页面渲染区域超出范围").into());
        }
        let size = width as usize * height as usize * 4;
        let mut bgra = Vec::new();
        bgra.try_reserve_exact(size)
            .map_err(|_| tr("剩余内存不足，无法渲染页面"))?;
        bgra.resize(size, 255u8);
        // BGRA with opaque white paper. PDFium borrows the buffer until bitmap destruction.
        let pixels = bgra.as_mut_ptr();
        let raw = unsafe {
            (api.FPDFBitmap_CreateEx)(
                width as i32,
                height as i32,
                4,
                pixels.cast(),
                (width * 4) as i32,
            )
        };
        if raw.is_null() {
            return Err(tr("PDFium 无法创建页面位图").into());
        }
        let bitmap = OwnedHandle {
            raw,
            close: api.FPDFBitmap_Destroy,
        };
        let draw_content = |target, region: RasterRegion| unsafe {
            (api.FPDF_RenderPageBitmap)(
                target,
                page,
                -(region.x as i32),
                -(region.y as i32),
                region.page_width as i32,
                region.page_height as i32,
                0,
                flags,
            );
        };
        draw_content(bitmap.raw, area);
        if enhanced_text && let Some(text) = &self.runtime.screen_text {
            // The synchronous native draw has returned. Reborrow the same
            // bitmap storage before PDFium paints the widget layer into it.
            let plane = unsafe { std::slice::from_raw_parts_mut(pixels, size) };
            text.enhance(api, page, area, plane, draw_content);
        }
        doc_tools::forms::draw(self, page, index, bitmap.raw, area, flags);
        drop(bitmap);
        Ok(bgra)
    }

    fn text_page(&self, page: &OwnedHandle) -> Result<OwnedHandle, String> {
        let api = &self.runtime.api;
        let raw = unsafe { (api.FPDFText_LoadPage)(page.raw) };
        if raw.is_null() {
            return Err(tr("无法读取 PDF 文字层").into());
        }
        Ok(OwnedHandle {
            raw,
            close: api.FPDFText_ClosePage,
        })
    }

    #[cfg(test)]
    pub fn word_at(&self, index: usize, x: f64, y: f64) -> Result<Option<String>, String> {
        let point = selection::TextPoint { page: index, x, y };
        Ok(self
            .select_text(selection::SelectionQuery::Word(point), || false)?
            .dictionary_word)
    }
}

fn english_word_range(
    hit: i32,
    count: i32,
    at: impl Fn(i32) -> char,
) -> Option<std::ops::Range<i32>> {
    let letter = |c: char| c.is_ascii_alphabetic() || matches!(c, 'ﬀ'..='ﬆ');
    let part = |i: i32| {
        let c = at(i);
        letter(c)
            || (matches!(c, '\'' | '’' | '-' | '‐' | '‑')
                && i > 0
                && i + 1 < count
                && letter(at(i - 1))
                && letter(at(i + 1)))
    };
    if hit < 0 || hit >= count || !part(hit) {
        return None;
    }
    let (mut start, mut end) = (hit, hit + 1);
    while start > 0 && part(start - 1) {
        start -= 1;
        if end - start > 256 {
            return None;
        }
    }
    while end < count && part(end) {
        end += 1;
        if end - start > 256 {
            return None;
        }
    }
    Some(start..end)
}

fn dictionary_spelling(text: &str) -> String {
    let mut word = String::new();
    for c in text.chars() {
        match c {
            'ﬀ' => word.push_str("ff"),
            'ﬁ' => word.push_str("fi"),
            'ﬂ' => word.push_str("fl"),
            'ﬃ' => word.push_str("ffi"),
            'ﬄ' => word.push_str("ffl"),
            'ﬅ' | 'ﬆ' => word.push_str("st"),
            '’' => word.push('\''),
            '‐' | '‑' => word.push('-'),
            c => word.push(c),
        }
    }
    word
}

#[cfg(test)]
mod tests {
    use super::{PdfEngine, SearchOptions, dictionary_spelling, english_word_range};
    use std::fmt::Write as _;
    use std::path::PathBuf;

    struct TestFile(PathBuf);
    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    // Two actual PDF pages sharing an offset crop box. The second is rotated 90°.
    fn write_sample() -> TestFile {
        let text = "BT /F1 16 Tf 40 60 Td (River sediment) Tj 0 -21 Td (basin River) Tj ET\nBT /F2 10 Tf 40 92 Td (XYZ) Tj ET\nBT /F1 10 Tf -100 85 Td (outside) Tj ET\n";
        sample_with_text(text)
    }

    fn sample_with_text(text: &str) -> TestFile {
        let cmap = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /SampleUnicode def\n/CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n3 beginbfchar\n<58> <6CE5>\n<59> <6C99>\n<5A> <D83DDE80>\nendbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
        let page = "/Type /Page /Parent 2 0 R /MediaBox [-10 -10 215 125] /CropBox [10 20 210 120] /Resources << /Font << /F1 5 0 R /F2 7 0 R >> >> /Contents 6 0 R";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R /Outlines 9 0 R /PageLabels << /Nums [0 << /S /r /St 4 >> 1 << /S /D /P (A-) /St 12 >>] >> /Names << /Dests << /Names [(section) [4 0 R /XYZ 80 90 null]] >> >> >>".into(),
            "<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>".into(),
            format!("<< {page} /Annots [13 0 R 14 0 R 15 0 R 17 0 R 19 0 R 20 0 R 21 0 R] >>"),
            format!("<< {page} /Rotate 90 /Annots [16 0 R 22 0 R] >>"),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
            format!("<< /Length {} >>\nstream\n{text}endstream", text.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /ToUnicode 8 0 R >>".into(),
            format!("<< /Length {} >>\nstream\n{cmap}endstream", cmap.len()),
            "<< /Type /Outlines /First 10 0 R /Last 12 0 R /Count 4 >>".into(),
            "<< /Title <FEFF76EE5F55> /Parent 9 0 R /First 11 0 R /Last 18 0 R /Next 12 0 R /Count 2 /Dest [3 0 R /Fit] >>".into(),
            "<< /Title (Sediment) /Parent 10 0 R /Next 18 0 R /A << /S /GoTo /D (section) >> >>".into(),
            // A malformed circular sibling edge must not loop or duplicate entries.
            "<< /Title (External reference) /Parent 9 0 R /Next 10 0 R /A << /S /URI /URI (https://example.org/) >> >>".into(),
            "<< /Type /Annot /Subtype /Link /Rect [22 83 63 98] /Border [0 0 0] /Dest [4 0 R /Fit] >>".into(),
            "<< /Type /Annot /Subtype /Link /Rect [110 40 190 90] /QuadPoints [110 90 140 90 110 80 140 80 160 55 190 55 160 40 190 40] /Border [0 0 0] /A << /S /GoTo /D (section) >> >>".into(),
            "<< /Type /Annot /Subtype /Link /Rect [65 83 88 98] /Border [0 0 0] /A << /S /URI /URI (https://example.org/) >> >>".into(),
            "<< /Type /Annot /Subtype /Link /Rect [50 30 90 50] /Border [0 0 0] /Dest [3 0 R /FitH 67] >>".into(),
            "<< /Type /Annot /Subtype /Link /F 2 /Rect [12 22 20 29] /Border [0 0 0] /Dest [4 0 R /Fit] >>".into(),
            "<< /Title (Basin) /Parent 10 0 R /Prev 11 0 R /Dest [4 0 R /XYZ 130 50 null] >>".into(),
            "<< /Type /Annot /Subtype /Text /Rect [12 99 25 116] /Contents (Original comment) >>".into(),
            "<< /Type /Annot /Subtype /Text /Rect [12 70 25 86] /Contents (Hidden) /F 2 >>".into(),
            "<< /Type /Annot /Subtype /Text /Rect [12 22 25 38] /Contents (Locked) /PaperRippleNoteVersion (1) /F 512 >>".into(),
            "<< /Type /Annot /Subtype /Text /Rect [59 69 79 78] /F 16 /Contents (Always upright) /PaperRippleNoteVersion (1) /AP << /N 23 0 R >> >>".into(),
            "<< /Type /XObject /Subtype /Form /BBox [0 0 20 9] /Resources << >> /Length 23 >>\nstream\n1 0 1 rg 0 0 20 9 re f\nendstream".into(),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            writeln!(pdf, "{} 0 obj\n{object}\nendobj", index + 1).unwrap();
        }
        let xref = pdf.len();
        writeln!(pdf, "xref\n0 {}\n0000000000 65535 f ", offsets.len() + 1).unwrap();
        for offset in offsets {
            writeln!(pdf, "{offset:010} 00000 n ").unwrap();
        }
        writeln!(
            pdf,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
            objects.len() + 1
        )
        .unwrap();
        let name = format!(
            "PaperSail_泥沙_{}_{}.pdf",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, pdf).unwrap();
        TestFile(path)
    }

    #[test]
    fn renders_and_picks_words_on_cropped_and_rotated_pages() {
        let file = write_sample();
        let engine = PdfEngine::load().unwrap();
        let document = engine.open(&file.0, None).unwrap();
        {
            let sample = sample_with_text("BT /F1 12 Tf 20 80 Td (cat Cat cats scat.) Tj ET\n");
            let doc = engine.open(&sample.0, None).unwrap();
            for (match_case, whole_word, expected) in [
                (false, false, 4),
                (true, false, 3),
                (false, true, 2),
                (true, true, 1),
            ] {
                let options = SearchOptions {
                    match_case,
                    whole_word,
                };
                let matches = doc.search_page(0, "cat", options, 10, || false).unwrap();
                assert_eq!(
                    matches.hits.len(),
                    expected,
                    "case={match_case}, word={whole_word}"
                );
            }
        }
        {
            let row = format!("({}) Tj 0 -3 Td\n", "a ".repeat(50));
            let dense = sample_with_text(&format!("BT /F1 2 Tf 12 110 Td {}ET\n", row.repeat(24)));
            let doc = engine.open(&dense.0, None).unwrap();
            let matches = doc
                .search_page(0, "a", SearchOptions::default(), 1500, || false)
                .unwrap();
            assert_eq!(matches.hits.len(), 1200);
            assert!(!matches.truncated);
            let polls = std::cell::Cell::new(0);
            let interrupted = doc
                .search_page(0, "a", SearchOptions::default(), 1500, || {
                    polls.set(polls.get() + 1);
                    polls.get() > 3
                })
                .unwrap();
            assert_eq!(interrupted.hits.len(), 3);
        }
        // A clipped render must use the same page transform as the full bitmap,
        // including for the fixture's rotated and cropped page.
        for page_index in 0..2 {
            // Both dimensions come from the display. An odd width can round to
            // either side of the PDF's aspect ratio at fractional monitor DPI.
            let size = if page_index == 0 {
                (801, 400)
            } else {
                (401, 801)
            };
            let full = document
                .render_for_screen(page_index, size, false, false, &[])
                .unwrap();
            assert_eq!((full.width, full.height), size);
            let area = super::RasterRegion {
                page_width: full.width,
                page_height: full.height,
                x: full.width / 8,
                y: full.height / 8,
                width: full.width * 3 / 4,
                height: full.height * 3 / 4,
            };
            let tile = document
                .render_tile(page_index, area, false, false, &[])
                .unwrap();
            let mut differing = 0;
            let mut ink = 0;
            for (row, actual) in tile.chunks_exact(area.width as usize * 4).enumerate() {
                let start = ((area.y as usize + row) * full.width as usize + area.x as usize) * 4;
                let reference = &full.bgra[start..start + actual.len()];
                differing += actual
                    .iter()
                    .zip(reference)
                    .filter(|(a, b)| a.abs_diff(**b) > 3)
                    .count();
                ink += actual.iter().filter(|&&v| v < 160).count();
            }
            assert!(ink > 100);
            assert!(
                differing < tile.len() / 1000,
                "tile differs on page {page_index}: {differing} channels"
            );
        }
        super::snapshot::check_fixture(&document);
        let lcd = document
            .render_for_screen(0, (400, 200), false, true, &[])
            .unwrap();
        assert_eq!(lcd.bgra.len(), 400 * 200 * 4);
        super::links::check_fixture_links(&document);
        super::screen_text::check_rendering(&engine, &document);
        super::selection::check_fixture_selection(&document);
        super::highlights::check_export(&engine, &document, &file.0);
        super::notes::check_export(&engine, &document, &file.0);
        super::graphics::check_export(&engine, &document);
        super::original::check_original(&engine, &document);
        super::doc_tools::check_workflows(&engine, &document);
        let outline = document.outline();
        assert!(!outline.truncated);
        assert_eq!(
            outline
                .entries
                .iter()
                .map(|e| (e.title.as_str(), e.depth, e.target.map(|t| t.page)))
                .collect::<Vec<_>>(),
            [
                ("目录", 0, Some(0)),
                ("Sediment", 1, Some(1)),
                ("Basin", 1, Some(1)),
                ("External reference", 0, None)
            ]
        );
        // Both child bookmarks land on the rotated page, at different reading positions.
        let targets = [1, 2].map(|index| outline.entries[index].target.unwrap());
        let chapters = document.resolve_chapters(&targets).unwrap();
        for (index, x, y) in [(0, 0.7, 0.35), (1, 0.3, 0.6)] {
            let location = document.resolve_link(targets[index]).unwrap();
            assert_eq!(location, chapters[index]);
            assert_eq!(location.page, 1);
            assert!((location.x.unwrap() - x).abs() < 0.001);
            assert!((location.y.unwrap() - y).abs() < 0.001);
        }
        let whole_page = document
            .resolve_link(outline.entries[0].target.unwrap())
            .unwrap();
        assert!(whole_page.x.is_none() && whole_page.y.is_none());
        drop(engine); // The document owns the runtime and keeps its mapped bytes valid.
        #[cfg(windows)]
        assert!(std::fs::File::options().write(true).open(&file.0).is_err());
        assert_eq!(document.page_count(), 2);
        assert_eq!(document.page_size(0).unwrap(), (200.0, 100.0));
        assert_eq!(document.page_size(1).unwrap(), (100.0, 200.0));
        for (index, height, x, y) in [(0, 100, 0.43, 0.54), (1, 400, 0.46, 0.43)] {
            let page = document.render(index, 200).unwrap();
            assert_eq!((page.width, page.height), (200, height));
            assert_eq!(page.bgra.len(), (200 * height * 4) as usize);
            assert!(
                page.bgra
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] < 60 && p[3] == 255)
            );
            assert_eq!(
                document.word_at(index, x, y).unwrap().as_deref(),
                Some("sediment")
            );
            assert_eq!(document.word_at(index, 0.97, 0.97).unwrap(), None);
            let matches = document
                .search_page(index, "SEDIMENT", SearchOptions::default(), 4, || false)
                .unwrap();
            assert_eq!(matches.hits.len(), 1);
            let rect = matches.hits[0].rects[0];
            assert!((rect.left..rect.right).contains(&(x as f32)));
            assert!((rect.top..rect.bottom).contains(&(y as f32)));
            // PDFium's reading order on the rotated sheet starts with "basin River".
            let phrase = if index == 0 {
                "sediment basin"
            } else {
                "River River"
            };
            let across_lines = document
                .search_page(index, phrase, SearchOptions::default(), 4, || false)
                .unwrap();
            assert_eq!(across_lines.hits.len(), 1);
            assert_eq!(across_lines.hits[0].rects.len(), 2);
            let snippet = &across_lines.hits[0].excerpt;
            assert!(snippet.contains(phrase));
            assert!(!snippet.contains(['\r', '\n']));
            let chinese = document
                .search_page(index, "泥沙", SearchOptions::default(), 4, || false)
                .unwrap();
            assert_eq!(chinese.hits.len(), 1);
            assert!(chinese.hits[0].excerpt.contains("泥沙"));
            assert!(!chinese.hits[0].excerpt.contains("outside"));
        }
        let limited = document
            .search_page(0, "rIvEr", SearchOptions::default(), 1, || false)
            .unwrap();
        assert_eq!(limited.hits.len(), 1);
        assert!(limited.truncated);
        let exactly_full = document
            .search_page(0, "River", SearchOptions::default(), 2, || false)
            .unwrap();
        assert_eq!(exactly_full.hits.len(), 2);
        assert!(!exactly_full.truncated);
        let cropped_out = document
            .search_page(0, "outside", SearchOptions::default(), 0, || false)
            .unwrap();
        assert!(cropped_out.hits.is_empty() && !cropped_out.truncated);
        assert!(
            document
                .search_page(0, "unmatched", SearchOptions::default(), 2, || false)
                .unwrap()
                .hits
                .is_empty()
        );
        // A cached page is still interactive after its neighbor has been rasterized.
        assert_eq!(
            document.word_at(0, 0.43, 0.54).unwrap().as_deref(),
            Some("sediment")
        );
        assert!(document.page_size(2).is_err());
        assert!(document.render(2, 200).is_err());
        assert!(document.render(0, u32::MAX).is_err());
        drop(document);
        assert!(std::fs::File::options().write(true).open(&file.0).is_ok());
        crate::reader::tests::check_document_tabs(&file.0);
    }

    #[test]
    fn word_boundaries_in_pdf_text() {
        for (input, pos, expected) in [
            ("'don’t'", 4, Some("don't")),
            ("'don’t'", 0, None),
            ("ﬂood-plain.", 3, Some("flood-plain")),
            ("water‑resistant", 5, Some("water-resistant")),
            ("aﬆer", 1, Some("aster")),
            ("river\r\nbasin", 7, Some("basin")),
            ("河 river", 0, None),
            ("foo--bar", 5, Some("bar")),
        ] {
            let chars: Vec<_> = input.chars().collect();
            assert_eq!(
                english_word_range(pos, chars.len() as i32, |i| chars[i as usize])
                    .map(|r| dictionary_spelling(
                        &chars[r.start as usize..r.end as usize]
                            .iter()
                            .collect::<String>()
                    ))
                    .as_deref(),
                expected
            );
        }
    }
}
