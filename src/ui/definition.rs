use super::*;
use crate::dictionary::{Entry, EntrySource};

pub(super) struct Definition {
    query: String,
    anchor: Point<Pixels>,
    entry: Option<Entry>,
}

impl Reader {
    pub(super) fn define_word(
        &mut self,
        word: &str,
        anchor: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.hide_selection_toolbar();
        self.dictionary
            .update(cx, |state, cx| state.ensure_loaded(cx));
        self.definition = Some(Definition {
            query: word.to_owned(),
            anchor,
            entry: None,
        });
        self.refresh_definition(cx);
    }

    pub(super) fn refresh_definition(&mut self, cx: &Context<Self>) {
        if let Some(card) = self.definition.as_mut() {
            card.entry = self
                .dictionary
                .read(cx)
                .dictionary
                .lookup(&card.query, self.prefs.match_lemma);
        }
    }

    pub(super) fn definition_card(
        &self,
        c: Colors,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Anchored> {
        let card = self.definition.as_ref()?;
        let entry = card.entry.as_ref();
        let word = entry.map_or(card.query.as_str(), |e| e.headword.as_str());
        let phonetic = entry
            .filter(|_| self.prefs.show_phonetic)
            .map(|e| e.phonetic.as_str())
            .filter(|s| !s.is_empty());
        let custom = entry.is_some_and(|e| e.source == EntrySource::Custom);
        let gloss = entry.map_or_else(
            || self.dictionary.read(cx).missing_word_hint(),
            |e| e.definition.as_str(),
        );
        let view = window.viewport_size();
        let popup = c
            .popup()
            .w(px(288.).min(view.width - px(12.)))
            .max_h(px(300.).min(view.height - px(12.)))
            .flex()
            .flex_col()
            .p_3()
            .shadow_md()
            .occlude()
            .on_mouse_down_out(cx.listener(|r, _, _, cx| {
                r.cancel_page_interaction();
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(gpui::rems(17. / 16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(word.to_owned()),
                    )
                    .child(self.header_button(
                        ("close-word", "\u{e711}", tr("关闭释义")),
                        None,
                        false,
                        c,
                        |r, _, cx| {
                            r.cancel_page_interaction();
                            cx.notify();
                        },
                        cx,
                    )),
            )
            .when(phonetic.is_some() || custom, |p| {
                p.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .text_sm()
                        .text_color(c.muted)
                        .when_some(phonetic, |row, s| row.child(s.to_owned()))
                        .when(custom, |row| row.child(tr("自定义词表"))),
                )
            })
            .child(
                div()
                    .id("word-gloss")
                    .mt_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .text_sm()
                    .child(gloss.to_owned()),
            );
        let above = card.anchor.y > view.height / 2.;
        let gap = if above { px(-12.) } else { px(12.) };
        Some(
            anchored()
                .anchor(if above {
                    Corner::BottomLeft
                } else {
                    Corner::TopLeft
                })
                .position(point(card.anchor.x, card.anchor.y + gap))
                .snap_to_window_with_margin(px(6.))
                .child(popup),
        )
    }
}
