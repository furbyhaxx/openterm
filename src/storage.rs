//! The vault and session logs on this device, sealed with a key from the system credential store.
//!
//! `vault.otv` holds the vault, `vault.otv.bak` the previous good save, `logs/<id>.otl` one
//! terminal log each and `local.json` device-only state without secrets. A `vault.json` from
//! v0.1 is sealed on first start and then removed.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use base64::Engine as _;
use openterm_core::{
    generate_device_key, open_with_device_key, seal_with_device_key, Vault, DEVICE_KEY_LEN,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::platform::CRED_SERVICE;

const VAULT_FILE: &str = "vault.otv";
const BACKUP_FILE: &str = "vault.otv.bak";
const LEGACY_FILE: &str = "vault.json";
pub(crate) const KEY_FILE: &str = "device.key";
const LOCAL_FILE: &str = "local.json";
const SYNC_FILE: &str = "sync.otk";
const LOG_DIR: &str = "logs";
const CRED_DEVICE_KEY: &str = "device_key";

type DeviceKey = Zeroizing<[u8; DEVICE_KEY_LEN]>;

/// Where the device key lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyHome {
    /// Android Keystore or the Linux Secret Service, with a private key file when there is none.
    System,
    /// Always the private key file next to the vault.
    File,
}

/// What opening the storage found.
pub enum Opened {
    /// A first start: nothing is stored yet.
    Empty,
    Loaded(Box<Vault>),
    /// The current file was damaged; this is the previous save.
    FromBackup(Box<Vault>),
    /// There is a vault, but it cannot be read. Nothing is written until the user decides.
    Unreadable(String),
}

/// Device-only state that never syncs and holds no secrets.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalState {
    /// Hosts whose terminals were open when the app was last seen running.
    pub open_hosts: Vec<Uuid>,
    /// The version whose changes the user has already seen.
    pub seen_version: String,
    /// What the file browser remembers on this device.
    pub files: crate::state::sftp_state::FilesLocal,
}

#[derive(Default)]
struct Queue {
    pending: Option<Box<Vault>>,
    saving: bool,
    closed: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Saves run one after another on their own thread; a newer vault replaces one still waiting.
pub struct Storage {
    dir: PathBuf,
    key: Option<DeviceKey>,
    shared: Arc<Shared>,
}

impl Drop for Storage {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.changed.notify_all();
    }
}

