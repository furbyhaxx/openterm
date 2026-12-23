//! The calls into `openterm-ssh` that the key screens make, in one place: making a key, opening
//! one from text and installing one on a server.

use std::fmt;

use openterm_core::{KeyKind, SshKeyRecord};
use openterm_ssh::{SshConnectSpec, SshError};
use openterm_zellij::shell_quote;

/// Why a private key could not be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportFailure {
    PassphraseNeeded,
    WrongPassphrase,
    Other(String),
}

impl ImportFailure {
    fn from_message(message: &str) -> Self {
        if message.contains("protected by a passphrase") {
            Self::PassphraseNeeded
        } else if message.contains("does not open the key") {
            Self::WrongPassphrase
        } else {
            Self::Other(message.to_owned())
        }
    }
}

/// A new key pair. RSA takes seconds, so call this off the UI thread.
pub fn generate_key(label: &str, kind: KeyKind) -> Result<SshKeyRecord, SshError> {
    openterm_ssh::generate_keypair(label, kind).map(|generated| generated.record)
}

/// The key in `text` as a vault record. Opening a protected key is slow, so call this off the UI
/// thread.
pub fn import_key(label: &str, text: &str, passphrase: Option<&str>) -> Result<SshKeyRecord, ImportFailure> {
    openterm_ssh::import_key_pem(label, text, passphrase)
        .map_err(|e| ImportFailure::from_message(&e.to_string()))
}

/// What installing a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deployed {
    Added,
    AlreadyThere,
}

/// Why a key could not be installed.
#[derive(Debug)]
pub enum DeployError {
    NotAPublicKey,
    Ssh(SshError),
    Refused,
}

impl fmt::Display for DeployError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAPublicKey => f.write_str("This is not a public key."),
            Self::Ssh(e) => e.fmt(f),
            Self::Refused => f.write_str(
                "The server did not accept the change to its authorized keys. Its shell may be restricted.",
            ),
        }
    }
}

/// Adds `public_key` (one `authorized_keys` line) to the account `spec` signs in to, unless it is
/// there already.
pub async fn deploy_key(spec: SshConnectSpec, public_key: String) -> Result<Deployed, DeployError> {
    const SCRIPT: &str = r#"umask 077; d="${HOME}/.ssh"; f="$d/authorized_keys"; mkdir -p "$d" && chmod 700 "$d" && touch "$f" && chmod 600 "$f" || exit 21
if grep -qF -- "$1" "$f"; then echo OPENTERM_PRESENT; exit 0; fi
if [ -s "$f" ] && [ "$(tail -c1 "$f" | wc -l)" -eq 0 ]; then printf '\n' >> "$f"; fi
printf '%s\n' "$2" >> "$f" || exit 23
echo OPENTERM_ADDED"#;
    let line = public_key.trim();
    let blob = line
        .split_whitespace()
        .nth(1)
        .filter(|_| !line.contains('\n'))
        .ok_or(DeployError::NotAPublicKey)?;
    let command = format!("sh -c {} sh {} {}", shell_quote(SCRIPT), shell_quote(blob), shell_quote(line));
    let out = openterm_ssh::exec_once(&spec, &command).await.map_err(DeployError::Ssh)?;
    if out.contains("OPENTERM_PRESENT") {
        Ok(Deployed::AlreadyThere)
    } else if out.contains("OPENTERM_ADDED") {
        Ok(Deployed::Added)
    } else {
        Err(DeployError::Refused)
    }
}
