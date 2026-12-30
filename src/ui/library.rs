use super::*;
use crate::i18n::tr;
use crate::preferences::{data_dir, lock_data_file, write_atomic};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod bookmark_list;

#[derive(Default)]
pub(super) struct Library {
    marks: Vec<Bookmark>,
    marks_loaded: bool,
    marks_scroll: UniformListScrollHandle,
    rename: Option<bookmark_list::Rename>,
    menu: Option<bookmark_list::BookmarkMenu>,
    thumbnails: HashMap<usize, Thumbnail>,
    failed: HashMap<usize, (u32, u32)>,
    request: Option<(usize, Task<()>)>,
}

impl Library {
    pub(super) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }
}

impl Reader {
    pub(super) fn clear_marks(&mut self) {
        self.library.marks.clear();
        self.library.marks_loaded = false;
        self.library.marks_scroll = UniformListScrollHandle::new();
        self.library.rename = None;
        self.library.menu = None;
    }
}

struct Thumbnail {
    requested_size: (u32, u32),
    image: Arc<RenderImage>,
}

fn thumbnail_view((width, height): (f64, f64), scale: f32) -> Viewport {
    Viewport {
        zoom: Zoom::FitWidth {
            previous_percent: 100,
        },
        available_width: 98.0_f64.min(110. * width / height) as f32,
        scale,
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Entry {
    path: PathBuf,
    marks: Vec<Bookmark>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Bookmark {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    id: String,
    #[serde(flatten)]
    position: ReadingPosition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    page_bookmark: bool,
}

impl Bookmark {
    fn new(position: ReadingPosition, title: Option<String>) -> Result<Self, String> {
        let id = uuid::Uuid::new_v4().to_string();
        Ok(Self {
            id,
            position,
            page_bookmark: title.is_none(),
            title,
        })
    }

    fn label(&self) -> String {
        self.title
            .clone()
            .unwrap_or_else(|| crate::tr_format!("第 {} 页", "Page {}", self.position.page + 1))
    }

    fn is_page_bookmark(&self) -> bool {
        self.page_bookmark || self.title.is_none()
    }

    fn index_in(&self, marks: &[Bookmark]) -> Result<usize, String> {
        marks
            .iter()
            .position(|b| b.id == self.id && b.title == self.title)
            .ok_or_else(|| tr("书签已更改或移除，请在列表中重新选择。").to_owned())
    }

    fn rename_in(&self, marks: &mut [Bookmark], title: String) -> Result<(), String> {
        let row = self.index_in(marks)?;
        marks[row].page_bookmark = self.is_page_bookmark();
        marks[row].title = Some(title);
        Ok(())
    }
}

fn records(path: &std::path::Path) -> Result<Vec<Entry>, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let mut entries: Vec<Entry> = serde_json::from_slice(&bytes).map_err(|e| {
                crate::tr_format!("无法读取书签：{e}", "Could not read bookmarks: {e}")
            })?;
            for entry in &mut entries {
                for (index, mark) in entry.marks.iter_mut().enumerate() {
                    if mark.id.is_empty() {
                        // Every reader of the same legacy file gets the same IDs until
                        // the next locked write persists them, including duplicate rows.
                        let data = serde_json::to_vec(&*mark).map_err(|e| e.to_string())?;
                        mark.id = format!("legacy-{index}-{:x}", Sha256::digest(data));
                    }
                }
            }
            Ok(entries)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.to_string()),
    }
}

impl Reader {
    fn load_bookmarks(&mut self) -> bool {
        let Some(path) = self.path.as_ref() else {
            return false;
        };
        self.library.marks_loaded = true;
        match data_dir().and_then(|dir| records(&dir.join("bookmarks.json"))) {
            Ok(entries) => {
                self.library.marks = entries
                    .into_iter()
                    .find(|v| crate::session::same_path(&v.path, path))
                    .map(|v| v.marks)
                    .unwrap_or_default();
                self.library
                    .marks
                    .retain(|mark| mark.position.page < self.count);
                for mark in &mut self.library.marks {
                    mark.position = mark.position.normalized();
                }
                true
            }
            Err(e) => {
                self.message = e;
                false
            }
        }
    }

