use super::*;
use crate::find_input::FindInput;
use std::collections::HashSet;

const COLORS: [u32; 6] = [0x4285db, 0x219883, 0xb87823, 0x9266cd, 0xd05a6d, 0x778596];

pub(super) fn color(g: &TabGroup) -> Hsla {
    rgb(COLORS[g.color as usize % COLORS.len()]).into()
}
pub(super) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 40 && !name.chars().any(char::is_control)
}

pub(super) struct GroupMenu {
    target: EntityId,
    scope: Scope,
    input: Entity<FindInput>,
    confirm_on_release: bool,
    scroll: ScrollHandle,
    buttons: Vec<(Action, FocusHandle)>,
    choices: Vec<(EntityId, TabGroup, FocusHandle)>,
    color: u8,
    error: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum StripEntry {
    Group(usize, usize),
    Tab(usize),
}

// Project groups onto the strip without reindexing the real tabs. A collapsed
// group represents its active member even if the other tabs overflow.
pub(super) fn strip(groups: &[Option<&TabGroup>], active: usize) -> (Vec<StripEntry>, usize) {
    let mut result = Vec::new();
    let mut selected = 0;
    let mut i = 0;
    while i < groups.len() {
        if let Some(group) = groups[i] {
            let start = i;
            while i < groups.len() && groups[i].is_some_and(|g| g.name == group.name) {
                i += 1;
            }
            if (start..i).contains(&active) {
                selected = result.len();
            }
            result.push(StripEntry::Group(start, i - start));
            if !group.collapsed {
                for j in start..i {
                    if j == active {
                        selected = result.len();
                    }
                    result.push(StripEntry::Tab(j));
                }
            }
        } else {
            if i == active {
                selected = result.len();
            }
            result.push(StripEntry::Tab(i));
            i += 1;
        }
    }
    (result, selected)
}

// An unrelated tab may now occupy the old position. Never insert into
// the middle of another group when restoring a tab from the closed stack.
pub(super) fn restore_index<'a>(
    groups: impl Iterator<Item = Option<&'a TabGroup>>,
    requested: usize,
    incoming: Option<&TabGroup>,
    next_slot: usize,
) -> usize {
    let groups: Vec<_> = groups.collect();
    // An adjacent group may have grown while this batch was closed. If its
    // first member moved right, keep the remaining members in original order.
    let index = requested.max(next_slot).min(groups.len());
    if let Some(g) = incoming
        && let Some(first) = groups.iter().position(|x| *x == Some(g))
    {
        let len = groups[first..]
            .iter()
            .take_while(|x| **x == Some(g))
            .count();
        return index.clamp(first, first + len);
    }
    if index > 0
        && let Some(Some(g)) = groups.get(index)
        && groups[index - 1] == Some(g)
    {
        return index
            + groups[index..]
                .iter()
                .take_while(|x| **x == Some(g))
                .count();
    }
    index
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Tab,
    Group,
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Save,
    New,
    Join(EntityId),
    Leave,
    Dissolve,
    Close,
}

impl Scope {
    fn allows(self, action: Action, grouped: bool) -> bool {
        match action {
            Action::Save => grouped || self == Self::Tab,
            Action::New | Action::Leave => grouped && self == Self::Tab,
            Action::Join(_) => self == Self::Tab,
            Action::Dissolve | Action::Close => grouped,
        }
    }
}

impl GroupMenu {
    // The input and swatches precede the action rows. Keep the focused row
    // in view even when a short window has dozens of groups to choose from.
    fn move_focus(&self, back: bool, w: &mut Window, cx: &App) {
        let first = self.input.focus_handle(cx);
        let last = self
            .choices
            .last()
            .map(|(_, _, f)| f)
            .or_else(|| self.buttons.last().map(|(_, f)| f))
            .unwrap_or(&first);
        match back {
            true if first.is_focused(w) => w.focus(last),
            false if last.is_focused(w) => w.focus(&first),
            true => w.focus_prev(),
            false => w.focus_next(),
        }
        let actions = 3 + usize::from(self.error.is_some());
        let row = if let Some((action, _)) = self.buttons.iter().find(|(_, f)| f.is_focused(w)) {
            actions + usize::from(matches!(action, Action::Dissolve | Action::Close))
        } else if let Some(i) = self.choices.iter().position(|(_, _, f)| f.is_focused(w)) {
            // Action row, optional group actions, then the list heading.
            actions + 2 + usize::from(self.buttons.iter().any(|(a, _)| *a == Action::Close)) + i
        } else if first.is_focused(w) {
            0
        } else {
            2
        };
        self.scroll.scroll_to_item(row);
    }
}

