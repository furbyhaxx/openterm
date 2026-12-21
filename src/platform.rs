use std::path::PathBuf;

use openterm_core::Vault;

pub const STORAGE_APP_ID: &str = "openterm";
const VAULT_FILE: &str = "vault.json";
const CRED_SERVICE: &str = "dev.rune.app_openterm";
const CRED_SYNC_KEY: &str = "sync_passphrase";

pub fn data_dir() -> Option<PathBuf> {
    hobel::dirs::AppDirs::new(STORAGE_APP_ID).map(|d| d.data().to_path_buf())
}

pub fn load_vault_from_disk() -> Option<Vault> {
    let dir = data_dir()?;
    let path = dir.join(VAULT_FILE);
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_vault_to_disk(vault: &Vault) -> Result<(), String> {
    let dir = data_dir().ok_or_else(|| "App data directory unavailable".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(VAULT_FILE);
    let tmp = dir.join(format!("{VAULT_FILE}.tmp"));
    let json = serde_json::to_string_pretty(vault).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn read_local_ssh_config() -> Result<String, String> {
    let home = std::env::var_os("HOME").ok_or("HOME environment variable not set")?;
    let path = PathBuf::from(home).join(".ssh").join("config");
    std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn read_local_known_hosts() -> Result<String, String> {
    let home = std::env::var_os("HOME").ok_or("HOME environment variable not set")?;
    let path = PathBuf::from(home).join(".ssh").join("known_hosts");
    std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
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
