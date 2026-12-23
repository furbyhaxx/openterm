//! Backup files: an encrypted copy of the vault that the user saves wherever they like and merges
//! back later, on this device or another one.

use std::sync::Arc;

use chrono::Local;
use hobel::{FileDialogOptions, FileHandleResult, Tx};
use openterm_core::{
    apply_import, decrypt_vault, encrypt_vault, CoreError, ImportChoice, ImportSource, ImportVault, Vault,
};

use super::pages::{Page, SettingsPage};
use super::settings_ui::{secret_edit, BackupFile, BackupPreview, MIN_PASSPHRASE};
use super::State;

/// Backups are small; a larger file is not one.
const MAX_BACKUP_BYTES: usize = 128 * 1024 * 1024;

/// Why a backup could not be written or opened.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BackupError {
    #[error("This file is not an OpenTerm backup.")]
    NotABackup,
    #[error("That passphrase does not open this backup. Check it and try again.")]
    WrongPassphrase,
    #[error("The backup is damaged: {0}")]
    Damaged(String),
    #[error("The file could not be read: {0}")]
    Unreadable(String),
    #[error("The backup could not be saved: {0}")]
    Unwritable(String),
}

/// The vault as an encrypted file's bytes. Slow on purpose: run it off the UI thread.
pub fn seal_backup(vault: &Vault, passphrase: &str) -> Result<Vec<u8>, BackupError> {
    encrypt_vault(vault, passphrase).map_err(|e| BackupError::Unwritable(e.to_string()))
}

/// The vault inside a backup file's bytes. Slow on purpose: run it off the UI thread.
pub fn open_backup(bytes: &[u8], passphrase: &str) -> Result<Vault, BackupError> {
    decrypt_vault(bytes, passphrase).map_err(|e| match e {
        CoreError::InvalidVault(_) => BackupError::NotABackup,
        CoreError::DecryptionFailed => BackupError::WrongPassphrase,
        other => BackupError::Damaged(other.to_string()),
    })
}

/// The name offered when saving a backup.
pub fn backup_file_name() -> String {
    format!("openterm-backup-{}.openterm.enc", Local::now().format("%Y-%m-%d"))
}

/// What merging `vault` from the backup called `name` into the local vault does.
pub fn backup_source(name: &str, vault: Vault) -> ImportSource {
    ImportSource {
        vaults: vec![ImportVault {
            label: name.to_owned(),
            vault,
        }],
        ..ImportSource::default()
    }
}

fn choice(source: &ImportSource, include_secrets: bool) -> ImportChoice {
    ImportChoice {
        include_secrets,
        ..ImportChoice::all(source)
    }
}

impl State {
    pub fn open_backup_export(&mut self) {
        self.settings_ui.backup.passphrase = secret_edit("");
        self.settings_ui.backup.confirm = secret_edit("");
        self.settings_ui.backup.error = None;
        self.open_page(Page::Settings(SettingsPage::ExportBackup));
    }

    pub fn open_backup_import(&mut self) {
        self.settings_ui.backup.import = Default::default();
        self.open_page(Page::Settings(SettingsPage::ImportBackup));
    }

    /// Checks the passphrase, then asks where to save the file.
    pub fn backup_export_start(&mut self, tx: &mut Tx) {
        let ui = &mut self.settings_ui.backup;
        if ui.busy {
            return;
        }
        let (pass, confirm) = (ui.passphrase.text.clone(), ui.confirm.text.clone());
        ui.error = if pass.chars().count() < MIN_PASSPHRASE {
            Some(format!("Use at least {MIN_PASSPHRASE} characters."))
        } else if pass != confirm {
            Some("The two passphrases are different.".into())
        } else {
            None
        };
        if ui.error.is_some() {
            return;
        }
        let options = FileDialogOptions {
            title: "Save backup".into(),
            file_name: Some(backup_file_name()),
            ..FileDialogOptions::default()
        };
        tx.pick_save_file(options, |s: &mut State, res, _| s.backup_export_target(res));
    }

    fn backup_export_target(&mut self, res: FileHandleResult) {
        let file = match res {
            Ok(Some(file)) => file,
            Ok(None) => return,
            Err(e) => {
                self.notify_error(format!("The file dialog could not open: {e}"));
                return;
            }
        };
        let (Some(handle), ui) = (self.handle.clone(), &mut self.settings_ui.backup) else {
            return;
        };
        ui.busy = true;
        ui.attempt += 1;
        let attempt = ui.attempt;
        let (vault, pass) = (self.vault.clone(), ui.passphrase.text.clone());
        let name = file.name().to_owned();
        hobel::task::spawn("backup-export", move || {
            let written = seal_backup(&vault, &pass)
                .and_then(|bytes| file.write_bytes(&bytes).map_err(|e| BackupError::Unwritable(e.to_string())));
            handle.update_if(move |s, _| {
                s.backup_exported(attempt, &name, written);
                true
            });
        })
        .ok();
    }

