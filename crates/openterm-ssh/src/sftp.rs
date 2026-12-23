//! SFTP over an authenticated SSH connection: listing, file operations, streamed transfers and
//! editing with conflict detection.

mod edit;
mod error;
mod listing;
mod local;
mod meter;
mod ops;
mod pool;
mod transfer;

use chrono::{DateTime, Utc};
use russh::client::Handle;
use russh_sftp::client::{Config, SftpSession};
use russh_sftp::protocol::FileAttributes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::SshError;
use crate::auth::HostKeyChecker;
use crate::session::{SshConnectSpec, open_authenticated_session};

pub use edit::{FileStamp, OpenedFile, PreviewContent, SaveError, TEXT_EDIT_MAX_BYTES};
pub use error::{FailureSide, SftpErrorKind, SftpFailure, classify_text};
pub use listing::{
    ListingView, PendingRow, Row, SortKey, arrange, base_name, copy_name, is_part_name, join_path,
    keep_both_name, natural_cmp, parent_path, part_name, short_id, split_extension,
};
pub use local::{LocalDir, LocalEntry, LocalFile, LocalSink, PathDir, PathFile};
pub use meter::{RateEstimator, TransferUpdate};
pub use ops::TreeCount;
pub use pool::SftpPool;
pub use transfer::{
    ConflictPolicy, DownloadDest, DownloadRequest, TransferControl, TransferFailure, TransferSummary,
    UploadRequest, download, upload,
};

/// One name in a remote folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SftpEntry {
    /// The last path component.
    pub name: String,
    /// The absolute path.
    pub path: String,
    /// A folder, or a link that points to one.
    pub is_dir: bool,
    /// The name is a symbolic link; `is_dir` and `size` describe its target.
    pub is_symlink: bool,
    /// A symbolic link whose target does not exist.
    pub link_broken: bool,
    /// Size in bytes.
    pub size: u64,
    /// The `st_mode` the server reported, type bits included.
    pub permissions: u32,
    /// Last modification time.
    pub modified: Option<DateTime<Utc>>,
}

impl SftpEntry {
    /// The permission bits without the file type, such as `0o644`.
    pub fn mode(&self) -> u32 {
        self.permissions & 0o7777
    }

    pub(crate) fn from_attrs(name: String, path: String, meta: &FileAttributes) -> Self {
        Self {
            name,
            path,
            is_dir: meta.is_dir(),
            is_symlink: meta.is_symlink(),
            link_broken: false,
            size: meta.size.unwrap_or(0),
            permissions: meta.permissions.unwrap_or(0),
            modified: meta
                .mtime
                .and_then(|t| DateTime::<Utc>::from_timestamp(i64::from(t), 0)),
        }
    }
}

/// Which way a transfer moves data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferDirection {
    /// From this device to the server.
    Upload,
    /// From the server to this device.
    Download,
}

/// Where a transfer stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferStatus {
    /// Waiting for a free slot.
    Queued,
    /// Moving data.
    Running,
    /// Finished and in place.
    Done,
    /// Stopped by an error; the text says why.
    Failed(String),
    /// Stopped by the user.
    Cancelled,
}

/// How many symbolic links of one folder are resolved in one batch.
const LINK_BATCH: usize = 48;

/// An open SFTP session on its own SSH connection. All methods take `&self`, so a client behind
/// an `Arc` serves several tasks at once.
pub struct SftpClient {
    handle: Handle<HostKeyChecker>,
    sftp: SftpSession,
}

impl SftpClient {
    /// Connects and opens the `sftp` subsystem. Host key and password questions fail closed
    /// without an event channel; see [`SftpClient::connect_with_events`].
    pub async fn connect(spec: &SshConnectSpec) -> Result<Self, SshError> {
        Self::connect_with_events(spec, None).await
    }

    /// Connects, asking `event_tx` for host key and password decisions.
    pub async fn connect_with_events(
        spec: &SshConnectSpec,
        event_tx: Option<&tokio::sync::mpsc::Sender<crate::session::SshEvent>>,
    ) -> Result<Self, SshError> {
        let handle = open_authenticated_session(spec, event_tx).await?;
        Self::over(handle).await
    }

