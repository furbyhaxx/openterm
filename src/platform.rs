use std::path::PathBuf;

use openterm_core::Vault;

pub const STORAGE_APP_ID: &str = "openterm";
pub const CRED_SERVICE: &str = "dev.rune.app_openterm";
const CRED_SYNC_KEY: &str = "sync_passphrase";

pub fn data_dir() -> Option<PathBuf> {
    hobel::dirs::AppDirs::new(STORAGE_APP_ID).map(|d| d.data().to_path_buf())
}

/// Whether this device has a `~/.ssh` of its own to import from. Android apps have none; their
/// SSH material lives on a server the user names.
pub fn local_ssh_available() -> bool {
    !cfg!(target_os = "android")
        && std::env::var_os("HOME").is_some_and(|home| PathBuf::from(home).join(".ssh").is_dir())
}

/// Stores the vault sync passphrase in the system credential store (off the UI thread).
pub fn store_sync_passphrase_in_background(passphrase: String) {
    hobel::task::spawn("store-sync-passphrase", move || store_sync_passphrase(&passphrase)).ok();
}

pub fn store_sync_passphrase(passphrase: &str) {
    let store = hobel::credentials::Credentials::system();
    let _ = store.write(CRED_SERVICE, CRED_SYNC_KEY, passphrase.as_bytes());
}

pub fn load_sync_passphrase() -> Option<String> {
    let store = hobel::credentials::Credentials::system();
    let cred = store.read(CRED_SERVICE).ok().flatten()?;
    String::from_utf8(cred.secret().to_vec()).ok()
}

pub fn export_encrypted_vault(vault: &Vault, passphrase: &str) -> Result<String, String> {
    let dir = data_dir().ok_or_else(|| "Data directory unavailable.".to_string())?;
    let bytes = openterm_core::encrypt_vault(vault, passphrase).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join("vault-export.openterm.enc");
    std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
    Ok(out.display().to_string())
}

pub fn import_encrypted_vault(passphrase: &str) -> Result<Vault, String> {
    let dir = data_dir().ok_or_else(|| "Data directory unavailable.".to_string())?;
    let path = dir.join("vault-export.openterm.enc");
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    openterm_core::decrypt_vault(&bytes, passphrase).map_err(|e| e.to_string())
}
