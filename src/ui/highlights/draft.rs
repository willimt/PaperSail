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
        LazyLock, Mutex, Weak,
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
#[derive(Default)]
struct StoreState {
    revision: AtomicU64,
    io_lock: Mutex<()>,
}

// Cleanup runs in the background. The UI's snapshot of open tabs may already
// be out of date by the time a draft is about to be removed.
static OPEN_DRAFTS: LazyLock<Mutex<HashMap<PathBuf, Weak<StoreState>>>> =
    LazyLock::new(Mutex::default);

#[derive(Clone)]
pub(in crate::ui) struct Store {
    path: PathBuf,
    state: Arc<StoreState>,
    writable: bool,
}

pub(in crate::ui) struct LoadedDraft {
    store: Store,
    record: Result<Option<Record>, String>,
}

impl LoadedDraft {
    pub(in crate::ui) fn load(key: String) -> Option<Self> {
        let dir = crate::preferences::data_dir().ok()?;
        Some(Self::load_at(dir.join("drafts").join(key)))
    }

    fn load_at(path: PathBuf) -> Self {
        let store = Store::new(path);
        let record = store.read();
        Self { store, record }
    }

    fn for_editor(mut self, permissions: u32) -> (Store, Result<Option<Record>, String>) {
        // Owner and reader passwords open the same file and therefore share
        // a draft key. Never restore a subset that would erase other edits
        // on the next autosave, discard, or successful PDF copy.
        let record = match self.record {
            Err(e) => Err(crate::tr_format!(
                "原草稿未能读取，已暂停自动保存。请另存 PDF 副本或重新打开文档。{e}",
                "Could not read the draft. Autosave is paused to preserve it. Save a PDF copy or reopen the document. {e}"
            )),
            Ok(Some(r))
                if (permissions & 32 == 0 && (!r.history.is_empty() || r.pending.is_some()))
                    || (permissions & (256 | 32) == 0
                        && (!r.forms.is_empty() || !r.fields.is_empty())) =>
            {
                Err(crate::tr_format!(
                    "当前权限不足以恢复全部修改。已保留原草稿并暂停自动保存，请使用所有者密码重新打开文档。",
                    "This password does not allow restoring all edits. Your draft is preserved and autosave is paused. Reopen with the owner password."
                ))
            }
            ok => ok,
        };
        // Keep the key registered against background cleanup, even when we
        // cannot grant this reader permission to write or delete the draft.
        self.store.writable = record.is_ok();
        (self.store, record)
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
    fn new(path: PathBuf) -> Self {
        let mut open = OPEN_DRAFTS.lock().unwrap();
        open.retain(|_, state| state.strong_count() != 0);
        let state = open.get(&path).and_then(Weak::upgrade).unwrap_or_default();
        open.insert(path.clone(), Arc::downgrade(&state));
        Self {
            path,
            state,
            writable: true,
        }
    }

    fn remove_if_unused(path: &Path) -> io::Result<bool> {
        // Keep registration and deletion mutually exclusive. Both operations
        // run on background threads, never in the reader's render path.
        let open = OPEN_DRAFTS.lock().unwrap();
        if open
            .get(path)
            .is_some_and(|state| state.strong_count() != 0)
        {
            return Ok(false);
        }
        fs::remove_file(path).map(|()| true)
    }

    // Issue tickets on the UI thread, in edit order. A delayed background
    // cleanup must never supersede an edit made after it was queued.
    fn next_ticket(&self) -> u64 {
        self.state.revision.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn is_current(&self, ticket: u64) -> bool {
        self.writable && self.state.revision.load(Ordering::Acquire) == ticket
    }

    fn clear(&self) -> Result<(), String> {
        if !self.writable {
            return Ok(());
        }
        self.clear_if_current(self.next_ticket())
    }

    fn clear_if_current(&self, ticket: u64) -> Result<(), String> {
        let _io = self.state.io_lock.lock().unwrap();
        if !self.is_current(ticket) {
            return Ok(());
        }
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(crate::tr_format!(
                "无法清除批注草稿：{e}",
                "Could not clear the annotation draft: {e}"
            )),
            _ => Ok(()),
        }
    }
    fn read(&self) -> Result<Option<Record>, String> {
        let _io = self.state.io_lock.lock().unwrap();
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
        if !self.is_current(ticket) {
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
        let _io = self.state.io_lock.lock().unwrap();
        if !self.is_current(ticket) {
            return Ok(());
        }
        fs::create_dir_all(self.path.parent().unwrap())
            .and_then(|_| crate::preferences::write_atomic(&self.path, &data))
            .map_err(|e| e.to_string())
    }
}
impl Reader {
    pub(in crate::ui) fn draft_recovery_blocked(&self) -> bool {
        self.markup
            .recovery
            .as_ref()
            .is_some_and(|store| !store.writable)
    }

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
        let Some(draft) = draft else {
            return;
        };
        let (store, result) = draft.for_editor(self.properties.permissions);
        self.markup.recovery = Some(store);
        let record = match result {
            Ok(recovered) => recovered,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        if let Some(r) = record {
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
    }
    pub(in crate::ui) fn retain_pending_draft_cleanup(&mut self, store: Option<Store>) {
        if let Some(store) = store.filter(|s| s.writable) {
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
        let Some(store) = self.markup.recovery.clone().filter(|s| s.writable) else {
            return;
        };
        let clear = !self.annotations.dirty()
            && !self.text_box_dirty()
            && self.recovery_note(cx).is_none()
            && !self.forms_dirty();
        let ticket = store.next_ticket();
        let state = Arc::clone(&store.state);
        // Closing a clean tab must finish the deletion even if dropping the
        // reader cancels the queued task before it has started.
        self.markup.draft_cleanup_pending = clear || !self.markup.pending_cleanup_stores.is_empty();
        self.markup.draft_task = Some(cx.spawn(async move |reader, cx| {
            let outcome = if clear {
                cx.background_executor()
                    .spawn(async move { store.clear_if_current(ticket) })
                    .await
            } else {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                if !store.is_current(ticket) {
                    return;
                }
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
                cx.background_executor()
                    .spawn(async move { store.save(ticket, record) })
                    .await
            };
            let _ = reader.update(cx, |r, cx| {
                if !r.markup.recovery.as_ref().is_some_and(|current| {
                    Arc::ptr_eq(&current.state, &state) && current.is_current(ticket)
                }) {
                    return;
                }
                if clear {
                    r.markup.draft_cleanup_pending =
                        outcome.is_err() || !r.markup.pending_cleanup_stores.is_empty();
                }
                if let Err(e) = outcome {
                    r.message = if clear {
                        e
                    } else {
                        crate::tr_format!(
                            "批注草稿未保存：{e}",
                            "Could not save the annotation draft: {e}"
                        )
                    };
                    cx.notify();
                }
            });
        }));
    }
}

pub(crate) fn draft_summary() -> (usize, u64) {
    let Ok(dir) = crate::preferences::data_dir() else {
        return (0, 0);
    };
    draft_summary_in(&dir.join("drafts"))
}

// Draft files are named by the SHA-256 key in pdf::graphics. Atomic writes also
// create temporary files in this directory. Never count or remove those, or
// unrelated files in a user-selected profile.
fn draft_key(entry: &fs::DirEntry) -> Option<String> {
    let name = entry.file_name().into_string().ok()?;
    if name.len() != 64 || !name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    Some(name)
}

fn draft_summary_in(dir: &Path) -> (usize, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut count = 0usize;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        if draft_key(&entry).is_some()
            && let Ok(meta) = entry.metadata()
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
    prune_stale_drafts_in(&dir.join("drafts"), max_age);
}

fn prune_stale_drafts_in(drafts: &Path, max_age: Duration) {
    let Ok(entries) = fs::read_dir(drafts) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let Some(key) = draft_key(&entry) else {
            continue;
        };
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
            let _ = Store::remove_if_unused(&drafts.join(key));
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
    let mut failed = 0usize;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let Some(name) = draft_key(&entry) else {
            continue;
        };
        if active_keys.contains(&name) {
            continue;
        }
        match entry.file_type() {
            Ok(kind) if !kind.is_file() => continue,
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(_) => {
                failed += 1;
                continue;
            }
        }
        match Store::remove_if_unused(&dir.join(name)) {
            Ok(true) => removed += 1,
            Ok(false) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => failed += 1,
        }
    }
    if failed > 0 {
        return Err(crate::tr_format!(
            "已清理 {removed} 份草稿，另有 {failed} 份无法清理。请检查文件权限或稍后重试。",
            "Removed {removed} drafts. Could not remove {failed}. Check file permissions or try again later."
        ));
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
    fn delayed_undo_cleanup_cannot_cancel_or_delete_a_redone_edit() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("draft"));
        let record = || Record {
            version: 2,
            history: vec![],
            pending: None,
            forms: vec![(0, 1, "restored".into())],
            fields: vec![],
            pictures: vec![],
            picture_uses: vec![],
        };
        // Exercise both possible worker orders without relying on timers.
        for cleanup_first in [true, false] {
            let cleanup = store.next_ticket();
            let redo = store.next_ticket();
            if cleanup_first {
                store.clear_if_current(cleanup).unwrap();
            }
            store.save(redo, record()).unwrap();
            if !cleanup_first {
                store.clear_if_current(cleanup).unwrap();
            }
            assert_eq!(
                store.read().unwrap().unwrap().forms,
                vec![(0, 1, "restored".into())]
            );
            store.clear().unwrap();
            store.save(redo, record()).unwrap();
            assert!(store.read().unwrap().is_none());
        }
    }

    #[test]
    fn closing_invalidates_pending_cleanup_before_reopening_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("draft"));
        std::fs::write(&store.path, b"discarded").unwrap();
        let queued = store.next_ticket();
        store.clear().unwrap();
        assert!(!store.path.exists());
        std::fs::write(&store.path, b"new reader").unwrap();
        store.clear_if_current(queued).unwrap();
        assert_eq!(std::fs::read(&store.path).unwrap(), b"new reader");
    }

