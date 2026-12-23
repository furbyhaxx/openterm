use openterm_core::Host;
use openterm_ssh::SshError;

use super::{sync_detail, sync_error_text};
use crate::state::settings_ui::{secret_edit, SyncStatus};
use crate::state::State;
use hobel::TextEdit;

fn state_with_server() -> (State, Host) {
    let mut s = State::default();
    let host = Host::new("nas", "192.0.2.5");
    s.vault.hosts.push(host.clone());
    s.sync_choose_host(host.id);
    (s, host)
}

#[test]
fn syncing_without_a_server_says_to_choose_one_and_does_not_start() {
    let mut s = State::default();
    s.settings_ui.sync.path = TextEdit::new("vault.openterm.enc");
    s.settings_ui.sync.passphrase = secret_edit("long enough");

    s.sync_now();

    assert!(s.settings_ui.sync.errors.host.is_some());
    assert_eq!(s.settings_ui.sync.status, SyncStatus::Idle);
    assert!(!s.vault.sync.enabled);
}

#[test]
fn a_short_passphrase_or_a_folder_path_blocks_the_first_sync() {
    let (mut s, _) = state_with_server();
    let kept = s.vault.sync.remote_path.clone();
    s.settings_ui.sync.path = TextEdit::new("backups/");
    s.settings_ui.sync.passphrase = secret_edit("short");

    s.sync_now();

    let errors = &s.settings_ui.sync.errors;
    assert!(errors.path.as_deref().is_some_and(|e| e.contains("folder")));
    assert_eq!(errors.passphrase.as_deref(), Some("Use at least 8 characters."));
    assert!(errors.host.is_none());
    assert_eq!(s.vault.sync.remote_path, kept, "nothing was kept from a form that did not pass");
}

#[test]
fn a_finished_run_turns_sync_on_and_keeps_changes_made_while_it_ran() {
    let (mut s, host) = state_with_server();
    let mut remote = s.vault.clone();
    remote.hosts.push(Host::new("from-the-server", "192.0.2.9"));
    let outcome = openterm_ssh::SyncOutcome {
        merged: remote,
        report: Default::default(),
        remote_path: ".config/openterm/vault.openterm.enc".into(),
        created_remote: false,
    };
    s.vault.hosts.push(Host::new("added-meanwhile", "192.0.2.77"));

    s.sync_finished(&host, Ok(outcome));

    let labels: Vec<_> = s.vault.hosts.iter().map(|h| h.label.as_str()).collect();
    assert!(labels.contains(&"from-the-server") && labels.contains(&"added-meanwhile"), "{labels:?}");
    assert!(s.vault.sync.enabled);
    assert!(s.vault.sync.last_synced_at.is_some());
    assert_eq!(
        s.settings_ui.sync.status,
        SyncStatus::Done("Everything was already the same.".into())
    );
}

#[test]
fn a_failed_run_names_the_server_and_leaves_sync_as_it_was() {
    let (mut s, host) = state_with_server();
    s.sync_finished(&host, Err(SshError::AuthFailed { user: "u".into(), host: "nas".into() }));
    match &s.settings_ui.sync.status {
        SyncStatus::Failed(text) => assert!(text.contains("nas"), "{text}"),
        other => panic!("{other:?}"),
    }
    assert!(!s.vault.sync.enabled);
}

#[test]
fn turning_sync_off_forgets_the_passphrase_but_keeps_the_vault() {
    let (mut s, _) = state_with_server();
    s.vault.sync.enabled = true;
    s.settings_ui.sync.load_passphrase("long enough".into());

    s.turn_off_sync();

    assert!(!s.vault.sync.enabled);
    assert_eq!(s.settings_ui.sync.passphrase.text, "");
    assert_eq!(s.vault.hosts.len(), 1);
}

#[test]
fn the_detail_line_counts_what_changed_or_says_nothing_did() {
    let nothing = openterm_ssh::SyncOutcome {
        merged: Default::default(),
        report: Default::default(),
        remote_path: ".config/openterm/vault.openterm.enc".into(),
        created_remote: false,
    };
    assert_eq!(sync_detail(&nothing), "Everything was already the same.");
    let created = openterm_ssh::SyncOutcome {
        created_remote: true,
        ..nothing
    };
    assert_eq!(sync_detail(&created), "Created the file on the server.");
    assert!(sync_error_text(&SshError::AuthFailed { user: "u".into(), host: "nas".into() }, &Host::new("nas", "h")).contains("nas"));
}
