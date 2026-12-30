use super::reference::ReferenceTarget;
use super::{Colors, Reader, ScrollBar};
use crate::i18n::tr;
use crate::pdf::outline::Outline;
use gpui::{prelude::*, *};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NavigationTab {
    #[default]
    Outline,
    Bookmarks,
    Pages,
    Annotations,
}

impl NavigationTab {
    const TABS: [(Self, &'static str, &'static str); 4] = [
        (Self::Outline, "nav-outline", "\u{e8fd}"),
        (Self::Bookmarks, "nav-bookmarks", "\u{e8a4}"),
        (Self::Pages, "nav-pages", "\u{e8a5}"),
        (Self::Annotations, "nav-annotations", "\u{e70f}"),
    ];

    pub(super) fn label(self) -> &'static str {
        tr(match self {
            Self::Outline => "目录",
            Self::Bookmarks => "书签",
            Self::Pages => "页面",
            Self::Annotations => "批注",
        })
    }
}

fn navigation_labels_fit(sidebar: f32, longest: f32) -> bool {
    // Sidebar insets and border, track padding and three gaps, then four
    // equally sized segments with 4 px padding and 1 px border on each side.
    sidebar >= 17. + 10. + 4. * (longest.ceil() + 10.)
}

#[derive(Default)]
pub(super) struct OutlinePanel {
    pub(super) tab: NavigationTab,
    pub(super) clicked: Option<usize>,
    load: Option<Task<()>>,
    anchors_load: Option<(usize, Task<()>)>,
    content: Option<Result<Chapters, String>>,
    scroll: UniformListScrollHandle,
}

impl OutlinePanel {
    pub(super) fn empty_outline(&self) -> bool {
        self.tab == NavigationTab::Outline
            && matches!(&self.content, Some(Ok(chapters)) if chapters.outline.entries.is_empty())
    }

    pub(super) fn entries(&self) -> Result<&[crate::pdf::outline::OutlineEntry], &str> {
        match &self.content {
            Some(Ok(chapters)) => Ok(&chapters.outline.entries),
            Some(Err(error)) => Err(error),
            None => Err(tr("正在读取目录…")),
        }
    }

    pub(super) fn loaded(&self) -> bool {
        self.content.is_some()
    }

    pub(super) fn apply_loaded(&mut self, result: Result<Outline, String>) -> bool {
        self.load = None;
        self.content = Some(result.map(Chapters::new));
        if self.empty_outline() {
            self.tab = NavigationTab::Pages;
            return true;
        }
        false
    }

