use super::*;
use crate::{
    find_input::{FindInput, QueryChanged},
    pdf::{MAX_SEARCH_HITS, SearchBatch, SearchHit, SearchOptions},
    shortcuts::ShortcutAction,
    ui::{commands, header, search, welcome},
};
use std::time::{Duration, Instant};

// Keep one bounded set of results per tab, and schedule a short batch at a time
// so a long first PDF cannot starve the others or fill the entire hit budget.
struct Group {
    tab: EntityId,
    document: u64,
    path: PathBuf,
    pages: usize,
    scanned: usize,
    skipped: usize,
    limited: bool,
    hits: Vec<(usize, SearchHit)>,
}

impl Group {
    fn opened(tab: &DocumentTab, cx: &App) -> Option<Self> {
        let r = tab.reader.read(cx);
        if tab.pending_open || r.opening || r.unlock.is_some() || r.count == 0 {
            return None;
        }
        Some(Self {
            tab: tab.reader.entity_id(),
            document: r.document_id,
            path: tab.path.clone(),
            pages: r.count,
            scanned: 0,
            skipped: 0,
            limited: false,
            hits: Vec::new(),
        })
    }

    fn ready(&self) -> bool {
        self.scanned < self.pages && !self.limited
    }

    fn reader<'a>(&self, tabs: &'a [DocumentTab], cx: &'a App) -> Option<&'a Reader> {
        let r = tabs
            .iter()
            .find(|t| t.reader.entity_id() == self.tab)?
            .reader
            .read(cx);
        (r.document_id == self.document && !r.opening && r.unlock.is_none()).then_some(r)
    }

    fn append(&mut self, batch: Option<SearchBatch>) {
        let Some(batch) = batch.filter(|b| !b.is_empty()) else {
            self.skipped += self.pages - self.scanned;
            self.scanned = self.pages;
            return;
        };
        self.scanned += batch.len();
        for (page, result) in batch {
            match result {
                Ok(matches) => {
                    self.limited |= matches.truncated;
                    self.hits
                        .extend(matches.hits.into_iter().map(|hit| (page, hit)));
                }
                Err(_) => self.skipped += 1,
            }
        }
    }

    fn target(&self, index: usize) -> Option<(usize, usize, f32)> {
        let (page, hit) = self.hits.get(index)?;
        let start = self.hits.partition_point(|(p, _)| p < page);
        Some((*page, index - start, hit.rects.first()?.top))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Heading(usize),
    Hit(usize, usize),
}

fn result_rows(groups: &[Group]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (i, group) in groups.iter().enumerate() {
        if !group.hits.is_empty() {
            rows.push(Row::Heading(i));
            rows.extend((0..group.hits.len()).map(|j| Row::Hit(i, j)));
        }
    }
    rows
}

fn navigate(rows: &[Row], selected: Option<Row>, key: &str) -> Option<(usize, Row)> {
    let hits: Vec<_> = rows
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, row)| matches!(row, Row::Hit(..)))
        .collect();
    let current = hits
        .iter()
        .position(|(_, row)| Some(*row) == selected)
        .unwrap_or(0);
    let next = commands::next_index(key, current, hits.len())?;
    hits.get(next).copied()
}

fn switch_document(rows: &[Row], selected: Row, key: &str) -> Option<(usize, Row)> {
    let Row::Hit(group, _) = selected else {
        return None;
    };
    let first_hits: Vec<_> = rows
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, row)| matches!(row, Row::Hit(_, 0)))
        .collect();
    let current = first_hits
        .iter()
        .position(|(_, row)| *row == Row::Hit(group, 0))?;
    let next = commands::next_index(key, current, first_hits.len())?;
    first_hits.get(next).copied()
}

