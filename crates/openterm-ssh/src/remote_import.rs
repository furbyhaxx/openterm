//! Finds importable material on a machine: the SSH config (with its `Include` files),
//! `known_hosts`, private keys and OpenTerm vault bundles.
//!
//! The search runs over SFTP for a remote server and over the file system for this device; both
//! sit behind [`RemoteFs`]. Missing files are normal and become notes, not errors. Nothing is
//! imported here: the caller shows what was found and the user picks.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

use openterm_core::{
    config_to_hosts, expand_remote_path, flatten_includes, glob_match, has_glob_chars,
    include_patterns, parse_known_hosts, parse_ssh_config, resolve_include_path, IncludedFile,
    KeyKind,
};
use russh::keys::{decode_secret_key, HashAlg, PublicKey};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;

use crate::auth::key_kind;
use crate::session::{SshConnectSpec, SshEvent};
use crate::sftp::SftpClient;
use crate::SshError;

const MAX_CONFIG_BYTES: usize = 1 << 20;
const MAX_INCLUDE_BYTES: usize = 256 << 10;
const MAX_INCLUDED_FILES: usize = 64;
const MAX_KNOWN_HOSTS_BYTES: usize = 4 << 20;
const MAX_KEY_BYTES: usize = 32 << 10;
const MAX_KEY_CANDIDATES: usize = 64;
const MAX_BUNDLE_BYTES: usize = 8 << 20;
const MAX_BUNDLES: usize = 8;
const BUNDLE_MAGIC: &[u8] = b"OTV1";
const BUNDLE_EXTENSION: &str = ".enc";
const BUNDLE_DIRS: [&str; 2] = [".config/openterm", ".local/share/openterm"];
/// Files in `~/.ssh` that are never private keys.
const NOT_KEYS: [&str; 6] = [
    "config",
    "known_hosts",
    "known_hosts.old",
    "authorized_keys",
    "authorized_keys2",
    "environment",
];

/// Contents of a file read through [`RemoteFs`].
pub struct FileData {
    pub bytes: Vec<u8>,
    /// The file was longer than the cap and `bytes` is only its start.
    pub truncated: bool,
}

/// One entry of a directory listing.
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// The few file-system operations discovery needs. Failures read as "not there".
pub trait RemoteFs: Sync {
    /// Home directory of the account being searched.
    fn home(&self) -> impl Future<Output = Result<String, SshError>> + Send;
    /// Reads at most `max_bytes` of a file; `None` when it is missing or unreadable.
    fn read_file(&self, path: &str, max_bytes: usize) -> impl Future<Output = Option<FileData>> + Send;
    /// Lists a directory; empty when it is missing or unreadable.
    fn list_dir(&self, path: &str) -> impl Future<Output = Vec<DirEntry>> + Send;
}

impl RemoteFs for SftpClient {
    async fn home(&self) -> Result<String, SshError> {
        self.canonicalize(".").await
    }

    async fn read_file(&self, path: &str, max_bytes: usize) -> Option<FileData> {
        let (bytes, truncated) = self.read_bytes_capped(path, max_bytes).await.ok()?;
        Some(FileData { bytes, truncated })
    }

    async fn list_dir(&self, path: &str) -> Vec<DirEntry> {
        let Ok(entries) = SftpClient::list_dir(self, path).await else {
            return Vec::new();
        };
        entries
            .into_iter()
            .map(|e| DirEntry {
                name: e.name,
                is_dir: e.is_dir,
                size: e.size,
            })
            .collect()
    }
}

/// This device's own file system, rooted at `$HOME`.
pub struct LocalFs {
    home: String,
}

impl LocalFs {
    /// `None` when `$HOME` is unset, as on an Android app process.
    pub fn from_env() -> Option<Self> {
        let home = std::env::var("HOME").ok().filter(|h| !h.is_empty())?;
        Some(Self { home })
    }
}

impl RemoteFs for LocalFs {
    async fn home(&self) -> Result<String, SshError> {
        Ok(self.home.clone())
    }

    async fn read_file(&self, path: &str, max_bytes: usize) -> Option<FileData> {
        let file = tokio::fs::File::open(path).await.ok()?;
        let mut bytes = Vec::new();
        file.take(max_bytes as u64 + 1).read_to_end(&mut bytes).await.ok()?;
        let truncated = bytes.len() > max_bytes;
        bytes.truncate(max_bytes);
        Some(FileData { bytes, truncated })
    }

