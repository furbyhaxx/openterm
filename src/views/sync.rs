//! Sync: keeps the vault in step with an encrypted file on a server the user owns. Before it is
//! set up the section is a three-field form; afterwards it shows how the last run went.

use hobel::{col, row, text, El};
use hobel_icons as icons;

use crate::state::settings_ui::{passphrase_strength, Strength, SyncStatus, MIN_PASSPHRASE};
use crate::state::State;
use crate::theme::Ui;
use crate::views::settings::{ago, block, block_with_note};
use crate::views::ui::{
    button, callout, card, enabled, form_field, group, icon_el, list_row, pick_field, section_label, spinner, switch_row,
    ts, BadgeTone, Tone,
};

pub fn section(s: &State, ui: &Ui) -> Vec<El> {
    if s.vault.sync.enabled {
        set_up(s, ui)
    } else {
        first_time(s, ui)
    }
}

/// The three fields every sync needs.
fn form(s: &State, ui: &Ui, saved: bool) -> El {
    let sync = &s.settings_ui.sync;
    let errors = &sync.errors;
    let host = s.sync_host();
    let host_text = host.map_or_else(|| "Choose a server".to_owned(), |h| h.label.clone());
    let mut server = col().w_full().gap(6.0).child(
        pick_field("sync-host", "Server", host_text, Some(&icons::SERVER), ui)
            .on_press(|s: &mut State| s.open_sync_host_picker()),
    );
    if let Some(e) = &errors.host {
        server = server.child(text(e.clone()).font(ts(12.5, 400.0)).color(ui.danger).wrap());
    } else if s.vault.sync.remote_host_id.is_some() && host.is_none() {
        server = server.child(
            text("That server was removed from your hosts. Choose another.")
                .font(ts(12.5, 400.0))
                .color(ui.danger)
                .wrap(),
        );
    }
    let typed = &sync.passphrase.text;
    let hint = match passphrase_strength(typed) {
        _ if saved && !typed.is_empty() && *typed == sync.applied_passphrase => {
            "Saved on this device. Every device that syncs needs the same passphrase.".to_owned()
        }
        Strength::Empty if saved => "Enter the passphrase of the synced file.".to_owned(),
        Strength::Empty => format!(
            "Use at least {MIN_PASSPHRASE} characters. This passphrase is the only thing that protects the synced file, so longer is better."
        ),
        Strength::TooShort => format!("Too short: use at least {MIN_PASSPHRASE} characters."),
        Strength::Fair => "Fine. Twelve or more characters, or a few random words, are much harder to guess.".to_owned(),
        Strength::Strong => "Strong.".to_owned(),
    };
    card(ui)
        .gap(16.0)
        .child(server)
        .child(
            form_field("sync-path", "File on the server", &sync.path, ui, |s| &mut s.settings_ui.sync.path)
                .mono()
                .help("Relative to the home folder of the server's account.")
                .error(errors.path.clone())
                .build(),
        )
        .child(
            form_field("sync-passphrase", "Passphrase", &sync.passphrase, ui, |s| {
                &mut s.settings_ui.sync.passphrase
            })
            .secret(|s| &mut s.settings_ui.sync.passphrase)
            .input(|i| i.on_change(|s: &mut State, _| s.settings_ui.sync.errors.passphrase = None))
            .help(hint)
            .error(errors.passphrase.clone())
            .build(),
        )
}

fn secrets_row(s: &State, ui: &Ui) -> El {
    switch_row(
        "sync-keys",
        "Include saved keys and passwords",
        Some("Off keeps private keys and saved passwords on the device they were made on."),
        s.vault.sync.sync_keys_and_passwords,
        ui,
        |s: &mut State, _| {
            s.vault.sync.sync_keys_and_passwords = !s.vault.sync.sync_keys_and_passwords;
            s.persist_vault();
        },
    )
}

