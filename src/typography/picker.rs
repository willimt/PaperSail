use crate::{
    find_input::{FindInput, QueryChanged},
    i18n::tr,
    preferences::Preferences,
    settings_ui::{
        corners,
        window::{
            NativeOwner, attach_to_owner, macos_traffic_light_position, native_handle,
            set_owner_enabled,
        },
    },
};
use futures_channel::oneshot;
use gpui::{prelude::*, *};
use std::sync::Arc;

type Choice = Option<(String, f32)>;

pub(crate) fn pick(
    owner: &Window,
    cx: &mut App,
    prefs: &Preferences,
    family: String,
    points: f32,
    range: (i32, i32),
) -> Task<Result<Choice, String>> {
    let (tx, rx) = oneshot::channel();
    if let Err(e) = open(owner, cx, prefs.clone(), family, points, range, tx) {
        return Task::ready(Err(e.to_string()));
    }
    cx.spawn(async move |_| Ok(rx.await.unwrap_or(None)))
}

fn open(
    owner: &Window,
    cx: &mut App,
    prefs: Preferences,
    family: String,
    points: f32,
    range: (i32, i32),
    tx: oneshot::Sender<Choice>,
) -> gpui::Result<()> {
    let hwnd = native_handle(owner)?;
    let parent = owner.window_handle();
    let display = owner.display(cx);
    let screen = display.as_ref().map_or(owner.bounds(), |d| d.bounds());
    let extent = size(
        px(590.).min(screen.size.width),
        px(400.).min(screen.size.height),
    );
    let center = owner.bounds().center();
    let origin = point(
        (center.x - extent.width * 0.5).clamp(screen.left(), screen.right() - extent.width),
        (center.y - extent.height * 0.5).clamp(screen.top(), screen.bottom() - extent.height),
    );
    let options = WindowOptions {
        kind: WindowKind::Floating,
        show: !cfg!(windows),
        focus: !cfg!(windows),
        is_minimizable: false,
        is_resizable: false,
        display_id: display.map(|d| d.id()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, extent))),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("{} · PaperSail", tr("字体和字号")).into()),
            appears_transparent: true,
            traffic_light_position: macos_traffic_light_position(),
        }),
        ..Default::default()
    };
    let handle = cx.open_window(options, move |w, cx| {
        cx.new(|cx| Picker::new(w, prefs, family, points, range, tx, cx))
    })?;
    handle.update(cx, |p, w, cx| {
        let child = match attach_to_owner(w, hwnd) {
            Ok(h) => h,
            Err(e) => {
                w.remove_window();
                return Err(e);
            }
        };
        p.owner = Some(hwnd);
        p._corners = corners::apply(child, w, cx);
        set_owner_enabled(hwnd, false);
        cx.on_release(move |_, cx| {
            cx.defer(move |cx| {
                let _ = parent.update(cx, |_, w, _| {
                    if native_handle(w).ok() == Some(hwnd) {
                        set_owner_enabled(hwnd, true);
                        w.activate_window();
                    }
                });
            });
        })
        .detach();
        w.activate_window();
        w.focus(&p.search.focus_handle(cx));
        Ok(())
    })?
}

struct FontFamily {
    name: String,
    search_name: String,
}

fn cached_font_families(text_system: &Arc<WindowTextSystem>) -> Arc<Vec<(String, String)>> {
    static CACHED: std::sync::OnceLock<Arc<Vec<(String, String)>>> = std::sync::OnceLock::new();
    CACHED
        .get_or_init(|| {
            let mut families: Vec<(String, String)> = text_system
                .all_font_names()
                .into_iter()
                .filter(|n| !n.is_empty() && !n.starts_with(['.', '@']))
                .map(|name| (name.to_lowercase(), name))
                .collect();
            families.sort_by(|a, b| a.0.cmp(&b.0));
            families.dedup_by(|a, b| a.1.eq_ignore_ascii_case(&b.1));
            Arc::new(families)
        })
        .clone()
}

struct Picker {
    prefs: Preferences,
    range: (i32, i32),
    owner: Option<NativeOwner>,
    families: Vec<FontFamily>,
    visible: Vec<usize>,
    selected: Option<usize>,
    search: Entity<FindInput>,
    points: Entity<FindInput>,
    scroll: UniformListScrollHandle,
    tx: Option<oneshot::Sender<Choice>>,
    _corners: Option<Subscription>,
}

