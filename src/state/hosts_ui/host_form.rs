//! The fields of the host editor and what saving them does to a [`Host`].

use hobel::TextEdit;
use openterm_core::{parse_quick_connect, Host, HostOsIcon, Vault, ZellijPolicy};
use uuid::Uuid;

/// Seconds between keepalive pings the editor offers.
pub const KEEPALIVE_CHOICES: [u16; 5] = [15, 30, 60, 120, 300];

/// How the host signs in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignIn {
    /// Keys on this device first, then a password prompt.
    #[default]
    Auto,
    Password,
    /// A key from the keychain.
    Key,
    /// A private key file on this computer.
    KeyFile,
    /// A shared login from the vault.
    Login,
}

/// What runs right after the shell opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartUp {
    #[default]
    Nothing,
    Snippet,
    Command,
}

/// What the host does about Zellij.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZellijMode {
    /// The group's choice, otherwise look for Zellij on the server.
    #[default]
    Default,
    Off,
    Attach,
    /// Ask which session to attach to.
    Picker,
}

impl ZellijMode {
    pub fn of(policy: &ZellijPolicy) -> Self {
        match policy {
            ZellijPolicy::Detect => Self::Default,
            ZellijPolicy::Off => Self::Off,
            ZellijPolicy::AutoAttach { .. } => Self::Attach,
            ZellijPolicy::PromptPicker => Self::Picker,
        }
    }

    pub fn policy(self, session: &str) -> ZellijPolicy {
        match self {
            Self::Default => ZellijPolicy::Detect,
            Self::Off => ZellijPolicy::Off,
            Self::Attach => ZellijPolicy::AutoAttach {
                session: match session.trim() {
                    "" => "main".to_owned(),
                    name => name.to_owned(),
                },
            },
            Self::Picker => ZellijPolicy::PromptPicker,
        }
    }
}

/// The parts of the editor that can be folded away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormSection {
    Organise,
    Connection,
    Terminal,
    Files,
    Environment,
    Notes,
}

impl FormSection {
    /// The part of the section's element keys.
    pub fn key(self) -> &'static str {
        match self {
            Self::Organise => "organise",
            Self::Connection => "connection",
            Self::Terminal => "terminal",
            Self::Files => "files",
            Self::Environment => "environment",
            Self::Notes => "notes",
        }
    }
}

/// A variable name and value.
#[derive(Clone, Debug, Default)]
pub struct EnvRow {
    pub name: TextEdit,
    pub value: TextEdit,
}

/// Every one-line and multi-line field of the editor.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    pub label: TextEdit,
    pub hostname: TextEdit,
    pub port: TextEdit,
    pub username: TextEdit,
    pub password: TextEdit,
    pub key_file: TextEdit,
    pub proxy_jump: TextEdit,
    pub socks5: TextEdit,
    pub startup_command: TextEdit,
    pub sftp_path: TextEdit,
    pub notes: TextEdit,
    pub zellij_session: TextEdit,
    pub tag: TextEdit,
}

/// Everything else the editor sets: choices, switches and picked records.
#[derive(Clone, Debug, PartialEq)]
pub struct Values {
    pub method: SignIn,
    pub key_id: Option<Uuid>,
    pub identity_id: Option<Uuid>,
    pub group_id: Option<Uuid>,
    pub jump_host_id: Option<Uuid>,
    pub startup: StartUp,
    pub startup_snippet_id: Option<Uuid>,
    pub theme_id: Option<String>,
    pub font_size: Option<u8>,
    pub keepalive: u16,
    pub os: HostOsIcon,
    pub zellij: ZellijMode,
    pub forward_agent: bool,
    pub pinned: bool,
    pub tags: Vec<String>,
}

impl Default for Values {
    fn default() -> Self {
        Self {
            method: SignIn::Auto,
            key_id: None,
            identity_id: None,
            group_id: None,
            jump_host_id: None,
            startup: StartUp::Nothing,
            startup_snippet_id: None,
            theme_id: None,
            font_size: None,
            keepalive: 30,
            os: HostOsIcon::Linux,
            zellij: ZellijMode::Default,
            forward_agent: false,
            pinned: false,
            tags: Vec::new(),
        }
    }
}

