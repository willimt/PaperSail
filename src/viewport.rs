use crate::reader::{Viewport, Zoom};
use gpui::{Point, Size, point};
use std::ops::Range;

const EDGE: f32 = 22.;
const GAP: f32 = 16.;

// Scroll faster as the drag approaches or passes the viewport edge.
pub(super) fn selection_scroll_step(cursor: Point<f32>, viewport: Size<f32>) -> Point<f32> {
    fn axis(position: f32, extent: f32) -> f32 {
        let band = 32_f32.min(extent / 2.);
        if band <= 0. {
            return 0.;
        }
        let start = (1. - position / band).clamp(0., 1.);
        let end = (1. - (extent - position) / band).clamp(0., 1.);
        22. * (end * end - start * start)
    }
    point(
        axis(cursor.x, viewport.width),
        axis(cursor.y, viewport.height),
    )
}

// Carry sub-percentage input between high-resolution wheel events.
pub(super) fn wheel_percent(base: u16, delta: f32, remainder: &mut f32) -> u16 {
    if (base >= Zoom::MAX_PERCENT && delta > 0.) || (base <= Zoom::MIN_PERCENT && delta < 0.) {
        *remainder = 0.;
        return base;
    }
    let target = (f32::from(base) + *remainder + delta)
        .clamp(f32::from(Zoom::MIN_PERCENT), f32::from(Zoom::MAX_PERCENT));
    let percent = target.round();
    *remainder = target - percent;
    percent as u16
}

pub(super) use crate::preferences::ViewMode;

pub(super) fn step_zoom(base: u16, step: i16) -> Option<Zoom> {
    let mut remainder = 0.;
    let percent = wheel_percent(base, f32::from(step), &mut remainder);
    (percent != base).then_some(Zoom::Percent(percent))
}

/// (first page, nominal number of columns), even on the last incomplete row.
pub(super) fn spread(mode: ViewMode, page: usize) -> (usize, usize) {
    match mode {
        ViewMode::Facing => (page - page % 2, 2),
        ViewMode::Cover if page > 0 => (page - (page - 1) % 2, 2),
        _ => (page, 1),
    }
}

/// Page Up/Down moves to the first page of the neighboring spread.
pub(super) fn adjacent_spread(
    mode: ViewMode,
    page: usize,
    count: usize,
    forward: bool,
) -> Option<usize> {
    if page >= count {
        return None;
    }
    let (first, pages) = spread(mode, page);
    if forward {
        first.checked_add(pages).filter(|&next| next < count)
    } else {
        (first > 0).then(|| first.saturating_sub(pages))
    }
}

/// Fractions removed from the four edges of the rendered, rotated sheet.
/// Page coordinates always refer to the complete page, including these edges.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) struct Margins {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Margins {
    fn width(self) -> f32 {
        1. - self.left - self.right
    }

    fn height(self) -> f32 {
        1. - self.top - self.bottom
    }

    pub fn page_view(
        self,
        size: (f64, f64),
        mut view: Viewport,
        fit_height: Option<f32>,
    ) -> Viewport {
        // Render the whole page at the resolution needed for the visible part.
        view.available_width /= self.width();
        if let Some(height) = fit_height {
            view.available_width = view
                .available_width
                .min(height / self.height() * (size.0 / size.1) as f32);
        }
        view
    }
}

#[derive(Clone, Copy)]
pub(super) struct Sheet {
    pub row_width: f32,
    pub row_height: f32,
    pub row_top: f32,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub margins: Margins,
}

impl Sheet {
    fn new(
        size: (f64, f64),
        view: Viewport,
        fit_height: Option<f32>,
        top: f32,
        margins: Margins,
    ) -> Self {
        let view = margins.page_view(size, view, fit_height);
        let (width, height) = view.display_size(size);
        Self {
            row_width: width * margins.width(),
            row_height: height * margins.height(),
            row_top: top,
            left: 0.,
            top: top - height * margins.top,
            width,
            height,
            margins,
        }
    }

