use super::*;
use crate::pdf::outline::OutlineEntry;
use crate::session::same_path;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum Mode {
    Commands,
    Files,
    Chapters,
}

impl Mode {
    fn hint(self) -> &'static str {
        match self {
            Self::Commands => "命令、页码或缩放比例（如 125%）",
            Self::Files => "按文件名或路径搜索标签页和最近文档",
            Self::Chapters => "输入章节标题或上级目录关键词",
        }
    }
}

#[derive(Clone, Copy)]
enum FileSource {
    Tab {
        id: EntityId,
        dirty: bool,
        split: bool,
    },
    Recent(Option<ReadingPosition>),
}

#[derive(Clone)]
enum Row {
    Action(Item),
    File { path: PathBuf, source: FileSource },
    // Use indices so the virtualized list only clones visible titles, even on large manuals.
    Chapter { index: usize, parent: Option<usize> },
}

#[derive(Clone, Copy)]
struct PickerLayout {
    width: Pixels,
    top: Pixels,
    row_height: Pixels,
    visible_rows: usize,
    show_group: bool,
}

impl PickerLayout {
    fn new(view: Size<Pixels>, rem: Pixels, mode: Mode, rows: &[Row]) -> Self {
        let width = (view.width - px(32.)).min((rem * 36.).max(px(550.)));
        let top = (view.height * 0.12).clamp(px(42.), px(96.));
        let chrome = (rem * 5. + px(24.)).max(px(126.));
        let height = (view.height - top - chrome).clamp(px(60.), px(392.));
        let two_lines = mode == Mode::Files
            || (mode == Mode::Chapters
                && rows.iter().any(|row| {
                    matches!(
                        row,
                        Row::Chapter {
                            parent: Some(_),
                            ..
                        }
                    )
                }));
        let row_height = if two_lines {
            (rem * 3.1).max(px(46.))
        } else {
            (rem * 1.9).max(px(32.))
        };
        Self {
            width,
            top,
            row_height,
            visible_rows: ((height / row_height) as usize).max(1),
            show_group: width >= rem * 27.,
        }
    }
}

fn chapter_matches<'a>(
    entries: &'a [OutlineEntry],
    query: &str,
) -> impl Iterator<Item = (usize, Option<usize>)> + use<'a> {
    // Each term only needs its shallowest matching ancestor. This keeps a
    // deep outline linear in the number of entries, even for a folded tree.
    let mut terms: Vec<_> = query
        .split_whitespace()
        .map(|term| (term.to_lowercase(), None))
        .collect();
    let mut ancestors: Vec<usize> = Vec::new();
    entries
        .iter()
        .enumerate()
        .filter_map(move |(index, entry)| {
            ancestors.truncate(entry.depth);
            let parent = ancestors.last().copied();
            ancestors.push(index);
            if !terms.is_empty() {
                let title = entry.title.to_lowercase();
                let mut direct = false;
                for (term, depth) in &mut terms {
                    if depth.is_some_and(|d| d >= entry.depth) {
                        *depth = None;
                    }
                    if title.contains(term.as_str()) {
                        depth.get_or_insert(entry.depth);
                        direct = true;
                    }
                }
                // A parent match alone should not flood the list with all of its descendants.
                if !direct || terms.iter().any(|(_, depth)| depth.is_none()) {
                    return None;
                }
            }
            Some((index, parent))
        })
}

fn file_query(query: &str) -> String {
    let query = query.trim();
    // Windows "Copy as path" includes the surrounding quotes.
    query
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(query)
        .to_lowercase()
        .replace('\\', "/")
}

fn file_rank(path: &Path, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name == query || name.strip_suffix(".pdf") == Some(query) {
        return Some(0);
    }
    if name.starts_with(query) {
        return Some(1);
    }
    if query.split_whitespace().all(|term| name.contains(term)) {
        return Some(2);
    }
    let path = path.to_string_lossy().to_lowercase().replace('\\', "/");
    query
        .split_whitespace()
        .all(|term| path.contains(term))
        .then_some(3)
}

