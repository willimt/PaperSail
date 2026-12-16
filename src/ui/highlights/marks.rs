use super::history::SelectedMark;
use super::*;
use crate::pdf::SearchRect;

pub(super) struct PageMark<'a> {
    pub id: MarkId,
    pub style: TextStyle,
    pub color: [u8; 3],
    original_color: [u8; 3],
    pub rects: &'a [SearchRect],
    pub quads: &'a [[[f32; 2]; 4]],
    pub alpha: u8,
    editable: bool,
    // Embedded appearances already present in the raster are only outlined.
    pub paint: bool,
}

impl PageMark<'_> {
    fn contains(&self, x: f32, y: f32, width: f32, height: f32) -> bool {
        let below = if matches!(self.style, TextStyle::Underline | TextStyle::Squiggly) {
            0.30
        } else {
            0.
        };
        if !self.quads.is_empty() {
            return self.quads.iter().any(|q| {
                let corners = q.map(|[u, v]| [u * width, v * height]);
                hit_quad(corners, [x * width, y * height], below)
            });
        }
        let (dx, dy) = (2. / width, 2. / height);
        self.rects.iter().any(|r| {
            x >= r.left - dx
                && x <= r.right + dx
                && y >= r.top - dy
                && y <= r.bottom + (r.bottom - r.top) * below + dy
        })
    }
}

// Use screen-space edge distances to give narrow strokes the same click
// tolerance at every zoom level, including vertical and slanted text.
fn hit_quad([tl, tr, bl, br]: [[f32; 2]; 4], p: [f32; 2], below: f32) -> bool {
    let extend = |bottom: [f32; 2], top: [f32; 2]| {
        [
            bottom[0] + below * (bottom[0] - top[0]),
            bottom[1] + below * (bottom[1] - top[1]),
        ]
    };
    let corners = [tl, tr, extend(br, tr), extend(bl, tl)];
    for axis in 0..2 {
        if corners.iter().all(|c| c[axis] < p[axis] - 2.)
            || corners.iter().all(|c| c[axis] > p[axis] + 2.)
        {
            return false;
        }
    }
    let mut positive = false;
    let mut negative = false;
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let side = dx * (p[1] - a[1]) - dy * (p[0] - a[0]);
        let tolerance = 2. * dx.hypot(dy);
        positive |= side > tolerance;
        negative |= side < -tolerance;
    }
    !(positive && negative)
}

#[cfg(test)]
mod tests {
    use super::{MarkId, Pick, SelectedMark, TextStyle, choose_hit, hit_quad};

    #[test]
    fn skewed_marks_hit_their_quad_and_descender_area() {
        let corners = [[0., 20.], [100., 0.], [0., 30.], [100., 10.]];
        assert!(hit_quad(corners, [50., 15.], 0.));
        assert!(!hit_quad(corners, [98., 29.], 0.));
        assert!(hit_quad(corners, [50., 24.], 0.30));
        assert!(!hit_quad(corners, [50., 24.], 0.));
    }

    #[test]
    fn successive_clicks_cycle_marks_while_context_keeps_the_selected_one() {
        let stack = || {
            [2, 1, 0]
                .map(|i| SelectedMark {
                    id: MarkId::Local(i),
                    style: TextStyle::Highlight,
                    original_color: [0; 3],
                    editable: true,
                })
                .into_iter()
        };
        let pick = |previous: Option<usize>, mode| {
            choose_hit(stack(), previous.map(MarkId::Local), mode).map(|m| m.id)
        };
        assert_eq!(pick(None, Pick::Click), Some(MarkId::Local(2)));
        assert_eq!(pick(Some(2), Pick::RepeatedClick), Some(MarkId::Local(1)));
        assert_eq!(pick(Some(1), Pick::Context), Some(MarkId::Local(1)));
        assert_eq!(pick(Some(1), Pick::Click), Some(MarkId::Local(0)));
        assert_eq!(pick(Some(0), Pick::Click), Some(MarkId::Local(2)));
        assert!(choose_hit(stack().take(1), Some(MarkId::Local(2)), Pick::RepeatedClick).is_none());
    }
}

#[derive(Clone, Copy)]
enum Pick {
    Context,
    Click,
    RepeatedClick,
}

fn choose_hit(
    hits: impl Iterator<Item = SelectedMark>,
    previous: Option<MarkId>,
    mode: Pick,
) -> Option<SelectedMark> {
    let mut hits = hits.peekable();
    let first = hits.next()?;
    // Preserve double-click word lookup when only a single mark is under the pointer.
    if matches!(mode, Pick::RepeatedClick) && (previous.is_none() || hits.peek().is_none()) {
        return None;
    }
    if let Some(id) = previous {
        let mut stack = std::iter::once(first).chain(hits);
        if let Some(current) = stack.find(|m| m.id == id) {
            return Some(if matches!(mode, Pick::Context) {
                current
            } else {
                stack.next().unwrap_or(first)
            });
        }
    }
    Some(first)
}