    async fn list_dir(&self, path: &str) -> Vec<DirEntry> {
        let Ok(mut dir) = tokio::fs::read_dir(path).await else {
            return Vec::new();
        };
        let mut out = Vec::new();
        while let Ok(Some(entry)) = dir.next_entry().await {
            let Ok(meta) = tokio::fs::metadata(entry.path()).await else {
                continue;
            };
            out.push(DirEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir: meta.is_dir(),
                size: meta.len(),
            });
        }
        out
    }
}

/// Where to look besides the default places.
#[derive(Clone, Debug, Default)]
pub struct DiscoverOptions {
    /// Extra vault bundle paths (absolute, or relative to the home directory), such as the
    /// configured sync path.
    pub extra_vault_paths: Vec<String>,
}

/// The SSH config with every `Include` spliced in.
#[derive(Clone, Debug)]
pub struct DiscoveredConfig {
    pub path: String,
    /// Absolute paths of the included files that were read.
    pub included_files: Vec<String>,
    pub text: String,
    pub host_count: usize,
}

/// A `known_hosts` file.
#[derive(Clone, Debug)]
pub struct DiscoveredKnownHosts {
    pub path: String,
    pub text: String,
    pub entries: usize,
    /// Entries with hashed hostnames, which cannot be matched later.
    pub hashed: usize,
}

/// A private key file. The key text is held so the caller can import it once the user ticks it.
#[derive(Clone)]
pub struct DiscoveredKey {
    pub path: String,
    pub name: String,
    pub pem: String,
    pub kind: KeyKind,
    /// `SHA256:…`; unknown for an encrypted key without a `.pub` next to it.
    pub fingerprint: Option<String>,
    pub public_key_openssh: Option<String>,
    /// A passphrase is needed to read the key.
    pub encrypted: bool,
}

impl fmt::Debug for DiscoveredKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscoveredKey")
            .field("path", &self.path)
            .field("kind", &self.kind)
            .field("fingerprint", &self.fingerprint)
            .field("encrypted", &self.encrypted)
            .finish_non_exhaustive()
    }
}

/// An encrypted OpenTerm vault bundle (`OTV1`).
#[derive(Clone)]
pub struct DiscoveredVault {
    pub path: String,
    pub name: String,
    pub bytes: Vec<u8>,
}

