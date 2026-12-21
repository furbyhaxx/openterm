//! Importing hosts, keys, known hosts and vault bundles found on another machine.
//!
//! The source is described by [`ImportSource`] (what the discovery found and the user ticked);
//! [`preview_import`] and [`apply_import`] share one code path, so what the review step shows is
//! what the import then does.

use uuid::Uuid;

use crate::{
    config_to_hosts, expand_remote_path, merge_vaults, parse_known_hosts, Host, MergeReport,
    SshKeyRecord, Vault,
};

/// Key file names OpenSSH tries without an `IdentityFile`, most preferred first.
const DEFAULT_KEY_NAMES: [&str; 3] = ["id_ed25519", "id_ecdsa", "id_rsa"];

/// A private key the user chose to import, already parsed.
#[derive(Clone, Debug)]
pub struct ImportKey {
    /// Where the key file lives on the source machine.
    pub remote_path: String,
    pub record: SshKeyRecord,
}

/// A decrypted vault bundle the user chose to import.
#[derive(Clone, Debug)]
pub struct ImportVault {
    pub label: String,
    pub vault: Vault,
}

/// Everything the user ticked on the source machine.
#[derive(Clone, Debug, Default)]
pub struct ImportSource {
    /// Home directory on the source machine; `~` in `IdentityFile` paths resolves against it.
    pub home: String,
    /// `~/.ssh/config` with its `Include` files already spliced in.
    pub config: Option<String>,
    pub known_hosts: Option<String>,
    pub keys: Vec<ImportKey>,
    /// Key files on the source machine that were not picked, as `(remote path, fingerprint)`.
    /// A host is still linked to one of them when the keychain already holds that key.
    pub other_keys: Vec<(String, String)>,
    pub vaults: Vec<ImportVault>,
    /// Keep an `IdentityFile` path that matches no imported key. True only when the source is
    /// this very machine, where the path still points at a real file.
    pub keep_identity_paths: bool,
}

/// Which parts of an [`ImportSource`] the user wants.
#[derive(Clone, Debug)]
pub struct ImportChoice {
    pub hosts: bool,
    pub forwards: bool,
    pub known_hosts: bool,
    pub keys: bool,
    /// One entry per [`ImportSource::vaults`].
    pub vaults: Vec<bool>,
    /// Merge saved keys and passwords of the vault bundles too.
    pub include_secrets: bool,
}

impl ImportChoice {
    /// Everything on.
    pub fn all(source: &ImportSource) -> Self {
        Self {
            hosts: true,
            forwards: true,
            known_hosts: true,
            keys: true,
            vaults: vec![true; source.vaults.len()],
            include_secrets: true,
        }
    }
}

/// What an import added (or, for a preview, would add).
#[derive(Clone, Debug, Default)]
pub struct ImportSummary {
    /// Labels of the hosts added from the SSH config.
    pub hosts: Vec<String>,
    /// Config hosts skipped because the vault already has one with that label and hostname.
    pub hosts_existing: usize,
    pub forwards: usize,
    pub known_hosts: usize,
    pub known_hosts_existing: usize,
    /// `known_hosts` lines with hashed hostnames; they cannot be matched, so they are skipped.
    pub known_hosts_hashed: usize,
    /// Labels of the keys added to the keychain.
    pub keys: Vec<String>,
    /// Keys whose fingerprint the keychain already holds.
    pub keys_existing: usize,
    /// Merge counts per imported vault bundle, by label.
    pub vault_merges: Vec<(String, MergeReport)>,
}

impl ImportSummary {
    /// Number of things added; vault merges count their added and updated hosts and the rest.
    pub fn total(&self) -> usize {
        self.hosts.len()
            + self.forwards
            + self.known_hosts
            + self.keys.len()
            + self
                .vault_merges
                .iter()
                .map(|(_, r)| {
                    r.hosts_added
                        + r.hosts_updated
                        + r.groups_merged
                        + r.keys_merged
                        + r.identities_merged
                        + r.snippets_merged
                        + r.forwards_merged
                })
                .sum::<usize>()
    }
}

/// What [`apply_import`] would do to `vault`, without touching it.
pub fn preview_import(vault: &Vault, source: &ImportSource) -> ImportSummary {
    apply_import(&mut vault.clone(), source, &ImportChoice::all(source))
}

/// Applies the chosen parts of `source` to `vault`: keys first, then vault bundles, then the
/// hosts, forwards and known hosts from the config.
pub fn apply_import(vault: &mut Vault, source: &ImportSource, choice: &ImportChoice) -> ImportSummary {
    let mut summary = ImportSummary::default();

    for key in &source.keys {
        if vault
            .keys
            .iter()
            .any(|k| k.fingerprint_sha256 == key.record.fingerprint_sha256)
        {
            summary.keys_existing += 1;
        } else if choice.keys {
            summary.keys.push(key.record.label.clone());
            vault.keys.push(key.record.clone());
        }
    }

    for (i, bundle) in source.vaults.iter().enumerate() {
        if choice.vaults.get(i).copied().unwrap_or(false) {
            let (merged, report) = merge_vaults(vault, &bundle.vault, choice.include_secrets);
            *vault = merged;
            summary.vault_merges.push((bundle.label.clone(), report));
        }
    }

    if let Some(config) = &source.config {
        import_config(vault, source, config, choice, &mut summary);
    }

    if choice.known_hosts
        && let Some(raw) = &source.known_hosts
    {
        import_known_hosts(vault, raw, &mut summary);
    }
    summary
}