impl Reader {
    pub(super) fn page_marks(&self, page: usize) -> impl DoubleEndedIterator<Item = PageMark<'_>> {
        let editor = &self.annotations;
        let embedded = self.cache.get(&page).into_iter().flat_map(move |raster| {
            raster.marks.iter().filter_map(move |mark| {
                let id = MarkId::Embedded {
                    page,
                    index: mark.index,
                };
                Some(PageMark {
                    id,
                    style: mark.style,
                    color: editor.mark_color(id, mark.color)?,
                    original_color: mark.color,
                    rects: &mark.rects,
                    quads: &mark.quads,
                    alpha: mark.alpha,
                    editable: mark.editable,
                    paint: raster.hidden_text_boxes.binary_search(&mark.index).is_ok(),
                })
            })
        });
        let local = editor
            .highlights_on_page(page)
            .map(move |(mark, idx, id)| PageMark {
                id,
                style: mark.style,
                color: editor.mark_color(id, mark.color).unwrap_or(mark.color),
                original_color: mark.color,
                rects: &mark.pages[idx].1,
                quads: &[],
                alpha: if mark.style == TextStyle::Highlight {
                    HIGHLIGHT_ALPHA
                } else {
                    255
                },
                editable: true,
                paint: true,
            });
        embedded.chain(local)
    }

    pub(in crate::ui) fn select_mark_at(&mut self, position: Point<Pixels>) -> bool {
        self.pick_mark(position, self.selected_mark_id(), Pick::Context)
    }

    pub(in crate::ui) fn select_clicked_mark(
        &mut self,
        position: Point<Pixels>,
        previous: Option<MarkId>,
        repeated: bool,
    ) -> bool {
        self.pick_mark(
            position,
            previous,
            if repeated {
                Pick::RepeatedClick
            } else {
                Pick::Click
            },
        )
    }

    fn pick_mark(&mut self, position: Point<Pixels>, previous: Option<MarkId>, mode: Pick) -> bool {
        let hit = self.text_point(position, false).and_then(|p| {
            let slot = self.layout.sheets.get(p.page)?;
            let hits = self
                .page_marks(p.page)
                .rev()
                .filter(|m| m.contains(p.x as f32, p.y as f32, slot.width, slot.height))
                .map(|m| SelectedMark {
                    id: m.id,
                    style: m.style,
                    original_color: m.original_color,
                    editable: m.editable,
                });
            choose_hit(hits, previous, mode)
        });
        self.annotations.selected_mark = hit;
        hit.is_some()
    }

    pub(in crate::ui) fn clear_selected_mark(&mut self) {
        self.annotations.selected_mark = None;
    }

    pub(in crate::ui) fn selected_mark_id(&self) -> Option<MarkId> {
        self.annotations.selected_mark.map(|s| s.id)
    }

    pub(in crate::ui) fn selected_mark_hint(&self) -> Option<String> {
        let selected = self.annotations.selected_mark?;
        let label = tr(selected.style.label());
        Some(if self.selected_mark_editable() {
            let delete_key = self
                .prefs
                .shortcuts
                .display_primary(crate::shortcuts::ShortcutAction::DeleteSelectedMarkup);
            if delete_key.is_empty() {
                crate::tr_format!(
                    "已选中{label} · 右键改色或移除",
                    "{label} selected · Right-click for colors or to remove"
                )
            } else {
                crate::tr_format!(
                    "已选中{label} · 右键改色，{delete_key} 移除",
                    "{label} selected · Right-click for colors, {delete_key} to remove"
                )
            }
        } else {
            crate::tr_format!("已选中{label}（只读）", "{label} selected (read-only)")
        })
    }

    pub(in crate::ui) fn selected_mark_color(&self) -> Option<[u8; 3]> {
        let selected = self.annotations.selected_mark?;
        self.annotations
            .mark_color(selected.id, selected.original_color)
    }

    pub(in crate::ui) fn selected_mark_editable(&self) -> bool {
        self.can_annotate && self.annotations.selected_mark.is_some_and(|s| s.editable)
    }

    pub(in crate::ui) fn recolor_selected_mark(&mut self, color: [u8; 3], cx: &mut Context<Self>) {
        if self.saving_annotations() || !self.selected_mark_editable() {
            return;
        }
        if let Some(selected) = self.annotations.selected_mark {
            self.annotations.change_mark(selected, Some(color));
            self.notify_annotation_change(cx);
        }
    }

    pub(in crate::ui) fn remove_selected_mark(&mut self, cx: &mut Context<Self>) {
        if self.saving_annotations() || !self.selected_mark_editable() {
            return;
        }
        if let Some(selected) = self.annotations.selected_mark.take() {
            self.annotations.change_mark(selected, None);
            self.notify_annotation_change(cx);
        }
    }
}
