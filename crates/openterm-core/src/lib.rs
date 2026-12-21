pub mod keyboard;
pub mod model;
pub mod snippets;
pub mod ssh_config;
pub mod themes;
pub mod vault_crypto;

#[cfg(test)]
mod tests;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("serialization failed: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid vault bundle: {0}")]
    InvalidVault(String),
    #[error("decryption failed (wrong passphrase or corrupted vault)")]
    DecryptionFailed,
    #[error("random generator failed: {0}")]
    Random(String),
    #[error("invalid connection target: {0}")]
    InvalidTarget(String),
}

pub use model::*;
pub use keyboard::{
    decode_macro_escapes, BarKey, JoystickTap, KeyGroup, KeyPreset, KeyboardSettings,
    JOYSTICK_MAX_SIZE, JOYSTICK_MIN_SIZE,
};
pub use snippets::{extract_variables, render_snippet};
pub use ssh_config::{
    config_to_hosts, format_known_host_line, parse_known_hosts, parse_ssh_config,
    sha256_fingerprint_b64, SshConfigEntry,
};
pub use themes::{find_theme, BUILTIN_THEMES, TerminalTheme};
pub use vault_crypto::{
    decrypt_vault, encrypt_vault, export_plaintext_json, import_plaintext_json, merge_vaults,
    MergeReport,
};