    pub(super) fn reveal(&mut self, index: usize) {
        if let Some(Ok(chapters)) = &mut self.content
            && let Some(row) = chapters.reveal(index)
        {
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
    }
}

struct Chapters {
    outline: Outline,
    branches: Vec<usize>,
    collapsed: HashSet<usize>,
    visible: Vec<usize>,
    followed: Option<usize>,
    page_order: Vec<(usize, usize)>,
    // Normalized vertical anchor and entry index, only for visited pages with several bookmarks.
    anchors: HashMap<usize, Vec<(f32, usize)>>,
}

impl Chapters {
    fn new(outline: Outline) -> Self {
        let mut page_order: Vec<_> = outline
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, item)| item.target.map(|target| (target.page, index)))
            .collect();
        page_order.sort_unstable();
        let branches: Vec<_> = outline
            .entries
            .windows(2)
            .enumerate()
            .filter_map(|(i, pair)| (pair[1].depth > pair[0].depth).then_some(i))
            .collect();
        let collapsed = branches
            .iter()
            .copied()
            .filter(|&i| !outline.entries[i].open)
            .collect();
        let mut chapters = Self {
            visible: Vec::with_capacity(outline.entries.len()),
            followed: None,
            collapsed,
            outline,
            branches,
            page_order,
            anchors: HashMap::new(),
        };
        chapters.rebuild_visible();
        chapters
    }

    fn page_range(&self, page: usize) -> Range<usize> {
        let first = self.page_order.partition_point(|(p, _)| *p < page);
        let end = self.page_order.partition_point(|(p, _)| *p <= page);
        first..end
    }

    fn chapter_at(&self, page: usize, y: f32) -> Option<usize> {
        let rows = self.page_range(page);
        let previous = rows.start.checked_sub(1).map(|i| self.page_order[i].1);
        let first = self.page_order[rows].first().map(|row| row.1);
        if let Some(anchors) = self.anchors.get(&page).filter(|a| !a.is_empty()) {
            // In the top margin, keep a heading at the start of this page active.
            // Later headings must still leave preceding body text in its chapter.
            if y < anchors[0].0 && anchors[0].0 <= 0.15 {
                return first;
            }
            let end = anchors.partition_point(|(top, _)| *top <= y);
            return end
                .checked_sub(1)
                .map(|i| anchors[i].1)
                .or(previous)
                .or(first);
        }
        first.or(previous)
    }

    fn toggle(&mut self, index: usize) {
        if !self.collapsed.remove(&index) {
            self.collapsed.insert(index);
        }
        self.rebuild_visible();
    }

    fn set_all_expanded(&mut self, expanded: bool) {
        self.collapsed.clear();
        if !expanded {
            self.collapsed.extend(self.branches.iter().copied());
        }
        self.rebuild_visible();
    }

    // A hidden chapter follows its closest visible ancestor in preorder.
    fn visible_row(&self, chapter: usize) -> usize {
        self.visible
            .partition_point(|&i| i <= chapter)
            .saturating_sub(1)
    }

    // Follow the highlighted chapter only when it changes. Scrolling the
    // outline itself or reading within a folded branch must not snap it back.
    fn follow(&mut self, active: Option<usize>) -> Option<usize> {
        let row = active.map(|index| self.visible_row(index));
        let highlighted = row.and_then(|i| self.visible.get(i).copied());
        if self.followed == highlighted {
            return None;
        }
        self.followed = highlighted;
        row
    }

    // A title search can jump directly into a folded subtree. Expand only
    // its ancestors, keeping the destination's own fold state and siblings.
    fn reveal(&mut self, index: usize) -> Option<usize> {
        let mut depth = self.outline.entries.get(index)?.depth;
        if let Ok(row) = self.visible.binary_search(&index) {
            return Some(row);
        }
        for (i, entry) in self.outline.entries[..index].iter().enumerate().rev() {
            if entry.depth < depth {
                self.collapsed.remove(&i);
                depth = entry.depth;
                if depth == 0 {
                    break;
                }
            }
        }
        self.rebuild_visible();
        Some(self.visible_row(index))
    }

    fn rebuild_visible(&mut self) {
        self.visible.clear();
        let mut hidden_below = None;
        for (i, entry) in self.outline.entries.iter().enumerate() {
            if hidden_below.is_some_and(|d| entry.depth > d) {
                continue;
            }
            self.visible.push(i);
            hidden_below = self.collapsed.contains(&i).then_some(entry.depth);
        }
    }
}

struct ChapterTip(String, Colors);
impl Render for ChapterTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.1.tooltip().max_w(px(400.)).child(self.0.clone())
    }
}

impl Reader {
    pub(super) fn prepare_chapter_anchors(&mut self, window: &Window, cx: &mut Context<Self>) {
        let page = self.page;
        if self.opening || self.focus_mode {
            self.outline.anchors_load = None;
            return;
        }
        // Keep initial loading lazy. Once available, the footer uses the
        // same per-page anchors even when the outline sidebar is closed.
        if self.outline.tab == NavigationTab::Outline
            && !self.search.results_open
            && self.sidebar_visible(window)
        {
            if self.outline.content.is_none() {
                self.request_outline(cx);
                return;
            }
            let active = self.active_chapter();
            if let Some(Ok(chapters)) = &mut self.outline.content
                && let Some(row) = chapters.follow(active)
            {
                self.outline
                    .scroll
                    .scroll_to_item(row, ScrollStrategy::Center);
            }
        }
        if self
            .outline
            .anchors_load
            .as_ref()
            .is_some_and(|(p, _)| *p == page)
        {
            return;
        }
        self.outline.anchors_load = None;
        let Some(Ok(chapters)) = &self.outline.content else {
            return;
        };
        let rows = &chapters.page_order[chapters.page_range(page)];
        if rows.len() < 2 || chapters.anchors.contains_key(&page) {
            return;
        }
        let indices: Vec<_> = rows.iter().map(|&(_, i)| i).collect();
        let targets = indices
            .iter()
            .filter_map(|&i| chapters.outline.entries[i].target)
            .collect();
        let document = self.document_id;
        let request = self.worker.resolve_chapters(document, targets);
        self.outline.anchors_load = Some((
            page,
            cx.spawn(async move |reader, cx| {
                let locations = request.await.ok().and_then(Result::ok).unwrap_or_default();
                let _ = reader.update(cx, |r, cx| {
                    if r.document_id != document {
                        return;
                    }
                    let Some(Ok(chapters)) = &mut r.outline.content else {
                        return;
                    };
                    let mut anchors: Vec<_> = locations
                        .into_iter()
                        .zip(indices)
                        .map(|(location, i)| (location.y.unwrap_or(0.), i))
                        .collect();
                    // At identical coordinates, passive scrolling prefers the first outline entry.
                    anchors.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
                    chapters.anchors.insert(page, anchors);
                    r.outline.anchors_load = None;
                    cx.notify();
                });
            }),
        ));
    }

