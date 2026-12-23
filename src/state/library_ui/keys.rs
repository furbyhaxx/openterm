use base64::Engine;
use hobel::TextEdit;
use openterm_core::{Identity, KeyKind, SshKeyRecord};
use uuid::Uuid;

/// The key types a new key can have, each with one line that says when to pick it.
pub const KEY_KINDS: [(KeyKind, &str); 4] = [
    (
        KeyKind::Ed25519,
        "Small and fast. Works on any server from the last ten years. The usual choice.",
    ),
    (
        KeyKind::EcdsaP256,
        "Elliptic-curve key with 256 bits. Use it when a server refuses Ed25519.",
    ),
    (
        KeyKind::EcdsaP384,
        "Elliptic-curve key with 384 bits. Use it when a policy asks for the larger curve.",
    ),
    (
        KeyKind::Rsa,
        "The oldest type, accepted almost everywhere. Takes a few seconds to generate.",
    ),
];

/// What to tell the user about a key type.
pub fn key_kind_note(kind: KeyKind) -> &'static str {
    KEY_KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("", |(_, note)| note)
}

/// The start of a fingerprint, enough to tell keys apart in a list.
pub fn short_fingerprint(fingerprint: &str) -> String {
    let body = fingerprint.strip_prefix("SHA256:").unwrap_or(fingerprint);
    match body.char_indices().nth(10) {
        Some((cut, _)) => format!("SHA256:{}…", &body[..cut]),
        None => fingerprint.to_owned(),
    }
}

/// Whether the private key in `text` needs a passphrase to open.
pub fn key_text_is_protected(text: &str) -> bool {
    let text = text.trim();
    if text.contains("ENCRYPTED") {
        return true;
    }
    if text
        .lines()
        .any(|l| l.strip_prefix("Encryption:").is_some_and(|v| !v.trim().eq_ignore_ascii_case("none")))
    {
        return true;
    }
    let Some(body) = text
        .strip_prefix("-----BEGIN OPENSSH PRIVATE KEY-----")
        .and_then(|b| b.split("-----END").next())
    else {
        return false;
    };
    let packed: String = body.split_whitespace().collect();
    let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(packed) else {
        return false;
    };
    let Some(rest) = raw.strip_prefix(b"openssh-key-v1\0") else {
        return false;
    };
    let Some(len) = rest.get(..4).and_then(|b| <[u8; 4]>::try_from(b).ok()) else {
        return false;
    };
    let len = u32::from_be_bytes(len) as usize;
    rest.get(4..4 + len).is_some_and(|cipher| cipher != b"none")
}

/// Whether a key is made, or brought in from a file or the clipboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyMode {
    #[default]
    Generate,
    Import,
}

/// The new-key page.
pub struct KeyEditor {
    pub mode: KeyMode,
    pub label: TextEdit,
    pub kind: KeyKind,
    pub pem: TextEdit,
    pub passphrase: TextEdit,
    /// The key said it is protected when it was tried, whatever it looks like.
    pub needs_passphrase: bool,
    pub error: Option<String>,
    pub passphrase_error: Option<String>,
    /// The key is being made or opened on a worker thread.
    pub busy: bool,
}

impl Default for KeyEditor {
    fn default() -> Self {
        Self {
            mode: KeyMode::Generate,
            label: TextEdit::default(),
            kind: KeyKind::Ed25519,
            pem: TextEdit::default(),
            passphrase: TextEdit::default(),
            needs_passphrase: false,
            error: None,
            passphrase_error: None,
            busy: false,
        }
    }
}

impl KeyEditor {
    pub fn new(mode: KeyMode) -> Self {
        Self { mode, ..Self::default() }
    }

    /// Typed or pasted something that Back would lose.
    pub fn is_dirty(&self) -> bool {
        !self.label.text.trim().is_empty() || !self.pem.text.trim().is_empty()
    }

    /// A private key from its first to its last line is in the field.
    pub fn holds_whole_key(&self) -> bool {
        let text = self.pem.text.trim();
        text.starts_with("-----BEGIN ") && text.contains("PRIVATE KEY-----") && text.ends_with("-----") && text.lines().count() > 2
            || text.starts_with("PuTTY-User-Key-File-") && text.contains("Private-MAC:")
    }

    /// The passphrase field belongs on the page.
    pub fn asks_passphrase(&self) -> bool {
        self.mode == KeyMode::Import && (self.needs_passphrase || key_text_is_protected(&self.pem.text))
    }
}

/// How far installing a key on a server has come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Deploy {
    #[default]
    Idle,
    Running {
        host: String,
    },
    Added {
        host_id: Uuid,
        host: String,
    },
    AlreadyThere {
        host_id: Uuid,
        host: String,
    },
    Failed {
        host: String,
        reason: String,
    },
}

/// The page of one key.
#[derive(Default)]
pub struct KeyDetail {
    pub id: Uuid,
    pub label: TextEdit,
    pub deploy: Deploy,
    baseline: String,
}

impl KeyDetail {
    pub fn open(key: &SshKeyRecord) -> Self {
        Self {
            id: key.id,
            label: TextEdit::new(&key.label),
            deploy: Deploy::Idle,
            baseline: key.label.clone(),
        }
    }

    /// The new name, when it is not the saved one.
    pub fn renamed(&self) -> Option<&str> {
        let label = self.label.text.trim();
        (!label.is_empty() && label != self.baseline).then_some(label)
    }

    /// The page now holds what is saved.
    pub fn mark_saved(&mut self) {
        self.baseline = self.label.text.trim().to_owned();
    }

    pub fn is_dirty(&self) -> bool {
        self.label.text.trim() != self.baseline
    }
}

/// The page that makes or changes a login: a user name with a password, a key or both.
#[derive(Default)]
pub struct LoginEditor {
    pub existing: Option<Uuid>,
    pub label: TextEdit,
    pub username: TextEdit,
    pub password: TextEdit,
    pub key_id: Option<Uuid>,
    pub error: Option<String>,
    baseline: String,
}

impl LoginEditor {
    pub fn new(existing: Option<&Identity>) -> Self {
        let mut me = match existing {
            Some(i) => Self {
                existing: Some(i.id),
                label: TextEdit::new(&i.label),
                username: TextEdit::new(&i.username),
                password: TextEdit::new(i.password.as_deref().unwrap_or("")),
                key_id: i.key_id,
                ..Self::default()
            },
            None => Self::default(),
        };
        me.baseline = me.snapshot();
        me
    }

    fn snapshot(&self) -> String {
        format!(
            "{}\u{1}{}\u{1}{}\u{1}{:?}",
            self.label.text, self.username.text, self.password.text, self.key_id
        )
    }

    pub fn is_dirty(&self) -> bool {
        self.snapshot() != self.baseline
    }
}

#[derive(Default)]
pub struct KeysUi {
    pub editor: KeyEditor,
    pub detail: KeyDetail,
    pub login: LoginEditor,
    pub known_search: TextEdit,
}
