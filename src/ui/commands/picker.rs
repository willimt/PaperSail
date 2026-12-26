use super::*;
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
            Self::Commands => "搜索命令，或输入页码、缩放比例（如 125%）",
            Self::Files => "按文件名或路径搜索标签页和最近文档",
            Self::Chapters => "输入章节标题搜索目录",
        }
    }
}

#[derive(Clone)]
enum Row {
    Action(Item),
    File {
        path: PathBuf,
        tab: Option<EntityId>,
        dirty: bool,
    },
    // Use indices so the virtualized list only clones visible titles, even on large manuals.
    Chapter(usize),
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

pub(in crate::ui) fn next_index(key: &str, current: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let current = current.min(last);
    Some(match key {
        "up" => current.checked_sub(1).unwrap_or(last),
        "down" => (current + 1) % count,
        "pageup" => current.saturating_sub(6),
        "pagedown" => (current + 6).min(last),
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
                let query = query.to_lowercase();
                let Ok(entries) = self.outline.entries() else {
                    return Vec::new();
                };
                entries
                    .iter()
                    .enumerate()
                    .filter_map(|(i, entry)| {
                        entry.target?;
                        if !query.is_empty() {
                            let title = entry.title.to_lowercase();
                            if !query.split_whitespace().all(|term| title.contains(term)) {
                                return None;
                            }
                        }
                        Some(Row::Chapter(i))
                    })
                    .collect()
            }
            Mode::Files => {
                let query = query.to_lowercase().replace('\\', "/");
                let workspace = self.workspace.upgrade();
                let tabs = workspace.iter().flat_map(|ws| ws.read(cx).tab_paths());
                let mut matches = Vec::new();
                for (id, path, dirty) in tabs.clone() {
                    if let Some(rank) = file_rank(path, &query) {
                        // Prefer another open tab over the already focused document.
                        matches.push((
                            (rank, id == cx.entity_id()),
                            Row::File {
                                path: path.to_path_buf(),
                                tab: Some(id),
                                dirty,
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
                                tab: None,
                                dirty: false,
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
        reference: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_picker(w, cx);
        match row {
            Row::Action(item) => self.run_command(item.0, w, cx),
            Row::File { tab: Some(id), .. } => cx.emit(TabRequest::Activate(*id)),
            Row::File { path, .. } => self.open(path.clone(), w, cx),
            Row::Chapter(i) => {
                let Some(target) = self
                    .outline
                    .entries()
                    .ok()
                    .and_then(|es| es.get(*i))
                    .and_then(|e| e.target)
                else {
                    return;
                };
                if reference {
                    self.open_reference_target(reference::ReferenceTarget::Link(target), w, cx);
                } else {
                    self.outline.reveal(*i);
                    if w.viewport_size().width < px(820.) {
                        self.dismiss_overlay_sidebar(w);
                        self.search.results_open = false;
                    }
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
                    if let Some(index) =
                        next_index(k, self.palette.selected, self.picker_rows(mode, cx).len())
                    {
                        self.palette.selected = index;
                        self.palette
                            .scroll
                            .scroll_to_item(index, ScrollStrategy::Center);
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
        height: Pixels,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let mut d = div()
            .id(("picker-row", i))
            .w_full()
            .h(height)
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .border_1()
            .border_color(transparent_black())
            .rounded(px(5.))
            .cursor_pointer()
            .when(selected, |d| d.bg(c.selection_background(0.14)))
            .hover(move |d| d.border_color(c.accent.opacity(0.45)));
        let detail = |text: String| {
            div()
                .flex_none()
                .text_size(rems(11. / 16.))
                .text_color(c.muted)
                .child(text)
        };
        let title = |text: String| {
            div()
                .min_w_0()
                .flex_1()
                .truncate()
                .text_size(rems(13. / 16.))
                .child(text)
        };
        d = match &row {
            Row::Action(Item(_, group, label, key)) => d
                .child(
                    detail((*group).into()).w(rems(if crate::i18n::language().is_english() {
                        5.
                    } else {
                        3.
                    })),
                )
                .child(title(label.clone()))
                .when(!key.is_empty(), |d| {
                    d.child(
                        detail(key.clone())
                            .px(px(5.))
                            .rounded_sm()
                            .border_1()
                            .border_color(c.line)
                            .bg(c.panel),
                    )
                }),
            Row::File { path, tab, dirty } => {
                let tip = path.display().to_string();
                let label = match tab {
                    Some(id) if *id == cx.entity_id() => tr("当前标签"),
                    Some(_) => tr("已打开"),
                    None => tr("最近打开"),
                };
                d.tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(tip.clone(), c)).into())
                    .child(header::symbol(
                        "\u{e8a5}",
                        15.,
                        if tab.is_some() { c.accent } else { c.muted },
                    ))
                    .child(welcome::file_details(path, c))
                    .when(*dirty, |d| {
                        d.child(div().size(px(6.)).rounded_full().bg(c.accent))
                    })
                    .child(detail(label.into()))
            }
            Row::Chapter(index) => {
                if let Some(entry) = self
                    .outline
                    .entries()
                    .ok()
                    .and_then(|entries| entries.get(*index))
                    && let Some(target) = entry.target
                {
                    let tip = entry.title.clone();
                    d.tooltip(move |_, cx| cx.new(|_| tabs::HeaderTip(tip.clone(), c)).into())
                        .child(
                            div()
                                .pl(px(10. * entry.depth.min(6) as f32))
                                .child(header::symbol("\u{e8f1}", 13., c.muted)),
                        )
                        .child(title(entry.title.clone()))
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
        let width = (viewport.width - px(32.)).min((w.rem_size() * 36.).max(px(550.)));
        let top = (viewport.height * 0.12).clamp(px(42.), px(96.));
        let chrome = (w.rem_size() * 5. + px(24.)).max(px(126.));
        let height = (viewport.height - top - chrome).clamp(px(60.), px(392.));
        let row_height = if mode == Mode::Files {
            (w.rem_size() * 3.1).max(px(46.))
        } else {
            (w.rem_size() * 1.9).max(px(32.))
        };
        let list = uniform_list(
            "picker-list",
            count,
            cx.processor(move |r, range: Range<usize>, _, cx| {
                range
                    .map(|i| r.result_row(rows[i].clone(), i, i == selected, c, row_height, cx))
                    .collect()
            }),
        )
        .w_full()
        .track_scroll(self.palette.scroll.clone())
        .h((row_height * count as f32).min(height));
        let anchor = match mode {
            Mode::Chapters => &self.anchors.chapters,
            Mode::Commands => &self.anchors.palette,
            Mode::Files => &self.anchors.recent,
        }
        .clone();
        c.popup()
            .absolute()
            .left((viewport.width - width) * 0.5)
            .top(top)
            .w(width)
            .rounded(px(9.))
            .occlude()
            .flex()
            .flex_col()
            .shadow_lg()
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
                    .border_color(c.line)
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
            .when(count > 0, |d| d.child(div().p_1().child(list)))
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
                        .py_4()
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
                        .border_t_1()
                        .border_color(c.line)
                        .text_size(rems(11. / 16.))
                        .text_color(c.muted)
                        .child(div().flex_1().child(format!(
                            "{} / {}",
                            (self.palette.selected + 1).min(count),
                            count
                        )))
                        .when(mode != Mode::Chapters || width > w.rem_size() * 23., |d| {
                            d.child(tr("↑↓ 选择"))
                        })
                        .child(tr("Enter 确认"))
                        .when(mode == Mode::Chapters, |d| {
                            d.child(tr("Shift+Enter 在参考页打开"))
                        }),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{file_rank, next_index};
    use std::path::Path;

    #[test]
    fn file_ranking_prioritizes_names_and_can_disambiguate_by_folder() {
        let file = Path::new("Design/图纸/Manual 02.pdf");
        assert_eq!(file_rank(file, "manual 02"), Some(0));
        assert_eq!(file_rank(file, "man"), Some(1));
        assert_eq!(file_rank(file, "02 manu"), Some(2));
        assert_eq!(file_rank(file, "design/图纸 02"), Some(3));
        assert_eq!(file_rank(file, "03"), None);
    }

    #[test]
    fn selection_wraps_and_recovers_when_a_tab_disappears() {
        assert_eq!(next_index("up", 0, 3), Some(2));
        assert_eq!(next_index("down", 2, 3), Some(0));
        assert_eq!(next_index("pagedown", 0, 2), Some(1));
        assert_eq!(next_index("up", 12, 4), Some(2));
        assert_eq!(next_index("end", 0, 0), None);
    }
}
