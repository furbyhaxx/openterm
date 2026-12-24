//! Scenes for the settings, the backup pages and the connection prompts.

use chrono::{Duration, Utc};
use openterm_core::{Host, Vault};
use openterm_ssh::{HostKeyPromptInfo, PasswordPromptInfo};
use uuid::Uuid;

use super::{sample, tab};
use crate::state::backup_actions::{open_backup, seal_backup};
use crate::state::pages::{Page, SettingsPage};
use crate::state::settings_ui::{secret_edit, BackupFile, SyncStatus};
use crate::state::types::{MainTab, PendingHostKeyPrompt, PendingPasswordPrompt};
use crate::state::State;
use crate::updater::{ReleaseInfo, StagedUpdate, UpdateStatus};

fn section(s: &mut State, section: SettingsPage) {
    tab(s, MainTab::Settings);
    s.settings_ui.section = section;
    s.open_page(Page::Settings(section));
}

pub(super) fn appearance(s: &mut State) {
    section(s, SettingsPage::Appearance);
}

pub(super) fn terminal(s: &mut State) {
    section(s, SettingsPage::Terminal);
}

pub(super) fn keyboard(s: &mut State) {
    section(s, SettingsPage::Keyboard);
}

pub(super) fn security(s: &mut State) {
    section(s, SettingsPage::Security);
}

pub(super) fn backup(s: &mut State) {
    section(s, SettingsPage::Backup);
}

pub(super) fn themes(s: &mut State) {
    sample(s);
    s.open_page(Page::Settings(SettingsPage::TerminalThemes));
}

pub(super) fn key_bar(s: &mut State) {
    sample(s);
    s.open_page(Page::Settings(SettingsPage::KeyBar));
}

pub(super) fn sync_unset(s: &mut State) {
    section(s, SettingsPage::Sync);
}

fn sync_set_up(s: &mut State) {
    section(s, SettingsPage::Sync);
    s.vault.sync.remote_host_id = s.vault.hosts.first().map(|h| h.id);
    s.vault.sync.remote_path = ".config/openterm/vault.openterm.enc".into();
    s.vault.sync.enabled = true;
    s.vault.sync.last_synced_at = Some(Utc::now() - Duration::minutes(12));
    s.settings_ui.sync.load_passphrase("correct horse battery".into());
}

pub(super) fn sync_ready(s: &mut State) {
    sync_set_up(s);
    s.settings_ui.sync.status = SyncStatus::Done("2 hosts added, 1 snippet updated".into());
}

pub(super) fn sync_failed(s: &mut State) {
    sync_set_up(s);
    s.settings_ui.sync.status = SyncStatus::Failed(
        "atlas refused the key. Check the key or password in the host, then sync again.".into(),
    );
}

pub(super) fn backup_export(s: &mut State) {
    sample(s);
    s.open_backup_export();
    s.settings_ui.backup.passphrase = secret_edit("correct horse battery");
    s.settings_ui.backup.confirm = secret_edit("correct horse batter");
    s.settings_ui.backup.error = Some("The two passphrases are different.".into());
}

pub(super) fn backup_import(s: &mut State) {
    sample(s);
    s.open_backup_import();
    let mut vault = Vault::default();
    vault.hosts.push(Host::new("laptop", "10.0.0.101"));
    vault.hosts.push(Host::new("atlas", "10.0.0.50"));
    let bytes = seal_backup(&vault, "demo passphrase").unwrap_or_default();
    let file = BackupFile {
        name: "openterm-backup-2026-12-20.openterm.enc".into(),
        bytes: bytes.into(),
    };
    let opened = open_backup(&file.bytes, "demo passphrase");
    s.backup_opened(0, file, opened);
}

pub(super) fn about(s: &mut State) {
    section(s, SettingsPage::About);
    s.updater.status = UpdateStatus::UpToDate;
}

const RELEASE_NOTES: &str = "\
Backups you can merge, a sync page that says what it does and a new key bar editor.

**Install over 0.2.1.** Your hosts, keys and snippets stay.

## New

- **Backups**: merge one into what you have, or replace everything.
- **Key bar**: drag the keys where you want them. [The guide](https://github.com/furbyhaxx/openterm#read-on) shows how.
- `ssh://` links ask before they connect.

## Fixed

- Sync says which device changed a host last, and what it changed.
- A terminal that was closed on the server says so.
";

fn release() -> ReleaseInfo {
    ReleaseInfo {
        version: "0.3.0".into(),
        tag: "v0.3.0".into(),
        notes: RELEASE_NOTES.into(),
        html_url: "https://github.com/furbyhaxx/openterm/releases/tag/v0.3.0".into(),
        asset_name: "openterm-0.3.0.apk".into(),
        download_url: String::new(),
        asset_size: 31_400_000,
        sha256: None,
    }
}

pub(super) fn about_update(s: &mut State) {
    section(s, SettingsPage::About);
    s.updater.enabled = true;
    s.updater.status = UpdateStatus::Downloading { version: "0.3.0".into() };
    s.updater.progress = Some((11_800_000, 31_400_000));
}

pub(super) fn about_ready(s: &mut State) {
    section(s, SettingsPage::About);
    update_banner(s);
}

pub(super) fn update_banner(s: &mut State) {
    sample(s);
    s.updater.enabled = true;
    s.updater.status = UpdateStatus::Ready { version: "0.3.0".into() };
    s.updater.staged = Some(StagedUpdate {
        release: release(),
        path: "/tmp/openterm-0.3.0.apk".into(),
        permission_needed: false,
    });
}

const FINGERPRINT: &str = "SHA256:9T7wGq0Yb3mM5tqkUQ2HRvJ0m2a7oQJf8n4k1xYz3Lc";

fn host_key(s: &mut State, previous: Option<&str>) {
    sample(s);
    s.host_key_prompt = Some(PendingHostKeyPrompt {
        session_id: Uuid::new_v4(),
        info: HostKeyPromptInfo {
            host: "atlas.lab.example.net".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            fingerprint_sha256: FINGERPRINT.into(),
            public_key_base64: String::new(),
            previous_fingerprint: previous.map(str::to_owned),
        },
        reply: None,
    });
}

pub(super) fn host_key_new(s: &mut State) {
    host_key(s, None);
}

pub(super) fn host_key_changed(s: &mut State) {
    host_key(s, Some("SHA256:Zk3p0cXw8dLr1eVb6nHs5yTa2uQm4oJg7fRi9AlE0Wc"));
}

fn password(s: &mut State, attempt: u32) {
    sample(s);
    let host_id = s.vault.hosts.first().map(|h| h.id);
    s.password_prompt = Some(PendingPasswordPrompt {
        conn_id: Uuid::new_v4(),
        host_id,
        info: PasswordPromptInfo {
            user: "sam".into(),
            host: "10.0.0.50".into(),
            port: 22,
            attempt,
        },
        save: true,
        reply: None,
    });
}

pub(super) fn password_prompt(s: &mut State) {
    password(s, 1);
}

pub(super) fn password_retry(s: &mut State) {
    password(s, 2);
}
