//! Step 2: what was found; the user ticks keys and vault bundles.

use hobel::{col, row, text, Autofill, El};
use openterm_core::KeyKind;
use openterm_ssh::{DiscoveredKey, RemoteDiscovery};

use crate::state::import_wizard::ImportWizard;
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{form_field, mono, ts};

use super::widgets::{button, card, check_row, enable, inline_error, section, Tone};

pub(super) fn select_step(w: &ImportWizard, ui: &Ui) -> (El, Option<El>) {
    let Some(found) = &w.found else {
        return (col(), None);
    };
    let mut body = col().w_full().gap(12.0);

    if found.is_empty() {
        body = body.child(nothing_found(found, ui));
        let footer = row()
            .w_full()
            .gap(10.0)
            .child(button("iw-back-2", "Back", Tone::Neutral, ui).on_press(|s: &mut State| s.wizard_back()))
            .child(
                button("iw-rescan", "Look again", Tone::Primary, ui)
                    .grow(1.0)
                    .on_press(|s: &mut State| s.wizard_retry()),
            );
        return (body, Some(footer));
    }

    body = body.child(
        text(format!("Home folder {}", found.home))
            .font(mono(13.0, 400.0))
            .color(ui.text_subtle)
            .wrap(),
    );

    if found.config.is_some() || found.known_hosts.is_some() {
        let mut c = card(ui).gap(2.0);
        if let Some(config) = &found.config {
            let mut detail = format!("{} hosts in ~/.ssh/config", config.host_count);
            if !config.included_files.is_empty() {
                detail.push_str(&format!(" and {} included files", config.included_files.len()));
            }
            c = c.child(check_row("iw-sel-config", w.use_config, "SSH config", Some(detail), ui, |s| {
                s.import_wizard.use_config = !s.import_wizard.use_config
            }));
        }
        if let Some(kh) = &found.known_hosts {
            let mut detail = match kh.entries {
            1 => "1 trusted host key".to_owned(),
            n => format!("{n} trusted host keys"),
        };
            if kh.hashed > 0 {
                detail.push_str(&format!(" ({} hashed ones can't be used)", kh.hashed));
            }
            c = c.child(check_row("iw-sel-known", w.use_known_hosts, "Known hosts", Some(detail), ui, |s| {
                s.import_wizard.use_known_hosts = !s.import_wizard.use_known_hosts
            }));
        }
        body = body.child(section("Hosts", ui)).child(c);
    }

    if !found.keys.is_empty() {
        let mut c = card(ui).gap(2.0);
        for (i, key) in found.keys.iter().enumerate() {
            let choice = &w.keys[i];
            c = c.child(check_row(
                format!("iw-key/{i}"),
                choice.ticked,
                &key.name,
                Some(key_detail(key)),
                ui,
                move |s| {
                    if let Some(k) = s.import_wizard.keys.get_mut(i) {
                        k.ticked = !k.ticked;
                        k.error = None;
                    }
                },
            ));
            if choice.ticked && key.encrypted {
                c = c.child(
                    col().w_full().pl(36.0).pb(8.0).child(
                        form_field(
                            format!("iw-key-pass/{i}"),
                            "Passphrase for this key",
                            &choice.passphrase,
                            ui,
                            move |s| &mut s.import_wizard.keys[i].passphrase,
                        )
                        .placeholder("key passphrase")
                        .secret(move |s| &mut s.import_wizard.keys[i].passphrase)
                        .input(|f| f.autofill(Autofill::Off))
                        .build(),
                    ),
                );
            }
            if let Some(err) = &choice.error {
                c = c.child(inline_error(err, ui));
            }
        }
        body = body
            .child(section("Private keys: tick the ones to copy", ui))
            .child(c)
            .child(
                text("A ticked key is copied into this device's OpenTerm keychain. Leave a key unticked to keep it on the server only.")
                    .font(ts(12.5, 400.0))
                    .color(ui.text_subtle)
                    .wrap(),
            );
    }

    if !found.vaults.is_empty() {
        let mut c = card(ui).gap(2.0);
        for (i, bundle) in found.vaults.iter().enumerate() {
            let choice = &w.vaults[i];
            c = c.child(check_row(
                format!("iw-vault/{i}"),
                choice.ticked,
                &bundle.name,
                Some(format!("{} · {} KB", bundle.path, bundle.bytes.len().div_ceil(1024))),
                ui,
                move |s| {
                    if let Some(v) = s.import_wizard.vaults.get_mut(i) {
                        v.ticked = !v.ticked;
                        v.error = None;
                    }
                },
            ));
        }
        if w.vaults.iter().any(|v| v.ticked) {
            c = c.child(
                col().w_full().pt(6.0).child(
                    form_field("iw-vault-pass", "Vault passphrase", &w.vault_pass, ui, |s| {
                        &mut s.import_wizard.vault_pass
                    })
                    .placeholder("passphrase of the bundle")
                    .secret(|s| &mut s.import_wizard.vault_pass)
                    .input(|f| f.autofill(Autofill::Off))
                    .build(),
                ),
            );
        }
        if let Some(err) = &w.vault_error {
            c = c.child(inline_error(err, ui));
        }
        body = body.child(section("OpenTerm vaults", ui)).child(c);
    }

    if !found.notes.is_empty() {
        let mut notes = col().w_full().gap(4.0);
        for n in &found.notes {
            notes = notes.child(text(format!("• {n}")).font(ts(12.5, 400.0)).color(ui.text_subtle).wrap());
        }
        body = body.child(notes);
    }

    let ready = w.has_selection() && w.busy.is_none();
    let review = button(
        "iw-review",
        if w.busy.is_some() { "Checking..." } else { "Review import" },
        Tone::Primary,
        ui,
    )
    .grow(1.0);
    let footer = row()
        .w_full()
        .gap(10.0)
        .child(button("iw-back-2", "Back", Tone::Neutral, ui).on_press(|s: &mut State| s.wizard_back()))
        .child(enable(review, ready, |s| s.wizard_review()));
    (body, Some(footer))
}

pub(super) fn nothing_found(found: &RemoteDiscovery, ui: &Ui) -> El {
    let mut c = card(ui)
        .gap(8.0)
        .child(text("Nothing to import").font(ts(16.0, 700.0)).color(ui.text))
        .child(
            text("OpenTerm looked for an SSH config, known hosts, private keys and OpenTerm vault bundles in this account and found none.")
                .font(ts(13.5, 400.0))
                .color(ui.text_muted)
                .wrap(),
        );
    for n in &found.notes {
        c = c.child(text(format!("• {n}")).font(ts(12.5, 400.0)).color(ui.text_subtle).wrap());
    }
    c
}

pub(super) fn key_detail(key: &DiscoveredKey) -> String {
    let kind = match key.kind {
        KeyKind::Unknown => "Key",
        other => other.label(),
    };
    let fp = key
        .fingerprint
        .as_deref()
        .map(|f| format!(" · {}", f.chars().take(18).collect::<String>()))
        .unwrap_or_default();
    let lock = if key.encrypted { " · needs passphrase" } else { "" };
    format!("{kind}{fp}{lock}")
}
