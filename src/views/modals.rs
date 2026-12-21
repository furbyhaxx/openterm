use hobel::{col, el, row, text, El};
use openterm_ssh::HostKeyVerdict;
use openterm_zellij::attach_command;

use crate::state::State;
use crate::theme::{hexa, Palette};
use crate::views::ui::{border_bottom, mono, single_input, ts};

pub fn update_banner(version: &str, p: &Palette) -> El {
    border_bottom(
        row()
            .key("update-banner")
            .w_full()
            .px(14.0)
            .py(10.0)
            .fill(p.surface_elevated)
            .justify_between()
            .items_center(),
        1.0,
        p.accent,
    )
    .child(
        text(format!("OpenTerm v{version} ready"))
            .font(ts(13.0, 600.0))
            .color(p.text),
    )
    .child(
        row()
            .gap(8.0)
            .child(
                el()
                    .key("banner-skip")
                    .px(10.0)
                    .py(6.0)
                    .radius(7.0)
                    .fill(p.surface)
                    .on_press(|st: &mut State| st.skip_staged_update())
                    .child(text("Skip").font(ts(12.0, 600.0)).color(p.text_muted)),
            )
            .child(
                el()
                    .key("banner-update")
                    .px(12.0)
                    .py(6.0)
                    .radius(7.0)
                    .fill(p.accent)
                    .on_press(|st: &mut State| st.install_staged_update())
                    .child(text("Update").font(ts(12.0, 700.0)).color(p.accent_text)),
            ),
    )
}