    /// Opens the `sftp` subsystem on an SSH connection that is already authenticated.
    pub async fn over(handle: Handle<HostKeyChecker>) -> Result<Self, SshError> {
        let channel = handle
            .channel_open_session()
            .await
            .map_err(|e| SshError::Sftp(e.to_string().into()))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| SshError::Sftp(e.to_string().into()))?;
        let config = Config {
            max_concurrent_reads: 32,
            max_concurrent_writes: 32,
            max_write_packet_len: 64 * 1024,
            request_timeout_secs: 60,
            ..Config::default()
        };
        let sftp = SftpSession::new_with_config(channel.into_stream(), config).await?;
        Ok(Self { handle, sftp })
    }

    /// The SSH connection is gone. An SFTP channel can also die while this is still `false`;
    /// the next operation reports it as [`SftpErrorKind::ConnectionLost`].
    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    pub(crate) fn session(&self) -> &SftpSession {
        &self.sftp
    }

    pub(crate) fn ssh(&self) -> &Handle<HostKeyChecker> {
        &self.handle
    }

    /// The absolute form of `path`; `.` is the account's home folder.
    pub async fn canonicalize(&self, path: &str) -> Result<String, SshError> {
        Ok(self.sftp.canonicalize(path).await?.to_string())
    }

    /// Lists a folder, folders first by name. Symbolic links are resolved so a link to a folder
    /// is a folder; hidden temporary `.part` files of transfers are left out.
    pub async fn list_dir(&self, path: &str) -> Result<Vec<SftpEntry>, SshError> {
        let entries = self.sftp.read_dir(path).await?;
        let base = path.trim_end_matches('/');
        let mut out: Vec<SftpEntry> = entries
            .filter_map(|entry| {
                let name = entry.file_name().to_string();
                if is_part_name(&name) {
                    return None;
                }
                let path = join_path(base, &name);
                Some(SftpEntry::from_attrs(name, path, &entry.metadata()))
            })
            .collect();
        for batch in out.chunks_mut(LINK_BATCH) {
            let links: Vec<_> = batch.iter_mut().filter(|e| e.is_symlink).collect();
            if links.is_empty() {
                continue;
            }
            let resolved = futures_util::future::join_all(links.iter().map(|e| self.sftp.metadata(e.path.as_str()))).await;
            for (entry, target) in links.into_iter().zip(resolved) {
                match target {
                    Ok(meta) => {
                        entry.is_dir = meta.is_dir();
                        entry.size = meta.size.unwrap_or(0);
                    }
                    Err(_) => entry.link_broken = true,
                }
            }
        }
        out.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }

    /// Reads a whole file into memory. Use [`SftpClient::read_bytes_capped`] for files of
    /// unknown size.
    pub async fn read_bytes(&self, remote_path: &str) -> Result<Vec<u8>, SshError> {
        let mut file = self.sftp.open(remote_path).await?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .await
            .map_err(|e| SshError::Sftp(SftpFailure::from_remote_io(&e)))?;
        Ok(buf)
    }

    /// Reads at most `max_bytes` from `remote_path`, returning `(bytes, truncated)`.
    pub async fn read_bytes_capped(
        &self,
        remote_path: &str,
        max_bytes: usize,
    ) -> Result<(Vec<u8>, bool), SshError> {
        let mut file = self.sftp.open(remote_path).await?;
        let mut out = Vec::new();
        let mut chunk = [0u8; 32 * 1024];
        let mut truncated = false;
        loop {
            let n = file
                .read(&mut chunk)
                .await
                .map_err(|e| SshError::Sftp(SftpFailure::from_remote_io(&e)))?;
            if n == 0 {
                break;
            }
            let remaining = max_bytes.saturating_sub(out.len());
            if n > remaining {
                out.extend_from_slice(&chunk[..remaining]);
                truncated = true;
                break;
            }
            out.extend_from_slice(&chunk[..n]);
            if out.len() >= max_bytes {
                let extra = file
                    .read(&mut [0u8; 1])
                    .await
                    .map_err(|e| SshError::Sftp(SftpFailure::from_remote_io(&e)))?;
                truncated = extra > 0;
                break;
            }
        }
        Ok((out, truncated))
    }

    /// Writes `bytes` to `remote_path`, creating or truncating it in place. A reader can see a
    /// half-written file; use [`SftpClient::save_text`] where that matters.
    pub async fn write_bytes(&self, remote_path: &str, bytes: &[u8]) -> Result<(), SshError> {
        let mut file = self.sftp.create(remote_path).await?;
        let io_err = |e: std::io::Error| SshError::Sftp(SftpFailure::from_remote_io(&e));
        file.write_all(bytes).await.map_err(io_err)?;
        file.shutdown().await.map_err(io_err)?;
        Ok(())
    }

    /// Writes shared bytes into a fresh file in the server's `/tmp` and returns its path.
    pub async fn upload_temp_file(&self, file_name: &str, bytes: &[u8]) -> Result<String, SshError> {
        let safe: String = file_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
            .collect();
        let path = format!("/tmp/openterm-{}-{safe}", Uuid::new_v4().simple());
        self.write_bytes(&path, bytes).await?;
        Ok(path)
    }
}