    #[test]
    fn draft_recovers_strokes_and_pending_note_only_for_the_source_identity() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("source-a"));
        let changed = Store::new(dir.path().join("source-b"));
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
        let store = Store::new(dir.path().join("saved"));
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
        let store = Store::new(dir.path().join("legacy"));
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
        let store = Store::new(dir.path().join("draft"));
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
        let keep = "a".repeat(64);
        let stale = "b".repeat(64);
        let other = dir.path().join("notes.md");
        let writing = dir.path().join(".write-42-123.tmp");
        std::fs::write(&other, b"notes").unwrap();
        std::fs::write(&writing, b"partial").unwrap();
        std::fs::write(dir.path().join(&keep), [1u8; 10]).unwrap();
        std::fs::write(dir.path().join(&stale), [2u8; 25]).unwrap();
        assert_eq!(super::draft_summary_in(dir.path()), (2, 35));
        let active = [keep.clone()].into_iter().collect();
        assert_eq!(
            super::clear_unused_drafts_in(dir.path(), &active).unwrap(),
            1
        );
        assert_eq!(super::draft_summary_in(dir.path()), (1, 10));
        assert!(dir.path().join(keep).is_file());
        assert!(!dir.path().join(stale).exists());
        assert!(other.exists() && writing.exists());
    }

    #[test]
    fn cleanup_rechecks_drafts_opened_after_the_tab_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f".repeat(64));
        let snapshot = Default::default();
        let store = Store::new(path.clone());
        std::fs::write(&path, b"active").unwrap();
        let cleanup = || super::clear_unused_drafts_in(dir.path(), &snapshot);
        assert_eq!(cleanup(), Ok(0));
        super::prune_stale_drafts_in(dir.path(), std::time::Duration::ZERO);
        assert_eq!(std::fs::read(&path).unwrap(), b"active");
        drop(store);
        assert_eq!(cleanup(), Ok(1));
    }

    #[test]
    fn failed_recovery_does_not_hand_the_editor_a_writable_store() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft");
        std::fs::write(&path, b"unreadable").unwrap();
        let (store, result) = super::LoadedDraft::load_at(path.clone()).for_editor(u32::MAX);
        assert!(result.is_err());
        assert!(!store.writable);
        store.clear().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"unreadable");
        std::fs::remove_file(&path).unwrap();
        let (store, result) = super::LoadedDraft::load_at(path).for_editor(u32::MAX);
        assert!(result.unwrap().is_none());
        assert!(store.writable);
    }

    #[test]
    fn restricted_reader_cannot_replace_or_clear_an_owner_draft() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a".repeat(64));
        let record = || Record {
            version: 2,
            history: Vec::new(),
            pending: None,
            forms: vec![(0, 0, "value".into())],
            fields: Vec::new(),
            pictures: Vec::new(),
            picture_uses: Vec::new(),
        };
        let load = |permissions| super::LoadedDraft::load_at(path.clone()).for_editor(permissions);
        for (permissions, history, pending) in [
            (
                256,
                vec![Edit::EmbeddedText {
                    key: (0, 1),
                    before: None,
                    after: Some("owner".into()),
                }],
                None,
            ),
            (
                256,
                vec![],
                Some(Pending::Embedded(0, 1, String::new(), "note".into())),
            ),
            (0, vec![], None),
        ] {
            Store::new(path.clone())
                .save(
                    0,
                    Record {
                        history,
                        pending,
                        ..record()
                    },
                )
                .unwrap();
            let original = std::fs::read(&path).unwrap();
            let (restricted, result) = load(permissions);
            assert!(result.is_err());
            assert!(!restricted.writable);
            restricted.save(0, record()).unwrap();
            restricted.clear().unwrap();
            assert_eq!(
                super::clear_unused_drafts_in(dir.path(), &Default::default()).unwrap(),
                0
            );
            assert_eq!(std::fs::read(&path).unwrap(), original);
            let (owner, result) = load(u32::MAX);
            assert!(owner.writable);
            assert!(result.unwrap().is_some());
            owner.clear().unwrap();
            assert!(!path.exists());
        }
        // Form-only drafts remain usable with either form or annotation permission.
        Store::new(path.clone()).save(0, record()).unwrap();
        for permissions in [256, 32] {
            let (store, result) = load(permissions);
            assert!(store.writable);
            assert_eq!(result.unwrap().unwrap().forms, record().forms);
        }
    }

    #[test]
    fn automatic_cleanup_only_prunes_old_draft_keys() {
        use std::time::{Duration, SystemTime};
        let dir = tempfile::tempdir().unwrap();
        let stale = dir.path().join("c".repeat(64));
        let recent = dir.path().join("d".repeat(64));
        let other = dir.path().join("backup.pdf");
        for path in [&stale, &other] {
            std::fs::File::create(path)
                .unwrap()
                .set_modified(SystemTime::now() - Duration::from_secs(200))
                .unwrap();
        }
        std::fs::File::create(&recent).unwrap();
        super::prune_stale_drafts_in(dir.path(), Duration::from_secs(100));
        assert!(!stale.exists());
        assert!(recent.exists() && other.exists());
    }

    #[test]
    fn manual_cleanup_reports_locked_drafts() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("e".repeat(64));
        let lock = std::fs::File::options()
            .create_new(true)
            .write(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        let cleanup = || super::clear_unused_drafts_in(dir.path(), &Default::default());
        assert!(cleanup().is_err());
        assert!(path.exists());
        drop(lock);
        assert_eq!(cleanup(), Ok(1));
    }
}
