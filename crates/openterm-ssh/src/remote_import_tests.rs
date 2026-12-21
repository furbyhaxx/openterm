use std::collections::BTreeMap;

use openterm_core::{config_to_hosts, KeyKind};

use super::*;
use crate::auth::generate_keypair;

/// Throwaway ed25519 key protected with the passphrase `openterm-test`.
const ENCRYPTED_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABDcU4GfWj
7VsEmoj7P0Pv5/AAAAIAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAIFHVNQKpnxFtyZ44
AwjAvVefxjFg5hu5/IE+7xZuewI1AAAAoDHxXll+4JQWtVUaT6QCX4Qi4lIzykKKWi5NGn
1ghJTsUeFnj133Z8qROdsP6RnE28iZ6RknxPt3QhRjPmEIsmus10RpcC3d7ucsGbF9gUGY
PbxH+fdGryt0K30CYFc3O1W7obL5iz3va3I3PwMC7NgWrGsu+GxUXgxH/71wNAn7grIJZT
y6PQ3kNt774gf/EL37vEKJTE8nMunQhWHYliA=
-----END OPENSSH PRIVATE KEY-----
";
const ENCRYPTED_KEY_PUB: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFHVNQKpnxFtyZ44AwjAvVefxjFg5hu5/IE+7xZuewI1 openterm-test-key\n";

/// An in-memory file system keyed by absolute path.
#[derive(Default)]
struct MemFs {
    files: BTreeMap<String, Vec<u8>>,
}

impl MemFs {
    fn with(mut self, path: &str, text: impl AsRef<[u8]>) -> Self {
        self.files.insert(path.to_owned(), text.as_ref().to_vec());
        self
    }
}

impl RemoteFs for MemFs {
    async fn home(&self) -> Result<String, SshError> {
        Ok("/home/u".into())
    }

    async fn read_file(&self, path: &str, max_bytes: usize) -> Option<FileData> {
        let bytes = self.files.get(path)?;
        Some(FileData {
            truncated: bytes.len() > max_bytes,
            bytes: bytes[..bytes.len().min(max_bytes)].to_vec(),
        })
    }

    async fn list_dir(&self, path: &str) -> Vec<DirEntry> {
        let prefix = format!("{}/", path.trim_end_matches('/'));
        let mut seen: BTreeMap<String, DirEntry> = BTreeMap::new();
        for (full, bytes) in &self.files {
            let Some(rest) = full.strip_prefix(&prefix) else {
                continue;
            };
            let (name, is_dir) = match rest.split_once('/') {
                Some((dir, _)) => (dir, true),
                None => (rest, false),
            };
            seen.entry(name.to_owned()).or_insert(DirEntry {
                name: name.to_owned(),
                is_dir,
                size: bytes.len() as u64,
            });
        }
        seen.into_values().collect()
    }
}

fn run<T>(fut: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(fut)
}

fn labels(text: &str) -> Vec<String> {
    config_to_hosts(text).0.into_iter().map(|h| h.label).collect()
}

#[test]
fn config_includes_are_resolved_through_globs_nesting_and_cycles() {
    let fs = MemFs::default()
        .with(
            "/home/u/.ssh/config",
            "Include config.d/*.conf\nInclude ~/extra/hosts\nHost main\n  HostName main.example\n",
        )
        .with(
            "/home/u/.ssh/config.d/10-work.conf",
            "Host work\n  HostName work.example\nInclude shared/*\n",
        )
        .with("/home/u/.ssh/config.d/20-lab.conf", "Host lab\n  HostName lab.example\n")
        .with("/home/u/.ssh/config.d/.hidden.conf", "Host hidden\n  HostName h\n")
        .with("/home/u/.ssh/config.d/notes.txt", "Host skipped\n  HostName s\n")
        .with("/home/u/.ssh/shared/team", "Host team\n  HostName team.example\nInclude config\n")
        .with("/home/u/extra/hosts", "Host extra\n  HostName extra.example\n");

    let found = run(discover(&fs, &DiscoverOptions::default())).unwrap();
    let config = found.config.expect("config present");

    assert_eq!(labels(&config.text), ["work", "team", "lab", "extra", "main"]);
    assert_eq!(config.host_count, 5);
    assert_eq!(
        config.included_files,
        [
            "/home/u/.ssh/config.d/10-work.conf",
            "/home/u/.ssh/config.d/20-lab.conf",
            "/home/u/extra/hosts",
            "/home/u/.ssh/shared/team",
        ]
    );
}

