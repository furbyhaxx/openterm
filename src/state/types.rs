use std::collections::HashMap;

use chrono::{DateTime, Utc};
use hobel::Pixels;
use openterm_core::{
    ForwardKind, HostOsIcon, KeyKind, KnownHostEntry, PortForwardRule, ZellijPolicy,
};
use openterm_ssh::{
    HostKeyPromptInfo, HostKeyVerdict, PasswordPromptInfo, SftpEntry, SshCommand,
    TransferProgress,
};
use openterm_term::{KeyModState, OpenTerm};
use openterm_zellij::ZellijState;
use tokio::sync::{mpsc, oneshot};
use hobel::TextEdit;

use super::zellij_actions::ZellijLink;
use crate::terminal_view::TerminalViewState;
use crate::views::joystick::Stick;
use crate::views::keyboard_settings::KeyboardEditor;

mod key_input;
pub use key_input::*;

#[derive(Clone, Debug, Default)]
pub struct FormEdits {
    pub quick_connect: TextEdit,
    pub lan_prefix: TextEdit,
    pub key_label: TextEdit,
    pub fwd_label: TextEdit,
    pub fwd_port: TextEdit,
    pub sync_path: TextEdit,
    pub sync_pass: TextEdit,
    pub zellij_new_name: TextEdit,
    pub zellij_rename: TextEdit,
    pub term_search: TextEdit,
    pub sftp_filter: TextEdit,
    pub sftp_new_dir: TextEdit,
    pub sftp_rename: TextEdit,
    pub sftp_editor: TextEdit,
    pub he_label: TextEdit,
    pub he_host: TextEdit,
    pub he_port: TextEdit,
    pub he_user: TextEdit,
    pub he_pass: TextEdit,
    pub he_key_path: TextEdit,
    pub he_proxy_jump: TextEdit,
    pub he_startup: TextEdit,
    pub he_sftp_path: TextEdit,
    pub he_tags: TextEdit,
    pub he_zellij_session: TextEdit,
    pub snippet_vars: Vec<TextEdit>,
    pub kb_editor: KeyboardEditor,
    pub password_prompt: TextEdit,
}
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MainTab {
    #[default]
    Vault,
    Connections,
    Sftp,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VaultSection {
    #[default]
    Hosts,
    Keychain,
    Snippets,
    PortForwards,
    Logs,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyboardAddonTab {
    #[default]
    None,
    Keys,
    Snippets,
    History,
    Theme,
    Zellij,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnectionStatus {
    #[default]
    Connecting,
    Connected,
    Closed,
    Error,
}

impl ConnectionStatus {
    pub fn word(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting",
            Self::Connected => "Connected",
            Self::Closed => "Closed",
            Self::Error => "Failed",
        }
    }
}

pub struct TerminalSession {
    pub id: Uuid,
    pub host_id: Option<Uuid>,
    pub title: String,
    pub address: String,
    pub term: OpenTerm,
    pub status: ConnectionStatus,
    pub status_text: String,
    pub banner: Option<String>,
    pub cmd_tx: Option<mpsc::Sender<SshCommand>>,
    pub zellij: ZellijState,
    pub zellij_link: ZellijLink,
    pub mods: KeyModState,
    /// When each sticky modifier was last tapped, to tell a double tap from two single taps.
    pub mod_taps: ModTaps,
    /// The floating joystick's touch state and the terminal area it floats in.
    pub stick: Stick,
    pub addon: KeyboardAddonTab,
    pub search_open: bool,
    pub search_query: String,
    pub theme_id: Option<String>,
    pub font_size: Option<u8>,
    pub view: TerminalViewState,
    pub started_at: DateTime<Utc>,
    /// Cached Hobel pixel handles keyed by `image_id` -> `(generation, Pixels)`.
    pub pixel_cache: HashMap<u32, (u64, Pixels)>,
    pub log_buffer: String,
    pub auto_reconnect: bool,
    pub user_closed: bool,
    pub reconnect_attempt: u32,
    pub last_spec: Option<openterm_ssh::SshConnectSpec>,
}

impl TerminalSession {
    pub fn new(
        id: Uuid,
        host_id: Option<Uuid>,
        title: String,
        address: String,
        cols: u16,
        rows: u16,
        scrollback: usize,
    ) -> Self {
        Self {
            id,
            host_id,
            title,
            address,
            term: OpenTerm::new(cols, rows, scrollback),
            status: ConnectionStatus::Connecting,
            status_text: "Connecting...".into(),
            banner: None,
            cmd_tx: None,
            zellij: ZellijState::default(),
            zellij_link: ZellijLink::default(),
            mods: KeyModState::default(),
            mod_taps: ModTaps::default(),
            stick: Stick::default(),
            addon: KeyboardAddonTab::None,
            search_open: false,
            search_query: String::new(),
            theme_id: None,
            font_size: None,
            view: TerminalViewState::default(),
            started_at: Utc::now(),
            pixel_cache: HashMap::new(),
            log_buffer: String::new(),
            auto_reconnect: true,
            user_closed: false,
            reconnect_attempt: 0,
            last_spec: None,
        }
    }

    /// Sends `bytes` to the shell, only while connected. Input for a session that is down is
    /// dropped and counted (see `TerminalViewState::dropped_input`), never queued, so it cannot
    /// reach the next connection. Returns whether it was sent.
    pub fn send_bytes(&self, bytes: Vec<u8>) -> bool {
        if bytes.is_empty() {
            return false;
        }
        if self.status == ConnectionStatus::Connected
            && let Some(tx) = &self.cmd_tx
        {
            return tx.try_send(SshCommand::Input(bytes)).is_ok();
        }
        self.view.note_dropped_input();
        false
    }

    pub fn send_resize(&mut self, cols: u16, rows: u16) {
        self.term.resize(cols, rows);
        self.view.selection = None;
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(SshCommand::Resize {
                cols: u32::from(cols),
                rows: u32::from(rows),
            });
        }
    }
}

#[derive(Clone, Debug)]
pub struct SftpTab {
    pub id: Uuid,
    pub host_id: Uuid,
    pub title: String,
    pub current_path: String,
    pub entries: Vec<SftpEntry>,
    pub loading: bool,
    pub error: Option<String>,
    pub preview_path: Option<String>,
    pub preview_text: String,
    pub preview_truncated: bool,
    pub editing: bool,
    pub filter: String,
    pub new_dir_open: bool,
    pub new_dir_name: String,
    pub rename_target: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SftpViewMode {
    #[default]
    Browser,
    Transfers,
}

pub struct ActiveForward {
    pub rule: PortForwardRule,
    pub handle: Option<crate::session_service::ManagedForward>,
    pub status: String,
    pub active: bool,
}

/// The server wants a password no stored credential gave; `conn_id` is the terminal session or
/// SFTP tab whose connection asked.
pub struct PendingPasswordPrompt {
    pub conn_id: Uuid,
    pub host_id: Option<Uuid>,
    pub info: PasswordPromptInfo,
    pub save: bool,
    pub reply: Option<oneshot::Sender<Option<String>>>,
}

/// A password the user typed, kept until the connection that asked for it signs in.
pub struct SubmittedPassword {
    pub conn_id: Uuid,
    pub host_id: Option<Uuid>,
    pub password: String,
    pub save: bool,
}

pub struct PendingHostKeyPrompt {
    pub session_id: Uuid,
    pub info: HostKeyPromptInfo,
    pub reply: Option<oneshot::Sender<HostKeyVerdict>>,
}

#[derive(Clone, Debug)]
pub struct HostEditorDraft {
    pub existing_id: Option<Uuid>,
    pub label: String,
    pub hostname: String,
    pub port: String,
    pub username: String,
    pub password: String,
    pub identity_file_path: String,
    pub proxy_jump: String,
    pub startup_command: String,
    pub default_sftp_path: String,
    pub tags: String,
    pub os_icon: HostOsIcon,
    pub zellij_mode: ZellijPolicy,
    pub zellij_session: String,
    pub forward_agent: bool,
    pub pinned: bool,
    pub group_id: Option<Uuid>,
    pub key_id: Option<Uuid>,
    pub identity_id: Option<Uuid>,
    pub theme_id: Option<String>,
}

impl Default for HostEditorDraft {
    fn default() -> Self {
        Self {
            existing_id: None,
            label: String::new(),
            hostname: String::new(),
            port: "22".into(),
            username: "root".into(),
            password: String::new(),
            identity_file_path: String::new(),
            proxy_jump: String::new(),
            startup_command: String::new(),
            default_sftp_path: String::new(),
            tags: String::new(),
            os_icon: HostOsIcon::Linux,
            zellij_mode: ZellijPolicy::Detect,
            zellij_session: "main".into(),
            forward_agent: false,
            pinned: false,
            group_id: None,
            key_id: None,
            identity_id: None,
            theme_id: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SnippetPrompt {
    pub snippet_id: Uuid,
    pub label: String,
    pub template: String,
    pub vars: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct KeyDraft {
    pub open: bool,
    pub label: String,
    pub kind: Option<KeyKind>,
    pub import_pem: String,
}

#[derive(Clone, Debug)]
pub struct ForwardDraft {
    pub open: bool,
    pub label: String,
    pub host_id: Option<Uuid>,
    pub kind: ForwardKind,
    pub bind_host: String,
    pub bind_port: String,
    pub target_host: String,
    pub target_port: String,
}

impl Default for ForwardDraft {
    fn default() -> Self {
        Self {
            open: false,
            label: String::new(),
            host_id: None,
            kind: ForwardKind::Local,
            bind_host: "127.0.0.1".into(),
            bind_port: "8080".into(),
            target_host: "127.0.0.1".into(),
            target_port: "80".into(),
        }
    }
}

#[derive(Clone, Debug)]
#[derive(Default)]
pub struct SyncDraft {
    pub open: bool,
    pub passphrase: String,
    pub status: String,
    pub busy: bool,
}


pub fn make_known_host(info: &HostKeyPromptInfo) -> KnownHostEntry {
    let pattern = if info.port == 22 {
        info.host.clone()
    } else {
        format!("[{}]:{}", info.host, info.port)
    };
    KnownHostEntry {
        id: Uuid::new_v4(),
        host_pattern: pattern,
        algorithm: info.algorithm.clone(),
        public_key_base64: info.public_key_base64.clone(),
        fingerprint_sha256: info.fingerprint_sha256.clone(),
        trusted_at: Utc::now(),
    }
}

pub fn transfers_summary(transfers: &[TransferProgress]) -> (usize, usize) {
    let active = transfers
        .iter()
        .filter(|t| {
            matches!(
                t.status,
                openterm_ssh::TransferStatus::Queued | openterm_ssh::TransferStatus::Running
            )
        })
        .count();
    (active, transfers.len())
}
