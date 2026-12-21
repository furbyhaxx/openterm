use hobel::{col, el, row, text, El};
use openterm_ssh::HostKeyVerdict;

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

fn password_modal(s: &State, pw: &crate::state::PendingPasswordPrompt, p: &Palette) -> El {
    let retry = pw.info.attempt > 1;
    let field = single_input(
        crate::state::ssh_actions::PASSWORD_FIELD_KEY,
        &s.edits.password_prompt,
        "Password",
        p,
        true,
        |st| &mut st.edits.password_prompt,
    )
    .autofill(hobel::Autofill::CurrentPassword)
    .on_submit(|st: &mut State, _| st.resolve_password_prompt(true));
    let mut card = col()
        .key("password-prompt")
        .w_full()
        .max_w(440.0)
        .padding(20.0)
        .radius(18.0)
        .fill(p.surface)
        .border(1.0, if retry { p.danger } else { p.border })
        .gap(12.0)
        .role("dialog")
        .label("Password needed")
        .on_escape(|st: &mut State, _| st.resolve_password_prompt(false))
        .child(text("Password needed").font(ts(18.0, 700.0)).color(p.text))
        .child(
            text(format!("{}@{}:{}", pw.info.user, pw.info.host, pw.info.port))
                .font(mono(14.0, 600.0))
                .color(p.text_muted)
                .wrap(),
        );
    if retry {
        card = card.child(
            text(format!("Wrong password. Try again ({} of 3).", pw.info.attempt))
                .font(ts(14.0, 600.0))
                .color(p.danger),
        );
    }
    card = card.child(
        el().w_full()
            .min_h(48.0)
            .px(12.0)
            .radius(10.0)
            .fill(p.bg)
            .border(1.0, p.border)
            .items_center()
            .child(field),
    );
    if pw.host_id.is_some() {
        card = card.child(crate::views::import_wizard::widgets::check_row(
            "password-prompt-save",
            pw.save,
            "Save password in the vault",
            Some("Stored encrypted with your vault; otherwise kept only until the app closes.".into()),
            p,
            |st: &mut State| {
                if let Some(prompt) = st.password_prompt.as_mut() {
                    prompt.save = !prompt.save;
                }
            },
        ));
    }
    backdrop(
        card.child(
            row()
                .w_full()
                .gap(10.0)
                .child(
                    el().key("password-prompt-cancel")
                        .grow(1.0)
                        .min_h(48.0)
                        .radius(10.0)
                        .fill(p.surface_elevated)
                        .center()
                        .label("Cancel")
                        .on_press(|st: &mut State| st.resolve_password_prompt(false))
                        .child(text("Cancel").font(ts(15.0, 600.0)).color(p.text)),
                )
                .child(
                    el().key("password-prompt-submit")
                        .grow(2.0)
                        .min_h(48.0)
                        .radius(10.0)
                        .fill(p.accent)
                        .center()
                        .label("Sign in")
                        .on_press(|st: &mut State| st.resolve_password_prompt(true))
                        .child(text("Sign in").font(ts(15.0, 700.0)).color(p.accent_text)),
                ),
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

    if let Some(pw) = &s.password_prompt {
        return Some(password_modal(s, pw, p));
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

    if let Some(dialog) = super::zellij_ui::zellij_dialog_modal(s, p) {
        return Some(dialog);
    }
    if let Some(picker) = super::zellij_ui::zellij_picker_modal(s, p) {
        return Some(picker);
    }

    None
}

pub(crate) fn backdrop(inner: El) -> El {
    el().key("modal-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(hexa(0x000000, 165))
        .center()
        .padding(16.0)
        .child(inner)
}

#[cfg(test)]
#[path = "modals_tests.rs"]
mod modals_tests;