#[test]
fn missing_files_become_notes_not_errors() {
    let found = run(discover(&MemFs::default(), &DiscoverOptions::default())).unwrap();
    assert!(found.is_empty());
    assert!(found.notes.iter().any(|n| n.contains("~/.ssh/config")));
    assert!(found.notes.iter().any(|n| n.contains("known_hosts")));
}

#[test]
fn known_hosts_count_unhashed_and_hashed_entries() {
    let fs = MemFs::default().with(
        "/home/u/.ssh/known_hosts",
        "a.example ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFHVNQKpnxFtyZ44AwjAvVefxjFg5hu5/IE+7xZuewI1\n\
         |1|c2FsdA==|aGFzaA== ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFHVNQKpnxFtyZ44AwjAvVefxjFg5hu5/IE+7xZuewI1\n\
         # comment\n",
    );
    let known = run(discover(&fs, &DiscoverOptions::default()))
        .unwrap()
        .known_hosts
        .unwrap();
    assert_eq!((known.entries, known.hashed), (1, 1));
}

#[test]
fn keys_are_listed_with_kind_encryption_and_config_named_extras() {
    let plain = generate_keypair("plain", KeyKind::Ed25519).unwrap().record;
    let elsewhere = generate_keypair("elsewhere", KeyKind::EcdsaP256).unwrap().record;
    let fs = MemFs::default()
        .with("/home/u/.ssh/config", "Host box\n  HostName box\n  IdentityFile ~/vault/box_key\n")
        .with("/home/u/.ssh/id_plain", plain.private_key_pem.as_deref().unwrap())
        .with("/home/u/.ssh/id_plain.pub", &plain.public_key_openssh)
        .with("/home/u/.ssh/id_locked", ENCRYPTED_KEY)
        .with("/home/u/.ssh/id_locked.pub", ENCRYPTED_KEY_PUB)
        .with("/home/u/.ssh/authorized_keys", "ssh-ed25519 AAAA somebody")
        .with("/home/u/.ssh/notes.txt", "not a key")
        .with("/home/u/vault/box_key", elsewhere.private_key_pem.as_deref().unwrap());

    let keys = run(discover(&fs, &DiscoverOptions::default())).unwrap().keys;
    let by_name = |n: &str| keys.iter().find(|k| k.name == n).unwrap_or_else(|| panic!("{n} missing in {keys:?}"));

    assert_eq!(keys.len(), 3, "{keys:?}");
    let plain_found = by_name("id_plain");
    assert!(!plain_found.encrypted);
    assert_eq!(plain_found.kind, KeyKind::Ed25519);
    assert_eq!(plain_found.fingerprint.as_deref(), Some(plain.fingerprint_sha256.as_str()));

    let locked = by_name("id_locked");
    assert!(locked.encrypted);
    assert_eq!(locked.kind, KeyKind::Ed25519);
    assert!(locked.fingerprint.as_deref().is_some_and(|f| f.starts_with("SHA256:")));

    let moved = by_name("box_key");
    assert_eq!(moved.path, "/home/u/vault/box_key");
    assert_eq!(moved.kind, KeyKind::EcdsaP256);
}

#[test]
fn vault_bundles_come_from_openterm_dirs_and_extra_paths_and_need_the_magic() {
    let fs = MemFs::default()
        .with("/home/u/.config/openterm/vault.openterm.enc", b"OTV1....")
        .with("/home/u/.config/openterm/vault.openterm.enc.bak", b"OTV1....")
        .with("/home/u/.config/openterm/stray.enc", b"nope")
        .with("/home/u/sync/mine.bin", b"OTV1xyz");

    let options = DiscoverOptions {
        extra_vault_paths: vec!["sync/mine.bin".into(), ".config/openterm/vault.openterm.enc".into()],
    };
    let found = run(discover(&fs, &options)).unwrap();
    let paths: Vec<&str> = found.vaults.iter().map(|v| v.path.as_str()).collect();
    assert_eq!(
        paths,
        ["/home/u/.config/openterm/vault.openterm.enc", "/home/u/sync/mine.bin"],
        "the default bundle is not listed twice and the stray file is rejected"
    );
    assert!(found.notes.iter().any(|n| n.contains("stray.enc")));
}
