use crate::{
    session::{ReadingPosition, same_path},
    ui::{Reader, reference::ReferenceSnapshot},
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

const LIMIT: usize = 20;

#[derive(Clone, Copy, Default)]
pub(in crate::ui) struct ClosedView {
    pub(in crate::ui) position: Option<ReadingPosition>,
    pub(in crate::ui) reference: Option<ReferenceSnapshot>,
    pub(in crate::ui) zen: bool,
}

impl ClosedView {
    pub(in crate::ui) fn capture(reader: &Reader) -> Self {
        reader.reopen_view.unwrap_or_else(|| Self {
            position: reader.current_position(),
            reference: reader.reference_snapshot(),
            zen: reader.zen_mode,
        })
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
    use super::{ClosedTab, ClosedView, LIMIT, RecentlyClosed};
    use crate::preferences::ViewMode;
    use crate::session::ReadingPosition;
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
                position: Some(ReadingPosition {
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
                }),
                zen: true,
                reference: None,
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
            assert_eq!(entry.view.position, tab(i).view.position);
            assert!(entry.view.zen);
        }
        assert!(closed.entries.is_empty());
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