    pub fn visible_width(self) -> f32 {
        self.width * self.margins.width()
    }

    pub fn visible_height(self) -> f32 {
        self.height * self.margins.height()
    }

    pub fn inset_x(self) -> f32 {
        self.margins.left * self.width
    }

    pub fn inset_y(self) -> f32 {
        self.margins.top * self.height
    }

    fn move_to(&mut self, top: f32) {
        self.row_top = top;
        self.top = top - self.inset_y();
    }

    pub fn clamp_point(self, x: f32, y: f32) -> [f32; 2] {
        [
            x.clamp(self.margins.left, 1. - self.margins.right),
            y.clamp(self.margins.top, 1. - self.margins.bottom),
        ]
    }

    // Saved positions refer to the original page, so that applying margins
    // asynchronously does not change the line the user is reading.
    fn anchor_span(self) -> f32 {
        self.row_height + self.height * (self.margins.top + self.margins.bottom) + GAP
    }

    pub fn anchor_y(self, scroll_y: f32) -> f32 {
        // When the first visible edge is aligned at the top, keep it there
        // across crop toggles instead of scrolling past a restored margin.
        if (scroll_y + EDGE - self.row_top).abs() < 0.001 {
            return 0.;
        }
        ((scroll_y + EDGE - self.top) / self.anchor_span()).clamp(0., 1.)
    }

    pub fn page_offset(self) -> f32 {
        self.top - EDGE
    }

    pub fn scroll_to_page_y(self, y: f32) -> f32 {
        self.page_offset() + (y.clamp(self.margins.top, 1. - self.margins.bottom) * self.height)
    }

    fn max_pan(self, viewport_width: f32) -> f32 {
        (self.row_width + 2. * EDGE - viewport_width).max(0.)
    }

    // Narrow sheets stop panning at their own right edge in a mixed-width document.
    pub fn screen_left(self, viewport_width: f32, pan: f32) -> f32 {
        self.left - self.inset_x() + ((viewport_width - self.row_width) / 2.).max(EDGE)
            - pan.clamp(0., self.max_pan(viewport_width))
    }

    // The left-hand reading line can land in a different column after reflow.
    pub fn reading_x(self, width: f32, pan: f32) -> f32 {
        ((EDGE - self.screen_left(width, pan)) / self.width).clamp(0., 1.)
    }

    pub fn pan_for_reading_x(self, width: f32, fraction: f32) -> f32 {
        self.screen_left(width, 0.) - EDGE + fraction * self.width
    }
}

pub(super) struct WheelAnchor {
    pub page: usize,
    cursor: Point<f32>,
    page_fraction: Point<f32>,
}

#[derive(Default)]
pub(super) struct Layout {
    pub mode: ViewMode,
    pub single: usize,
    pub sheets: Vec<Sheet>,
    pub height: f32,
    pub width: f32,
}

impl Layout {
    #[cfg(test)]
    pub fn new(sizes: &[(f64, f64)], view: Viewport, viewport_width: f32) -> Self {
        Self::for_mode(sizes, view, viewport_width, ViewMode::Continuous, 0)
    }
    #[cfg(test)]
    pub fn for_mode(
        sizes: &[(f64, f64)],
        view: Viewport,
        viewport_width: f32,
        mode: ViewMode,
        single: usize,
    ) -> Self {
        Self::build(sizes, view, viewport_width, mode, single, None, |_| {
            Margins::default()
        })
    }

