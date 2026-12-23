//! Keeping the vault in step with an encrypted file on a server the user owns.

use chrono::Utc;
use openterm_core::{merge_vaults, CoreError, Host};
use openterm_ssh::{sync_vault_over_ssh, SshError, SyncOutcome};
use uuid::Uuid;

use super::import_wizard::friendly_error;
use super::overlays::{Confirm, PickItem, Picker};
use super::settings_ui::{check_sync_form, secret_edit, SyncStatus};
use super::State;

/// What a failed run tells the user, in words that say what to do.
pub fn sync_error_text(err: &SshError, host: &Host) -> String {
    match err {
        SshError::Core(CoreError::DecryptionFailed) => {
            "The passphrase does not open the synced file. Use the one you chose when sync was first turned on."
                .into()
        }
        SshError::Core(other) => format!("The synced file is not usable: {other}"),
        SshError::Sftp(why) => format!("The file on {} could not be read or written: {why}", host.label),
        other => friendly_error(other, &host.hostname, host.port),
    }
}

fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What a finished run changed, for the line under the state.
pub fn sync_detail(outcome: &SyncOutcome) -> String {
    if outcome.created_remote {
        return "Created the file on the server.".into();
    }
    let r = &outcome.report;
    let parts: Vec<String> = [
        (r.hosts_added, "host added", "hosts added"),
        (r.hosts_updated, "host updated", "hosts updated"),
        (r.snippets_merged, "snippet merged", "snippets merged"),
        (r.keys_merged, "key merged", "keys merged"),
    ]
    .into_iter()
    .filter(|(n, ..)| *n > 0)
    .map(|(n, one, many)| counted(n, one, many))
    .collect();
    if parts.is_empty() {
        "Everything was already the same.".into()
    } else {
        parts.join(", ")
    }
}

impl State {
    /// The host that keeps the synced file, when it still exists.
    pub fn sync_host(&self) -> Option<&Host> {
        let id = self.vault.sync.remote_host_id?;
        self.vault.hosts.iter().find(|h| h.id == id)
    }

    pub fn open_sync_host_picker(&mut self) {
        let items: Vec<PickItem> = self
            .vault
            .hosts
            .iter()
            .map(|h| PickItem::new(h.id.to_string(), h.label.clone()).detail(h.display_address()))
            .collect();
        let mut picker = Picker::new("Sync server", items, |s, id, _| {
            if let Ok(id) = id.parse() {
                s.sync_choose_host(id);
            }
        })
        .empty_hint("Add a host first, then choose it here.");
        if let Some(id) = self.vault.sync.remote_host_id {
            picker = picker.selected(id.to_string());
        }
        self.open_picker(picker);
    }

    pub fn sync_choose_host(&mut self, id: Uuid) {
        if self.vault.sync.remote_host_id != Some(id) {
            self.vault.sync.remote_host_id = Some(id);
            self.persist_vault();
            self.settings_ui.sync.status = SyncStatus::Idle;
        }
        self.settings_ui.sync.errors.host = None;
    }

    /// Whether the path or passphrase field holds something the last sync did not use.
    pub fn sync_form_dirty(&self) -> bool {
        let ui = &self.settings_ui.sync;
        ui.path.text.trim() != self.vault.sync.remote_path || ui.passphrase.text != ui.applied_passphrase
    }

    /// Checks the form and, when it is fine, keeps its values. False means the form shows why not.
    fn sync_apply_form(&mut self) -> bool {
        let errors = check_sync_form(
            self.sync_host().is_some(),
            &self.settings_ui.sync.path.text,
            &self.settings_ui.sync.passphrase.text,
        );
        let ok = errors.none();
        self.settings_ui.sync.errors = errors;
        if !ok {
            return false;
        }
        let path = self.settings_ui.sync.path.text.trim().to_owned();
        if path != self.vault.sync.remote_path {
            self.vault.sync.remote_path = path;
            self.persist_vault();
        }
        let ui = &mut self.settings_ui.sync;
        if ui.passphrase.text != ui.applied_passphrase {
            ui.applied_passphrase = ui.passphrase.text.clone();
            self.keep_sync_passphrase();
        }
        true
    }

    /// Keeps the passphrase in use for the next start; an empty one is forgotten.
    pub(super) fn keep_sync_passphrase(&mut self) {
        let passphrase = Some(self.settings_ui.sync.applied_passphrase.as_str()).filter(|p| !p.is_empty());
        if let Some(Err(why)) = self.storage.as_ref().map(|s| s.save_sync_passphrase(passphrase)) {
            self.notify_error(format!("The sync passphrase could not be saved: {why}"));
        }
    }

    /// Turns sync on with the form's values, or syncs again; the first run also creates the file.
    pub fn sync_now(&mut self) {
        if self.settings_ui.sync.running() || !self.sync_apply_form() {
            return;
        }
        self.run_ssh_sync();
    }

    fn run_ssh_sync(&mut self) {
        let Some(host) = self.sync_host().cloned() else {
            return;
        };
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        let passphrase = self.settings_ui.sync.applied_passphrase.clone();
        let remote_path = self.vault.sync.remote_path.clone();
        let include_secrets = self.vault.sync.sync_keys_and_passwords;
        let local_snapshot = self.vault.clone();
        let spec = self.build_connect_spec(&host, 80, 24);
        let conn = Uuid::new_v4();
        let questions = self.connection_questions(host.id, conn);
        self.settings_ui.sync.status = SyncStatus::Running(host.label.clone());
        rt.spawn(async move {
            let res = sync_vault_over_ssh(
                &spec,
                &remote_path,
                &local_snapshot,
                &passphrase,
                include_secrets,
                questions.as_ref(),
            )
            .await;
            handle.update_if(move |state, _| {
                if res.is_ok() {
                    state.accept_submitted_password(conn);
                }
                state.sync_finished(&host, res);
                true
            });
        });
    }

    pub(crate) fn sync_finished(&mut self, host: &Host, res: Result<SyncOutcome, SshError>) {
        self.settings_ui.sync.status = match res {
            Ok(outcome) => {
                let detail = sync_detail(&outcome);
                let synced_at = outcome.merged.sync.last_synced_at.unwrap_or_else(Utc::now);
                // Changes made while the sync ran are newer and win.
                let (mut merged, _) = merge_vaults(&self.vault, &outcome.merged, true);
                merged.sync.enabled = true;
                merged.sync.last_synced_at = Some(synced_at);
                self.vault = merged;
                self.persist_vault();
                SyncStatus::Done(detail)
            }
            Err(e) => SyncStatus::Failed(sync_error_text(&e, host)),
        };
    }

    pub fn ask_turn_off_sync(&mut self) {
        self.ask_confirm(Confirm::new(
            "Turn off sync?",
            "OpenTerm stops syncing. Your vault stays on this device and the file on the server is not deleted.",
            "Turn off",
            |s, _| s.turn_off_sync(),
        ));
    }

    pub fn turn_off_sync(&mut self) {
        self.vault.sync.enabled = false;
        self.vault.sync.last_synced_at = None;
        self.persist_vault();
        let ui = &mut self.settings_ui.sync;
        ui.status = SyncStatus::Idle;
        ui.passphrase = secret_edit("");
        ui.applied_passphrase.clear();
        ui.errors = Default::default();
        self.keep_sync_passphrase();
    }
}

#[cfg(test)]
#[path = "sync_actions_tests.rs"]
mod tests;
