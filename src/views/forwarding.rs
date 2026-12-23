use hobel::{col, el, row, text, El};
use openterm_core::ForwardKind;

use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts};

pub fn forwarding_screen(s: &State, ui: &crate::theme::Ui) -> El {
    super::vault::section_screen(s, None, Vec::new(), [forwarding_body(s, ui)], ui)
}

fn forwarding_body(s: &State, p: &Palette) -> El {
    let mut wrap = col().w_full().gap(10.0);

    wrap = wrap.child(
        col()
            .w_full()
            .padding(14.0)
            .radius(14.0)
            .fill(p.surface)
            .border(1.0, p.border_subtle)
            .gap(8.0)
            .child(text("New Port Forward Rule").font(ts(14.0, 600.0)).color(p.text))
            .child(
                row()
                    .gap(6.0)
                    .child(kind_chip("Local (-L)", ForwardKind::Local, s.forward_draft.kind, p))
                    .child(kind_chip("Remote (-R)", ForwardKind::Remote, s.forward_draft.kind, p))
                    .child(kind_chip("SOCKS5 (-D)", ForwardKind::DynamicSocks5, s.forward_draft.kind, p)),
            )
            .child(
                row()
                    .gap(8.0)
                    .child(
                        el().grow(1.0)
                            .px(10.0)
                            .py(7.0)
                            .radius(8.0)
                            .fill(p.bg)
                            .border(1.0, p.border)
                            .child(single_input(
                                "fwd-label",
                                &s.edits.fwd_label,
                                "Label",
                                p,
                                false,
                                |st| &mut st.edits.fwd_label,
                            )),
                    )
                    .child(
                        el().w(88.0)
                            .px(10.0)
                            .py(7.0)
                            .radius(8.0)
                            .fill(p.bg)
                            .border(1.0, p.border)
                            .child(single_input(
                                "fwd-port",
                                &s.edits.fwd_port,
                                "8080",
                                p,
                                false,
                                |st| &mut st.edits.fwd_port,
                            )),
                    ),
            )
            .child(
                el().px(14.0)
                    .py(8.0)
                    .radius(8.0)
                    .fill(p.accent)
                    .on_press(|st: &mut State| {
                        st.forward_draft.label = st.edits.fwd_label.text.clone();
                        st.forward_draft.bind_port = st.edits.fwd_port.text.clone();
                        st.edits.fwd_label = hobel::TextEdit::default();
                        st.save_forward_draft();
                    })
                    .child(text("Add Rule").font(ts(12.5, 700.0)).color(p.accent_text)),
            ),
    );

    for rule in &s.vault.port_forwards {
        let rid = rule.id;
        let rule_clone = rule.clone();
        let is_active = s.active_forwards.iter().any(|f| f.rule.id == rid && f.active);
        let status_txt = s
            .active_forwards
            .iter()
            .find(|f| f.rule.id == rid)
            .map(|f| f.status.clone())
            .unwrap_or_else(|| "Stopped".into());
        wrap = wrap.child(
            row()
                .key(format!("fwd/{rid}"))
                .w_full()
                .padding(12.0)
                .radius(12.0)
                .fill(p.surface)
                .border(1.0, p.border_subtle)
                .justify_between()
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(rule.label.clone()).font(ts(14.0, 600.0)).color(p.text))
                        .child(
                            text(format!(
                                "{} {}:{} -> {}:{} · {}",
                                rule.kind.flag(),
                                rule.bind_host,
                                rule.bind_port,
                                rule.target_host,
                                rule.target_port,
                                status_txt
                            ))
                            .font(mono(11.0, 400.0))
                            .color(if is_active { p.badge_zellij } else { p.text_muted }),
                        ),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(
                            el().px(10.0)
                                .py(6.0)
                                .radius(7.0)
                                .fill(if is_active { p.surface_elevated } else { p.accent_soft })
                                .on_press(move |st: &mut State| {
                                    if is_active {
                                        st.stop_port_forward(rid);
                                    } else {
                                        st.start_port_forward(rule_clone.clone());
                                    }
                                })
                                .child(
                                    text(if is_active { "Stop" } else { "Start" })
                                        .font(ts(11.5, 700.0))
                                        .color(if is_active { p.text } else { p.accent }),
                                ),
                        )
                        .child(
                            el().px(8.0)
                                .py(6.0)
                                .radius(7.0)
                                .fill(p.surface_elevated)
                                .on_press(move |st: &mut State| st.delete_forward(rid))
                                .child(text("×").font(ts(13.0, 700.0)).color(p.danger)),
                        ),
                ),
        );
    }

    wrap
}

fn kind_chip(lbl: &'static str, kind: ForwardKind, cur: ForwardKind, p: &Palette) -> El {
    let active = kind == cur;
    el().px(10.0)
        .py(6.0)
        .radius(8.0)
        .fill(if active { p.accent_soft } else { p.bg })
        .border(1.0, if active { p.accent } else { p.border_subtle })
        .on_press(move |st: &mut State| st.forward_draft.kind = kind)
        .child(
            text(lbl)
                .font(ts(11.5, 600.0))
                .color(if active { p.accent } else { p.text_muted }),
        )
}

/// The pages this feature owns.
pub fn page(_s: &State, _page: crate::state::pages::Page, _ui: &crate::theme::Ui) -> El {
    el()
}
