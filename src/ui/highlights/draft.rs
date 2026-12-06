use super::{history::Edit, *};
use crate::i18n::tr;
use crate::{
    pdf::{graphics::Picture, notes::Note},
    ui::doc_tools::FormEdit,
};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    fs,
    io::{self, BufRead as _, BufReader, BufWriter, ErrorKind, Read as _, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

#[derive(serde::Serialize, serde::Deserialize)]
pub(in crate::ui) enum Pending {
    Local(Option<u64>, Note),
    Embedded(usize, usize, String, String),
}
const MAX_JSON: u64 = 256 * 1024 * 1024;
const MAX_FILE: u64 = 64 * 1024 * 1024;
#[derive(serde::Serialize, serde::Deserialize)]
struct Record {
    version: u16,
    history: Vec<Edit>,
    pending: Option<Pending>,
    #[serde(default)]
    forms: Vec<(usize, i32, String)>,
    #[serde(default)]
    fields: Vec<FormEdit>,
    #[serde(default)]
    pictures: Vec<Vec<u8>>,
    #[serde(default)]
    picture_uses: Vec<(usize, usize)>,
}
impl Record {
    fn pack_images(&mut self) {
        // Multiple placements of the same stamp (even imported twice) share its PNG.
        let mut by_content = HashMap::<&[u8], usize>::new();
        let mut by_pointer = HashMap::new();
        let images: Vec<_> = self
            .history
            .iter_mut()
            .enumerate()
            .filter_map(|(i, edit)| {
                let Edit::Graphic(g) = edit else { return None };
                g.image.take().map(|pic| (i, pic))
            })
            .collect();
        for (i, pic) in &images {
            // Keep the Arc owners alive in images until both indexes are built.
            // A reused stamp then hashes its PNG only once per autosave.
            let id = *by_pointer.entry(Arc::as_ptr(pic)).or_insert_with(|| {
                *by_content.entry(&pic.png).or_insert_with(|| {
                    self.pictures.push(pic.png.clone());
                    self.pictures.len() - 1
                })
            });
            self.picture_uses.push((*i, id));
        }
    }
    fn unpack_images(&mut self) -> Result<(), String> {
        let pictures = std::mem::take(&mut self.pictures)
            .into_iter()
            .map(|png| Picture::from_draft_png(png).map(Arc::new))
            .collect::<Result<Vec<_>, _>>()?;
        for (i, id) in self.picture_uses.drain(..) {
            let Some(Edit::Graphic(g)) = self.history.get_mut(i) else {
                return Err(tr("草稿图片位置无效").into());
            };
            g.image = Some(pictures.get(id).ok_or(tr("草稿图片引用无效"))?.clone());
        }
        Ok(())
    }
}
struct LimitedWriter<W> {
    inner: W,
    remaining: u64,
}
impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.remaining {
            return Err(io::Error::other(tr("草稿超过恢复上限，请保存 PDF 副本")));
        }
        let written = self.inner.write(buf)?;
        self.remaining -= written as u64;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
#[derive(Clone)]
pub(in crate::ui) struct Store {
    path: PathBuf,
    revision: Arc<AtomicU64>,
    io_lock: Arc<Mutex<()>>,
}

pub(in crate::ui) struct LoadedDraft {
    store: Store,
    record: Result<Option<Record>, String>,
}

impl LoadedDraft {
    pub(in crate::ui) fn load(key: String) -> Option<Self> {
        let dir = crate::preferences::data_dir().ok()?;
        let store = Store {
            path: dir.join("drafts").join(key),
            revision: Default::default(),
            io_lock: Default::default(),
        };
        let record = store.read();
        Some(Self { store, record })
    }
}

#[repr(C)]
struct Blob {
    len: u32,
    data: *mut u8,
}
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const Blob,
        description: *const u16,
        entropy: *const Blob,
        reserved: *const c_void,
        prompt: *const c_void,
        flags: u32,
        out: *mut Blob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const Blob,
        description: *mut *mut u16,
        entropy: *const Blob,
        reserved: *const c_void,
        prompt: *const c_void,
        flags: u32,
        out: *mut Blob,
    ) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(ptr: *mut c_void) -> *mut c_void;
}
fn protect(data: &[u8], key: &[u8], encode: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    let src = Blob {
        len: u32::try_from(data.len()).map_err(|_| tr("批注草稿过大"))?,
        data: data.as_ptr().cast_mut(),
    };
    let entropy = Blob {
        len: key.len() as u32,
        data: key.as_ptr().cast_mut(),
    };
    let mut dest = Blob {
        len: 0,
        data: null_mut(),
    };
    let ok = unsafe {
        if encode {
            CryptProtectData(&src, null(), &entropy, null(), null(), 1, &mut dest)
        } else {
            CryptUnprotectData(&src, null_mut(), &entropy, null(), null(), 1, &mut dest)
        }
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let bytes = unsafe { std::slice::from_raw_parts(dest.data, dest.len as usize).to_vec() };
    unsafe {
        LocalFree(dest.data.cast());
    }
    Ok(bytes)
}
impl Store {
    fn clear(&self) -> Result<(), String> {
        self.revision.fetch_add(1, Ordering::AcqRel);
        let _io = self.io_lock.lock().unwrap();
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(crate::tr_format!(
                "无法清除批注草稿：{e}",
                "Could not clear the annotation draft: {e}"
            )),
            _ => Ok(()),
        }
    }
    fn read(&self) -> Result<Option<Record>, String> {
        let meta = match fs::metadata(&self.path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            res => res.map_err(|e| e.to_string())?,
        };
        if meta.len() > MAX_FILE {
            return Err(tr("草稿超过恢复上限").into());
        }
        let key = self.path.file_name().unwrap().to_string_lossy();
        let zipped = protect(
            &fs::read(&self.path).map_err(|e| e.to_string())?,
            key.as_bytes(),
            false,
        )?;
        let mut input = BufReader::new(GzDecoder::new(zipped.as_slice()));
        // The old writer admitted compressed drafts containing repeated raw BGRA
        // arrays. Give legacy records room to recover and migrate on the next edit.
        let legacy = input
            .fill_buf()
            .map_err(|e| e.to_string())?
            .starts_with(br#"{"version":1,"#);
        let limit = if legacy { 4 * MAX_JSON } else { MAX_JSON };
        let mut record: Record =
            serde_json::from_reader(input.take(limit)).map_err(|e| e.to_string())?;
        match record.version {
            1 => {}
            2 => record.unpack_images()?,
            _ => return Err(tr("未知的批注草稿版本").into()),
        }
        Ok(Some(record))
    }
    fn save(&self, ticket: u64, mut record: Record) -> Result<(), String> {
        if self.revision.load(Ordering::Acquire) != ticket {
            return Ok(());
        }
        record.version = 2;
        record.pack_images();
        let mut zipped = GzEncoder::new(Vec::new(), Compression::fast());
        {
            let mut writer = BufWriter::new(LimitedWriter {
                inner: &mut zipped,
                remaining: MAX_JSON,
            });
            serde_json::to_writer(&mut writer, &record).map_err(|e| e.to_string())?;
            writer.flush().map_err(|e| e.to_string())?;
        }
        let compressed = zipped.finish().map_err(|e| e.to_string())?;
        let key = self.path.file_name().unwrap().to_string_lossy();
        let data = protect(&compressed, key.as_bytes(), true)?;
        if data.len() as u64 > MAX_FILE {
            return Err(tr("批注草稿过大，请保存 PDF 副本").into());
        }
        let _io = self.io_lock.lock().unwrap();
        if self.revision.load(Ordering::Acquire) != ticket {
            return Ok(());
        }
        fs::create_dir_all(self.path.parent().unwrap())
            .and_then(|_| crate::preferences::write_atomic(&self.path, &data))
            .map_err(|e| e.to_string())
    }
}
impl Reader {
    pub(in crate::ui) fn draft_filename(&self) -> Option<String> {
        self.markup
            .recovery
            .as_ref()?
            .path
            .file_name()?
            .to_str()
            .map(str::to_owned)
    }

    pub(in crate::ui) fn restore_markup_draft(
        &mut self,
        draft: Option<LoadedDraft>,
        cx: &mut Context<Self>,
    ) {
        let pending_cleanups = std::mem::take(&mut self.markup.pending_cleanup_stores);
        self.markup.clear_images(None, cx);
        self.markup = Default::default();
        self.markup.pending_cleanup_stores = pending_cleanups;
        self.markup.draft_cleanup_pending = !self.markup.pending_cleanup_stores.is_empty();
        let Some(LoadedDraft { store, record }) = draft else {
            return;
        };
        match record {
            Ok(Some(r)) => {
                self.restore_form_draft(r.forms, r.fields);
                if self.can_annotate {
                    self.annotations.restore_edits(r.history);
                    if let Some(pending) = r.pending {
                        match pending {
                            Pending::Local(id, n) => self.annotations.change_note(id, Some(n)),
                            Pending::Embedded(page, i, old, text) => {
                                self.annotations.change_embedded_note(page, i, &old, text)
                            }
                        }
                    }
                    for g in self.annotations.graphics() {
                        if let Some(pic) = &g.image {
                            self.markup.cache_image(pic);
                        }
                    }
                }
                if self.annotations_dirty() {
                    self.message = tr("已恢复上次未保存的修改。").into();
                    cx.emit(TabRequest::AnnotationsChanged(true));
                }
            }
            Err(e) => {
                self.message = crate::tr_format!(
                    "无法恢复批注草稿：{e}",
                    "Could not restore the annotation draft: {e}"
                );
            }
            Ok(None) => {}
        }
        self.markup.recovery = Some(store);
    }
    pub(in crate::ui) fn retain_pending_draft_cleanup(&mut self, store: Option<Store>) {
        if let Some(store) = store {
            self.markup.pending_cleanup_stores.push(store);
            self.markup.draft_cleanup_pending = true;
        }
    }

    pub(in crate::ui) fn clear_markup_draft(&mut self) -> Result<(), String> {
        let mut first_err = None;
        let mut remaining = Vec::new();
        for store in std::mem::take(&mut self.markup.pending_cleanup_stores) {
            if let Err(e) = store.clear() {
                first_err.get_or_insert(e);
                remaining.push(store);
            }
        }
        self.markup.pending_cleanup_stores = remaining;
        if let Some(store) = &self.markup.recovery
            && let Err(e) = store.clear()
        {
            first_err.get_or_insert(e);
        }
        let result = match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        };
        self.markup.draft_cleanup_pending = result.is_err();
        if result.is_ok() {
            self.markup.draft_task = None;
        }
        result
    }
    pub(in crate::ui) fn queue_draft(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.markup.recovery.clone() else {
            return;
        };
        if !self.annotations.dirty()
            && !self.text_box_dirty()
            && self.recovery_note(cx).is_none()
            && !self.forms_dirty()
        {
            store.revision.fetch_add(1, Ordering::AcqRel);
            self.markup.draft_task = Some(cx.spawn(async move |reader, cx| {
                let outcome = cx
                    .background_executor()
                    .spawn(async move { store.clear() })
                    .await;
                let _ = reader.update(cx, |r, cx| {
                    r.markup.draft_cleanup_pending =
                        outcome.is_err() || !r.markup.pending_cleanup_stores.is_empty();
                    if let Err(e) = outcome {
                        r.message = e;
                        cx.notify();
                    }
                });
            }));
            return;
        }
        let ticket = store.revision.fetch_add(1, Ordering::AcqRel) + 1;
        self.markup.draft_task = Some(cx.spawn(async move |reader, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let Ok(record) = reader.update(cx, |r, cx| {
                let (forms, fields) = r.form_draft_snapshot();
                Record {
                    version: 2,
                    history: r.annotations.recovery_edits(r.recovery_text_box(cx)),
                    pending: r.recovery_note(cx),
                    forms,
                    fields,
                    pictures: Vec::new(),
                    picture_uses: Vec::new(),
                }
            }) else {
                return;
            };
            if let Err(e) = cx
                .background_executor()
                .spawn(async move { store.save(ticket, record) })
                .await
            {
                let _ = reader.update(cx, |r, cx| {
                    r.message = crate::tr_format!(
                        "批注草稿未保存：{e}",
                        "Could not save the annotation draft: {e}"
                    );
                    cx.notify();
                });
            }
        }));
    }
}