    pub(super) fn build(
        sizes: &[(f64, f64)],
        view: Viewport,
        viewport_width: f32,
        mode: ViewMode,
        single: usize,
        fit_height: Option<f32>,
        margins: impl Fn(usize) -> Margins,
    ) -> Self {
        let mut top = EDGE;
        let mut width = viewport_width;
        let mut sheets: Vec<_> = sizes
            .iter()
            .enumerate()
            .map(|(index, size)| {
                let sheet = Sheet::new(*size, view, fit_height, top, margins(index));
                top += sheet.row_height + GAP;
                width = width.max(sheet.row_width + 2. * EDGE);
                sheet
            })
            .collect();
        if matches!(mode, ViewMode::Facing | ViewMode::Cover) {
            top = EDGE;
            let mut start = 0;
            while start < sheets.len() {
                let n = if mode == ViewMode::Cover && start == 0 {
                    1
                } else {
                    2.min(sheets.len() - start)
                };
                let group = &mut sheets[start..start + n];
                let group_width =
                    group.iter().map(|s| s.visible_width()).sum::<f32>() + GAP * (n - 1) as f32;
                let group_height = group.iter().map(|s| s.visible_height()).fold(0., f32::max);
                let mut left = 0.;
                for s in group {
                    s.move_to(top);
                    s.left = left;
                    s.row_width = group_width;
                    s.row_height = group_height;
                    left += s.visible_width() + GAP;
                }
                width = width.max(group_width + EDGE * 2.);
                top += group_height + GAP;
                start += n;
            }
        } else if mode == ViewMode::Single && !sheets.is_empty() {
            for s in &mut sheets {
                s.move_to(EDGE);
            }
            top = EDGE + sheets[single].row_height + GAP;
            width = viewport_width.max(sheets[single].row_width + EDGE * 2.);
        }
        Self {
            sheets,
            mode,
            single,
            height: top - GAP + EDGE,
            width,
        }
    }

    pub fn select_single(&mut self, index: usize, viewport_width: f32) {
        let sheet = self.sheets[index];
        self.single = index;
        self.width = viewport_width.max(sheet.row_width + 2. * EDGE);
        self.height = sheet.row_height + 2. * EDGE;
    }

    pub fn visible(&self, y: f32, height: f32) -> Range<usize> {
        if self.mode == ViewMode::Single {
            return self.single..self.single + 1;
        }
        let first = self
            .sheets
            .partition_point(|p| p.row_top + p.row_height <= y);
        let end = self.sheets.partition_point(|p| p.row_top < y + height);
        first..end.max(first)
    }
    pub fn measure_single(
        &mut self,
        index: usize,
        size: (f64, f64),
        view: Viewport,
        fit_height: Option<f32>,
        width: f32,
    ) {
        self.sheets[index] = Sheet::new(size, view, fit_height, EDGE, self.sheets[index].margins);
        if index == self.single {
            self.select_single(index, width);
        }
    }

    /// The selected sheet can change the scroll range in single-page mode.
    pub(super) fn destination_extent(&self, sheet: Sheet, viewport_width: f32) -> f32 {
        if self.mode == ViewMode::Single {
            sheet.max_pan(viewport_width)
        } else {
            (self.width - viewport_width).max(0.)
        }
    }

    /// A saved pan is relative to the scroll extent after switching to the destination.
    pub fn destination_x(&self, sheet: Sheet, viewport_width: f32, pan: f32) -> f32 {
        let scroll_extent = self.destination_extent(sheet, viewport_width);
        if scroll_extent > 0. {
            pan.clamp(0., sheet.max_pan(viewport_width)) / scroll_extent
        } else {
            0.
        }
    }

