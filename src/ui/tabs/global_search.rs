use super::*;
use crate::{
    find_input::{FindInput, QueryChanged},
    pdf::{MAX_SEARCH_HITS, SearchBatch, SearchHit, SearchOptions},
    shortcuts::ShortcutAction,
    ui::commands,
};
use std::time::{Duration, Instant};

mod panel;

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
    fn snapshot(tab: &DocumentTab, cx: &App) -> Self {
        let r = tab.reader.read(cx);
        // Keep an empty slot for loading or locked PDFs. Filling a slot later
        // preserves tab order and never shifts a queued batch or selected row.
        let available = !tab.pending_open && !r.opening && r.unlock.is_none();
        Self {
            tab: tab.reader.entity_id(),
            document: r.document_id,
            path: tab.path.clone(),
            pages: if available { r.count } else { 0 },
            scanned: 0,
            skipped: 0,
            limited: false,
            hits: Vec::new(),
        }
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

    fn page_hits(&self, page: usize) -> std::ops::Range<usize> {
        let start = self.hits.partition_point(|(p, _)| *p < page);
        let end = self.hits.partition_point(|(p, _)| *p <= page);
        start..end
    }

    fn occurrence(&self, index: usize) -> Option<String> {
        let page = self.hits.get(index)?.0;
        let hits = self.page_hits(page);
        // A full batch may have been followed by a later page with no budget
        // left. Only mark this page as partial if the scan stopped here.
        let partial = self.limited && self.scanned == page + 1;
        (hits.len() > 1 || partial).then(|| {
            let suffix = if partial { "+" } else { "" };
            format!("{}/{}{suffix}", index - hits.start + 1, hits.len())
        })
    }

    fn target(&self, index: usize) -> Option<(usize, usize, f32)> {
        let (page, hit) = self.hits.get(index)?;
        let start = self.page_hits(*page).start;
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

fn navigate(
    rows: &[Row],
    selected: Option<Row>,
    key: &str,
    visible: usize,
) -> Option<(usize, Row)> {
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
    // Headers take up space too. Page by visible rows, then skip a header
    // in the direction of travel so it can never receive the selection.
    let position = hits.get(current)?.0;
    let next = match key {
        "pageup" => hits
            .partition_point(|(index, _)| *index <= position.saturating_sub(visible))
            .saturating_sub(1),
        "pagedown" => hits
            .partition_point(|(index, _)| *index < position.saturating_add(visible))
            .min(hits.len() - 1),
        _ => commands::next_index(key, current, hits.len(), visible)?,
    };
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
    if first_hits.len() < 2 {
        return None;
    }
    let current = first_hits
        .iter()
        .position(|(_, row)| *row == Row::Hit(group, 0))?;
    let next = commands::next_index(key, current, first_hits.len(), 1)?;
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

#[derive(Default)]
struct Summary {
    matching: usize,
    hits: usize,
    scanned: usize,
    total: usize,
    skipped: usize,
    unavailable: usize,
    limited: bool,
    running: bool,
}

impl Summary {
    fn new(groups: &[Group], open_tabs: usize) -> Self {
        // A failed background open can remove a pending tab from the workspace.
        let mut summary = Self {
            unavailable: open_tabs,
            ..Self::default()
        };
        for group in groups {
            if group.pages > 0 {
                summary.unavailable = summary.unavailable.saturating_sub(1);
            }
            summary.matching += usize::from(!group.hits.is_empty());
            summary.hits += group.hits.len();
            summary.scanned += group.scanned;
            summary.total += group.pages;
            summary.skipped += group.skipped;
            summary.limited |= group.limited;
            summary.running |= group.ready();
        }
        summary
    }

    fn offer_reset(&self, options: SearchOptions) -> bool {
        self.hits == 0
            && !self.running
            && self.scanned > self.skipped
            && (options.match_case || options.whole_word)
    }

    fn status(&self, query: &str) -> String {
        if query.contains('\0') {
            return tr("查找文字包含无效字符").to_owned();
        }
        if query.trim().is_empty() {
            return tr("输入关键词后显示结果").to_owned();
        }
        let unavailable = self.unavailable;
        if self.total == 0 && unavailable > 0 {
            let unit = if unavailable == 1 { "PDF" } else { "PDFs" };
            return crate::tr_format!(
                "等待 {unavailable} 份文档载入或解锁",
                "Waiting for {unavailable} {unit} to load or unlock"
            );
        }
        let mut text = if self.hits > 0 {
            let documents = self.matching;
            let hits = self.hits;
            let suffix = if self.limited { "+" } else { "" };
            let docs = if documents == 1 { "PDF" } else { "PDFs" };
            let unit = if hits == 1 && !self.limited {
                "match"
            } else {
                "matches"
            };
            let mut counts = crate::tr_format!(
                "{documents} 份文档 · {hits}{suffix} 处匹配",
                "{documents} {docs} · {hits}{suffix} {unit}"
            );
            if self.running {
                counts.push_str(tr(" · 查找中"));
            }
            counts
        } else if self.running {
            crate::tr_format!(
                "正在查找  {} / {} 页",
                "Searching…  {} / {}",
                self.scanned,
                self.total
            )
        } else if self.scanned > 0 && self.skipped == self.scanned {
            tr("所有页面均未能完成查找").to_owned()
        } else {
            tr("未找到匹配项").to_owned()
        };
        let skipped = self.skipped;
        if skipped > 0 && (self.scanned > skipped || self.running) {
            let unit = if skipped == 1 { "page" } else { "pages" };
            text.push_str(&crate::tr_format!(
                " · {skipped} 页未查找",
                " · {skipped} {unit} skipped"
            ));
        }
        if unavailable > 0 {
            text.push_str(&crate::tr_format!(
                " · {unavailable} 份尚未打开或解锁",
                " · {unavailable} loading or locked"
            ));
        }
        text
    }
}

struct PreviousFocus {
    tab: EntityId,
    document: u64,
    handle: WeakFocusHandle,
}

pub(super) struct GlobalSearch {
    input: Entity<FindInput>,
    previous_focus: Option<PreviousFocus>,
    case_focus: FocusHandle,
    word_focus: FocusHandle,
    reset_focus: FocusHandle,
    query: String,
    options: SearchOptions,
    revision: u64,
    task: Option<Task<()>>,
    groups: Vec<Group>,
    // A row number would drift as earlier groups receive more results.
    selected: Option<Row>,
    follow: Follow,
    scroll: UniformListScrollHandle,
}

impl GlobalSearch {
    fn token(&self) -> (EntityId, u64) {
        (self.input.entity_id(), self.revision)
    }

    fn show_reset(&self, summary: &Summary, w: &Window) -> bool {
        // A late result must not remove the currently focused button.
        self.reset_focus.is_focused(w) || summary.offer_reset(self.options)
    }

    fn move_focus(&self, back: bool, summary: &Summary, w: &mut Window, cx: &App) {
        let input = self.input.focus_handle(cx);
        let fields = [
            &input,
            &self.case_focus,
            &self.word_focus,
            &self.reset_focus,
        ];
        let current = fields.iter().position(|f| f.is_focused(w)).unwrap_or(0);
        let next = next_field(current, back, self.show_reset(summary, w));
        w.focus(fields[next]);
    }

    fn reveal_selection(&self, index: usize, edge: ScrollStrategy) {
        if matches!(self.selected, Some(Row::Hit(_, 0))) {
            // Keep the heading visible even in a two-row list.
            self.scroll
                .scroll_to_item_with_offset(index, ScrollStrategy::Top, 1);
        } else {
            self.scroll.scroll_to_item(index, edge);
        }
    }
}

fn next_field(current: usize, back: bool, reset: bool) -> usize {
    let count = if reset { 4 } else { 3 };
    (current + if back { count - 1 } else { 1 }) % count
}

fn fill_slot(groups: &mut [Group], group: Group) -> bool {
    if group.pages == 0 {
        return false;
    }
    let Some(slot) = groups
        .iter_mut()
        .find(|g| g.tab == group.tab && g.pages == 0)
    else {
        return false;
    };
    *slot = group;
    true
}

impl Workspace {
    pub(super) fn open_global_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_tab_menu(w, cx);
        let tab = self.current();
        let previous_focus = w.focused(cx).map(|focus| PreviousFocus {
            tab: tab.entity_id(),
            document: tab.read(cx).document_id,
            handle: focus.downgrade(),
        });
        let (query, options) = tab.read(cx).tab_search_seed(cx);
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
            previous_focus,
            case_focus: cx.focus_handle(),
            word_focus: cx.focus_handle(),
            reset_focus: cx.focus_handle(),
            query,
            options,
            revision: 0,
            task: None,
            groups: Vec::new(),
            selected: None,
            follow: Follow::First,
            scroll: UniformListScrollHandle::new(),
        });
        self.restart_global_search(cx);
    }

    fn dismiss_global_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.global_search.take() {
            let tab = self.current();
            let reader = tab.read(cx);
            if let Some(origin) = state.previous_focus
                && origin.tab == tab.entity_id()
                && origin.document == reader.document_id
                && !reader.opening
                && reader.unlock.is_none()
                && let Some(previous) = origin.handle.upgrade()
                && (reader.search.visible || previous != reader.search.input.focus_handle(cx))
            {
                w.focus(&previous);
            } else {
                reader.restore_tab_focus(w, cx);
            }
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
        state.query = state.input.read(cx).value().to_owned();
        cx.notify();
        if state.query.trim().is_empty() || state.query.contains('\0') {
            return;
        }
        state
            .groups
            .extend(self.tabs.iter().map(|tab| Group::snapshot(tab, cx)));
        if state.groups.iter().any(Group::ready) {
            self.run_global_search(cx);
        }
    }

    // Session tabs load one at a time. Include newly readable PDFs without
    // throwing away matches or moving a keyboard selection in another group.
    pub(super) fn include_loaded_tab(&mut self, reader: &Entity<Reader>, cx: &mut Context<Self>) {
        let Some(state) = self.global_search.as_mut() else {
            return;
        };
        let Some(tab) = self.tabs.iter().find(|t| &t.reader == reader) else {
            return;
        };
        let running = state.groups.iter().any(Group::ready);
        if !fill_slot(&mut state.groups, Group::snapshot(tab, cx)) {
            return;
        }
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
                        state.reveal_selection(index, ScrollStrategy::Bottom);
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
        // Opening a result gives focus to the destination's own find field.
        self.global_search = None;
        cx.notify();
        self.activate_tab(tab, w, cx);
        self.current()
            .update(cx, |r, cx| r.open_tab_hit(&query, options, target, w, cx));
    }

    fn global_search_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = &mut self.global_search else {
            return;
        };
        let input = state.input.focus_handle(cx);
        let editing = input.is_focused(w);
        if editing && state.input.read(cx).is_composing() {
            return;
        }
        let k = &event.keystroke;
        let shortcut = self.tabs.get(self.active).and_then(|t| {
            let shortcuts = &t.reader.read(cx).prefs.shortcuts;
            [ShortcutAction::FindInTabs, ShortcutAction::Find]
                .into_iter()
                .find(|&action| shortcuts.matches_in_context(action, k, true))
        });
        if shortcut.is_some() || k.key == "escape" {
            if !event.is_held {
                self.dismiss_global_search(w, cx);
                if shortcut == Some(ShortcutAction::Find) {
                    self.current().update(cx, |r, cx| r.show_search(w, cx));
                }
            }
        } else if k.key == "tab"
            && !k.modifiers.alt
            && !k.modifiers.control
            && !k.modifiers.platform
        {
            let summary = Summary::new(&state.groups, self.tabs.len());
            state.move_focus(k.modifiers.shift, &summary, w, cx);
            cx.notify();
        } else if editing && k.key == "enter" {
            // Focused controls receive GPUI's native Enter/Space click on key-up.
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
                let layout = panel::Layout::new(w.viewport_size(), w.rem_size(), rows.len());
                navigate(&rows, state.selected, &k.key, layout.visible)
            };
            if let Some((index, row)) = next {
                w.focus(&input);
                state.selected = Some(row);
                state.follow = Follow::Keyboard(index);
                state.reveal_selection(index, commands::list_edge(&k.key));
                cx.notify();
            }
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EntityId, Group, PathBuf, Row, SearchHit, SearchOptions, Summary, navigate, pending,
        result_rows, switch_document, tr,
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
    fn tab_cycles_only_through_available_controls_in_both_directions() {
        use super::next_field;
        for (reset, last) in [(false, 2), (true, 3)] {
            assert_eq!(next_field(0, true, reset), last);
            assert_eq!(next_field(last, false, reset), 0);
            for i in 0..last {
                assert_eq!(next_field(i, false, reset), i + 1);
                assert_eq!(next_field(i + 1, true, reset), i);
            }
        }
    }

    #[test]
    fn distinguishes_pending_tabs_and_failed_pages_from_a_completed_empty_search() {
        let options = SearchOptions {
            match_case: true,
            whole_word: false,
        };
        let mut groups = [group(0), group(1)];
        let pending = Summary::new(&groups[..1], 1);
        assert_ne!(pending.status("x"), tr("未找到匹配项"));
        assert_eq!(pending.status(" "), tr("输入关键词后显示结果"));
        assert_eq!(pending.status("\0"), tr("查找文字包含无效字符"));
        assert!(!pending.offer_reset(options));

        groups[1].append(None);
        let failed = Summary::new(&groups, 1);
        assert_eq!(failed.status("x"), tr("所有页面均未能完成查找"));
        assert!(!failed.offer_reset(options));

        groups[1] = group(1);
        groups[1].append(Some(vec![(0, Ok(matches(0)))]));
        let empty = Summary::new(&groups, 1);
        assert_eq!(empty.status("x"), tr("未找到匹配项"));
        assert!(!empty.offer_reset(SearchOptions::default()));
        assert!(empty.offer_reset(options));
        groups[0] = group(1);
        assert!(!Summary::new(&groups, 2).offer_reset(options));
        groups[0].append(Some(vec![(0, Ok(matches(2)))]));
        let found = Summary::new(&groups, 2);
        assert_eq!((found.matching, found.hits), (1, 2));
        assert!(!found.offer_reset(options));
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
    fn a_delayed_pdf_fills_its_tab_slot_without_stealing_a_keyboard_selection() {
        use super::{Follow, fill_slot, refresh_selection};
        let mut groups = [group(0), group(2)];
        groups[0].tab = EntityId::from(2);
        groups[1].append(Some(vec![(0, Ok(matches(3)))]));
        let rows = result_rows(&groups);
        assert_eq!(rows[0], Row::Heading(1));
        let mut selected = Some(Row::Hit(1, 2));
        let mut follow = Follow::Keyboard(3);
        assert_eq!(switch_document(&rows, Row::Hit(1, 2), "down"), None);
        assert_eq!(pending(&groups, 0), Some(1));

        let mut delayed = group(1);
        delayed.tab = EntityId::from(2);
        assert!(fill_slot(&mut groups, delayed));
        assert_eq!(pending(&groups, 0), Some(0));
        groups[0].append(Some(vec![(0, Ok(matches(1)))]));
        assert!(!fill_slot(&mut groups, group(2)));
        assert_eq!(
            refresh_selection(&groups, &mut selected, &mut follow),
            Some(5)
        );
        assert_eq!(selected, Some(Row::Hit(1, 2)));
        let rows = result_rows(&groups);
        assert_eq!(rows[0], Row::Heading(0));
        assert_eq!(rows[5], selected.unwrap());
        assert_eq!(
            switch_document(&rows, Row::Hit(1, 2), "up"),
            Some((1, Row::Hit(0, 0)))
        );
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
        assert_eq!(groups[0].page_hits(0), 0..1);
        assert_eq!(groups[0].page_hits(1), 1..1);
        assert_eq!(groups[0].page_hits(2), 1..3);
        assert_eq!(groups[0].occurrence(0), None);
        assert_eq!(groups[0].occurrence(2).as_deref(), Some("2/2"));
        assert_eq!(groups[0].target(2), Some((2, 1, 0.1)));
        assert_eq!(groups[0].target(3), None);
        let rows = result_rows(&groups);
        assert_eq!(
            navigate(&rows, Some(selected), "up", 2),
            Some((3, Row::Hit(0, 2)))
        );
        assert_eq!(
            navigate(&rows, Some(selected), "down", 2),
            Some((1, Row::Hit(0, 0)))
        );
        assert_eq!(navigate(&rows, None, "end", 2), Some((5, selected)));
        assert_eq!(navigate(&[], None, "down", 2), None);
        assert_eq!(
            switch_document(&rows, Row::Hit(0, 1), "down"),
            Some((5, selected))
        );
        assert_eq!(
            switch_document(&rows, selected, "down"),
            Some((1, Row::Hit(0, 0)))
        );
    }

    #[test]
    fn paging_across_document_headings_selects_a_hit_and_stays_in_bounds() {
        let first = Row::Hit(0, 0);
        let second = Row::Hit(1, 0);
        let last = Row::Hit(1, 1);
        let rows = [Row::Heading(0), first, Row::Heading(1), second, last];
        assert_eq!(
            navigate(&rows, Some(first), "pagedown", 1),
            Some((3, second))
        );
        assert_eq!(navigate(&rows, Some(last), "pageup", 2), Some((1, first)));
        assert_eq!(navigate(&rows, Some(second), "pageup", 1), Some((1, first)));
        assert_eq!(navigate(&rows, Some(first), "pageup", 9), Some((1, first)));
        assert_eq!(navigate(&rows, Some(first), "pagedown", 9), Some((4, last)));
        assert_eq!(navigate(&[], None, "pageup", 2), None);
    }

    #[test]
    fn reaching_the_limit_on_another_page_does_not_mark_a_complete_page_as_partial() {
        for (partial_page, expected) in [(true, "2/2+"), (false, "2/2")] {
            let mut doc = group(2);
            let mut page = matches(2);
            page.truncated = partial_page;
            doc.append(Some(vec![(0, Ok(page))]));
            if !partial_page {
                let mut next = matches(0);
                next.truncated = true;
                doc.append(Some(vec![(1, Ok(next))]));
            }
            assert!(doc.limited);
            assert_eq!(doc.occurrence(1).as_deref(), Some(expected));
        }
    }
}