pub(crate) fn draft_summary() -> (usize, u64) {
    let Ok(dir) = crate::preferences::data_dir() else {
        return (0, 0);
    };
    draft_summary_in(&dir.join("drafts"))
}

fn draft_summary_in(dir: &Path) -> (usize, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut count = 0usize;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            count += 1;
            bytes = bytes.saturating_add(meta.len());
        }
    }
    (count, bytes)
}

pub(crate) fn prune_stale_drafts(max_age: Duration) {
    let Ok(dir) = crate::preferences::data_dir() else {
        return;
    };
    let drafts = dir.join("drafts");
    let Ok(entries) = fs::read_dir(drafts) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if now.duration_since(modified).is_ok_and(|age| age > max_age) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(crate) fn clear_unused_drafts(active_keys: &HashSet<String>) -> Result<usize, String> {
    let dir = crate::preferences::data_dir()?;
    clear_unused_drafts_in(&dir.join("drafts"), active_keys)
}

fn clear_unused_drafts_in(dir: &Path, active_keys: &HashSet<String>) -> Result<usize, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.to_string()),
    };
    let mut removed = 0usize;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if active_keys.contains(&name) {
            continue;
        }
        if fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::{Edit, Pending, Record, Store};
    use crate::pdf::{
        graphics::{Graphic, Kind},
        notes::Note,
    };

    #[test]
    fn draft_recovers_strokes_and_pending_note_only_for_the_source_identity() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            path: dir.path().join("source-a"),
            revision: Default::default(),
            io_lock: Default::default(),
        };
        let changed = Store {
            path: dir.path().join("source-b"),
            revision: Default::default(),
            io_lock: Default::default(),
        };
        let record = || Record {
            version: 1,
            fields: vec![],
            pictures: vec![],
            picture_uses: vec![],
            forms: vec![(2, 0, "表单值".into())],
            history: vec![Edit::Graphic(Graphic {
                page: 2,
                kind: Kind::Signature,
                source_index: None,
                text_layout: None,
                color: [32, 40, 50],
                weight: 1.5,
                paths: vec![vec![[0.1, 0.2], [0.4, 0.5]]],
                image: None,
                caption: None,
            })],
            pending: Some(Pending::Local(
                None,
                Note {
                    page: 3,
                    x: 0.2,
                    y: 0.3,
                    text: "正在输入的便签".into(),
                },
            )),
        };
        store.save(0, record()).unwrap();
        let recovered = store.read().unwrap().unwrap();
        assert_eq!(recovered.forms, vec![(2, 0, "表单值".into())]);
        assert!(
            matches!(&recovered.history[..],[Edit::Graphic(g)] if g.page==2&&g.kind==Kind::Signature&&g.paths[0][1]==[0.4,0.5])
        );
        assert!(
            matches!(recovered.pending,Some(Pending::Local(None,n)) if n.page==3&&n.text=="正在输入的便签")
        );
        std::fs::copy(&store.path, &changed.path).unwrap();
        assert!(changed.read().is_err());
        store.clear().unwrap();
        store.save(0, record()).unwrap();
        assert!(store.read().unwrap().is_none());
    }
    #[test]
    fn repeated_stamps_store_one_png_and_restore_shared_pixels() {
        use crate::pdf::graphics::Picture;
        use std::{io::Cursor, sync::Arc};
        // Five 2048-square stamps with predominantly white pixels formerly
        // produced more than 256 MiB of JSON and an unreadable recovery file.
        let mut rgba = image::RgbaImage::from_pixel(2048, 2048, image::Rgba([255; 4]));
        for i in 0..2048 {
            rgba.put_pixel(i, i, image::Rgba([0, 0, 0, 255]));
        }
        let img = image::DynamicImage::ImageRgba8(rgba);
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let pic = Arc::new(Picture::from_image(img, png.into_inner()));
        let graphic = Graphic {
            page: 0,
            kind: Kind::Stamp,
            source_index: None,
            text_layout: None,
            color: [0; 3],
            weight: 1.,
            paths: vec![],
            image: Some(pic.clone()),
            caption: None,
        };
        let record = Record {
            version: 2,
            history: vec![Edit::Graphic(graphic); 5],
            fields: vec![],
            forms: vec![],
            pending: None,
            pictures: vec![],
            picture_uses: vec![],
        };
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            path: dir.path().join("saved"),
            revision: Default::default(),
            io_lock: Default::default(),
        };
        store.save(0, record).unwrap();
        let mut restored = store.read().unwrap().unwrap();
        let mut images = restored.history.iter().map(|e| {
            let Edit::Graphic(g) = e else { panic!() };
            g.image.as_ref().unwrap()
        });
        let first = images.next().unwrap();
        assert_eq!(first.bgra, pic.bgra);
        assert!(images.all(|p| Arc::ptr_eq(p, first)));
        restored.pack_images();
        assert_eq!(restored.pictures.len(), 1);
        assert_eq!(restored.picture_uses.len(), 5);
        assert!(!serde_json::to_string(&restored).unwrap().contains("bgra"));
    }

    #[test]
    fn legacy_draft_without_picture_table_or_named_fields_can_be_reopened() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            path: dir.path().join("legacy"),
            revision: Default::default(),
            io_lock: Default::default(),
        };
        let mut zipped = super::GzEncoder::new(Vec::new(), super::Compression::fast());
        zipped
            .write_all(br#"{"version":1,"history":[],"pending":null,"forms":[[0,1,"old value"]]}"#)
            .unwrap();
        let data = super::protect(&zipped.finish().unwrap(), b"legacy", true).unwrap();
        std::fs::write(&store.path, data).unwrap();
        let restored = store.read().unwrap().unwrap();
        assert_eq!(restored.forms, vec![(0, 1, "old value".into())]);
        assert!(restored.fields.is_empty());
    }

    #[test]
    fn locked_draft_can_be_discarded_after_retry() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let store = Store {
            path: dir.path().join("draft"),
            revision: Default::default(),
            io_lock: Default::default(),
        };
        std::fs::write(&store.path, b"existing draft").unwrap();
        let lock = std::fs::File::options()
            .read(true)
            .share_mode(1)
            .open(&store.path)
            .unwrap();
        assert!(store.clear().is_err());
        assert!(store.path.exists());
        drop(lock);
        store.clear().unwrap();
        store.clear().unwrap();
    }

    #[test]
    fn expanded_draft_limit_is_checked_before_publishing() {
        use super::{LimitedWriter, Write};
        let mut writer = LimitedWriter {
            inner: Vec::new(),
            remaining: 4,
        };
        writer.write_all(b"fits").unwrap();
        assert!(writer.write_all(b"!").is_err());
        assert_eq!(&writer.inner, b"fits");
    }

    #[test]
    fn unused_draft_cleanup_keeps_active_files_and_summarizes_remaining() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("keep-key"), vec![1u8; 10]).unwrap();
        std::fs::write(dir.path().join("stale-key"), vec![2u8; 25]).unwrap();
        assert_eq!(super::draft_summary_in(dir.path()), (2, 35));
        let active = ["keep-key".to_owned()].into_iter().collect();
        assert_eq!(
            super::clear_unused_drafts_in(dir.path(), &active).unwrap(),
            1
        );
        assert_eq!(super::draft_summary_in(dir.path()), (1, 10));
        assert!(dir.path().join("keep-key").is_file());
        assert!(!dir.path().join("stale-key").exists());
    }
}
