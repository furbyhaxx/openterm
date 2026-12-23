use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use openterm_core::{KeyKind, KnownHostEntry, SshKeyRecord};
use russh::keys::{
    decode_secret_key, load_secret_key, ssh_key, Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg,
    PublicKey,
};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use crate::SshError;

#[derive(Clone, Debug, Default)]
pub struct HostKeyPromptInfo {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint_sha256: String,
    pub public_key_base64: String,
    pub previous_fingerprint: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKeyVerdict {
    TrustOnce,
    TrustAndRemember,
    Reject,
}

pub struct HostKeyChecker {
    pub host: String,
    pub port: u16,
    pub known_hosts: Vec<KnownHostEntry>,
    pub prompt_tx: Option<
        mpsc::Sender<(HostKeyPromptInfo, oneshot::Sender<HostKeyVerdict>)>,
    >,
    pub banner_tx: Option<mpsc::Sender<String>>,
    pub auto_trust_unknown: bool,
    pub(crate) remote: Option<crate::forward::RemoteListener>,
    /// Answers the server's agent requests from the agent behind `$SSH_AUTH_SOCK`.
    pub forward_agent: bool,
}

impl HostKeyChecker {
    pub fn host_key_pattern(&self) -> String {
        if self.port == 22 {
            self.host.clone()
        } else {
            format!("[{}]:{}", self.host, self.port)
        }
    }

    pub fn lookup(&self, algorithm: &str) -> Option<&KnownHostEntry> {
        let pat = self.host_key_pattern();
        self.known_hosts.iter().find(|k| {
            (k.host_pattern == pat
                || k.host_pattern == self.host
                || k.host_pattern
                    .split(',')
                    .any(|p| p == pat || p == self.host))
                && (k.algorithm == algorithm || algorithm.is_empty())
        })
    }
}

// russh accepts these server-initiated channels by default. OpenTerm requests none of them;
// the agent channel has its own handler below because a terminal can ask for it.
macro_rules! reject_channel {
    ($method:ident $(, $field:ty)*) => {
        async fn $method(
            &mut self,
            _: russh::Channel<russh::client::Msg>,
            $(_: $field,)*
            reply: russh::client::ChannelOpenHandle,
            _: &mut russh::client::Session,
        ) -> Result<(), Self::Error> {
            reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
            Ok(())
        }
    };
}

impl russh::client::Handler for HostKeyChecker {
    type Error = russh::Error;

    reject_channel!(server_channel_open_session);
    reject_channel!(server_channel_open_x11, &str, u32);
    reject_channel!(server_channel_open_direct_tcpip, &str, u32, &str, u32);
    reject_channel!(server_channel_open_direct_streamlocal, &str);
    reject_channel!(server_channel_open_forwarded_streamlocal, &str);

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<russh::client::Msg>,
        connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: russh::client::ChannelOpenHandle,
        _session: &mut russh::client::Session,
    ) -> Result<(), Self::Error> {
        // Dropping an unmatched or excess request rejects it without blocking the SSH reader.
        if let Some(listener) = &self.remote {
            listener.offer(connected_address, connected_port, channel, reply);
        }
        Ok(())
    }

