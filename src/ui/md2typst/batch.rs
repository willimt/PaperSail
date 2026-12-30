use super::{MarkdownPreferences, QueuedFile};
use crate::i18n::tr;
use crate::md2typst::pipeline::output_pdf_path;
use crate::md2typst::same_output_path;
use crate::md2typst::{ConversionOutcome, ConversionResult, DiagnosticSeverity};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy)]
pub(super) enum Scope {
    One(usize),
    All,
    Failed,
}

impl Scope {
    pub(super) fn invalid_margin(self, queue: &[QueuedFile]) -> Option<usize> {
        queue.iter().enumerate().find_map(|(i, file)| {
            (self.includes(i, file) && file.invalid_margin.is_some()).then_some(i)
        })
    }

    pub(super) fn includes(self, index: usize, file: &QueuedFile) -> bool {
        match self {
            Self::One(selected) => index == selected,
            Self::All => true,
            Self::Failed => file.failed(),
        }
    }
}

impl QueuedFile {
    pub(super) fn failed(&self) -> bool {
        self.last_result
            .as_ref()
            .is_some_and(|r| matches!(r.outcome, ConversionOutcome::Failed(_)))
    }
}

// Snapshot only paths and row indices. The queue can grow while the worker
// resolves junctions, but existing rows cannot move until the batch ends.
#[derive(Default)]
pub(super) struct OutputPlan {
    sources: Vec<PathBuf>,
    previous: Vec<(usize, PathBuf)>,
    requested: Vec<(usize, PathBuf)>,
}

impl OutputPlan {
    pub(super) fn new(
        queue: &[QueuedFile],
        scope: Scope,
        prefs: &MarkdownPreferences,
    ) -> Result<Self, String> {
        let mut plan = Self::default();
        for (i, file) in queue.iter().enumerate() {
            plan.sources.push(file.path.clone());
            // A PDF and its optional .typ and .assets share the same stem.
            for path in &file.outputs {
                if prefs.keep_typst
                    || path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                {
                    plan.previous.push((i, path.with_extension("pdf")));
                }
            }
            if scope.includes(i, file) {
                let pdf = output_pdf_path(&file.path, prefs.output_mode, &prefs.custom_output_dir)?;
                plan.requested.push((i, pdf));
            }
        }
        Ok(plan)
    }

    pub(super) fn indices(&self) -> Vec<usize> {
        self.requested.iter().map(|(i, _)| *i).collect()
    }

    // Run before creating any files, including the first row's .typ.
    pub(super) fn check(self, cancel: &AtomicBool) -> Result<(), String> {
        let mut folders = HashMap::<PathBuf, PathBuf>::new();
        let mut resolve = |pdf: &Path| -> Result<PathBuf, String> {
            let dir = pdf.parent().ok_or(tr("目标文件路径无效"))?;
            if let Some(existing) = folders.get(dir) {
                return Ok(existing.clone());
            }
            let absolute = std::path::absolute(dir).map_err(|e| e.to_string())?;
            let folder = resolve_folder(&absolute)?;
            folders.insert(dir.to_owned(), folder.clone());
            Ok(folder)
        };
        let mut claimed = self.previous;
        for (i, pdf) in self.requested {
            let name = Path::new(pdf.file_name().ok_or(tr("目标文件路径无效"))?);
            for (other, path) in &claimed {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                // Don't access unrelated previous outputs on offline drives.
                if *other == i
                    || !path
                        .file_name()
                        .is_some_and(|n| same_output_path(Path::new(n), name))
                    || !same_output_path(&resolve(path)?, &resolve(&pdf)?)
                {
                    continue;
                }
                let pdf = std::path::absolute(&pdf).unwrap_or(pdf);
                return Err(crate::tr_format!(
                    "输出重名，请更改文件名或输出目录。{} 和 {} 都指向 {}",
                    "Output conflict. Rename a file or change the output folder. {} and {} both target {}",
                    self.sources[*other].display(),
                    self.sources[i].display(),
                    pdf.display()
                ));
            }
            claimed.push((i, pdf));
        }
        Ok(())
    }
}