    /// The anchor must start on paper. A moving endpoint snaps to the nearer
    /// sheet in a gutter and can reach the first/last page from outside it.
    pub fn selection_point(
        &self,
        cursor: Point<f32>,
        pan: Point<f32>,
        width: f32,
        clamp_to_sheet: bool,
    ) -> Option<(usize, f32, f32)> {
        let y = cursor.y + pan.y;
        let index = if self.mode == ViewMode::Single {
            self.single
        } else {
            let last = self.sheets.len().checked_sub(1)?;
            let row = self
                .sheets
                .partition_point(|s| s.row_top + s.row_height + GAP / 2. < y);
            // Below the last spread, both sheets are still possible drag endpoints.
            let first = if row > last && self.sheets[last].left > 0. {
                last - 1
            } else {
                row.min(last)
            };
            if self.sheets.get(first + 1).is_some_and(|s| {
                s.row_top == self.sheets[first].row_top
                    && cursor.x >= s.screen_left(width, pan.x) + s.inset_x() - GAP / 2.
            }) {
                first + 1
            } else {
                first
            }
        };
        let sheet = self.sheets.get(index)?;
        let x = (cursor.x - sheet.screen_left(width, pan.x)) / sheet.width;
        let y = (y - sheet.top) / sheet.height;
        let clamped = sheet.clamp_point(x, y);
        if !clamp_to_sheet && clamped != [x, y] {
            return None;
        }
        Some((index, clamped[0], clamped[1]))
    }

    pub fn wheel_anchor(&self, cursor: Point<f32>, pan: Point<f32>, width: f32) -> WheelAnchor {
        let y = cursor.y + pan.y;
        let page = self
            .selection_point(cursor, pan, width, true)
            .expect("wheel on loaded page")
            .0;
        let sheet = self.sheets[page];
        WheelAnchor {
            page,
            cursor,
            page_fraction: point(
                (cursor.x - sheet.screen_left(width, pan.x)) / sheet.width,
                (y - sheet.top) / sheet.height,
            ),
        }
    }

    pub fn pan_for_anchor(&self, anchor: &WheelAnchor, viewport: Size<f32>) -> Point<f32> {
        let sheet = self.sheets[anchor.page];
        let x = sheet.screen_left(viewport.width, 0.) + anchor.page_fraction.x * sheet.width;
        let y = sheet.top + anchor.page_fraction.y * sheet.height;
        point(
            (x - anchor.cursor.x).clamp(0., sheet.max_pan(viewport.width)),
            (y - anchor.cursor.y).clamp(0., (self.height - viewport.height).max(0.)),
        )
    }

    // Use a reading line one margin below the viewport edge. Counting the gap
    // with its preceding sheet also round-trips positions between two pages.
    pub fn anchor(&self, y: f32) -> (usize, f32) {
        let line = y + EDGE;
        let mut i = self
            .sheets
            .partition_point(|p| p.row_top <= line)
            .saturating_sub(1);
        if self.mode == ViewMode::Single {
            i = self.single;
        } else if self.sheets[i].left > 0. {
            i -= 1;
        }
        (i, self.sheets[i].anchor_y(y))
    }

