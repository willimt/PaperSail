use crate::{
    session::{ReadingProgress, same_path},
    ui::Reader,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

const LIMIT: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) struct ClosedView {
    progress: ClosedProgress,
    pub(in crate::ui) zen: bool,
    pub(in crate::ui) print_offset: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ClosedProgress {
    Live(ReadingProgress),
    // Closing a background tab can evict its record from open_outside_recent.
    // Keep a fallback, never an authoritative view, until the document loads.
    Pending(Option<ReadingProgress>),
}

impl ClosedView {
    pub(in crate::ui) fn capture(reader: &Reader, path: &Path) -> Self {
        reader.reopen_view.unwrap_or_else(|| {
            let (progress, print_offset) = match reader.current_progress() {
                Some(progress) => (ClosedProgress::Live(progress), reader.print_offset),
                None => (
                    ClosedProgress::Pending(reader.remembered_progress(path)),
                    reader.session.print_offset(path),
                ),
            };
            Self {
                progress,
                print_offset,
                zen: reader.zen_mode,
            }
        })
    }

    pub(in crate::ui) fn resolve(
        view: Option<Self>,
        remembered: Option<ReadingProgress>,
        remember_position: bool,
    ) -> Option<ReadingProgress> {
        match view.map(|v| v.progress) {
            // A live snapshot includes an explicit unpin, even when a stale
            // session write still contains a reference for the same page.
            Some(ClosedProgress::Live(progress)) => Some(progress),
            _ if !remember_position => None,
            Some(ClosedProgress::Pending(cached)) => remembered.or(cached),
            None => remembered,
        }
    }
}

pub(super) struct ClosedTab {
    pub(super) index: usize,
    pub(super) path: PathBuf,
    pub(super) identity: PathBuf,
    pub(super) view: ClosedView,
    pub(super) group: Option<crate::session::TabGroup>,
    pub(super) batch: Option<usize>,
}

#[derive(Default)]
pub(super) struct RecentlyClosed {
    pub(super) entries: VecDeque<ClosedTab>,
    next_batch: usize,
}

impl RecentlyClosed {
    pub(super) fn forget(&mut self, path: &Path, identity: &Path) {
        self.entries
            .retain(|tab| !same_path(&tab.identity, identity) && !same_path(&tab.path, path));
    }

    pub(super) fn remember(&mut self, tabs: impl DoubleEndedIterator<Item = ClosedTab>) {
        // Restore groups from left to right, so each tab can go back into its original slot.
        let mut tabs: Vec<_> = tabs.collect();
        if tabs.len() > 1
            && tabs[0].group.is_some()
            && tabs.iter().all(|tab| tab.group == tabs[0].group)
        {
            self.next_batch = self.next_batch.wrapping_add(1);
            for tab in &mut tabs {
                tab.batch = Some(self.next_batch);
            }
        }
        self.entries.extend(tabs.into_iter().rev());
        while self.entries.len() > LIMIT {
            let Some(oldest) = self.entries.front() else {
                break;
            };
            if oldest.batch.is_some() && oldest.batch == self.entries.back().unwrap().batch {
                break;
            }
            let batch = oldest.batch;
            self.entries.pop_front();
            if batch.is_some() {
                while self
                    .entries
                    .front()
                    .is_some_and(|entry| entry.batch == batch)
                {
                    self.entries.pop_front();
                }
            }
        }
    }

    pub(super) fn pop_batch(&mut self) -> Vec<ClosedTab> {
        let Some(first) = self.entries.pop_back() else {
            return Vec::new();
        };
        let batch = first.batch;
        let mut tabs = vec![first];
        if batch.is_some() {
            while self.entries.back().is_some_and(|t| t.batch == batch) {
                tabs.push(self.entries.pop_back().unwrap());
            }
        }
        tabs
    }
}

#[cfg(test)]
mod tests {
    use super::{ClosedProgress, ClosedTab, ClosedView, LIMIT, RecentlyClosed};
    use crate::preferences::ViewMode;
    use crate::reader::Zoom;
    use crate::session::{ReadingPosition, ReadingProgress, ReferenceAnchor, ReferenceSnapshot};
    use std::path::{Path, PathBuf};

    fn tab(index: usize) -> ClosedTab {
        let path = PathBuf::from(format!("{index}.pdf"));
        ClosedTab {
            path: path.clone(),
            identity: path,
            group: None,
            batch: None,
            index,
            view: ClosedView {
                progress: ClosedProgress::Live(ReadingProgress {
                    position: ReadingPosition {
                        page: index + 2,
                        page_count: Some(index + 8),
                        viewport_page: Some(index + 1),
                        x: 0.35,
                        y: 0.75,
                        zoom: None,
                        previous_zoom: Some(175),
                        fit_page: true,
                        auto_crop: true,
                        view_mode: Some(ViewMode::Facing),
                    },
                    reference: None,
                }),
                zen: true,
                print_offset: Some(index as i32),
            },
        }
    }

    #[test]
    fn restores_recent_tabs_in_order_with_their_own_view() {
        let mut closed = RecentlyClosed::default();
        for i in 0..=LIMIT {
            closed.remember(std::iter::once(tab(i)));
        }
        for i in (1..=LIMIT).rev() {
            let entry = closed.entries.pop_back().unwrap();
            assert_eq!(entry.index, i);
            assert_eq!(entry.view, tab(i).view);
            assert!(entry.view.zen);
            assert_eq!(entry.view.print_offset, Some(i as i32));
        }
        assert!(closed.entries.is_empty());
    }

    fn pinned(page: usize) -> ReadingProgress {
        ReadingProgress {
            position: ReadingPosition {
                page: 1,
                zoom: Some(100),
                ..Default::default()
            },
            reference: Some(ReferenceSnapshot {
                page,
                zoom: Zoom::Percent(99),
                fit_main: true,
                ratio: 0.54,
                anchor: ReferenceAnchor::Scroll { x: 0.24, y: 0.41 },
            }),
        }
    }

    #[test]
    fn pending_reopen_uses_the_latest_progress_unless_history_is_disabled() {
        let saved = pinned(2);
        for cached in [None, Some(pinned(6))] {
            let mut closed = RecentlyClosed::default();
            let mut pending = tab(81);
            pending.view.progress = ClosedProgress::Pending(cached);
            closed.remember(std::iter::once(pending));
            let view = Some(closed.pop_batch()[0].view);
            assert_eq!(ClosedView::resolve(view, Some(saved), true), Some(saved));
            // Outside the recent list, the close can have pruned the last record.
            assert_eq!(ClosedView::resolve(view, None, true), cached);
            assert_eq!(ClosedView::resolve(view, Some(saved), false), None);
            assert_eq!(ClosedView::resolve(view, None, false), None);
        }
    }

    #[test]
    fn a_live_unpin_or_new_pin_wins_over_stale_progress_as_one_view() {
        let stale = pinned(2);
        let mut current = pinned(7);
        current.position.page = 4;
        for reference in [None, current.reference] {
            let progress = ReadingProgress {
                reference,
                ..current
            };
            let view = Some(ClosedView {
                progress: ClosedProgress::Live(progress),
                ..tab(1).view
            });
            assert_eq!(ClosedView::resolve(view, Some(stale), true), Some(progress));
            assert_eq!(ClosedView::resolve(view, None, false), Some(progress));
        }
    }

    #[test]
    fn manual_open_removes_aliases_and_same_path_after_file_replacement() {
        let mut closed = RecentlyClosed::default();
        closed.remember([tab(1), tab(2), tab(3)].into_iter());
        closed.forget(Path::new("alias.pdf"), Path::new("1.pdf"));
        closed.forget(Path::new("3.pdf"), Path::new("replacement.pdf"));
        assert_eq!(closed.entries.pop_back().unwrap().index, 2);
        assert!(closed.entries.is_empty());
    }

    #[test]
    fn a_named_group_is_restored_and_evicted_as_one_unit() {
        let mut closed = RecentlyClosed::default();
        let group = (0..3).map(|index| ClosedTab {
            group: Some(crate::session::TabGroup {
                name: "Docs".into(),
                ..Default::default()
            }),
            ..tab(index)
        });
        closed.remember(group.clone());
        let reopened = closed.pop_batch();
        assert_eq!(
            reopened.iter().map(|t| t.index).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        closed.remember(group);
        for i in 3..=LIMIT {
            closed.remember(std::iter::once(tab(i)));
        }
        assert!(closed.entries.iter().all(|entry| entry.group.is_none()));
    }
    #[test]
    fn reopening_a_group_reconstructs_the_tab_strip() {
        let mut closed = RecentlyClosed::default();
        let mut strip = vec![1]; // "Close other tabs" kept the second tab.
        closed.remember([tab(0), tab(2), tab(3)].into_iter());
        while let Some(entry) = closed.entries.pop_back() {
            strip.insert(entry.index.min(strip.len()), entry.index);
        }
        assert_eq!(strip, [0, 1, 2, 3]);
    }
}
