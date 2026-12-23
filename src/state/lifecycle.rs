//! Starting up, opening the encrypted vault, locking the app, and what happens when it goes to
//! the background and comes back.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use hobel::biometrics::{BiometricAvailability, BiometricPromptSpec, BiometricResult};
use hobel::system_ui::system_bars_appearance;
use hobel::{
    AppHandle, SharedContent, SystemBarIcons, SystemBarsAppearance, TextEdit, Tx,
};
use openterm_core::AppearanceMode;
use uuid::Uuid;

use super::overlays::Confirm;
use super::settings_ui::KeyLocation;
use super::State;
use crate::platform;
use crate::storage::{set_aside_unreadable, KeyHome, Opened, Storage};

/// Whether the vault may be shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum VaultGate {
    #[default]
    Open,
    /// The files are being read.
    Loading,
    /// The app lock is on and the user has not unlocked yet. Holds what the last try said.
    Locked(Option<String>),
    /// The stored vault cannot be read; holds the reason. Nothing is saved in this state.
    Unreadable(String),
}

pub(crate) enum PendingOpen {
    Url(String),
    Share(SharedContent),
}

fn unlock_prompt() -> BiometricPromptSpec {
    BiometricPromptSpec::new()
        .title("Unlock OpenTerm")
        .subtitle("Your hosts, keys and passwords")
        .allow_device_credential(true)
}

/// Whether this device can lock the app at all. Linux has no system prompt for it.
pub fn lock_supported() -> bool {
    unlock_prompt().availability() != BiometricAvailability::Unsupported
}

impl State {
    pub fn on_ready(&mut self, handle: AppHandle<State>, _tx: &mut Tx) {
        self.handle = Some(handle.clone());
        if self.rt.is_none()
            && let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
        {
            self.rt = Some(Arc::new(rt));
        }
        if !self.demo_scene {
            crate::platform_events::init(self, handle);
            self.load_vault();
        }
    }

    /// Reads the vault off the UI thread. Also used to try again after a failure.
    pub fn load_vault(&mut self) {
        let Some(handle) = self.handle.clone() else { return };
        self.gate = VaultGate::Loading;
        hobel::task::spawn("vault-load", move || {
            let Some(dir) = platform::data_dir() else {
                handle.update_if(|s, _| {
                    s.gate = VaultGate::Unreadable("This system has no folder for app data.".into());
                    true
                });
                return;
            };
            let errors = handle.clone();
            let key_dir = dir.clone();
            let (storage, opened) = Storage::open(dir, KeyHome::System, move |e| {
                errors.update_if(move |s, _| {
                    s.notify_error(format!("The vault could not be saved: {e}"));
                    true
                });
            });
            let local = storage.local_state();
            let key_location = KeyLocation::detect(&key_dir);
            let sync_passphrase = storage.sync_passphrase().or_else(|| {
                let old = platform::take_old_sync_passphrase()?;
                storage.save_sync_passphrase(Some(&old)).ok();
                Some(old)
            });
            let local_ssh = platform::local_ssh_available();
            handle.update_if(move |s, tx| {
                s.import_wizard.local_source = local_ssh;
                s.settings_ui.key_location = key_location;
                if let Some(pw) = sync_passphrase {
                    s.settings_ui.sync.load_passphrase(pw);
                }
                s.local = local;
                s.finish_loading(storage, opened, tx);
                true
            });
        })
        .ok();
    }

    fn finish_loading(&mut self, storage: Storage, opened: Opened, tx: &mut Tx) {
        let vault = match opened {
            Opened::Unreadable(reason) => {
                self.gate = VaultGate::Unreadable(reason);
                return;
            }
            Opened::Empty => None,
            Opened::Loaded(v) => Some(v),
            Opened::FromBackup(v) => {
                self.notify_error("The last save was damaged. This is the one before it.");
                Some(v)
            }
        };
        self.storage = Some(Arc::new(storage));
        if let Some(v) = vault {
            self.vault = *v;
        }
        crate::app_shortcuts::refresh(&self.vault);
        self.updater.enabled = self.vault.settings.auto_update_enabled;
        self.settings_ui.sync.path = TextEdit::new(&self.vault.sync.remote_path);
        self.restore_staged_update();
        self.schedule_initial_update_check();
        tx.instant();
        if self.vault.settings.biometric_lock && lock_supported() {
            self.gate = VaultGate::Locked(None);
            self.unlock(tx);
        } else {
            self.open_gate(tx);
        }
    }

    /// Keeps the status-bar icons readable on what is behind them.
    pub fn sync_system_bars(&self, tx: &mut Tx) {
        let icons = match self.vault.settings.appearance {
            AppearanceMode::Light => SystemBarIcons::Dark,
            AppearanceMode::Dark => SystemBarIcons::Light,
            AppearanceMode::System => SystemBarIcons::Auto,
        };
        let wanted = SystemBarsAppearance::both(icons);
        if system_bars_appearance() != wanted {
            tx.set_system_bars_appearance(wanted);
        }
    }

    /// Asks before giving up on an unreadable vault. Its files stay on disk.
    pub fn ask_start_fresh(&mut self) {
        self.ask_confirm(
            Confirm::new(
                "Start with an empty vault?",
                "The files that can't be read are moved to a folder next to the new vault, so nothing is lost.",
                "Start fresh",
                |s, _| match platform::data_dir().map(|d| set_aside_unreadable(&d)) {
                    Some(Ok(name)) => {
                        s.notify(format!("The old files are in \"{name}\"."));
                        s.load_vault();
                    }
                    Some(Err(e)) => s.notify_error(format!("The old files could not be moved: {e}")),
                    None => {}
                },
            )
            .danger(),
        );
    }

