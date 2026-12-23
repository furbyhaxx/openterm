use std::collections::HashMap;

use chrono::{DateTime, Utc};
use hobel::{Pixels, TextEdit};
use openterm_core::{KnownHostEntry, PortForwardRule};
use openterm_ssh::{HostKeyPromptInfo, HostKeyVerdict, PasswordPromptInfo, SshCommand};
use openterm_term::{KeyModState, OpenTerm};
use openterm_zellij::ZellijState;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::zellij_actions::ZellijLink;
use crate::terminal_view::{PtySize, TerminalViewState};
use crate::views::joystick::Stick;

mod key_input;
pub use key_input::*;

#[derive(Clone, Debug, Default)]
pub struct FormEdits {
    pub term_search: TextEdit,
    pub sftp_filter: TextEdit,
    pub sftp_editor: TextEdit,
    pub password_prompt: TextEdit,
}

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
    /// The host's name, numbered when it has several terminals.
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
    /// Held while waiting for the next try; dropping it calls the try off.
    pub retry: Option<tokio::sync::oneshot::Sender<()>>,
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
            retry: None,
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

    /// Gives the screen a new size at once; the program behind it hears of it when the size
    /// stays (see `terminal_view::poll`), because it redraws everything each time.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.term.resize(cols, rows);
        self.view.selection = None;
        self.view.pty_size = PtySize::Changed;
    }

    /// Tells the program behind the terminal how large its screen is.
    pub fn send_size(&mut self) {
        self.view.pty_size = PtySize::Told;
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.try_send(SshCommand::Resize {
                cols: u32::from(self.term.cols()),
                rows: u32::from(self.term.rows()),
            });
        }
    }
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
