use std::path::{Path, PathBuf};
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

#[derive(Clone, Debug)]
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

impl russh::client::Handler for HostKeyChecker {
    type Error = russh::Error;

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
                if tx.send((info, resp_tx)).await.is_ok() {
                    if let Ok(verdict) = resp_rx.await {
                        return Ok(verdict != HostKeyVerdict::Reject);
                    }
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
            if tx.send((info, resp_tx)).await.is_ok() {
                if let Ok(verdict) = resp_rx.await {
                    return Ok(verdict != HostKeyVerdict::Reject);
                }
            }
            return Ok(false);
        }

        // Fail closed when no interactive prompt channel is wired and auto_trust_unknown is false.
        Ok(false)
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
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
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

/// Parses an OpenSSH/PEM private key into a vault [`SshKeyRecord`].
pub fn import_key_pem(
    label: impl Into<String>,
    pem: &str,
    passphrase: Option<&str>,
) -> Result<SshKeyRecord, SshError> {
    let key = decode_secret_key(pem, passphrase)
        .map_err(|e| SshError::Ssh(format!("invalid SSH private key: {e}")))?;
    let public_key = key.public_key();
    let kind = match key.algorithm() {
        Algorithm::Ed25519 => KeyKind::Ed25519,
        Algorithm::Ecdsa { curve } => match curve {
            ssh_key::EcdsaCurve::NistP256 => KeyKind::EcdsaP256,
            ssh_key::EcdsaCurve::NistP384 => KeyKind::EcdsaP384,
            _ => KeyKind::Unknown,
        },
        Algorithm::Rsa { .. } => KeyKind::Rsa,
        _ => KeyKind::Unknown,
    };
    let fingerprint_sha256 = public_key.fingerprint(HashAlg::Sha256).to_string();
    let public_key_openssh = public_key
        .to_openssh()
        .map_err(|e| SshError::Ssh(e.to_string()))?;
    Ok(SshKeyRecord {
        id: Uuid::new_v4(),
        label: label.into(),
        kind,
        fingerprint_sha256,
        public_key_openssh,
        private_key_pem: Some(pem.to_owned()),
        passphrase: passphrase.map(str::to_owned),
        certificate_openssh: None,
        source_path: None,
        updated_at: Utc::now(),
    })
}

pub struct GeneratedKey {
    pub record: SshKeyRecord,
}

/// Generates a new OpenSSH keypair (`Ed25519`, `ECDSA P-256`, `ECDSA P-384`, or `RSA`).
pub fn generate_keypair(label: impl Into<String>, kind: KeyKind) -> Result<GeneratedKey, SshError> {
    let label = label.into();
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
    let mut rng = ssh_key::rand_core::UnwrapErr(SysRng);
    let private_key = match kind {
        KeyKind::Ed25519 | KeyKind::Unknown | KeyKind::Mldsa44Ed25519 => {
            PrivateKey::random(&mut rng, Algorithm::Ed25519)
                .map_err(|e| SshError::Ssh(e.to_string()))?
        }
        KeyKind::EcdsaP256 => PrivateKey::random(
            &mut rng,
            Algorithm::Ecdsa {
                curve: ssh_key::EcdsaCurve::NistP256,
            },
        )
        .map_err(|e| SshError::Ssh(e.to_string()))?,
        KeyKind::EcdsaP384 => PrivateKey::random(
            &mut rng,
            Algorithm::Ecdsa {
                curve: ssh_key::EcdsaCurve::NistP384,
            },
        )
        .map_err(|e| SshError::Ssh(e.to_string()))?,
        KeyKind::Rsa => PrivateKey::random(&mut rng, Algorithm::Rsa { hash: None })
            .map_err(|e| SshError::Ssh(e.to_string()))?,
    };
    let public_key = private_key.public_key();
    let fingerprint = public_key.fingerprint(HashAlg::Sha256).to_string();
    let public_openssh = public_key
        .to_openssh()
        .map_err(|e| SshError::Ssh(e.to_string()))?;
    let private_pem = private_key
        .to_openssh(ssh_key::LineEnding::LF)
        .map_err(|e| SshError::Ssh(e.to_string()))?
        .to_string();
    Ok(GeneratedKey {
        record: SshKeyRecord {
            id: Uuid::new_v4(),
            label,
            kind: match kind {
                KeyKind::Mldsa44Ed25519 => KeyKind::Ed25519,
                other => other,
            },
            fingerprint_sha256: fingerprint,
            public_key_openssh: public_openssh,
            private_key_pem: Some(private_pem),
            passphrase: None,
            certificate_openssh: None,
            source_path: None,
            updated_at: Utc::now(),
        },
    })
}

/// Loads local desktop `~/.ssh/id_*` keys (best-effort; skips unreadable/encrypted files).
pub fn load_default_local_keys() -> Vec<SshKeyRecord> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let ssh_dir = Path::new(&home).join(".ssh");
    let mut out = Vec::new();
    for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
        let p = ssh_dir.join(name);
        if !p.is_file() {
            continue;
        }
        let pub_path = ssh_dir.join(format!("{name}.pub"));
        let pub_text = std::fs::read_to_string(&pub_path).ok().unwrap_or_default();
        let fp = if !pub_text.is_empty() {
            public_key_fingerprint_sha256(&pub_text).unwrap_or_default()
        } else {
            String::new()
        };
        let kind = match name {
            "id_ed25519" => KeyKind::Ed25519,
            "id_ecdsa" => KeyKind::EcdsaP256,
            "id_rsa" => KeyKind::Rsa,
            _ => KeyKind::Unknown,
        };
        out.push(SshKeyRecord {
            id: Uuid::new_v4(),
            label: format!("~/.ssh/{name}"),
            kind,
            fingerprint_sha256: fp,
            public_key_openssh: pub_text.trim().to_owned(),
            private_key_pem: None,
            passphrase: None,
            certificate_openssh: None,
            source_path: Some(p.to_string_lossy().into_owned()),
            updated_at: Utc::now(),
        });
    }
    out
}
