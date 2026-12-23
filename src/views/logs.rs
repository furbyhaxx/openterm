use hobel::{col, el, row, text, El};

use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::{mono, ts};

pub fn logs_screen(s: &State, ui: &crate::theme::Ui) -> El {
    super::vault::section_screen(s, None, Vec::new(), [logs_body(s, ui)], ui)
}

fn logs_body(s: &State, p: &Palette) -> El {
    let mut wrap = col().w_full().gap(10.0).child(
        text(format!("SESSION LOGS ({})", s.vault.session_logs.len()))
            .font(ts(11.0, 700.0))
            .color(p.text_subtle),
    );

    if s.vault.session_logs.is_empty() {
        return wrap.child(
            el().w_full()
                .padding(20.0)
                .radius(12.0)
                .fill(p.surface)
                .child(
                    text("Closed terminal sessions will appear here.")
                        .font(ts(13.0, 400.0))
                        .color(p.text_muted),
                ),
        );
    }

    for log in &s.vault.session_logs {
        let lid = log.id;
        wrap = wrap.child(
            col()
                .key(format!("log/{lid}"))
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
                        .child(text(log.host_label.clone()).font(ts(14.5, 600.0)).color(p.text))
                        .child(
                            row()
                                .gap(6.0)
                                .child(
                                    el().px(9.0)
                                        .py(5.0)
                                        .radius(7.0)
                                        .fill(p.surface_elevated)
                                        .on_press(move |st: &mut State| {
                                            if let Some(item) = st.vault.session_logs.iter_mut().find(|l| l.id == lid) {
                                                item.bookmarked = !item.bookmarked;
                                            }
                                            st.persist_vault();
                                        })
                                        .child(
                                            text(if log.bookmarked { "★ Saved" } else { "☆ Save" })
                                                .font(ts(11.5, 600.0))
                                                .color(if log.bookmarked { p.warning } else { p.text_muted }),
                                        ),
                                )
                                .child(
                                    el().px(8.0)
                                        .py(5.0)
                                        .radius(7.0)
                                        .fill(p.surface_elevated)
                                        .on_press(move |st: &mut State| st.delete_log(lid))
                                        .child(text("×").font(ts(13.0, 700.0)).color(p.danger)),
                                ),
                        ),
                )
                .child(if log.comment.is_empty() {
                    text(log.started_at.format("%Y-%m-%d %H:%M UTC").to_string())
                        .font(ts(11.0, 400.0))
                        .color(p.text_subtle)
                } else {
                    text(log.comment.clone()).font(ts(12.0, 500.0)).color(p.accent)
                })
                .child(
                    el().w_full()
                        .padding(8.0)
                        .radius(7.0)
                        .fill(p.bg)
                        .child(
                            text(log.content.chars().take(240).collect::<String>())
                                .font(mono(11.0, 400.0))
                                .color(p.text_muted),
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