    fn backup_exported(&mut self, attempt: u64, name: &str, written: Result<(), BackupError>) {
        let ui = &mut self.settings_ui.backup;
        if ui.attempt != attempt {
            return;
        }
        ui.busy = false;
        match written {
            Ok(()) => {
                ui.passphrase = secret_edit("");
                ui.confirm = secret_edit("");
                ui.error = None;
                if self.page() == Some(Page::Settings(SettingsPage::ExportBackup)) {
                    self.close_page();
                }
                let shown = if name.is_empty() { "the file" } else { name };
                self.notify_success(format!("Backup saved to {shown}."));
            }
            Err(e) => ui.error = Some(e.to_string()),
        }
    }

    /// Asks which file to merge in.
    pub fn backup_import_choose(&mut self, tx: &mut Tx) {
        if self.settings_ui.backup.busy {
            return;
        }
        let options = FileDialogOptions {
            title: "Choose a backup".into(),
            ..FileDialogOptions::default()
        };
        tx.pick_file(options, |s: &mut State, res, _| s.backup_import_picked(res));
    }

    fn backup_import_picked(&mut self, res: FileHandleResult) {
        let file = match res {
            Ok(Some(file)) => file,
            Ok(None) => return,
            Err(e) => {
                self.notify_error(format!("The file dialog could not open: {e}"));
                return;
            }
        };
        let (Some(handle), ui) = (self.handle.clone(), &mut self.settings_ui.backup) else {
            return;
        };
        ui.busy = true;
        ui.attempt += 1;
        let attempt = ui.attempt;
        let name = if file.name().is_empty() {
            "Backup".to_owned()
        } else {
            file.name().to_owned()
        };
        hobel::task::spawn("backup-read", move || {
            let bytes = file.read_bytes().map_err(|e| BackupError::Unreadable(e.to_string()));
            handle.update_if(move |s, _| {
                s.backup_read(attempt, name, bytes);
                true
            });
        })
        .ok();
    }

    fn backup_read(&mut self, attempt: u64, name: String, bytes: Result<Vec<u8>, BackupError>) {
        let ui = &mut self.settings_ui.backup;
        if ui.attempt != attempt {
            return;
        }
        ui.busy = false;
        ui.import = Default::default();
        match bytes {
            Ok(bytes) if bytes.len() > MAX_BACKUP_BYTES => {
                ui.import.error = Some(BackupError::NotABackup.to_string());
            }
            Ok(bytes) => ui.import.file = Some(BackupFile { name, bytes: Arc::new(bytes) }),
            Err(e) => ui.import.error = Some(e.to_string()),
        }
    }

    /// Opens the picked file with the typed passphrase.
    pub fn backup_import_open(&mut self) {
        let (Some(handle), ui) = (self.handle.clone(), &mut self.settings_ui.backup) else {
            return;
        };
        let Some(file) = ui.import.file.clone() else { return };
        if ui.busy {
            return;
        }
        ui.busy = true;
        ui.attempt += 1;
        ui.import.error = None;
        let (attempt, pass) = (ui.attempt, ui.import.passphrase.text.clone());
        hobel::task::spawn("backup-open", move || {
            let opened = open_backup(&file.bytes, &pass);
            handle.update_if(move |s, _| {
                s.backup_opened(attempt, file, opened);
                true
            });
        })
        .ok();
    }

    /// Takes the decrypted vault of an opened backup and works out what merging would do.
    pub(crate) fn backup_opened(&mut self, attempt: u64, file: BackupFile, opened: Result<Vault, BackupError>) {
        if self.settings_ui.backup.attempt != attempt {
            return;
        }
        self.settings_ui.backup.busy = false;
        match opened {
            Ok(vault) => {
                let source = backup_source(&file.name, vault);
                let summary = apply_import(&mut self.vault.clone(), &source, &choice(&source, true));
                let ui = &mut self.settings_ui.backup.import;
                ui.passphrase = secret_edit("");
                ui.preview = Some(BackupPreview {
                    name: file.name,
                    source,
                    include_secrets: true,
                    summary,
                });
            }
            Err(e) => self.settings_ui.backup.import.error = Some(e.to_string()),
        }
    }

    /// Counts again what merging would do after the "include secrets" switch changed.
    pub fn backup_set_secrets(&mut self, include_secrets: bool) {
        let Some(preview) = self.settings_ui.backup.import.preview.as_mut() else {
            return;
        };
        preview.include_secrets = include_secrets;
        preview.summary = apply_import(
            &mut self.vault.clone(),
            &preview.source,
            &choice(&preview.source, include_secrets),
        );
    }

    /// Merges the opened backup into the vault.
    pub fn backup_merge(&mut self) {
        let Some(preview) = self.settings_ui.backup.import.preview.take() else {
            return;
        };
        apply_import(
            &mut self.vault,
            &preview.source,
            &choice(&preview.source, preview.include_secrets),
        );
        self.persist_vault();
        self.settings_ui.backup.import = Default::default();
        if self.page() == Some(Page::Settings(SettingsPage::ImportBackup)) {
            self.close_page();
        }
        self.notify_success(format!("{} merged into your vault.", preview.name));
    }
}

#[cfg(test)]
#[path = "backup_actions_tests.rs"]
mod tests;
