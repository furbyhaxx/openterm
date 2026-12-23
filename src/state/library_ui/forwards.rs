use std::net::IpAddr;

use chrono::Utc;
use hobel::TextEdit;
use openterm_core::{ForwardKind, Host, PortForwardRule};
use uuid::Uuid;

pub fn kind_name(kind: ForwardKind) -> &'static str {
    match kind {
        ForwardKind::Local => "Local",
        ForwardKind::Remote => "Remote",
        ForwardKind::DynamicSocks5 => "SOCKS",
    }
}

/// One sentence on what a kind of forward does, in the words of someone who never read `man ssh`.
pub fn kind_note(kind: ForwardKind) -> &'static str {
    match kind {
        ForwardKind::Local => {
            "Opens a port on this device that leads to a service the server can reach, such as a web page that is only open inside its network."
        }
        ForwardKind::Remote => {
            "Opens a port on the server that leads back to a service on this device, so the server can reach something running here."
        }
        ForwardKind::DynamicSocks5 => {
            "Turns this device into a SOCKS proxy: apps that use it send all their traffic through the server."
        }
    }
}

fn is_loopback(host: &str) -> bool {
    let host = host.trim();
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn is_wildcard(host: &str) -> bool {
    host.trim().parse::<IpAddr>().is_ok_and(|ip| ip.is_unspecified())
}

/// Who can reach a port bound on `host`.
fn who(host: &str) -> String {
    if is_loopback(host) {
        "This device".into()
    } else if is_wildcard(host) {
        "The network".into()
    } else {
        host.trim().to_owned()
    }
}

/// A forward in words: where it opens, where it ends up and which server carries it.
pub struct ForwardWords<'a> {
    pub kind: ForwardKind,
    pub bind_host: &'a str,
    pub bind_port: String,
    pub server: &'a str,
    pub target_host: &'a str,
    pub target_port: String,
}

impl<'a> ForwardWords<'a> {
    pub fn of(rule: &'a PortForwardRule, server: &'a str) -> Self {
        Self {
            kind: rule.kind,
            bind_host: &rule.bind_host,
            bind_port: rule.bind_port.to_string(),
            server,
            target_host: &rule.target_host,
            target_port: rule.target_port.to_string(),
        }
    }

    fn target(&self) -> String {
        format!("{}:{}", self.target_host.trim(), self.target_port)
    }

    /// The beginning, the middle and the end of the path a connection takes.
    pub fn nodes(&self) -> [String; 3] {
        match self.kind {
            ForwardKind::Local => [
                format!("{} :{}", who(self.bind_host), self.bind_port),
                self.server.to_owned(),
                self.target(),
            ],
            ForwardKind::Remote => [
                format!("{} :{}", self.server, self.bind_port),
                "This device".into(),
                self.target(),
            ],
            ForwardKind::DynamicSocks5 => [
                format!("{} :{}", who(self.bind_host), self.bind_port),
                self.server.to_owned(),
                "Any address".into(),
            ],
        }
    }

    /// "This device :3000 → grafana:3000 via devsrv01".
    pub fn line(&self) -> String {
        let [from, via, to] = self.nodes();
        let loopback = is_loopback(self.target_host);
        match self.kind {
            ForwardKind::Local if loopback => format!("{from} → {to} on {via}"),
            ForwardKind::Local | ForwardKind::DynamicSocks5 => format!("{from} → {to} via {via}"),
            ForwardKind::Remote if loopback => format!("{from} → {to} on {via}"),
            ForwardKind::Remote => format!("{from} → {to} via {via}"),
        }
    }
}

/// What is wrong with a forward, field by field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForwardIssues {
    pub host: Option<String>,
    pub bind_host: Option<String>,
    pub bind_port: Option<String>,
    pub target_host: Option<String>,
    pub target_port: Option<String>,
}

