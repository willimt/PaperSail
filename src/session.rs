use crate::preferences::{data_dir, lock_data_file, write_atomic};
use crate::reader::Zoom;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const HISTORY_LIMIT: usize = 20;

fn fraction(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0., 1.) } else { 0. }
}

fn zoom_percent(percent: u16) -> u16 {
    percent.clamp(Zoom::MIN_PERCENT, Zoom::MAX_PERCENT)
}

// A reference belongs to the document, not to its bookmarks or jump history.
// Save it in the same transaction as the primary view, including on unpin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ReadingProgress {
    pub position: ReadingPosition,
    pub reference: Option<ReferenceSnapshot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ReferenceSnapshot {
    pub page: usize,
    pub fit_main: bool,
    pub zoom: Zoom,
    pub anchor: ReferenceAnchor,
    pub ratio: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReferenceAnchor {
    /// Fractions of the sheet including margins, independent of window size and DPI.
    Scroll { x: f32, y: f32 },
    /// Relative PDF coordinates. No query, matched text or highlight rectangles.
    Destination { x: Option<f32>, y: Option<f32> },
}

impl ReferenceSnapshot {
    fn normalized(mut self) -> Self {
        self.zoom = match self.zoom {
            Zoom::Percent(percent) => Zoom::Percent(zoom_percent(percent)),
            Zoom::FitWidth { previous_percent } => Zoom::FitWidth {
                previous_percent: zoom_percent(previous_percent),
            },
        };
        if !(self.ratio > 0. && self.ratio < 1.) {
            self.ratio = 0.5;
        }
        self.anchor = match self.anchor {
            ReferenceAnchor::Scroll { x, y } => ReferenceAnchor::Scroll {
                x: fraction(x),
                y: fraction(y),
            },
            ReferenceAnchor::Destination { x, y } => ReferenceAnchor::Destination {
                x: x.map(fraction),
                y: y.map(fraction),
            },
        };
        self
    }
}

// Consume the entire optional field before decoding it. A bad or newer
// reference format must not invalidate unrelated tabs and reading history.
fn read_reference<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ReferenceSnapshot>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ReadingPosition {
    pub page: usize,
    /// Display only. The PDF itself is authoritative when reopening a document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_count: Option<usize>,
    /// The viewport can start on an earlier sheet while a short or facing page is selected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viewport_page: Option<usize>,
    pub view_mode: Option<crate::preferences::ViewMode>,
    pub fit_page: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_crop: bool,
    /// Reading line position within the page and its following gutter, normalized to 0..1.
    pub y: f32,
    /// Fraction of the available horizontal scroll distance.
    pub x: f32,
    /// None follows the available width when the window size changes.
    pub zoom: Option<u16>,
    /// Manual scale to restore when leaving fit width. Older records omit this field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) previous_zoom: Option<u16>,
}

impl ReadingPosition {
    pub fn for_document(mut self, count: usize) -> Self {
        if self.page >= count {
            self.page = count.saturating_sub(1);
            self.viewport_page = None;
            self.x = 0.;
            self.y = 0.;
        }
        self.viewport_page = self.viewport_page.filter(|page| *page < count);
        self.page_count = Some(count);
        self
    }

    pub fn set_anchor(&mut self, page: usize, (anchor, fraction): (usize, f32)) {
        self.page = page;
        self.viewport_page = (anchor != page).then_some(anchor);
        self.y = fraction;
    }

    pub fn zoom_mode(self, default_percent: u16) -> Zoom {
        match self.zoom {
            Some(percent) => Zoom::Percent(percent),
            None => Zoom::FitWidth {
                previous_percent: self.previous_zoom.unwrap_or(default_percent),
            },
        }
    }

    pub fn with_zoom(mut self, zoom: Zoom) -> Self {
        (self.zoom, self.previous_zoom) = match zoom {
            Zoom::Percent(percent) => (Some(percent), None),
            Zoom::FitWidth { previous_percent } => (None, Some(previous_percent)),
        };
        self
    }

    pub(crate) fn normalized(self) -> Self {
        Self {
            y: fraction(self.y),
            x: fraction(self.x),
            zoom: self.zoom.map(zoom_percent),
            previous_zoom: self.previous_zoom.map(zoom_percent),
            ..self
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RecentFile {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<ReadingPosition>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "read_reference"
    )]
    reference: Option<ReferenceSnapshot>,
    /// User calibration, independent of the current position and of PDF metadata.
    /// Printed page = physical page + offset. Zero explicitly overrides a PDF label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    print_offset: Option<i32>,
    #[serde(default)]
    skip_auto: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Session {
    pub recent: Vec<RecentFile>,
    // Open documents evicted from the recent menu still need a place to save their progress.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    open_outside_recent: Vec<RecentFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tabs: Option<TabSession>,
    #[serde(skip)]
    directory: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct TabGroup {
    pub name: String,
    pub color: u8,
    pub collapsed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct TabSession {
    // Parallel to paths, so missing files never shift membership during restore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Option<TabGroup>>,
    pub paths: Vec<PathBuf>,
    pub active: usize,
}

impl TabSession {
    pub(crate) fn from_open_tabs<'a>(
        tabs: impl Iterator<Item = (&'a PathBuf, bool)>,
        active: usize,
    ) -> Self {
        let mut snapshot = Self::default();
        let mut nearest = usize::MAX;
        for (index, (path, in_session)) in tabs.enumerate() {
            if in_session {
                let distance = index.abs_diff(active);
                if distance < nearest {
                    nearest = distance;
                    snapshot.active = snapshot.paths.len();
                }
                snapshot.paths.push(path.clone());
            }
        }
        snapshot
    }

    fn contains(&self, path: &Path) -> bool {
        self.paths.iter().any(|open| same_path(open, path))
    }
}

/// Windows paths are case-insensitive by default, including non-ASCII names.
#[cfg(windows)]
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    if a == b {
        return true;
    }
    let (a, b) = (a.as_os_str(), b.as_os_str());
    if a.as_encoded_bytes().is_ascii() && b.as_encoded_bytes().is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CompareStringOrdinal(
            a: *const u16,
            alen: i32,
            b: *const u16,
            blen: i32,
            ignore_case: i32,
        ) -> i32;
    }
    let a: Vec<u16> = a.encode_wide().collect();
    let b: Vec<u16> = b.encode_wide().collect();
    // CompareStringOrdinal reads each buffer up to its supplied length.
    unsafe { CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1) == 2 }
}

#[cfg(not(windows))]
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    a == b
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|e| {
        crate::tr_format!(
            "无法确定文件路径：{e}",
            "Could not resolve the file path: {e}"
        )
    })
}

