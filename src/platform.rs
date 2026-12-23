use std::path::PathBuf;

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

/// Removes the saved vault sync passphrase from the system credential store (off the UI thread).
pub fn forget_sync_passphrase_in_background() {
    hobel::task::spawn("forget-sync-passphrase", || {
        let _ = hobel::credentials::Credentials::system().delete(CRED_SERVICE);
    })
    .ok();
}

pub fn load_sync_passphrase() -> Option<String> {
    let store = hobel::credentials::Credentials::system();
    let cred = store.read(CRED_SERVICE).ok().flatten()?;
    String::from_utf8(cred.secret().to_vec()).ok()
}
