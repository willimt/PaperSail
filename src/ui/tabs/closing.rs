use super::*;
use crate::i18n::tr;
use std::collections::HashSet;

enum CloseTarget {
    Window,
    Tabs(HashSet<EntityId>),
}

impl CloseTarget {
    fn includes(&self, id: EntityId) -> bool {
        match self {
            Self::Window => true,
            Self::Tabs(ids) => ids.contains(&id),
        }
    }
}

impl Workspace {
    /// A native window close proceeds only when there is no pending work.
    pub(in crate::ui) fn request_close(
        &mut self,
        target: Option<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if target.is_none() {
            self.pending_restart = None;
        }
        let target = target.map_or(CloseTarget::Window, |id| CloseTarget::Tabs([id].into()));
        self.confirm_close(target, window, cx)
    }

    pub(super) fn request_restart(
        &mut self,
        target: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.confirming_close {
            window.activate_window();
            return;
        }
        self.pending_restart = Some(target);
        if self.confirm_close(CloseTarget::Window, window, cx) {
            self.complete_window_close(window, cx);
        } else if self.confirming_close {
            window.activate_window();
        } else {
            self.pending_restart = None;
            window.activate_window();
        }
    }

    fn complete_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.pending_restart.take() {
            let args = if self.welcome.read(cx).prefs.restore_on_startup {
                Vec::new()
            } else {
                self.open_document_paths()
            };
            if let Err(error) = crate::update::spawn_restart(&target, &args) {
                self.report(error, cx);
                window.activate_window();
                return;
            }
        }
        window.remove_window();
    }

    pub(super) fn request_close_group(
        &mut self,
        ids: Vec<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_close(CloseTarget::Tabs(ids.into_iter().collect()), window, cx);
    }

    fn confirm_close(
        &mut self,
        target: CloseTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.confirming_close {
            return false;
        }
        let exports: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| target.includes(tab.reader.entity_id()))
            .filter_map(|tab| {
                Some((
                    tab.reader.clone(),
                    tab.reader.read(cx).tools.export.clone()?,
                ))
            })
            .collect();
        if !exports.is_empty() {
            let answer = window.prompt(
                PromptLevel::Warning,
                tr("文件仍在导出"),
                Some(tr(
                    "继续导出会保留当前标签。取消导出后，将继续关闭所选文档。",
                )),
                &[
                    PromptButton::cancel(tr("继续导出")),
                    PromptButton::new(tr("取消导出并关闭")),
                ],
                cx,
            );
            self.confirming_close = true;
            cx.spawn_in(window, async move |workspace, cx| {
                let cancel = answer.await.ok() == Some(1);
                let _ = workspace.update_in(cx, |ws, window, cx| {
                    ws.confirming_close = false;
                    let whole_window = matches!(target, CloseTarget::Window);
                    if !cancel {
                        if whole_window {
                            ws.pending_restart = None;
                        }
                        return;
                    }
                    for (reader, job) in exports {
                        reader.update(cx, |r, cx| {
                            if r.tools
                                .export
                                .as_ref()
                                .is_some_and(|current| Rc::ptr_eq(current, &job))
                            {
                                r.cancel_document_tool(cx);
                            }
                        });
                    }
                    if ws.confirm_close(target, window, cx) && whole_window {
                        ws.complete_window_close(window, cx);
                    } else if whole_window && !ws.confirming_close {
                        ws.pending_restart = None;
                    }
                });
            })
            .detach();
            return false;
        }
        let mut dirty = Vec::new();
        let mut first_name = None;
        let mut cleanup = Vec::new();
        for tab in self
            .tabs
            .iter()
            .filter(|t| target.includes(t.reader.entity_id()))
        {
            let reader = tab.reader.read(cx);
            if let Some(status) = reader.saving_status() {
                self.report(format!("{status} {}", tr("请在保存完成后关闭。")), cx);
                return false;
            }
            if reader.markup.draft_cleanup_pending && !reader.annotations_dirty() {
                cleanup.push(tab.reader.clone());
            }
            if reader.annotations_dirty() {
                first_name.get_or_insert_with(|| {
                    tab.path
                        .file_name()
                        .unwrap_or(tab.path.as_os_str())
                        .to_string_lossy()
                        .into_owned()
                });
                dirty.push(tab.reader.clone());
            }
        }
        for reader in cleanup {
            if let Err(e) = reader.update(cx, |r, _| r.clear_markup_draft()) {
                self.report(e, cx);
                return false;
            }
        }
        let Some(name) = first_name else {
            self.finish_close(&target, window, cx);
            return true;
        };
        let title = if dirty.len() == 1 {
            crate::tr_format!(
                "保存《{name}》的批注修改？",
                "Save annotation changes to “{name}”?"
            )
        } else {
            crate::tr_format!(
                "保存 {} 份文档的批注修改？",
                "Save annotation changes to {} documents?",
                dirty.len()
            )
        };
        let save = if dirty.len() == 1 {
            tr("保存副本")
        } else {
            tr("逐份保存")
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(tr(
                "保存时可以为每份 PDF 选择副本位置。放弃后将丢失尚未保存的修改。",
            )),
            &[
                PromptButton::ok(save),
                PromptButton::new(tr("放弃修改")),
                PromptButton::cancel(tr("取消")),
            ],
            cx,
        );
        self.confirming_close = true;
        cx.spawn_in(window, async move |workspace, cx| {
            let choice = answer.await.ok();
            let mut proceed = matches!(choice, Some(0 | 1));
            if choice == Some(0) {
                for reader in &dirty {
                    let result = reader
                        .update_in(cx, |r, w, cx| r.save_annotations(w, cx))
                        .ok()
                        .flatten();
                    if let Some(result) = result
                        && result.await == Ok(true)
                    {
                        continue;
                    }
                    let _ = workspace.update_in(cx, |ws, w, cx| {
                        if let Some(index) = ws.tabs.iter().position(|t| t.reader == *reader) {
                            ws.activate(index, w, cx);
                        }
                    });
                    proceed = false;
                    break;
                }
            }
            let _ = workspace.update_in(cx, |ws, window, cx| {
                ws.confirming_close = false;
                let whole_window = matches!(target, CloseTarget::Window);
                if !proceed {
                    if whole_window {
                        ws.pending_restart = None;
                    }
                    return;
                }
                // Other tabs may have opened or queued a draft cleanup while
                // the prompt or an export was pending.
                if ws
                    .tabs
                    .iter()
                    .filter(|t| target.includes(t.reader.entity_id()))
                    .any(|t| {
                        let r = t.reader.read(cx);
                        let edited = r.annotations_dirty();
                        r.tools.export.is_some()
                            || r.saving_annotations()
                            || (!edited && r.markup.draft_cleanup_pending)
                            || (edited && (choice != Some(1) || !dirty.contains(&t.reader)))
                    })
                {
                    if ws.confirm_close(target, window, cx) && whole_window {
                        ws.complete_window_close(window, cx);
                    } else if whole_window && !ws.confirming_close {
                        ws.pending_restart = None;
                    }
                    return;
                }
                if choice == Some(1) {
                    for reader in &dirty {
                        if let Err(e) = reader.update(cx, |r, _| r.clear_markup_draft()) {
                            // Earlier tabs in the batch stay open too. Requeue their
                            // unsaved edits in case the user continues reading.
                            for open in &dirty {
                                open.update(cx, |r, cx| r.queue_draft(cx));
                            }
                            if let Some(index) = ws.tabs.iter().position(|t| t.reader == *reader) {
                                ws.activate(index, window, cx);
                            }
                            if whole_window {
                                ws.pending_restart = None;
                            }
                            ws.report(e, cx);
                            return;
                        }
                    }
                }
                ws.finish_close(&target, window, cx);
                if whole_window {
                    ws.complete_window_close(window, cx);
                }
            });
        })
        .detach();
        false
    }

    fn finish_close(&mut self, target: &CloseTarget, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            CloseTarget::Window => {
                self.capture_placement(window);
                self.save_placement();
                self.flush_all(cx);
                // A native close can drop this workspace before its weak
                // on_app_quit observer runs. Drain the last position and tab
                // updates while the window is still alive, also on restart.
                crate::persistence::flush_blocking();
            }
            CloseTarget::Tabs(ids) => {
                let closed = self
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, tab)| ids.contains(&tab.reader.entity_id()))
                    .filter_map(|(index, tab)| {
                        let reader = tab.reader.read(cx);
                        reader.remember_open_file.then(|| ClosedTab {
                            index,
                            path: tab.path.clone(),
                            identity: tab.identity.clone(),
                            view: ClosedView::capture(reader, &tab.path),
                            group: tab.group.clone(),
                            batch: None,
                        })
                    });
                self.recently_closed.remember(closed);
                self.remove_tabs(ids, None, window, cx);
            }
        }
    }

    pub(super) fn remove_tabs(
        &mut self,
        ids: &HashSet<EntityId>,
        fallback: Option<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous_active = self.current().entity_id();
        let next = remaining_active(
            self.tabs.iter().map(|tab| tab.reader.entity_id()),
            self.active,
            ids,
            fallback,
        );
        let previous_len = self.tabs.len();
        self.tabs.retain(|tab| {
            if ids.contains(&tab.reader.entity_id()) {
                Self::suspend(&tab.reader, window, cx);
                tab.reader
                    .update(cx, |r, cx| r.reset_images(Some(window), cx));
                false
            } else {
                true
            }
        });
        if self.tabs.len() != previous_len {
            self.standby.retain(|id| !ids.contains(id));
            self.active = next;
            if self.current().entity_id() == previous_active {
                self.dismiss_tab_menu(window, cx);
                self.open_next_background(cx);
                cx.notify();
            } else {
                self.focus_current(window, cx);
            }
            self.save_tabs(cx);
        }
    }
}