impl Workspace {
    pub(super) fn find_group(&self, name: &str) -> Option<&TabGroup> {
        self.tabs
            .iter()
            .filter_map(|t| t.group.as_ref())
            .find(|g| g.name == name)
    }
    pub(super) fn edit_group(
        &mut self,
        index: usize,
        scope: Scope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = &self.tabs[index];
        let target = tab.reader.entity_id();
        let name = tab
            .group
            .as_ref()
            .map(|g| g.name.clone())
            .unwrap_or_default();
        let color = tab.group.as_ref().map_or(0, |g| g.color);
        let input = cx.new(|cx| FindInput::field(name, tr("组名（最多 40 字）"), false, cx));
        input.update(cx, |i, cx| i.select_all(cx));
        cx.subscribe(
            &input,
            |ws, input, _: &crate::find_input::QueryChanged, cx| {
                if let Some(TabMenu {
                    kind: TabMenuKind::Group(menu),
                    ..
                }) = &mut ws.tab_menu
                    && menu.input == input
                    && menu.error.take().is_some()
                {
                    cx.notify();
                }
            },
        )
        .detach();
        let focus = input.focus_handle(cx);
        let buttons = [
            Action::Save,
            Action::New,
            Action::Leave,
            Action::Dissolve,
            Action::Close,
        ]
        .into_iter()
        .filter(|&action| scope.allows(action, tab.group.is_some()))
        .map(|action| (action, cx.focus_handle().tab_stop(true)))
        .collect();
        let mut seen = HashSet::new();
        let choices = self
            .tabs
            .iter()
            .filter(|t| scope == Scope::Tab && t.group != tab.group)
            .filter_map(|t| {
                let group = t.group.as_ref()?;
                seen.insert(&group.name).then(|| {
                    (
                        t.reader.entity_id(),
                        group.clone(),
                        cx.focus_handle().tab_stop(true),
                    )
                })
            })
            .collect();
        self.show_tab_menu(
            TabMenuKind::Group(GroupMenu {
                target,
                scope,
                input,
                confirm_on_release: false,
                scroll: ScrollHandle::new(),
                buttons,
                choices,
                color,
                error: None,
            }),
            w,
            cx,
        );
        w.focus(&focus);
    }
    pub(super) fn toggle_group(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(group) = self.find_group(name) else {
            return;
        };
        let collapsed = !group.collapsed;
        for g in self
            .tabs
            .iter_mut()
            .filter_map(|t| t.group.as_mut())
            .filter(|g| g.name == name)
        {
            g.collapsed = collapsed;
        }
        self.save_tabs(cx);
        cx.notify();
    }

