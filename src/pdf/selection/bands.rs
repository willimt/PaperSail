use super::{Api, PageBounds, SearchRect};
use crate::pdf::Raw;

pub(super) struct Run {
    bounds: PageBounds,
    pub ink: SearchRect,
    font_box: Option<PageBounds>,
    vertical: bool,
}

impl Run {
    pub fn new(bounds: PageBounds, ink: SearchRect) -> Self {
        Self {
            bounds,
            ink,
            font_box: None,
            vertical: false,
        }
    }

    pub fn contains_glyph(&self, [l, r, b, t]: [f64; 4]) -> bool {
        let (x, y) = (((l + r) * 0.5) as f32, ((b + t) * 0.5) as f32);
        let bounds = self.bounds;
        (bounds.left..=bounds.right).contains(&x) && (bounds.bottom..=bounds.top).contains(&y)
    }

    pub fn sample_font(&mut self, api: &Api, text: Raw, index: i32) {
        let angle = unsafe { (api.FPDFText_GetCharAngle)(text, index) };
        self.vertical = angle >= 0.0 && angle.sin().abs() > angle.cos().abs();
        let mut font = PageBounds::default();
        if unsafe { (api.FPDFText_GetLooseCharBox)(text, index, &mut font) } != 0
            && [font.left, font.right, font.top, font.bottom]
                .iter()
                .all(|v| v.is_finite())
            && font.right > font.left
            && font.top > font.bottom
        {
            self.font_box = Some(font);
        }
    }

    pub fn padded_bounds<'a>(&self, neighbors: impl Iterator<Item = &'a Run>) -> PageBounds {
        let ink = self.bounds;
        let font = self.font_box.unwrap_or(ink);
        let (start, end, font_start, font_end) = if self.vertical {
            (ink.left, ink.right, font.left, font.right)
        } else {
            (ink.bottom, ink.top, font.bottom, font.top)
        };
        // Work in PDF points before applying the page rotation and zoom.
        // Use the font's line box for short letters and punctuation, while
        // bounding the influence of fonts with unusually tall reported metrics.
        let thickness = end - start;
        let breathing_room = (thickness * 0.13).clamp(0.35, 2.5);
        let limit = ((font_end - font_start) * 0.65).clamp(breathing_room, 7.0);
        let below = (start - font_start).clamp(breathing_room, limit);
        let above = (font_end - end).clamp(breathing_room, limit);
        let cap = ((end - start + below + above) * 0.055).clamp(0.2, 1.1);
        let (left, right, bottom, top) = if self.vertical {
            (below, above, cap, cap)
        } else {
            (cap, cap, below, above)
        };
        let mut band = PageBounds {
            left: ink.left - left,
            right: ink.right + right,
            bottom: ink.bottom - bottom,
            top: ink.top + top,
        };
        // Share the available gap with the adjacent run so two translucent
        // bands cannot form a dark seam between words or tightly spaced lines.
        for other in neighbors.map(|r| r.bounds) {
            if ink.bottom < other.top && other.bottom < ink.top {
                if other.left >= ink.right {
                    band.right = band.right.min(ink.right + (other.left - ink.right) * 0.4);
                } else if other.right <= ink.left {
                    band.left = band.left.max(ink.left - (ink.left - other.right) * 0.4);
                }
            }
            if ink.left < other.right && other.left < ink.right {
                if other.bottom >= ink.top {
                    band.top = band.top.min(ink.top + (other.bottom - ink.top) * 0.4);
                } else if other.top <= ink.bottom {
                    band.bottom = band.bottom.max(ink.bottom - (ink.bottom - other.top) * 0.4);
                }
            }
        }
        band
    }
}

