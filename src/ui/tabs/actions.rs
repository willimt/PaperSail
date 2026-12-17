use super::{context_menu::TabMenuAction, *};
use crate::i18n::tr;

impl Workspace {
    pub(super) fn run_tab_menu_action(
        &mut self,
        target: EntityId,
        action: TabMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.reader.entity_id() == target)
        else {
            return;
        };
        match action {
            TabMenuAction::Group => self.edit_group(index, groups::Scope::Tab, window, cx),
            TabMenuAction::Split => self.split_right(index, window, cx),
            TabMenuAction::ReopenClosed => self.reopen_tab(window, cx),
            TabMenuAction::Save | TabMenuAction::SaveCopy => {
                self.activate(index, window, cx);
                let reader = self.tabs[index].reader.downgrade();
                // The save dialog reads the workspace to protect open documents.
                window.defer(cx, move |window, cx| {
                    let _ = reader.update(cx, |reader, cx| match action {
                        TabMenuAction::Save => reader.save_original(window, cx),
                        _ => {
                            reader.save_annotations(window, cx);
                        }
                    });
                });
            }
            TabMenuAction::CopyPath => {
                let path = &self.tabs[index].path;
                cx.write_to_clipboard(ClipboardItem::new_string(
                    path.to_string_lossy().into_owned(),
                ));
                self.report(tr("已复制文件路径").into(), cx);
            }
            TabMenuAction::Reveal => cx.reveal_path(&self.tabs[index].path),
            TabMenuAction::Close => {
                self.request_close(Some(target), window, cx);
            }
            TabMenuAction::CloseOthers | TabMenuAction::CloseRight => {
                let ids = self
                    .tabs
                    .iter()
                    .enumerate()
                    .filter_map(|(i, tab)| {
                        let close = match action {
                            TabMenuAction::CloseOthers => i != index,
                            _ => i > index,
                        };
                        close.then_some(tab.reader.entity_id())
                    })
                    .collect();
                self.request_close_group(ids, window, cx);
            }
        }
    }
}
