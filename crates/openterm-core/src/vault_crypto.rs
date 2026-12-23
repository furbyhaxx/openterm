use std::collections::HashMap;

use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305, Nonce,
};
use chrono::{DateTime, Utc};
use scrypt::{scrypt, Params};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{model::Tombstone, CoreError, Vault};

const BUNDLE_MAGIC: &[u8; 4] = b"OTV1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const HEADER_LEN: usize = BUNDLE_MAGIC.len() + SALT_LEN + NONCE_LEN;

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, CoreError> {
    let params = Params::new(14, 8, 1, 32).map_err(|e| CoreError::InvalidVault(e.to_string()))?;
    let mut key = Zeroizing::new([0u8; 32]);
    scrypt(passphrase.as_bytes(), salt, &params, key.as_mut())
        .map_err(|e| CoreError::InvalidVault(e.to_string()))?;
    Ok(key)
}

const DEVICE_MAGIC: &[u8; 4] = b"OTD1";

/// Length of the random key that seals files on one device.
pub const DEVICE_KEY_LEN: usize = 32;

/// Makes a fresh random device key.
pub fn generate_device_key() -> Result<Zeroizing<[u8; DEVICE_KEY_LEN]>, CoreError> {
    let mut key = Zeroizing::new([0u8; DEVICE_KEY_LEN]);
    getrandom::getrandom(key.as_mut()).map_err(|e| CoreError::Random(e.to_string()))?;
    Ok(key)
}

/// Seals `plaintext` with a device key (`OTD1 || nonce || ciphertext`). Unlike the portable
/// `OTV1` bundle there is no passphrase and no key derivation, so saving stays cheap.
pub fn seal_with_device_key(
    plaintext: &[u8],
    key: &[u8; DEVICE_KEY_LEN],
) -> Result<Vec<u8>, CoreError> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut nonce).map_err(|e| CoreError::Random(e.to_string()))?;
    let ciphertext = ChaCha20Poly1305::new(key.into())
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: DEVICE_MAGIC,
            },
        )
        .map_err(|_| CoreError::InvalidVault("encryption failed".into()))?;
    let mut out = Vec::with_capacity(DEVICE_MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(DEVICE_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Opens what [`seal_with_device_key`] wrote.
pub fn open_with_device_key(
    sealed: &[u8],
    key: &[u8; DEVICE_KEY_LEN],
) -> Result<Zeroizing<Vec<u8>>, CoreError> {
    let body = sealed
        .strip_prefix(DEVICE_MAGIC)
        .filter(|b| b.len() > NONCE_LEN)
        .ok_or_else(|| CoreError::InvalidVault("missing OTD1 header".into()))?;
    let (nonce, ciphertext) = body.split_at(NONCE_LEN);
    ChaCha20Poly1305::new(key.into())
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad: DEVICE_MAGIC,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| CoreError::DecryptionFailed)
}

/// Encrypts a vault into a portable binary bundle (`OTV1 || salt || nonce || ciphertext`).
pub fn encrypt_vault(vault: &Vault, passphrase: &str) -> Result<Vec<u8>, CoreError> {
    let plaintext = Zeroizing::new(serde_json::to_vec(vault)?);
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut salt).map_err(|e| CoreError::Random(e.to_string()))?;
    getrandom::getrandom(&mut nonce_bytes).map_err(|e| CoreError::Random(e.to_string()))?;

    let key = derive_key(passphrase, &salt)?;
    let cipher = ChaCha20Poly1305::new(key.as_ref().into());
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext.as_slice(),
                aad: BUNDLE_MAGIC,
            },
        )
        .map_err(|_| CoreError::InvalidVault("encryption failed".into()))?;

    let mut out = Vec::with_capacity(HEADER_LEN + ciphertext.len());
    out.extend_from_slice(BUNDLE_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypts an `OTV1` encrypted vault bundle.
pub fn decrypt_vault(bundle: &[u8], passphrase: &str) -> Result<Vault, CoreError> {
    if bundle.len() <= HEADER_LEN || &bundle[..4] != BUNDLE_MAGIC {
        return Err(CoreError::InvalidVault("missing OTV1 header".into()));
    }
    let salt = &bundle[4..4 + SALT_LEN];
    let nonce_bytes = &bundle[4 + SALT_LEN..HEADER_LEN];
    let ciphertext = &bundle[HEADER_LEN..];

    let key = derive_key(passphrase, salt)?;
    let cipher = ChaCha20Poly1305::new(key.as_ref().into());
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                Nonce::from_slice(nonce_bytes),
                Payload {
                    msg: ciphertext,
                    aad: BUNDLE_MAGIC,
                },
            )
            .map_err(|_| CoreError::DecryptionFailed)?,
    );
    let vault: Vault = serde_json::from_slice(&plaintext)?;
    Ok(vault)
}