impl ForwardIssues {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

fn parse_port(text: &str) -> Option<u16> {
    text.trim().parse::<u16>().ok().filter(|p| *p > 0)
}

/// Both rules would listen on the same port at the same place.
fn clashes(a: &PortForwardRule, b: &PortForwardRule) -> bool {
    if a.bind_port != b.bind_port {
        return false;
    }
    let (a_remote, b_remote) = (a.kind == ForwardKind::Remote, b.kind == ForwardKind::Remote);
    match (a_remote, b_remote) {
        (true, true) => a.host_id == b.host_id,
        (false, false) => {
            let same = a.bind_host.trim().eq_ignore_ascii_case(b.bind_host.trim())
                || (is_loopback(&a.bind_host) && is_loopback(&b.bind_host));
            same || is_wildcard(&a.bind_host) || is_wildcard(&b.bind_host)
        }
        _ => false,
    }
}

/// The page that makes or changes a port forward.
pub struct ForwardEditor {
    pub existing: Option<Uuid>,
    pub label: TextEdit,
    pub kind: ForwardKind,
    pub host_id: Option<Uuid>,
    pub bind_host: TextEdit,
    pub bind_port: TextEdit,
    pub target_host: TextEdit,
    pub target_port: TextEdit,
    pub auto_start: bool,
    /// Save was tried, so what is wrong shows.
    pub tried: bool,
    baseline: String,
}

impl Default for ForwardEditor {
    fn default() -> Self {
        let mut me = Self {
            existing: None,
            label: TextEdit::default(),
            kind: ForwardKind::Local,
            host_id: None,
            bind_host: TextEdit::new("127.0.0.1"),
            bind_port: TextEdit::default(),
            target_host: TextEdit::new("localhost"),
            target_port: TextEdit::default(),
            auto_start: false,
            tried: false,
            baseline: String::new(),
        };
        me.baseline = me.snapshot();
        me
    }
}

impl ForwardEditor {
    pub fn new(existing: Option<&PortForwardRule>, first_host: Option<Uuid>) -> Self {
        let mut me = Self::default();
        match existing {
            Some(r) => {
                me.existing = Some(r.id);
                me.label = TextEdit::new(&r.label);
                me.kind = r.kind;
                me.host_id = Some(r.host_id);
                me.bind_host = TextEdit::new(&r.bind_host);
                me.bind_port = TextEdit::new(r.bind_port.to_string());
                if r.kind != ForwardKind::DynamicSocks5 {
                    me.target_host = TextEdit::new(&r.target_host);
                    me.target_port = TextEdit::new(r.target_port.to_string());
                }
                me.auto_start = r.auto_start;
            }
            None => me.host_id = first_host,
        }
        me.baseline = me.snapshot();
        me
    }

    fn snapshot(&self) -> String {
        format!(
            "{}\u{1}{:?}\u{1}{:?}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
            self.label.text,
            self.kind,
            self.host_id,
            self.bind_host.text,
            self.bind_port.text,
            self.target_host.text,
            self.target_port.text,
            self.auto_start
        )
    }

    pub fn is_dirty(&self) -> bool {
        self.snapshot() != self.baseline
    }

    /// The rule these fields describe, or what is wrong with them. `rules` are the other forwards
    /// the port must not clash with.
    pub fn check(&self, rules: &[PortForwardRule], hosts: &[Host]) -> Result<PortForwardRule, ForwardIssues> {
        let mut issues = ForwardIssues::default();
        let host_id = self.host_id.filter(|id| hosts.iter().any(|h| h.id == *id));
        if host_id.is_none() {
            issues.host = Some("Choose the server this goes through.".into());
        }
        let bind_host = self.bind_host.text.trim();
        if bind_host.is_empty() || !(bind_host.parse::<IpAddr>().is_ok() || bind_host.eq_ignore_ascii_case("localhost")) {
            issues.bind_host = Some("Enter an address such as 127.0.0.1.".into());
        }
        let bind_port = parse_port(&self.bind_port.text);
        if bind_port.is_none() {
            issues.bind_port = Some("Enter a port from 1 to 65535.".into());
        }
        let mut target_port = 0;
        if self.kind != ForwardKind::DynamicSocks5 {
            if self.target_host.text.trim().is_empty() {
                issues.target_host = Some("Enter where the connection should end up.".into());
            }
            match parse_port(&self.target_port.text) {
                Some(p) => target_port = p,
                None => issues.target_port = Some("Enter a port from 1 to 65535.".into()),
            }
        }
        let (Some(host_id), Some(bind_port)) = (host_id, bind_port) else {
            return Err(issues);
        };
        let now = Utc::now();
        let mut rule = PortForwardRule {
            id: self.existing.unwrap_or_else(Uuid::new_v4),
            label: String::new(),
            host_id,
            kind: self.kind,
            bind_host: bind_host.to_owned(),
            bind_port,
            target_host: if self.kind == ForwardKind::DynamicSocks5 {
                String::new()
            } else {
                self.target_host.text.trim().to_owned()
            },
            target_port,
            auto_start: self.auto_start,
            updated_at: now,
        };
        if issues.bind_host.is_none()
            && issues.bind_port.is_none()
            && let Some(other) = rules.iter().filter(|r| Some(r.id) != self.existing).find(|r| clashes(&rule, r))
        {
            issues.bind_port = Some(format!("Port {bind_port} is already used by “{}”.", other.label));
        }
        rule.label = match self.label.text.trim() {
            "" => format!("{} :{bind_port}", kind_name(self.kind)),
            label => label.to_owned(),
        };
        if issues.is_empty() {
            Ok(rule)
        } else {
            Err(issues)
        }
    }
}

/// Where a rule stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForwardState {
    Stopped,
    Starting,
    Running,
    Failed(String),
}

#[derive(Default)]
pub struct ForwardsUi {
    pub editor: ForwardEditor,
}