    pub(super) fn move_to_group(
        &mut self,
        id: EntityId,
        group: Option<TabGroup>,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tabs.iter().position(|t| t.reader.entity_id() == id) else {
            return;
        };
        let end = |g: &TabGroup| {
            self.tabs
                .iter()
                .rposition(|t| t.group.as_ref().is_some_and(|other| other.name == g.name))
        };
        let slot = group
            .as_ref()
            .and_then(end)
            .or_else(|| self.tabs[index].group.as_ref().and_then(end))
            .map_or(index, |i| i + 1);
        self.place_tab(index, slot, group, cx);
    }
    fn group_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(TabMenu {
            kind: TabMenuKind::Group(menu),
            ..
        }) = self.tab_menu.as_ref()
        else {
            return;
        };
        let target = menu.target;
        let Some(tab) = self.tabs.iter().find(|t| t.reader.entity_id() == target) else {
            self.dismiss_tab_menu(w, cx);
            return;
        };
        let previous = tab.group.clone();
        if !menu.scope.allows(action, previous.is_some()) {
            return;
        }
        let name = menu.input.read(cx).value().trim().to_owned();
        let color = menu.color;
        if matches!(action, Action::Save | Action::New) {
            let error = if !valid_name(&name) {
                Some("请输入 1 至 40 个字符的组名。")
            } else if self.find_group(&name).is_some()
                && (matches!(action, Action::New)
                    || !previous.as_ref().is_some_and(|g| g.name == name))
            {
                Some(if menu.scope == Scope::Group {
                    "组名已存在，请换一个名称。"
                } else {
                    "组名已存在，点选下方的组即可加入。"
                })
            } else {
                None
            };
            if error.is_some() {
                if let Some(TabMenu {
                    kind: TabMenuKind::Group(menu),
                    ..
                }) = self.tab_menu.as_mut()
                {
                    menu.error = error;
                    menu.scroll.scroll_to_top_of_item(0);
                    w.focus(&menu.input.focus_handle(cx));
                }
                cx.notify();
                return;
            }
        }
        self.dismiss_tab_menu(w, cx);
        match action {
            Action::Close => {
                if let Some(g) = previous {
                    let ids = self
                        .tabs
                        .iter()
                        .filter(|t| t.group.as_ref() == Some(&g))
                        .map(|t| t.reader.entity_id())
                        .collect();
                    self.request_close_group(ids, w, cx);
                }
            }
            Action::Leave => self.move_to_group(target, None, cx),
            Action::Join(id) => {
                if let Some(group) = self
                    .tabs
                    .iter()
                    .find(|t| t.reader.entity_id() == id)
                    .and_then(|tab| tab.group.clone())
                {
                    self.move_to_group(target, Some(group), cx);
                }
            }
            Action::Save | Action::Dissolve if previous.is_some() => {
                for t in &mut self.tabs {
                    if t.group == previous {
                        if matches!(action, Action::Dissolve) {
                            t.group = None;
                        } else if let Some(g) = t.group.as_mut() {
                            g.name.clone_from(&name);
                            g.color = color;
                        }
                    }
                }
                self.save_tabs(cx);
                cx.notify();
            }
            Action::Save | Action::New => self.move_to_group(
                target,
                Some(TabGroup {
                    name,
                    color,
                    collapsed: false,
                }),
                cx,
            ),
            Action::Dissolve => {}
        }
    }

    pub(super) fn render_group_menu(
        &self,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let TabMenuKind::Group(menu) = &self.tab_menu.as_ref()?.kind else {
            return None;
        };
        let tab = self
            .tabs
            .iter()
            .find(|t| t.reader.entity_id() == menu.target)?;
        let c = self.current().read(cx).colors(w);
        let width = (w.rem_size() * 23.)
            .max(px(350.))
            .min(w.viewport_size().width - px(24.));
        let grouped = tab.group.is_some();
        let title = match menu.scope {
            Scope::Tab => format!("{} · {}", tr("标签组"), tab.name()),
            Scope::Group => {
                let count = self.tabs.iter().filter(|t| t.group == tab.group).count();
                format!("{} ({count})", tr("标签组"))
            }
        };
        let choices = &menu.choices;
        let button = |id: &'static str, label: &'static str, action: Action| {
            let primary = matches!(action, Action::Save);
            let focus = menu
                .buttons
                .iter()
                .find(|(a, _)| *a == action)
                .map(|(_, f)| f);
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded_md()
                .border_1()
                .border_color(c.line)
                .when_some(focus, |d, f| d.track_focus(f))
                .cursor_pointer()
                .when(primary, |d| {
                    d.bg(c.accent)
                        .border_color(c.accent)
                        .text_color(c.on_accent)
                        .hover(move |d| d.bg(c.accent.opacity(0.9)))
                })
                .when(!primary, |d| d.hover(move |d| d.bg(c.muted.opacity(0.10))))
                .focus(move |d| d.border_color(if primary { c.on_accent } else { c.accent }))
                .child(tr(label))
                .on_click(cx.listener(move |ws, _, w, cx| ws.group_action(action, w, cx)))
        };
        Some(
            c.popup()
                .id("manage-groups")
                .tab_group()
                .absolute()
                .top(px(68.))
                .left((w.viewport_size().width - width) / 2.)
                .occlude()
                .shadow_md()
                .w(width)
                .max_h(w.viewport_size().height - px(80.))
                .overflow_y_scroll()
                .track_scroll(&menu.scroll)
                .p_3()
                .text_color(c.ink)
                .text_size(rems(13. / 16.))
                .on_mouse_down_out(cx.listener(|ws, _, w, cx| ws.dismiss_tab_menu(w, cx)))
                .on_key_down(cx.listener(|ws, e: &KeyDownEvent, w, cx| {
                    let Some(TabMenu {
                        kind: TabMenuKind::Group(g),
                        ..
                    }) = &mut ws.tab_menu
                    else {
                        return;
                    };
                    g.confirm_on_release = false;
                    if g.input.read(cx).is_composing() {
                        return;
                    }
                    match e.keystroke.key.as_str() {
                        "escape" => ws.dismiss_tab_menu(w, cx),
                        "tab" => {
                            g.move_focus(e.keystroke.modifiers.shift, w, cx);
                            cx.notify();
                        }
                        "enter" if g.input.focus_handle(cx).is_focused(w) => {
                            g.confirm_on_release = true;
                        }
                        _ => return,
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                }))
                .on_key_up(cx.listener(|ws, e: &KeyUpEvent, w, cx| {
                    if e.keystroke.key == "enter"
                        && let Some(TabMenu {
                            kind: TabMenuKind::Group(g),
                            ..
                        }) = &mut ws.tab_menu
                        && std::mem::take(&mut g.confirm_on_release)
                        && g.input.focus_handle(cx).is_focused(w)
                        && !g.input.read(cx).is_composing()
                    {
                        w.prevent_default();
                        cx.stop_propagation();
                        ws.group_action(Action::Save, w, cx);
                    }
                }))
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(rems(2.))
                        .rounded_md()
                        .border_1()
                        .border_color(c.line)
                        .when(menu.input.focus_handle(cx).is_focused(w), |d| {
                            d.border_color(c.accent)
                        })
                        .bg(c.paper)
                        .px_2()
                        .flex()
                        .items_center()
                        .child(menu.input.clone()),
                )
                .child(div().flex_none().flex().gap_2().items_center().children(
                    COLORS.into_iter().enumerate().map(|(i, swatch)| {
                        div()
                            .id(("group-color", i))
                            .tab_index(0)
                            .size((w.rem_size() * 1.4).clamp(px(22.), px(30.)))
                            .rounded_full()
                            .bg(rgb(swatch))
                            .border_2()
                            .border_color(c.paper)
                            .hover(move |d| d.border_color(c.muted))
                            .focus(move |d| d.border_color(c.ink))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(i == menu.color as usize, |d| {
                                d.child(super::super::header::symbol(
                                    "\u{e73e}",
                                    12.,
                                    rgb(0xffffff).into(),
                                ))
                            })
                            .on_click(cx.listener(move |ws, _, _, cx| {
                                if let Some(TabMenu {
                                    kind: TabMenuKind::Group(menu),
                                    ..
                                }) = ws.tab_menu.as_mut()
                                {
                                    menu.color = i as u8;
                                    cx.notify();
                                }
                            }))
                    }),
                ))
                .when_some(menu.error, |d, error| {
                    d.child(div().flex_none().text_color(c.accent).child(tr(error)))
                })
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button(
                            "group-save",
                            if grouped {
                                "更新标签组"
                            } else {
                                "新建标签组"
                            },
                            Action::Save,
                        ))
                        .when(menu.scope.allows(Action::New, grouped), |d| {
                            d.child(button("group-new", "另建新组", Action::New))
                                .child(button("group-leave", "移出组", Action::Leave))
                        }),
                )
                .when(grouped, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .border_t_1()
                            .border_color(c.line)
                            .pt_2()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .justify_between()
                            .child(button("group-dissolve", "解散组", Action::Dissolve))
                            .child(button("group-close", "关闭整组", Action::Close)),
                    )
                })
                .when(!choices.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_none()
                            .border_t_1()
                            .border_color(c.line)
                            .pt_2()
                            .text_color(c.muted)
                            .child(tr("移至已有标签组")),
                    )
                    .children(choices.iter().map(|(id, g, focus)| {
                        let id = *id;
                        div()
                            .id(("join-group", id.as_u64()))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_sm()
                            .px_2()
                            .py_1()
                            .track_focus(focus)
                            .cursor_pointer()
                            .hover(move |d| d.bg(c.canvas))
                            .focus(move |d| d.bg(c.selection_background(0.15)))
                            .child(div().size(px(10.)).flex_none().rounded_full().bg(color(g)))
                            .child(div().min_w_0().truncate().child(g.name.clone()))
                            .on_click(cx.listener(move |ws, _, w, cx| {
                                ws.group_action(Action::Join(id), w, cx)
                            }))
                    }))
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{StripEntry, TabGroup, strip, valid_name};

    #[test]
    fn group_headers_cannot_act_on_a_single_member() {
        use super::{Action::*, EntityId, Scope::*};
        for action in [New, Leave, Join(EntityId::from(2))] {
            assert!(!Group.allows(action, true));
            assert!(Tab.allows(action, true));
        }
        for action in [Save, Dissolve, Close] {
            assert!(Group.allows(action, true));
            assert!(!Group.allows(action, false));
        }
        assert!(Tab.allows(Save, false));
        assert!(!Tab.allows(Close, false));
        assert!(!Tab.allows(Leave, false));
    }

    #[test]
    fn strip_keeps_the_active_member_visible_across_collapsed_groups() {
        use StripEntry::*;
        let a = TabGroup {
            name: "A".into(),
            color: 2,
            collapsed: true,
        };
        let b = TabGroup {
            name: "B".into(),
            color: 1,
            collapsed: false,
        };
        let groups = [Some(&a), Some(&a), None, Some(&b), Some(&b)];
        for (active, expected) in [0, 0, 1, 3, 4].into_iter().enumerate() {
            assert_eq!(
                strip(&groups, active),
                (
                    vec![Group(0, 2), Tab(2), Group(3, 2), Tab(3), Tab(4)],
                    expected
                )
            );
        }
    }
    #[test]
    fn reopening_never_splits_an_existing_group() {
        let a = TabGroup {
            name: "A".into(),
            ..Default::default()
        };
        let b = TabGroup {
            name: "B".into(),
            ..Default::default()
        };
        let groups = [Some(&a), Some(&a), None, Some(&b)];
        assert_eq!(super::restore_index(groups.into_iter(), 1, None, 0), 2);
        assert_eq!(super::restore_index(groups.into_iter(), 1, Some(&a), 0), 1);
        assert_eq!(super::restore_index(groups.into_iter(), 1, Some(&b), 0), 3);
        assert_eq!(
            super::restore_index(groups.into_iter(), 999, Some(&a), 0),
            2
        );
    }
    #[test]
    fn reopened_batch_keeps_its_order_when_another_group_grew_into_its_old_slots() {
        let a = TabGroup {
            name: "A".into(),
            ..Default::default()
        };
        let b = TabGroup {
            name: "B".into(),
            ..Default::default()
        };
        let mut remaining = vec![(&b, "B1"), (&b, "B2"), (&b, "B3")];
        let mut next_slot = 0;
        for (original, tab) in [(1, "A1"), (2, "A2"), (3, "A3")] {
            let index = super::restore_index(
                remaining.iter().map(|(g, _)| Some(*g)),
                original,
                Some(&a),
                next_slot,
            );
            remaining.insert(index, (&a, tab));
            next_slot = index + 1;
        }
        assert_eq!(
            remaining.iter().map(|(_, t)| *t).collect::<Vec<_>>(),
            ["B1", "B2", "B3", "A1", "A2", "A3"]
        );
    }

    #[test]
    fn rejects_blank_overlong_and_multiline_names() {
        assert!(valid_name("开发手册 A"));
        for name in ["  ", "a\nb", &"字".repeat(41)] {
            assert!(!valid_name(name));
        }
    }
}