type Snapshot = (Vec<String>, Values);

/// What is wrong with the form, by field. Empty when it can be saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostFormErrors {
    pub hostname: Option<String>,
    pub port: Option<String>,
    pub socks5: Option<String>,
    pub proxy_jump: Option<String>,
    /// One entry per variable row.
    pub env: Vec<Option<String>>,
}

impl HostFormErrors {
    pub fn is_empty(&self) -> bool {
        self.hostname.is_none()
            && self.port.is_none()
            && self.socks5.is_none()
            && self.proxy_jump.is_none()
            && self.env.iter().all(Option::is_none)
    }

    /// The section to unfold and the key of the field to focus for the first problem.
    pub fn first(&self) -> Option<(Option<FormSection>, String)> {
        if self.hostname.is_some() {
            return Some((None, "he-host".into()));
        }
        if self.port.is_some() {
            return Some((None, "he-port".into()));
        }
        if self.proxy_jump.is_some() {
            return Some((Some(FormSection::Connection), "he-proxy".into()));
        }
        if self.socks5.is_some() {
            return Some((Some(FormSection::Connection), "he-socks".into()));
        }
        let at = self.env.iter().position(Option::is_some)?;
        Some((Some(FormSection::Environment), format!("he-env-name/{at}")))
    }
}

/// The host editor: one host being added or changed.
#[derive(Clone, Debug, Default)]
pub struct HostForm {
    /// The host being changed; `None` for a new one.
    pub existing: Option<Uuid>,
    initial_method: SignIn,
    pub inputs: Inputs,
    pub env: Vec<EnvRow>,
    pub values: Values,
    pub open: Vec<FormSection>,
    /// Save was pressed once, so problems show and update as the user fixes them.
    pub tried_save: bool,
    baseline: Snapshot,
}

fn text(s: &str) -> TextEdit {
    TextEdit::new(s)
}

impl HostForm {
    /// An empty editor for a new host, in `group` when one is picked in the list.
    pub fn blank(group: Option<Uuid>) -> Self {
        let mut form = Self {
            inputs: Inputs {
                port: text("22"),
                zellij_session: text("main"),
                ..Inputs::default()
            },
            values: Values {
                group_id: group,
                ..Values::default()
            },
            open: vec![FormSection::Organise],
            ..Self::default()
        };
        form.mark_clean();
        form
    }

    /// A new host with an address already filled in, as found on the network.
    pub fn for_address(hostname: &str, label: &str) -> Self {
        let mut form = Self::blank(None);
        form.inputs.hostname = text(hostname);
        form.inputs.label = text(label);
        form.mark_clean();
        form
    }