fn remaining_active(
    tabs: impl Iterator<Item = EntityId>,
    active: usize,
    closing: &HashSet<EntityId>,
    fallback: Option<EntityId>,
) -> usize {
    let mut kept = 0;
    let mut kept_before_active = 0;
    let mut fallback_index = None;
    for (index, id) in tabs.enumerate() {
        if closing.contains(&id) {
            continue;
        }
        if index == active {
            return kept;
        }
        if Some(id) == fallback {
            fallback_index = Some(kept);
        }
        kept += 1;
        if index < active {
            kept_before_active = kept;
        }
    }
    // Pick the next surviving tab, or the one on the left at the end of the strip.
    fallback_index.unwrap_or_else(|| kept_before_active.min(kept.saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::{CloseTarget, remaining_active};
    use gpui::EntityId;

    #[test]
    fn group_close_keeps_tabs_opened_while_awaiting_confirmation() {
        let id: fn(u64) -> EntityId = EntityId::from;
        let target = CloseTarget::Tabs([id(2), id(3)].into());
        assert!(target.includes(id(2)));
        assert!(!target.includes(id(4)));
        assert!(CloseTarget::Window.includes(id(4)));
    }

    #[test]
    fn closing_tabs_preserves_selection_or_chooses_a_survivor() {
        let id: fn(u64) -> EntityId = EntityId::from;
        let tabs = [1, 2, 3, 4, 5].map(id);
        let next = |active, closing: &[u64], fallback: Option<u64>| {
            remaining_active(
                tabs.into_iter(),
                active,
                &closing.iter().copied().map(id).collect(),
                fallback.map(id),
            )
        };
        assert_eq!(next(3, &[1, 3], Some(5)), 1); // Active 4 survives.
        assert_eq!(next(1, &[2, 3], None), 1); // Select 4 on the right.
        assert_eq!(next(4, &[3, 4, 5], None), 1); // Select 2 on the left.
        assert_eq!(next(4, &[5], Some(2)), 1); // Failed open returns to its opener.
        assert_eq!(next(2, &[1, 2, 3, 4, 5], None), 0);
    }
}
