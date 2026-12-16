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
}

#[derive(Default)]
pub(super) struct RecentlyClosed {
    pub(super) entries: VecDeque<ClosedTab>,
}

impl RecentlyClosed {
    pub(super) fn forget(&mut self, path: &Path, identity: &Path) {
        self.entries
            .retain(|tab| !same_path(&tab.identity, identity) && !same_path(&tab.path, path));
    }

    pub(super) fn remember(&mut self, tabs: impl DoubleEndedIterator<Item = ClosedTab>) {
        // Restore groups from left to right, so each tab can go back into its original slot.
        for tab in tabs.rev() {
            if self.entries.len() == LIMIT {
                self.entries.pop_front();
            }
            self.entries.push_back(tab);
        }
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