    /// The editor for an existing host.
    pub fn edit(host: &Host, vault: &Vault) -> Self {
        let key_id = host.key_id.filter(|id| vault.keys.iter().any(|k| k.id == *id));
        let identity_id = host
            .identity_id
            .filter(|id| vault.identities.iter().any(|i| i.id == *id));
        let method = if identity_id.is_some() {
            SignIn::Login
        } else if key_id.is_some() {
            SignIn::Key
        } else if host.identity_file_path.as_deref().is_some_and(|p| !p.trim().is_empty()) {
            SignIn::KeyFile
        } else if host.password.as_deref().is_some_and(|p| !p.is_empty()) {
            SignIn::Password
        } else {
            SignIn::Auto
        };
        let startup_snippet_id = host
            .startup_snippet_id
            .filter(|id| vault.snippets.iter().any(|s| s.id == *id));
        let startup = if host.startup_command.as_deref().is_some_and(|c| !c.trim().is_empty()) {
            StartUp::Command
        } else if startup_snippet_id.is_some() {
            StartUp::Snippet
        } else {
            StartUp::Nothing
        };
        let session = match &host.zellij {
            ZellijPolicy::AutoAttach { session } => session.clone(),
            _ => "main".to_owned(),
        };
        let mut form = Self {
            existing: Some(host.id),
            initial_method: method,
            inputs: Inputs {
                label: text(&host.label),
                hostname: text(&host.hostname),
                port: text(&host.port.to_string()),
                username: text(&host.username),
                password: text(host.password.as_deref().unwrap_or_default()),
                key_file: text(host.identity_file_path.as_deref().unwrap_or_default()),
                proxy_jump: text(host.proxy_jump_spec.as_deref().unwrap_or_default()),
                socks5: text(host.socks5_proxy.as_deref().unwrap_or_default()),
                startup_command: text(host.startup_command.as_deref().unwrap_or_default()),
                sftp_path: text(host.default_sftp_path.as_deref().unwrap_or_default()),
                notes: text(&host.notes),
                zellij_session: text(&session),
                tag: TextEdit::default(),
            },
            env: host
                .env_vars
                .iter()
                .map(|(name, value)| EnvRow {
                    name: text(name),
                    value: text(value),
                })
                .collect(),
            values: Values {
                method,
                key_id,
                identity_id,
                group_id: host
                    .group_id
                    .filter(|id| vault.groups.iter().any(|g| g.id == *id)),
                jump_host_id: host
                    .jump_host_id
                    .filter(|id| vault.hosts.iter().any(|h| h.id == *id)),
                startup,
                startup_snippet_id,
                theme_id: host.theme_id.clone(),
                font_size: host.font_size,
                keepalive: host.keepalive_secs,
                os: host.os_icon,
                zellij: ZellijMode::of(&host.zellij),
                forward_agent: host.forward_agent,
                pinned: host.pinned,
                tags: host.tags.clone(),
            },
            open: vec![FormSection::Organise],
            ..Self::default()
        };
        form.mark_clean();
        form
    }

    /// Whether `section` is unfolded.
    pub fn is_open(&self, section: FormSection) -> bool {
        self.open.contains(&section)
    }

    pub fn toggle(&mut self, section: FormSection) {
        match self.open.iter().position(|s| *s == section) {
            Some(at) => {
                self.open.remove(at);
            }
            None => self.open.push(section),
        }
    }

    fn snapshot(&self) -> Snapshot {
        let i = &self.inputs;
        let mut texts: Vec<String> = [
            &i.label,
            &i.hostname,
            &i.port,
            &i.username,
            &i.password,
            &i.key_file,
            &i.proxy_jump,
            &i.socks5,
            &i.startup_command,
            &i.sftp_path,
            &i.notes,
            &i.zellij_session,
            &i.tag,
        ]
        .iter()
        .map(|e| e.text.clone())
        .collect();
        for row in &self.env {
            texts.push(row.name.text.clone());
            texts.push(row.value.text.clone());
        }
        (texts, self.values.clone())
    }

    /// Remembers the current state as the one to compare against for [`HostForm::is_dirty`].
    pub fn mark_clean(&mut self) {
        self.baseline = self.snapshot();
    }

    /// Whether anything was changed since the editor opened.
    pub fn is_dirty(&self) -> bool {
        self.snapshot() != self.baseline
    }

