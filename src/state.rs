pub mod demo;
pub mod host_actions;
pub mod import_wizard;
pub mod incoming;
pub mod library_actions;
pub mod lifecycle;
pub mod notify;
pub mod overlays;
pub mod pages;
pub mod sftp_actions;
pub mod shortcuts;
pub mod ssh_actions;
pub mod terminal_actions;
pub mod types;
pub mod updater_actions;
pub mod zellij_actions;

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use hobel::{AppHandle, TextEdit};
use openterm_core::{Snippet, Vault};
use openterm_ssh::TransferProgress;
use uuid::Uuid;

use crate::storage::{LocalState, Storage};
use crate::updater::UpdaterState;
pub use import_wizard::ImportWizard;
pub use lifecycle::VaultGate;
use lifecycle::PendingOpen;
use notify::Notices;
use overlays::Overlay;
use pages::Page;
pub use types::*;

pub struct State {
    pub handle: Option<AppHandle<State>>,
    pub rt: Option<Arc<tokio::runtime::Runtime>>,
    pub vault: Vault,
    /// The encrypted files behind `vault`; missing in demo scenes and tests.
    pub storage: Option<Arc<Storage>>,
    pub gate: VaultGate,
    /// Links and shares that arrived before the vault was open.
    pub(crate) pending_open: Vec<PendingOpen>,
    /// When the app was last hidden, for the app lock.
    pub(crate) hidden_at: Option<std::time::Instant>,
    pub local: LocalState,
    pub notices: Notices,
    pub overlay: Overlay,
    pub picker_search: TextEdit,
    pub prompt_text: TextEdit,
    pub pages: Vec<Page>,
    pub main_tab: MainTab,
    pub vault_section: VaultSection,
    pub search_query: String,
    pub quick_connect_input: String,
    pub selected_group_id: Option<Uuid>,
    pub selected_tag: Option<String>,
    pub sessions: Vec<TerminalSession>,
    pub active_session: Option<Uuid>,
    pub sftp_tabs: Vec<SftpTab>,
    pub sftp_clients: HashMap<Uuid, Arc<tokio::sync::Mutex<Option<openterm_ssh::SftpClient>>>>,
    pub active_sftp_tab: usize,
    pub sftp_view_mode: SftpViewMode,
    pub transfers: Vec<TransferProgress>,
    pub active_forwards: Vec<ActiveForward>,
    pub host_editor: Option<HostEditorDraft>,
    pub host_key_prompt: Option<PendingHostKeyPrompt>,
    pub password_prompt: Option<PendingPasswordPrompt>,
    pub submitted_password: Option<SubmittedPassword>,
    /// Passwords typed at a prompt this run, by host, so reconnects and new tabs don't ask again.
    /// Never persisted unless the user ticked "save".
    pub session_passwords: HashMap<Uuid, String>,
    pub snippet_prompt: Option<SnippetPrompt>,
    pub snippet_editor: Option<Snippet>,
    pub key_draft: KeyDraft,
    pub forward_draft: ForwardDraft,
    pub sync_draft: SyncDraft,
    pub zellij_picker_open: bool,
    pub zellij_dialog: Option<zellij_actions::ZellijDialog>,
    pub lan_prefix: String,
    pub lan_scanning: bool,
    pub lan_results: Vec<String>,
    pub toast: Option<String>,
    pub updater: UpdaterState,
    pub demo_scene: bool,
    /// Set by the view: a phone's terminal, always dark, reaches under the status bar.
    pub terminal_under_bars: std::cell::Cell<bool>,
    pub edits: FormEdits,
    /// The terminal keeps the soft keyboard up while this is true (its caret holds the IME).
    pub soft_keyboard: bool,
    pub import_wizard: ImportWizard,
    /// The keyboard's inset was seen above zero since `soft_keyboard` was last set, so a later
    /// zero inset means the user closed it (Android's Back sends the app no event for that).
    pub soft_keyboard_seen: bool,
}

