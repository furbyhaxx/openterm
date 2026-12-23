use std::sync::Arc;

use hobel::Tx;
use openterm_core::{Host, Vault};

use super::{backup_source, open_backup, seal_backup, BackupError};
use crate::state::pages::{Page, SettingsPage};
use crate::state::settings_ui::{secret_edit, BackupFile};
use crate::state::State;

fn vault_with_host(label: &str) -> Vault {
    let mut vault = Vault::default();
    vault.snippets.clear();
    vault.hosts.push(Host::new(label, "192.0.2.10"));
    vault
}

fn file_of(vault: &Vault) -> BackupFile {
    BackupFile {
        name: "work.openterm.enc".into(),
        bytes: Arc::new(seal_backup(vault, "correct horse battery").unwrap()),
    }
}

#[test]
fn a_backup_opens_with_its_passphrase_and_not_with_another() {
    let bytes = seal_backup(&vault_with_host("db"), "correct horse battery").unwrap();

    let opened = open_backup(&bytes, "correct horse battery").unwrap();
    assert_eq!(opened.hosts[0].label, "db");

    let wrong = open_backup(&bytes, "another passphrase").unwrap_err();
    assert_eq!(wrong, BackupError::WrongPassphrase);
    assert_eq!(
        wrong.to_string(),
        "That passphrase does not open this backup. Check it and try again."
    );
    assert_eq!(open_backup(b"just some text", "x").unwrap_err(), BackupError::NotABackup);
}

#[test]
fn the_export_form_refuses_a_short_or_mismatched_passphrase_before_asking_for_a_file() {
    let mut s = State::default();
    s.open_backup_export();
    assert_eq!(s.page(), Some(Page::Settings(SettingsPage::ExportBackup)));
    let mut tx = Tx::default();

    s.settings_ui.backup.passphrase = secret_edit("short");
    s.settings_ui.backup.confirm = secret_edit("short");
    s.backup_export_start(&mut tx);
    assert_eq!(s.settings_ui.backup.error.as_deref(), Some("Use at least 8 characters."));

    s.settings_ui.backup.passphrase = secret_edit("long enough one");
    s.settings_ui.backup.confirm = secret_edit("long enough two");
    s.backup_export_start(&mut tx);
    assert_eq!(
        s.settings_ui.backup.error.as_deref(),
        Some("The two passphrases are different.")
    );

    s.settings_ui.backup.confirm = secret_edit("long enough one");
    s.backup_export_start(&mut tx);
    assert_eq!(s.settings_ui.backup.error, None);
}

#[test]
fn a_wrong_passphrase_keeps_the_file_and_says_so() {
    let mut s = State::default();
    s.open_backup_import();
    let file = file_of(&vault_with_host("db"));
    s.settings_ui.backup.import.file = Some(file.clone());
    s.settings_ui.backup.busy = true;

    let opened = open_backup(&file.bytes, "nope nope nope");
    s.backup_opened(0, file, opened);

    let import = &s.settings_ui.backup.import;
    assert!(import.file.is_some(), "the user can type the passphrase again");
    assert!(import.preview.is_none());
    assert_eq!(
        import.error.as_deref(),
        Some("That passphrase does not open this backup. Check it and try again.")
    );
    assert!(!s.settings_ui.backup.busy);
}

#[test]
fn merging_a_backup_adds_what_the_preview_counted_and_leaves_the_rest_alone() {
    let mut s = State::default();
    s.vault.snippets.clear();
    s.vault.hosts.push(Host::new("local-only", "192.0.2.1"));
    s.open_backup_import();
    let file = file_of(&vault_with_host("from-backup"));
    let opened = open_backup(&file.bytes, "correct horse battery");
    s.backup_opened(0, file, opened);

    let preview = s.settings_ui.backup.import.preview.as_ref().expect("opened");
    assert_eq!(preview.summary.total(), 1);
    assert_eq!(s.vault.hosts.len(), 1, "previewing changes nothing");

    s.backup_merge();

    let mut labels: Vec<_> = s.vault.hosts.iter().map(|h| h.label.as_str()).collect();
    labels.sort_unstable();
    assert_eq!(labels, ["from-backup", "local-only"]);
    assert_eq!(s.page(), None, "the import page closes");
    assert!(s.settings_ui.backup.import.preview.is_none());
}

#[test]
fn an_answer_to_an_earlier_attempt_changes_nothing() {
    let mut s = State::default();
    let file = file_of(&vault_with_host("db"));
    s.settings_ui.backup.attempt = 2;
    s.backup_opened(1, file.clone(), open_backup(&file.bytes, "correct horse battery"));
    assert!(s.settings_ui.backup.import.preview.is_none());
}

#[test]
fn backup_sources_carry_the_file_name_as_their_label() {
    let source = backup_source("work.openterm.enc", vault_with_host("db"));
    assert_eq!(source.vaults[0].label, "work.openterm.enc");
}
