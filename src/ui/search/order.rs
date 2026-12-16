use super::{SearchHit, SearchRect};
use std::ops::Range;

pub(super) fn initial_hit(
    hits: &[(usize, SearchHit)],
    page: usize,
    viewport_top: f32,
    selection: Option<SearchRect>,
) -> usize {
    let mut matches = hits.iter().take_while(|(p, _)| *p == page);
    if let Some(rect) = selection
        && let Some(index) = matches.clone().position(|(_, hit)| {
            hit.rects.iter().any(|r| {
                r.top < rect.bottom
                    && r.bottom > rect.top
                    && r.left < rect.right
                    && r.right > rect.left
            })
        })
    {
        return index;
    }
    matches
        .position(|(_, hit)| hit.rects.first().is_some_and(|r| r.bottom > viewport_top))
        .unwrap_or(0)
}

/// Delay wraparound until the actual end of the results has been reached.
pub(super) fn adjacent_hit(
    selected: usize,
    count: usize,
    running: bool,
    backwards: bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let next = if backwards {
        selected.checked_sub(1).unwrap_or(count - 1)
    } else {
        (selected + 1) % count
    };
    let wraps = if backwards {
        next >= selected
    } else {
        next <= selected
    };
    (!running || !wraps).then_some(next)
}

/// Start where the reader is and wrap once. Keep the underlying hit indices
/// stable for open reference menus, even after the list returns to page order.
#[derive(Default)]
pub(super) struct SearchOrder {
    first_page: usize,
    first_row: usize,
}

impl SearchOrder {
    pub(super) fn starting_at(page: usize) -> Self {
        Self {
            first_page: page,
            first_row: 0,
        }
    }

    pub(super) fn batch(&self, scanned: usize, pages: usize) -> Range<usize> {
        const BATCH_PAGES: usize = 16;
        let remaining = pages - self.first_page;
        let (start, end) = if scanned < remaining {
            (self.first_page + scanned, pages)
        } else {
            (scanned - remaining, self.first_page)
        };
        start..end.min(start + BATCH_PAGES)
    }

    pub(super) fn page_hits<T>(&self, hits: &[(usize, T)], page: usize) -> Range<usize> {
        // Within each half the pages are increasing, including partial scans.
        let key = |p| (p < self.first_page, p);
        let start = hits.partition_point(|(p, _)| key(*p) < key(page));
        let count = hits[start..].partition_point(|(p, _)| *p == page);
        start..start + count
    }

    pub(super) fn finish<T>(&mut self, hits: &[(usize, T)]) -> bool {
        // Insert the preceding pages above existing rows only once, so newly
        // arriving hits cannot move the list under the user's pointer.
        let split = hits.partition_point(|(page, _)| *page >= self.first_page);
        self.first_row = if split == hits.len() { 0 } else { split };
        self.first_row != 0
    }

    pub(super) fn index(&self, row: usize, count: usize) -> usize {
        (row + self.first_row) % count
    }

    pub(super) fn row(&self, index: usize, count: usize) -> usize {
        (index + count - self.first_row) % count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_the_selected_occurrence_then_the_current_reading_line() {
        let hit = |page, left, top| {
            (
                page,
                SearchHit {
                    rects: vec![SearchRect {
                        top,
                        left,
                        right: left + 0.1,
                        bottom: top + 0.02,
                    }],
                    excerpt: "词".to_owned(),
                    highlight: 0.."词".len(),
                },
            )
        };
        let hits = [
            hit(2, 0.1, 0.1),
            hit(2, 0.1, 0.6),
            hit(2, 0.4, 0.6),
            hit(3, 0.2, 0.9),
        ];
        assert_eq!(initial_hit(&hits, 2, 0.0, Some(hits[2].1.rects[0])), 2);
        assert_eq!(initial_hit(&hits, 2, 0.4, None), 1);
        assert_eq!(initial_hit(&hits, 2, 0.8, None), 0);
    }

    #[test]
    fn defer_result_wrap_while_scanning() {
        assert_eq!(adjacent_hit(0, 0, true, false), None);
        assert_eq!(adjacent_hit(0, 1, true, false), None);
        assert_eq!(adjacent_hit(0, 2, true, false), Some(1));
        assert_eq!(adjacent_hit(0, 2, true, true), None);
        assert_eq!(adjacent_hit(0, 4, false, true), Some(3));
        assert_eq!(adjacent_hit(3, 4, false, false), Some(0));
    }

    #[test]
    fn batches_wrap_once_even_when_a_hit_ends_a_batch_early() {
        for pages in [1, 2, 16, 17, 500] {
            for start in 0..pages {
                let order = SearchOrder::starting_at(start);
                let mut seen = Vec::new();
                while seen.len() < pages {
                    let batch = order.batch(seen.len(), pages);
                    assert!((1..=16).contains(&batch.len()));
                    seen.extend(batch.take(5));
                }
                assert!(seen.into_iter().eq((start..pages).chain(0..start)));
                assert!(order.batch(pages, pages).is_empty());
            }
        }
    }

    #[test]
    fn rows_return_to_page_order_without_changing_reference_targets() {
        let hits = [(6, ()), (6, ()), (9, ()), (1, ()), (4, ()), (4, ())];
        let mut order = SearchOrder::starting_at(6);
        assert_eq!(order.page_hits(&hits, 6), 0..2);
        assert_eq!(order.page_hits(&hits, 1), 3..4);
        assert_eq!(order.page_hits(&hits, 4), 4..6);
        assert!(order.page_hits(&hits, 3).is_empty());
        assert_eq!(order.row(0, hits.len()), 0);
        order.finish(&hits);
        assert_eq!(order.row(0, hits.len()), 3);
        let rows = (0..hits.len()).map(|row| {
            let index = order.index(row, hits.len());
            assert_eq!(order.row(index, hits.len()), row);
            hits[index].0
        });
        assert!(rows.eq([1, 4, 4, 6, 6, 9]));
    }
}
