//! The password the server asked for: which account on which host, a field with a show button,
//! and the choice to keep it in the vault.

use hobel::{col, row, text, Autofill, El};
use hobel_icons as icons;

use super::frame::{card, scrim};
use crate::state::ssh_actions::PASSWORD_FIELD_KEY;
use crate::state::{PendingPasswordPrompt, State};
use crate::theme::Ui;
use crate::views::ui::{button, enabled, callout, form_field, icon_el, mono, switch_row, ts, BadgeTone, Tone};

pub fn password_modal(s: &State, pw: &PendingPasswordPrompt, ui: &Ui) -> El {
    let retry = pw.info.attempt > 1;
    let mut card = card("password-prompt", "Password needed", ui)
        .on_escape(|st: &mut State, _| st.resolve_password_prompt(false))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(
                    col()
                        .size(44.0, 44.0)
                        .shrink()
                        .radius(12.0)
                        .fill(ui.accent_soft)
                        .center()
                        .child(icon_el(&icons::LOCK, 24.0, ui.accent)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("Password needed").font(ts(18.0, 700.0)).color(ui.text))
                        .child(
                            text(format!("{}@{}:{}", pw.info.user, pw.info.host, pw.info.port))
                                .font(mono(13.5, 600.0))
                                .color(ui.text_muted)
                                .wrap_anywhere(),
                        ),
                ),
        );
    if retry {
        card = card.child(callout(
            &icons::ALERT_CIRCLE,
            format!("That password was not accepted. Try again ({} of 3).", pw.info.attempt),
            BadgeTone::Danger,
            ui,
        ));
    }
    card = card.child(
        form_field(PASSWORD_FIELD_KEY, "Password", &s.edits.password_prompt, ui, |st| {
            &mut st.edits.password_prompt
        })
        .secret(|st| &mut st.edits.password_prompt)
        .autofocus()
        .input(|i| {
            i.autofill(Autofill::CurrentPassword)
                .on_submit(|st: &mut State, _| st.resolve_password_prompt(true))
        })
        .build(),
    );
    if pw.host_id.is_some() {
        card = card.child(
            col().w_full().radius(14.0).fill(ui.surface_elevated).clip_soft(0.0).child(switch_row(
                "password-prompt-save",
                "Save password in the vault",
                Some("Stored encrypted with your vault. Otherwise it is kept only until the app closes."),
                pw.save,
                ui,
                |st: &mut State, _| {
                    if let Some(prompt) = st.password_prompt.as_mut() {
                        prompt.save = !prompt.save;
                    }
                },
            )),
        );
    }
    scrim(
        card.child(
            row()
                .w_full()
                .gap(10.0)
                .child(
                    button("password-prompt-cancel", "Cancel", Tone::Neutral, ui)
                        .grow(1.0)
                        .on_press(|st: &mut State| st.resolve_password_prompt(false)),
                )
                .child(
                    enabled(button("password-prompt-submit", "Sign in", Tone::Primary, ui), !s.edits.password_prompt.text.is_empty())
                        .grow(2.0)
                        .on_press(|st: &mut State| st.resolve_password_prompt(true)),
                ),
        ),
        ui,
    )
}