    pub(super) fn request_outline(&mut self, cx: &mut Context<Self>) {
        if self.outline.loaded() || self.outline.load.is_some() {
            return;
        }
        let document = self.document_id;
        let request = self.worker.outline(document);
        self.outline.load = Some(cx.spawn(async move |reader, cx| {
            let result = request
                .await
                .unwrap_or_else(|_| Err(tr("PDF 工作线程已停止。").into()));
            let _ = reader.update(cx, |reader, cx| {
                if reader.document_id == document {
                    if reader.outline.apply_loaded(result) {
                        reader
                            .pages_scroll
                            .scroll_to_item(reader.page, ScrollStrategy::Center);
                    }
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn navigation_has_labels(&self, width: f32, window: &Window) -> bool {
        let mut font = font(self.prefs.ui_font.clone());
        font.weight = FontWeight::MEDIUM;
        let size = window.rem_size() * (12. / 16.);
        NavigationTab::TABS.iter().all(|(tab, _, _)| {
            navigation_labels_fit(
                width,
                super::tabs::text_width(window, &font, size, tab.label()),
            )
        })
    }

    pub(super) fn navigation_tabs(
        &self,
        c: Colors,
        width: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let size = window.rem_size() * (12. / 16.);
        let labels = self.navigation_has_labels(width, window);
        let mut track = div()
            .w_full()
            .flex()
            .items_center()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(8.))
            .bg(c.canvas);
        for (tab, name, glyph) in NavigationTab::TABS {
            let label = tab.label();
            let selected = self.outline.tab == tab;
            track = track.child(
                div()
                    .id(name)
                    .tab_index(0)
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .h(px(28.).max(size + px(10.)))
                    .px(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if selected {
                        c.line.opacity(0.55)
                    } else {
                        transparent_black()
                    })
                    .text_size(size)
                    .when(selected, |d| {
                        d.bg(c.paper)
                            .shadow_sm()
                            .text_color(c.accent)
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .when(!selected, |d| {
                        d.text_color(c.muted_on_selection())
                            .hover(move |d| d.bg(c.paper).text_color(c.ink))
                    })
                    .focus(move |d| d.border_color(c.accent))
                    .on_click(cx.listener(move |reader, _, _, cx| {
                        reader.workspace_sidebar.mark_manual();
                        reader.cancel_page_interaction();
                        reader.cancel_bookmark_rename();
                        match tab {
                            NavigationTab::Bookmarks => reader.show_bookmarks(cx),
                            NavigationTab::Annotations => reader.show_annotations(cx),
                            _ => {
                                reader.outline.tab = tab;
                                cx.notify();
                            }
                        }
                    }))
                    .when(labels, |d| d.child(div().whitespace_nowrap().child(label)))
                    .when(!labels, |d| {
                        d.tooltip(move |_, cx| cx.new(|_| ChapterTip(label.into(), c)).into())
                            .child(crate::icons::icon(glyph, 13.))
                    }),
            );
        }
        let mut container = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pb(px(6.))
            .child(track);
        if self.outline.tab == NavigationTab::Outline
            && let Some(Ok(chapters)) = &self.outline.content
            && !chapters.branches.is_empty()
        {
            let mut controls = div()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(2.))
                .px(px(2.))
                .child(div().flex_1().h(px(1.)).mr(px(6.)).bg(c.hairline()));
            for (expand, id, glyph, tip, enabled) in [
                (
                    true,
                    "outline-expand-all",
                    "\u{e70d}",
                    tr("全部展开"),
                    !chapters.collapsed.is_empty(),
                ),
                (
                    false,
                    "outline-collapse-all",
                    "\u{e70e}",
                    tr("全部折叠"),
                    chapters.collapsed.len() < chapters.branches.len(),
                ),
            ] {
                controls = controls.child(
                    div()
                        .id(id)
                        .size(px(24.))
                        .border_1()
                        .border_color(transparent_black())
                        .flex_none()
                        .flex()
                        .justify_center()
                        .items_center()
                        .rounded(px(5.))
                        .text_color(if enabled {
                            c.muted
                        } else {
                            c.muted.opacity(0.45)
                        })
                        .child(crate::icons::icon(glyph, 11.))
                        .tooltip(move |_, cx| cx.new(|_| ChapterTip(tip.into(), c)).into())
                        .when(enabled, |d| {
                            d.tab_index(0)
                                .cursor_pointer()
                                .hover(move |d| d.bg(c.muted.opacity(0.10)).text_color(c.ink))
                                .focus(move |d| d.border_color(c.accent))
                                .on_click(cx.listener(move |r, _, _, cx| {
                                    r.set_all_chapters_expanded(expand, cx)
                                }))
                        }),
                );
            }
            container = container.child(controls);
        }
        container
    }

    pub(super) fn active_chapter(&self) -> Option<usize> {
        self.outline.clicked.or_else(|| {
            let chapters = self.outline.content.as_ref()?.as_ref().ok()?;
            let sheet = self.layout.sheets.get(self.page)?;
            let scroll_y = -f32::from(self.scroll.offset().y);
            let top = (scroll_y - sheet.page_offset() + 1.) / sheet.height;
            chapters.chapter_at(self.page, top)
        })
    }

    fn set_all_chapters_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        let active = self.active_chapter();
        if let Some(Ok(chapters)) = &mut self.outline.content {
            chapters.set_all_expanded(expanded);
            let row = active.map_or(0, |index| chapters.visible_row(index));
            self.outline
                .scroll
                .scroll_to_item(row, ScrollStrategy::Center);
            cx.notify();
        }
    }

    fn toggle_chapter(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(Ok(chapters)) = &mut self.outline.content {
            chapters.toggle(index);
            cx.notify();
        }
    }

    pub(super) fn outline_list(&self, c: Colors, cx: &Context<Self>) -> AnyElement {
        let message = |label: String| {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .px_4()
                .text_center()
                .child(super::header::symbol(
                    "\u{e8fd}",
                    20.,
                    c.muted.opacity(0.45),
                ))
                .child(
                    div()
                        .text_size(gpui::rems(12. / 16.))
                        .text_color(c.muted)
                        .child(label),
                )
                .into_any_element()
        };
        let chapters = match &self.outline.content {
            Some(Ok(chapters)) if !chapters.visible.is_empty() => chapters,
            Some(Ok(_)) => return message(tr("此文档没有内嵌目录").into()),
            Some(Err(error)) => return message(error.clone()),
            None => return message(tr("正在读取目录…").into()),
        };
        let active = self
            .active_chapter()
            .map(|index| chapters.visible[chapters.visible_row(index)]);
        let list = uniform_list(
            "pdf-outline",
            chapters.visible.len(),
            cx.processor(move |reader, range: std::ops::Range<usize>, w, cx| {
                let Some(Ok(chapters)) = &reader.outline.content else {
                    return Vec::new();
                };
                chapters
                    .visible
                    .get(range)
                    .unwrap_or(&[])
                    .iter()
                    .map(|&i| {
                        let entry = &chapters.outline.entries[i];
                        let target = entry.target;
                        let uri = entry.uri.clone();
                        let external = uri.is_some();
                        let has_children = chapters
                            .outline
                            .entries
                            .get(i + 1)
                            .is_some_and(|next| next.depth > entry.depth);
                        let mut row = div()
                            .id(("chapter", i))
                            .w_full()
                            .h(px(32.).max(w.rem_size() * 1.55))
                            .flex()
                            .items_center()
                            .pl(px(2. + 10. * entry.depth.min(6) as f32))
                            .pr(px(8.))
                            .border_1()
                            .border_color(transparent_black())
                            .text_size(crate::typography::BODY)
                            .rounded(px(6.))
                            .text_color(c.ink)
                            .when(active == Some(i), |d| {
                                d.bg(c.selected)
                                    .text_color(c.accent)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when_some(target, |d, target| {
                                d.on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |r, e: &MouseDownEvent, w, cx| {
                                        r.reference_target_menu(
                                            ReferenceTarget::Link(target),
                                            e.position,
                                            w,
                                            cx,
                                        )
                                    }),
                                )
                            })
                            .when(target.is_some() || external || has_children, |d| {
                                d.cursor_pointer()
                                    .tab_index(0)
                                    .hover(move |d| {
                                        if active == Some(i) {
                                            d.border_color(c.accent)
                                        } else {
                                            d.bg(c.canvas)
                                        }
                                    })
                                    .focus(move |d| d.bg(c.selected).border_color(c.accent))
                                    .on_click(cx.listener(move |r, _, window, cx| {
                                        if let Some(target) = target {
                                            r.dismiss_overlay_sidebar(window);
                                            r.follow_link(
                                                target,
                                                super::links::LinkPane::Document {
                                                    chapter: Some(i),
                                                },
                                                window,
                                                cx,
                                            );
                                        } else if let Some(url) = &uri {
                                            cx.open_url(url);
                                        } else {
                                            r.toggle_chapter(i, cx);
                                        }
                                    }))
                            });
                        if has_children {
                            row = row.child(
                                div()
                                    .id(("chapter-fold", i))
                                    .w(px(18.))
                                    .h_full()
                                    .flex_none()
                                    .flex()
                                    .justify_center()
                                    .items_center()
                                    .cursor_pointer()
                                    .text_color(c.muted)
                                    .on_click(cx.listener(move |r, _, _, cx| {
                                        cx.stop_propagation();
                                        r.toggle_chapter(i, cx);
                                    }))
                                    .child(super::header::symbol(
                                        if chapters.collapsed.contains(&i) {
                                            "\u{e76c}"
                                        } else {
                                            "\u{e70d}"
                                        },
                                        9.,
                                        c.muted,
                                    )),
                            );
                        } else {
                            row = row.child(div().w(px(18.)).flex_none());
                        }
                        let title = entry.title.clone();
                        let tip = title.clone();
                        row.child(
                            div()
                                .id(("chapter-title", i))
                                .flex()
                                .items_center()
                                .h_full()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .tooltip(move |_, cx| cx.new(|_| ChapterTip(tip.clone(), c)).into())
                                .child(super::file_labels::title(title, 13.).flex_1().min_w_0())
                                .when(external, |d| {
                                    d.child(super::header::symbol("\u{e8a7}", 10., c.muted))
                                })
                                .when_some(target, |d, target| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .text_size(crate::typography::CAPTION)
                                            .text_color(if active == Some(i) {
                                                c.accent
                                            } else {
                                                c.muted
                                            })
                                            .child((target.page + 1).to_string()),
                                    )
                                }),
                        )
                    })
                    .collect()
            }),
        );
        div()
            .w_full()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(ScrollBar::list(
                "outline-scrollbar",
                &self.outline.scroll,
                c.muted,
                list,
            ))
            .when(chapters.outline.truncated, |d| {
                d.child(message(tr("仅列出前 8192 项").into()))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Chapters;
    use crate::pdf::outline::{Outline, OutlineEntry};

    #[test]
    fn navigation_segments_fit_complete_labels_or_use_icons() {
        assert!(super::navigation_labels_fit(224., 25.));
        assert!(!super::navigation_labels_fit(224., 60.));
        assert!(super::navigation_labels_fit(359., 73.));
        assert!(!super::navigation_labels_fit(359., 73.1));
    }

    fn chapters(depths: &[usize]) -> Chapters {
        Chapters::new(Outline {
            entries: depths
                .iter()
                .map(|&depth| OutlineEntry {
                    title: String::new(),
                    depth,
                    open: true,
                    uri: None,
                    target: None,
                })
                .collect(),
            truncated: false,
        })
    }

    #[test]
    fn long_jumps_follow_the_visible_chapter_once_without_opening_folded_branches() {
        let mut tree = chapters(&[0, 1, 2, 0, 1, 1, 0]);
        tree.set_all_expanded(false);
        assert_eq!(tree.follow(Some(0)), Some(0));
        assert_eq!(tree.follow(Some(2)), None);
        assert_eq!(tree.follow(Some(6)), Some(2));
        assert_eq!(tree.follow(Some(6)), None);
        assert_eq!(tree.follow(Some(4)), Some(1));
        assert_eq!(tree.follow(Some(5)), None);
        assert_eq!(tree.visible, [0, 3, 6]);
        tree.toggle(3);
        assert_eq!(tree.follow(Some(5)), Some(3));
        assert_eq!(tree.follow(None), None);
        assert_eq!(tree.follow(Some(0)), Some(0));
    }

    #[test]
    fn top_margin_belongs_to_the_heading_that_starts_the_page() {
        let mut tree = chapters(&[0, 0, 1]);
        tree.page_order = vec![(0, 0), (1, 1), (1, 2)];
        tree.anchors.insert(1, vec![(0.09, 1), (0.42, 2)]);
        assert_eq!(tree.chapter_at(1, 0.), Some(1));
        assert_eq!(tree.chapter_at(1, 0.6), Some(2));
        tree.anchors.insert(1, vec![(0.45, 1), (0.74, 2)]);
        assert_eq!(tree.chapter_at(1, 0.01), Some(0));
    }

    #[test]
    fn initial_visibility_respects_nested_pdf_outline_counts() {
        let mut outline = chapters(&[0, 1, 2, 0]).outline;
        outline.entries[0].open = false;
        outline.entries[1].open = false;
        let mut tree = Chapters::new(outline);
        assert_eq!(tree.visible, [0, 3]);
        tree.toggle(0);
        assert_eq!(tree.visible, [0, 1, 3]);
        tree.toggle(1);
        assert_eq!(tree.visible, [0, 1, 2, 3]);
    }

    #[test]
    fn revealing_a_search_result_opens_only_its_ancestors() {
        let mut tree = chapters(&[0, 1, 2, 1, 2, 3, 0, 1]);
        tree.set_all_expanded(false);
        assert_eq!(tree.reveal(4), Some(3));
        assert_eq!(tree.visible, [0, 1, 3, 4, 6]);
        assert_eq!(tree.reveal(1), Some(1));
        assert_eq!(tree.reveal(8), None);
        assert_eq!(tree.visible, [0, 1, 3, 4, 6]);
    }

    #[test]
    fn bulk_folding_covers_nested_branches_and_preserves_the_chapter_index() {
        let mut tree = chapters(&[0, 1, 2, 3, 1, 0, 1, 0]);
        tree.toggle(2);
        tree.set_all_expanded(false);
        assert_eq!(tree.visible, [0, 5, 7]);
        assert_eq!(tree.visible[tree.visible_row(3)], 0);
        assert_eq!(tree.visible[tree.visible_row(6)], 5);
        tree.toggle(0);
        assert_eq!(tree.visible, [0, 1, 4, 5, 7]);
        tree.set_all_expanded(true);
        assert_eq!(tree.visible, (0..8).collect::<Vec<_>>());
        assert_eq!(tree.visible[tree.visible_row(3)], 3);
        assert!(tree.collapsed.is_empty());
        assert!(chapters(&[0, 0]).branches.is_empty());
    }

    #[test]
    fn empty_outline_falls_back_to_pages_without_overriding_other_tabs_or_errors() {
        use super::{NavigationTab, OutlinePanel};

        let empty = || {
            Ok(Outline {
                entries: Vec::new(),
                truncated: false,
            })
        };
        let non_empty = || {
            Ok(Outline {
                entries: vec![OutlineEntry {
                    title: "Chapter 1".into(),
                    depth: 0,
                    open: true,
                    uri: None,
                    target: None,
                }],
                truncated: false,
            })
        };

        let mut panel = OutlinePanel::default();
        assert!(panel.apply_loaded(empty()));
        assert_eq!(panel.tab, NavigationTab::Pages);

        let mut panel = OutlinePanel::default();
        assert!(!panel.apply_loaded(non_empty()));
        assert_eq!(panel.tab, NavigationTab::Outline);

        for tab in [NavigationTab::Bookmarks, NavigationTab::Annotations] {
            let mut panel = OutlinePanel {
                tab,
                ..OutlinePanel::default()
            };
            assert!(!panel.apply_loaded(empty()));
            assert_eq!(panel.tab, tab);
        }

        let mut panel = OutlinePanel::default();
        assert!(!panel.apply_loaded(Err("failed".into())));
        assert_eq!(panel.tab, NavigationTab::Outline);
    }
}
