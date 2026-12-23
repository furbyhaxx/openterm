//! What the settings screens remember between frames: the section on show, the sync form, the
//! backup flows and the key bar editor. The settings themselves live in the vault.

use std::path::Path;
use std::sync::Arc;

use hobel::TextEdit;
use openterm_core::{AppSettings, ImportSource, ImportSummary};

use super::pages::{Page, SettingsPage};
use super::{MainTab, State};
use crate::storage::KEY_FILE;
use crate::views::keyboard_settings::KeyboardEditor;

/// Shortest passphrase the sync and backup forms accept.
pub const MIN_PASSPHRASE: usize = 8;
/// The path of the synced vault when the user does not choose one.
pub const DEFAULT_SYNC_PATH: &str = ".config/openterm/vault.openterm.enc";

#[derive(Default)]
pub struct SettingsUi {
    /// The section shown next to the list on wide windows.
    pub section: SettingsPage,
    pub sync: SyncUi,
    pub backup: BackupUi,
    pub keyboard: KeyboardEditor,
    pub key_location: KeyLocation,
}

/// Where the key that unlocks the vault on this device is kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyLocation {
    /// Android Keystore or the Linux Secret Service.
    #[default]
    SystemStore,
    /// A private file in the app's data folder, used where there is no key store.
    File,
}

impl KeyLocation {
    pub fn detect(data_dir: &Path) -> Self {
        if data_dir.join(KEY_FILE).is_file() {
            Self::File
        } else {
            Self::SystemStore
        }
    }
}

/// How a sync run stands. What was synced last is `vault.sync.last_synced_at`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SyncStatus {
    #[default]
    Idle,
    /// Syncing with the host called `host`.
    Running(String),
    /// What the last run said went wrong, ready to read.
    Failed(String),
    /// What the last run changed, such as "2 hosts added".
    Done(String),
}

/// The fields of the sync form that did not pass a check, with what to tell the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncFormErrors {
    pub host: Option<String>,
    pub path: Option<String>,
    pub passphrase: Option<String>,
}

impl SyncFormErrors {
    pub fn none(&self) -> bool {
        self.host.is_none() && self.path.is_none() && self.passphrase.is_none()
    }
}

pub struct SyncUi {
    pub path: TextEdit,
    pub passphrase: TextEdit,
    /// The passphrase the last sync used; the field is dirty when it differs.
    pub applied_passphrase: String,
    pub status: SyncStatus,
    pub errors: SyncFormErrors,
}

impl Default for SyncUi {
    fn default() -> Self {
        Self {
            path: TextEdit::new(DEFAULT_SYNC_PATH),
            passphrase: secret_edit(""),
            applied_passphrase: String::new(),
            status: SyncStatus::Idle,
            errors: SyncFormErrors::default(),
        }
    }
}

impl SyncUi {
    pub fn running(&self) -> bool {
        matches!(self.status, SyncStatus::Running(_))
    }

    /// Puts the passphrase saved on this device into the form.
    pub fn load_passphrase(&mut self, passphrase: String) {
        self.passphrase = secret_edit(&passphrase);
        self.applied_passphrase = passphrase;
    }
}

/// How hard a passphrase is to guess, by length and mix of characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    Empty,
    TooShort,
    Fair,
    Strong,
}

pub fn passphrase_strength(p: &str) -> Strength {
    let len = p.chars().count();
    if len == 0 {
        return Strength::Empty;
    }
    if len < MIN_PASSPHRASE {
        return Strength::TooShort;
    }
    let classes = [
        p.chars().any(char::is_lowercase),
        p.chars().any(char::is_uppercase),
        p.chars().any(|c| c.is_ascii_digit()),
        p.chars().any(|c| !c.is_alphanumeric()),
    ]
    .into_iter()
    .filter(|&c| c)
    .count();
    if len >= 16 || (len >= 12 && classes >= 3) {
        Strength::Strong
    } else {
        Strength::Fair
    }
}

/// Checks the three fields of the sync form. `host` is whether a server is chosen.
pub fn check_sync_form(host: bool, path: &str, passphrase: &str) -> SyncFormErrors {
    let path = path.trim();
    SyncFormErrors {
        host: (!host).then(|| "Choose the server that keeps the synced file.".to_owned()),
        path: if path.is_empty() {
            Some(format!("Enter where the file goes, for example {DEFAULT_SYNC_PATH}."))
        } else if path.ends_with('/') {
            Some("That is a folder. Name the file, for example vault.openterm.enc.".to_owned())
        } else {
            None
        },
        passphrase: (passphrase.chars().count() < MIN_PASSPHRASE)
            .then(|| format!("Use at least {MIN_PASSPHRASE} characters.")),
    }
}

/// A text field for a secret; it hides its text from the first frame.
pub fn secret_edit(text: &str) -> TextEdit {
    TextEdit::new(text).secure()
}

pub struct BackupUi {
    pub passphrase: TextEdit,
    pub confirm: TextEdit,
    pub error: Option<String>,
    /// A file is being written or read.
    pub busy: bool,
    pub import: BackupImportUi,
    /// Counts runs, so an answer to an earlier one changes nothing.
    pub attempt: u64,
}

impl Default for BackupUi {
    fn default() -> Self {
        Self {
            passphrase: secret_edit(""),
            confirm: secret_edit(""),
            error: None,
            busy: false,
            import: BackupImportUi::default(),
            attempt: 0,
        }
    }
}

/// A backup file that was picked and is waiting for its passphrase, or is open for review.
pub struct BackupImportUi {
    pub file: Option<BackupFile>,
    pub passphrase: TextEdit,
    pub error: Option<String>,
    pub preview: Option<BackupPreview>,
}

impl Default for BackupImportUi {
    fn default() -> Self {
        Self {
            file: None,
            passphrase: secret_edit(""),
            error: None,
            preview: None,
        }
    }
}

#[derive(Clone)]
pub struct BackupFile {
    pub name: String,
    pub bytes: Arc<Vec<u8>>,
}

/// What merging an opened backup would do.
pub struct BackupPreview {
    pub name: String,
    pub source: ImportSource,
    pub include_secrets: bool,
    pub summary: ImportSummary,
}

impl State {
    /// Changes a setting and saves it.
    pub fn edit_settings(&mut self, change: impl FnOnce(&mut AppSettings)) {
        change(&mut self.vault.settings);
        self.persist_vault();
    }

    /// Turns inline images on or off in the open terminals too.
    pub fn set_image_protocols(&mut self, on: bool) {
        self.edit_settings(|s| s.image_protocols_enabled = on);
        for sess in &mut self.sessions {
            sess.term.image_protocols_enabled = on;
        }
    }

    pub fn set_auto_update(&mut self, on: bool) {
        self.edit_settings(|s| s.auto_update_enabled = on);
        self.updater.enabled = on;
    }

    /// Whether the page that shows the update itself is on screen.
    pub fn on_about_page(&self, wide: bool) -> bool {
        match self.page() {
            Some(page) => page == Page::Settings(SettingsPage::About),
            None => wide && self.main_tab == MainTab::Settings && self.settings_ui.section == SettingsPage::About,
        }
    }

    /// Shows a section of the settings: on the tab on wide windows, as a page elsewhere.
    pub fn show_settings_section(&mut self, section: SettingsPage) {
        self.settings_ui.section = section;
    }
}

#[cfg(test)]
#[path = "settings_ui_tests.rs"]
mod tests;
