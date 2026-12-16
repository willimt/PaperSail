use super::PdfDocument;
use crate::i18n::tr;
use same_file::Handle;
use std::{
    fs::File,
    io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use tempfile::TempDir;
use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};

/// Capture the destination immediately after the picker returns, before an
/// export queues behind other PDF work or builds a temporary annotated PDF.
pub(crate) struct OutputTarget {
    path: PathBuf,
    old: Option<Handle>,
}

fn existing(path: &Path) -> Result<Option<Handle>, String> {
    // Identity detects a replacement but cannot detect in-place edits. Keep
    // the destination open without write sharing through the final check.
    match File::options()
        .read(true)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0)
        .open(path)
        .and_then(Handle::from_file)
    {
        Ok(file) => Ok(Some(file)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(crate::tr_format!(
            "无法检查目标文件：{e}",
            "Could not inspect the destination file: {e}"
        )),
    }
}

impl OutputTarget {
    pub(crate) fn capture(path: &Path) -> Result<Self, String> {
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        let old = existing(&path)?;
        Ok(Self { path, old })
    }

    /// Stage next to the destination. External compilers and PDFium share
    /// the same no-clobber and verified backup policy when publishing.
    pub(crate) fn stage(self) -> Result<StagedOutput, String> {
        let parent = self.path.parent().ok_or(tr("目标文件路径无效"))?;
        let directory = tempfile::Builder::new()
            .prefix(".papersail-")
            .tempdir_in(parent)
            .map_err(|e| {
                crate::tr_format!(
                    "无法创建临时输出目录：{e}",
                    "Cannot create a temporary output folder: {e}"
                )
            })?;
        let path = directory
            .path()
            .join("new")
            .with_extension(self.path.extension().unwrap_or_default());
        Ok(StagedOutput {
            target: self,
            directory,
            path,
        })
    }

    fn check_sources<'a>(
        &self,
        open: impl Iterator<Item = &'a PdfDocument>,
        append: &[PathBuf],
    ) -> Result<(), String> {
        for doc in open {
            if crate::session::same_path(&self.path, &doc.path) {
                return Err(tr("请选择其他文件名，当前打开的 PDF 不能被覆盖").into());
            }
            if let Some(target) = &self.old {
                let source = doc
                    ._memory
                    ._file
                    .try_clone()
                    .and_then(Handle::from_file)
                    .map_err(|e| {
                        crate::tr_format!(
                            "无法检查源文件：{e}",
                            "Could not inspect the source file: {e}"
                        )
                    })?;
                if source == *target {
                    return Err(tr("目标与已打开的 PDF 指向同一文件，请选择其他文件名").into());
                }
            }
        }
        for path in append {
            if crate::session::same_path(&self.path, path)
                || self.old.as_ref() == Some(&Handle::from_path(path).map_err(|e| e.to_string())?)
            {
                return Err(tr("输出文件与打开的文档或合并源文件相同，请选择新名称。").into());
            }
        }
        Ok(())
    }

    pub(super) fn write<'a>(
        self,
        open: impl Iterator<Item = &'a PdfDocument>,
        append: &[PathBuf],
        canceled: impl Fn() -> bool,
        write: impl FnOnce(&mut File) -> Result<(), String>,
    ) -> Result<PathBuf, String> {
        self.check_sources(open, append)?;
        self.stage_and_publish(canceled, write)
    }

    pub(crate) fn stage_and_publish(
        self,
        canceled: impl Fn() -> bool,
        write: impl FnOnce(&mut File) -> Result<(), String>,
    ) -> Result<PathBuf, String> {
        let staged = self.stage()?;
        let mut file = File::create_new(staged.path()).map_err(|e| {
            crate::tr_format!(
                "无法创建临时文件：{e}",
                "Cannot create a temporary file: {e}"
            )
        })?;
        write(&mut file)?;
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        if canceled() {
            return Err(tr("操作已取消").into());
        }
        staged.publish()
    }
}

pub(crate) struct StagedOutput {
    target: OutputTarget,
    directory: TempDir,
    path: PathBuf,
}

impl StagedOutput {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn publish(self) -> Result<PathBuf, String> {
        self.publish_with_profile(crate::preferences::data_dir)
    }