fn first_time(s: &State, ui: &Ui) -> Vec<El> {
    let running = s.settings_ui.sync.running();
    let mut go = button("sync-now", if running { "Setting up…" } else { "Turn on sync" }, Tone::Primary, ui)
        .w_full()
        .on_press(State::sync_now);
    go = enabled(go, !running);
    let mut out = vec![
        callout(
            &icons::CLOUD,
            "Keep your hosts, snippets and keys on all your devices. OpenTerm saves one encrypted file on a server you own. There is no account and nothing goes to a cloud.",
            BadgeTone::Accent,
            ui,
        ),
        col().w_full().gap(8.0).child(section_label("Set up", ui)).child(form(s, ui, false)),
        block("What is synced", vec![secrets_row(s, ui)], ui),
    ];
    if let SyncStatus::Failed(why) = &s.settings_ui.sync.status {
        out.push(callout(&icons::ALERT_CIRCLE, why.clone(), BadgeTone::Danger, ui));
    }
    out.push(go);
    out.push(synced_note(ui));
    out
}

fn synced_note(ui: &Ui) -> El {
    crate::views::settings::note_line(
        "Always synced: hosts, groups, snippets, port forwards and trusted host keys. Settings and session logs stay on this device.",
        ui,
    )
}

fn set_up(s: &State, ui: &Ui) -> Vec<El> {
    let sync = &s.settings_ui.sync;
    let dirty = s.sync_form_dirty();
    let running = sync.running();
    let label = if running {
        "Syncing…"
    } else if dirty {
        "Save and sync"
    } else {
        "Sync now"
    };
    let go = enabled(button("sync-now", label, Tone::Primary, ui).w_full().on_press(State::sync_now), !running);
    vec![
        col()
            .key("sync-status")
            .w_full()
            .gap(8.0)
            .child(section_label("Status", ui))
            .child(card(ui).child(status_line(s, ui)).child(go)),
        col().w_full().gap(8.0).child(section_label("Server and passphrase", ui)).child(form(s, ui, true)),
        block_with_note("What is synced", vec![secrets_row(s, ui)], "Always synced: hosts, groups, snippets, port forwards and trusted host keys. Settings and session logs stay on this device.", ui),
        group(
            vec![list_row("sync-off", "Turn off sync", ui)
                .icon(&icons::CLOUD_OFF)
                .wrapped_detail("Your vault stays here. The file on the server is kept.")
                .danger()
                .build()
                .on_press(State::ask_turn_off_sync)],
            ui,
        ),
    ]
}

/// What sync did last, in a glyph, a title and one line of detail.
fn status_line(s: &State, ui: &Ui) -> El {
    let host = s.sync_host().map_or("the server", |h| h.label.as_str());
    let path = &s.vault.sync.remote_path;
    let (lead, title, detail, tone) = match &s.settings_ui.sync.status {
        SyncStatus::Running(name) => (
            spinner(22.0, ui),
            format!("Syncing with {name}…"),
            "Checking the file on the server and merging.".to_owned(),
            ui.text,
        ),
        SyncStatus::Failed(why) => (
            icon_el(&icons::ALERT_CIRCLE, 22.0, ui.danger),
            "The last sync failed".to_owned(),
            why.clone(),
            ui.danger,
        ),
        SyncStatus::Done(what) => (
            icon_el(&icons::CHECK_CIRCLE_2, 22.0, ui.success),
            "Synced just now".to_owned(),
            what.clone(),
            ui.text,
        ),
        SyncStatus::Idle => match s.vault.sync.last_synced_at {
            Some(at) => (
                icon_el(&icons::CHECK_CIRCLE_2, 22.0, ui.success),
                format!("Synced {}", ago(at)),
                format!("{host}, {path}"),
                ui.text,
            ),
            None => (
                icon_el(&icons::CLOUD, 22.0, ui.text_muted),
                "Not synced yet".to_owned(),
                format!("Sync now to put your vault on {host}."),
                ui.text,
            ),
        },
    };
    row()
        .key("sync-state")
        .w_full()
        .gap(12.0)
        .items_start()
        .child(lead)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text(title).font(ts(15.0, 600.0)).color(tone).wrap())
                .child(text(detail).font(ts(13.0, 400.0)).color(ui.text_muted).wrap_anywhere()),
        )
}
