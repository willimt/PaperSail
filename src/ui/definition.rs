use super::*;
use crate::dictionary::{Entry, EntrySource};

pub(super) struct Definition {
    query: String,
    anchor: Point<Pixels>,
    entry: Option<Entry>,
    scroll: ScrollHandle,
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
            scroll: ScrollHandle::new(),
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
        let above = card.anchor.y > view.height / 2.;
        let available = if above {
            card.anchor.y
        } else {
            view.height - card.anchor.y
        };
        let width = (window.rem_size() * 18.).clamp(px(288.), px(448.));
        let height = (window.rem_size() * 18.5).clamp(px(300.), px(416.));
        let compact = available < window.rem_size() * 11.;
        let popup = c
            .popup()
            .w(width.min(view.width - px(12.)))
            .max_h(
                height
                    .min((available - px(20.)).max(px(164.)))
                    .min(view.height - px(12.)),
            )
            .flex()
            .flex_col()
            .px(px(13.))
            .py(px(if compact { 8. } else { 12. }))
            .line_height(relative(1.4))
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
                            .line_clamp(2)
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
                        .text_size(rems(12. / 16.))
                        .text_color(c.muted)
                        .when_some(phonetic, |row, s| {
                            row.child(div().line_clamp(2).child(s.to_owned()))
                        })
                        .when(custom, |row| row.child(tr("自定义词表"))),
                )
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .mt(px(8.))
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(c.hairline())
                    .min_h_0()
                    .child(
                        div()
                            .id("word-gloss")
                            .min_h_0()
                            .pr(px(12.))
                            .overflow_y_scroll()
                            .track_scroll(&card.scroll)
                            .text_size(crate::typography::BODY)
                            .child(gloss.to_owned()),
                    )
                    .child(ScrollBar::vertical("word-scroll", &card.scroll, c.muted)),
            );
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