    async fn check_server_key(
        &mut self,
        server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let server_public_key = server_public_key.public_key();
        let fingerprint = server_public_key.fingerprint(HashAlg::Sha256).to_string();
        let algorithm = server_public_key.algorithm().to_string();
        let public_key_base64 = server_public_key
            .to_openssh()
            .ok()
            .and_then(|s| s.split_whitespace().nth(1).map(str::to_owned))
            .unwrap_or_default();

        if let Some(existing) = self.lookup(&algorithm) {
            if existing.fingerprint_sha256 == fingerprint {
                return Ok(true);
            }
            if let Some(tx) = &self.prompt_tx {
                let (resp_tx, resp_rx) = oneshot::channel();
                let info = HostKeyPromptInfo {
                    host: self.host.clone(),
                    port: self.port,
                    algorithm,
                    fingerprint_sha256: fingerprint,
                    public_key_base64,
                    previous_fingerprint: Some(existing.fingerprint_sha256.clone()),
                };
                if tx.send((info, resp_tx)).await.is_ok()
                    && let Ok(verdict) = resp_rx.await {
                        return Ok(verdict != HostKeyVerdict::Reject);
                    }
            }
            return Ok(false);
        }

        if self.auto_trust_unknown {
            return Ok(true);
        }

        if let Some(tx) = &self.prompt_tx {
            let (resp_tx, resp_rx) = oneshot::channel();
            let info = HostKeyPromptInfo {
                host: self.host.clone(),
                port: self.port,
                algorithm,
                fingerprint_sha256: fingerprint,
                public_key_base64,
                previous_fingerprint: None,
            };
            if tx.send((info, resp_tx)).await.is_ok()
                && let Ok(verdict) = resp_rx.await {
                    return Ok(verdict != HostKeyVerdict::Reject);
                }
            return Ok(false);
        }

        // Fail closed when no interactive prompt channel is wired and auto_trust_unknown is false.
        Ok(false)
    }

    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<russh::client::Msg>,
        reply: russh::client::ChannelOpenHandle,
        _session: &mut russh::client::Session,
    ) -> Result<(), Self::Error> {
        let socket = self.forward_agent.then(|| std::env::var_os("SSH_AUTH_SOCK")).flatten();
        let Some(socket) = socket else {
            reply.reject(russh::ChannelOpenFailure::AdministrativelyProhibited).await;
            return Ok(());
        };
        match tokio::net::UnixStream::connect(socket).await {
            Ok(mut agent) => {
                reply.accept().await;
                tokio::spawn(async move {
                    let mut stream = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut agent, &mut stream).await;
                });
            }
            Err(_) => reply.reject(russh::ChannelOpenFailure::ConnectFailed).await,
        }
        Ok(())
    }

    async fn auth_banner(
        &mut self,
        banner: &str,
        _session: &mut russh::client::Session,
    ) -> Result<(), Self::Error> {
        if let Some(tx) = &self.banner_tx {
            let _ = tx.send(banner.to_owned()).await;
        }
        Ok(())
    }
}

pub fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    PathBuf::from(path)
}

pub fn load_ssh_key(
    pem_or_path: &str,
    passphrase: Option<&str>,
    is_path: bool,
) -> Result<PrivateKeyWithHashAlg, SshError> {
    let key: PrivateKey = if is_path {
        let p = expand_tilde(pem_or_path);
        load_secret_key(&p, passphrase).map_err(|e| SshError::Ssh(format!("{}: {e}", p.display())))?
    } else {
        decode_secret_key(pem_or_path, passphrase).map_err(|e| SshError::Ssh(e.to_string()))?
    };
    let hash_alg = match key.algorithm() {
        Algorithm::Rsa { .. } => Some(HashAlg::Sha512),
        _ => None,
    };
    Ok(PrivateKeyWithHashAlg::new(Arc::new(key), hash_alg))
}

pub fn public_key_fingerprint_sha256(openssh_pub: &str) -> Result<String, SshError> {
    let pk = PublicKey::from_openssh(openssh_pub.trim())
        .map_err(|e| SshError::Ssh(e.to_string()))?;
    Ok(pk.fingerprint(HashAlg::Sha256).to_string())
}

pub(crate) fn key_kind(algorithm: &Algorithm) -> KeyKind {
    match algorithm {
        Algorithm::Ed25519 => KeyKind::Ed25519,
        Algorithm::Ecdsa { curve } => match curve {
            ssh_key::EcdsaCurve::NistP256 => KeyKind::EcdsaP256,
            ssh_key::EcdsaCurve::NistP384 => KeyKind::EcdsaP384,
            _ => KeyKind::Unknown,
        },
        Algorithm::Rsa { .. } => KeyKind::Rsa,
        _ => KeyKind::Unknown,
    }
}

