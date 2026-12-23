//! "Do you trust this server?" The first contact and a changed key look nothing alike: a changed
//! key may be an attack, so it is red, shows both fingerprints and makes Disconnect the main button.

use hobel::{col, row, text, El};
use hobel_icons as icons;
use openterm_ssh::HostKeyVerdict;

use super::frame::{card, scrim};
use crate::state::PendingHostKeyPrompt;
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{badge, button, callout, icon_el, mono, ts, BadgeTone, Tone};

fn reject(s: &mut State) {
    s.resolve_host_key_prompt(HostKeyVerdict::Reject);
}

pub fn host_key_modal(hk: &PendingHostKeyPrompt, ui: &Ui) -> El {
    match &hk.info.previous_fingerprint {
        Some(old) => changed(hk, old, ui),
        None => first_contact(hk, ui),
    }
}

fn header(glyph: &'static hobel::Icon, tint: hobel::Color, fill: hobel::Color, title: &str, title_ink: hobel::Color, hk: &PendingHostKeyPrompt, ui: &Ui) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            col()
                .size(44.0, 44.0)
                .shrink()
                .radius(12.0)
                .fill(fill)
                .center()
                .child(icon_el(glyph, 24.0, tint)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title.to_owned()).font(ts(18.0, 700.0)).color(title_ink).wrap())
                .child(
                    text(format!("{}:{}", hk.info.host, hk.info.port))
                        .font(mono(13.5, 600.0))
                        .color(ui.text_muted)
                        .wrap_anywhere(),
                ),
        )
}

fn fingerprint(key: &'static str, label: &str, value: &str, danger: bool, ui: &Ui) -> El {
    col()
        .key(key)
        .w_full()
        .padding(12.0)
        .gap(4.0)
        .radius(10.0)
        .fill(if danger { ui.danger_soft } else { ui.surface_elevated })
        .child(text(label.to_owned()).font(ts(12.5, 600.0)).color(if danger { ui.danger } else { ui.text_muted }))
        .child(text(value.to_owned()).font(mono(12.5, 500.0)).color(ui.text).wrap_anywhere())
}

fn first_contact(hk: &PendingHostKeyPrompt, ui: &Ui) -> El {
    let card = card("host-key-dialog", "Trust this server?", ui)
        .on_escape(|s: &mut State, _| reject(s))
        .child(header(&icons::SERVER, ui.accent, ui.accent_soft, "Trust this server?", ui.text, hk, ui))
        .child(
            text("This is the first time OpenTerm connects here. Compare the fingerprint with the one your server shows before you continue.")
                .font(ts(14.0, 400.0))
                .color(ui.text_muted)
                .wrap(),
        )
        .child(
            row()
                .gap(8.0)
                .items_center()
                .child(text("Key type").font(ts(13.0, 600.0)).color(ui.text_muted))
                .child(badge(None, hk.info.algorithm.clone(), BadgeTone::Neutral, ui)),
        )
        .child(fingerprint("host-key-new-fp", "Fingerprint", &hk.info.fingerprint_sha256, false, ui))
        .child(
            col()
                .w_full()
                .gap(8.0)
                .pt(4.0)
                .child(
                    button("host-key-trust", "Trust and save", Tone::Primary, ui)
                        .w_full()
                        .on_press(|s: &mut State| s.resolve_host_key_prompt(HostKeyVerdict::TrustAndRemember)),
                )
                .child(
                    button("host-key-once", "Trust once", Tone::Neutral, ui)
                        .w_full()
                        .on_press(|s: &mut State| s.resolve_host_key_prompt(HostKeyVerdict::TrustOnce)),
                )
                .child(button("host-key-reject", "Cancel", Tone::Quiet, ui).w_full().on_press(reject)),
        );
    scrim(card, ui)
}

fn changed(hk: &PendingHostKeyPrompt, old: &str, ui: &Ui) -> El {
    let card = card("host-key-dialog", "Host key changed", ui)
        .border(2.0, ui.danger)
        .on_escape(|s: &mut State, _| reject(s))
        .child(header(
            &icons::ALERT_TRIANGLE,
            ui.danger,
            ui.danger_soft,
            "The host key has changed",
            ui.danger,
            hk,
            ui,
        ))
        .child(callout(
            &icons::ALERT_TRIANGLE,
            "This server now shows a different key than the one you trusted. Someone may be intercepting the connection, or the server was reinstalled. Only continue if you know it was.",
            BadgeTone::Danger,
            ui,
        ))
        .child(fingerprint("host-key-old-fp", "Trusted before", old, false, ui))
        .child(fingerprint("host-key-new-fp", "Offered now", &hk.info.fingerprint_sha256, true, ui))
        .child(
            col()
                .w_full()
                .gap(8.0)
                .pt(4.0)
                .child(button("host-key-reject", "Disconnect", Tone::Primary, ui).w_full().on_press(reject))
                .child(
                    button("host-key-once", "Trust the new key once", Tone::Neutral, ui)
                        .w_full()
                        .on_press(|s: &mut State| s.resolve_host_key_prompt(HostKeyVerdict::TrustOnce)),
                )
                .child(
                    button("host-key-trust", "Replace the saved key", Tone::Danger, ui)
                        .w_full()
                        .on_press(|s: &mut State| s.resolve_host_key_prompt(HostKeyVerdict::TrustAndRemember)),
                ),
        );
    scrim(card, ui)
}
