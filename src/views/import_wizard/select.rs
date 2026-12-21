//! Step 2: what was found; the user ticks keys and vault bundles.

use hobel::{col, row, text, Autofill, El};
use openterm_core::KeyKind;
use openterm_ssh::{DiscoveredKey, RemoteDiscovery};

use crate::state::import_wizard::ImportWizard;
use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts};

use super::widgets::{button, card, check_row, enable, field, inline_error, section, Tone};

pub(super) fn select_step(w: &ImportWizard, p: &Palette) -> (El, Option<El>) {
    let Some(found) = &w.found else {
        return (col(), None);
    };
    let mut body = col().w_full().gap(12.0);

    if found.is_empty() {
        body = body.child(nothing_found(found, p));
        let footer = row()
            .w_full()
            .gap(10.0)
            .child(button("iw-back-2", "Back", Tone::Secondary, p).on_press(|s: &mut State| s.wizard_back()))
            .child(
                button("iw-rescan", "Look again", Tone::Primary, p)
                    .grow(1.0)
                    .on_press(|s: &mut State| s.wizard_retry()),
            );
        return (body, Some(footer));
    }

    body = body.child(
        text(format!("Home folder {}", found.home))
            .font(mono(12.0, 400.0))
            .color(p.text_subtle)
            .wrap(),
    );

    if found.config.is_some() || found.known_hosts.is_some() {
        let mut c = card(p).gap(2.0);
        if let Some(config) = &found.config {
            let mut detail = format!("{} hosts in ~/.ssh/config", config.host_count);
            if !config.included_files.is_empty() {
                detail.push_str(&format!(" and {} included files", config.included_files.len()));
            }
            c = c.child(check_row("iw-sel-config", w.use_config, "SSH config", Some(detail), p, |s| {
                s.import_wizard.use_config = !s.import_wizard.use_config
            }));
        }
        if let Some(kh) = &found.known_hosts {
            let mut detail = format!("{} trusted host keys", kh.entries);
            if kh.hashed > 0 {
                detail.push_str(&format!(" ({} hashed ones can't be used)", kh.hashed));
            }
            c = c.child(check_row("iw-sel-known", w.use_known_hosts, "Known hosts", Some(detail), p, |s| {
                s.import_wizard.use_known_hosts = !s.import_wizard.use_known_hosts
            }));
        }
        body = body.child(section("HOSTS", p)).child(c);
    }

    if !found.keys.is_empty() {
        let mut c = card(p).gap(2.0);
        for (i, key) in found.keys.iter().enumerate() {
            let choice = &w.keys[i];
            c = c.child(check_row(
                format!("iw-key/{i}"),
                choice.ticked,
                &key.name,
                Some(key_detail(key)),
                p,
                move |s| {
                    if let Some(k) = s.import_wizard.keys.get_mut(i) {
                        k.ticked = !k.ticked;
                        k.error = None;
                    }
                },
            ));
            if choice.ticked && key.encrypted {
                c = c.child(
                    col().w_full().pl(36.0).pb(8.0).gap(6.0).child(field(
                        "Passphrase for this key",
                        single_input(format!("iw-key-pass/{i}"), &choice.passphrase, "key passphrase", p, true, move |s| {
                            &mut s.import_wizard.keys[i].passphrase
                        })
                        .autofill(Autofill::Off),
                        p,
                    )),
                );
            }
            if let Some(err) = &choice.error {
                c = c.child(inline_error(err, p));
            }
        }
        body = body
            .child(section("PRIVATE KEYS (TICK THE ONES TO COPY)", p))
            .child(c)
            .child(
                text("Keys are copied into OpenTerm's encrypted-at-rest vault storage on this device. Leave them unticked to keep them on the server only.")
                    .font(ts(12.5, 400.0))
                    .color(p.text_subtle)
                    .wrap(),
            );
    }

    if !found.vaults.is_empty() {
        let mut c = card(p).gap(2.0);
        for (i, bundle) in found.vaults.iter().enumerate() {
            let choice = &w.vaults[i];
            c = c.child(check_row(
                format!("iw-vault/{i}"),
                choice.ticked,
                &bundle.name,
                Some(format!("{} · {} KB", bundle.path, bundle.bytes.len().div_ceil(1024))),
                p,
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
                col().w_full().pt(6.0).child(field(
                    "Vault passphrase",
                    single_input("iw-vault-pass", &w.vault_pass, "passphrase of the bundle", p, true, |s| {
                        &mut s.import_wizard.vault_pass
                    })
                    .autofill(Autofill::Off),
                    p,
                )),
            );
        }
        if let Some(err) = &w.vault_error {
            c = c.child(inline_error(err, p));
        }
        body = body.child(section("OPENTERM VAULTS", p)).child(c);
    }

    if !found.notes.is_empty() {
        let mut notes = col().w_full().gap(4.0);
        for n in &found.notes {
            notes = notes.child(text(format!("• {n}")).font(ts(12.5, 400.0)).color(p.text_subtle).wrap());
        }
        body = body.child(notes);
    }

    let ready = w.has_selection() && w.busy.is_none();
    let review = button(
        "iw-review",
        if w.busy.is_some() { "Checking..." } else { "Review import" },
        Tone::Primary,
        p,
    )
    .grow(1.0);
    let footer = row()
        .w_full()
        .gap(10.0)
        .child(button("iw-back-2", "Back", Tone::Secondary, p).on_press(|s: &mut State| s.wizard_back()))
        .child(enable(review, ready, |s| s.wizard_review()));
    (body, Some(footer))
}

pub(super) fn nothing_found(found: &RemoteDiscovery, p: &Palette) -> El {
    let mut c = card(p)
        .gap(8.0)
        .child(text("Nothing to import").font(ts(16.0, 700.0)).color(p.text))
        .child(
            text("OpenTerm looked for an SSH config, known hosts, private keys and OpenTerm vault bundles in this account and found none.")
                .font(ts(13.5, 400.0))
                .color(p.text_muted)
                .wrap(),
        );
    for n in &found.notes {
        c = c.child(text(format!("• {n}")).font(ts(12.5, 400.0)).color(p.text_subtle).wrap());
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
