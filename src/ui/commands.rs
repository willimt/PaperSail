use super::*;
use crate::find_input::{FindInput, QueryChanged};
use crate::i18n::tr;
use crate::shortcuts::ShortcutAction;
use viewport::ViewMode;

#[derive(Clone, Copy)]
enum Command {
    Open,
    MarkdownToPdf,
    Recent,
    ReopenClosed,
    Settings,
    Updates,
    Find,
    Navigation,
    Focus,
    Zen,
    Reference,
    Actual,
    FitWidth,
    FitPage,
    ReadingLayout(ViewMode),
    Bookmark,
    Bookmarks,
    Annotations,
    Note,
    TextBox,
    Markup,
    Tools,
    Snapshot,
    Print,
    Save,
    SaveOriginal,
    Undo,
    Redo,
    Properties,
    Define,
    Translate,
    TranslationSidebar,
    Jump(usize),
}
use Command::*;

pub(super) struct CommandPalette {
    pub(super) input: Entity<FindInput>,
    pub open: bool,
    selected: usize,
    scroll: UniformListScrollHandle,
}

impl CommandPalette {
    pub fn new(cx: &mut Context<Reader>) -> Self {
        let input = cx.new(|cx| FindInput::with_hint("搜索命令或输入页码…", cx));
        cx.subscribe(&input, |r, _, _: &QueryChanged, cx| {
            r.palette.selected = 0;
            r.palette.scroll.scroll_to_item(0, ScrollStrategy::Top);
            cx.notify();
        })
        .detach();
        Self {
            input,
            open: false,
            selected: 0,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

#[derive(Clone)]
struct Item(Command, &'static str, String, String);
impl Reader {
    fn commands(&self, cx: &App) -> Vec<Item> {
        let query = self.palette.input.read(cx).value().trim().to_lowercase();
        let mut rows = Vec::new();
        if let Ok(n) = query.parse::<usize>()
            && n >= 1
            && n <= self.count
        {
            rows.push(Item(
                Jump(n - 1),
                tr("导航"),
                crate::tr_format!("跳到第 {n} 页", "Go to page {n}"),
                "Enter".to_owned(),
            ));
        }
        let entries = [
            (Open, "文件", "打开 PDF…", Some(ShortcutAction::OpenPdf)),
            (MarkdownToPdf, "文档", "从 Markdown 生成 PDF…", None),
            (Recent, "文件", "最近打开", None),
            (
                ReopenClosed,
                "文件",
                "恢复刚关闭的标签",
                Some(ShortcutAction::ReopenClosedTab),
            ),
            (
                Settings,
                "工作区",
                "设置",
                Some(ShortcutAction::OpenSettings),
            ),
            (Updates, "工作区", "更新与关于", None),
            (
                Navigation,
                "工作区",
                "切换导航侧栏",
                Some(ShortcutAction::ToggleSidebar),
            ),
            (
                Focus,
                "工作区",
                "全屏阅读",
                Some(ShortcutAction::ToggleFullscreen),
            ),
            (
                Zen,
                "视图",
                if self.zen_mode {
                    "退出禅模式"
                } else {
                    "禅模式"
                },
                Some(ShortcutAction::ToggleZen),
            ),
            (Find, "导航", "查找文字", Some(ShortcutAction::Find)),
            (
                Reference,
                "视图",
                if self.reference.is_some() {
                    "关闭参考页"
                } else {
                    "固定当前页为参考页"
                },
                None,
            ),
            (Bookmarks, "导航", "显示个人书签", None),
            (Annotations, "导航", "显示批注列表", None),
            (
                Bookmark,
                "导航",
                "添加或移除本页书签",
                Some(ShortcutAction::ToggleBookmark),
            ),
            (FitPage, "视图", "适合整页", None),
            (FitWidth, "视图", "适合宽度", None),
            (
                Actual,
                "视图",
                "实际大小 100%",
                Some(ShortcutAction::ResetZoom),
            ),
            (Markup, "批注", "批注工具与签名", None),
            (
                Note,
                "批注",
                "添加便签",
                Some(ShortcutAction::ToggleNoteMode),
            ),
            (TextBox, "批注", "插入文本框", None),
            (
                Undo,
                "批注",
                "撤销修改",
                Some(ShortcutAction::UndoAnnotation),
            ),
            (
                Redo,
                "批注",
                "重做修改",
                Some(ShortcutAction::RedoAnnotation),
            ),
            (
                Save,
                "文件",
                "保存批注副本…",
                Some(ShortcutAction::SaveAnnotatedCopy),
            ),
            (SaveOriginal, "文件", "保存到原文件…", None),
            (Print, "文件", "打印…", Some(ShortcutAction::PrintDocument)),
            (Tools, "文档", "文档工具", None),
            (
                Snapshot,
                "文档",
                "区域截图",
                Some(ShortcutAction::ToggleSnapshot),
            ),
            (Properties, "文档", "文档属性", None),
            (
                Define,
                "阅读",
                "查询选中单词或短语",
                Some(ShortcutAction::LookupSelection),
            ),
            (
                Translate,
                "阅读",
                "AI 翻译选中文本",
                Some(ShortcutAction::TranslateSelection),
            ),
            (TranslationSidebar, "视图", "切换翻译侧栏", None),
        ];
        for (cmd, group, label, action) in entries.into_iter().chain(ViewMode::ALL.map(|mode| {
            (
                ReadingLayout(mode),
                "视图",
                mode.source_label(),
                Some(mode.shortcut_action()),
            )
        })) {
            let key = action
                .map(|a| self.prefs.shortcuts.display_primary(a))
                .unwrap_or_default();
            if matches!(cmd, Define | Translate) && !self.can_request_lookup() {
                continue;
            }
            if self.count == 0
                && !matches!(
                    cmd,
                    Open | MarkdownToPdf | Recent | ReopenClosed | Settings | Updates | Focus
                )
            {
                continue;
            }
            if matches!(cmd, ReopenClosed)
                && !self
                    .workspace
                    .upgrade()
                    .is_some_and(|workspace| workspace.read(cx).can_reopen_tab())
            {
                continue;
            }
            if !self.can_annotate && matches!(cmd, Note | TextBox) {
                continue;
            }
            if matches!(cmd, Recent) && self.session.recent.is_empty() {
                continue;
            }
            if matches!(cmd, SaveOriginal) && !self.has_edits_to_save() {
                continue;
            }
            if matches!(cmd, Undo | Redo) && !self.can_step_annotation_history(matches!(cmd, Redo))
            {
                continue;
            }
            let (category, title) = (tr(group), tr(label));
            let alias = match cmd {
                MarkdownToPdf => "markdown md typst pdf 转换",
                Focus => "专注阅读 focus mode fullscreen",
                Zen => "禅模式 zen mode",
                Reference => "固定参考页 pin reference page",
                Snapshot => {
                    "截图 框选 区域截图 ocr 识图 截图翻译 screenshot snapshot snip capture image png"
                }
                _ => "",
            };
            let haystack =
                format!("{group} {label} {category} {title} {key} {alias}").to_lowercase();
            if query.split_whitespace().all(|q| haystack.contains(q)) {
                rows.push(Item(cmd, category, title.into(), key));
            }
        }
        rows
    }

    pub(super) fn open_palette(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.palette.open {
            self.palette.open = false;
            w.focus(&self.focus);
            cx.notify();
            return;
        }
        if !self.prepare_tool_panel(cx) {
            return;
        }
        self.dismiss_doc_tools();
        self.palette.open = true;
        self.palette.selected = 0;
        self.palette.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.palette.input.update(cx, |s, cx| s.clear(cx));
        w.focus(&self.palette.input.focus_handle(cx));
        cx.notify();
    }

    fn run_command(&mut self, cmd: Command, w: &mut Window, cx: &mut Context<Self>) {
        self.palette.open = false;
        w.focus(&self.focus);
        cx.notify();
        match cmd {
            Open => self.pick(w, cx),
            MarkdownToPdf => self.open_markdown(Vec::new(), cx),
            Recent => self.toggle_recent(w, cx),
            ReopenClosed => cx.emit(TabRequest::ReopenClosed),
            Settings => self.open_settings(None, cx),
            Updates => self.open_settings(Some(crate::settings_ui::UPDATES_SECTION), cx),
            Find => self.show_search(w, cx),
            Navigation => self.toggle_pages(w, cx),
            Focus => self.toggle_focus(w, cx),
            Zen => self.toggle_zen(w, cx),
            Reference => self.toggle_reference(w, cx),
            ReadingLayout(mode) => self.set_reading_layout(mode, cx),
            Actual => self.reset_zoom(cx),
            FitWidth | FitPage => self.set_zoom(
                Zoom::FitWidth {
                    previous_percent: self.zoom.manual_percent(),
                },
                matches!(cmd, FitPage),
                cx,
            ),
            Bookmark => self.toggle_bookmark(cx),
            Bookmarks => self.show_bookmarks(cx),
            Annotations => self.show_annotations(cx),
            Note => self.toggle_note_tool(w, cx),
            TextBox => self.select_text_box_tool(w, cx),
            Properties => self.show_properties(w, cx),
            Define => self.define_selection(cx),
            Translate => self.translate_selection(cx),
            TranslationSidebar => self.toggle_translation_sidebar(cx),
            Markup => self.toggle_markup(cx),
            Tools => self.open_doc_tools(w, cx),
            Snapshot => self.start_snapshot(w, cx),
            Print => self.print_document(w, cx),
            Save => {
                self.save_annotations(w, cx);
            }
            SaveOriginal => self.save_original(w, cx),
            Undo => self.step_annotation_history(false, cx),
            Redo => self.step_annotation_history(true, cx),
            Jump(n) => self.go_to(n, cx),
        }
    }

    pub(super) fn set_reading_layout(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        if self.count == 0 || self.opening || self.view_mode == mode {
            return;
        }
        self.pending_position = self.current_position();
        if let Some(position) = &mut self.pending_position {
            // The active sheet may be lower than the viewport on a short page.
            // Keep that sheet selected when the old rows are regrouped.
            if position.viewport_page.take().is_some() {
                position.y = 0.;
            }
            position.view_mode = Some(self.layout.mode);
        }
        self.wheel_anchor = None;
        self.view_mode = mode;
        self.navigation_target = Some(self.page);
        cx.notify();
    }

    pub(super) fn toggle_focus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pending_position = self.current_position();
        w.focus(&self.focus);
        cx.emit(TabRequest::ToggleFullscreen);
    }

    pub(super) fn palette_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if self.palette.open {
            if self.palette.input.read(cx).is_composing() {
                return true;
            }
            if self.prefs.shortcuts.matches_in_context(
                ShortcutAction::ToggleCommandPalette,
                k,
                true,
            ) {
                if !e.is_held {
                    self.open_palette(w, cx);
                }
                w.prevent_default();
                cx.stop_propagation();
                return true;
            }
            let rows = self.commands(cx);
            let len = rows.len();
            match k.key.as_str() {
                "enter" => {
                    if let Some(row) = rows.get(self.palette.selected) {
                        self.run_command(row.0, w, cx);
                    }
                }
                "escape" => {
                    self.palette.open = false;
                    w.focus(&self.focus);
                }
                "up" if len > 0 => self.palette.selected = (self.palette.selected + len - 1) % len,
                "down" if len > 0 => self.palette.selected = (self.palette.selected + 1) % len,
                _ => return true,
            }
            self.palette
                .scroll
                .scroll_to_item(self.palette.selected, ScrollStrategy::Center);
        } else if self
            .prefs
            .shortcuts
            .matches(ShortcutAction::ToggleCommandPalette, k)
        {
            if !e.is_held {
                self.open_palette(w, cx);
            }
        } else if !self.note_draft_dirty() {
            let shortcuts = &self.prefs.shortcuts;
            if shortcuts.matches(ShortcutAction::ToggleFullscreen, k) {
                if !e.is_held {
                    self.toggle_focus(w, cx);
                }
            } else if !k.modifiers.modified()
                && k.key == "escape"
                && !e.is_held
                && !self.zen_mode
                && w.is_fullscreen()
            {
                self.toggle_focus(w, cx);
            } else if shortcuts.matches(ShortcutAction::ToggleZen, k) && self.count > 0 {
                if !e.is_held {
                    self.toggle_zen(w, cx);
                }
            } else if self.count > 0 && shortcuts.matches(ShortcutAction::ViewContinuous, k) {
                self.set_reading_layout(ViewMode::Continuous, cx);
            } else if self.count > 0 && shortcuts.matches(ShortcutAction::ViewSingle, k) {
                self.set_reading_layout(ViewMode::Single, cx);
            } else if self.count > 0 && shortcuts.matches(ShortcutAction::ViewFacing, k) {
                self.set_reading_layout(ViewMode::Facing, cx);
            } else if self.count > 0 && shortcuts.matches(ShortcutAction::ViewCover, k) {
                self.set_reading_layout(ViewMode::Cover, cx);
            } else if shortcuts.matches(ShortcutAction::GoToPage, k) {
                if self.count > 0 && !self.focus_mode {
                    self.edit_page_number(w, cx);
                } else {
                    self.open_palette(w, cx);
                }
            } else if shortcuts.matches(ShortcutAction::LookupSelection, k)
                && self.can_request_lookup()
            {
                self.define_selection(cx);
            } else if shortcuts.matches(ShortcutAction::PrintDocument, k) {
                self.print_document(w, cx);
            } else if shortcuts.matches(ShortcutAction::ToggleBookmark, k) {
                self.toggle_bookmark(cx);
            } else {
                return false;
            }
        } else {
            return false;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
        true
    }

    pub(super) fn palette_panel(&self, c: Colors, w: &Window, cx: &Context<Self>) -> Div {
        let rows = self.commands(cx);
        let count = rows.len();
        let viewport = w.viewport_size();
        let width = (f32::from(viewport.width) - 24.).clamp(1., 580.);
        let top = (f32::from(viewport.height) * 0.10).clamp(40., 84.);
        let height = (f32::from(w.viewport_size().height) - top - 80.).clamp(55., 350.);
        let list = uniform_list(
            "command-rows",
            count,
            cx.processor(move |r, range: Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let Item(cmd, group, label, key) = rows[i].clone();
                        let selected = r.palette.selected == i;
                        div()
                            .id(("command-row", i))
                            .w_full()
                            .h(px(31.))
                            .px_2()
                            .rounded_sm()
                            .flex()
                            .gap_2()
                            .items_center()
                            .when(selected, |s| s.bg(c.selection_background(0.15)))
                            .hover(move |s| s.bg(c.selection_background(0.1)))
                            .cursor_pointer()
                            .child(
                                div()
                                    .w(px(if crate::i18n::language().is_english() {
                                        72.
                                    } else {
                                        42.
                                    }))
                                    .flex_none()
                                    .text_size(gpui::rems(11. / 16.))
                                    .text_color(c.muted)
                                    .child(group),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(gpui::rems(13. / 16.))
                                    .child(label),
                            )
                            .when(!key.is_empty(), |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(5.))
                                        .rounded_sm()
                                        .bg(c.panel)
                                        .border_1()
                                        .border_color(c.line)
                                        .text_size(gpui::rems(11. / 16.))
                                        .text_color(c.muted)
                                        .child(key),
                                )
                            })
                            .on_click(cx.listener(move |r, _, w, cx| r.run_command(cmd, w, cx)))
                    })
                    .collect()
            }),
        )
        .w_full()
        .track_scroll(self.palette.scroll.clone())
        .h(px((count as f32 * 31.).min(height)));
        c.popup()
            .absolute()
            .left((viewport.width - px(width)) * 0.5)
            .top(px(top))
            .w(px(width))
            .occlude()
            .flex()
            .flex_col()
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|r, e: &MouseDownEvent, w, cx| {
                if r.focus_mode || !r.anchors.palette.get().contains(&e.position) {
                    r.palette.open = false;
                    w.focus(&r.focus);
                    cx.notify();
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
                    .child(
                        div()
                            .font_family("Segoe MDL2 Assets")
                            .text_color(c.muted)
                            .child("\u{e721}"),
                    )
                    .child(div().min_w_0().flex_1().child(self.palette.input.clone()))
                    .child(self.header_button(
                        ("close-command-palette", "\u{e711}", tr("关闭（Esc）")),
                        None,
                        false,
                        c,
                        Self::open_palette,
                        cx,
                    )),
            )
            .child(div().p_1().child(list))
            .when(count == 0, |d| {
                d.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_sm()
                        .text_color(c.muted)
                        .child(tr("没有匹配的命令")),
                )
            })
    }
}
