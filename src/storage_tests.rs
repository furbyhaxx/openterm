use std::path::PathBuf;

use chrono::Utc;
use openterm_core::{Host, SessionLog, Vault};
use uuid::Uuid;

use super::{set_aside_unreadable, KeyHome, Opened, Storage, BACKUP_FILE, KEY_FILE, LEGACY_FILE, SYNC_FILE, VAULT_FILE};

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("openterm-storage-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn open(&self) -> (Storage, Opened) {
        Storage::open(self.0.clone(), KeyHome::File, |e| panic!("save failed: {e}"))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn vault(label: &str) -> Vault {
    let mut vault = Vault::default();
    let mut host = Host::new(label, "10.0.0.1");
    host.password = Some("hunter2".into());
    vault.hosts.push(host);
    vault
}

fn label(opened: &Opened) -> &str {
    match opened {
        Opened::Loaded(v) | Opened::FromBackup(v) => &v.hosts[0].label,
        Opened::Empty => "empty",
        Opened::Unreadable(e) => e,
    }
}

#[test]
fn saved_vaults_come_back_and_hold_no_plaintext() {
    let dir = Dir::new();
    let (storage, opened) = dir.open();
    assert!(matches!(opened, Opened::Empty));
    storage.save(vault("first"));
    storage.save(vault("box"));
    storage.flush();
    let raw = std::fs::read(dir.0.join(VAULT_FILE)).unwrap();
    assert!(!raw.windows(7).any(|w| w == b"hunter2"));
    assert_eq!(label(&dir.open().1), "box");
}

#[test]
fn a_damaged_vault_falls_back_to_the_previous_save() {
    let dir = Dir::new();
    let (storage, _) = dir.open();
    storage.save(vault("old"));
    storage.flush();
    storage.save(vault("new"));
    storage.flush();
    std::fs::write(dir.0.join(VAULT_FILE), b"OTD1 torn").unwrap();
    let (_, opened) = dir.open();
    assert!(matches!(opened, Opened::FromBackup(_)));
    assert_eq!(label(&opened), "old");
}

#[test]
fn an_unreadable_vault_is_never_overwritten() {
    let dir = Dir::new();
    let (storage, _) = dir.open();
    storage.save(vault("mine"));
    storage.flush();
    drop(storage);
    std::fs::remove_file(dir.0.join(KEY_FILE)).unwrap();
    let before = std::fs::read(dir.0.join(VAULT_FILE)).unwrap();

    let (storage, opened) = dir.open();
    assert!(matches!(opened, Opened::Unreadable(_)));
    storage.save(vault("default"));
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(std::fs::read(dir.0.join(VAULT_FILE)).unwrap(), before);

    let aside = set_aside_unreadable(&dir.0).unwrap();
    assert_eq!(std::fs::read(dir.0.join(aside).join(VAULT_FILE)).unwrap(), before);
    assert!(matches!(dir.open().1, Opened::Empty));
}

#[test]
fn a_plaintext_vault_from_v0_1_is_sealed_and_removed() {
    let dir = Dir::new();
    let mut old = vault("legacy");
    let log = SessionLog {
        id: Uuid::new_v4(),
        host_id: None,
        host_label: "legacy".into(),
        started_at: Utc::now(),
        ended_at: None,
        bookmarked: false,
        comment: String::new(),
        content: "uptime".into(),
    };
    let log_id = log.id;
    old.session_logs.push(log);
    std::fs::write(dir.0.join(LEGACY_FILE), serde_json::to_string(&old).unwrap()).unwrap();

    let (storage, opened) = dir.open();
    assert_eq!(label(&opened), "legacy");
    assert!(!dir.0.join(LEGACY_FILE).exists());
    assert!(!dir.0.join(BACKUP_FILE).exists());
    assert_eq!(storage.read_log(log_id).unwrap(), "uptime");
    let Opened::Loaded(v) = opened else { unreachable!() };
    assert!(v.session_logs[0].content.is_empty(), "log text lives in its own file");
}

#[test]
fn the_sync_passphrase_comes_back_and_is_not_readable_on_disk() {
    let dir = Dir::new();
    let (storage, _) = dir.open();
    storage.save_sync_passphrase(Some("correct horse")).unwrap();
    let raw = std::fs::read(dir.0.join(SYNC_FILE)).unwrap();
    assert!(!raw.windows(5).any(|w| w == b"horse"));
    assert_eq!(dir.open().0.sync_passphrase().as_deref(), Some("correct horse"));
    storage.save_sync_passphrase(None).unwrap();
    storage.save_sync_passphrase(None).unwrap();
    assert_eq!(dir.open().0.sync_passphrase(), None);
}
