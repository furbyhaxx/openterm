use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{CoreError, KeyboardSettings};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vault {
    pub schema_version: u32,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub hosts: Vec<Host>,
    #[serde(default)]
    pub identities: Vec<Identity>,
    #[serde(default)]
    pub keys: Vec<SshKeyRecord>,
    #[serde(default)]
    pub known_hosts: Vec<KnownHostEntry>,
    #[serde(default)]
    pub snippets: Vec<Snippet>,
    #[serde(default)]
    pub port_forwards: Vec<PortForwardRule>,
    #[serde(default)]
    pub session_logs: Vec<SessionLog>,
    #[serde(default)]
    pub shell_history: Vec<String>,
    #[serde(default)]
    pub sync: SyncConfig,
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub tombstones: Vec<Tombstone>,
}

impl Vault {
    /// Records a delete so that a sync removes the record on other devices as well.
    pub fn mark_deleted(&mut self, kind: &str, id: Uuid) {
        self.tombstones.push(Tombstone {
            kind: kind.into(),
            id,
            deleted_at: Utc::now(),
        });
    }

    /// Takes back [`Vault::mark_deleted`] after an undo.
    pub fn unmark_deleted(&mut self, kind: &str, id: Uuid) {
        self.tombstones.retain(|t| !(t.kind == kind && t.id == id));
    }
}

impl Default for Vault {
    fn default() -> Self {
        Self {
            schema_version: 1,
            updated_at: Utc::now(),
            groups: Vec::new(),
            hosts: Vec::new(),
            identities: Vec::new(),
            keys: Vec::new(),
            known_hosts: Vec::new(),
            snippets: default_snippets(),
            port_forwards: Vec::new(),
            session_logs: Vec::new(),
            shell_history: Vec::new(),
            sync: SyncConfig::default(),
            settings: AppSettings::default(),
            tombstones: Vec::new(),
        }
    }
}

