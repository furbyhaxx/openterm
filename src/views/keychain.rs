//! The Keychain section: keys, logins and the servers OpenTerm trusts.

mod key_detail;
mod key_editor;
mod known_hosts;
mod login_editor;

use hobel::{row, text, El};
use hobel_icons as icons;
use openterm_core::{Identity, SshKeyRecord};

use super::library_parts::more_button;
use super::ui::{
    badge, callout, empty_state, group, icon_button, list_row, mono, section_label, ts, BadgeTone, Tone,
};
use crate::state::library_ui::short_fingerprint;
use crate::state::pages::Page;
use crate::state::State;
use crate::theme::Ui;

pub fn keychain_screen(s: &State, ui: &Ui) -> El {
    let add = icon_button("key-add", &icons::PLUS, "Add key or login", ui)
        .on_press(|s: &mut State| s.open_keychain_add_sheet());
    let (keys, logins) = (s.vault.keys.len(), s.vault.identities.len());
    let detail = (keys + logins > 0).then(|| {
        format!(
            "{keys} {}, {logins} {}",
            if keys == 1 { "key" } else { "keys" },
            if logins == 1 { "login" } else { "logins" }
        )
    });
    super::vault::section_screen(s, detail, vec![add], keychain_body(s, ui), ui)
}

fn keychain_body(s: &State, ui: &Ui) -> Vec<El> {
    let v = &s.vault;
    if v.keys.is_empty() && v.identities.is_empty() && v.known_hosts.is_empty() {
        return vec![empty_state(
            "keychain-empty",
            &icons::KEY,
            "No keys yet",
            "Keys and logins sign you in to your servers. Make a key here, or bring one you already use.",
            vec![
                super::ui::button("key-empty-generate", "Generate key", Tone::Primary, ui)
                    .on_press(|s: &mut State| s.open_key_editor(crate::state::library_ui::KeyMode::Generate)),
                super::ui::button("key-empty-import", "Import key file", Tone::Neutral, ui)
                    .on_press_tx(|s: &mut State, tx| s.pick_key_file(tx)),
                super::ui::button("key-empty-login", "New login", Tone::Quiet, ui)
                    .on_press(|s: &mut State| s.open_login_editor(None)),
            ],
            ui,
        )];
    }
    let keys = if v.keys.is_empty() {
        callout(&icons::KEY, "No keys. Tap + to generate or import one.", BadgeTone::Neutral, ui)
    } else {
        group(v.keys.iter().map(|k| key_row(k, ui)), ui)
    };
    let logins = if v.identities.is_empty() {
        callout(
            &icons::USER,
            "No logins. A login saves a user name with a password or key that several hosts can share.",
            BadgeTone::Neutral,
            ui,
        )
    } else {
        group(v.identities.iter().map(|i| login_row(s, i, ui)), ui)
    };
    let known = list_row("known-hosts-row", "Known hosts", ui)
        .icon(&icons::SHIELD_CHECK)
        .detail(match v.known_hosts.len() {
            0 => "No servers trusted yet".to_owned(),
            1 => "1 trusted server".to_owned(),
            n => format!("{n} trusted servers"),
        })
        .chevron()
        .build()
        .on_press(|s: &mut State| s.open_page(Page::KnownHosts));
    vec![
        section_label("Keys", ui),
        keys,
        section_label("Logins", ui),
        logins,
        section_label("Known hosts", ui),
        group([known], ui),
    ]
}


fn key_row(k: &SshKeyRecord, ui: &Ui) -> El {
    let id = k.id;
    let detail = row()
        .gap(8.0)
        .items_center()
        .child(text(k.kind.label()).font(ts(13.0, 400.0)).color(ui.text_muted))
        .child(
            text(short_fingerprint(&k.fingerprint_sha256))
                .font(mono(12.0, 400.0))
                .color(ui.text_subtle)
                .truncate(),
        );
    let mut r = list_row(format!("key-row/{id}"), k.label.clone(), ui)
        .icon(&icons::KEY)
        .detail_el(detail);
    if k.passphrase.is_some() {
        r = r.badge(badge(Some(&icons::LOCK), "Passphrase", BadgeTone::Neutral, ui));
    }
    if k.private_key_pem.is_none() {
        r = r.badge(badge(None, "Public only", BadgeTone::Warning, ui));
    }
    r.trailing(
        more_button(format!("key-more/{id}"), format!("More for {}", k.label), ui)
            .on_press(move |s: &mut State| s.key_actions(id)),
    )
    .build()
    .on_press(move |s: &mut State| s.open_key_detail(id))
    .on_secondary_press(move |s: &mut State, _, _| s.key_actions(id))
}

fn login_row(s: &State, login: &Identity, ui: &Ui) -> El {
    let id = login.id;
    let key = login
        .key_id
        .and_then(|k| s.vault.keys.iter().find(|r| r.id == k))
        .map(|k| k.label.clone());
    let how = match (login.password.as_deref().is_some_and(|p| !p.is_empty()), key) {
        (true, Some(key)) => format!("password and key {key}"),
        (true, None) => "password".to_owned(),
        (false, Some(key)) => format!("key {key}"),
        (false, None) => "no password or key".to_owned(),
    };
    list_row(format!("login-row/{id}"), login.label.clone(), ui)
        .icon(&icons::USER)
        .detail(format!("{} · {how}", login.username))
        .trailing(
            more_button(format!("login-more/{id}"), format!("More for {}", login.label), ui)
                .on_press(move |s: &mut State| s.login_actions(id)),
        )
        .build()
        .on_press(move |s: &mut State| s.open_login_editor(Some(id)))
        .on_secondary_press(move |s: &mut State, _, _| s.login_actions(id))
}

/// The pages of this feature.
pub fn page(s: &State, page: Page, ui: &Ui) -> El {
    match page {
        Page::KeyEditor => key_editor::key_editor_page(s, ui),
        Page::KeyDetail(id) => key_detail::key_detail_page(s, id, ui),
        Page::LoginEditor(_) => login_editor::login_editor_page(s, ui),
        _ => known_hosts::known_hosts_page(s, ui),
    }
}
