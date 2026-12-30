//! Built-in practice files. Only materialize a file when the reader requests it.
//! Keep paths stable so bookmarks, open tabs and annotations work as usual.
use super::{Reader, TabRequest};
use crate::i18n::Language;
use gpui::Context;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub(super) enum Practice {
    Guide,
    Markdown,
}

impl Practice {
    fn asset(self, language: Language) -> (&'static str, &'static [u8]) {
        // Different stems keep the default conversion target away from the
        // guide, which may already contain the reader's annotations.
        match (self, language) {
            (Self::Guide, Language::ZhCn) => (
                "PaperSail-Guide.pdf",
                include_bytes!("../../docs/examples/PaperSail-Guide.pdf"),
            ),
            (Self::Guide, Language::En) => (
                "PaperSail-Guide.en.pdf",
                include_bytes!("../../docs/examples/PaperSail-Guide.en.pdf"),
            ),
            (Self::Markdown, Language::ZhCn) => (
                "PaperSail-Example.md",
                include_bytes!("../../docs/examples/PaperSail-Guide.md"),
            ),
            (Self::Markdown, Language::En) => (
                "PaperSail-Example.en.md",
                include_bytes!("../../docs/examples/PaperSail-Guide.en.md"),
            ),
        }
    }

    fn prepare(self, profile: &Path, language: Language) -> io::Result<PathBuf> {
        let directory = profile.join("examples");
        fs::create_dir_all(&directory)?;
        if !fs::symlink_metadata(&directory)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let (filename, bytes) = self.asset(language);
        let path = directory.join(filename);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => return Ok(path),
            Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        // Two windows may open a sample at the same time. Publish a complete
        // file, and never replace a copy someone has started working on.
        let mut tmp = tempfile::NamedTempFile::new_in(&directory)?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        if let Err(e) = tmp.persist_noclobber(&path)
            && !(e.error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()))
        {
            return Err(e.error);
        }
        Ok(path)
    }
}

impl Reader {
    pub(super) fn open_practice(&mut self, sample: Practice, cx: &mut Context<Self>) {
        if self.busy_picker {
            return;
        }
        self.busy_picker = true;
        let language = crate::i18n::language();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                let profile = crate::preferences::data_dir()?;
                sample.prepare(&profile, language).map_err(|e| e.to_string())
            }).await;
            let _ = this.update(cx, |reader, cx| {
                reader.busy_picker = false;
                match result {
                    Ok(path) => cx.emit(TabRequest::Open(vec![path])),
                    Err(e) => {
                        reader.message = crate::tr_format!(
                            "无法打开练习文件，请检查应用数据目录中的 examples 文件夹。{e}",
                            "Could not open the sample. Check the examples folder in the app data directory. {e}"
                        );
                    }
                }
                cx.notify();
            });
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn samples_open_on_demand_in_the_selected_language_without_overwriting_edits() {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let mut paths = HashSet::new();
        for lang in [Language::ZhCn, Language::En] {
            let guide = Practice::Guide.prepare(root, lang).unwrap();
            let bytes = fs::read(&guide).unwrap();
            let document = lopdf::Document::load_mem(&bytes).unwrap();
            assert_eq!(document.get_pages().len(), 4);
            let md = Practice::Markdown.prepare(root, lang).unwrap();
            assert_ne!(md.with_extension("pdf"), guide);
            assert!(paths.insert(guide.clone()) && paths.insert(md.clone()));
            let source = fs::read_to_string(&md).unwrap();
            let clue = if lang.is_english() { "Pier" } else { "灯塔" };
            assert_eq!(source.matches(clue).count(), 2);

            for (sample, path) in [(Practice::Markdown, md), (Practice::Guide, guide)] {
                fs::write(&path, b"personal edits").unwrap();
                assert_eq!(sample.prepare(root, lang).unwrap(), path);
                assert_eq!(fs::read(&path).unwrap(), b"personal edits");
            }
        }
        assert_eq!(fs::read_dir(root.join("examples")).unwrap().count(), 4);
    }

    #[test]
    fn opening_only_the_pdf_does_not_create_markdown_or_clobber_a_directory() {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let sample = Practice::Guide;
        let guide = sample.prepare(root, Language::En).unwrap();
        assert_eq!(fs::read_dir(guide.parent().unwrap()).unwrap().count(), 1);
        let conflict = root.join("examples").join(sample.asset(Language::ZhCn).0);
        fs::create_dir(&conflict).unwrap();
        assert!(sample.prepare(root, Language::ZhCn).is_err());
        assert!(conflict.is_dir());
        assert_eq!(fs::read(guide).unwrap(), sample.asset(Language::En).1);
    }
}
