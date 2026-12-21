//! Step 1: where to look, and how to sign in.

use hobel::{col, icon, row, text, text_input, Autofill, El, FileDialogOptions, InputMode};
use hobel_kit::glyphs;

use crate::state::import_wizard::{ImportWizard, WizardAuth, WizardSource};
use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts};

use super::widgets::{button, card, chip, error_banner, field, Tone};

pub(super) fn connect_step(w: &ImportWizard, p: &Palette) -> (El, Option<El>) {
    let mut body = col().w_full().gap(12.0);

    if w.local_source {
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .child(chip("iw-src-server", "A server", w.source == WizardSource::Server, p, |s| {
                    s.wizard_set_source(WizardSource::Server)
                }))
                .child(chip("iw-src-device", "This computer", w.source == WizardSource::ThisDevice, p, |s| {
                    s.wizard_set_source(WizardSource::ThisDevice)
                })),
        );
    }

    if w.source == WizardSource::ThisDevice {
        body = body.child(
            card(p)
                .child(text("This computer").font(ts(15.0, 700.0)).color(p.text))
                .child(
                    text("OpenTerm will look in ~/.ssh for your SSH config, known hosts and private keys, and in ~/.config/openterm for vault bundles. Nothing is imported until you confirm.")
                        .font(ts(13.5, 400.0))
                        .color(p.text_muted)
                        .wrap(),
                ),
        );
    } else {
        body = body
            .child(
                card(p)
                    .child(text("Server").font(ts(15.0, 700.0)).color(p.text))
                    .child(field(
                        "Address",
                        single_input(
                            "iw-host",
                            &w.host,
                            "server.example.com or 10.0.2.2",
                            p,
                            false,
                            |s| &mut s.import_wizard.host,
                        )
                        .input_mode(InputMode::Url),
                        p,
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(10.0)
                            .items_start()
                            .child(col().grow(1.0).min_w(0.0).child(field(
                                "Username",
                                single_input("iw-user", &w.user, "your login name", p, false, |s| {
                                    &mut s.import_wizard.user
                                })
                                .input_mode(InputMode::Email)
                                .autofill(Autofill::Username),
                                p,
                            )))
                            .child(col().w(96.0).child(field(
                                "Port",
                                single_input("iw-port", &w.port, "22", p, false, |s| {
                                    &mut s.import_wizard.port
                                })
                                .input_mode(InputMode::Numeric)
                                .autofill(Autofill::Off),
                                p,
                            ))),
                    ),
            )
            .child(sign_in_card(w, p));
    }

    if let Some(msg) = &w.error {
        body = body.child(error_banner(msg, p));
    }
    body = body.child(
        text("OpenTerm only reads files. It signs in over SFTP and does not change anything on the server.")
            .font(ts(13.0, 400.0))
            .color(p.text_subtle)
            .wrap(),
    );

    let footer = if let Some(status) = &w.busy {
        row()
            .w_full()
            .gap(12.0)
            .items_center()
            .child(
                text(status.clone())
                    .font(ts(14.0, 500.0))
                    .color(p.text_muted)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                button("iw-cancel", "Cancel", Tone::Secondary, p)
                    .on_press(|s: &mut State| s.wizard_cancel_busy()),
            )
    } else if w.source == WizardSource::ThisDevice {
        row().w_full().child(
            button("iw-scan", "Scan this computer", Tone::Primary, p)
                .grow(1.0)
                .on_press(|s: &mut State| s.wizard_scan_local()),
        )
    } else {
        let label = if w.error.is_some() { "Try again" } else { "Connect and look" };
        row().w_full().child(
            button("iw-connect", label, Tone::Primary, p)
                .grow(1.0)
                .on_press(|s: &mut State| s.wizard_connect()),
        )
    };
    (body, Some(footer))
}