// Centering an item in an even number of rows leaves two half-visible
// neighbours. Only scroll when needed and align the edge we crossed.
pub(in crate::ui) fn list_edge(key: &str) -> ScrollStrategy {
    if matches!(key, "up" | "pageup" | "home") {
        ScrollStrategy::Top
    } else {
        ScrollStrategy::Bottom
    }
}

pub(in crate::ui) fn next_index(
    key: &str,
    current: usize,
    count: usize,
    step: usize,
) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let current = current.min(last);
    Some(match key {
        "up" => current.checked_sub(1).unwrap_or(last),
        "down" => (current + 1) % count,
        "pageup" => current.saturating_sub(step),
        "pagedown" => current.saturating_add(step).min(last),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

impl Reader {
    pub(super) fn picker_shortcut(&self, key: &Keystroke, typing: bool) -> Option<Mode> {
        let bound = |action| self.prefs.shortcuts.matches_in_context(action, key, typing);
        if bound(ShortcutAction::ToggleCommandPalette) {
            Some(Mode::Commands)
        } else if bound(ShortcutAction::QuickOpen) {
            Some(Mode::Files)
        } else if self.count > 0 && !self.opening && bound(ShortcutAction::SearchOutline) {
            Some(Mode::Chapters)
        } else {
            None
        }
    }

    pub(in crate::ui) fn open_palette(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.toggle_picker(Mode::Commands, w, cx);
    }

    pub(in crate::ui) fn quick_open(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.toggle_picker(Mode::Files, w, cx);
    }

    pub(in crate::ui) fn chapter_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.count > 0 && !self.opening {
            self.toggle_picker(Mode::Chapters, w, cx);
        }
    }

    fn close_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.palette.mode = None;
        self.restore_tab_focus(w, cx);
        cx.notify();
    }

    pub(super) fn toggle_picker(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        if self.palette.mode == Some(mode) {
            self.close_picker(w, cx);
            return;
        }
        if !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        match mode {
            Mode::Files => self.refresh_shared_data(cx),
            Mode::Chapters => self.request_outline(cx),
            Mode::Commands => {}
        }
        self.palette.mode = Some(mode);
        self.palette.selected = 0;
        self.palette.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.palette.input.update(cx, |input, cx| {
            input.clear(cx);
            input.set_hint(mode.hint(), cx);
        });
        w.focus(&self.palette.input.focus_handle(cx));
        cx.notify();
    }

    fn picker_rows(&self, mode: Mode, cx: &Context<Self>) -> Vec<Row> {
        let query = self.palette.input.read(cx).value().trim();
        match mode {
            Mode::Commands => self.commands(cx).into_iter().map(Row::Action).collect(),
            Mode::Chapters => {
                let Ok(entries) = self.outline.entries() else {
                    return Vec::new();
                };
                chapter_matches(entries, query)
                    .filter(|&(index, _)| entries[index].target.is_some())
                    .map(|(index, parent)| Row::Chapter { index, parent })
                    .collect()
            }
            Mode::Files => {
                let query = file_query(query);
                let workspace = self.workspace.upgrade();
                let tabs = workspace.iter().flat_map(|ws| ws.read(cx).tab_paths());
                let mut matches = Vec::new();
                for (tab, path, dirty) in tabs.clone() {
                    if let Some(rank) = file_rank(path, &query) {
                        let id = tab.entity_id();
                        let current = id == cx.entity_id();
                        // The active Reader is already borrowed by the picker.
                        let split =
                            !current && self.ready_for_split() && tab.read(cx).ready_for_split();
                        // Prefer another open tab over the already focused document.
                        matches.push((
                            (rank, current),
                            Row::File {
                                path: path.to_path_buf(),
                                source: FileSource::Tab { id, dirty, split },
                            },
                        ));
                    }
                }
                for entry in &self.session.recent {
                    if let Some(rank) = file_rank(&entry.path, &query)
                        && !tabs
                            .clone()
                            .any(|(_, open, _)| same_path(open, &entry.path))
                    {
                        matches.push((
                            (rank, false),
                            Row::File {
                                path: entry.path.clone(),
                                source: FileSource::Recent(
                                    entry.position.filter(|_| self.prefs.remember_position),
                                ),
                            },
                        ));
                    }
                }
                matches.sort_by_key(|(rank, _)| *rank);
                matches.into_iter().map(|(_, row)| row).collect()
            }
        }
    }

    fn accept_result(
        &mut self,
        row: &Row,
        side_by_side: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_picker(w, cx);
        match row {
            Row::Action(item) => self.run_command(item.0, w, cx),
            Row::File {
                source: FileSource::Tab { id, split, .. },
                ..
            } => {
                if *split && side_by_side {
                    cx.emit(TabRequest::SplitRight(*id));
                } else {
                    cx.emit(TabRequest::Activate(*id));
                }
            }
            Row::File { path, .. } => self.open(path.clone(), w, cx),
            Row::Chapter { index: i, .. } => {
                let Some(target) = self
                    .outline
                    .entries()
                    .ok()
                    .and_then(|es| es.get(*i))
                    .and_then(|e| e.target)
                else {
                    return;
                };
                if side_by_side {
                    self.open_reference_target(reference::ReferenceTarget::Link(target), w, cx);
                } else {
                    self.outline.reveal(*i);
                    self.dismiss_search_overlay(w);
                    self.follow_link(
                        target,
                        links::LinkPane::Document { chapter: Some(*i) },
                        w,
                        cx,
                    );
                }
            }
        }
    }

    pub(super) fn picker_key(
        &mut self,
        mode: Mode,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &e.keystroke;
        if self.palette.input.read(cx).is_composing() {
            return true;
        }
        let bound = |action| self.prefs.shortcuts.matches_in_context(action, key, true);
        let command = if bound(ShortcutAction::OpenPdf) {
            Some(Open)
        } else if self.count > 0 && bound(ShortcutAction::Find) {
            Some(Find)
        } else if self.count > 0 && bound(ShortcutAction::FindInTabs) {
            Some(FindInTabs)
        } else {
            None
        };
        if let Some(next) = self.picker_shortcut(key, true) {
            if !e.is_held {
                self.toggle_picker(next, w, cx);
            }
        } else if let Some(command) = command {
            if !e.is_held {
                self.run_command(command, w, cx);
            }
        } else {
            match key.key.as_str() {
                "escape" | "tab" => self.close_picker(w, cx),
                "enter" => {
                    let rows = self.picker_rows(mode, cx);
                    let selected = self.palette.selected.min(rows.len().saturating_sub(1));
                    if !e.is_held
                        && let Some(row) = rows.get(selected)
                    {
                        self.accept_result(row, key.modifiers.shift, w, cx);
                    }
                }
                k @ ("up" | "down" | "pageup" | "pagedown" | "home" | "end") => {
                    let rows = self.picker_rows(mode, cx);
                    let layout = PickerLayout::new(w.viewport_size(), w.rem_size(), mode, &rows);
                    if let Some(index) =
                        next_index(k, self.palette.selected, rows.len(), layout.visible_rows)
                    {
                        self.palette.selected = index;
                        self.palette.scroll.scroll_to_item(index, list_edge(k));
                        cx.notify();
                    }
                }
                _ => return true,
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        true
    }

    fn result_row(
        &self,
        row: Row,
        i: usize,
        selected: bool,
        c: Colors,
        layout: PickerLayout,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let mut d = div()
            .id(("picker-row", i))
            .w_full()
            .h(layout.row_height)
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .border_1()
            .border_color(transparent_black())
            .rounded(px(6.))
            .cursor_pointer()
            .when(selected, |d| d.bg(c.selected))
            .hover(move |d| {
                if selected {
                    d.border_color(c.accent)
                } else {
                    d.bg(c.panel)
                }
            })
            .active(move |d| d.bg(c.selected));
        let detail = |text: String| {
            div()
                .flex_none()
                .text_size(rems(11. / 16.))
                .text_color(c.muted)
                .child(text)
        };
        d = match &row {
            Row::Action(Item(_, group, label, key)) => {
                let tip = format!("{group} · {label}");
                d.tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(tip.clone(), c)).into())
                    .when(layout.show_group, |d| {
                        d.child(detail((*group).into()).w(rems(
                            if crate::i18n::language().is_english() {
                                5.
                            } else {
                                3.
                            },
                        )))
                    })
                    .child(
                        crate::ui::file_labels::title(label.clone(), 13.)
                            .min_w_0()
                            .flex_1(),
                    )
                    .when(!key.is_empty(), |d| {
                        d.child(
                            detail(key.clone())
                                .px(px(6.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(c.line)
                                .bg(c.panel),
                        )
                    })
            }
            Row::File { path, source } => {
                let tip = path.display().to_string();
                let file = d
                    .tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(tip.clone(), c)).into())
                    .child(header::symbol(
                        "\u{e8a5}",
                        15.,
                        if matches!(source, FileSource::Tab { .. }) {
                            c.accent
                        } else {
                            c.muted
                        },
                    ))
                    .child(crate::ui::file_details(path, c.muted));
                match *source {
                    FileSource::Tab { id, dirty, split } => file
                        .when(dirty, |d| {
                            d.child(div().flex_none().size(px(6.)).rounded_full().bg(c.accent))
                        })
                        .child(detail(
                            tr(if id == cx.entity_id() {
                                "当前标签"
                            } else {
                                "已打开"
                            })
                            .into(),
                        ))
                        .when(split, |d| {
                            d.child(
                                div()
                                    .id(("picker-split", i))
                                    .flex_none()
                                    .size(px(28.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.))
                                    .text_color(c.muted)
                                    .hover(move |d| d.bg(c.paper).text_color(c.accent))
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| tabs::HeaderTip(tr("在右侧分栏阅读").into(), c))
                                            .into()
                                    })
                                    .on_click(cx.listener(move |r, _, w, cx| {
                                        cx.stop_propagation();
                                        r.close_picker(w, cx);
                                        cx.emit(TabRequest::SplitRight(id));
                                    }))
                                    .child(crate::icons::icon("\u{e8f1}", 14.)),
                            )
                        }),
                    FileSource::Recent(Some(position)) => {
                        file.child(welcome::reading_progress(position, c))
                    }
                    FileSource::Recent(None) => file.child(detail(tr("最近打开").into())),
                }
            }
            Row::Chapter { index, parent } => {
                if let Ok(entries) = self.outline.entries()
                    && let Some(entry) = entries.get(*index)
                    && let Some(target) = entry.target
                {
                    let parent = parent
                        .and_then(|i| entries.get(i))
                        .map(|e| e.title.clone())
                        .filter(|s| !s.trim().is_empty());
                    let tip = match &parent {
                        Some(parent) => format!("{parent}  ›  {}", entry.title),
                        None => entry.title.clone(),
                    };
                    d.tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(tip.clone(), c)).into())
                        .child(header::symbol("\u{e8fd}", 13., c.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .line_height(relative(1.3))
                                .child(crate::ui::file_labels::title(entry.title.clone(), 13.))
                                .when_some(parent, |d, parent| {
                                    d.child(
                                        crate::ui::file_labels::title(parent, 11.)
                                            .text_color(c.muted),
                                    )
                                }),
                        )
                        .child(detail(format!("{}", target.page + 1)))
                } else {
                    d
                }
            }
        };
        d.on_click(cx.listener(move |r, e: &ClickEvent, w, cx| {
            r.accept_result(&row, e.modifiers().shift, w, cx)
        }))
    }

    pub(in crate::ui) fn palette_panel(
        &self,
        mode: Mode,
        c: Colors,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let rows = self.picker_rows(mode, cx);
        let count = rows.len();
        let selected = self.palette.selected.min(count.saturating_sub(1));
        let viewport = w.viewport_size();
        let layout = PickerLayout::new(viewport, w.rem_size(), mode, &rows);
        let width = layout.width;
        let split_hint = match rows.get(selected) {
            Some(Row::Chapter { .. }) => Some(tr("Shift+Enter 在参考页打开")),
            Some(Row::File {
                source: FileSource::Tab { split: true, .. },
                ..
            }) => Some(tr("Shift+Enter 右侧分栏")),
            _ => None,
        };
        let list = uniform_list(
            "picker-list",
            count,
            cx.processor(move |r, range: Range<usize>, _, cx| {
                range
                    .map(|i| r.result_row(rows[i].clone(), i, i == selected, c, layout, cx))
                    .collect()
            }),
        )
        .w_full()
        .track_scroll(self.palette.scroll.clone())
        .h(layout.row_height * count.min(layout.visible_rows));
        let anchor = match mode {
            Mode::Chapters => &self.anchors.chapters,
            Mode::Commands => &self.anchors.palette,
            Mode::Files => &self.anchors.recent,
        }
        .clone();
        c.popup()
            .absolute()
            .left((viewport.width - width) * 0.5)
            .top(layout.top)
            .w(width)
            .occlude()
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(move |r, e: &MouseDownEvent, w, cx| {
                if r.focus_mode || !anchor.get().contains(&e.position) {
                    r.close_picker(w, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(c.hairline())
                    .child(header::symbol("\u{e721}", 15., c.accent))
                    .child(div().min_w_0().flex_1().child(self.palette.input.clone()))
                    .child(self.header_button(
                        ("close-picker", "\u{e711}", tr("关闭（Esc）")),
                        None,
                        false,
                        c,
                        Self::close_picker,
                        cx,
                    )),
            )
            .when(count > 0, |d| {
                d.child(
                    div()
                        .relative()
                        .p(px(5.))
                        .when(count > layout.visible_rows, |d| d.pr(px(12.)))
                        .child(list)
                        .child(crate::ui::ScrollBar::for_list(
                            "picker-scrollbar",
                            &self.palette.scroll,
                            c.muted,
                        )),
                )
            })
            .when(count == 0, |d| {
                let query = self.palette.input.read(cx).value().trim();
                let numeric_hint;
                let label = match mode {
                    Mode::Files => tr("没有匹配的文档"),
                    Mode::Chapters => match self.outline.entries() {
                        Err(message) => message,
                        Ok(entries) if entries.iter().all(|e| e.target.is_none()) => {
                            tr("没有可跳转的目录项")
                        }
                        _ => tr("没有匹配的章节"),
                    },
                    Mode::Commands if self.count > 0 && numeric_input(query) => {
                        numeric_hint = crate::tr_format!(
                            "请输入 1 至 {} 之间的页码，或 {}% 至 {}% 之间的整数缩放比例。",
                            "Enter a page from 1 to {} or a whole-number zoom from {}% to {}%.",
                            self.count,
                            Zoom::MIN_PERCENT,
                            Zoom::MAX_PERCENT
                        );
                        &numeric_hint
                    }
                    Mode::Commands => tr("没有匹配的命令"),
                };
                d.child(
                    div()
                        .px_3()
                        .py(px(24.))
                        .text_center()
                        .text_color(c.muted)
                        .child(label.to_owned()),
                )
            })
            .when(count > 0, |d| {
                d.child(
                    div()
                        .px_3()
                        .py(px(6.))
                        .flex()
                        .gap_3()
                        .rounded_b(px(9.))
                        .bg(c.panel)
                        .border_t_1()
                        .border_color(c.hairline())
                        .text_size(rems(11. / 16.))
                        .text_color(c.muted)
                        .child(div().flex_1().child(format!(
                            "{} / {}",
                            (self.palette.selected + 1).min(count),
                            count
                        )))
                        .when(split_hint.is_none() || width > w.rem_size() * 26., |d| {
                            d.child(tr("↑↓ 选择"))
                        })
                        .child(tr("Enter 确认"))
                        .when_some(split_hint, |d, hint| {
                            d.child(if width < w.rem_size() * 23. {
                                "Shift+Enter"
                            } else {
                                hint
                            })
                        }),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Mode, OutlineEntry, PickerLayout, Row, chapter_matches, file_query, file_rank, next_index,
    };
    use gpui::{px, size};
    use std::path::Path;

    #[test]
    fn paging_uses_the_number_of_whole_rows_that_fit_in_the_picker() {
        let view = size(px(550.), px(400.));
        let rem = px(16. * (96. / 72.) * (16. / 13.)); // 16 pt, as in typography::apply_size.
        let actions = PickerLayout::new(view, rem, Mode::Commands, &[]);
        assert_eq!(
            PickerLayout::new(view, px(26.), Mode::Commands, &[]).visible_rows,
            4
        );
        assert!(!actions.show_group);
        assert_eq!(actions.visible_rows, 3);
        let page = actions.visible_rows;
        assert_eq!(next_index("pagedown", 0, 22, page), Some(3));
        assert_eq!(next_index("pageup", 3, 22, page), Some(0));
        assert_eq!(next_index("pagedown", 20, 22, page), Some(21));
        let rows = [Row::Chapter {
            index: 1,
            parent: Some(0),
        }];
        let chapters = PickerLayout::new(view, rem, Mode::Chapters, &rows);
        assert_eq!(chapters.visible_rows, 2);
        let wide = PickerLayout::new(size(px(1080.), px(760.)), px(16.), Mode::Commands, &[]);
        assert!(wide.show_group && wide.visible_rows > page);
    }

    #[test]
    fn file_ranking_prioritizes_names_and_can_disambiguate_by_folder() {
        let file = Path::new("Design/图纸/Manual 02.pdf");
        assert_eq!(file_rank(file, "manual 02"), Some(0));
        assert_eq!(file_rank(file, "man"), Some(1));
        assert_eq!(file_rank(file, "02 manu"), Some(2));
        assert_eq!(file_rank(file, "design/图纸 02"), Some(3));
        assert_eq!(file_rank(file, "03"), None);
        let pasted = file_query(r#" "Design\图纸\Manual 02.pdf" "#);
        assert_eq!(pasted, "design/图纸/manual 02.pdf");
        assert_eq!(file_rank(file, &pasted), Some(3));
        assert_eq!(file_query("manual's text"), "manual's text");
    }

    #[test]
    fn outline_search_uses_folded_ancestors_without_leaking_into_siblings() {
        let entries: Vec<_> = [
            (0, "语言"),
            (1, "Rust"),
            (2, "类型"),
            (3, "Examples"),
            (1, "Go"),
            (2, "Examples"),
            (0, "Rust Examples"),
        ]
        .into_iter()
        .map(|(depth, title)| OutlineEntry {
            depth,
            title: title.into(),
            open: false,
            target: None,
            uri: None,
        })
        .collect();
        let matches = |query| chapter_matches(&entries, query).collect::<Vec<_>>();
        assert_eq!(matches("").len(), entries.len());
        assert_eq!(matches("语言"), [(0, None)]);
        assert_eq!(matches("RUST examples"), [(3, Some(2)), (6, None)]);
        assert_eq!(matches("examples 语言 rust"), [(3, Some(2))]);
        assert_eq!(matches("go examples"), [(5, Some(4))]);
        assert!(matches("Go 类型").is_empty());
        assert!(matches("语言 rust go").is_empty());
    }

    #[test]
    fn selection_wraps_and_recovers_when_a_tab_disappears() {
        assert_eq!(next_index("up", 0, 3, 3), Some(2));
        assert_eq!(next_index("down", 2, 3, 3), Some(0));
        assert_eq!(next_index("pagedown", 0, 2, 3), Some(1));
        assert_eq!(next_index("up", 12, 4, 3), Some(2));
        assert_eq!(next_index("end", 0, 0, 3), None);
    }
}
