pub mod auth;
pub mod discover;
pub mod forward;
pub mod remote_import;
pub mod session;
pub mod sftp;
pub mod sync;
pub mod zellij;

#[cfg(test)]
mod tests;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum SshError {
    #[error("ssh error: {0}")]
    Ssh(String),
    #[error("authentication failed for {user}@{host}")]
    AuthFailed { user: String, host: String },
    #[error("host key verification rejected for {host} ({fingerprint})")]
    HostKeyRejected { host: String, fingerprint: String },
    #[error("host key changed for {host} (expected {expected}, got {actual})")]
    HostKeyChanged {
        host: String,
        expected: String,
        actual: String,
    },
    #[error("sftp error: {0}")]
    Sftp(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("vault error: {0}")]
    Core(#[from] openterm_core::CoreError),
    #[error("connection closed")]
    Closed,
    #[error("sign-in cancelled")]
    SignInCancelled,
}

pub use auth::{
    expand_tilde, generate_keypair, import_key_pem, load_ssh_key,
    public_key_fingerprint_sha256, GeneratedKey, HostKeyPromptInfo, HostKeyVerdict,
};
pub use discover::scan_subnet_ssh;
pub use forward::{spawn_port_forward, ForwardHandle, ForwardStats};
pub use remote_import::{
    connect_and_discover, discover, DirEntry, DiscoverOptions, DiscoveredConfig, DiscoveredKey,
    DiscoveredKnownHosts, DiscoveredVault, FileData, LocalFs, RemoteDiscovery, RemoteFs,
};
pub use session::{
    connect_and_run_pty, exec_once, PasswordPromptInfo, SshAuthMethod, SshCommand, SshConnectSpec,
    SshEvent,
};
pub use sftp::{SftpClient, SftpEntry, TransferDirection, TransferProgress, TransferStatus};
pub use sync::{pull_remote_vault, push_remote_vault, sync_vault_over_ssh, SyncOutcome};
pub use zellij::{exec_capture, EventsEnd, ExecCapture, ZellijNotice};