fn pending(groups: &[Group], start: usize) -> Option<usize> {
    (0..groups.len())
        .map(|i| (i + start) % groups.len())
        .find(|&i| groups[i].ready())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Follow {
    First,
    Keyboard(usize),
    Scrolled,
}

// Batches arrive out of order. Keep the default on the first listed hit,
// but keep the exact keyboard target in view if a preceding group grows.
fn refresh_selection(
    groups: &[Group],
    selected: &mut Option<Row>,
    follow: &mut Follow,
) -> Option<usize> {
    if selected.is_none() || *follow == Follow::First {
        *selected = groups
            .iter()
            .position(|g| !g.hits.is_empty())
            .map(|i| Row::Hit(i, 0));
        *follow = Follow::First;
        return None;
    }
    if let Follow::Keyboard(previous) = follow
        && let Some(Row::Hit(group, hit)) = *selected
    {
        let index = groups[..group]
            .iter()
            .filter(|g| !g.hits.is_empty())
            .map(|g| 1 + g.hits.len())
            .sum::<usize>()
            + 1
            + hit;
        if *previous != index {
            *previous = index;
            return Some(index);
        }
    }
    None
}

pub(super) struct GlobalSearch {
    input: Entity<FindInput>,
    query: String,
    options: SearchOptions,
    revision: u64,
    task: Option<Task<()>>,
    groups: Vec<Group>,
    unavailable: usize,
    // A row number would drift as earlier groups receive more results.
    selected: Option<Row>,
    follow: Follow,
    scroll: UniformListScrollHandle,
}

impl GlobalSearch {
    fn token(&self) -> (EntityId, u64) {
        (self.input.entity_id(), self.revision)
    }

    fn status(&self) -> String {
        let query = &self.query;
        if query.contains('\0') {
            return tr("查找文字包含无效字符").to_owned();
        }
        let mut status = if query.trim().is_empty() {
            tr("输入关键词后显示结果").to_owned()
        } else {
            let hits: usize = self.groups.iter().map(|g| g.hits.len()).sum();
            let documents = self.groups.iter().filter(|g| !g.hits.is_empty()).count();
            let suffix = if self.groups.iter().any(|g| g.limited) {
                "+"
            } else {
                ""
            };
            let running = self.groups.iter().any(Group::ready);
            let mut text = if hits == 0 && !running {
                tr("未找到匹配项").to_owned()
            } else {
                crate::tr_format!(
                    "{documents} 份文档 · {hits}{suffix} 处匹配",
                    "{documents} PDFs · {hits}{suffix} matches"
                )
            };
            if running {
                text.push_str(tr(" · 查找中"));
            }
            let skipped: usize = self.groups.iter().map(|g| g.skipped).sum();
            if skipped > 0 {
                text.push_str(&crate::tr_format!(
                    " · {skipped} 页未查找",
                    " · Pages skipped: {skipped}"
                ));
            }
            text
        };
        if self.unavailable > 0 {
            status.push_str(&crate::tr_format!(
                " · {} 份尚未打开或解锁",
                " · Loading or locked: {}",
                self.unavailable
            ));
        }
        status
    }
}

impl Workspace {
    pub(super) fn open_global_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_tab_menu(w, cx);
        let (query, options) = self.current().read(cx).tab_search_seed(cx);
        let input = cx.new(|cx| {
            let mut field = FindInput::with_hint(ShortcutAction::FindInTabs.label(), cx);
            field.set_value_at_top(&query, cx);
            field.select_all(cx);
            field
        });
        cx.subscribe(&input, |ws, input, _: &QueryChanged, cx| {
            if ws.global_search.as_ref().is_some_and(|s| s.input == input) {
                ws.restart_global_search(cx);
            }
        })
        .detach();
        w.focus(&input.focus_handle(cx));
        self.global_search = Some(GlobalSearch {
            input,
            query,
            options,
            revision: 0,
            task: None,
            groups: Vec::new(),
            unavailable: 0,
            selected: None,
            follow: Follow::First,
            scroll: UniformListScrollHandle::new(),
        });
        self.restart_global_search(cx);
    }

    fn dismiss_global_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.global_search.take().is_some() {
            self.current().read(cx).restore_tab_focus(w, cx);
            cx.notify();
        }
    }

    fn restart_global_search(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.global_search.as_mut() else {
            return;
        };
        // Dropping the GPUI task cancels its one outstanding PDF worker reply.
        state.task = None;
        state.revision += 1;
        state.groups.clear();
        state.selected = None;
        state.follow = Follow::First;
        state.scroll = UniformListScrollHandle::new();
        state.unavailable = 0;
        state.query = state.input.read(cx).value().to_owned();
        cx.notify();
        if state.query.trim().is_empty() || state.query.contains('\0') {
            return;
        }
        state
            .groups
            .extend(self.tabs.iter().filter_map(|tab| Group::opened(tab, cx)));
        state.unavailable = self.tabs.len() - state.groups.len();
        self.run_global_search(cx);
    }

    // Session tabs load one at a time. Include newly readable PDFs without
    // throwing away matches or moving a keyboard selection in another group.
    pub(super) fn include_loaded_tab(&mut self, reader: &Entity<Reader>, cx: &mut Context<Self>) {
        let Some(state) = self.global_search.as_mut() else {
            return;
        };
        if state.unavailable == 0 || state.groups.iter().any(|g| g.tab == reader.entity_id()) {
            return;
        }
        let Some(group) = self
            .tabs
            .iter()
            .find(|t| &t.reader == reader)
            .and_then(|tab| Group::opened(tab, cx))
        else {
            return;
        };
        let running = state.groups.iter().any(Group::ready);
        state.groups.push(group);
        state.unavailable -= 1;
        if !running {
            self.run_global_search(cx);
        }
        cx.notify();
    }

    fn run_global_search(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.global_search.as_mut() else {
            return;
        };
        let query = state.query.clone();
        let options = state.options;
        let limit = (MAX_SEARCH_HITS / self.tabs.len().max(1)).max(1);
        let token = state.token();
        let pause = cx.background_executor().timer(Duration::from_millis(180));
        state.task = Some(cx.spawn(async move |ws, cx| {
            pause.await;
            let mut next = 0;
            let mut refresh = Instant::now();
            loop {
                let Ok(Some((index, reply))) = ws.update(cx, |ws, cx| {
                    let state = ws.global_search.as_ref().filter(|s| s.token() == token)?;
                    let i = pending(&state.groups, next)?;
                    let group = &state.groups[i];
                    let reply = group.reader(&ws.tabs, cx).map(|r| {
                        r.worker.search_batch(
                            group.document,
                            group.scanned,
                            8,
                            query.clone(),
                            options,
                            limit.saturating_sub(group.hits.len()),
                        )
                    });
                    Some((i, reply))
                }) else {
                    return;
                };
                let result = match reply {
                    Some(rx) => rx.await.ok().and_then(Result::ok),
                    None => None,
                };
                let more = ws.update(cx, |ws, cx| {
                    let Some(state) = ws.global_search.as_mut().filter(|s| s.token() == token)
                    else {
                        return false;
                    };
                    let group = &mut state.groups[index];
                    if group.reader(&ws.tabs, cx).is_none() {
                        group.hits.clear();
                        group.append(None);
                        if matches!(state.selected, Some(Row::Hit(i, _)) if i == index) {
                            state.selected = None;
                        }
                    } else {
                        group.append(result);
                    }
                    let previous = state.selected;
                    if let Some(index) =
                        refresh_selection(&state.groups, &mut state.selected, &mut state.follow)
                    {
                        state.scroll.scroll_to_item(index, ScrollStrategy::Center);
                    }
                    let more = state.groups.iter().any(Group::ready);
                    if !more
                        || previous != state.selected
                        || refresh.elapsed() >= Duration::from_millis(70)
                    {
                        refresh = Instant::now();
                        cx.notify();
                    }
                    more
                });
                if !matches!(more, Ok(true)) {
                    return;
                }
                next = index + 1;
            }
        }));
    }

    fn accept_global_hit(&mut self, row: Row, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = &self.global_search else {
            return;
        };
        let Row::Hit(i, index) = row else { return };
        let Some(group) = state.groups.get(i) else {
            return;
        };
        if group.reader(&self.tabs, cx).is_none() {
            self.restart_global_search(cx);
            return;
        }
        let Some(target) = group.target(index) else {
            return;
        };
        let tab = group.tab;
        let options = state.options;
        let query = state.query.clone();
        self.dismiss_global_search(w, cx);
        self.activate_tab(tab, w, cx);
        self.current()
            .update(cx, |r, cx| r.open_tab_hit(&query, options, target, w, cx));
    }

    fn global_search_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = &mut self.global_search else {
            return;
        };
        if state.input.read(cx).is_composing() {
            return;
        }
        let k = &event.keystroke;
        let close = self.tabs.get(self.active).is_some_and(|t| {
            t.reader.read(cx).prefs.shortcuts.matches_in_context(
                ShortcutAction::FindInTabs,
                k,
                true,
            )
        });
        if close || matches!(k.key.as_str(), "escape" | "tab") {
            if !event.is_held {
                self.dismiss_global_search(w, cx);
            }
        } else if k.key == "enter" {
            if !event.is_held
                && let Some(row) = state.selected
            {
                self.accept_global_hit(row, w, cx);
            }
        } else if matches!(
            k.key.as_str(),
            "up" | "down" | "pageup" | "pagedown" | "home" | "end"
        ) {
            let rows = result_rows(&state.groups);
            let next = if crate::shortcuts::is_primary_modifier(&k.modifiers)
                && matches!(k.key.as_str(), "up" | "down")
            {
                state
                    .selected
                    .and_then(|selected| switch_document(&rows, selected, &k.key))
            } else {
                navigate(&rows, state.selected, &k.key)
            };
            if let Some((index, row)) = next {
                state.selected = Some(row);
                state.follow = Follow::Keyboard(index);
                state.scroll.scroll_to_item(index, ScrollStrategy::Center);
                cx.notify();
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn global_search_row(
        &self,
        row: Row,
        height: Pixels,
        c: Colors,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let state = self.global_search.as_ref()?;
        let base = div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .h(height)
            .px_2()
            .rounded_sm();
        match row {
            Row::Heading(i) => {
                let group = state.groups.get(i)?;
                let path = group.path.display().to_string();
                let suffix = if group.limited { "+" } else { "" };
                Some(
                    base.id(("global-heading", i))
                        .bg(c.panel)
                        .child(header::symbol("\u{e8a5}", 14., c.muted))
                        .child(welcome::file_details(&group.path, c))
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(c.muted)
                                .child(format!("{}{suffix}", group.hits.len())),
                        )
                        .tooltip(move |_, cx| cx.new(|_| HeaderTip(path.clone(), c)).into()),
                )
            }
            Row::Hit(i, j) => {
                let group = state.groups.get(i)?;
                let (page, hit) = group.hits.get(j)?;
                let token = state.token();
                let selected = state.selected == Some(row);
                let tip = hit.excerpt.clone();
                Some(
                    base.id((SharedString::from(format!("global-hit-{}", group.tab)), j))
                        .cursor_pointer()
                        .border_l_2()
                        .border_color(if selected {
                            c.accent
                        } else {
                            transparent_black()
                        })
                        .when(selected, |d| d.bg(c.selection_background(0.14)))
                        .when(!selected, |d| d.hover(move |d| d.bg(c.canvas)))
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(c.muted)
                                .child(crate::tr_format!("第 {} 页", "Page {}", page + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .child(search::preview_line(hit, c)),
                        )
                        .tooltip(move |_, cx| cx.new(|_| HeaderTip(tip.clone(), c)).into())
                        .on_click(cx.listener(move |ws, _, w, cx| {
                            if ws
                                .global_search
                                .as_ref()
                                .is_some_and(|s| s.token() == token)
                            {
                                ws.accept_global_hit(row, w, cx);
                            }
                        })),
                )
            }
        }
    }

    pub(super) fn render_global_search(
        &self,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let state = self.global_search.as_ref()?;
        let c = self.current().read(cx).colors(w);
        let viewport = w.viewport_size();
        let top = (viewport.height * 0.12).clamp(px(40.), px(90.));
        let width = (viewport.width - px(32.)).min((w.rem_size() * 39.).max(px(580.)));
        let row_height = (w.rem_size() * 2.45 + px(6.)).max(px(44.));
        let rows = result_rows(&state.groups);
        let height = (row_height * rows.len() as f32)
            .min((viewport.height - top - w.rem_size() * 6. - px(48.)).clamp(px(48.), px(440.)));
        let count = rows.len();
        let list = uniform_list(
            "global-search-results",
            count,
            cx.processor(move |ws, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| ws.global_search_row(rows[i], row_height, c, cx))
                    .collect()
            }),
        )
        .track_scroll(state.scroll.clone())
        .w_full()
        .h(height);
        let button = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .flex_none()
                .h(rems(1.65))
                .min_h(px(24.))
                .px(px(6.))
                .rounded_sm()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(if active { c.accent } else { c.muted })
                .when(active, |d| d.bg(c.selection_background(0.15)))
                .cursor_pointer()
                .hover(move |d| d.bg(c.canvas))
                .tooltip(move |_, cx| cx.new(|_| HeaderTip(label.to_owned(), c)).into())
        };
        let option = |id, label, short: &'static str, active, toggle: fn(&mut SearchOptions)| {
            button(id, label, active)
                .when(short == "ab", |d| d.underline())
                .child(short)
                .on_click(cx.listener(move |ws, _, w, cx| {
                    if let Some(state) = &mut ws.global_search {
                        toggle(&mut state.options);
                        w.focus(&state.input.focus_handle(cx));
                        ws.restart_global_search(cx);
                    }
                }))
        };
        let status = state.status();
        let detail = status.clone();
        Some(
            c.popup()
                .id("global-search")
                .absolute()
                .top(top)
                .left((viewport.width - width) * 0.5)
                .w(width)
                .flex()
                .flex_col()
                .text_color(c.ink)
                .rounded(px(9.))
                .shadow_lg()
                .occlude()
                .on_mouse_down_out(cx.listener(|ws, _, w, cx| ws.dismiss_global_search(w, cx)))
                .on_key_down(cx.listener(Self::global_search_key))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .border_b_1()
                        .border_color(c.line)
                        .child(header::symbol("\u{e721}", 15., c.accent))
                        .child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(c.muted)
                                .child(tr("所有标签页")),
                        )
                        .child(div().flex_1().min_w_0().pl_1().child(state.input.clone()))
                        .child(option(
                            "global-case",
                            tr("区分大小写"),
                            "Aa",
                            state.options.match_case,
                            |o| o.match_case = !o.match_case,
                        ))
                        .child(option(
                            "global-word",
                            tr("整词匹配"),
                            "ab",
                            state.options.whole_word,
                            |o| o.whole_word = !o.whole_word,
                        ))
                        .child(
                            button("close-global-search", tr("关闭（Esc）"), false)
                                .child(crate::icons::icon("\u{e711}", 12.))
                                .on_click(
                                    cx.listener(|ws, _, w, cx| ws.dismiss_global_search(w, cx)),
                                ),
                        ),
                )
                .when(count > 0, |d| {
                    d.child(
                        div()
                            .p_1()
                            .child(list)
                            .on_scroll_wheel(cx.listener(|ws, _, _, _| {
                                if let Some(state) = &mut ws.global_search {
                                    state.follow = Follow::Scrolled;
                                }
                            })),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .border_t_1()
                        .border_color(c.line)
                        .text_color(c.muted)
                        .text_xs()
                        .child(
                            div()
                                .id("global-status")
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .tooltip(move |_, cx| {
                                    cx.new(|_| HeaderTip(detail.clone(), c)).into()
                                })
                                .child(status),
                        )
                        .when(count > 0 && width > w.rem_size() * 26., |d| {
                            d.child(tr("↑↓ 选择"))
                                .when(
                                    width > w.rem_size() * 34.
                                        && state
                                            .groups
                                            .iter()
                                            .filter(|g| !g.hits.is_empty())
                                            .take(2)
                                            .count()
                                            > 1,
                                    |d| {
                                        let key = if cfg!(target_os = "macos") {
                                            "Cmd"
                                        } else {
                                            "Ctrl"
                                        };
                                        d.child(crate::tr_format!(
                                            "{key}+↑↓ 切换文档",
                                            "{key}+↑↓ Switch PDF"
                                        ))
                                    },
                                )
                                .child(tr("Enter 确认"))
                        }),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EntityId, Group, PathBuf, Row, SearchHit, navigate, pending, result_rows, switch_document,
    };
    use crate::pdf::{PageMatches, SearchRect};

    fn group(pages: usize) -> Group {
        Group {
            tab: EntityId::from(1),
            document: 2,
            path: PathBuf::from("test.pdf"),
            pages,
            scanned: 0,
            skipped: 0,
            limited: false,
            hits: Vec::new(),
        }
    }

    fn matches(n: usize) -> PageMatches {
        PageMatches {
            hits: (0..n)
                .map(|i| SearchHit {
                    rects: vec![SearchRect {
                        left: 0.,
                        top: i as f32 / 10.,
                        right: 0.5,
                        bottom: 0.9,
                    }],
                    excerpt: "PDF".into(),
                    highlight: 0..3,
                })
                .collect(),
            truncated: false,
        }
    }

    #[test]
    fn batches_rotate_across_documents_and_stop_after_error_or_truncation() {
        let mut groups = [group(9), group(3), group(2)];
        assert_eq!(pending(&[], 0), None);
        groups[0].append(Some(vec![(0, Ok(matches(1)))]));
        assert_eq!(pending(&groups, 1), Some(1));
        groups[1].append(None);
        assert_eq!(groups[1].skipped, 3);
        assert_eq!(pending(&groups, 1), Some(2));
        let mut page = matches(1);
        page.truncated = true;
        groups[2].append(Some(vec![(0, Ok(page))]));
        assert_eq!(pending(&groups, 2), Some(0));
        groups[0].append(Some(Vec::new()));
        assert_eq!(pending(&groups, 0), None);
    }

    #[test]
    fn later_batches_do_not_hide_the_selected_hit_or_override_manual_scrolling() {
        use super::{Follow, refresh_selection};
        let mut groups = [group(20), group(1)];
        groups[1].append(Some(vec![(0, Ok(matches(1)))]));
        let mut selected = None;
        let mut follow = Follow::First;
        assert_eq!(refresh_selection(&groups, &mut selected, &mut follow), None);
        assert_eq!(selected, Some(Row::Hit(1, 0)));
        groups[0].append(Some(vec![(8, Ok(matches(20)))]));
        assert_eq!(refresh_selection(&groups, &mut selected, &mut follow), None);
        assert_eq!(selected, Some(Row::Hit(0, 0)));
        selected = Some(Row::Hit(1, 0));
        follow = Follow::Keyboard(1);
        assert_eq!(
            refresh_selection(&groups, &mut selected, &mut follow),
            Some(22)
        );
        assert_eq!(refresh_selection(&groups, &mut selected, &mut follow), None);
        follow = Follow::Scrolled;
        groups[0].append(Some(vec![(9, Ok(matches(6)))]));
        assert_eq!(refresh_selection(&groups, &mut selected, &mut follow), None);
        assert_eq!(selected, Some(Row::Hit(1, 0)));
    }

    #[test]
    fn headings_are_not_selectable_and_matches_keep_their_page_ordinal() {
        let mut groups = [group(3), group(1), group(1)];
        let selected = Row::Hit(2, 0);
        groups[2].append(Some(vec![(0, Ok(matches(1)))]));
        assert_eq!(result_rows(&groups), [Row::Heading(2), selected]);
        groups[0].append(Some(vec![
            (0, Ok(matches(1))),
            (1, Err("bad".into())),
            (2, Ok(matches(2))),
        ]));
        assert_eq!(groups[0].skipped, 1);
        assert_eq!(groups[0].target(2), Some((2, 1, 0.1)));
        assert_eq!(groups[0].target(3), None);
        let rows = result_rows(&groups);
        assert_eq!(
            navigate(&rows, Some(selected), "up"),
            Some((3, Row::Hit(0, 2)))
        );
        assert_eq!(
            navigate(&rows, Some(selected), "down"),
            Some((1, Row::Hit(0, 0)))
        );
        assert_eq!(navigate(&rows, None, "end"), Some((5, selected)));
        assert_eq!(navigate(&[], None, "down"), None);
        assert_eq!(
            switch_document(&rows, Row::Hit(0, 1), "down"),
            Some((5, selected))
        );
        assert_eq!(
            switch_document(&rows, selected, "down"),
            Some((1, Row::Hit(0, 0)))
        );
    }
}