    /// Shows the system's fingerprint, face or PIN prompt.
    pub fn unlock(&mut self, tx: &mut Tx) {
        let Some(handle) = self.handle.clone() else { return };
        tx.authenticate_biometrics(unlock_prompt(), move |result| {
            handle.update_if(move |s, tx| {
                s.unlock_answered(result, tx);
                true
            });
        });
    }

    fn unlock_answered(&mut self, result: BiometricResult, tx: &mut Tx) {
        if !matches!(self.gate, VaultGate::Locked(_)) {
            return;
        }
        match result {
            BiometricResult::Authenticated => self.open_gate(tx),
            BiometricResult::NotEnrolled | BiometricResult::Unsupported => {
                self.vault.settings.biometric_lock = false;
                self.persist_vault();
                self.open_gate(tx);
                self.notify_error("The app lock is off: this device has no screen lock set up.");
            }
            BiometricResult::Cancelled => self.gate = VaultGate::Locked(None),
            BiometricResult::Unavailable => {
                self.gate = VaultGate::Locked(Some("The sensor is busy. Try again in a moment.".into()));
            }
            BiometricResult::Failed(e) => self.gate = VaultGate::Locked(Some(e)),
        }
    }

    fn open_gate(&mut self, tx: &mut Tx) {
        self.gate = VaultGate::Open;
        self.offer_last_terminals();
        self.mention_new_version();
        self.start_auto_forwards();
        for open in std::mem::take(&mut self.pending_open) {
            match open {
                PendingOpen::Url(url) => self.handle_open_url(&url, tx),
                PendingOpen::Share(content) => self.handle_received_share(content, tx),
            }
        }
    }

    /// Android may end the app in the background; this brings back what was open.
    fn offer_last_terminals(&mut self) {
        let hosts: Vec<_> = std::mem::take(&mut self.local.open_hosts)
            .into_iter()
            .filter(|id| self.vault.hosts.iter().any(|h| h.id == *id))
            .collect();
        if hosts.is_empty() || !self.sessions.is_empty() {
            return;
        }
        self.save_local();
        let text = match hosts.as_slice() {
            [one] => format!("{} was open last time.", self.host_label(*one)),
            many => format!("{} terminals were open last time.", many.len()),
        };
        self.notify_action(text, "Open again", move |s, tx| {
            for id in &hosts {
                s.connect_host(*id, tx);
            }
        });
        self.reopen_offer = self.notices.items().last().map(|n| n.id);
    }

    fn host_label(&self, id: Uuid) -> &str {
        self.vault
            .hosts
            .iter()
            .find(|h| h.id == id)
            .map_or("A terminal", |h| h.label.as_str())
    }

    /// After an update, says so once and offers the list of changes.
    fn mention_new_version(&mut self) {
        let version = env!("CARGO_PKG_VERSION");
        if self.local.seen_version == version {
            return;
        }
        if !self.vault.hosts.is_empty() {
            let url = format!("https://github.com/{}/releases/tag/v{version}", crate::updater::DEFAULT_GITHUB_REPO);
            self.notify_action(format!("OpenTerm was updated to {version}."), "What's new", move |_, tx| {
                tx.open_url(&url).ok();
            });
        }
        self.local.seen_version = version.into();
        if let Some(storage) = &self.storage {
            storage.save_local_state(&self.local);
        }
    }

    /// A link from another app; waits for the vault when it is not open yet.
    pub fn receive_url(&mut self, url: &str, tx: &mut Tx) {
        if self.gate == VaultGate::Open {
            self.handle_open_url(url, tx);
        } else {
            self.pending_open.push(PendingOpen::Url(url.to_owned()));
        }
    }

    /// Text or files shared from another app; waits for the vault when it is not open yet.
    pub fn receive_share(&mut self, content: SharedContent, tx: &mut Tx) {
        if self.gate == VaultGate::Open {
            self.handle_received_share(content, tx);
        } else {
            self.pending_open.push(PendingOpen::Share(content));
        }
    }

    pub fn on_visibility(&mut self, visible: bool, tx: &mut Tx) {
        if !visible {
            self.hidden_at = Some(SystemTime::now());
            return;
        }
        let away = self.hidden_at.take().map(time_away);
        self.check_dropped_sessions(tx);
        let limit = Duration::from_secs(u64::from(self.vault.settings.lock_after_secs));
        if self.gate == VaultGate::Open
            && self.vault.settings.biometric_lock
            && away.is_some_and(|t| t >= limit)
            && lock_supported()
        {
            self.gate = VaultGate::Locked(None);
            self.set_soft_keyboard(false);
            self.unlock(tx);
        }
    }

    /// Last chance to write everything before the window goes away.
    pub fn on_close(&mut self) {
        self.apply_update_on_close();
        if let Some(storage) = &self.storage {
            storage.flush();
        }
    }

    /// Notes which hosts have a terminal open, so the next start can offer them again.
    pub fn remember_open_hosts(&mut self) {
        if !self.sessions.is_empty()
            && let Some(offer) = self.reopen_offer.take()
        {
            self.notices.dismiss(offer);
        }
        let open: Vec<_> = self.sessions.iter().filter_map(|s| s.host_id).collect();
        if self.local.open_hosts != open {
            self.local.open_hosts = open;
            if let Some(storage) = &self.storage {
                storage.save_local_state(&self.local);
            }
        }
    }
}

/// Wall clock, because `Instant` stands still while a phone sleeps. A clock set back counts as long away.
fn time_away(since: SystemTime) -> Duration {
    since.elapsed().unwrap_or(Duration::MAX)
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