/// The snippets a new vault starts with. Their ids are the same everywhere, so merging two vaults
/// does not double them. They are older than any edit, so an edited or deleted one wins over the
/// original in a newer vault.
fn default_snippets() -> Vec<Snippet> {
    vec![
        Snippet {
            id: Uuid::from_u128(0x6f70_656e_7465_726d_8000_0000_0000_0001),
            label: "System overview".into(),
            script: "uname -a && uptime && df -h / && free -h".into(),
            folder: Some("Diagnostics".into()),
            tags: vec!["linux".into()],
            updated_at: DateTime::UNIX_EPOCH,
        },
        Snippet {
            id: Uuid::from_u128(0x6f70_656e_7465_726d_8000_0000_0000_0002),
            label: "Zellij sessions".into(),
            script: "zellij list-sessions".into(),
            folder: Some("Zellij".into()),
            tags: vec!["zellij".into()],
            updated_at: DateTime::UNIX_EPOCH,
        },
        Snippet {
            id: Uuid::from_u128(0x6f70_656e_7465_726d_8000_0000_0000_0003),
            label: "Tail journal".into(),
            script: "journalctl -u {{unit}} -n 100 --no-pager -f".into(),
            folder: Some("Logs".into()),
            tags: vec!["systemd".into()],
            updated_at: DateTime::UNIX_EPOCH,
        },
        Snippet {
            id: Uuid::from_u128(0x6f70_656e_7465_726d_8000_0000_0000_0004),
            label: "Docker ps".into(),
            script: "docker ps --format 'table {{.Names}}\\t{{.Status}}\\t{{.Ports}}'".into(),
            folder: Some("Diagnostics".into()),
            tags: vec!["docker".into()],
            updated_at: DateTime::UNIX_EPOCH,
        },
    ]
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tombstone {
    pub kind: String,
    pub id: Uuid,
    pub deleted_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    #[serde(default)]
    pub default_identity_id: Option<Uuid>,
    #[serde(default)]
    pub default_theme_id: Option<String>,
    #[serde(default)]
    pub default_zellij: Option<ZellijPolicy>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostOsIcon {
    #[default]
    Linux,
    Arch,
    Debian,
    Ubuntu,
    Alpine,
    Rocky,
    Alma,
    Fedora,
    Amazon,
    Freebsd,
    Macos,
    Windows,
    Router,
    Docker,
}

impl HostOsIcon {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Linux => "LNX",
            Self::Arch => "ARC",
            Self::Debian => "DEB",
            Self::Ubuntu => "UBU",
            Self::Alpine => "ALP",
            Self::Rocky => "RKY",
            Self::Alma => "ALM",
            Self::Fedora => "FED",
            Self::Amazon => "AWS",
            Self::Freebsd => "BSD",
            Self::Macos => "MAC",
            Self::Windows => "WIN",
            Self::Router => "NET",
            Self::Docker => "CTR",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ZellijPolicy {
    #[default]
    Detect,
    Off,
    AutoAttach {
        session: String,
    },
    PromptPicker,
}

impl ZellijPolicy {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Detect => "Detect",
            Self::AutoAttach { .. } => "Auto-attach",
            Self::PromptPicker => "Picker",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    pub id: Uuid,
    pub label: String,
    pub hostname: String,
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub group_id: Option<Uuid>,
    #[serde(default)]
    pub identity_id: Option<Uuid>,
    #[serde(default)]
    pub key_id: Option<Uuid>,
    #[serde(default)]
    pub identity_file_path: Option<String>,
    /// Password stored only in encrypted vault / OS Keystore; never logged.
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub os_icon: HostOsIcon,
    #[serde(default)]
    pub jump_host_id: Option<Uuid>,
    #[serde(default)]
    pub proxy_jump_spec: Option<String>,
    #[serde(default)]
    pub socks5_proxy: Option<String>,
    #[serde(default)]
    pub forward_agent: bool,
    #[serde(default = "default_keepalive")]
    pub keepalive_secs: u16,
    #[serde(default)]
    pub startup_snippet_id: Option<Uuid>,
    #[serde(default)]
    pub startup_command: Option<String>,
    #[serde(default)]
    pub env_vars: Vec<(String, String)>,
    #[serde(default)]
    pub default_sftp_path: Option<String>,
    #[serde(default)]
    pub theme_id: Option<String>,
    #[serde(default)]
    pub font_size: Option<u8>,
    #[serde(default)]
    pub zellij: ZellijPolicy,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub last_connected_at: Option<DateTime<Utc>>,
    pub updated_at: DateTime<Utc>,
}

fn default_keepalive() -> u16 {
    30
}

impl Host {
    pub fn new(label: impl Into<String>, hostname: impl Into<String>) -> Self {
        let host = hostname.into();
        let label = label.into();
        Self {
            id: Uuid::new_v4(),
            label: if label.is_empty() { host.clone() } else { label },
            hostname: host,
            port: 22,
            username: "root".into(),
            group_id: None,
            identity_id: None,
            key_id: None,
            identity_file_path: None,
            password: None,
            tags: Vec::new(),
            os_icon: HostOsIcon::Linux,
            jump_host_id: None,
            proxy_jump_spec: None,
            socks5_proxy: None,
            forward_agent: false,
            keepalive_secs: 30,
            startup_snippet_id: None,
            startup_command: None,
            env_vars: Vec::new(),
            default_sftp_path: None,
            theme_id: None,
            font_size: None,
            zellij: ZellijPolicy::Detect,
            notes: String::new(),
            pinned: false,
            last_connected_at: None,
            updated_at: Utc::now(),
        }
    }

    pub fn display_address(&self) -> String {
        let user_prefix = if self.username.is_empty() {
            String::new()
        } else {
            format!("{}@", self.username)
        };
        if self.port == 22 {
            format!("{user_prefix}{}", self.hostname)
        } else {
            format!("{user_prefix}{}:{}", self.hostname, self.port)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub id: Uuid,
    pub label: String,
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub key_id: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    Ed25519,
    EcdsaP256,
    EcdsaP384,
    Rsa,
    Mldsa44Ed25519,
    Unknown,
}

impl KeyKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ed25519 => "Ed25519",
            Self::EcdsaP256 => "ECDSA P-256",
            Self::EcdsaP384 => "ECDSA P-384",
            Self::Rsa => "RSA",
            Self::Mldsa44Ed25519 => "ML-DSA-44 + Ed25519",
            Self::Unknown => "Key",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshKeyRecord {
    pub id: Uuid,
    pub label: String,
    pub kind: KeyKind,
    pub fingerprint_sha256: String,
    pub public_key_openssh: String,
    /// Private OpenSSH PEM; encrypted inside vault bundle and never logged.
    #[serde(default)]
    pub private_key_pem: Option<String>,
    #[serde(default)]
    pub passphrase: Option<String>,
    #[serde(default)]
    pub certificate_openssh: Option<String>,
    #[serde(default)]
    pub source_path: Option<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownHostEntry {
    pub id: Uuid,
    pub host_pattern: String,
    pub algorithm: String,
    pub public_key_base64: String,
    pub fingerprint_sha256: String,
    #[serde(default)]
    pub trusted_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub id: Uuid,
    pub label: String,
    pub script: String,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForwardKind {
    Local,
    Remote,
    DynamicSocks5,
}

impl ForwardKind {
    pub fn flag(self) -> &'static str {
        match self {
            Self::Local => "-L",
            Self::Remote => "-R",
            Self::DynamicSocks5 => "-D",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortForwardRule {
    pub id: Uuid,
    pub label: String,
    pub host_id: Uuid,
    pub kind: ForwardKind,
    pub bind_host: String,
    pub bind_port: u16,
    #[serde(default)]
    pub target_host: String,
    #[serde(default)]
    pub target_port: u16,
    #[serde(default)]
    pub auto_start: bool,
    pub updated_at: DateTime<Utc>,
}

impl PortForwardRule {
    pub fn summary(&self) -> String {
        match self.kind {
            ForwardKind::Local => format!(
                "{}:{} -> {}:{}",
                self.bind_host, self.bind_port, self.target_host, self.target_port
            ),
            ForwardKind::Remote => format!(
                "{}:{} <- {}:{}",
                self.bind_host, self.bind_port, self.target_host, self.target_port
            ),
            ForwardKind::DynamicSocks5 => format!("SOCKS5 {}:{}", self.bind_host, self.bind_port),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionLog {
    pub id: Uuid,
    pub host_id: Option<Uuid>,
    pub host_label: String,
    pub started_at: DateTime<Utc>,
    #[serde(default)]
    pub ended_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub bookmarked: bool,
    #[serde(default)]
    pub comment: String,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub remote_host_id: Option<Uuid>,
    #[serde(default = "default_sync_path")]
    pub remote_path: String,
    #[serde(default)]
    pub last_synced_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub sync_keys_and_passwords: bool,
}

fn default_sync_path() -> String {
    ".config/openterm/vault.openterm.enc".into()
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            remote_host_id: None,
            remote_path: default_sync_path(),
            last_synced_at: None,
            sync_keys_and_passwords: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BellMode {
    #[default]
    Haptic,
    Visual,
    Silent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Osc52Policy {
    #[default]
    WriteOnly,
    AllowBoth,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeButtonAction {
    #[default]
    None,
    ArrowUpDown,
    FontSize,
    CtrlAlt,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub appearance: AppearanceMode,
    pub dynamic_color: bool,
    pub terminal_theme_id: String,
    pub terminal_font_size: u8,
    pub scrollback_lines: u32,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub bell_mode: BellMode,
    pub osc52_policy: Osc52Policy,
    pub arrow_gesture_speed: u8,
    pub double_tap_tab: bool,
    pub pinch_zoom: bool,
    pub volume_buttons: VolumeButtonAction,
    #[serde(default)]
    pub keyboard: KeyboardSettings,
    pub biometric_lock: bool,
    /// How long the app may stay in the background before it locks.
    #[serde(default = "default_lock_after")]
    pub lock_after_secs: u32,
    pub sensitive_clipboard: bool,
    pub zellij_bar_enabled: bool,
    pub image_protocols_enabled: bool,
    pub image_cache_max_mib: u16,
    pub auto_update_enabled: bool,
    pub save_session_logs: bool,
}

fn default_lock_after() -> u32 {
    60
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            appearance: AppearanceMode::Dark,
            dynamic_color: false,
            terminal_theme_id: "termius-dark".into(),
            terminal_font_size: 13,
            scrollback_lines: 10_000,
            cursor_style: CursorStyle::Block,
            cursor_blink: true,
            bell_mode: BellMode::Haptic,
            osc52_policy: Osc52Policy::WriteOnly,
            arrow_gesture_speed: 2,
            double_tap_tab: true,
            pinch_zoom: true,
            volume_buttons: VolumeButtonAction::None,
            keyboard: KeyboardSettings::default(),
            biometric_lock: false,
            lock_after_secs: default_lock_after(),
            sensitive_clipboard: true,
            zellij_bar_enabled: true,
            image_protocols_enabled: true,
            image_cache_max_mib: 64,
            auto_update_enabled: true,
            save_session_logs: true,
        }
    }
}

/// Parsed quick-connect target (`ssh user@host -p 2222`, `ssh://user@host:2222`, or `user@host:2222`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickConnectTarget {
    pub protocol: String,
    pub username: Option<String>,
    pub hostname: String,
    pub port: u16,
    pub path: Option<String>,
}

pub fn parse_quick_connect(raw: &str) -> Result<QuickConnectTarget, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidTarget("empty address".into()));
    }
    if trimmed.contains("://") {
        let parsed = url::Url::parse(trimmed)
            .map_err(|e| CoreError::InvalidTarget(e.to_string()))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| CoreError::InvalidTarget("missing host".into()))?
            .to_owned();
        let protocol = parsed.scheme().to_ascii_lowercase();
        let username = if parsed.username().is_empty() {
            None
        } else {
            Some(parsed.username().to_owned())
        };
        let port = parsed.port().unwrap_or(22);
        let path = if parsed.path().is_empty() || parsed.path() == "/" {
            None
        } else {
            Some(parsed.path().to_owned())
        };
        return Ok(QuickConnectTarget {
            protocol,
            username,
            hostname: host,
            port,
            path,
        });
    }

    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let mut port: Option<u16> = None;
    let mut user: Option<String> = None;
    let mut endpoint: Option<&str> = None;
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if i == 0 && (tok.eq_ignore_ascii_case("ssh") || tok.eq_ignore_ascii_case("sftp")) {
            i += 1;
            continue;
        }
        if tok == "-p" || tok == "-P" {
            let Some(val) = tokens.get(i + 1) else {
                return Err(CoreError::InvalidTarget("missing port after -p".into()));
            };
            port = Some(
                val.parse::<u16>()
                    .map_err(|_| CoreError::InvalidTarget(format!("invalid port: {val}")))?,
            );
            i += 2;
            continue;
        }
        if tok == "-l" {
            let Some(val) = tokens.get(i + 1) else {
                return Err(CoreError::InvalidTarget("missing user after -l".into()));
            };
            user = Some((*val).to_owned());
            i += 2;
            continue;
        }
        if tok.starts_with('-') {
            i += 1;
            continue;
        }
        if endpoint.replace(tok).is_some() {
            return Err(CoreError::InvalidTarget("expected one address".into()));
        }
        i += 1;
    }

    let Some(endpoint) = endpoint else {
        return Err(CoreError::InvalidTarget("missing hostname".into()));
    };
    let (parsed_user, host_port) = match endpoint.rsplit_once('@') {
        Some((u, hp)) => (Some(u.to_owned()), hp),
        None => (None, endpoint),
    };
    let (hostname, inline_port) = if host_port.starts_with('[') {
        if let Some((h, rest)) = host_port.strip_prefix('[').and_then(|s| s.split_once(']')) {
            let p = rest
                .strip_prefix(':')
                .and_then(|s| s.parse::<u16>().ok());
            (h.to_owned(), p)
        } else {
            return Err(CoreError::InvalidTarget("unclosed IPv6 bracket".into()));
        }
    } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
        let p = p_str
            .parse::<u16>()
            .map_err(|_| CoreError::InvalidTarget(format!("invalid port: {p_str}")))?;
        (h.to_owned(), Some(p))
    } else {
        (host_port.to_owned(), None)
    };
    if hostname.is_empty() {
        return Err(CoreError::InvalidTarget("missing hostname".into()));
    }
    Ok(QuickConnectTarget {
        protocol: if tokens
            .first()
            .is_some_and(|t| t.eq_ignore_ascii_case("sftp"))
        {
            "sftp".into()
        } else {
            "ssh".into()
        },
        username: user.or(parsed_user),
        hostname,
        port: port.or(inline_port).unwrap_or(22),
        path: None,
    })
}
