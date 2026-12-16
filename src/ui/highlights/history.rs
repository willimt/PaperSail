use crate::pdf::{
    graphics::{Graphic, Kind},
    highlights::{Highlight, MarkEdit},
    notes::{Note, NoteTextEdit},
};
use std::collections::{BTreeMap, HashMap};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub(in crate::ui) enum TextBoxId {
    Embedded { page: usize, index: usize },
    Local(usize),
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub(in crate::ui) enum MarkId {
    Embedded { page: usize, index: usize },
    Local(usize),
}

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum MarkChange {
    Color([u8; 3]),
    Removed,
}

#[derive(Clone, Copy)]
pub(super) struct SelectedMark {
    pub id: MarkId,
    pub style: crate::pdf::highlights::TextStyle,
    pub original_color: [u8; 3],
    pub editable: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) enum Edit {
    Graphic(Graphic),
    ReplaceTextBox {
        id: TextBoxId,
        graphic: Graphic,
        // Rebuilt from the active history when replaying a recovery file.
        #[serde(skip)]
        previous: Option<usize>,
    },
    Highlight(Highlight),
    ChangeMark {
        id: MarkId,
        before: Option<MarkChange>,
        after: Option<MarkChange>,
    },
    Note {
        id: u64,
        before: Option<Note>,
        after: Option<Note>,
    },
    EmbeddedText {
        key: (usize, usize),
        before: Option<String>,
        after: Option<String>,
    },
}

struct PageMark {
    edit: usize,
    page_in_edit: usize,
}

pub(in crate::ui) struct AnnotationEditor {
    history: Vec<Edit>,
    cursor: usize,
    revision: u64,
    saved_cursor: Option<usize>,
    saved_empty: bool,
    by_page: HashMap<usize, Vec<PageMark>>,
    // Points to the current version while retaining the original stacking order.
    graphics_by_page: BTreeMap<(usize, TextBoxId), usize>,
    highlight_count: usize,
    changes: BTreeMap<MarkId, MarkChange>,
    pub(super) selected_mark: Option<SelectedMark>,
    notes: BTreeMap<(usize, u64), Note>,
    embedded_text: BTreeMap<(usize, usize), String>,
    next_note_id: u64,
    pub(super) last_copy: Option<std::path::PathBuf>,
    pub(super) saving: Option<super::SaveTarget>,
    pub(super) save_error: Option<String>,
}

impl Default for AnnotationEditor {
    fn default() -> Self {
        Self {
            history: Vec::new(),
            cursor: 0,
            revision: 0,
            saved_cursor: Some(0),
            saved_empty: true,
            by_page: HashMap::new(),
            graphics_by_page: BTreeMap::new(),
            highlight_count: 0,
            changes: BTreeMap::new(),
            selected_mark: None,
            notes: BTreeMap::new(),
            embedded_text: BTreeMap::new(),
            next_note_id: 0,
            last_copy: None,
            saving: None,
            save_error: None,
        }
    }
}

impl AnnotationEditor {
    fn page_graphics(&self, page: usize) -> impl DoubleEndedIterator<Item = (TextBoxId, &Graphic)> {
        let first = (page, TextBoxId::Embedded { page, index: 0 });
        let last = (page, TextBoxId::Local(usize::MAX));
        self.graphics_by_page
            .range(first..=last)
            .map(|(&(_, id), &i)| (id, self.graphic_at(i)))
    }

    fn graphic_at(&self, i: usize) -> &Graphic {
        match &self.history[i] {
            Edit::Graphic(g) | Edit::ReplaceTextBox { graphic: g, .. } => g,
            _ => unreachable!("graphic page index"),
        }
    }

    pub(in crate::ui) fn graphics_on_page(&self, page: usize) -> impl Iterator<Item = &Graphic> {
        self.page_graphics(page).map(|(_, g)| g)
    }

    pub(in crate::ui) fn text_boxes_on_page(
        &self,
        page: usize,
    ) -> impl DoubleEndedIterator<Item = (TextBoxId, &Graphic)> {
        self.page_graphics(page)
            .filter(|(_, g)| g.kind == Kind::Text)
    }

    pub(in crate::ui) fn edited_pdf_text_box_indices(
        &self,
        page: usize,
    ) -> impl Iterator<Item = usize> {
        let embedded = |index| (page, TextBoxId::Embedded { page, index });
        self.graphics_by_page
            .range(embedded(0)..=embedded(usize::MAX))
            .filter_map(|((_, id), _)| match id {
                TextBoxId::Embedded { index, .. } => Some(*index),
                TextBoxId::Local(_) => None,
            })
    }

    pub(in crate::ui) fn text_box(&self, id: TextBoxId) -> Option<&Graphic> {
        let page = match id {
            TextBoxId::Embedded { page, .. } => page,
            TextBoxId::Local(i) => match self.history.get(i)? {
                Edit::Graphic(g) if g.kind == Kind::Text => g.page,
                _ => return None,
            },
        };
        self.graphics_by_page
            .get(&(page, id))
            .map(|&i| self.graphic_at(i))
    }

    fn text_box_edit(id: Option<TextBoxId>, mut graphic: Graphic) -> Edit {
        graphic.source_index = match id {
            Some(TextBoxId::Embedded { index, .. }) => Some(index),
            _ => None,
        };
        match id {
            None => Edit::Graphic(graphic),
            Some(id) => Edit::ReplaceTextBox {
                id,
                graphic,
                previous: None,
            },
        }
    }

    pub(in crate::ui) fn set_text_box(
        &mut self,
        id: Option<TextBoxId>,
        graphic: Graphic,
    ) -> TextBoxId {
        let key = id.unwrap_or(TextBoxId::Local(self.cursor));
        self.push(Self::text_box_edit(id, graphic));
        key
    }

    pub(super) fn recovery_edits(
        &self,
        pending: Option<(Option<TextBoxId>, Graphic)>,
    ) -> Vec<Edit> {
        let mut edits = self.history[..self.cursor].to_vec();
        if let Some((id, graphic)) = pending {
            edits.push(Self::text_box_edit(id, graphic));
        }
        edits
    }
    pub(super) fn restore_edits(&mut self, history: Vec<Edit>) {
        for edit in history {
            if let Edit::Note { id, .. } = &edit {
                self.next_note_id = self.next_note_id.max(id.saturating_add(1));
            }
            self.push(edit);
        }
        // Recovered operations are relative to the original PDF on disk.
        self.saved_cursor = Some(0);
        self.saved_empty = true;
    }
    pub(in crate::ui) fn revision(&self) -> u64 {
        self.revision
    }

    pub(in crate::ui) fn graphics(&self) -> impl Iterator<Item = &Graphic> {
        self.graphics_by_page.values().map(|&i| self.graphic_at(i))
    }
    pub(in crate::ui) fn add_graphic(&mut self, g: crate::pdf::graphics::Graphic) {
        self.push(Edit::Graphic(g));
    }
    pub(in crate::ui) fn has_annotations(&self) -> bool {
        self.highlight_count > 0
            || self
                .changes
                .keys()
                .any(|id| matches!(id, MarkId::Embedded { .. }))
            || !self.notes.is_empty()
            || !self.embedded_text.is_empty()
            || !self.graphics_by_page.is_empty()
    }

    pub(super) fn dirty(&self) -> bool {
        self.saved_cursor != Some(self.cursor) && (self.has_annotations() || !self.saved_empty)
    }

    pub(super) fn mark_saved(&mut self) {
        self.saved_cursor = Some(self.cursor);
        self.saved_empty = !self.has_annotations();
    }

    pub(super) fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub(super) fn can_redo(&self) -> bool {
        self.cursor < self.history.len()
    }

    fn page_marks(&self, page: usize) -> &[PageMark] {
        let Some(entries) = self.by_page.get(&page) else {
            return &[];
        };
        &entries[..entries.partition_point(|entry| entry.edit < self.cursor)]
    }

    pub(in crate::ui) fn page_has_marks(&self, page: usize) -> bool {
        self.highlights_on_page(page).next().is_some()
    }

    pub(in crate::ui) fn highlights_on_page(
        &self,
        page: usize,
    ) -> impl DoubleEndedIterator<Item = (&Highlight, usize, MarkId)> {
        self.page_marks(page).iter().filter_map(|entry| {
            let Edit::Highlight(mark) = &self.history[entry.edit] else {
                unreachable!("highlight page index")
            };
            let id = MarkId::Local(entry.edit);
            (self.changes.get(&id) != Some(&MarkChange::Removed)).then_some((
                mark,
                entry.page_in_edit,
                id,
            ))
        })
    }

    pub(super) fn mark_color(&self, id: MarkId, original: [u8; 3]) -> Option<[u8; 3]> {
        match self.changes.get(&id) {
            Some(MarkChange::Removed) => None,
            Some(MarkChange::Color(color)) => Some(*color),
            None => Some(original),
        }
    }

    pub(in crate::ui) fn embedded_mark_removed(&self, page: usize, index: usize) -> bool {
        self.changes.get(&MarkId::Embedded { page, index }) == Some(&MarkChange::Removed)
    }

    pub(in crate::ui) fn changed_mark_indices(&self, page: usize) -> impl Iterator<Item = usize> {
        let key = |index| MarkId::Embedded { page, index };
        self.changes
            .range(key(0)..=key(usize::MAX))
            .filter_map(|(id, _)| match id {
                MarkId::Embedded { index, .. } => Some(*index),
                _ => None,
            })
    }

    pub(in crate::ui) fn mark_edits(&self) -> Vec<MarkEdit> {
        self.changes
            .iter()
            .filter_map(|(id, change)| {
                let MarkId::Embedded { page, index } = *id else {
                    return None;
                };
                let color = match change {
                    MarkChange::Removed => None,
                    MarkChange::Color(rgb) => Some(*rgb),
                };
                Some(MarkEdit { page, index, color })
            })
            .collect()
    }

    pub(super) fn change_mark(&mut self, mark: SelectedMark, color: Option<[u8; 3]>) {
        let after = match color {
            Some(rgb) if rgb == mark.original_color => None,
            Some(rgb) => Some(MarkChange::Color(rgb)),
            None => Some(MarkChange::Removed),
        };
        let before = self.changes.get(&mark.id).copied();
        if before != after {
            self.push(Edit::ChangeMark {
                id: mark.id,
                before,
                after,
            });
        }
    }

    pub(in crate::ui) fn notes_on_page(&self, page: usize) -> impl Iterator<Item = (u64, &Note)> {
        self.notes
            .range((page, 0)..=(page, u64::MAX))
            .map(|(&(_, id), note)| (id, note))
    }

    pub(in crate::ui) fn embedded_text(&self, page: usize, index: usize) -> Option<&str> {
        self.embedded_text.get(&(page, index)).map(String::as_str)
    }

    pub(in crate::ui) fn notes(&self) -> impl Iterator<Item = &Note> {
        self.notes.values()
    }

    pub(in crate::ui) fn highlights(&self) -> impl Iterator<Item = (&Highlight, [u8; 3])> {
        self.history[..self.cursor]
            .iter()
            .enumerate()
            .filter_map(|(index, edit)| match edit {
                Edit::Highlight(mark) => self
                    .mark_color(MarkId::Local(index), mark.color)
                    .map(|color| (mark, color)),
                _ => None,
            })
    }

    pub(in crate::ui) fn snapshot(&self) -> (Vec<Highlight>, Vec<Note>, Vec<NoteTextEdit>) {
        let highlights = self
            .highlights()
            .map(|(mark, color)| Highlight {
                color,
                ..mark.clone()
            })
            .collect();
        let edits = self
            .embedded_text
            .iter()
            .map(|(&(page, index), text)| NoteTextEdit {
                page,
                index,
                text: text.clone(),
            })
            .collect();
        (highlights, self.notes.values().cloned().collect(), edits)
    }

    pub(super) fn add_highlight(&mut self, highlight: Highlight) {
        self.push(Edit::Highlight(highlight));
    }

    pub(super) fn change_note(&mut self, id: Option<u64>, after: Option<Note>) {
        let (id, before) = match id {
            Some(id) => {
                let Some((_, note)) = self.notes.iter().find(|((_, key), _)| *key == id) else {
                    return;
                };
                (id, Some(note.clone()))
            }
            None => {
                let id = self.next_note_id;
                self.next_note_id += 1;
                (id, None)
            }
        };
        if before != after {
            self.push(Edit::Note { id, before, after });
        }
    }

    pub(super) fn change_embedded_note(
        &mut self,
        page: usize,
        index: usize,
        original: &str,
        text: String,
    ) {
        let key = (page, index);
        let before = self.embedded_text.get(&key).cloned();
        let after = (text != original).then_some(text);
        if before != after {
            self.push(Edit::EmbeddedText { key, before, after });
        }
    }

    fn push(&mut self, mut edit: Edit) {
        if let Edit::ReplaceTextBox {
            id,
            graphic,
            previous,
        } = &mut edit
        {
            *previous = self.graphics_by_page.get(&(graphic.page, *id)).copied();
        }
        if self.can_redo() {
            if self.saved_cursor.is_some_and(|saved| saved > self.cursor) {
                self.saved_cursor = None;
            }
            self.history.truncate(self.cursor);
            self.by_page.retain(|_, entries| {
                entries.truncate(entries.partition_point(|entry| entry.edit < self.cursor));
                !entries.is_empty()
            });
        }
        if let Edit::Highlight(mark) = &edit {
            for (index, (page, _)) in mark.pages.iter().enumerate() {
                self.by_page.entry(*page).or_default().push(PageMark {
                    edit: self.cursor,
                    page_in_edit: index,
                });
            }
        }
        self.history.push(edit);
        self.step(true);
    }

    pub(super) fn step(&mut self, redo: bool) -> bool {
        let index = if redo {
            if !self.can_redo() {
                return false;
            }
            self.cursor += 1;
            self.cursor - 1
        } else {
            if !self.can_undo() {
                return false;
            }
            self.cursor -= 1;
            self.cursor
        };
        match &self.history[index] {
            Edit::Graphic(g) => {
                let key = (g.page, TextBoxId::Local(index));
                if redo {
                    self.graphics_by_page.insert(key, index);
                } else {
                    self.graphics_by_page.remove(&key);
                }
            }
            Edit::ReplaceTextBox {
                id,
                graphic,
                previous,
            } => {
                let key = (graphic.page, *id);
                if let Some(version) = if redo { Some(index) } else { *previous } {
                    self.graphics_by_page.insert(key, version);
                } else {
                    self.graphics_by_page.remove(&key);
                }
            }
            Edit::Highlight(_) => {
                if redo {
                    self.highlight_count += 1;
                } else {
                    self.highlight_count -= 1;
                }
            }
            Edit::ChangeMark { id, before, after } => {
                let (old, new) = if redo {
                    (before, after)
                } else {
                    (after, before)
                };
                if let MarkId::Local(_) = id {
                    if *old == Some(MarkChange::Removed) {
                        self.highlight_count += 1;
                    }
                    if *new == Some(MarkChange::Removed) {
                        self.highlight_count -= 1;
                    }
                }
                if let Some(change) = new {
                    self.changes.insert(*id, *change);
                } else {
                    self.changes.remove(id);
                }
            }
            Edit::Note { id, before, after } => {
                let (old, new) = if redo {
                    (before, after)
                } else {
                    (after, before)
                };
                if let Some(note) = old {
                    self.notes.remove(&(note.page, *id));
                }
                if let Some(note) = new {
                    self.notes.insert((note.page, *id), note.clone());
                }
            }
            Edit::EmbeddedText { key, before, after } => {
                if let Some(text) = if redo { after } else { before } {
                    self.embedded_text.insert(*key, text.clone());
                } else {
                    self.embedded_text.remove(key);
                }
            }
        }
        self.revision += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(pages: &[usize]) -> Highlight {
        Highlight {
            style: Default::default(),
            pages: pages.iter().map(|&page| (page, vec![])).collect(),
            color: [255, 220, 64],
        }
    }

    fn note(page: usize, text: &str) -> Note {
        Note {
            page,
            x: 0.3,
            y: 0.4,
            text: text.into(),
        }
    }

    fn text_box(text: &str, x: f32) -> Graphic {
        Graphic {
            kind: Kind::Text,
            page: 0,
            color: [0; 3],
            weight: 1.,
            caption: Some(text.into()),
            paths: vec![vec![[x, 0.2], [x + 0.1, 0.3]]],
            image: None,
            source_index: None,
            text_layout: Some(crate::pdf::graphics::TextLayout {
                bounds: [x, 0.2, x + 0.1, 0.3],
                font_size: 12.,
                family: crate::pdf::graphics::DEFAULT_TEXT_FAMILY.into(),
            }),
        }
    }

    #[test]
    fn editing_and_moving_boxes_preserves_z_order_and_pdf_identity_through_recovery() {
        let mut editor = AnnotationEditor::default();
        let local = editor.set_text_box(None, text_box("first", 0.1));
        let other = editor.set_text_box(None, text_box("second", 0.4));
        let embedded = TextBoxId::Embedded { page: 0, index: 2 };
        editor.set_text_box(Some(embedded), text_box("updated original", 0.3));
        assert_eq!(
            editor.edited_pdf_text_box_indices(0).collect::<Vec<_>>(),
            [2]
        );
        assert_eq!(editor.edited_pdf_text_box_indices(1).count(), 0);
        editor.mark_saved();
        editor.set_text_box(Some(local), text_box("moved", 0.6));
        assert_eq!(
            editor
                .text_boxes_on_page(0)
                .map(|(id, _)| id)
                .collect::<Vec<_>>(),
            [embedded, local, other]
        );
        assert!(editor.step(false));
        assert!(!editor.dirty());
        assert_eq!(
            editor
                .text_box(local)
                .unwrap()
                .text_layout
                .as_ref()
                .unwrap()
                .bounds[0],
            0.1
        );
        assert!(editor.step(true));
        assert_eq!(
            editor
                .text_box(local)
                .unwrap()
                .text_layout
                .as_ref()
                .unwrap()
                .bounds[0],
            0.6
        );

        let pending = text_box("uncommitted\n修改", 0.7);
        let draft =
            serde_json::to_vec(&editor.recovery_edits(Some((Some(embedded), pending)))).unwrap();
        let mut recovered = AnnotationEditor::default();
        recovered.restore_edits(serde_json::from_slice(&draft).unwrap());
        assert_eq!(recovered.graphics().count(), 3);
        let restored = recovered.text_box(embedded).unwrap();
        assert_eq!(restored.caption.as_deref(), Some("uncommitted\n修改"));
        assert_eq!(restored.source_index, Some(2));
        assert_eq!(restored.text_layout.as_ref().unwrap().bounds[0], 0.7);
        assert!(recovered.step(false));
        assert_eq!(
            recovered.text_box(embedded).unwrap().caption.as_deref(),
            Some("updated original")
        );
        assert!(recovered.step(false));
        assert!(recovered.step(false));
        assert!(recovered.text_box(embedded).is_none());
        assert_eq!(recovered.edited_pdf_text_box_indices(0).count(), 0);
        recovered.set_text_box(Some(other), text_box("branch", 0.4));
        assert!(!recovered.can_redo());
        assert_eq!(recovered.graphics().count(), 2);
    }

    #[test]
    fn changing_marks_preserves_identity_through_undo_and_recovery() {
        let mut editor = AnnotationEditor::default();
        let original = mark(&[0, 3]);
        editor.add_highlight(original.clone());
        let local = SelectedMark {
            id: MarkId::Local(0),
            style: original.style,
            original_color: original.color,
            editable: true,
        };
        let embedded = SelectedMark {
            id: MarkId::Embedded { page: 3, index: 2 },
            style: original.style,
            original_color: [0; 3],
            editable: true,
        };
        let blue = [0, 90, 230];
        editor.change_mark(local, Some(blue));
        assert_eq!(editor.snapshot().0[0].color, blue);
        editor.change_mark(local, None);
        assert!(!editor.has_annotations() && !editor.page_has_marks(3));
        editor.change_mark(embedded, Some(blue));
        editor.change_mark(embedded, None);
        let mut restored = AnnotationEditor::default();
        let json = serde_json::to_vec(&editor.recovery_edits(None)).unwrap();
        restored.restore_edits(serde_json::from_slice(&json).unwrap());
        assert!(restored.embedded_mark_removed(3, 2));
        assert!(restored.snapshot().0.is_empty());
        restored.step(false);
        assert_eq!(
            restored.mark_edits(),
            [MarkEdit {
                page: 3,
                index: 2,
                color: Some(blue)
            }]
        );
        restored.step(false);
        assert!(restored.mark_edits().is_empty() && !restored.has_annotations());
        restored.step(false);
        assert!(restored.page_has_marks(0) && restored.page_has_marks(3));
        assert_eq!(restored.snapshot().0[0].color, blue);
        restored.change_mark(local, Some(original.color));
        assert_eq!(restored.snapshot().0, [original]);
        assert!(!restored.can_redo());
    }

    #[test]
    fn undo_then_branch_preserves_the_active_highlight_page_index() {
        let mut editor = AnnotationEditor::default();
        editor.add_highlight(mark(&[1, 3]));
        editor.mark_saved();
        editor.step(false);
        assert!(editor.dirty() && !editor.page_has_marks(3));
        editor.step(true);
        assert!(!editor.dirty());
        assert_eq!(editor.highlights_on_page(3).next().unwrap().1, 1);
        editor.step(false);
        editor.add_highlight(mark(&[5]));
        assert!(editor.dirty() && editor.page_has_marks(5));
        assert!(!editor.page_has_marks(1) && !editor.can_redo());
    }

    #[test]
    fn mixed_history_exports_only_live_annotations_and_restores_note_text() {
        let mut editor = AnnotationEditor::default();
        editor.change_note(None, Some(note(1, "先核对水位")));
        let (id, _) = editor.notes_on_page(1).next().unwrap();
        editor.change_note(Some(id), None);
        assert!(!editor.has_annotations() && !editor.dirty());
        editor.step(false);
        editor.add_highlight(mark(&[0, 1]));
        editor.mark_saved();
        editor.change_note(Some(id), Some(note(1, "已经核对 ✓")));
        editor.change_note(Some(id), None);
        assert_eq!(editor.snapshot().0, [mark(&[0, 1])]);
        assert!(editor.snapshot().1.is_empty());
        editor.step(false);
        assert_eq!(editor.snapshot().1, [note(1, "已经核对 ✓")]);
        editor.step(false);
        assert!(!editor.dirty());
        editor.step(false);
        assert!(editor.dirty() && !editor.page_has_marks(0));
        editor.change_note(None, Some(note(2, "下一页")));
        assert!(!editor.can_redo());
        assert!(editor.snapshot().0.is_empty());
        assert_eq!(
            editor.snapshot().1,
            [note(1, "先核对水位"), note(2, "下一页")]
        );
        assert_ne!(id, editor.notes_on_page(2).next().unwrap().0);
    }

    #[test]
    fn revising_an_embedded_note_keeps_its_identity_and_can_restore_the_original() {
        let mut editor = AnnotationEditor::default();
        editor.change_embedded_note(2, 4, "初版", "修订一".into());
        editor.mark_saved();
        editor.change_embedded_note(2, 4, "初版", "修订二".into());
        assert_eq!(editor.snapshot().2.len(), 1);
        assert_eq!(editor.embedded_text(2, 4), Some("修订二"));
        editor.step(false);
        assert!(!editor.dirty());
        editor.change_embedded_note(2, 4, "初版", "初版".into());
        assert!(editor.snapshot().2.is_empty() && editor.dirty());
        editor.step(false);
        assert_eq!(editor.embedded_text(2, 4), Some("修订一"));
    }
}
