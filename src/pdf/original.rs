use super::{PdfDocument, PdfEngine};
use crate::i18n::tr;
use same_file::Handle;
use std::{fs, io, path::Path};

#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

pub(super) struct ReplaceOutcome {
    pub(super) check_backup_identity: bool,
    expected_staged: Option<[u64; 3]>,
}

/// A retained handle identifies a file across renames. Unix permits concurrent
/// writes to that same inode, so remember the version we agreed to overwrite.
#[cfg(unix)]
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct FileVersion {
    pub(super) len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

#[cfg(unix)]
impl FileVersion {
    pub(super) fn read(file: &fs::File) -> io::Result<Self> {
        use std::os::unix::fs::MetadataExt;
        let metadata = file.metadata()?;
        Ok(Self {
            len: metadata.len(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }

    pub(super) fn same_contents(self, other: Self) -> bool {
        // Renames and creating the backup hard link also change ctime.
        self.len == other.len && self.modified == other.modified
    }
}

#[derive(Eq, PartialEq)]
pub(super) struct Destination {
    pub(super) handle: Handle,
    #[cfg(unix)]
    version: FileVersion,
}

impl Destination {
    pub(super) fn capture(file: fs::File) -> io::Result<Self> {
        Ok(Self {
            #[cfg(unix)]
            version: FileVersion::read(&file)?,
            handle: Handle::from_file(file)?,
        })
    }

    fn check(&self, path: &Path, linked: bool) -> Result<(), String> {
        let current = fs::File::open(path)
            .and_then(Self::capture)
            .map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if linked && current.handle == self.handle && self.version.same_contents(current.version) {
            return Ok(());
        }
        #[cfg(windows)]
        let _ = linked;
        if *self != current {
            return Err(tr("保存期间目标文件发生变化。").into());
        }
        Ok(())
    }
}

#[cfg(windows)]
pub(super) fn replace(
    dst: &Path,
    src: &Path,
    backup: &Path,
    original: &Destination,
) -> Result<ReplaceOutcome, String> {
    use windows::{
        Win32::Storage::FileSystem::{REPLACE_FILE_FLAGS, ReplaceFileW},
        core::PCWSTR,
    };
    original.check(dst, false)?;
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
    .map_err(|e| e.to_string())?;
    Ok(ReplaceOutcome {
        check_backup_identity: true,
        expected_staged: None,
    })
}

#[cfg(unix)]
pub(super) fn replace(
    dst: &Path,
    src: &Path,
    backup: &Path,
    original: &Destination,
) -> Result<ReplaceOutcome, String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    original.check(dst, false)?;
    // Replacing a private file must not grant access to extra users via the
    // process umask. Keep ordinary permissions and discard setuid/setgid bits.
    let mode = original
        .handle
        .as_file()
        .metadata()
        .map_err(|e| e.to_string())?
        .permissions()
        .mode()
        & 0o777;
    fs::set_permissions(src, fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
    let backup_linked = fs::hard_link(dst, backup).is_ok();
    if !backup_linked {
        // An output on a share or removable drive might not support links.
        // Write a private copy without clobbering an existing backup.
        let mut source = fs::File::open(dst).map_err(|e| e.to_string())?;
        let mut copy = fs::File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(backup)
            .map_err(|e| e.to_string())?;
        io::copy(&mut source, &mut copy).map_err(|e| e.to_string())?;
        copy.sync_all().map_err(|e| e.to_string())?;
    }
    original.check(dst, backup_linked)?;
    match fs::rename(src, dst) {
        Ok(()) => Ok(ReplaceOutcome {
            check_backup_identity: backup_linked,
            expected_staged: None,
        }),
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            let parent = dst.parent().ok_or_else(|| err.to_string())?;
            let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
            let mut reader = fs::File::open(src).map_err(|e| e.to_string())?;
            io::copy(&mut reader, &mut staged).map_err(|e| e.to_string())?;
            staged
                .as_file()
                .set_permissions(fs::Permissions::from_mode(mode))
                .map_err(|e| e.to_string())?;
            staged.as_file().sync_all().map_err(|e| e.to_string())?;
            let new_id = file_id(staged.as_file()).map_err(|e| e.to_string())?;
            original.check(dst, backup_linked)?;
            staged.persist(dst).map_err(|e| e.error.to_string())?;
            let _ = fs::remove_file(src);
            Ok(ReplaceOutcome {
                check_backup_identity: backup_linked,
                expected_staged: Some(new_id),
            })
        }
        Err(err) => Err(err.to_string()),
    }
}

#[cfg(windows)]
fn move_replacing(src: &Path, dst: &Path) -> bool {
    use windows::{
        Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW},
        core::PCWSTR,
    };
    let (old, new) = (wide(src), wide(dst));
    unsafe {
        MoveFileExW(
            PCWSTR(old.as_ptr()),
            PCWSTR(new.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .is_ok()
}

#[cfg(unix)]
fn move_replacing(src: &Path, dst: &Path) -> bool {
    // Recovery only runs if the original path disappeared. Never overwrite
    // another file that was put there after the missing-path check.
    if fs::hard_link(src, dst).is_err() {
        return false;
    }
    let _ = fs::remove_file(src);
    true
}

fn identity(doc: &PdfDocument) -> io::Result<Handle> {
    doc._memory._file.try_clone().and_then(Handle::from_file)
}

#[cfg(windows)]
fn file_id(f: &fs::File) -> io::Result<[u64; 3]> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }?;
    Ok([
        u64::from(info.dwVolumeSerialNumber),
        u64::from(info.nFileIndexHigh),
        u64::from(info.nFileIndexLow),
    ])
}

#[cfg(unix)]
fn file_id(f: &fs::File) -> io::Result<[u64; 3]> {
    use std::os::unix::fs::MetadataExt;
    let meta = f.metadata()?;
    Ok([meta.dev(), meta.ino(), 0])
}

impl PdfDocument {
    /// The old mapping remains valid until both replacement and reopening have succeeded.
    pub(crate) fn replace_original<'a>(
        &self,
        stage: &Path,
        others: impl Iterator<Item = &'a PdfDocument>,
    ) -> Result<PdfDocument, String> {
        let original = Destination {
            handle: identity(self).map_err(|e| e.to_string())?,
            #[cfg(unix)]
            version: self._memory.version,
        };
        original.check(&self.path, false)?;
        if fs::metadata(&self.path)
            .map_err(|e| e.to_string())?
            .permissions()
            .readonly()
        {
            return Err(tr("原文件为只读，请另存副本。").into());
        }
        for other in others {
            if !std::ptr::eq(self, other)
                && identity(other).map_err(|e| e.to_string())? == original.handle
            {
                return Err(tr("原文件也在其他标签中打开，请关闭重复标签或另存副本。").into());
            }
        }
        let engine = PdfEngine(self.runtime.clone());
        let open = |p: &Path| engine.open(p, self.password_str());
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
        if Handle::from_path(&self.path).map_err(|e| e.to_string())? != original.handle {
            return Err(tr("原文件已被其他程序替换，请将修改另存为副本。").into());
        }
        let backup = stage.with_file_name("previous.pdf");
        let mut expected_staged = staged;
        let output = replace(&self.path, stage, &backup, &original).and_then(|outcome| {
            if let Some(new_id) = outcome.expected_staged {
                expected_staged = new_id;
            }
            if outcome.check_backup_identity
                && Handle::from_path(&backup).map_err(|e| e.to_string())? != original.handle
            {
                return Err(tr("保存期间原文件已被其他程序替换。").into());
            }
            let reopened = open(&self.path)?;
            if file_id(&reopened._memory._file).map_err(|e| e.to_string())? != expected_staged {
                return Err(tr("保存期间目标文件发生变化。").into());
            }
            Ok(reopened)
        });
        match output {
            Ok(reopened) => Ok(reopened),
            Err(error) if backup.is_file() => {
                let restored = match fs::File::open(&self.path).and_then(Destination::capture) {
                    Ok(at_path)
                        if file_id(at_path.handle.as_file()).ok() == Some(expected_staged) =>
                    {
                        replace(
                            &self.path,
                            &backup,
                            &stage.with_file_name("rejected.pdf"),
                            &at_path,
                        )
                        .is_ok()
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        move_replacing(&backup, &self.path)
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

    #[cfg(unix)]
    {
        use std::io::Write as _;
        // A different editor may keep the inode and append a PDF revision.
        // Neither export nor save-in-place should reuse the stale mapping.
        let stale = engine.open(&source, None).unwrap();
        fs::File::options()
            .append(true)
            .open(&source)
            .unwrap()
            .write_all(b"\n% edited elsewhere\n")
            .unwrap();
        let edited = fs::read(&source).unwrap();
        assert!(stale.working_copy().is_err());
        assert!(
            stale
                .replace_original(&stage, std::iter::once(&stale))
                .is_err()
        );
        assert_eq!(fs::read(&source).unwrap(), edited);
        assert!(stage.exists());
    }
}
