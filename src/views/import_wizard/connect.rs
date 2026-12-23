//! Step 1: where to look, and how to sign in.

use hobel::{col, row, text, Autofill, El, FileDialogOptions, InputMode};
use hobel_icons as icons;

use crate::state::import_wizard::{ImportWizard, WizardAuth, WizardSource};
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{form_area, form_field, icon_el, mono, ts};

use super::widgets::{button, card, card_title, chip, error_banner, Tone};

pub(super) fn connect_step(w: &ImportWizard, ui: &Ui) -> (El, Option<El>) {
    let mut body = col().w_full().gap(12.0);

    if w.local_source {
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .child(chip("iw-src-server", "A server", w.source == WizardSource::Server, ui, |s| {
                    s.wizard_set_source(WizardSource::Server)
                }))
                .child(chip("iw-src-device", "This computer", w.source == WizardSource::ThisDevice, ui, |s| {
                    s.wizard_set_source(WizardSource::ThisDevice)
                })),
        );
    }

    if w.source == WizardSource::ThisDevice {
        body = body.child(
            card(ui)
                .child(text("This computer").font(ts(15.0, 700.0)).color(ui.text))
                .child(
                    text("OpenTerm will look in ~/.ssh for your SSH config, known hosts and private keys, and in ~/.config/openterm for vault bundles. Nothing is imported until you confirm.")
                        .font(ts(13.5, 400.0))
                        .color(ui.text_muted)
                        .wrap(),
                ),
        );
    } else {
        body = body
            .child(
                card(ui)
                    .child(card_title("Server", ui))
                    .child(
                        form_field("iw-host", "Address", &w.host, ui, |s| &mut s.import_wizard.host)
                            .placeholder("server.example.com or 10.0.2.2")
                            .input(|i| i.input_mode(InputMode::Url).autofill(Autofill::Off))
                            .build(),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(10.0)
                            .items_start()
                            .child(
                                col().grow(1.0).min_w(0.0).child(
                                    form_field("iw-user", "Username", &w.user, ui, |s| &mut s.import_wizard.user)
                                        .placeholder("your login name")
                                        .input(|i| i.input_mode(InputMode::Email).autofill(Autofill::Username))
                                        .build(),
                                ),
                            )
                            .child(
                                col().w(96.0).child(
                                    form_field("iw-port", "Port", &w.port, ui, |s| &mut s.import_wizard.port)
                                        .placeholder("22")
                                        .input(|i| i.input_mode(InputMode::Numeric).autofill(Autofill::Off))
                                        .build(),
                                ),
                            ),
                    ),
            )
            .child(sign_in_card(w, ui));
    }

    if let Some(msg) = &w.error {
        body = body.child(error_banner(msg, ui));
    }
    body = body.child(
        text("Looking only reads files over SFTP. Nothing on the server is changed.")
            .font(ts(13.0, 400.0))
            .color(ui.text_subtle)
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
                    .color(ui.text_muted)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                button("iw-cancel", "Cancel", Tone::Neutral, ui)
                    .on_press(|s: &mut State| s.wizard_cancel_busy()),
            )
    } else if w.source == WizardSource::ThisDevice {
        row().w_full().child(
            button("iw-scan", "Scan this computer", Tone::Primary, ui)
                .grow(1.0)
                .on_press(|s: &mut State| s.wizard_scan_local()),
        )
    } else {
        let label = if w.error.is_some() { "Try again" } else { "Connect and look" };
        row().w_full().child(
            button("iw-connect", label, Tone::Primary, ui)
                .grow(1.0)
                .on_press(|s: &mut State| s.wizard_connect()),
        )
    };
    (body, Some(footer))
}

pub(super) fn sign_in_card(w: &ImportWizard, ui: &Ui) -> El {
    let mut chips = row().w_full().gap(8.0).scroll_x();
    chips = chips
        .child(chip("iw-auth-password", "Password", w.auth == WizardAuth::Password, ui, |s| {
            s.import_wizard.auth = WizardAuth::Password
        }))
        .child(chip("iw-auth-key", "Private key", w.auth == WizardAuth::Key, ui, |s| {
            s.import_wizard.auth = WizardAuth::Key
        }));
    if w.local_source {
        chips = chips.child(chip("iw-auth-local", "Keys on this computer", w.auth == WizardAuth::LocalKeys, ui, |s| {
            s.import_wizard.auth = WizardAuth::LocalKeys
        }));
    }

    let mut card = card(ui).child(card_title("Sign in with", ui)).child(chips);
    card = match w.auth {
        WizardAuth::Password => card.child(
            form_field("iw-password", "Password", &w.password, ui, |s| &mut s.import_wizard.password)
                .placeholder("account password")
                .secret(|s| &mut s.import_wizard.password)
                .input(|i| {
                    i.autofill(Autofill::CurrentPassword)
                        .on_submit(|s: &mut State, _| s.wizard_connect())
                })
                .build(),
        ),
        WizardAuth::Key => card.child(key_input(w, ui)).child(
            form_field(
                "iw-key-pass",
                "Key passphrase (if it has one)",
                &w.key_passphrase,
                ui,
                |s| &mut s.import_wizard.key_passphrase,
            )
            .placeholder("leave empty if none")
            .secret(|s| &mut s.import_wizard.key_passphrase)
            .input(|i| i.autofill(Autofill::Off).on_submit(|s: &mut State, _| s.wizard_connect()))
            .build(),
        ),
        WizardAuth::LocalKeys => card.child(
            text("Signs in with the keys in ~/.ssh on this computer.")
                .font(ts(13.5, 400.0))
                .color(ui.text_muted)
                .wrap(),
        ),
    };
    card
}

/// The private key: a file picker button and a paste field, or a compact "key ready" row once one is loaded.
pub(super) fn key_input(w: &ImportWizard, ui: &Ui) -> El {
    let loaded = w.key_file.is_some() || w.key_text.text.contains("-----END");
    if loaded {
        let what = w.key_file.clone().unwrap_or_else(|| "Pasted key".to_owned());
        return row()
            .key("iw-key-ready")
            .w_full()
            .gap(10.0)
            .items_center()
            .child(icon_el(&icons::CHECK, 18.0, ui.success))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text("Private key ready").font(ts(14.0, 600.0)).color(ui.text))
                    .child(text(what).font(mono(12.5, 400.0)).color(ui.text_muted)),
            )
            .child(
                button("iw-key-clear", "Change", Tone::Neutral, ui).on_press(|s: &mut State| {
                    s.import_wizard.key_text = hobel::TextEdit::default();
                    s.import_wizard.key_file = None;
                }),
            );
    }
    col()
        .w_full()
        .gap(10.0)
        .child(
            button("iw-key-pick", "Choose key file", Tone::Neutral, ui)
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
        .child(form_area(
            "iw-key-text",
            "Or paste the key",
            "-----BEGIN OPENSSH PRIVATE KEY-----",
            &w.key_text,
            3,
            ui,
            |s| &mut s.import_wizard.key_text,
        ))
}