/// Why a private key could not be imported or unlocked.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum KeyImportError {
    /// The key is encrypted and no passphrase was given.
    #[error("this key is protected by a passphrase")]
    PassphraseNeeded,
    /// A passphrase was given and it does not open the key.
    #[error("that passphrase does not open the key")]
    WrongPassphrase,
    /// The text is not a key OpenTerm can use. The text says why in plain words.
    #[error("{0}")]
    Unsupported(String),
}

/// How an imported key that has a passphrase is kept in the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyStorage {
    /// Store the key without its passphrase. The vault itself is encrypted.
    Decrypted,
    /// Store the key as given, together with its passphrase.
    KeepPassphrase,
}

/// What a freshly generated key is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySpec {
    /// Ed25519: small, fast, the usual choice.
    Ed25519,
    /// ECDSA on the NIST P-256 curve.
    EcdsaP256,
    /// ECDSA on the NIST P-384 curve.
    EcdsaP384,
    /// RSA with a 3072 bit modulus.
    Rsa3072,
    /// RSA with a 4096 bit modulus.
    Rsa4096,
}

impl KeySpec {
    /// Every choice, in the order a picker shows them.
    pub const ALL: [Self; 5] = [Self::Ed25519, Self::EcdsaP256, Self::EcdsaP384, Self::Rsa3072, Self::Rsa4096];

    /// The vault's name for the key type.
    pub fn kind(self) -> KeyKind {
        match self {
            Self::Ed25519 => KeyKind::Ed25519,
            Self::EcdsaP256 => KeyKind::EcdsaP256,
            Self::EcdsaP384 => KeyKind::EcdsaP384,
            Self::Rsa3072 | Self::Rsa4096 => KeyKind::Rsa,
        }
    }

    /// A name for a picker, such as `RSA 3072`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ed25519 => "Ed25519",
            Self::EcdsaP256 => "ECDSA P-256",
            Self::EcdsaP384 => "ECDSA P-384",
            Self::Rsa3072 => "RSA 3072",
            Self::Rsa4096 => "RSA 4096",
        }
    }

    fn from_kind(kind: KeyKind) -> Self {
        match kind {
            KeyKind::Ed25519 | KeyKind::Unknown | KeyKind::Mldsa44Ed25519 => Self::Ed25519,
            KeyKind::EcdsaP256 => Self::EcdsaP256,
            KeyKind::EcdsaP384 => Self::EcdsaP384,
            KeyKind::Rsa => Self::Rsa4096,
        }
    }
}

/// Whether `text` is an encrypted private key in any supported format.
fn is_encrypted_key(text: &str) -> bool {
    if text.contains("ENCRYPTED PRIVATE KEY") || text.contains("ENCRYPTED") && text.contains("Proc-Type") {
        return true;
    }
    if text.trim_start().starts_with("PuTTY-User-Key-File-") {
        return text
            .lines()
            .find_map(|l| l.strip_prefix("Encryption:"))
            .is_some_and(|v| !v.trim().eq_ignore_ascii_case("none"));
    }
    PrivateKey::from_openssh(text.trim()).is_ok_and(|k| k.is_encrypted())
}

fn decode_private_key(text: &str, passphrase: Option<&str>) -> Result<PrivateKey, KeyImportError> {
    let passphrase = passphrase.filter(|p| !p.is_empty());
    let encrypted = is_encrypted_key(text);
    if encrypted && passphrase.is_none() {
        return Err(KeyImportError::PassphraseNeeded);
    }
    decode_secret_key(text.trim(), passphrase).map_err(|e| match &e {
        russh::keys::Error::KeyIsEncrypted => KeyImportError::PassphraseNeeded,
        russh::keys::Error::UnsupportedKeyType { key_type_string, .. } => {
            KeyImportError::Unsupported(format!("{key_type_string} keys are not supported"))
        }
        russh::keys::Error::UnknownAlgorithm(_) => KeyImportError::Unsupported("this key uses an unknown algorithm".into()),
        _ if encrypted => KeyImportError::WrongPassphrase,
        russh::keys::Error::CouldNotReadKey => KeyImportError::Unsupported(
            "this is not a private key in OpenSSH, PEM, PKCS#8 or PuTTY format".into(),
        ),
        other => KeyImportError::Unsupported(other.to_string()),
    })
}

