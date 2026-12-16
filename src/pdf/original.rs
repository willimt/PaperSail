use super::{PdfDocument, PdfEngine};
use crate::i18n::tr;
use same_file::Handle;
use std::{fs, io, os::windows::ffi::OsStrExt, path::Path};
use windows::{
    Win32::Storage::FileSystem::{
        MOVEFILE_WRITE_THROUGH, MoveFileExW, REPLACE_FILE_FLAGS, ReplaceFileW,
    },
    core::PCWSTR,
};

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}
pub(super) fn replace(dst: &Path, src: &Path, backup: &Path) -> Result<(), String> {
    let (dst, src, backup) = (wide(dst), wide(src), wide(backup));
    unsafe {
        ReplaceFileW(
            PCWSTR(dst.as_ptr()),
            PCWSTR(src.as_ptr()),
            PCWSTR(backup.as_ptr()),
            REPLACE_FILE_FLAGS(0),
            None,
            None,
        )
    }
    .map_err(|e| e.to_string())
}
fn identity(doc: &PdfDocument) -> io::Result<Handle> {
    doc._memory._file.try_clone().and_then(Handle::from_file)
}
fn file_id(f: &fs::File) -> io::Result<[u32; 3]> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }?;
    Ok([
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ])
}

impl PdfDocument {
    /// The old mapping remains valid until both replacement and reopening have succeeded.
    pub(crate) fn replace_original<'a>(
        &self,
        stage: &Path,
        others: impl Iterator<Item = &'a PdfDocument>,
    ) -> Result<PdfDocument, String> {
        let id = identity(self).map_err(|e| e.to_string())?;
        if fs::metadata(&self.path)
            .map_err(|e| e.to_string())?
            .permissions()
            .readonly()
        {
            return Err(tr("原文件为只读，请另存副本。").into());
        }
        for other in others {
            if !std::ptr::eq(self, other) && identity(other).map_err(|e| e.to_string())? == id {
                return Err(tr("原文件也在其他标签中打开，请关闭重复标签或另存副本。").into());
            }
        }
        let engine = PdfEngine(self.runtime.clone());
        let open = |p: &Path| engine.open(p, self.password.as_ref().and_then(|s| s.to_str().ok()));
        {
            let test = open(stage)?;
            if test.count != self.count
                || test.properties().encrypted != self.properties().encrypted
            {
                return Err(tr("工作副本校验失败，原文件保留。").into());
            }
            for i in 0..self.count {
                if test.page_size(i)? != self.page_size(i)? {
                    return Err(crate::tr_format!(
                        "工作副本的第 {} 页尺寸发生变化。",
                        "The dimensions of page {} changed in the working copy.",
                        i + 1
                    ));
                }
            }
        }
        let staged = fs::File::open(stage)
            .and_then(|f| file_id(&f))
            .map_err(|e| e.to_string())?;
        // Windows denies writes to the mapped original. A pathname can still have been replaced.
        if Handle::from_path(&self.path).map_err(|e| e.to_string())? != id {
            return Err(tr("原文件已被其他程序替换，请将修改另存为副本。").into());
        }
        let backup = stage.with_file_name("previous.pdf");
        let output = replace(&self.path, stage, &backup).and_then(|()| {
            if Handle::from_path(&backup).map_err(|e| e.to_string())? != id {
                return Err(tr("保存期间原文件已被其他程序替换。").into());
            }
            let reopened = open(&self.path)?;
            if file_id(&reopened._memory._file).map_err(|e| e.to_string())? != staged {
                return Err(tr("保存期间目标文件发生变化。").into());
            }
            Ok(reopened)
        });
        match output {
            Ok(reopened) => Ok(reopened),
            Err(error) if backup.is_file() => {
                let restored = match fs::File::open(&self.path).and_then(|f| file_id(&f)) {
                    Ok(at_path) if at_path == staged => {
                        replace(&self.path, &backup, &stage.with_file_name("rejected.pdf")).is_ok()
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        let (old, new) = (wide(&backup), wide(&self.path));
                        unsafe {
                            MoveFileExW(
                                PCWSTR(old.as_ptr()),
                                PCWSTR(new.as_ptr()),
                                MOVEFILE_WRITE_THROUGH,
                            )
                        }
                        .is_ok()
                    }
                    _ => false,
                };
                if restored {
                    Err(crate::tr_format!(
                        "{error} 已恢复保存前的文件。",
                        "{error} The previous file was restored."
                    ))
                } else {
                    Err(crate::tr_format!(
                        "{error} 保存前的文件保存在 {}。",
                        "{error} The previous file is available at {}.",
                        backup.display()
                    ))
                }
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
pub(super) fn check_original(engine: &PdfEngine, doc: &PdfDocument) {
    use super::notes::Note;
    let folder = tempfile::tempdir().unwrap();
    let source = folder.path().join("测试原文件.pdf");
    fs::copy(&doc.path, &source).unwrap();
    let edit = engine.open(&source, None).unwrap();
    let pending = tempfile::tempdir_in(folder.path()).unwrap();
    let staged = pending.path().join("new.pdf");
    let note = Note {
        page: 0,
        x: 0.4,
        y: 0.3,
        text: "原文件测试".into(),
    };
    edit.export_markup(
        &staged,
        super::highlights::MarkupSlice {
            notes: &[note],
            ..Default::default()
        },
        std::iter::once(&edit),
    )
    .unwrap();
    let reopened = edit
        .replace_original(&staged, std::iter::once(&edit))
        .unwrap();
    assert_eq!(
        reopened
            .annotation_listing(0)
            .unwrap()
            .iter()
            .filter(|n| n.text == "原文件测试")
            .count(),
        1
    );
    assert!(
        edit.annotation_listing(0)
            .unwrap()
            .iter()
            .all(|n| n.text != "原文件测试")
    );
    let conflict = folder.path().join("changed.pdf");
    fs::copy(&source, &conflict).unwrap();
    fs::rename(&conflict, &source).unwrap();
    let next = tempfile::tempdir_in(folder.path()).unwrap();
    let stage = next.path().join("new.pdf");
    reopened
        .export_markup(
            &stage,
            super::highlights::MarkupSlice::default(),
            std::iter::once(&reopened),
        )
        .unwrap();
    let bytes = fs::read(&source).unwrap();
    assert!(
        reopened
            .replace_original(&stage, std::iter::once(&reopened))
            .is_err()
    );
    assert_eq!(fs::read(&source).unwrap(), bytes);
}