fn import_config(
    vault: &mut Vault,
    source: &ImportSource,
    config: &str,
    choice: &ImportChoice,
    summary: &mut ImportSummary,
) {
    let key_ids = imported_key_paths(vault, source);
    let default_key = DEFAULT_KEY_NAMES.iter().find_map(|name| {
        let wanted = expand_remote_path(&format!("~/.ssh/{name}"), &source.home);
        key_ids.iter().find(|(p, _)| *p == wanted).map(|(_, id)| *id)
    });

    let (hosts, forwards) = config_to_hosts(config);
    let mut added = Vec::new();
    let mut skipped_ids = Vec::new();
    for mut host in hosts {
        let exists = vault
            .hosts
            .iter()
            .any(|h| h.label == host.label && h.hostname == host.hostname);
        if exists {
            summary.hosts_existing += 1;
            skipped_ids.push(host.id);
        } else if choice.hosts {
            link_identity(&mut host, source, &key_ids, default_key);
            added.push(host);
        } else {
            skipped_ids.push(host.id);
        }
    }

    link_jump_hosts(&mut added, &vault.hosts);
    summary.hosts = added.iter().map(|h| h.label.clone()).collect();
    vault.hosts.extend(added);

    if choice.forwards {
        for rule in forwards {
            if !skipped_ids.contains(&rule.host_id) {
                summary.forwards += 1;
                vault.port_forwards.push(rule);
            }
        }
    }
}

/// `(absolute path on the source machine, keychain key id)` for every source key the keychain
/// now holds, whether it was just added or already there.
fn imported_key_paths(vault: &Vault, source: &ImportSource) -> Vec<(String, Uuid)> {
    let picked = source
        .keys
        .iter()
        .map(|k| (k.remote_path.as_str(), k.record.fingerprint_sha256.as_str()));
    let others = source.other_keys.iter().map(|(p, f)| (p.as_str(), f.as_str()));
    picked
        .chain(others)
        .filter_map(|(path, fingerprint)| {
            let held = vault.keys.iter().find(|e| e.fingerprint_sha256 == fingerprint)?;
            Some((expand_remote_path(path, &source.home), held.id))
        })
        .collect()
}

/// Points a host at the imported key its `IdentityFile` named, or at the default key when the
/// config named none. A path that matches no imported key is meaningless on this device, so it
/// is kept only as a note.
fn link_identity(
    host: &mut Host,
    source: &ImportSource,
    key_ids: &[(String, Uuid)],
    default_key: Option<Uuid>,
) {
    let Some(path) = host.identity_file_path.take() else {
        host.key_id = default_key;
        return;
    };
    let abs = expand_remote_path(&path, &source.home);
    if let Some((_, id)) = key_ids.iter().find(|(p, _)| *p == abs) {
        host.key_id = Some(*id);
    } else if source.keep_identity_paths {
        host.identity_file_path = Some(path);
    } else {
        if !host.notes.is_empty() {
            host.notes.push('\n');
        }
        host.notes.push_str(&format!("IdentityFile on the source machine: {path}"));
    }
}

/// Sets `jump_host_id` for a single-hop `ProxyJump <alias>` whose alias is another host, so the
/// jump keeps working if either host is renamed later. Other forms stay as `proxy_jump_spec`,
/// which the connection code resolves by label or address.
fn link_jump_hosts(added: &mut [Host], existing: &[Host]) {
    let labels: Vec<(String, Uuid)> = added
        .iter()
        .chain(existing)
        .map(|h| (h.label.clone(), h.id))
        .collect();
    for host in added {
        let Some(spec) = host.proxy_jump_spec.as_deref() else {
            continue;
        };
        let hop = spec.trim();
        if hop.contains([',', '@', ':']) {
            continue;
        }
        if let Some((_, id)) = labels.iter().find(|(l, id)| l == hop && *id != host.id) {
            host.jump_host_id = Some(*id);
        }
    }
}

fn import_known_hosts(vault: &mut Vault, raw: &str, summary: &mut ImportSummary) {
    for entry in parse_known_hosts(raw) {
        if entry.host_pattern.starts_with('|') {
            summary.known_hosts_hashed += 1;
        } else if vault
            .known_hosts
            .iter()
            .any(|k| k.host_pattern == entry.host_pattern && k.algorithm == entry.algorithm)
        {
            summary.known_hosts_existing += 1;
        } else {
            summary.known_hosts += 1;
            vault.known_hosts.push(entry);
        }
    }
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