/// Parses a private key (OpenSSH, PEM, PKCS#8 or PuTTY `.ppk`) into a vault [`SshKeyRecord`] that
/// keeps the passphrase next to the key. See [`import_key_pem_as`] to drop it.
pub fn import_key_pem(
    label: impl Into<String>,
    pem: &str,
    passphrase: Option<&str>,
) -> Result<SshKeyRecord, KeyImportError> {
    import_key_pem_as(label, pem, passphrase, KeyStorage::KeepPassphrase)
}

/// Like [`import_key_pem`], with the choice of how a protected key is stored. An encrypted key
/// reports [`KeyImportError::PassphraseNeeded`] or [`KeyImportError::WrongPassphrase`] so a
/// caller can ask for the passphrase and try again.
pub fn import_key_pem_as(
    label: impl Into<String>,
    pem: &str,
    passphrase: Option<&str>,
    storage: KeyStorage,
) -> Result<SshKeyRecord, KeyImportError> {
    let key = decode_private_key(pem, passphrase)?;
    let passphrase = passphrase.filter(|p| !p.is_empty());
    let protected = is_encrypted_key(pem);
    let (private_key_pem, kept_passphrase) = match (protected, storage) {
        (true, KeyStorage::Decrypted) => (private_text(&key, None)?, None),
        (true, KeyStorage::KeepPassphrase) => (pem.to_owned(), passphrase.map(str::to_owned)),
        (false, _) => (pem.to_owned(), None),
    };
    Ok(record_for(label.into(), &key, private_key_pem, kept_passphrase))
}

fn record_for(label: String, key: &PrivateKey, private_key_pem: String, passphrase: Option<String>) -> SshKeyRecord {
    let public_key = key.public_key();
    SshKeyRecord {
        id: Uuid::new_v4(),
        label,
        kind: key_kind(&key.algorithm()),
        fingerprint_sha256: public_key.fingerprint(HashAlg::Sha256).to_string(),
        public_key_openssh: public_key.to_openssh().unwrap_or_default(),
        private_key_pem: Some(private_key_pem),
        passphrase,
        certificate_openssh: None,
        source_path: None,
        updated_at: Utc::now(),
    }
}

struct SysRng;

