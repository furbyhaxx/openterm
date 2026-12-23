use std::path::PathBuf;

pub const STORAGE_APP_ID: &str = "openterm";
pub const CRED_SERVICE: &str = "dev.rune.app_openterm";

pub fn data_dir() -> Option<PathBuf> {
    hobel::dirs::AppDirs::new(STORAGE_APP_ID).map(|d| d.data().to_path_buf())
}

/// Whether this device has a `~/.ssh` of its own to import from. Android apps have none; their
/// SSH material lives on a server the user names.
pub fn local_ssh_available() -> bool {
    !cfg!(target_os = "android")
        && std::env::var_os("HOME").is_some_and(|home| PathBuf::from(home).join(".ssh").is_dir())
}

/// Takes the sync passphrase that versions before 0.2 kept in the system's credential store out
/// of there. It now sits beside the vault, sealed with the device key.
pub fn take_old_sync_passphrase() -> Option<String> {
    let store = hobel::credentials::Credentials::system();
    let cred = store.read(CRED_SERVICE).ok().flatten()?;
    let passphrase = String::from_utf8(cred.secret().to_vec()).ok();
    let _ = store.delete(CRED_SERVICE);
    passphrase
}