impl fmt::Debug for DiscoveredVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscoveredVault")
            .field("path", &self.path)
            .field("size", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

/// Everything importable found on one machine.
#[derive(Clone, Debug, Default)]
pub struct RemoteDiscovery {
    pub home: String,
    pub config: Option<DiscoveredConfig>,
    pub known_hosts: Option<DiscoveredKnownHosts>,
    pub keys: Vec<DiscoveredKey>,
    pub vaults: Vec<DiscoveredVault>,
    /// What was looked for and not found, or found but unusable, in plain words.
    pub notes: Vec<String>,
}

impl RemoteDiscovery {
    /// True when nothing importable turned up.
    pub fn is_empty(&self) -> bool {
        self.config.is_none()
            && self.known_hosts.is_none()
            && self.keys.is_empty()
            && self.vaults.is_empty()
    }
}

/// Connects over SFTP, asking `events` for host key verification, and runs [`discover`].
pub async fn connect_and_discover(
    spec: &SshConnectSpec,
    events: Option<&mpsc::Sender<SshEvent>>,
    options: &DiscoverOptions,
) -> Result<RemoteDiscovery, SshError> {
    let sftp = SftpClient::connect_with_events(spec, events).await?;
    discover(&sftp, options).await
}

/// Looks for importable material on `fs`.
pub async fn discover<F: RemoteFs>(
    fs: &F,
    options: &DiscoverOptions,
) -> Result<RemoteDiscovery, SshError> {
    let home = fs.home().await?.trim_end_matches('/').to_owned();
    let mut notes = Vec::new();

    let config = discover_config(fs, &home, &mut notes).await;
    let known_hosts = discover_known_hosts(fs, &home, &mut notes).await;
    let keys = discover_keys(fs, &home, config.as_ref(), &mut notes).await;
    let vaults = discover_vaults(fs, &home, options, &mut notes).await;

    Ok(RemoteDiscovery {
        home,
        config,
        known_hosts,
        keys,
        vaults,
        notes,
    })
}

async fn discover_config<F: RemoteFs>(
    fs: &F,
    home: &str,
    notes: &mut Vec<String>,
) -> Option<DiscoveredConfig> {
    let path = format!("{home}/.ssh/config");
    let Some(file) = fs.read_file(&path, MAX_CONFIG_BYTES).await else {
        notes.push("No ~/.ssh/config".into());
        return None;
    };
    if file.truncated {
        notes.push("~/.ssh/config is larger than 1 MiB; only its start was read".into());
    }
    let root = String::from_utf8_lossy(&file.bytes).into_owned();
    let (includes, included_files) = collect_includes(fs, home, &path, &root, notes).await;
    let text = flatten_includes(&root, &path, &includes);
    let host_count = config_to_hosts(&text).0.len();
    Some(DiscoveredConfig {
        path,
        included_files,
        text,
        host_count,
    })
}

/// Fetches every file an `Include` in `root` (or in a file it pulls in) refers to, keyed by the
/// pattern as written, plus the list of files read.
async fn collect_includes<F: RemoteFs>(
    fs: &F,
    home: &str,
    root_path: &str,
    root: &str,
    notes: &mut Vec<String>,
) -> (HashMap<String, Vec<IncludedFile>>, Vec<String>) {
    let mut by_pattern: HashMap<String, Vec<IncludedFile>> = HashMap::new();
    let mut read_paths: Vec<String> = Vec::new();
    let mut queue = VecDeque::from([root.to_owned()]);
    while let Some(text) = queue.pop_front() {
        for pattern in include_patterns(&text) {
            if by_pattern.contains_key(&pattern) {
                continue;
            }
            let mut files = Vec::new();
            for path in expand_glob(fs, &resolve_include_path(&pattern, home)).await {
                if path == root_path {
                    continue;
                }
                if read_paths.len() >= MAX_INCLUDED_FILES {
                    notes.push(format!("Stopped after {MAX_INCLUDED_FILES} included config files"));
                    break;
                }
                let Some(file) = fs.read_file(&path, MAX_INCLUDE_BYTES).await else {
                    continue;
                };
                let text = String::from_utf8_lossy(&file.bytes).into_owned();
                queue.push_back(text.clone());
                read_paths.push(path.clone());
                files.push(IncludedFile { path, text });
            }
            by_pattern.insert(pattern, files);
        }
    }
    (by_pattern, read_paths)
}

/// Expands a glob over absolute `pattern`, segment by segment, returning matching file paths in
/// lexical order. Like `glob(3)`, `*` does not match a leading dot.
async fn expand_glob<F: RemoteFs>(fs: &F, pattern: &str) -> Vec<String> {
    let segments: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let mut current = vec![String::new()];
    for (i, segment) in segments.iter().enumerate() {
        let last = i + 1 == segments.len();
        let mut next = Vec::new();
        for dir in &current {
            if !has_glob_chars(segment) {
                next.push(format!("{dir}/{segment}"));
                continue;
            }
            let listing = fs.list_dir(if dir.is_empty() { "/" } else { dir }).await;
            let mut names: Vec<String> = listing
                .into_iter()
                .filter(|e| e.is_dir != last)
                .filter(|e| segment.starts_with('.') || !e.name.starts_with('.'))
                .filter(|e| glob_match(segment, &e.name))
                .map(|e| e.name)
                .collect();
            names.sort();
            next.extend(names.into_iter().map(|n| format!("{dir}/{n}")));
        }
        next.truncate(MAX_INCLUDED_FILES);
        current = next;
    }
    current
}

async fn discover_known_hosts<F: RemoteFs>(
    fs: &F,
    home: &str,
    notes: &mut Vec<String>,
) -> Option<DiscoveredKnownHosts> {
    let path = format!("{home}/.ssh/known_hosts");
    let Some(file) = fs.read_file(&path, MAX_KNOWN_HOSTS_BYTES).await else {
        notes.push("No ~/.ssh/known_hosts".into());
        return None;
    };
    let text = String::from_utf8_lossy(&file.bytes).into_owned();
    let all = parse_known_hosts(&text);
    let hashed = all.iter().filter(|e| e.host_pattern.starts_with('|')).count();
    Some(DiscoveredKnownHosts {
        path,
        entries: all.len() - hashed,
        hashed,
        text,
    })
}

async fn discover_keys<F: RemoteFs>(
    fs: &F,
    home: &str,
    config: Option<&DiscoveredConfig>,
    notes: &mut Vec<String>,
) -> Vec<DiscoveredKey> {
    let ssh_dir = format!("{home}/.ssh");
    let mut candidates: Vec<String> = fs
        .list_dir(&ssh_dir)
        .await
        .into_iter()
        .filter(|e| !e.is_dir && e.size <= MAX_KEY_BYTES as u64)
        .filter(|e| !NOT_KEYS.contains(&e.name.as_str()) && !e.name.ends_with(".pub"))
        .map(|e| format!("{ssh_dir}/{}", e.name))
        .collect();
    candidates.sort();

    // Keys the config points at but keeps elsewhere.
    if let Some(config) = config {
        let (defaults, blocks) = parse_ssh_config(&config.text);
        let named = std::iter::once(&defaults)
            .chain(&blocks)
            .flat_map(|b| &b.identity_files);
        for path in named {
            let abs = expand_remote_path(path, home);
            if !candidates.contains(&abs) {
                candidates.push(abs);
            }
        }
    }
    if candidates.len() > MAX_KEY_CANDIDATES {
        notes.push(format!("Only the first {MAX_KEY_CANDIDATES} files in ~/.ssh were checked for keys"));
        candidates.truncate(MAX_KEY_CANDIDATES);
    }

    let mut keys = Vec::new();
    for path in candidates {
        let Some(file) = fs.read_file(&path, MAX_KEY_BYTES).await else {
            continue;
        };
        if file.truncated {
            continue;
        }
        let Ok(pem) = String::from_utf8(file.bytes) else {
            continue;
        };
        if !looks_like_private_key(&pem) {
            continue;
        }
        let pub_text = fs
            .read_file(&format!("{path}.pub"), 4096)
            .await
            .and_then(|f| String::from_utf8(f.bytes).ok());
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
        match classify_key(&pem, pub_text.as_deref()) {
            Some(class) => keys.push(DiscoveredKey {
                path,
                name,
                pem,
                kind: class.kind,
                fingerprint: class.fingerprint,
                public_key_openssh: class.public_key_openssh,
                encrypted: class.encrypted,
            }),
            None => notes.push(format!("{name} is a key in a format OpenTerm cannot read")),
        }
    }
    keys
}

fn looks_like_private_key(text: &str) -> bool {
    let t = text.trim_start();
    t.starts_with("-----BEGIN") && t.contains("PRIVATE KEY-----")
}

struct KeyClass {
    kind: KeyKind,
    fingerprint: Option<String>,
    public_key_openssh: Option<String>,
    encrypted: bool,
}

fn classify_key(pem: &str, pub_text: Option<&str>) -> Option<KeyClass> {
    match decode_secret_key(pem, None) {
        Ok(key) => {
            let public = key.public_key();
            Some(KeyClass {
                kind: key_kind(&key.algorithm()),
                fingerprint: Some(public.fingerprint(HashAlg::Sha256).to_string()),
                public_key_openssh: public.to_openssh().ok(),
                encrypted: false,
            })
        }
        Err(russh::keys::Error::KeyIsEncrypted) => {
            let public = pub_text.and_then(|t| PublicKey::from_openssh(t.trim()).ok());
            Some(KeyClass {
                kind: public
                    .as_ref()
                    .map_or(KeyKind::Unknown, |p| key_kind(&p.algorithm())),
                fingerprint: public
                    .as_ref()
                    .map(|p| p.fingerprint(HashAlg::Sha256).to_string()),
                public_key_openssh: public.and_then(|p| p.to_openssh().ok()),
                encrypted: true,
            })
        }
        Err(_) => None,
    }
}

async fn discover_vaults<F: RemoteFs>(
    fs: &F,
    home: &str,
    options: &DiscoverOptions,
    notes: &mut Vec<String>,
) -> Vec<DiscoveredVault> {
    let mut paths: Vec<String> = Vec::new();
    for dir in BUNDLE_DIRS {
        let dir = format!("{home}/{dir}");
        let mut names: Vec<String> = fs
            .list_dir(&dir)
            .await
            .into_iter()
            .filter(|e| !e.is_dir && e.name.ends_with(BUNDLE_EXTENSION))
            .map(|e| format!("{dir}/{}", e.name))
            .collect();
        names.sort();
        paths.extend(names);
    }
    for extra in &options.extra_vault_paths {
        if !extra.trim().is_empty() {
            paths.push(expand_remote_path(extra, home));
        }
    }

    let mut seen = HashSet::new();
    let mut vaults = Vec::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        if vaults.len() >= MAX_BUNDLES {
            notes.push(format!("Only the first {MAX_BUNDLES} vault bundles were read"));
            break;
        }
        let Some(file) = fs.read_file(&path, MAX_BUNDLE_BYTES).await else {
            continue;
        };
        if file.truncated || !file.bytes.starts_with(BUNDLE_MAGIC) {
            notes.push(format!("{path} is not an OpenTerm vault bundle"));
            continue;
        }
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
        vaults.push(DiscoveredVault {
            path,
            name,
            bytes: file.bytes,
        });
    }
    if vaults.is_empty() {
        notes.push("No OpenTerm vault bundle in ~/.config/openterm".into());
    }
    vaults
}

#[cfg(test)]
#[path = "remote_import_tests.rs"]
mod tests;
