//! Security: the app lock, where the vault's key lives, the clipboard and session logs.

use hobel::{col, El};
use hobel_icons as icons;
use openterm_core::Osc52Policy;

use crate::state::lifecycle::lock_supported;
use crate::state::settings_ui::KeyLocation;
use crate::state::State;
use crate::theme::Ui;
use crate::views::settings::{block, choice, nearest};
use crate::views::ui::{callout, section_label, switch_row, BadgeTone};

/// How long the app may stay away before it locks, in seconds.
const LOCK_DELAYS: [u32; 4] = [0, 60, 300, 900];

pub fn body(s: &State, ui: &Ui) -> Vec<El> {
    let set = &s.vault.settings;
    let mut out = Vec::new();

    if lock_supported() {
        let mut rows = vec![switch_row(
            "set-lock",
            "Lock OpenTerm",
            Some("Asks for your fingerprint, face or screen lock when you come back to the app."),
            set.biometric_lock,
            ui,
            |s: &mut State, _| s.edit_settings(|a| a.biometric_lock = !a.biometric_lock),
        )];
        if set.biometric_lock {
            rows.push(choice(
                "set-lock-delay",
                "Lock after being away",
                Some("Open terminals keep running while the app is locked."),
                &["Right away", "1 min", "5 min", "15 min"],
                nearest(&LOCK_DELAYS, set.lock_after_secs),
                ui,
                |s: &mut State, i, _| s.edit_settings(|a| a.lock_after_secs = LOCK_DELAYS[i]),
            ));
        }
        out.push(block("App lock", rows, ui));
    }

    out.push(
        col()
            .key("set-vault-note")
            .w_full()
            .gap(8.0)
            .child(section_label("Your vault", ui))
            .child(callout(&icons::SHIELD_CHECK, vault_statement(s.settings_ui.key_location), BadgeTone::Success, ui)),
    );

    let osc = match set.osc52_policy {
        Osc52Policy::WriteOnly => "Programs on the server can put text on your clipboard but cannot read it.",
        Osc52Policy::AllowBoth => "Any program on the server can read what you copied here, including passwords.",
        Osc52Policy::Disabled => "Programs on the server cannot touch your clipboard.",
    };
    let mut clipboard = vec![
        switch_row(
            "set-clipboard",
            "Keep copied secrets private",
            Some("Passwords and private keys you copy from OpenTerm stay out of clipboard history and are cleared after 30 seconds."),
            set.sensitive_clipboard,
            ui,
            |s: &mut State, _| s.edit_settings(|a| a.sensitive_clipboard = !a.sensitive_clipboard),
        ),
        choice(
            "set-osc52",
            "Terminal clipboard access",
            Some(osc),
            &["Write", "Both", "Off"],
            match set.osc52_policy {
                Osc52Policy::WriteOnly => 0,
                Osc52Policy::AllowBoth => 1,
                Osc52Policy::Disabled => 2,
            },
            ui,
            |s: &mut State, i, _| {
                let policy = [Osc52Policy::WriteOnly, Osc52Policy::AllowBoth, Osc52Policy::Disabled][i];
                s.edit_settings(|a| a.osc52_policy = policy);
            },
        ),
    ];
    if set.osc52_policy == Osc52Policy::AllowBoth {
        clipboard.push(
            col().w_full().padding(12.0).child(callout(
                &icons::ALERT_TRIANGLE,
                "Only allow reading on servers you fully trust.",
                BadgeTone::Warning,
                ui,
            )),
        );
    }
    out.push(block("Clipboard", clipboard, ui));

    out.push(block(
        "Session logs",
        vec![switch_row(
            "set-save-logs",
            "Keep session logs",
            Some("Saves the text of a closed session in your vault, so you can read it later under Logs."),
            set.save_session_logs,
            ui,
            |s: &mut State, _| s.edit_settings(|a| a.save_session_logs = !a.save_session_logs),
        )],
        ui,
    ));
    out
}

/// Says that the vault is encrypted here and where the key that opens it is kept.
fn vault_statement(key: KeyLocation) -> String {
    let home = match key {
        KeyLocation::SystemStore if cfg!(target_os = "android") => {
            "The key that opens it is held by Android's secure key store and never leaves this device."
        }
        KeyLocation::SystemStore => "The key that opens it is held by your system keyring and never leaves this device.",
        KeyLocation::File => {
            "This system has no key store OpenTerm can use, so the key that opens it is a private file in OpenTerm's data folder. Anyone who can read that folder can open the vault."
        }
    };
    format!("Your vault is encrypted on this device: hosts, keys and passwords are never stored as plain text. {home}")
}