pub fn active_modal(s: &State, p: &Palette) -> Option<El> {
    if let Some(draft) = &s.host_editor {
        return Some(super::host_editor::host_editor_modal(s, draft, p));
    }

    if let Some(hk) = &s.host_key_prompt {
        let changed = hk.info.previous_fingerprint.is_some();
        let title = if changed {
            "Host Key Changed!"
        } else {
            "Verify Host Key"
        };
        return Some(backdrop(
            col()
                .w_full()
                .max_w(440.0)
                .padding(20.0)
                .radius(18.0)
                .fill(p.surface)
                .border(1.0, if changed { p.danger } else { p.border })
                .gap(12.0)
                .child(
                    text(title)
                        .font(ts(18.0, 700.0))
                        .color(if changed { p.danger } else { p.text }),
                )
                .child(
                    text(format!(
                        "{}:{} ({})",
                        hk.info.host, hk.info.port, hk.info.algorithm
                    ))
                    .font(mono(13.0, 600.0))
                    .color(p.text),
                )
                .child(
                    el().w_full()
                        .padding(10.0)
                        .radius(8.0)
                        .fill(p.bg)
                        .clip_soft(0.0)
                        .child(
                            text(hk.info.fingerprint_sha256.clone())
                                .font(mono(9.5, 500.0))
                                .color(if changed { p.danger } else { p.accent })
                                .wrap(),
                        ),
                )
                .child(if let Some(prev) = &hk.info.previous_fingerprint {
                    el().w_full()
                        .padding(10.0)
                        .radius(8.0)
                        .fill(p.bg)
                        .border(1.0, p.danger)
                        .child(
                            col()
                                .gap(2.0)
                                .child(
                                    text("Previously trusted fingerprint (possible MITM!):")
                                        .font(ts(11.5, 700.0))
                                        .color(p.danger),
                                )
                                .child(
                                    text(prev.clone())
                                        .font(mono(11.0, 500.0))
                                        .color(p.text_muted),
                                ),
                        )
                } else {
                    el()
                })
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .justify_between()
                        .child(
                            el().min_h(48.0)
                                .px(12.0)
                                .radius(10.0)
                                .fill(p.surface_elevated)
                                .center()
                                .label("Reject")
                                .on_press(|st: &mut State| {
                                    st.resolve_host_key_prompt(HostKeyVerdict::Reject)
                                })
                                .child(text("Reject").font(ts(14.0, 600.0)).color(p.danger)),
                        )
                        .child(
                            el().min_h(48.0)
                                .px(12.0)
                                .radius(10.0)
                                .fill(p.surface_elevated)
                                .center()
                                .label("Trust Once")
                                .on_press(|st: &mut State| {
                                    st.resolve_host_key_prompt(HostKeyVerdict::TrustOnce)
                                })
                                .child(text("Trust Once").font(ts(14.0, 600.0)).color(p.text)),
                        )
                        .child(
                            el().min_h(48.0)
                                .px(14.0)
                                .radius(10.0)
                                .fill(p.accent)
                                .center()
                                .label("Trust and save")
                                .on_press(|st: &mut State| {
                                    st.resolve_host_key_prompt(HostKeyVerdict::TrustAndRemember)
                                })
                                .child(text("Trust & Save").font(ts(14.0, 700.0)).color(p.accent_text)),
                        ),
                ),
        ));
    }

    if let Some(sp) = &s.snippet_prompt {
        let mut fields = col().w_full().gap(8.0);
        for (idx, (k, _)) in sp.vars.iter().enumerate() {
            let edit_ref = s.edits.snippet_vars.get(idx)?;
            fields = fields.child(
                col()
                    .w_full()
                    .gap(3.0)
                    .child(text(k.clone()).font(ts(12.0, 600.0)).color(p.text_muted))
                    .child(
                        el().w_full()
                            .px(10.0)
                            .py(8.0)
                            .radius(8.0)
                            .fill(p.bg)
                            .border(1.0, p.border)
                            .child(single_input(
                                format!("snip-var/{idx}"),
                                edit_ref,
                                k.clone(),
                                p,
                                false,
                                move |st| &mut st.edits.snippet_vars[idx],
                            )),
                    ),
            );
        }
        return Some(backdrop(
            col()
                .w_full()
                .max_w(420.0)
                .padding(18.0)
                .radius(18.0)
                .fill(p.surface)
                .border(1.0, p.border)
                .gap(12.0)
                .child(text(format!("Run: {}", sp.label)).font(ts(17.0, 700.0)).color(p.text))
                .child(fields)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .justify_between()
                        .child(
                            el().px(12.0)
                                .py(9.0)
                                .radius(9.0)
                                .fill(p.surface_elevated)
                                .on_press(|st: &mut State| st.snippet_prompt = None)
                                .child(text("Cancel").color(p.text_muted)),
                        )
                        .child(
                            el().px(16.0)
                                .py(9.0)
                                .radius(9.0)
                                .fill(p.accent)
                                .on_press(|st: &mut State| {
                                    if let Some(pr) = &mut st.snippet_prompt {
                                        for (i, (_, v)) in pr.vars.iter_mut().enumerate() {
                                            if let Some(e) = st.edits.snippet_vars.get(i) {
                                                *v = e.text.clone();
                                            }
                                        }
                                    }
                                    st.submit_snippet_prompt();
                                })
                                .child(text("Run").font(ts(13.0, 700.0)).color(p.accent_text)),
                        ),
                ),
        ));
    }

    if s.zellij_picker_open {
        let mut sessions_col = col().w_full().gap(6.0);
        if let Some(sess) = s.active_session_ref() {
            for zs in &sess.zellij.sessions {
                let name = zs.name.clone();
                let sid = sess.id;
                sessions_col = sessions_col.child(
                    row()
                        .w_full()
                        .padding(12.0)
                        .radius(10.0)
                        .fill(p.bg)
                        .border(1.0, p.border_subtle)
                        .justify_between()
                        .on_press(move |st: &mut State| {
                            if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                                t.send_bytes(format!("{}\n", attach_command(&name, true)).into_bytes());
                                t.zellij.active_session = Some(name.clone());
                                if let Some(tx) = &t.cmd_tx {
                                    let _ = tx.try_send(openterm_ssh::SshCommand::StartZellijEvents(name.clone()));
                                }
                            }
                            st.zellij_picker_open = false;
                        })
                        .child(text(zs.name.clone()).font(mono(14.0, 600.0)).color(p.text))
                        .child(
                            text(if zs.exited { "resurrect" } else if zs.current { "current" } else { "attach" })
                                .font(ts(11.5, 600.0))
                                .color(p.badge_zellij),
                        ),
                );
            }
        }
        return Some(backdrop(
            col()
                .w_full()
                .max_w(420.0)
                .padding(18.0)
                .radius(18.0)
                .fill(p.surface)
                .border(1.0, p.border)
                .gap(12.0)
                .child(text("Zellij Sessions").font(ts(18.0, 700.0)).color(p.text))
                .child(sessions_col)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(
                            el().grow(1.0)
                                .px(10.0)
                                .py(8.0)
                                .radius(8.0)
                                .fill(p.bg)
                                .border(1.0, p.border)
                                .child(single_input(
                                    "zellij-new-session",
                                    &s.edits.zellij_new_name,
                                    "New session name",
                                    p,
                                    false,
                                    |st| &mut st.edits.zellij_new_name,
                                )),
                        )
                        .child(
                            el().px(14.0)
                                .py(9.0)
                                .radius(9.0)
                                .fill(p.accent)
                                .on_press(|st: &mut State| {
                                    let name = st.edits.zellij_new_name.text.trim().to_owned();
                                    if !name.is_empty() {
                                        if let Some(t) = st.active_session_mut() {
                                            t.send_bytes(format!("{}\n", attach_command(&name, true)).into_bytes());
                                            t.zellij.active_session = Some(name.clone());
                                            if let Some(cmd_tx) = &t.cmd_tx {
                                                let _ = cmd_tx.try_send(openterm_ssh::SshCommand::StartZellijEvents(name));
                                            }
                                        }
                                        st.edits.zellij_new_name = hobel::TextEdit::default();
                                    }
                                    st.zellij_picker_open = false;
                                })
                                .child(text("Attach").font(ts(12.5, 700.0)).color(p.accent_text)),
                        ),
                )
                .child(
                    el().w_full()
                        .px(12.0)
                        .py(8.0)
                        .radius(9.0)
                        .fill(p.surface_elevated)
                        .center()
                        .on_press(|st: &mut State| st.zellij_picker_open = false)
                        .child(text("Close").color(p.text_muted)),
                ),
        ));
    }

    None
}

fn backdrop(inner: El) -> El {
    el().key("modal-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(hexa(0x000000, 165))
        .center()
        .padding(16.0)
        .child(inner)
}