impl Session {
    pub fn tabs(&self) -> Option<&TabSession> {
        self.tabs.as_ref()
    }

    pub fn load() -> Result<Self, String> {
        Self::load_at(data_dir()?)
    }

    fn load_at(directory: PathBuf) -> Result<Self, String> {
        // Writers replace the entire file atomically. A reader sees one complete
        // snapshot and does not need write access to the directory or lock file.
        Self::read(directory, false)
    }

    fn read(directory: PathBuf, backup_invalid: bool) -> Result<Self, String> {
        let path = directory.join("session.json");
        let mut session = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Self>(&bytes) {
                Ok(session) => session,
                Err(_) if backup_invalid => {
                    let backup = directory.join("session.invalid.json");
                    fs::rename(&path, &backup).map_err(|e| {
                        crate::tr_format!(
                            "无法将损坏的阅读记录备份到 {}：{e}",
                            "Could not back up damaged reading history to {}: {e}",
                            backup.display()
                        )
                    })?;
                    Self::default()
                }
                Err(_) => Self::default(),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                return Err(crate::tr_format!(
                    "无法读取阅读记录 {}：{e}",
                    "Could not read the reading history at {}: {e}",
                    path.display()
                ));
            }
        };
        session.recent.truncate(HISTORY_LIMIT);
        for file in session
            .recent
            .iter_mut()
            .chain(&mut session.open_outside_recent)
        {
            file.position = file.position.map(ReadingPosition::normalized);
            file.reference = file.reference.map(ReferenceSnapshot::normalized);
        }
        session.directory = Some(directory);
        Ok(session)
    }

    fn edit(
        &mut self,
        update: impl FnOnce(&mut Self) -> Result<bool, String>,
    ) -> Result<(), String> {
        let directory = match &self.directory {
            Some(path) => path.clone(),
            None => data_dir()?,
        };
        let lock_path = directory.join("session.lock");
        let _lock = lock_data_file(&lock_path).map_err(|e| {
            crate::tr_format!(
                "无法锁定阅读记录 {}：{e}",
                "Could not lock the reading history at {}: {e}",
                lock_path.display()
            )
        })?;
        // Each writer applies its change to the latest disk state, never a stale window snapshot.
        let mut latest = Self::read(directory.clone(), true)?;
        if update(&mut latest)? {
            let bytes = serde_json::to_vec_pretty(&latest).map_err(|e| e.to_string())?;
            let path = directory.join("session.json");
            write_atomic(&path, &bytes).map_err(|e| {
                crate::tr_format!(
                    "无法保存阅读记录 {}：{e}",
                    "Could not save reading history at {}: {e}",
                    path.display()
                )
            })?;
        }
        *self = latest;
        Ok(())
    }

    pub fn progress(&self, path: &Path) -> Option<ReadingProgress> {
        let path = absolute(path).ok()?;
        let file = self
            .recent
            .iter()
            .chain(&self.open_outside_recent)
            .find(|e| same_path(&e.path, &path))?;
        Some(ReadingProgress {
            position: file.position?,
            reference: file.reference,
        })
    }

    #[cfg(test)]
    fn position(&self, path: &Path) -> Option<ReadingPosition> {
        self.progress(path).map(|p| p.position)
    }

    pub(crate) fn print_offset(&self, path: &Path) -> Option<i32> {
        let path = absolute(path).ok()?;
        self.recent
            .iter()
            .chain(&self.open_outside_recent)
            .find(|e| same_path(&e.path, &path))?
            .print_offset
    }

    /// Never recreate a record that was removed by a history clear in another window.
    pub(crate) fn set_print_offset(
        &mut self,
        path: &Path,
        offset: Option<i32>,
    ) -> Result<bool, String> {
        let path = absolute(path)?;
        let mut remembered = false;
        self.edit(|s| {
            let Some(file) = s
                .recent
                .iter_mut()
                .chain(&mut s.open_outside_recent)
                .find(|e| same_path(&e.path, &path))
            else {
                return Ok(false);
            };
            remembered = true;
            let changed = file.print_offset != offset;
            file.print_offset = offset;
            Ok(changed)
        })?;
        Ok(remembered)
    }

    pub fn reopen_path(&self) -> Option<PathBuf> {
        self.recent
            .iter()
            .find(|e| !e.skip_auto && e.path.is_file())
            .map(|e| e.path.clone())
    }

    fn first_is(&self, path: &Path) -> bool {
        self.recent
            .first()
            .is_some_and(|file| !file.skip_auto && same_path(&file.path, path))
    }

    pub(crate) fn restored(&mut self, path: &Path) -> Result<(), String> {
        let path = absolute(path)?;
        *self = match &self.directory {
            Some(directory) => Self::load_at(directory.clone())?,
            None => Self::load()?,
        };
        if !self.missing_tab_record(&path) {
            return Ok(());
        }
        // Older snapshots may list a tab without a progress record. Repair it
        // under the lock and preserve the user's recent-file order.
        self.edit(|session| {
            if !session.missing_tab_record(&path) {
                return Ok(false);
            }
            session.open_outside_recent.push(RecentFile {
                path,
                position: None,
                reference: None,
                print_offset: None,
                skip_auto: false,
            });
            Ok(true)
        })
    }

    fn missing_tab_record(&self, path: &Path) -> bool {
        !self
            .recent
            .iter()
            .chain(&self.open_outside_recent)
            .any(|file| same_path(&file.path, path))
            && self.tabs().is_some_and(|tabs| tabs.contains(path))
    }

    pub fn opened(&mut self, path: &Path) -> Result<(), String> {
        self.opened_with_calibration(path, None)
    }

    pub(crate) fn opened_with_calibration(
        &mut self,
        path: &Path,
        fallback_offset: Option<i32>,
    ) -> Result<(), String> {
        let path = absolute(path)?;
        // Resuming the most recent file changes nothing on disk. Refresh its
        // position in case another window saved it after this one launched.
        if self.first_is(&path)
            && let Some(directory) = &self.directory
        {
            let latest = Self::load_at(directory.clone())?;
            if latest.first_is(&path) {
                *self = latest;
                return Ok(());
            }
        }
        self.edit(|session| {
            let index = session
                .recent
                .iter()
                .position(|e| same_path(&e.path, &path));
            if index == Some(0) && !session.recent[0].skip_auto {
                return Ok(false);
            }
            let previous = index.map(|i| session.recent.remove(i)).or_else(|| {
                let i = session
                    .open_outside_recent
                    .iter()
                    .position(|e| same_path(&e.path, &path))?;
                Some(session.open_outside_recent.remove(i))
            });
            session.recent.insert(
                0,
                RecentFile {
                    path,
                    // A surviving record is authoritative, even if the user
                    // reset its calibration while this tab was closed.
                    print_offset: previous
                        .as_ref()
                        .map_or(fallback_offset, |e| e.print_offset),
                    reference: previous.as_ref().and_then(|entry| entry.reference),
                    position: previous.and_then(|entry| entry.position),
                    skip_auto: false,
                },
            );
            if session.recent.len() > HISTORY_LIMIT {
                let evicted = session.recent.pop().unwrap();
                // A batch publishes its tab list after the last successful open.
                // Keep all displaced entries until that snapshot identifies the closed ones.
                session.open_outside_recent.push(evicted);
            }
            Ok(true)
        })
    }

    pub fn apply_updates(
        &mut self,
        positions: &[(PathBuf, ReadingProgress)],
        tabs: Option<&TabSession>,
        is_current: impl FnOnce() -> bool,
    ) -> Result<(), String> {
        if positions.is_empty() && tabs.is_none() {
            return Ok(());
        }
        let abs_positions: Vec<_> = positions
            .iter()
            .filter_map(|(path, progress)| absolute(path).ok().map(|p| (p, progress)))
            .collect();
        let abs_tabs = match tabs {
            Some(t) => Some(TabSession {
                paths: t
                    .paths
                    .iter()
                    .map(|path| absolute(path))
                    .collect::<Result<_, _>>()?,
                active: t.active,
                groups: t.groups.clone(),
            }),
            None => None,
        };
        self.edit(|session| {
            // Check under session.lock. A queued batch may have waited for
            // the lock while the user cleared their history in the UI.
            if !is_current() {
                return Ok(false);
            }
            let mut changed = false;
            for (path, progress) in &abs_positions {
                if let Some(file) = session
                    .recent
                    .iter_mut()
                    .chain(&mut session.open_outside_recent)
                    .find(|e| same_path(&e.path, path))
                {
                    let pos = Some(progress.position.normalized());
                    let reference = progress.reference.map(ReferenceSnapshot::normalized);
                    if file.position != pos || file.reference != reference {
                        file.position = pos;
                        file.reference = reference;
                        changed = true;
                    }
                }
            }
            if let Some(next_tabs) = abs_tabs {
                let previous_count = session.open_outside_recent.len();
                session
                    .open_outside_recent
                    .retain(|entry| next_tabs.contains(&entry.path));
                if previous_count != session.open_outside_recent.len() {
                    changed = true;
                }
                if session.tabs.as_ref() != Some(&next_tabs) {
                    session.tabs = Some(next_tabs);
                    changed = true;
                }
            }
            Ok(changed)
        })
    }

    #[cfg(test)]
    fn save_tabs(&mut self, tabs: &TabSession) -> Result<(), String> {
        self.apply_updates(&[], Some(tabs), || true)
    }

    #[cfg(test)]
    pub fn update_position(
        &mut self,
        path: &Path,
        position: ReadingPosition,
    ) -> Result<(), String> {
        let progress = ReadingProgress {
            position,
            reference: None,
        };
        self.apply_updates(&[(path.to_path_buf(), progress)], None, || true)
    }

    pub fn skip_auto(&mut self, path: &Path) -> Result<(), String> {
        let path = absolute(path)?;
        self.edit(|s| {
            let Some(file) = s.recent.iter_mut().find(|e| same_path(&e.path, &path)) else {
                return Ok(false);
            };
            let changed = !file.skip_auto;
            file.skip_auto = true;
            Ok(changed)
        })
    }

    /// Remove just the recent menu entry. An open tab keeps the same progress
    /// as a document displaced by the history limit, until the tab is closed.
    pub(crate) fn remove_recent(&mut self, path: &Path, open: bool) -> Result<(), String> {
        let path = absolute(path)?;
        self.edit(|s| {
            let Some(index) = s
                .recent
                .iter()
                .position(|file| same_path(&file.path, &path))
            else {
                return Ok(false);
            };
            let removed = s.recent.remove(index);
            // The UI can be ahead of the queued tab snapshot, and another
            // window can have published a newer one while the prompt was open.
            if open || s.tabs().is_some_and(|tabs| tabs.contains(&path)) {
                s.open_outside_recent.push(removed);
            }
            Ok(true)
        })
    }

    pub fn clear(&mut self) -> Result<(), String> {
        self.edit(|s| {
            if let Some(directory) = &s.directory {
                let backup = directory.join("session.invalid.json");
                match fs::remove_file(&backup) {
                    Ok(()) => (),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                    Err(e) => {
                        return Err(crate::tr_format!(
                            "无法清除阅读记录备份 {}：{e}",
                            "Could not remove the reading history backup at {}: {e}",
                            backup.display()
                        ));
                    }
                }
            }
            let changed =
                !s.recent.is_empty() || !s.open_outside_recent.is_empty() || s.tabs.is_some();
            s.recent.clear();
            s.open_outside_recent.clear();
            s.tabs = None;
            Ok(changed)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "papersail-session-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }

        fn load(&self) -> Session {
            Session::load_at(self.0.clone()).unwrap()
        }

        fn pdf(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            File::create(&path).unwrap();
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mid_page() -> ReadingPosition {
        ReadingPosition {
            page: 8,
            y: 0.375,
            x: 0.5,
            zoom: Some(150),
            ..Default::default()
        }
    }

    fn pinned() -> ReadingProgress {
        ReadingProgress {
            position: mid_page(),
            reference: Some(ReferenceSnapshot {
                page: 2,
                fit_main: true,
                zoom: Zoom::Percent(99),
                ratio: 0.36,
                anchor: ReferenceAnchor::Scroll { x: 0.25, y: 0.5 },
            }),
        }
    }

    #[test]
    fn removing_a_recent_path_keeps_other_files_and_ignores_delayed_progress() {
        let fixture = Fixture::new();
        fs::create_dir(fixture.0.join("alternate")).unwrap();
        let a = fixture.pdf("guide.pdf");
        let b = fixture.pdf("alternate/guide.pdf");
        let mut history = fixture.load();
        history.opened(&a).unwrap();
        history.set_print_offset(&a, Some(-4)).unwrap();
        let mut another = fixture.load();
        another.opened(&b).unwrap();
        another
            .apply_updates(&[(b.clone(), pinned())], None, || true)
            .unwrap();
        history.remove_recent(&a, false).unwrap();
        assert!(a.is_file());
        assert_eq!(history.print_offset(&a), None);
        another.update_position(&a, mid_page()).unwrap();
        another.remove_recent(&a, false).unwrap();
        let latest = fixture.load();
        assert_eq!(latest.recent.len(), 1);
        assert_eq!(latest.reopen_path(), Some(b.clone()));
        assert_eq!(latest.progress(&b), Some(pinned()));
        assert!(latest.progress(&a).is_none());
        assert!(latest.open_outside_recent.is_empty());
    }

    #[test]
    fn removing_recents_respects_open_tabs_before_and_after_the_snapshot_is_written() {
        let fixture = Fixture::new();
        let a = fixture.pdf("open.pdf");
        let mut history = fixture.load();
        let tabs = TabSession::from_open_tabs(std::iter::once((&a, true)), 0);
        for pending in [true, false] {
            history.opened(&a).unwrap();
            history.set_print_offset(&a, Some(-3)).unwrap();
            if !pending {
                history.save_tabs(&tabs).unwrap();
            }
            history.remove_recent(&a, pending).unwrap();
            history
                .apply_updates(&[(a.clone(), pinned())], Some(&tabs), || true)
                .unwrap();
            history.restored(&a).unwrap();
            assert!(history.recent.is_empty());
            assert_eq!(history.tabs(), Some(&tabs));
            assert_eq!(history.progress(&a), Some(pinned()));
            assert_eq!(history.print_offset(&a), Some(-3));
            history.save_tabs(&TabSession::default()).unwrap();
            assert!(history.open_outside_recent.is_empty());
            assert_eq!(history.progress(&a), None);
            assert!(a.is_file());
        }
    }

    #[test]
    fn reference_only_updates_and_unpin_follow_each_path_and_history_clear() {
        let fixture = Fixture::new();
        for folder in ["a", "b"] {
            fs::create_dir(fixture.0.join(folder)).unwrap();
        }
        let a = fixture.pdf("a/guide.pdf");
        let b = fixture.pdf("b/guide.pdf");
        let mut session = fixture.load();
        session.opened(&a).unwrap();
        session.opened(&b).unwrap();
        assert!(session.set_print_offset(&a, Some(-5)).unwrap());
        let tabs = TabSession {
            paths: vec![a.clone(), b.clone()],
            groups: vec![
                Some(TabGroup {
                    name: "Docs".into(),
                    ..Default::default()
                }),
                None,
            ],
            active: 1,
        };
        let mut other = pinned();
        let reference = other.reference.as_mut().unwrap();
        reference.zoom = Zoom::Percent(125).toggle_fit_width();
        reference.anchor = ReferenceAnchor::Destination {
            x: None,
            y: Some(0.42),
        };
        let pending = [(a.clone(), pinned()), (b.clone(), other)];
        session
            .apply_updates(&pending, Some(&tabs), || true)
            .unwrap();
        session.opened(&a).unwrap();
        let restored = fixture.load();
        assert_eq!(restored.progress(&a), Some(pinned()));
        assert_eq!(restored.progress(&b), Some(other));
        assert_eq!(restored.tabs(), Some(&tabs));
        let mut moved = pinned();
        moved.reference.as_mut().unwrap().ratio = 0.58;
        for reference in [moved.reference, None] {
            let next = ReadingProgress {
                reference,
                ..pinned()
            };
            session
                .apply_updates(&[(a.clone(), next)], None, || true)
                .unwrap();
            let restored = fixture.load();
            assert_eq!(restored.progress(&a), Some(next));
            assert_eq!(restored.progress(&b), Some(other));
            assert_eq!(restored.print_offset(&a), Some(-5));
        }
        fixture.load().clear().unwrap();
        session.apply_updates(&pending, None, || true).unwrap();
        assert!(fixture.load().recent.is_empty());
    }

    #[test]
    fn missing_or_invalid_reference_does_not_invalidate_history() {
        let fixture = Fixture::new();
        let path = fixture.pdf("guide.pdf");
        let mut session = fixture.load();
        session.opened(&path).unwrap();
        session.update_position(&path, mid_page()).unwrap();
        let file = fixture.0.join("session.json");
        let mut json = serde_json::to_value(&session).unwrap();
        assert!(json["recent"][0].get("reference").is_none());
        for bad in [
            serde_json::json!({"page": "3", "zoom": [1,2]}),
            serde_json::json!(false),
            serde_json::Value::Null,
        ] {
            json["recent"][0]["reference"] = bad;
            fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
            let loaded = fixture.load().progress(&path).unwrap();
            assert_eq!(loaded.position, mid_page());
            assert_eq!(loaded.reference, None);
        }
        let mut bad = pinned().reference.unwrap();
        bad.ratio = -1.;
        bad.zoom = Zoom::FitWidth {
            previous_percent: u16::MAX,
        };
        bad.anchor = ReferenceAnchor::Scroll { x: -2., y: 12. };
        json["recent"][0]["reference"] = serde_json::to_value(bad).unwrap();
        fs::write(file, serde_json::to_vec(&json).unwrap()).unwrap();
        let saved = fixture.load().progress(&path).unwrap().reference.unwrap();
        assert_eq!(saved.ratio, 0.5);
        assert_eq!(
            saved.zoom,
            Zoom::Percent(Zoom::MAX_PERCENT).toggle_fit_width()
        );
        assert_eq!(saved.anchor, ReferenceAnchor::Scroll { x: 0., y: 1. });
    }

    #[test]
    fn shortened_document_discards_obsolete_viewport_anchors() {
        let pos = ReadingPosition {
            viewport_page: Some(5),
            ..mid_page()
        };
        let next = pos.for_document(4);
        assert_eq!(
            (next.page, next.viewport_page, next.x, next.y),
            (3, None, 0., 0.)
        );
        assert_eq!(next.zoom, pos.zoom);
        let next = ReadingPosition { page: 1, ..pos }.for_document(4);
        assert_eq!((next.page, next.viewport_page), (1, None));
        assert_eq!(next.y, pos.y);
    }

    #[test]
    fn auto_crop_round_trips_per_document_and_is_off_for_legacy_positions() {
        let mut position: ReadingPosition =
            serde_json::from_str(r#"{"page":3,"fit_page":true}"#).unwrap();
        assert!(!position.auto_crop);
        assert!(
            !serde_json::to_string(&position)
                .unwrap()
                .contains("auto_crop")
        );
        position.auto_crop = true;
        assert_eq!(
            serde_json::from_slice::<ReadingPosition>(&serde_json::to_vec(&position).unwrap())
                .unwrap(),
            position,
        );
    }

    #[test]
    fn print_calibration_survives_progress_saves_and_does_not_restore_cleared_history() {
        let dir = Fixture::new();
        let first = dir.pdf("first.pdf");
        let second = dir.pdf("second.pdf");
        let mut a = dir.load();
        a.opened(&first).unwrap();
        let mut b = dir.load();
        assert!(a.set_print_offset(&first, Some(-8)).unwrap());
        b.update_position(&first, mid_page()).unwrap();
        b.opened(&second).unwrap();
        b.opened(&first).unwrap();
        assert_eq!(dir.load().print_offset(&first), Some(-8));
        assert_eq!(dir.load().print_offset(&second), None);
        assert!(a.set_print_offset(&first, Some(0)).unwrap());
        assert_eq!(dir.load().print_offset(&first), Some(0));
        assert!(a.set_print_offset(&first, None).unwrap());
        assert_eq!(dir.load().print_offset(&first), None);
        assert_eq!(dir.load().position(&first), Some(mid_page()));
        b.clear().unwrap();
        assert!(!a.set_print_offset(&first, Some(9)).unwrap());
        assert!(dir.load().recent.is_empty());
    }

    #[test]
    fn short_page_progress_keeps_the_selected_page_and_the_viewport_anchor() {
        let mut p: ReadingPosition = serde_json::from_str(r#"{"page":2,"y":0.25}"#).unwrap();
        assert_eq!(p.viewport_page, None);
        p.set_anchor(3, (1, 0.5));
        let restored: ReadingPosition =
            serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(
            (restored.page, restored.viewport_page, restored.y),
            (3, Some(1), 0.5)
        );
        p.set_anchor(3, (3, 0.25));
        assert!(
            !serde_json::to_value(p)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("viewport_page")
        );
    }

    #[test]
    fn pending_password_tabs_do_not_block_other_tabs_or_shift_the_active_path() {
        let tabs = [("first", true), ("locked", false), ("last", true)]
            .map(|(name, ready)| (PathBuf::from(name), ready));
        let snapshot =
            |active| TabSession::from_open_tabs(tabs.iter().map(|(p, ok)| (p, *ok)), active);
        assert_eq!(
            snapshot(2).paths,
            [PathBuf::from("first"), PathBuf::from("last")]
        );
        assert_eq!(snapshot(2).active, 1);
        assert_eq!(snapshot(1).active, 0);
        assert!(
            TabSession::from_open_tabs(std::iter::once((&tabs[1].0, false)), 0)
                .paths
                .is_empty()
        );
    }

    #[test]
    fn fit_width_restores_each_documents_manual_zoom_after_reopen() {
        let fixture = Fixture::new();
        let mut session = fixture.load();
        for (name, percent) in [("map.pdf", 83), ("guide.pdf", 173)] {
            let path = fixture.pdf(name);
            session.opened(&path).unwrap();
            let fit = Zoom::Percent(percent).toggle_fit_width();
            session
                .update_position(&path, mid_page().with_zoom(fit))
                .unwrap();
        }

        let restored = fixture.load();
        for (name, percent) in [("map.pdf", 83), ("guide.pdf", 173)] {
            let position = restored.position(&fixture.0.join(name)).unwrap();
            assert_eq!(position.zoom, None);
            assert_eq!(
                position.zoom_mode(100).toggle_fit_width(),
                Zoom::Percent(percent)
            );
            assert_eq!(position.y, mid_page().y);
        }
    }

    #[test]
    fn old_zoom_records_keep_their_scale_and_use_default_when_leaving_fit() {
        let legacy_fit: ReadingPosition =
            serde_json::from_str(r#"{"page":8,"zoom":null}"#).unwrap();
        assert_eq!(
            legacy_fit.zoom_mode(125).toggle_fit_width(),
            Zoom::Percent(125)
        );
        let legacy_manual: ReadingPosition =
            serde_json::from_str(r#"{"page":8,"zoom":76}"#).unwrap();
        assert_eq!(legacy_manual.zoom_mode(125), Zoom::Percent(76));
    }

    #[test]
    fn first_launch_does_not_need_to_create_a_data_directory() {
        let fixture = Fixture::new();
        let directory = fixture.0.join("new-profile");
        let mut session = Session::load_at(directory.clone()).unwrap();
        assert!(session.recent.is_empty());
        assert!(!directory.exists());
        let pdf = fixture.pdf("opened.pdf");
        session.opened(&pdf).unwrap();
        assert_eq!(
            Session::load_at(directory).unwrap().reopen_path(),
            Some(pdf)
        );
    }

    #[cfg(windows)]
    #[test]
    fn history_is_readable_even_when_the_lock_cannot_be_opened() {
        let fixture = Fixture::new();
        let pdf = fixture.pdf("sample.pdf");
        let mut writer = fixture.load();
        writer.opened(&pdf).unwrap();
        let mut through_another_window = fixture.load();
        writer.update_position(&pdf, mid_page()).unwrap();
        let lock = fixture.0.join("session.lock");
        fs::remove_file(&lock).unwrap();
        fs::create_dir(&lock).unwrap();

        let session = fixture.load();
        assert_eq!(session.reopen_path(), Some(pdf.clone()));
        assert_eq!(session.position(&pdf), Some(mid_page()));
        assert_eq!(through_another_window.position(&pdf), None);
        through_another_window.opened(&pdf).unwrap();
        assert_eq!(through_another_window.position(&pdf), Some(mid_page()));
        let error = through_another_window
            .update_position(&pdf, ReadingPosition::default())
            .unwrap_err();
        assert!(error.contains(&lock.display().to_string()));
        assert_eq!(fixture.load().position(&pdf), Some(mid_page()));
    }

    #[test]
    fn restoring_tabs_keeps_recent_order_and_reads_the_latest_position() {
        let fixture = Fixture::new();
        let a = fixture.pdf("first.pdf");
        let b = fixture.pdf("second.pdf");
        let mut session = fixture.load();
        session.opened(&a).unwrap();
        session.opened(&b).unwrap();
        session
            .save_tabs(&TabSession {
                paths: vec![a.clone(), b.clone()],
                active: 0,
                groups: vec![],
            })
            .unwrap();
        let mut stale = fixture.load();
        session.update_position(&a, mid_page()).unwrap();
        let file = fixture.0.join("session.json");
        let before = fs::read(&file).unwrap();
        stale.restored(&a).unwrap();
        assert_eq!(stale.recent[0].path, b);
        assert_eq!(stale.position(&a), Some(mid_page()));
        assert_eq!(fs::read(&file).unwrap(), before);
        session.clear().unwrap();
        stale.restored(&b).unwrap();
        assert!(fixture.load().recent.is_empty());
    }

    #[test]
    fn reopening_an_evicted_tab_restores_only_a_missing_calibration_record() {
        let fixture = Fixture::new();
        let path = fixture.pdf("pinned.pdf");
        let other = fixture.pdf("other.pdf");
        let mut session = fixture.load();
        session
            .save_tabs(&TabSession {
                paths: vec![path.clone()],
                ..Default::default()
            })
            .unwrap();
        session.restored(&path).unwrap();
        assert!(session.set_print_offset(&path, Some(7)).unwrap());
        let cached = session.print_offset(&path);
        session.save_tabs(&TabSession::default()).unwrap();
        assert!(fixture.load().open_outside_recent.is_empty());
        session.opened_with_calibration(&path, cached).unwrap();
        assert_eq!(fixture.load().print_offset(&path), Some(7));

        // A later edit, including an explicit zero or reset, beats a stale tab.
        for updated in [Some(-3), Some(0), None] {
            let mut stale = fixture.load();
            assert!(session.set_print_offset(&path, updated).unwrap());
            session.opened(&other).unwrap();
            stale.opened_with_calibration(&path, cached).unwrap();
            assert_eq!(stale.print_offset(&path), updated);
            assert_eq!(fixture.load().print_offset(&path), updated);
        }
    }

    #[test]
    fn restoring_a_tab_from_an_older_snapshot_repairs_its_progress_record() {
        let fixture = Fixture::new();
        let pdf = fixture.pdf("unlisted.pdf");
        let mut session = fixture.load();
        session
            .save_tabs(&TabSession {
                paths: vec![pdf.clone()],
                active: 0,
                groups: vec![],
            })
            .unwrap();
        session.restored(&pdf).unwrap();
        session.update_position(&pdf, mid_page()).unwrap();
        session.restored(&pdf).unwrap();
        let restored = fixture.load();
        assert!(restored.recent.is_empty());
        assert_eq!(restored.open_outside_recent.len(), 1);
        assert_eq!(restored.position(&pdf), Some(mid_page()));
    }

    #[cfg(windows)]
    #[test]
    fn existing_read_only_lock_allows_progress_to_be_saved() {
        let fixture = Fixture::new();
        let lock = fixture.0.join("session.lock");
        let original = File::create(&lock)
            .unwrap()
            .metadata()
            .unwrap()
            .permissions();
        let mut read_only = original.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&lock, read_only).unwrap();
        let pdf = fixture.pdf("sample.pdf");
        let result = fixture.load().opened(&pdf);
        fs::set_permissions(&lock, original).unwrap();
        result.unwrap();
        assert_eq!(fixture.load().reopen_path(), Some(pdf));
    }

    #[test]
    fn history_clear_fences_queued_tab_and_position_updates_under_the_session_lock() {
        let fixture = Fixture::new();
        let path = fixture.pdf("private.pdf");
        let snapshot = TabSession {
            paths: vec![path.clone()],
            active: 0,
            groups: vec![],
        };
        let mut writer = fixture.load();
        writer.opened(&path).unwrap();
        writer.save_tabs(&snapshot).unwrap();
        fixture.load().clear().unwrap();

        let pending = [(
            path.clone(),
            ReadingProgress {
                position: mid_page(),
                reference: None,
            },
        )];
        writer
            .apply_updates(&pending, Some(&snapshot), || {
                let sidecar = File::open(fixture.0.join("session.lock")).unwrap();
                assert!(matches!(
                    sidecar.try_lock(),
                    Err(fs::TryLockError::WouldBlock)
                ));
                false
            })
            .unwrap();
        let cleared = fixture.load();
        assert!(cleared.recent.is_empty());
        assert!(cleared.tabs().is_none());

        // Reopening the same document after clearing must not allow an old
        // position to replace the new session's progress.
        writer.opened(&path).unwrap();
        writer.apply_updates(&pending, None, || false).unwrap();
        assert_eq!(fixture.load().position(&path), None);
        writer
            .apply_updates(&pending, Some(&snapshot), || true)
            .unwrap();
        let current = fixture.load();
        assert_eq!(current.position(&path), Some(mid_page()));
        assert_eq!(current.tabs(), Some(&snapshot));
    }

    #[test]
    fn reopening_keeps_document_positions_and_open_order() {
        let fixture = Fixture::new();
        let a = fixture.pdf("第一本.pdf");
        let b = fixture.pdf("第二本.pdf");
        let mut first = fixture.load();
        let mut other = fixture.load();
        first.opened(&a).unwrap();
        other.opened(&b).unwrap();
        first.update_position(&a, mid_page()).unwrap();
        let mut restored = fixture.load();
        assert_eq!(restored.reopen_path(), Some(b.clone()));
        assert_eq!(restored.position(&a), Some(mid_page()));
        restored.opened(&a).unwrap();
        assert_eq!(restored.recent.len(), 2);
        assert_eq!(restored.reopen_path(), Some(a.clone()));
        assert_eq!(restored.position(&a), Some(mid_page()));
        other.clear().unwrap();
        first
            .update_position(&a, ReadingPosition::default())
            .unwrap();
        assert!(fixture.load().recent.is_empty());
    }

    #[test]
    fn missing_and_unreadable_files_can_be_reopened_manually() {
        let fixture = Fixture::new();
        let a = fixture.pdf("a.pdf");
        let b = fixture.pdf("b.pdf");
        let c = fixture.pdf("c.pdf");
        let mut session = fixture.load();
        for path in [&a, &b, &c] {
            session.opened(path).unwrap();
        }
        fs::remove_file(&c).unwrap();
        assert_eq!(session.reopen_path(), Some(b.clone()));
        session.skip_auto(&b).unwrap();
        assert_eq!(fixture.load().reopen_path(), Some(a));
        session.opened(&b).unwrap();
        assert_eq!(session.reopen_path(), Some(b));
        assert_eq!(session.recent.len(), 3);
    }

    #[test]
    fn open_tabs_retain_progress_beyond_the_recent_menu_limit() {
        let fixture = Fixture::new();
        let paths: Vec<_> = (0..HISTORY_LIMIT + 2)
            .map(|i| fixture.pdf(&format!("manual-{i}.pdf")))
            .collect();
        let mut tabs = TabSession {
            paths: paths.clone(),
            active: 0,
            groups: vec![],
        };
        let mut session = fixture.load();
        for (page, path) in paths.iter().enumerate() {
            session.opened(path).unwrap();
            session
                .update_position(path, ReadingPosition { page, ..mid_page() })
                .unwrap();
        }

        session.save_tabs(&tabs).unwrap();
        let mut restored = fixture.load();
        assert_eq!(restored.recent.len(), HISTORY_LIMIT);
        assert_eq!(restored.tabs.as_ref(), Some(&tabs));
        for (page, path) in paths.iter().enumerate() {
            assert_eq!(
                restored.position(path),
                Some(ReadingPosition { page, ..mid_page() })
            );
        }
        let fit = mid_page().with_zoom(Zoom::Percent(187).toggle_fit_width());
        restored.update_position(&paths[0], fit).unwrap();
        restored.opened(&paths[0]).unwrap();
        assert_eq!(restored.recent[0].position, Some(fit));
        assert_eq!(restored.recent.len(), HISTORY_LIMIT);
        // Close an evicted document, then try to save through an older tab snapshot.
        tabs.paths.remove(1);
        restored.save_tabs(&tabs).unwrap();
        session.update_position(&paths[1], mid_page()).unwrap();
        assert_eq!(session.position(&paths[1]), None);
        assert_eq!(session.position(&paths[2]).unwrap().page, 2);

        restored.clear().unwrap();
        session.update_position(&paths[2], mid_page()).unwrap();
        let cleared = fixture.load();
        assert!(
            cleared.recent.is_empty()
                && cleared.tabs.is_none()
                && cleared.open_outside_recent.is_empty()
        );
    }

    #[test]
    fn simultaneous_updates_survive_and_clear_removes_corrupt_backup() {
        let fixture = Fixture::new();
        let path = fixture.0.join("session.json");
        fs::write(&path, b"broken JSON").unwrap();
        let mut first = fixture.load();
        let backup = fixture.0.join("session.invalid.json");
        assert_eq!(fs::read(&path).unwrap(), b"broken JSON");
        assert!(!backup.exists());
        let mut second = fixture.load();
        let a = fixture.pdf("chapter-a.pdf");
        let b = fixture.pdf("chapter-b.pdf");
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                first.opened(&a).unwrap();
                first.update_position(&a, mid_page()).unwrap();
            });
            scope.spawn(|| {
                start.wait();
                second.opened(&b).unwrap();
                second
                    .update_position(
                        &b,
                        ReadingPosition {
                            zoom: None,
                            x: f32::NAN,
                            y: 1.2,
                            page: 2,
                            ..Default::default()
                        },
                    )
                    .unwrap();
            });
        });
        assert_eq!(fs::read(&backup).unwrap(), b"broken JSON");
        let mut restored = fixture.load();
        assert_eq!(restored.position(&a), Some(mid_page()));
        assert_eq!(
            restored.position(&b),
            Some(ReadingPosition {
                page: 2,
                y: 1.,
                ..Default::default()
            })
        );
        restored.clear().unwrap();
        assert!(!backup.exists());
    }

    #[cfg(windows)]
    #[test]
    fn alternative_case_and_relative_components_do_not_duplicate_a_file() {
        let fixture = Fixture::new();
        let path = fixture.pdf("Été.pdf");
        let alternate = fixture.0.join("folder").join("..").join("ÉTÉ.PDF");
        let mut session = fixture.load();
        session.opened(&path).unwrap();
        session.update_position(&path, mid_page()).unwrap();
        session.opened(&alternate).unwrap();
        assert_eq!(session.recent.len(), 1);
        assert_eq!(session.position(&alternate), Some(mid_page()));
    }
}
