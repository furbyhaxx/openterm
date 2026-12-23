//! What stands in for the app while the vault is closed: the lock screen, or the way out when
//! the stored vault cannot be read.

use hobel::{col, el, El};
use hobel_icons as icons;

use crate::state::{State, VaultGate};
use crate::theme::Ui;
use crate::views::ui::{callout, empty_state, icon_text_button, BadgeTone, Tone};

/// The screen for a closed vault; `None` when the app may show.
pub fn gate_screen(s: &State, ui: &Ui) -> Option<El> {
    let content = match &s.gate {
        VaultGate::Open => return None,
        VaultGate::Loading => el(),
        VaultGate::Locked(problem) => {
            let mut c = col().w_full().gap(12.0).child(empty_state(
                "lock-screen",
                &icons::LOCK,
                "OpenTerm is locked",
                "Open sessions keep running in the background.",
                vec![
                    icon_text_button("unlock", &icons::UNLOCK, "Unlock", Tone::Primary, ui)
                        .on_press_tx(|s: &mut State, tx| s.unlock(tx)),
                ],
                ui,
            ));
            if let Some(problem) = problem {
                c = c.child(callout(&icons::ALERT_CIRCLE, problem.clone(), BadgeTone::Danger, ui));
            }
            c
        }
        VaultGate::Unreadable(reason) => col().w_full().gap(12.0).child(empty_state(
            "vault-unreadable",
            &icons::SHIELD,
            "Your vault can't be opened",
            format!("{reason} Nothing was changed or deleted."),
            vec![
                icon_text_button("vault-retry", &icons::REFRESH_CW, "Try again", Tone::Primary, ui)
                    .on_press(State::load_vault),
                icon_text_button("vault-fresh", &icons::FILE_PLUS, "Start with an empty vault", Tone::Neutral, ui)
                    .on_press(State::ask_start_fresh),
            ],
            ui,
        )),
    };
    Some(
        col()
            .w_full()
            .h_full()
            .center()
            .padding(16.0)
            .child(col().w_full().max_w(440.0).child(content)),
    )
}