// The PDF and custom output directory may not exist yet. Resolve the nearest
// existing ancestor and retain the missing components without creating them.
fn resolve_folder(dir: &Path) -> Result<PathBuf, String> {
    for parent in dir.ancestors() {
        match parent.canonicalize() {
            Ok(mut base) => {
                // On Unix, absolute() intentionally leaves ".." intact. Resolve
                // existing symlinks first, then fold missing directory segments.
                for component in dir.strip_prefix(parent).unwrap().components() {
                    match component {
                        std::path::Component::Normal(name) => base.push(name),
                        std::path::Component::ParentDir => {
                            base.pop();
                        }
                        _ => {}
                    }
                }
                return Ok(base);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                return Err(crate::tr_format!(
                    "无法检查输出目录 {}：{e}",
                    "Cannot check output folder {}: {e}",
                    dir.display()
                ));
            }
        }
    }
    Ok(dir.to_owned())
}

// Rows can be appended during conversion, but cannot be removed or reordered.
// Keep progress separate from each row's last result until a new result arrives.
#[derive(Default)]
pub(super) struct Batch {
    pub(super) targets: Vec<usize>,
    pub(super) running: Option<usize>,
    pub(super) first_failure: Option<usize>,
    succeeded: usize,
    failed: usize,
    warnings: usize,
}

impl Batch {
    pub(super) fn new(targets: Vec<usize>) -> Self {
        Self {
            targets,
            ..Self::default()
        }
    }

    pub(super) fn completed(&self) -> usize {
        self.succeeded + self.failed
    }

    pub(super) fn pending(&self, index: usize) -> bool {
        self.targets[self.completed()..]
            .binary_search(&index)
            .is_ok()
    }

    pub(super) fn record(&mut self, index: usize, result: &ConversionResult) {
        self.running = None;
        match result.outcome {
            ConversionOutcome::Done => {
                self.succeeded += 1;
                self.warnings += result
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == DiagnosticSeverity::Warning)
                    .count();
            }
            ConversionOutcome::Failed(_) => {
                self.failed += 1;
                self.first_failure.get_or_insert(index);
            }
            ConversionOutcome::Cancelled => {}
        }
    }

    pub(super) fn summary(&self, cancelled: bool) -> String {
        let remaining = self.targets.len() - self.completed();
        let mut details = Vec::new();
        if remaining != 0 {
            details.push(
                tr(if cancelled {
                    "已取消转换"
                } else {
                    "转换意外中断"
                })
                .to_owned(),
            );
        }
        let n = self.succeeded;
        details.push(crate::tr_format!("完成 {n} 个", "{n} completed"));
        let n = self.failed;
        if n != 0 {
            details.push(crate::tr_format!("失败 {n} 个", "{n} failed"));
        }
        if remaining != 0 {
            details.push(crate::tr_format!(
                "未完成 {remaining} 个",
                "{remaining} unfinished"
            ));
        }
        let n = self.warnings;
        if n != 0 {
            details.push(crate::tr_format!("警告 {n} 条", "Warnings: {n}"));
        }
        details.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(outcome: ConversionOutcome) -> ConversionResult {
        ConversionResult {
            outcome,
            pdf_path: None,
            typ_path: None,
            assets_dir: None,
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn mixed_outcomes_keep_the_first_failure_and_do_not_count_cancellation_as_failure() {
        let mut batch = Batch::new(vec![1, 3, 4, 6, 7]);
        assert!(!batch.pending(2));
        assert!(batch.pending(3));
        batch.record(1, &result(ConversionOutcome::Failed("first".into())));
        batch.record(3, &result(ConversionOutcome::Failed("next".into())));
        batch.record(4, &result(ConversionOutcome::Done));
        batch.record(6, &result(ConversionOutcome::Cancelled));
        assert_eq!(batch.first_failure, Some(1));
        assert_eq!((batch.succeeded, batch.failed), (1, 2));
        assert!(!batch.pending(4));
        assert!(batch.pending(7));
        assert!(batch.summary(true).starts_with(tr("已取消转换")));
    }
}