    pub fn offset(&self, i: usize, fraction: f32) -> f32 {
        let sheet = self.sheets[i.min(self.sheets.len() - 1)];
        sheet.row_top - EDGE
            + (fraction * sheet.anchor_span() - sheet.inset_y()).clamp(0., sheet.row_height + GAP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    #[test]
    fn page_keys_turn_one_spread_from_either_sheet() {
        use ViewMode::*;
        assert_eq!(adjacent_spread(Single, 2, 5, true), Some(3));
        assert_eq!(adjacent_spread(Continuous, 2, 5, false), Some(1));
        for page in [0, 1] {
            assert_eq!(adjacent_spread(Facing, page, 3, true), Some(2));
            assert_eq!(adjacent_spread(Facing, page, 3, false), None);
        }
        assert_eq!(adjacent_spread(Facing, 2, 3, true), None);
        assert_eq!(adjacent_spread(Cover, 0, 5, true), Some(1));
        for page in [1, 2] {
            assert_eq!(adjacent_spread(Cover, page, 5, false), Some(0));
            assert_eq!(adjacent_spread(Cover, page, 5, true), Some(3));
        }
        assert_eq!(adjacent_spread(Cover, 4, 5, true), None);
        assert_eq!(adjacent_spread(Cover, 3, 4, false), Some(1));
        assert_eq!(adjacent_spread(Cover, 0, 1, true), None);
    }

    #[test]
    fn switching_to_a_wide_spread_keeps_the_reading_line_on_the_right_page() {
        let view = Viewport {
            zoom: Zoom::Percent(100),
            available_width: 640.,
            scale: 1.,
        };
        let sizes = [(600., 800.); 2];
        let single = Layout::for_mode(&sizes, view, 640., ViewMode::Single, 1);
        let facing = Layout::for_mode(&sizes, view, 640., ViewMode::Facing, 1);
        let x = single.sheets[1].reading_x(640., 96.);
        let right = facing.sheets[1];
        let fraction = facing.destination_x(right, 640., right.pan_for_reading_x(640., x));
        let pan = fraction * (facing.width - 640.);
        assert!((right.reading_x(640., pan) - x).abs() < 0.0001);
        assert!(right.screen_left(640., pan) < EDGE);
    }

    fn layout(zoom: Zoom) -> Layout {
        Layout::new(
            &[(300., 400.), (550., 280.), (480., 720.)],
            Viewport {
                zoom,
                available_width: 660.,
                scale: 2.,
            },
            720.,
        )
    }

    #[test]
    fn facing_spreads_handle_different_heights_and_single_cover() {
        let sizes = [(300., 400.), (200., 250.), (220., 350.)];
        let view = Viewport {
            zoom: Zoom::Percent(75),
            available_width: 700.,
            scale: 1.,
        };
        let l = Layout::for_mode(&sizes, view, 800., ViewMode::Facing, 0);
        assert_eq!(l.visible(250., 20.), 0..2);
        let right = l.sheets[1];
        let cursor = point(right.screen_left(800., 0.) + 30., right.top + 30.);
        assert_eq!(
            l.selection_point(cursor, point(0., 0.), 800., false)
                .unwrap()
                .0,
            1
        );
        assert_eq!(l.wheel_anchor(cursor, point(0., 0.), 800.).page, 1);
        let cover = Layout::for_mode(&sizes, view, 800., ViewMode::Cover, 0);
        assert_eq!(cover.visible(22., 80.), 0..1);
        assert_eq!(cover.visible(cover.sheets[1].top, 110.), 1..3);
        for page in [1, 2] {
            let sheet = cover.sheets[page];
            let below = point(
                sheet.screen_left(800., 0.) + sheet.width / 2.,
                cover.height + 30.,
            );
            assert_eq!(
                cover.selection_point(below, point(0., 0.), 800., true),
                Some((page, 0.5, 1.))
            );
            assert!(
                cover
                    .selection_point(below, point(0., 0.), 800., false)
                    .is_none()
            );
        }
        let one = Layout::for_mode(&sizes, view, 800., ViewMode::Single, 2);
        assert_eq!(one.visible(0., 800.), 2..3);
        assert_eq!(one.anchor(0.).0, 2);
    }

    #[test]
    fn adjacent_sheets_share_a_viewport_at_a_page_break() {
        let pages = layout(Zoom::Percent(100));
        let second = pages.sheets[1];
        assert_eq!(pages.visible(second.top - 50., 120.), 0..2);
        assert_eq!(pages.visible(second.top, 100.), 1..2);
        assert_eq!(pages.visible(pages.height + 1., 100.), 3..3);
    }

    #[test]
    fn single_page_horizontal_destinations_use_the_new_pages_scroll_extent() {
        let sizes = [(240., 500.), (2000., 500.)];
        let width = 1080.;
        let view = Viewport {
            available_width: width,
            zoom: Zoom::Percent(100),
            scale: 1.,
        };
        let before = Layout::for_mode(&sizes, view, width, ViewMode::Single, 0);
        let after = Layout::for_mode(&sizes, view, width, ViewMode::Single, 1);
        let sheet = before.sheets[1];
        let desired = sheet.screen_left(width, 0.) + 0.925 * sheet.width - width / 4.;
        let fraction = before.destination_x(sheet, width, desired);
        let on_screen =
            sheet.screen_left(width, fraction * (after.width - width)) + sheet.width * 0.925;
        assert!((0. ..width).contains(&on_screen));
        assert_eq!(after.destination_x(before.sheets[0], width, desired), 0.);
    }

    #[test]
    fn single_fit_page_changes_bounds_without_reallocating_mixed_page_geometry() {
        let sizes = [(200., 800.), (800., 200.), (500., 500.)];
        let view = Viewport {
            zoom: Zoom::FitWidth {
                previous_percent: 100,
            },
            available_width: 600.,
            scale: 1.,
        };
        let mut layout = Layout::build(&sizes, view, 644., ViewMode::Single, 0, Some(400.), |_| {
            Margins::default()
        });
        let geometry = layout.sheets.as_ptr();
        assert_eq!(layout.sheets[0].height, 400.);
        assert_eq!(layout.sheets[1].width, 600.);
        layout.select_single(1, 644.);
        assert_eq!(layout.visible(0., 444.), 1..2);
        assert_eq!(layout.height, 150. + 2. * EDGE);
        assert_eq!(layout.sheets.as_ptr(), geometry);
    }

    #[test]
    fn selection_respects_mixed_widths_and_snaps_only_the_drag_endpoint() {
        let pages = layout(Zoom::Percent(150));
        let pan = point(150., 100.);
        let cursor = point(210., pages.sheets[1].top - pan.y + 12.);
        let (index, x, y) = pages.selection_point(cursor, pan, 720., false).unwrap();
        assert_eq!(index, 1);
        let sheet = pages.sheets[1];
        assert!((sheet.screen_left(720., pan.x) + x * sheet.width - cursor.x).abs() < 0.01);
        assert!((sheet.top + y * sheet.height - pan.y - cursor.y).abs() < 0.01);
        let gap = point(220., cursor.y - 15.);
        assert!(pages.selection_point(gap, pan, 720., false).is_none());
        assert_eq!(pages.selection_point(gap, pan, 720., true).unwrap().0, 1);
        assert_eq!(
            pages.selection_point(point(900., pages.height + 30.), pan, 720., true),
            Some((2, 1., 1.))
        );
        assert_eq!(
            selection_scroll_step(point(-8., 190.), size(720., 500.)),
            point(-22., 0.)
        );
        assert_eq!(
            selection_scroll_step(point(155., 492.), size(720., 500.)).y,
            12.375
        );
    }

    #[test]
    fn wheel_zoom_keeps_the_point_on_the_page_under_the_cursor() {
        let before = layout(Zoom::Percent(140));
        let after = layout(Zoom::Percent(190));
        let viewport = size(720., 450.);
        let cursor = point(395., 146.);
        let pan = point(92., before.sheets[1].top + 50.);
        let anchor = before.wheel_anchor(cursor, pan, viewport.width);
        let moved = after.pan_for_anchor(&anchor, viewport);
        let check = after.wheel_anchor(cursor, moved, viewport.width);
        assert_eq!(check.page, 1);
        assert!((check.page_fraction.x - anchor.page_fraction.x).abs() < 0.0001);
        assert!((check.page_fraction.y - anchor.page_fraction.y).abs() < 0.0001);
        assert_eq!(before.sheets[0].screen_left(viewport.width, pan.x), 80.);
    }

    #[test]
    fn fine_wheel_events_accumulate_and_reverse_at_the_limits() {
        let mut percent = 100;
        let mut remainder = 0.;
        for _ in 0..20 {
            percent = wheel_percent(percent, 0.125, &mut remainder);
        }
        assert_eq!(percent, 103);
        assert_eq!(wheel_percent(399, 10., &mut remainder), 400);
        assert_eq!(wheel_percent(400, 3., &mut remainder), 400);
        assert_eq!(wheel_percent(400, -1., &mut remainder), 399);
        assert_eq!(wheel_percent(25, -3., &mut remainder), 25);
        assert_eq!(step_zoom(17, -25), None);
        assert_eq!(step_zoom(17, 25), Some(Zoom::Percent(42)));
        assert_eq!(step_zoom(460, 25), None);
        assert_eq!(step_zoom(460, -25), Some(Zoom::Percent(400)));
    }

    #[test]
    fn reading_anchor_round_trips_inside_pages_and_gaps_after_relayout() {
        let original = layout(Zoom::Percent(100));
        let resized = layout(Zoom::Percent(100).toggle_fit_width());
        for i in 0..original.sheets.len() {
            for fraction in [0., 0.21, 0.74, 0.995] {
                let y = original.offset(i, fraction);
                let (page, saved) = original.anchor(y);
                assert_eq!(page, i);
                assert!((saved - fraction).abs() < 0.0001);
                let (new_page, new_fraction) = resized.anchor(resized.offset(page, saved));
                assert_eq!(new_page, i);
                assert!((new_fraction - saved).abs() < 0.0001);
            }
        }
        assert_eq!(resized.offset(usize::MAX, 0.), resized.offset(2, 0.));
    }

    fn cropped(index: usize) -> Margins {
        if index.is_multiple_of(2) {
            Margins {
                left: 0.2,
                right: 0.1,
                top: 0.1,
                bottom: 0.2,
            }
        } else {
            Margins {
                left: 0.05,
                right: 0.15,
                top: 0.2,
                bottom: 0.15,
            }
        }
    }

    fn fit_content(width: f32) -> Viewport {
        Viewport {
            available_width: width,
            zoom: Zoom::FitWidth {
                previous_percent: 100,
            },
            scale: 1.25,
        }
    }

    #[test]
    fn auto_crop_fits_content_and_uses_full_page_coordinates_for_hits_and_snapshots() {
        let sizes = [(400., 600.); 3];
        let view = fit_content(560.);
        let layout = Layout::build(&sizes, view, 604., ViewMode::Continuous, 0, None, cropped);
        let sheet = layout.sheets[0];
        assert_eq!(sheet.width, 800.);
        assert_eq!(sheet.height, 1200.);
        assert_eq!(sheet.visible_width(), 560.);
        assert_eq!(sheet.visible_height(), 840.);
        assert_eq!(sheet.row_top, EDGE);
        assert_eq!(sheet.screen_left(604., 0.), EDGE - 160.);
        assert_eq!(layout.sheets[1].row_top, EDGE + 840. + GAP);
        assert_eq!(
            sheet
                .margins
                .page_view(sizes[0], view, None)
                .device_size(sizes[0]),
            (1000, 1500)
        );
        let hit = |x, y, clamp| layout.selection_point(point(x, y), point(0., 0.), 604., clamp);
        assert_eq!(hit(EDGE - 1., 60., false), None);
        assert_eq!(hit(63., EDGE - 1., false), None);
        assert_eq!(hit(EDGE + 561., EDGE, false), None);
        assert_eq!(hit(EDGE + 240., EDGE + 480., false), Some((0, 0.5, 0.5)));
        assert_eq!(hit(0., 0., true), Some((0, 0.2, 0.1)));
        assert_eq!(hit(610., EDGE + 841., true), Some((0, 0.9, 0.8)));
        assert_eq!(sheet.scroll_to_page_y(0.), 0.);
        assert_eq!(sheet.scroll_to_page_y(0.5), 480.);
        assert_eq!(
            layout.visible(sheet.row_top + sheet.row_height, GAP - 1.),
            1..1
        );
    }

    #[test]
    fn auto_crop_shares_gutters_in_mixed_facing_spreads_and_preserves_active_sheet() {
        let sizes = [(400., 600.), (640., 440.), (200., 300.)];
        let view = fit_content(420.);
        for mode in [ViewMode::Facing, ViewMode::Cover] {
            let layout = Layout::build(&sizes, view, 900., mode, 0, None, cropped);
            let first = usize::from(mode == ViewMode::Cover);
            let (a, b) = (layout.sheets[first], layout.sheets[first + 1]);
            assert_eq!(a.row_top, b.row_top);
            assert_ne!(a.top, b.top);
            assert_eq!(layout.visible(a.row_top, 1.), first..first + 2);
            let left = a.screen_left(900., 0.) + a.inset_x();
            let right = b.screen_left(900., 0.) + b.inset_x();
            assert!((right - left - a.visible_width() - GAP).abs() < 0.001);
            let hit = |x, clamp| {
                layout.selection_point(point(x, b.row_top + 18.), point(0., 0.), 900., clamp)
            };
            assert!(hit(right - 2., false).is_none());
            assert_eq!(hit(right - 2., true).unwrap().0, first + 1);
            assert_eq!(hit(right - 12., true).unwrap().0, first);
            assert_eq!(hit(right + 1., false).unwrap().0, first + 1);
            let y = b.row_top + 27.;
            assert!((layout.offset(first + 1, b.anchor_y(y)) - y).abs() < 0.001);
        }
    }

    #[test]
    fn auto_crop_keeps_reading_lines_and_manual_zoom_anchors_on_the_original_page() {
        let sizes = [(400., 600.); 3];
        let layout = |zoom, trim| {
            Layout::build(
                &sizes,
                Viewport {
                    zoom,
                    ..fit_content(560.)
                },
                604.,
                ViewMode::Continuous,
                0,
                None,
                |i| if trim { cropped(i) } else { Margins::default() },
            )
        };
        let original = layout(Zoom::Percent(200), false);
        let trimmed = layout(Zoom::Percent(200), true);
        let enlarged = layout(Zoom::Percent(275), true);
        for i in 0..sizes.len() {
            assert_eq!(trimmed.anchor(trimmed.offset(i, 0.)), (i, 0.));
            for fraction in [0.25, 0.5, 0.7] {
                let y = original.offset(i, fraction);
                let (page, old) = original.anchor(y);
                let y = trimmed.offset(page, old);
                let (page, restored) = trimmed.anchor(y);
                assert_eq!(page, i);
                assert!((restored - fraction).abs() < 0.0001);
            }
            let viewport = size(604., 415.);
            let cursor = point(255., 135.);
            let anchor =
                trimmed.wheel_anchor(cursor, point(85., trimmed.offset(i, 0.35)), viewport.width);
            let pan = enlarged.pan_for_anchor(&anchor, viewport);
            let check = enlarged.wheel_anchor(cursor, pan, viewport.width);
            assert_eq!((anchor.page, check.page), (i, i));
            assert!((anchor.page_fraction.x - check.page_fraction.x).abs() < 0.0001);
            assert!((anchor.page_fraction.y - check.page_fraction.y).abs() < 0.0001);
        }
    }

    #[test]
    fn auto_crop_single_fit_page_retains_margins_after_lazy_size_measurement() {
        let view = fit_content(500.);
        let sizes = [(400., 900.), (120., 240.)];
        let mut layout =
            Layout::build(&sizes, view, 544., ViewMode::Single, 1, Some(410.), cropped);
        assert!((layout.height - (410. + 2. * EDGE)).abs() < 0.001);
        layout.measure_single(1, (900., 450.), view, Some(410.), 544.);
        assert_eq!(layout.sheets[1].margins, cropped(1));
        assert!((layout.sheets[1].visible_width() - 500.).abs() < 0.001);
        assert_eq!(layout.height, layout.sheets[1].visible_height() + 2. * EDGE);
        assert_eq!(layout.visible(0., 455.), 1..2);
    }
}