pub fn export_plaintext_json(vault: &Vault) -> Result<String, CoreError> {
    Ok(serde_json::to_string_pretty(vault)?)
}

pub fn import_plaintext_json(json: &str) -> Result<Vault, CoreError> {
    Ok(serde_json::from_str(json)?)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeReport {
    pub hosts_added: usize,
    pub hosts_updated: usize,
    pub groups_merged: usize,
    pub keys_merged: usize,
    pub identities_merged: usize,
    pub snippets_merged: usize,
    pub forwards_merged: usize,
    /// Server keys the merged vault trusts and the local one did not.
    pub known_hosts_added: usize,
    pub tombstones_applied: usize,
}

fn merge_tombstones(local: &[Tombstone], remote: &[Tombstone]) -> Vec<Tombstone> {
    let mut map: HashMap<(String, Uuid), DateTime<Utc>> = HashMap::new();
    for t in local.iter().chain(remote.iter()) {
        map.entry((t.kind.clone(), t.id))
            .and_modify(|ts| {
                if t.deleted_at > *ts {
                    *ts = t.deleted_at;
                }
            })
            .or_insert(t.deleted_at);
    }
    let mut out: Vec<Tombstone> = map
        .into_iter()
        .map(|((kind, id), deleted_at)| Tombstone {
            kind,
            id,
            deleted_at,
        })
        .collect();
    out.sort_by_key(|t| t.id);
    out
}

fn is_deleted(tombstones: &HashMap<(&str, Uuid), DateTime<Utc>>, kind: &str, id: Uuid, updated_at: DateTime<Utc>) -> bool {
    tombstones
        .get(&(kind, id))
        .is_some_and(|deleted_at| *deleted_at >= updated_at)
}

fn merge_by_id<T: Clone>(
    local: &[T],
    remote: &[T],
    tombstones: &HashMap<(&str, Uuid), DateTime<Utc>>,
    kind: &str,
    id: impl Fn(&T) -> Uuid,
    updated: impl Fn(&T) -> DateTime<Utc>,
) -> (Vec<T>, usize, usize) {
    let mut map: HashMap<Uuid, (T, bool)> = HashMap::new();
    let mut added = 0usize;
    let mut updated_count = 0usize;

    for item in local {
        let item_id = id(item);
        let ts = updated(item);
        if is_deleted(tombstones, kind, item_id, ts) {
            continue;
        }
        map.insert(item_id, (item.clone(), true));
    }

    for item in remote {
        let item_id = id(item);
        let ts = updated(item);
        if is_deleted(tombstones, kind, item_id, ts) {
            continue;
        }
        match map.get_mut(&item_id) {
            Some((existing, _)) => {
                if ts > updated(existing) {
                    *existing = item.clone();
                    updated_count += 1;
                }
            }
            None => {
                map.insert(item_id, (item.clone(), false));
                added += 1;
            }
        }
    }

    let mut out: Vec<T> = map.into_values().map(|(item, _)| item).collect();
    out.sort_by_key(|item| id(item));
    (out, added, updated_count)
}

/// Last-writer-wins per entity with tombstone propagation (for SSH/SFTP vault sync).
pub fn merge_vaults(local: &Vault, remote: &Vault, include_secrets: bool) -> (Vault, MergeReport) {
    let tombstones = merge_tombstones(&local.tombstones, &remote.tombstones);
    let tomb_map: HashMap<(&str, Uuid), DateTime<Utc>> = tombstones
        .iter()
        .map(|t| ((t.kind.as_str(), t.id), t.deleted_at))
        .collect();

    let (groups, ga, gu) = merge_by_id(&local.groups, &remote.groups, &tomb_map, "group", |g| g.id, |g| g.updated_at);
    let (hosts, ha, hu) = merge_by_id(&local.hosts, &remote.hosts, &tomb_map, "host", |h| h.id, |h| h.updated_at);
    let (identities, ia, iu) = if include_secrets {
        merge_by_id(&local.identities, &remote.identities, &tomb_map, "identity", |i| i.id, |i| i.updated_at)
    } else {
        (local.identities.clone(), 0, 0)
    };
    let (keys, ka, ku) = if include_secrets {
        merge_by_id(&local.keys, &remote.keys, &tomb_map, "key", |k| k.id, |k| k.updated_at)
    } else {
        (local.keys.clone(), 0, 0)
    };
    // The same snippet under another id is not a second snippet.
    let remote_snippets: Vec<_> = remote
        .snippets
        .iter()
        .filter(|r| {
            local.snippets.iter().any(|l| l.id == r.id)
                || !local.snippets.iter().any(|l| l.label == r.label && l.script == r.script)
        })
        .cloned()
        .collect();
    let (snippets, sa, su) = merge_by_id(&local.snippets, &remote_snippets, &tomb_map, "snippet", |s| s.id, |s| s.updated_at);
    let (port_forwards, fa, fu) = merge_by_id(&local.port_forwards, &remote.port_forwards, &tomb_map, "forward", |f| f.id, |f| f.updated_at);

    let mut known_map: HashMap<(String, String), crate::KnownHostEntry> = HashMap::new();
    for kh in local.known_hosts.iter().chain(remote.known_hosts.iter()) {
        if is_deleted(&tomb_map, "known_host", kh.id, kh.trusted_at) {
            continue;
        }
        known_map
            .entry((kh.host_pattern.clone(), kh.algorithm.clone()))
            .and_modify(|existing| {
                if kh.trusted_at > existing.trusted_at {
                    *existing = kh.clone();
                }
            })
            .or_insert_with(|| kh.clone());
    }
    let known_hosts: Vec<_> = known_map.into_values().collect();
    let trusted = |k: &crate::KnownHostEntry| {
        local
            .known_hosts
            .iter()
            .any(|l| l.host_pattern == k.host_pattern && l.fingerprint_sha256 == k.fingerprint_sha256)
    };
    let known_hosts_added = known_hosts.iter().filter(|k| !trusted(k)).count();

    // Settings belong to the device.
    let (settings, updated_at) = (local.settings.clone(), local.updated_at.max(remote.updated_at));

    let merged = Vault {
        schema_version: local.schema_version.max(remote.schema_version),
        updated_at,
        groups,
        hosts,
        identities,
        keys,
        known_hosts,
        snippets,
        port_forwards,
        session_logs: local.session_logs.clone(),
        shell_history: merge_history(&local.shell_history, &remote.shell_history),
        sync: local.sync.clone(),
        settings,
        tombstones: tombstones.clone(),
    };

    let report = MergeReport {
        hosts_added: ha,
        hosts_updated: hu,
        groups_merged: ga + gu,
        keys_merged: ka + ku,
        identities_merged: ia + iu,
        snippets_merged: sa + su,
        forwards_merged: fa + fu,
        known_hosts_added,
        tombstones_applied: tombstones.len(),
    };
    (merged, report)
}

fn merge_history(local: &[String], remote: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(local.len() + remote.len());
    for item in local.iter().chain(remote.iter()) {
        if !out.contains(item) {
            out.push(item.clone());
        }
    }
    if out.len() > 200 {
        out.drain(..out.len() - 200);
    }
    out
}