impl Storage {
    /// Opens the storage in `dir`. `on_error` hears about saves that failed.
    pub fn open(
        dir: PathBuf,
        home: KeyHome,
        on_error: impl Fn(String) + Send + 'static,
    ) -> (Self, Opened) {
        let (key, opened) = open_vault(&dir, home);
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            changed: Condvar::new(),
        });
        let storage = Self {
            dir,
            key,
            shared,
        };
        if !matches!(opened, Opened::Unreadable(_)) {
            storage.start_saver(on_error);
        }
        (storage, opened)
    }

    fn start_saver(&self, on_error: impl Fn(String) + Send + 'static) {
        let Some(key) = self.key.clone() else { return };
        let (dir, shared) = (self.dir.clone(), Arc::clone(&self.shared));
        let run = move || loop {
            let vault = {
                let mut queue = shared.lock();
                while queue.pending.is_none() && !queue.closed {
                    queue = shared
                        .changed
                        .wait(queue)
                        .unwrap_or_else(|e| e.into_inner());
                }
                let Some(vault) = queue.pending.take() else { return };
                queue.saving = true;
                vault
            };
            let result = write_vault(&dir, &vault, &key);
            shared.lock().saving = false;
            shared.changed.notify_all();
            if let Err(e) = result {
                on_error(e);
            }
        };
        let _ = std::thread::Builder::new().name("vault-save".into()).spawn(run);
    }

    /// Queues `vault` for saving.
    pub fn save(&self, vault: Vault) {
        self.shared.lock().pending = Some(Box::new(vault));
        self.shared.changed.notify_all();
    }

    /// Waits until everything queued is on disk.
    pub fn flush(&self) {
        let mut queue = self.shared.lock();
        while queue.pending.is_some() || queue.saving {
            queue = self
                .shared
                .changed
                .wait(queue)
                .unwrap_or_else(|e| e.into_inner());
        }
    }

    pub fn write_log(&self, id: Uuid, content: &str) -> Result<(), String> {
        let key = self.key.as_ref().ok_or("The device key is missing.")?;
        write_log(&self.dir, id, content, key)
    }

    pub fn read_log(&self, id: Uuid) -> Result<String, String> {
        let key = self.key.as_ref().ok_or("The device key is missing.")?;
        let sealed = fs::read(log_path(&self.dir, id)).map_err(|e| e.to_string())?;
        let plain = open_with_device_key(&sealed, key).map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&plain).into_owned())
    }

    pub fn delete_log(&self, id: Uuid) {
        let _ = fs::remove_file(log_path(&self.dir, id));
    }

    /// Keeps the passphrase of the synced file, sealed with the device key like the vault.
    /// `None` forgets it.
    pub fn save_sync_passphrase(&self, passphrase: Option<&str>) -> Result<(), String> {
        let path = self.dir.join(SYNC_FILE);
        let Some(passphrase) = passphrase else {
            return match fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        };
        let key = self.key.as_ref().ok_or("The device key is missing.")?;
        let sealed = seal_with_device_key(passphrase.as_bytes(), key).map_err(|e| e.to_string())?;
        write_private(&path, &sealed).map_err(|e| e.to_string())
    }

    pub fn sync_passphrase(&self) -> Option<String> {
        let sealed = fs::read(self.dir.join(SYNC_FILE)).ok()?;
        let plain = open_with_device_key(&sealed, self.key.as_ref()?).ok()?;
        String::from_utf8(plain.to_vec()).ok()
    }

    pub fn local_state(&self) -> LocalState {
        fs::read(self.dir.join(LOCAL_FILE))
            .ok()
            .and_then(|raw| serde_json::from_slice(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_local_state(&self, local: &LocalState) {
        if let Ok(raw) = serde_json::to_vec_pretty(local) {
            let _ = write_private(&self.dir.join(LOCAL_FILE), &raw);
        }
    }
}

/// Moves files the app cannot read out of the way, so a new vault can start. They stay on disk
/// under the returned name.
pub fn set_aside_unreadable(dir: &Path) -> io::Result<String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let name = format!("unreadable-{stamp}");
    let target = dir.join(&name);
    create_private_dir(&target)?;
    for file in [VAULT_FILE, BACKUP_FILE, LEGACY_FILE, KEY_FILE] {
        let from = dir.join(file);
        if from.exists() {
            fs::rename(from, target.join(file))?;
        }
    }
    Ok(name)
}

fn open_vault(dir: &Path, home: KeyHome) -> (Option<DeviceKey>, Opened) {
    if let Err(e) = create_private_dir(dir) {
        return (None, Opened::Unreadable(format!("The data folder is not usable: {e}")));
    }
    let sealed = [VAULT_FILE, BACKUP_FILE].map(|f| dir.join(f));
    let has_sealed = sealed.iter().any(|p| p.exists());
    let key = match read_key(dir, home) {
        Ok(Some(key)) => key,
        Ok(None) if has_sealed => {
            return (
                None,
                Opened::Unreadable("The key that unlocks the vault is gone from this device.".into()),
            );
        }
        Err(e) if has_sealed => return (None, Opened::Unreadable(e)),
        Ok(None) | Err(_) => match create_key(dir, home) {
            Ok(key) => key,
            Err(e) => return (None, Opened::Unreadable(e)),
        },
    };
    let mut problem = None;
    for (i, path) in sealed.iter().enumerate() {
        if !path.exists() {
            continue;
        }
        match read_sealed(path, &key) {
            Ok(vault) if i == 0 => return (Some(key), Opened::Loaded(vault)),
            Ok(vault) => return (Some(key), Opened::FromBackup(vault)),
            Err(e) => problem = problem.or(Some(e)),
        }
    }
    if let Some(e) = problem {
        return (Some(key), Opened::Unreadable(e));
    }
    let legacy = dir.join(LEGACY_FILE);
    if !legacy.exists() {
        return (Some(key), Opened::Empty);
    }
    match migrate_legacy(dir, &legacy, &key) {
        Ok(vault) => (Some(key), Opened::Loaded(vault)),
        Err(e) => (Some(key), Opened::Unreadable(e)),
    }
}

fn read_sealed(path: &Path, key: &DeviceKey) -> Result<Box<Vault>, String> {
    let sealed = fs::read(path).map_err(|e| e.to_string())?;
    let plain = open_with_device_key(&sealed, key)
        .map_err(|_| "The vault file is damaged or was sealed on another device.".to_owned())?;
    serde_json::from_slice(&plain)
        .map(Box::new)
        .map_err(|e| format!("The vault file has an unknown format: {e}"))
}

/// Seals the v0.1 plaintext vault, moves its logs into files, and removes the plaintext only
/// once the sealed copy reads back.
fn migrate_legacy(dir: &Path, legacy: &Path, key: &DeviceKey) -> Result<Box<Vault>, String> {
    let raw = Zeroizing::new(fs::read(legacy).map_err(|e| e.to_string())?);
    let mut vault: Box<Vault> =
        serde_json::from_slice(&raw).map_err(|e| format!("vault.json cannot be read: {e}"))?;
    for log in &mut vault.session_logs {
        if !log.content.is_empty() {
            write_log(dir, log.id, &log.content, key)?;
            log.content = String::new();
        }
    }
    write_vault(dir, &vault, key)?;
    let check = read_sealed(&dir.join(VAULT_FILE), key)?;
    if *check != *vault {
        return Err("The encrypted copy of the vault does not match the original.".into());
    }
    fs::remove_file(legacy).map_err(|e| e.to_string())?;
    Ok(vault)
}

fn write_vault(dir: &Path, vault: &Vault, key: &DeviceKey) -> Result<(), String> {
    let plain = Zeroizing::new(serde_json::to_vec(vault).map_err(|e| e.to_string())?);
    let sealed = seal_with_device_key(&plain, key).map_err(|e| e.to_string())?;
    let target = dir.join(VAULT_FILE);
    if target.exists() && read_sealed(&target, key).is_ok() {
        fs::copy(&target, dir.join(BACKUP_FILE)).map_err(|e| e.to_string())?;
    }
    write_private(&target, &sealed).map_err(|e| e.to_string())
}

fn log_path(dir: &Path, id: Uuid) -> PathBuf {
    dir.join(LOG_DIR).join(format!("{id}.otl"))
}

fn write_log(dir: &Path, id: Uuid, content: &str, key: &DeviceKey) -> Result<(), String> {
    create_private_dir(&dir.join(LOG_DIR)).map_err(|e| e.to_string())?;
    let sealed = seal_with_device_key(content.as_bytes(), key).map_err(|e| e.to_string())?;
    write_private(&log_path(dir, id), &sealed).map_err(|e| e.to_string())
}

fn decode_key(raw: &[u8]) -> Option<DeviceKey> {
    let text = std::str::from_utf8(raw).ok()?;
    let bytes = Zeroizing::new(
        base64::engine::general_purpose::STANDARD
            .decode(text.trim())
            .ok()?,
    );
    <[u8; DEVICE_KEY_LEN]>::try_from(bytes.as_slice())
        .ok()
        .map(Zeroizing::new)
}

/// A key file wins over the system store: it exists only where the store was not available.
fn read_key(dir: &Path, home: KeyHome) -> Result<Option<DeviceKey>, String> {
    match fs::read(dir.join(KEY_FILE)) {
        Ok(raw) => {
            let raw = Zeroizing::new(raw);
            return decode_key(&raw)
                .map(Some)
                .ok_or_else(|| "The device key file is damaged.".into());
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("The device key file cannot be read: {e}")),
    }
    if home == KeyHome::File {
        return Ok(None);
    }
    match hobel::credentials::Credentials::system().read(&key_service()) {
        Ok(Some(cred)) => decode_key(cred.secret())
            .map(Some)
            .ok_or_else(|| "The device key in the system keyring is damaged.".into()),
        Ok(None) => Ok(None),
        Err(e) => Err(format!("The system keyring with the vault's key can't be read: {e}.")),
    }
}

fn create_key(dir: &Path, home: KeyHome) -> Result<DeviceKey, String> {
    let key = generate_device_key().map_err(|e| e.to_string())?;
    let text = Zeroizing::new(base64::engine::general_purpose::STANDARD.encode(key.as_slice()));
    let stored = home == KeyHome::System && {
        let store = hobel::credentials::Credentials::system();
        store
            .write(&key_service(), CRED_DEVICE_KEY, text.as_bytes())
            .is_ok()
            && matches!(store.read(&key_service()), Ok(Some(c)) if c.secret() == text.as_bytes())
    };
    if !stored {
        write_private(&dir.join(KEY_FILE), text.as_bytes())
            .map_err(|e| format!("The device key cannot be stored: {e}"))?;
    }
    Ok(key)
}

fn key_service() -> String {
    format!("{CRED_SERVICE}.vault")
}

fn create_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Replaces `path` in one step with an owner-only file.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