pub(super) fn sign_in_card(w: &ImportWizard, p: &Palette) -> El {
    let mut chips = row().w_full().gap(8.0).scroll_x();
    chips = chips
        .child(chip("iw-auth-password", "Password", w.auth == WizardAuth::Password, p, |s| {
            s.import_wizard.auth = WizardAuth::Password
        }))
        .child(chip("iw-auth-key", "Private key", w.auth == WizardAuth::Key, p, |s| {
            s.import_wizard.auth = WizardAuth::Key
        }));
    if w.local_source {
        chips = chips.child(chip("iw-auth-local", "Keys on this computer", w.auth == WizardAuth::LocalKeys, p, |s| {
            s.import_wizard.auth = WizardAuth::LocalKeys
        }));
    }

    let mut card = card(p).child(text("Sign in with").font(ts(15.0, 700.0)).color(p.text)).child(chips);
    card = match w.auth {
        WizardAuth::Password => card.child(field(
            "Password",
            single_input("iw-password", &w.password, "account password", p, true, |s| {
                &mut s.import_wizard.password
            })
            .autofill(Autofill::CurrentPassword)
            .on_submit(|s: &mut State, _| s.wizard_connect()),
            p,
        )),
        WizardAuth::Key => card
            .child(key_input(w, p))
            .child(field(
                "Key passphrase (if it has one)",
                single_input("iw-key-pass", &w.key_passphrase, "leave empty if none", p, true, |s| {
                    &mut s.import_wizard.key_passphrase
                })
                .autofill(Autofill::Off)
                .on_submit(|s: &mut State, _| s.wizard_connect()),
                p,
            )),
        WizardAuth::LocalKeys => card.child(
            text("Signs in with the keys in ~/.ssh on this computer.")
                .font(ts(13.5, 400.0))
                .color(p.text_muted)
                .wrap(),
        ),
    };
    card
}

/// The private key: a file picker button and a paste field, or a compact "key ready" row once one is loaded.
pub(super) fn key_input(w: &ImportWizard, p: &Palette) -> El {
    let loaded = w.key_file.is_some() || w.key_text.text.contains("-----END");
    if loaded {
        let what = w.key_file.clone().unwrap_or_else(|| "Pasted key".to_owned());
        return row()
            .key("iw-key-ready")
            .w_full()
            .gap(10.0)
            .items_center()
            .child(icon(&glyphs::CHECK, 18.0).color(p.success))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text("Private key ready").font(ts(14.0, 600.0)).color(p.text))
                    .child(text(what).font(mono(12.5, 400.0)).color(p.text_muted)),
            )
            .child(
                button("iw-key-clear", "Change", Tone::Secondary, p).on_press(|s: &mut State| {
                    s.import_wizard.key_text = hobel::TextEdit::default();
                    s.import_wizard.key_file = None;
                }),
            );
    }
    col()
        .w_full()
        .gap(10.0)
        .child(
            button("iw-key-pick", "Choose key file", Tone::Secondary, p)
                .w_full()
                .on_press_tx(|_: &mut State, tx| {
                    tx.pick_file(FileDialogOptions::default(), |state: &mut State, res, _| {
                        let Ok(Some(handle)) = res else { return };
                        let name = if handle.name().is_empty() {
                            "Private key".to_owned()
                        } else {
                            handle.name().to_owned()
                        };
                        match handle.read_bytes() {
                            Ok(bytes) => state.wizard_key_file_picked(name, bytes),
                            Err(e) => state.import_wizard.error = Some(format!("Could not read {name}: {e}")),
                        }
                    });
                }),
        )
        .child(field(
            "Or paste the key",
            text_input(&w.key_text, mono(12.0, 400.0))
                .key("iw-key-text")
                .w_full()
                .min_h(56.0)
                .color(p.text)
                .label("Private key text")
                .placeholder("-----BEGIN OPENSSH PRIVATE KEY-----", p.text_subtle)
                .secure()
                .autofill(Autofill::Off)
                .on_edit(|s: &mut State| &mut s.import_wizard.key_text),
            p,
        ))
}
