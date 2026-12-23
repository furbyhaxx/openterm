pub mod auth;
pub mod deploy;
pub mod discover;
pub mod exec;
pub mod forward;
pub mod remote_import;
pub mod session;
pub mod sftp;
pub mod socks5;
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
    Sftp(sftp::SftpFailure),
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
    KeyImportError, KeySpec, KeyStorage, change_key_passphrase, expand_tilde,
    export_private_key, generate_key, generate_keypair, import_key_pem, import_key_pem_as,
    load_ssh_key, public_key_fingerprint_sha256, GeneratedKey, HostKeyPromptInfo, HostKeyVerdict,
};
pub use deploy::{DeployOutcome, deploy_public_key, deploy_public_key_with_events};
pub use discover::{discover_lan, lan_prefixes, scan_subnet_ssh, LanHost, LanNet};
pub use tokio_util::sync::CancellationToken;
pub use forward::{spawn_port_forward, ForwardHandle, ForwardStats};
pub use remote_import::{
    connect_and_discover, discover, DirEntry, DiscoverOptions, DiscoveredConfig, DiscoveredKey,
    DiscoveredKnownHosts, DiscoveredVault, FileData, LocalFs, RemoteDiscovery, RemoteFs,
};
pub use session::{
    connect_and_run_pty, exec_once, PasswordPromptInfo, SshAuthMethod, SshCommand, SshConnectSpec,
    SshEvent,
};
pub use sftp::{SftpClient, SftpEntry, TransferDirection, TransferStatus};
pub use socks5::parse_proxy_address;
pub use sync::{sync_vault_over_ssh, SyncOutcome};
pub use zellij::{exec_capture, EventsEnd, ExecCapture, ZellijNotice};
