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
    input: Entity<FindInput>,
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

#[derive(Clone, Copy)]
enum Action {
    Save,
    New,
    Join(usize),
    Leave,
    Dissolve,
    Close,
}

impl Workspace {
    pub(super) fn find_group(&self, name: &str) -> Option<&TabGroup> {
        self.tabs
            .iter()
            .filter_map(|t| t.group.as_ref())
            .find(|g| g.name == name)
    }
    pub(super) fn edit_group(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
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
        let focus = input.focus_handle(cx);
        self.show_tab_menu(
            TabMenuKind::Group(GroupMenu {
                target,
                input,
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

    // Keep the active document by identity, including moves across the active index.
    pub(super) fn move_to_group(
        &mut self,
        id: EntityId,
        group: Option<TabGroup>,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tabs.iter().position(|t| t.reader.entity_id() == id) else {
            return;
        };
        let active = self.current().entity_id();
        let mut tab = self.tabs.remove(index);
        let former = tab.group.take();
        let end = |g: &TabGroup| {
            self.tabs
                .iter()
                .rposition(|t| t.group.as_ref().is_some_and(|other| other.name == g.name))
        };
        let dest = group
            .as_ref()
            .and_then(end)
            .or_else(|| former.as_ref().and_then(end))
            .map_or(index, |i| i + 1);
        tab.group = group;
        self.tabs.insert(dest, tab);
        self.active = self
            .tabs
            .iter()
            .position(|t| t.reader.entity_id() == active)
            .unwrap_or(0);
        self.save_tabs(cx);
        cx.notify();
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
        let name = menu.input.read(cx).value().trim().to_owned();
        let color = menu.color;
        if matches!(action, Action::Save | Action::New) {
            let error = if !valid_name(&name) {
                Some("请输入 1 至 40 个字符的组名。")
            } else if self.find_group(&name).is_some()
                && (matches!(action, Action::New)
                    || !previous.as_ref().is_some_and(|g| g.name == name))
            {
                Some("组名已存在，点选下方的组即可加入。")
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
            Action::Join(index) => {
                if let Some(group) = self.tabs.get(index).and_then(|tab| tab.group.clone()) {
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
        let button = |id: &'static str, label: &'static str, action: Action, primary: bool| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded_md()
                .tab_index(0)
                .cursor_pointer()
                .when(primary, |d| {
                    d.bg(c.accent.opacity(0.14)).text_color(c.accent)
                })
                .hover(move |d| d.bg(c.muted.opacity(0.15)))
                .focus(move |d| d.bg(c.muted.opacity(0.15)))
                .child(tr(label))
                .on_click(cx.listener(move |ws, _, w, cx| ws.group_action(action, w, cx)))
        };
        let mut seen = HashSet::new();
        let choices: Vec<_> =
            self.tabs
                .iter()
                .enumerate()
                .filter_map(|(i, t)| {
                    let g = t.group.as_ref()?;
                    if t.group == tab.group || !seen.insert(&g.name) {
                        return None;
                    }
                    Some(
                        div()
                            .id(("join-group", i))
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_sm()
                            .px_2()
                            .py_1()
                            .tab_index(0)
                            .cursor_pointer()
                            .hover(move |d| d.bg(c.canvas))
                            .focus(move |d| d.bg(c.canvas))
                            .child(div().size(px(10.)).flex_none().rounded_full().bg(color(g)))
                            .child(div().truncate().child(g.name.clone()))
                            .on_click(cx.listener(move |ws, _, w, cx| {
                                ws.group_action(Action::Join(i), w, cx)
                            })),
                    )
                })
                .collect();
        Some(
            c.popup()
                .id("manage-groups")
                .absolute()
                .top(px(68.))
                .left((w.viewport_size().width - width) / 2.)
                .occlude()
                .shadow_md()
                .w(width)
                .max_h(w.viewport_size().height - px(80.))
                .overflow_y_scroll()
                .p_3()
                .text_color(c.ink)
                .text_size(rems(13. / 16.))
                .on_mouse_down_out(cx.listener(|ws, _, w, cx| ws.dismiss_tab_menu(w, cx)))
                .on_key_down(cx.listener(|ws, e: &KeyDownEvent, w, cx| {
                    let Some(TabMenu {
                        kind: TabMenuKind::Group(g),
                        ..
                    }) = &ws.tab_menu
                    else {
                        return;
                    };
                    if g.input.read(cx).is_composing() {
                        return;
                    }
                    match e.keystroke.key.as_str() {
                        "escape" => ws.dismiss_tab_menu(w, cx),
                        "enter" if g.input.focus_handle(cx).is_focused(w) => {
                            ws.group_action(Action::Save, w, cx)
                        }
                        _ => return,
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{} · {}", tr("标签组"), tab.name())),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(rems(2.))
                                .rounded_md()
                                .border_1()
                                .border_color(c.line)
                                .bg(c.paper)
                                .px_2()
                                .flex()
                                .items_center()
                                .child(menu.input.clone()),
                        )
                        .child(div().flex().gap_2().items_center().children(
                            COLORS.into_iter().enumerate().map(|(i, swatch)| {
                                div()
                                    .id(("group-color", i))
                                    .size(px(22.))
                                    .rounded_full()
                                    .bg(rgb(swatch))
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
                            d.child(div().text_color(c.accent).child(tr(error)))
                        })
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1()
                                .child(button(
                                    "group-save",
                                    if tab.group.is_some() {
                                        "更新标签组"
                                    } else {
                                        "新建标签组"
                                    },
                                    Action::Save,
                                    true,
                                ))
                                .when(tab.group.is_some(), |d| {
                                    d.child(button("group-new", "另建新组", Action::New, false))
                                        .child(button(
                                            "group-leave",
                                            "移出组",
                                            Action::Leave,
                                            false,
                                        ))
                                        .child(button(
                                            "group-dissolve",
                                            "解散组",
                                            Action::Dissolve,
                                            false,
                                        ))
                                        .child(button(
                                            "group-close",
                                            "关闭整组",
                                            Action::Close,
                                            false,
                                        ))
                                }),
                        )
                        .when(!choices.is_empty(), |d| {
                            d.child(div().pt_1().text_color(c.muted).child(tr("移至已有标签组")))
                                .children(choices)
                        }),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{StripEntry, TabGroup, strip, valid_name};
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