pub(super) fn unify_line_bands(
    runs: &[Run],
    canceled: &impl Fn() -> bool,
) -> Result<Vec<PageBounds>, String> {
    let mut bands: Vec<PageBounds> = runs
        .iter()
        .enumerate()
        .map(|(i, run)| {
            let neighbors = i
                .checked_sub(1)
                .and_then(|n| runs.get(n))
                .into_iter()
                .chain(runs.get(i + 1));
            run.padded_bounds(neighbors)
        })
        .collect();
    if runs.len() < 2 {
        return Ok(bands);
    }

    fn same_line(runs: &[Run], bands: &[PageBounds], i: usize, j: usize) -> bool {
        let a = &runs[i];
        let b = &runs[j];
        if a.vertical != b.vertical {
            return false;
        }
        let ba = bands[i];
        let bb = bands[j];
        if a.vertical {
            let wa = ba.right - ba.left;
            let wb = bb.right - bb.left;
            let line_w = wa.max(wb);
            let overlap = ba.right.min(bb.right) - ba.left.max(bb.left);
            if overlap < wa.min(wb) * 0.4 {
                return false;
            }
            let gap_tb = a.bounds.bottom - b.bounds.top;
            let gap_bt = b.bounds.bottom - a.bounds.top;
            let gap = if gap_tb >= -line_w * 0.35 && gap_tb <= line_w * 1.6 {
                gap_tb
            } else {
                gap_bt
            };
            gap >= -line_w * 0.35 && gap <= line_w * 1.6
        } else {
            let ha = ba.top - ba.bottom;
            let hb = bb.top - bb.bottom;
            let line_h = ha.max(hb);
            let overlap = ba.top.min(bb.top) - ba.bottom.max(bb.bottom);
            if overlap < ha.min(hb) * 0.4 {
                return false;
            }
            let gap_lr = b.bounds.left - a.bounds.right;
            let gap_rl = a.bounds.left - b.bounds.right;
            let gap = if gap_lr >= -line_h * 0.35 && gap_lr <= line_h * 1.6 {
                gap_lr
            } else {
                gap_rl
            };
            gap >= -line_h * 0.35 && gap <= line_h * 1.6
        }
    }

    // Pre-sort run indices along orthogonal edges so interference checks stop once
    // no remaining run can tighten `line_min` or `line_max`.
    let mut by_left: Vec<usize> = (0..runs.len()).collect();
    by_left.sort_by(|&a, &b| runs[a].bounds.left.total_cmp(&runs[b].bounds.left));
    let mut by_right: Vec<usize> = (0..runs.len()).collect();
    by_right.sort_by(|&a, &b| runs[a].bounds.right.total_cmp(&runs[b].bounds.right));
    let mut by_bottom: Vec<usize> = (0..runs.len()).collect();
    by_bottom.sort_by(|&a, &b| runs[a].bounds.bottom.total_cmp(&runs[b].bounds.bottom));
    let mut by_top: Vec<usize> = (0..runs.len()).collect();
    by_top.sort_by(|&a, &b| runs[a].bounds.top.total_cmp(&runs[b].bounds.top));

    let mut start = 0;
    while start < runs.len() {
        if start % 256 == 0 && canceled() {
            return Err(crate::i18n::tr("已取消文字选择").into());
        }
        let mut end = start + 1;
        while end < runs.len() && same_line(runs, &bands, end - 1, end) {
            end += 1;
        }
        if end - start >= 2 {
            let group = start..end;
            let vertical = runs[start].vertical;
            if vertical {
                let mut line_min = bands[start].left;
                let mut line_max = bands[start].right;
                let mut ink_min = runs[start].bounds.left;
                let mut ink_max = runs[start].bounds.right;
                let mut axis_min = runs[start].bounds.bottom;
                let mut axis_max = runs[start].bounds.top;
                for i in group.clone() {
                    line_min = line_min.min(bands[i].left);
                    line_max = line_max.max(bands[i].right);
                    ink_min = ink_min.min(runs[i].bounds.left);
                    ink_max = ink_max.max(runs[i].bounds.right);
                    axis_min = axis_min.min(runs[i].bounds.bottom);
                    axis_max = axis_max.max(runs[i].bounds.top);
                }
                let lo = by_left.partition_point(|&k| runs[k].bounds.left < ink_max);
                for &k in &by_left[lo..] {
                    if group.contains(&k) {
                        continue;
                    }
                    let o = runs[k].bounds;
                    let candidate = ink_max + (o.left - ink_max) * 0.45;
                    if candidate >= line_max {
                        break;
                    }
                    if axis_min < o.top && o.bottom < axis_max {
                        line_max = line_max.min(candidate);
                    }
                }
                let hi = by_right.partition_point(|&k| runs[k].bounds.right <= ink_min);
                for &k in by_right[..hi].iter().rev() {
                    if group.contains(&k) {
                        continue;
                    }
                    let o = runs[k].bounds;
                    let candidate = ink_min - (ink_min - o.right) * 0.45;
                    if candidate <= line_min {
                        break;
                    }
                    if axis_min < o.top && o.bottom < axis_max {
                        line_min = line_min.max(candidate);
                    }
                }
                line_min = line_min.min(ink_min);
                line_max = line_max.max(ink_max);
                for b in &mut bands[group.clone()] {
                    b.left = line_min;
                    b.right = line_max;
                }
                for k in start..end - 1 {
                    if runs[k].bounds.bottom >= runs[k + 1].bounds.top {
                        let mid = (bands[k].bottom + bands[k + 1].top) * 0.5;
                        bands[k].bottom = mid;
                        bands[k + 1].top = mid;
                    } else if runs[k + 1].bounds.bottom >= runs[k].bounds.top {
                        let mid = (bands[k].top + bands[k + 1].bottom) * 0.5;
                        bands[k].top = mid;
                        bands[k + 1].bottom = mid;
                    }
                }
            } else {
                let mut line_min = bands[start].bottom;
                let mut line_max = bands[start].top;
                let mut ink_min = runs[start].bounds.bottom;
                let mut ink_max = runs[start].bounds.top;
                let mut axis_min = runs[start].bounds.left;
                let mut axis_max = runs[start].bounds.right;
                for i in group.clone() {
                    line_min = line_min.min(bands[i].bottom);
                    line_max = line_max.max(bands[i].top);
                    ink_min = ink_min.min(runs[i].bounds.bottom);
                    ink_max = ink_max.max(runs[i].bounds.top);
                    axis_min = axis_min.min(runs[i].bounds.left);
                    axis_max = axis_max.max(runs[i].bounds.right);
                }
                let lo = by_bottom.partition_point(|&k| runs[k].bounds.bottom < ink_max);
                for &k in &by_bottom[lo..] {
                    if group.contains(&k) {
                        continue;
                    }
                    let o = runs[k].bounds;
                    let candidate = ink_max + (o.bottom - ink_max) * 0.45;
                    if candidate >= line_max {
                        break;
                    }
                    if axis_min < o.right && o.left < axis_max {
                        line_max = line_max.min(candidate);
                    }
                }
                let hi = by_top.partition_point(|&k| runs[k].bounds.top <= ink_min);
                for &k in by_top[..hi].iter().rev() {
                    if group.contains(&k) {
                        continue;
                    }
                    let o = runs[k].bounds;
                    let candidate = ink_min - (ink_min - o.top) * 0.45;
                    if candidate <= line_min {
                        break;
                    }
                    if axis_min < o.right && o.left < axis_max {
                        line_min = line_min.max(candidate);
                    }
                }
                line_min = line_min.min(ink_min);
                line_max = line_max.max(ink_max);
                for b in &mut bands[group.clone()] {
                    b.bottom = line_min;
                    b.top = line_max;
                }
                for k in start..end - 1 {
                    if runs[k + 1].bounds.left >= runs[k].bounds.right {
                        let mid = (bands[k].right + bands[k + 1].left) * 0.5;
                        bands[k].right = mid;
                        bands[k + 1].left = mid;
                    } else if runs[k].bounds.left >= runs[k + 1].bounds.right {
                        let mid = (bands[k].left + bands[k + 1].right) * 0.5;
                        bands[k].left = mid;
                        bands[k + 1].right = mid;
                    }
                }
            }
        }
        start = end;
    }
    Ok(bands)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(left: f32, bottom: f32, right: f32, top: f32) -> Run {
        let bounds = PageBounds {
            left,
            bottom,
            right,
            top,
        };
        // 100 x 100 pt upright page.
        let ink = SearchRect {
            left: left / 100.,
            top: 1. - top / 100.,
            right: right / 100.,
            bottom: 1. - bottom / 100.,
        };
        Run::new(bounds, ink)
    }

    #[test]
    fn dense_lines_and_touching_runs_keep_their_boundaries() {
        let bottom = run(10., 23., 48., 32.);
        let top = run(10., 32.5, 50., 44.);
        let adjoining = run(48., 23., 65., 32.);
        let band = bottom.padded_bounds([&top, &adjoining].into_iter());
        let top_band = top.padded_bounds(std::iter::once(&bottom));
        let adjoining_band = adjoining.padded_bounds(std::iter::once(&bottom));
        assert!(band.top < top_band.bottom);
        assert_eq!(band.right, adjoining_band.left);
        assert_eq!(band.right, bottom.bounds.right);
        assert!(band.left < bottom.bounds.left && band.bottom < bottom.bounds.bottom);
    }

    #[test]
    fn punctuation_uses_the_font_line_box_with_bounded_padding() {
        let mut punctuation = run(25., 29., 26., 30.);
        let fallback = punctuation.padded_bounds(std::iter::empty());
        punctuation.font_box = Some(run(24., 27., 28., 38.).bounds);
        let fitted = punctuation.padded_bounds(std::iter::empty());
        assert!(fitted.top > fallback.top && fitted.bottom < fallback.bottom);
        punctuation.font_box = Some(PageBounds {
            top: 5_000.,
            bottom: -5_000.,
            ..punctuation.bounds
        });
        let oversized = punctuation.padded_bounds(std::iter::empty());
        assert!(oversized.top - oversized.bottom < 24.);
    }

    #[test]
    fn same_line_punctuation_matches_cjk_line_height_without_gaps() {
        let left_cjk = run(10., 40., 68., 52.);
        let mut raised_quote = run(69., 47., 73., 52.);
        raised_quote.font_box = Some(run(69., 40., 73., 52.).bounds);
        let right_cjk = run(73.5, 40., 92., 52.);
        let next_line = run(10., 22., 92., 34.);
        let runs = [left_cjk, raised_quote, right_cjk, next_line];
        let unified = unify_line_bands(&runs, &|| false).unwrap();
        assert_eq!(unified[0].bottom, unified[1].bottom);
        assert_eq!(unified[1].bottom, unified[2].bottom);
        assert_eq!(unified[0].top, unified[1].top);
        assert_eq!(unified[1].top, unified[2].top);
        assert_eq!(unified[0].right, unified[1].left);
        assert_eq!(unified[1].right, unified[2].left);
        assert!(unified[0].bottom > unified[3].top);
    }

    #[test]
    fn separate_columns_on_same_y_do_not_bridge() {
        let col1 = run(10., 40., 40., 52.);
        let col2 = run(80., 40., 120., 52.);
        let unified = unify_line_bands(&[col1, col2], &|| false).unwrap();
        assert!(unified[0].right < unified[1].left);
    }
}