    /// Takes the typed tag text, split at commas, into the tag list.
    pub fn commit_tags(&mut self) {
        let typed = std::mem::take(&mut self.inputs.tag.text);
        self.inputs.tag = TextEdit::default();
        for tag in typed.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            if !self.values.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                self.values.tags.push(tag.to_owned());
            }
        }
    }

    pub fn add_env_row(&mut self) {
        self.env.push(EnvRow::default());
    }

    /// The port as a number; an empty field means the SSH default.
    pub fn port(&self) -> Option<u16> {
        match self.inputs.port.text.trim() {
            "" => Some(22),
            p => p.parse::<u16>().ok().filter(|p| *p > 0),
        }
    }

    /// What is wrong with the fields right now.
    pub fn errors(&self) -> HostFormErrors {
        let mut errors = HostFormErrors::default();
        let hostname = self.inputs.hostname.text.trim();
        if hostname.is_empty() {
            errors.hostname = Some("Enter a hostname or an IP address.".into());
        } else if hostname.contains('@') {
            errors.hostname = Some("Put the user name in the User field.".into());
        } else if hostname.contains(char::is_whitespace) || hostname.contains('/') {
            errors.hostname = Some("A hostname has no spaces or slashes.".into());
        }
        if self.port().is_none() {
            errors.port = Some("Use a port from 1 to 65535.".into());
        }
        let socks = self.inputs.socks5.text.trim();
        if !socks.is_empty() && openterm_ssh::parse_proxy_address(socks).is_none() {
            errors.socks5 = Some("Use host:port, for example 127.0.0.1:1080.".into());
        }
        let chain = self.inputs.proxy_jump.text.trim();
        if !chain.is_empty()
            && !chain.eq_ignore_ascii_case("none")
            && !chain
                .split(',')
                .all(|hop| parse_quick_connect(hop.trim()).is_ok())
        {
            errors.proxy_jump = Some("Use user@host or user@host:port, separated by commas.".into());
        }
        let mut seen: Vec<&str> = Vec::new();
        for row in &self.env {
            let name = row.name.text.trim();
            let error = if name.is_empty() && row.value.text.trim().is_empty() {
                None
            } else if name.is_empty() {
                Some("Give the variable a name.".to_owned())
            } else if !valid_env_name(name) {
                Some("Use letters, digits and underscores, and no digit first.".to_owned())
            } else if seen.contains(&name) {
                Some("This name is already set above.".to_owned())
            } else {
                seen.push(name);
                None
            };
            errors.env.push(error);
        }
        errors
    }

    /// Writes the form onto `host`. The form must have no [`HostForm::errors`].
    ///
    /// Only the fields of the chosen sign-in method are written. The others stay as they were
    /// until the method itself is changed, so opening and saving never drops a stored secret.
    pub fn apply(&self, host: &mut Host) {
        let (i, v) = (&self.inputs, &self.values);
        let hostname = i.hostname.text.trim().to_owned();
        host.label = match i.label.text.trim() {
            "" => hostname.clone(),
            label => label.to_owned(),
        };
        host.hostname = hostname;
        host.port = self.port().unwrap_or(22);
        host.username = i.username.text.trim().to_owned();
        host.group_id = v.group_id;
        host.tags = v.tags.clone();
        host.os_icon = v.os;
        host.pinned = v.pinned;
        host.notes = i.notes.text.trim_end().to_owned();
        host.jump_host_id = v.jump_host_id;
        host.proxy_jump_spec = non_empty(&i.proxy_jump.text);
        host.socks5_proxy = non_empty(&i.socks5.text);
        host.forward_agent = v.forward_agent;
        host.keepalive_secs = v.keepalive;
        host.env_vars = self
            .env
            .iter()
            .filter(|r| !r.name.text.trim().is_empty())
            .map(|r| (r.name.text.trim().to_owned(), r.value.text.clone()))
            .collect();
        host.default_sftp_path = non_empty(&i.sftp_path.text);
        host.theme_id = v.theme_id.clone();
        host.font_size = v.font_size;
        host.zellij = v.zellij.policy(&i.zellij_session.text);
        host.startup_command = None;
        host.startup_snippet_id = None;
        match v.startup {
            StartUp::Nothing => {}
            StartUp::Snippet => host.startup_snippet_id = v.startup_snippet_id,
            StartUp::Command => host.startup_command = non_empty(&i.startup_command.text),
        }
        self.apply_sign_in(host);
        host.updated_at = chrono::Utc::now();
    }

    fn apply_sign_in(&self, host: &mut Host) {
        let (i, v) = (&self.inputs, &self.values);
        let changed = v.method != self.initial_method;
        if v.method == SignIn::Password {
            host.password = (!i.password.text.is_empty()).then(|| i.password.text.clone());
        } else if changed {
            host.password = None;
        }
        if v.method == SignIn::Key {
            host.key_id = v.key_id;
        } else if changed {
            host.key_id = None;
        }
        if v.method == SignIn::KeyFile {
            host.identity_file_path = non_empty(&i.key_file.text);
        } else if changed {
            host.identity_file_path = None;
        }
        if v.method == SignIn::Login {
            host.identity_id = v.identity_id;
        } else if changed {
            host.identity_id = None;
        }
    }
}

fn non_empty(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