impl Default for State {
    fn default() -> Self {
        let vault = Vault::default();
        let auto_update = vault.settings.auto_update_enabled;
        Self {
            handle: None,
            rt: None,
            vault,
            storage: None,
            gate: VaultGate::Open,
            pending_open: Vec::new(),
            hidden_at: None,
            local: LocalState::default(),
            notices: Notices::default(),
            overlay: Overlay::None,
            picker_search: TextEdit::default(),
            prompt_text: TextEdit::default(),
            pages: Vec::new(),
            main_tab: MainTab::Vault,
            vault_section: VaultSection::Hosts,
            search_query: String::new(),
            quick_connect_input: String::new(),
            selected_group_id: None,
            selected_tag: None,
            sessions: Vec::new(),
            active_session: None,
            sftp_tabs: Vec::new(),
            sftp_clients: HashMap::new(),
            active_sftp_tab: 0,
            sftp_view_mode: SftpViewMode::Browser,
            transfers: Vec::new(),
            active_forwards: Vec::new(),
            host_editor: None,
            host_key_prompt: None,
            password_prompt: None,
            submitted_password: None,
            session_passwords: HashMap::new(),
            snippet_prompt: None,
            snippet_editor: None,
            key_draft: KeyDraft::default(),
            forward_draft: ForwardDraft::default(),
            sync_draft: SyncDraft::default(),
            zellij_picker_open: false,
            zellij_dialog: None,
            lan_prefix: "10.0.55".into(),
            lan_scanning: false,
            lan_results: Vec::new(),
            toast: None,
            updater: UpdaterState::new(auto_update),
            demo_scene: false,
            terminal_under_bars: std::cell::Cell::new(false),
            soft_keyboard: false,
            import_wizard: ImportWizard::default(),
            soft_keyboard_seen: false,
            edits: FormEdits {
                lan_prefix: hobel::TextEdit::new("10.0.55"),
                sync_path: hobel::TextEdit::new(".config/openterm/vault.openterm.enc"),
                zellij_new_name: hobel::TextEdit::new("main"),
                fwd_port: hobel::TextEdit::new("8080"),
                ..FormEdits::default()
            },
        }
    }
}

impl State {
    /// Show or hide the on-screen keyboard over the active terminal.
    pub fn toggle_soft_keyboard(&mut self) {
        self.set_soft_keyboard(!self.soft_keyboard);
    }

    /// Raises (`true`) or drops the soft keyboard over the active terminal.
    pub fn set_soft_keyboard(&mut self, on: bool) {
        self.soft_keyboard = on;
        self.soft_keyboard_seen = false;
    }

    /// Saves the vault in the background.
    pub fn persist_vault(&mut self) {
        self.vault.updated_at = Utc::now();
        if let Some(storage) = &self.storage {
            crate::app_shortcuts::refresh(&self.vault);
            storage.save(self.vault.clone());
        }
    }

    /// Brings a terminal to the front, over whatever page or tab is open.
    pub fn show_session(&mut self, id: Uuid) {
        self.active_session = Some(id);
        self.pages.clear();
        self.close_overlay();
    }

    pub fn active_session_mut(&mut self) -> Option<&mut TerminalSession> {
        let id = self.active_session?;
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    pub fn active_session_ref(&self) -> Option<&TerminalSession> {
        let id = self.active_session?;
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn close_session(&mut self, session_id: Uuid) {
        if let Some(pos) = self.sessions.iter().position(|s| s.id == session_id) {
            let mut sess = self.sessions.remove(pos);
            sess.user_closed = true;
            sess.auto_reconnect = false;
            if let Some(tx) = sess.cmd_tx.take() {
                let _ = tx.try_send(openterm_ssh::SshCommand::Close);
            }
            if self.active_session == Some(session_id) {
                self.active_session = pos
                    .checked_sub(1)
                    .and_then(|i| self.sessions.get(i))
                    .or(self.sessions.first())
                    .map(|s| s.id);
            }
            self.remember_open_hosts();
        }
    }

    pub fn close_sftp_tab(&mut self, tab_id: Uuid) {
        self.sftp_clients.remove(&tab_id);
        if let Some(pos) = self.sftp_tabs.iter().position(|t| t.id == tab_id) {
            self.sftp_tabs.remove(pos);
            if self.active_sftp_tab >= self.sftp_tabs.len() && !self.sftp_tabs.is_empty() {
                self.active_sftp_tab = self.sftp_tabs.len() - 1;
            }
        }
    }
}