impl ssh_key::rand_core::TryRng for SysRng {
    type Error = std::io::Error;
    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut b = [0u8; 4];
        getrandom::getrandom(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(u32::from_le_bytes(b))
    }
    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut b = [0u8; 8];
        getrandom::getrandom(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(u64::from_le_bytes(b))
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Self::Error> {
        getrandom::getrandom(dest).map_err(|e| std::io::Error::other(e.to_string()))
    }
}
impl ssh_key::rand_core::TryCryptoRng for SysRng {}

/// The OpenSSH text of `key`, encrypted with `passphrase` when one is given.
fn private_text(key: &PrivateKey, passphrase: Option<&str>) -> Result<String, KeyImportError> {
    let unsupported = |e: ssh_key::Error| KeyImportError::Unsupported(e.to_string());
    let key = match passphrase.filter(|p| !p.is_empty()) {
        Some(pass) => key.encrypt(&mut SysRng, pass).map_err(unsupported)?,
        None => key.clone(),
    };
    Ok(key.to_openssh(ssh_key::LineEnding::LF).map_err(unsupported)?.to_string())
}

/// Opens the key stored in `record`, with `current` or else the passphrase the record keeps.
fn unlock(record: &SshKeyRecord, current: Option<&str>) -> Result<PrivateKey, KeyImportError> {
    let Some(text) = record.private_key_pem.as_deref() else {
        return Err(KeyImportError::Unsupported("this entry has no private key".into()));
    };
    decode_private_key(text, current.or(record.passphrase.as_deref()))
}

/// The private key of `record` as OpenSSH text, encrypted with `new_passphrase` or, when that is
/// `None`, unencrypted. `current` opens a key whose passphrase the record does not keep. The
/// record is not changed.
pub fn export_private_key(
    record: &SshKeyRecord,
    current: Option<&str>,
    new_passphrase: Option<&str>,
) -> Result<String, KeyImportError> {
    private_text(&unlock(record, current)?, new_passphrase)
}

/// Re-protects the key of `record`: with `new_passphrase` it is stored encrypted and the vault
/// keeps the passphrase; with `None` it is stored unencrypted. `current` opens a key whose
/// passphrase the record does not keep. Returns the updated record.
pub fn change_key_passphrase(
    record: &SshKeyRecord,
    current: Option<&str>,
    new_passphrase: Option<&str>,
) -> Result<SshKeyRecord, KeyImportError> {
    let key = unlock(record, current)?;
    let new_passphrase = new_passphrase.filter(|p| !p.is_empty());
    Ok(SshKeyRecord {
        private_key_pem: Some(private_text(&key, new_passphrase)?),
        passphrase: new_passphrase.map(str::to_owned),
        updated_at: Utc::now(),
        ..record.clone()
    })
}

pub struct GeneratedKey {
    pub record: SshKeyRecord,
}

/// Generates a new OpenSSH keypair (`Ed25519`, `ECDSA P-256`, `ECDSA P-384`, or `RSA`) without a
/// comment. RSA keys have 4096 bits; see [`generate_key`] for the other choices.
pub fn generate_keypair(label: impl Into<String>, kind: KeyKind) -> Result<GeneratedKey, SshError> {
    generate_key(label, "", KeySpec::from_kind(kind))
}

/// Generates a new unencrypted OpenSSH keypair. `comment` ends up in the public key line, where
/// `ssh-keygen -C` puts it. RSA 4096 takes several seconds on a phone.
pub fn generate_key(label: impl Into<String>, comment: &str, spec: KeySpec) -> Result<GeneratedKey, SshError> {
    let label = label.into();
    let mut rng = ssh_key::rand_core::UnwrapErr(SysRng);
    let ssh_err = |e: ssh_key::Error| SshError::Ssh(e.to_string());
    let mut private_key = match spec {
        KeySpec::Ed25519 => PrivateKey::random(&mut rng, Algorithm::Ed25519).map_err(ssh_err)?,
        KeySpec::EcdsaP256 => PrivateKey::random(&mut rng, Algorithm::Ecdsa { curve: ssh_key::EcdsaCurve::NistP256 }).map_err(ssh_err)?,
        KeySpec::EcdsaP384 => PrivateKey::random(&mut rng, Algorithm::Ecdsa { curve: ssh_key::EcdsaCurve::NistP384 }).map_err(ssh_err)?,
        KeySpec::Rsa3072 | KeySpec::Rsa4096 => {
            let bits = if spec == KeySpec::Rsa3072 { 3072 } else { 4096 };
            let pair = ssh_key::private::RsaKeypair::random(&mut rng, bits).map_err(ssh_err)?;
            PrivateKey::new(ssh_key::private::KeypairData::from(pair), "").map_err(ssh_err)?
        }
    };
    private_key.set_comment(comment);
    let private_pem = private_key
        .to_openssh(ssh_key::LineEnding::LF)
        .map_err(ssh_err)?
        .to_string();
    let mut record = record_for(label, &private_key, private_pem, None);
    record.kind = spec.kind();
    Ok(GeneratedKey { record })
}
