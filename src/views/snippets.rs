use chrono::Utc;
use hobel::{col, el, row, text, El};
use openterm_core::Snippet;
use uuid::Uuid;

use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::{mono, ts};

pub fn snippets_screen(s: &State, ui: &crate::theme::Ui) -> El {
    super::vault::section_screen(s, None, Vec::new(), [snippets_body(s, ui)], ui)
}

fn snippets_body(s: &State, p: &Palette) -> El {
    let mut wrap = col().w_full().gap(10.0).child(
        row()
            .w_full()
            .justify_between()
            .items_center()
            .child(
                text(format!("SNIPPETS ({})", s.vault.snippets.len()))
                    .font(ts(11.0, 700.0))
                    .color(p.text_subtle),
            )
            .child(
                el()
                    .key("snippet-add")
                    .px(12.0)
                    .py(7.0)
                    .radius(8.0)
                    .fill(p.accent)
                    .on_press(|st: &mut State| {
                        st.vault.snippets.push(Snippet {
                            id: Uuid::new_v4(),
                            label: "New Snippet".into(),
                            script: "echo {{msg}}".into(),
                            folder: None,
                            tags: Vec::new(),
                            updated_at: Utc::now(),
                        });
                        st.persist_vault();
                    })
                    .child(text("+ Snippet").font(ts(12.0, 700.0)).color(p.accent_text)),
            ),
    );

    for snip in &s.vault.snippets {
        let sid = snip.id;
        let script = snip.script.clone();
        wrap = wrap.child(
            col()
                .key(format!("snip/{sid}"))
                .w_full()
                .padding(12.0)
                .radius(12.0)
                .fill(p.surface)
                .border(1.0, p.border_subtle)
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(text(snip.label.clone()).font(ts(14.5, 600.0)).color(p.text))
                        .child(
                            row()
                                .gap(6.0)
                                .child(
                                    el().px(9.0)
                                        .py(5.0)
                                        .radius(7.0)
                                        .fill(p.surface_elevated)
                                        .on_press_tx(move |st: &mut State, tx| {
                                            tx.copy(&script);
                                            st.toast = Some("Snippet copied.".into());
                                        })
                                        .child(text("Copy").font(ts(11.5, 600.0)).color(p.text_muted)),
                                )
                                .child(
                                    el().px(9.0)
                                        .py(5.0)
                                        .radius(7.0)
                                        .fill(p.accent_soft)
                                        .on_press(move |st: &mut State| st.run_snippet_on_active(sid))
                                        .child(text("Run").font(ts(11.5, 700.0)).color(p.accent)),
                                )
                                .child(
                                    el().px(8.0)
                                        .py(5.0)
                                        .radius(7.0)
                                        .fill(p.surface_elevated)
                                        .on_press(move |st: &mut State| st.delete_snippet(sid))
                                        .child(text("×").font(ts(13.0, 700.0)).color(p.danger)),
                                ),
                        ),
                )
                .child(
                    el().w_full()
                        .padding(8.0)
                        .radius(7.0)
                        .fill(p.bg)
                        .clip_soft(0.0)
                        .child(
                            text(snip.script.clone())
                                .font(mono(11.5, 400.0))
                                .color(p.text_muted)
                                .wrap(),
                        ),
                ),
        );
    }

    wrap
}

/// The pages this feature owns.
pub fn page(_s: &State, _page: crate::state::pages::Page, _ui: &crate::theme::Ui) -> El {
    el()
}