    pub(super) fn prepare_bookmarks(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.opening
            || self.library.marks_loaded
            || self.search.results_open
            || self.outline.tab != outline_panel::NavigationTab::Bookmarks
            || !self.sidebar_visible(window)
        {
            return;
        }
        let _ = self.load_bookmarks();
        cx.notify();
    }

    pub(super) fn show_bookmarks(&mut self, cx: &mut Context<Self>) {
        self.close_bookmark_menu();
        if !self.load_bookmarks() {
            cx.notify();
            return;
        }
        self.workspace_sidebar.set_open_manual(true);
        self.outline.tab = outline_panel::NavigationTab::Bookmarks;
        self.search.results_open = false;
        cx.notify();
    }

    pub(super) fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
        let Some(position) = self.current_position() else {
            return;
        };
        self.edit_bookmarks(
            move |marks| {
                if let Some(i) = marks
                    .iter()
                    .position(|b| b.is_page_bookmark() && b.position.page == position.page)
                {
                    marks.remove(i);
                    Ok(tr("已移除本页书签"))
                } else {
                    marks.push(Bookmark::new(position, None)?);
                    Ok(tr("已收藏当前阅读位置"))
                }
            },
            cx,
        );
    }

    pub(super) fn bookmark_selection(&mut self, cx: &mut Context<Self>) {
        let Some(selection) = self.selection.result.as_ref() else {
            return;
        };
        let Some((page, runs)) = selection.pages.first() else {
            return;
        };
        let Some(run) = runs.first() else { return };
        let Some(sheet) = self.layout.sheets.get(*page) else {
            return;
        };
        let Some(mut position) = self.current_position() else {
            return;
        };
        let anchor = self.layout.anchor(sheet.scroll_to_page_y(run.band.top));
        position.set_anchor(*page, anchor);
        let title = selection
            .can_copy
            .then(|| {
                selection
                    .text
                    .split_whitespace()
                    .flat_map(|word| word.chars().chain(std::iter::once(' ')))
                    .take(64)
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| crate::tr_format!("第 {} 页", "Page {}", page + 1));
        self.edit_bookmarks(
            move |marks| {
                if !marks.iter().any(|b| {
                    !b.is_page_bookmark()
                        && b.title.as_ref() == Some(&title)
                        && b.position.page == position.page
                        && (b.position.y - position.y).abs() < 0.0001
                }) {
                    marks.push(Bookmark::new(position, Some(title))?);
                }
                Ok(tr("已收藏当前阅读位置"))
            },
            cx,
        );
    }

    fn rename_bookmark(&mut self, mark: &Bookmark, title: String, cx: &mut Context<Self>) -> bool {
        self.edit_bookmarks(
            |marks| {
                mark.rename_in(marks, title)?;
                Ok(tr("已更新书签名称"))
            },
            cx,
        )
    }

    fn delete_bookmark(&mut self, mark: &Bookmark, cx: &mut Context<Self>) {
        self.edit_bookmarks(
            |marks| {
                marks.remove(mark.index_in(marks)?);
                Ok(tr("已移除书签"))
            },
            cx,
        );
    }

    fn edit_bookmarks(
        &mut self,
        edit: impl FnOnce(&mut Vec<Bookmark>) -> Result<&'static str, String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(path) = self.path.as_ref() else {
            return false;
        };
        let outcome = (|| {
            let dir = data_dir()?;
            let _guard = lock_data_file(&dir.join("bookmarks.lock")).map_err(|e| e.to_string())?;
            let file = dir.join("bookmarks.json");
            let mut entries = records(&file)?;
            let idx = entries
                .iter()
                .position(|v| crate::session::same_path(&v.path, path))
                .unwrap_or_else(|| {
                    entries.push(Entry {
                        path: path.clone(),
                        marks: Vec::new(),
                    });
                    entries.len() - 1
                });
            let marks = &mut entries[idx].marks;
            let message = edit(marks)?;
            marks.sort_by(|a, b| {
                a.position
                    .page
                    .cmp(&b.position.page)
                    .then(a.position.y.total_cmp(&b.position.y))
            });
            entries.retain(|entry| !entry.marks.is_empty());
            let bytes = serde_json::to_vec(&entries).map_err(|e| e.to_string())?;
            write_atomic(&file, &bytes).map_err(|e| e.to_string())?;
            Ok::<_, String>(message)
        })();
        let saved = outcome.is_ok();
        self.message = outcome.map(str::to_owned).unwrap_or_else(|e| e);
        self.show_bookmarks(cx);
        saved
    }

    pub(super) fn preview_list(&self, c: Colors, cx: &Context<Self>) -> AnyElement {
        let list = uniform_list(
            "thumbnails",
            self.count,
            cx.processor(move |r, range: Range<usize>, w, cx| {
                r.prepare_thumbnails(range.clone(), w, cx);
                range
                    .map(|i| {
                        let active = r.page == i;
                        let mut tile = div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(112.))
                            .h(px(124.));
                        if let Some(thumbnail) = r.library.thumbnails.get(&i) {
                            let page_size = r.sizes[i];
                            let (width, height) =
                                thumbnail_view(page_size, w.scale_factor()).display_size(page_size);
                            tile = tile.child(
                                div()
                                    .p(px(3.))
                                    .rounded(px(6.))
                                    .border_2()
                                    .border_color(if active {
                                        c.accent
                                    } else {
                                        transparent_black()
                                    })
                                    .when(active, |d| d.bg(c.selected))
                                    .child(
                                        div()
                                            .w(px(width))
                                            .h(px(height))
                                            .rounded(px(2.))
                                            .overflow_hidden()
                                            .shadow_sm()
                                            .when(!active && !c.dark, |d| {
                                                d.border_1().border_color(c.hairline())
                                            })
                                            .child(raster_layer(
                                                thumbnail.image.clone(),
                                                size(width, height),
                                            )),
                                    ),
                            );
                        } else {
                            tile = tile.child(
                                div()
                                    .p(px(3.))
                                    .rounded(px(6.))
                                    .border_2()
                                    .border_color(if active {
                                        c.accent
                                    } else {
                                        transparent_black()
                                    })
                                    .when(active, |d| d.bg(c.selected))
                                    .child(
                                        div()
                                            .w(px(70.))
                                            .h(px(96.))
                                            .rounded(px(2.))
                                            .bg(c.paper)
                                            .border_1()
                                            .border_color(c.hairline()),
                                    ),
                            );
                        }
                        div()
                            .id(("page-tile", i))
                            .tab_index(0)
                            .h(px(158.).max(px(138.) + w.rem_size() * 1.25))
                            .w_full()
                            .border_1()
                            .border_color(transparent_black())
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(4.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(c.canvas))
                            .focus(move |s| s.bg(c.selected).border_color(c.accent))
                            .child(tile)
                            .child(
                                div()
                                    .px(px(8.))
                                    .py(px(1.))
                                    .rounded_full()
                                    .text_size(gpui::rems(11. / 16.))
                                    .when(active, |d| {
                                        d.bg(c.accent)
                                            .text_color(c.on_accent)
                                            .font_weight(FontWeight::MEDIUM)
                                    })
                                    .when(!active, |d| d.text_color(c.muted))
                                    .child(crate::tr_format!("第 {} 页", "Page {}", i + 1)),
                            )
                            .on_click(cx.listener(move |r, _, w, cx| {
                                r.finish_sidebar_jump(w);
                                r.go_to(i, cx);
                            }))
                    })
                    .collect()
            }),
        );
        ScrollBar::list("page-scrollbar", &self.pages_scroll, c.muted, list).into_any_element()
    }

    pub(super) fn release_thumbnails(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.library.request = None;
        self.library.failed.clear();
        if !self.library.thumbnails.is_empty() {
            for (_, thumbnail) in self.library.thumbnails.drain() {
                cx.drop_image(thumbnail.image, Some(w));
            }
        }
    }

    fn prepare_thumbnails(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keep = range.start.saturating_sub(8)..range.end.saturating_add(8);
        // GPUI also requests item zero to measure every list, regardless of scroll position.
        if range != (0..1) {
            self.library.thumbnails.retain(|i, thumbnail| {
                if *i == 0 || keep.contains(i) {
                    true
                } else {
                    cx.drop_image(thumbnail.image.clone(), Some(window));
                    false
                }
            });
        }
        if self.library.request.is_some() {
            return;
        }
        let Some((i, view, requested_size)) = range.into_iter().find_map(|i| {
            let page_size = self.sizes[i];
            let view = thumbnail_view(page_size, window.scale_factor());
            let target = view.raster_size(page_size);
            let cached = self.library.thumbnails.get(&i).map(|t| &t.requested_size);
            (cached != Some(&target) && self.library.failed.get(&i) != Some(&target))
                .then_some((i, view, target))
        }) else {
            return;
        };
        let doc = self.document_id;
        let answer = self.worker.render_thumbnail(doc, i, view);
        self.library.request = Some((
            i,
            cx.spawn(async move |reader, cx| {
                let value = answer
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .and_then(|p| Raster::new(p, Vec::new()).ok());
                let _ = reader.update(cx, |r, cx| {
                    if r.document_id != doc {
                        return;
                    }
                    r.library.request = None;
                    if let Some(raster) = value {
                        r.library.failed.remove(&i);
                        let thumbnail = Thumbnail {
                            requested_size,
                            image: raster.image,
                        };
                        if let Some(old) = r.library.thumbnails.insert(i, thumbnail) {
                            cx.drop_image(old.image, None);
                        }
                    } else {
                        r.library.failed.insert(i, requested_size);
                    }
                    cx.notify();
                });
            }),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{Bookmark, Entry, records};

    #[test]
    fn named_selections_and_existing_page_bookmarks_share_the_same_file() {
        let json = r#"[{"path":"book.pdf","marks":[{"page":2,"y":0.25},{"page":2,"y":0.7,"title":"Second passage"}]}]"#;
        let entries: Vec<Entry> = serde_json::from_str(json).unwrap();
        let marks = &entries[0].marks;
        assert_eq!(marks[0].position.page, 2);
        assert_eq!(marks[0].position.y, 0.25);
        assert_eq!(marks[0].title, None);
        assert_eq!(marks[1].title.as_deref(), Some("Second passage"));
        let saved = serde_json::to_value(&entries).unwrap();
        assert!(saved[0]["marks"][0].get("title").is_none());
        assert_eq!(saved[0]["marks"][1]["page"], 2);
    }

    #[test]
    fn old_duplicate_bookmarks_remain_individually_editable_after_normalization_and_reload() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("bookmarks.json");
        std::fs::write(
            &file,
            r#"[{"path":"book.pdf","marks":[{"page":0,"y":1.5},{"page":0,"y":1.5}]}]"#,
        )
        .unwrap();
        let mut disk = records(&file).unwrap();
        let mut selected = records(&file).unwrap().remove(0).marks.remove(1);
        selected.position = selected.position.normalized();
        let marks = &mut disk[0].marks;
        assert_ne!(marks[0].id, selected.id);
        assert_eq!(selected.index_in(marks), Ok(1));
        selected.rename_in(marks, "新标题".into()).unwrap();
        assert!(marks[0].title.is_none());
        assert!(marks[1].is_page_bookmark());
        assert!(selected.index_in(marks).is_err());
        std::fs::write(&file, serde_json::to_vec(&disk).unwrap()).unwrap();
        let mut reloaded = records(&file).unwrap().remove(0).marks;
        let renamed = reloaded[1].clone();
        assert_eq!(renamed.label(), "新标题");
        assert_eq!(renamed.id, selected.id);
        reloaded.remove(renamed.index_in(&reloaded).unwrap());
        reloaded.push(Bookmark::new(renamed.position, renamed.title.clone()).unwrap());
        assert!(renamed.index_in(&reloaded).is_err());
        assert!(!reloaded[1].is_page_bookmark());
    }
}