impl Picker {
    fn new(
        w: &Window,
        prefs: Preferences,
        family: String,
        points: f32,
        range: (i32, i32),
        tx: oneshot::Sender<Choice>,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| FindInput::with_hint("搜索字体…", cx));
        let points = cx.new(|cx| FindInput::field(points.to_string(), "字号", false, cx));
        cx.subscribe(&search, |p, input, _: &QueryChanged, cx| {
            let query = input.read(cx).value().trim().to_lowercase();
            p.visible = p
                .families
                .iter()
                .enumerate()
                .filter(|(_, f)| f.search_name.contains(&query))
                .map(|(i, _)| i)
                .collect();
            if !p.selected.is_some_and(|i| p.visible.contains(&i)) {
                p.selected = p.visible.first().copied();
            }
            p.reveal();
            cx.notify();
        })
        .detach();
        cx.subscribe(&points, |_, _, _: &QueryChanged, cx| cx.notify())
            .detach();
        let cached = cached_font_families(w.text_system());
        let families: Vec<_> = cached
            .iter()
            .map(|(search_name, name)| FontFamily {
                name: name.clone(),
                search_name: search_name.clone(),
            })
            .collect();
        let selected = families
            .iter()
            .position(|f| f.name.eq_ignore_ascii_case(&family));
        let visible = (0..families.len()).collect();
        let p = Self {
            prefs,
            range,
            owner: None,
            families,
            visible,
            selected,
            search,
            points,
            scroll: UniformListScrollHandle::new(),
            tx: Some(tx),
            _corners: None,
        };
        if let Some(index) = selected {
            p.scroll.scroll_to_item_strict(index, ScrollStrategy::Top);
        }
        p
    }
    fn reveal(&self) {
        if let Some(i) = self
            .selected
            .and_then(|id| self.visible.iter().position(|&n| n == id))
        {
            self.scroll.scroll_to_item(i, ScrollStrategy::Center);
        }
    }
    fn size(&self, cx: &App) -> Option<f32> {
        self.points
            .read(cx)
            .value()
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|n| (self.range.0 as f32..=self.range.1 as f32).contains(n))
    }
    fn close(&self, w: &mut Window) {
        if let Some(hwnd) = self.owner {
            set_owner_enabled(hwnd, true);
        }
        w.remove_window();
    }

    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let (Some(i), Some(n)) = (self.selected, self.size(cx)) {
            if let Some(tx) = self.tx.take() {
                let _ = tx.send(Some((self.families[i].name.clone(), n)));
            }
            self.close(w);
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.search.read(cx).is_composing() || self.points.read(cx).is_composing() {
            return;
        }
        match e.keystroke.key.as_str() {
            "escape" => self.close(w),
            "enter" => self.apply(w, cx),
            "up" | "down"
                if !self.visible.is_empty() && !self.points.focus_handle(cx).is_focused(w) =>
            {
                let at = self
                    .selected
                    .and_then(|i| self.visible.iter().position(|&n| n == i))
                    .map_or(0, |at| {
                        if e.keystroke.key == "up" {
                            at.saturating_sub(1)
                        } else {
                            (at + 1).min(self.visible.len() - 1)
                        }
                    });
                self.selected = Some(self.visible[at]);
                self.reveal();
                cx.notify();
            }
            "tab" => {
                if e.keystroke.modifiers.shift {
                    w.focus_prev()
                } else {
                    w.focus_next()
                }
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

impl Render for Picker {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        super::apply_size(w, self.prefs.ui_font_size);
        let dark = self.prefs.uses_dark(matches!(
            w.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ));
        let c = self.prefs.palette.resolve(&self.prefs.custom_theme, dark);
        let paper = rgb(c.paper);
        let panel = rgb(c.panel);
        let ink = rgb(c.ink);
        let muted = rgb(c.muted);
        let line = rgb(c.line);
        let accent = rgb(c.accent);
        let family = self.selected.map(|i| self.families[i].name.clone());
        let pts = self.size(cx);
        let list = uniform_list(
            "font-families",
            self.visible.len(),
            cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|row| {
                        let i = p.visible[row];
                        let active = p.selected == Some(i);
                        div()
                            .id(("family", i))
                            .w_full()
                            .h(px(30.))
                            .px_2()
                            .rounded_sm()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .when(active, |d| d.bg(rgb(c.selected)))
                            .hover(|d| d.bg(rgb(c.selected)))
                            .child(div().flex_1().truncate().child(p.families[i].name.clone()))
                            .when(active, |d| d.child(div().text_color(accent).child("✓")))
                            .on_click(cx.listener(move |p, _, w, cx| {
                                p.selected = Some(i);
                                w.focus(&p.search.focus_handle(cx));
                                cx.notify();
                            }))
                    })
                    .collect()
            }),
        )
        .track_scroll(self.scroll.clone())
        .w_full()
        .min_h_0()
        .flex_1();
        let input = |id: &'static str, field: &Entity<FindInput>, width: Option<f32>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_2()
                .h(px(31.))
                .px_2()
                .when_some(width, |d, n| d.w(px(n)))
                .bg(paper)
                .border_1()
                .border_color(if field.focus_handle(cx).is_focused(w) {
                    accent
                } else {
                    line
                })
                .rounded(px(4.))
                .when(id == "search-font", |d| {
                    d.child(crate::icons::icon_colored("\u{e721}", 13., muted.into()))
                })
                .child(div().flex_1().min_w_0().child(field.clone()))
        };
        let left = div()
            .w(px(225.))
            .max_w(relative(0.47))
            .h_full()
            .flex()
            .flex_col()
            .bg(panel)
            .border_r_1()
            .border_color(line)
            .child(div().p_2().child(input("search-font", &self.search, None)))
            .when(self.visible.is_empty(), |d| {
                d.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_color(muted)
                        .child(tr("没有匹配的字体")),
                )
            })
            .child(list);
        let right = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .px_4()
            .py_3()
            .gap_2()
            .child(div().text_color(muted).text_xs().child(tr("预览")))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(family.clone().unwrap_or_default()),
            )
            .child(
                div()
                    .id("font-sample")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .p_3()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(line)
                    .when_some(family.clone(), |d, f| d.font_family(f))
                    .text_size(px(pts.unwrap_or(12.) * 96. / 72.))
                    .when(family.is_some(), |d| {
                        d.child("山川与湖泊")
                            .child(div().child("The quiet lake."))
                            .child(div().child("0123456789"))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(tr("字号"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(input("font-size", &self.points, Some(70.)))
                            .child(div().text_color(muted).child("pt")),
                    ),
            )
            .when(pts.is_none(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(format!("{}–{} pt", self.range.0, self.range.1)),
                )
            });
        let enabled = family.is_some() && pts.is_some();
        let button = |id, label: &'static str| {
            div()
                .id(id)
                .h(px(28.))
                .px_3()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .child(tr(label))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(4.))
            .border_1()
            .border_color(line)
            .bg(paper)
            .font_family(self.prefs.ui_font.clone())
            .text_size(rems(13. / 16.))
            .text_color(ink)
            .on_key_down(cx.listener(Self::key))
            .child(
                div()
                    .h(px(37.))
                    .flex_none()
                    .px_3()
                    .flex()
                    .items_center()
                    .bg(rgb(c.chrome))
                    .border_b_1()
                    .border_color(line)
                    .when(cfg!(target_os = "macos") && !w.is_fullscreen(), |d| {
                        d.child(div().w(px(64.)).h_full().flex_none())
                    })
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .font_weight(FontWeight::MEDIUM)
                            .window_control_area(WindowControlArea::Drag)
                            .when(cfg!(target_os = "linux"), |d| {
                                d.on_mouse_down(MouseButton::Left, |_, window, _| {
                                    window.start_window_move();
                                })
                            })
                            .child(
                                div()
                                    .px_1()
                                    .rounded_sm()
                                    .bg(rgb(c.selected))
                                    .text_color(accent)
                                    .child("Aa"),
                            )
                            .child(tr("字体和字号")),
                    )
                    .child(
                        div()
                            .id("dismiss-picker")
                            .px_2()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_color(muted)
                            .hover(|d| d.bg(rgb(c.selected)))
                            .child("×")
                            .on_click(cx.listener(|p, _, w, _| p.close(w))),
                    ),
            )
            .child(div().flex_1().min_h_0().flex().child(left).child(right))
            .child(
                div()
                    .h(px(45.))
                    .flex_none()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap_2()
                    .border_t_1()
                    .border_color(line)
                    .bg(panel)
                    .child(
                        button("cancel-font", "取消")
                            .border_1()
                            .border_color(line)
                            .hover(|d| d.bg(rgb(c.selected)))
                            .on_click(cx.listener(|p, _, w, _| p.close(w))),
                    )
                    .child(
                        button("apply-font", "应用字体")
                            .bg(accent)
                            .text_color(rgb(c.on_accent))
                            .when(!enabled, |d| d.opacity(0.45))
                            .on_click(cx.listener(|p, _, w, cx| p.apply(w, cx))),
                    ),
            )
    }
}