    fn publish_with_profile(
        self,
        profile: impl FnOnce() -> Result<PathBuf, String>,
    ) -> Result<PathBuf, String> {
        let Self {
            target,
            directory,
            path,
        } = self;
        let OutputTarget { path: dest, old } = target;
        if old != existing(&dest)? {
            return Err(tr("保存期间目标文件已变化，请重新选择文件名").into());
        }
        let Some(original) = old else {
            tempfile::TempPath::try_from_path(path)
                .map_err(|e| e.to_string())?
                .persist_noclobber(&dest)
                .map_err(|e| e.to_string())?;
            return Ok(dest);
        };
        // A closed PDF can still have a crash-recovery draft. Replacing its
        // file ID would orphan that draft, even if the filename stayed the same.
        if dest
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        {
            let drafts = profile()?.join("drafts");
            if drafts.try_exists().map_err(|e| e.to_string())? {
                let key = super::graphics::draft_key_from_file(&dest, original.as_file(), None)
                    .ok_or_else(|| {
                        crate::tr_format!(
                            "无法检查目标文档的批注草稿，请另选文件名。",
                            "Could not check for a recovery draft. Choose another file name."
                        )
                    })?;
                if drafts.join(key).try_exists().map_err(|e| e.to_string())? {
                    return Err(crate::tr_format!(
                        "{} 有待恢复的批注草稿。请先打开该 PDF 处理草稿，或另选输出位置。",
                        "{} has a recovery draft. Open the PDF to review it or choose another output location.",
                        dest.display()
                    ));
                }
            }
        }
        let backup = directory
            .path()
            .join("previous")
            .with_extension(dest.extension().unwrap_or_default());
        if let Err(e) = super::original::replace(&dest, &path, &backup) {
            // ReplaceFileW can move the old file before reporting an error.
            if !matches!(backup.try_exists(), Ok(false)) {
                let _ = directory.keep();
                return Err(crate::tr_format!(
                    "{e} 请检查原文件备份 {}。",
                    "{e} Check for the previous file at {}.",
                    backup.display()
                ));
            }
            return Err(e);
        }
        // A rename can still win the race after the identity check. Only
        // remove the backup if it is the exact file we were allowed to replace.
        if Handle::from_path(&backup).as_ref().ok() != Some(&original) {
            let _ = directory.keep();
            return Err(crate::tr_format!(
                "提交时目标文件发生变化，替换前的文件保留在 {}。",
                "The destination changed during replacement. The previous file was kept at {}.",
                backup.display()
            ));
        }
        Ok(dest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write as _};

    #[test]
    fn pdf_export_protects_against_concurrent_writes_and_replacements() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.pdf");
        fs::write(&path, b"original").unwrap();
        let writer = File::options().write(true).open(&path).unwrap();
        assert!(OutputTarget::capture(&path).is_err());
        drop(writer);

        let target = OutputTarget::capture(&path).unwrap();
        let result = target.write(
            std::iter::empty(),
            &[],
            || false,
            |temp| {
                assert_eq!(fs::read(&path).unwrap(), b"original");
                assert!(File::options().write(true).open(&path).is_err());
                let other = dir.path().join("replaced.pdf");
                fs::write(&other, b"newer document").unwrap();
                fs::rename(&other, &path).unwrap();
                temp.write_all(b"staged").unwrap();
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"newer document");

        OutputTarget::capture(&path)
            .unwrap()
            .write(
                std::iter::empty(),
                &[],
                || false,
                |temp| {
                    temp.write_all(b"approved replacement").unwrap();
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"approved replacement");
    }

    #[test]
    fn a_closed_document_with_a_recovery_draft_cannot_be_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("待恢复.PDF");
        let drafts = dir.path().join("drafts");
        fs::create_dir(&drafts).unwrap();
        fs::write(&path, b"old report").unwrap();
        let key = crate::pdf::graphics::draft_key_for_path(&path).unwrap();
        let draft = drafts.join(key);
        let publish = || {
            let staged = OutputTarget::capture(&path).unwrap().stage().unwrap();
            fs::write(staged.path(), b"new report").unwrap();
            staged.publish_with_profile(|| Ok(dir.path().to_path_buf()))
        };
        fs::write(&draft, b"pending").unwrap();
        assert!(publish().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old report");
        assert_eq!(fs::read(&draft).unwrap(), b"pending");
        fs::rename(&draft, drafts.join("other")).unwrap();
        assert_eq!(publish().unwrap(), path);
        assert_eq!(fs::read(&path).unwrap(), b"new report");
    }

    #[test]
    fn pdf_export_keeps_a_file_created_while_the_job_was_queued() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.pdf");
        let target = OutputTarget::capture(&path).unwrap();
        fs::write(&path, b"created elsewhere").unwrap();
        let result = target.write(
            std::iter::empty(),
            &[],
            || false,
            |temp| {
                temp.write_all(b"export").unwrap();
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"created elsewhere");
    }

    #[test]
    fn pdf_export_rejects_a_merge_input_under_another_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.pdf");
        let alias = dir.path().join("output.pdf");
        fs::write(&path, b"merge input").unwrap();
        fs::hard_link(&path, &alias).unwrap();
        let result = OutputTarget::capture(&alias).unwrap().write(
            std::iter::empty(),
            &[path],
            || false,
            |_| panic!("source must be protected"),
        );
        assert!(result.is_err());
        assert_eq!(fs::read(&alias).unwrap(), b"merge input");
    }
}
