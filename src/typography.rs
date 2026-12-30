use gpui::{Rems, Window, px};
mod picker;
pub(crate) use picker::pick;

pub(crate) const UI_MIN: i32 = 8;
pub(crate) const UI_MAX: i32 = 16;

// The selected point size maps to body text. Keep the scale in rems so
// auxiliary windows and popups follow changes without rebuilding a theme.
pub(crate) const CAPTION: Rems = Rems(11. / 16.);
pub(crate) const LABEL: Rems = Rems(12. / 16.);
pub(crate) const BODY: Rems = Rems(13. / 16.);
pub(crate) const HEADING: Rems = Rems(15. / 16.);

pub(crate) fn apply_size(window: &mut Window, points: f32) {
    window.set_rem_size(px(points * (96. / 72.) * (16. / 13.)));
}
