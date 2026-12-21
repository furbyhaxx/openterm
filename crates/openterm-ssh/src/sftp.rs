use chrono::{DateTime, Utc};
use russh::client::Handle;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::FileAttributes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::auth::HostKeyChecker;
use crate::session::{open_authenticated_session, SshConnectSpec};
use crate::SshError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SftpEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub permissions: u32,
    pub modified: Option<DateTime<Utc>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferDirection {
    Upload,
    Download,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferStatus {
    Queued,
    Running,
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct TransferProgress {
    pub id: Uuid,
    pub direction: TransferDirection,
    pub host_label: String,
    pub file_name: String,
    pub local_path: String,
    pub remote_path: String,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub status: TransferStatus,
}

pub struct SftpClient {
    _handle: Handle<HostKeyChecker>,
    sftp: SftpSession,
}
impl SftpClient {
    pub async fn connect(spec: &SshConnectSpec) -> Result<Self, SshError> {
        Self::connect_with_events(spec, None).await
    }

    pub async fn connect_with_events(
        spec: &SshConnectSpec,
        event_tx: Option<&tokio::sync::mpsc::Sender<crate::session::SshEvent>>,
    ) -> Result<Self, SshError> {
        let handle = open_authenticated_session(spec, event_tx).await?;
        let channel = handle
            .channel_open_session()
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        let sftp = SftpSession::new(channel.into_stream())
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        Ok(Self {
            _handle: handle,
            sftp,
        })
    }

    pub fn is_closed(&self) -> bool {
        self._handle.is_closed()
    }
    pub async fn canonicalize(&self, path: &str) -> Result<String, SshError> {
        self.sftp
            .canonicalize(path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))
    }

    pub async fn list_dir(&self, path: &str) -> Result<Vec<SftpEntry>, SshError> {
        let entries = self
            .sftp
            .read_dir(path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        let base = path.trim_end_matches('/');
        let mut out = Vec::new();
        for entry in entries {
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let meta = entry.metadata();
            let full_path = if base.is_empty() {
                format!("/{name}")
            } else {
                format!("{base}/{name}")
            };
            let modified = meta
                .mtime
                .and_then(|t| DateTime::<Utc>::from_timestamp(i64::from(t), 0));
            out.push(SftpEntry {
                name,
                path: full_path,
                is_dir: meta.is_dir(),
                is_symlink: meta.is_symlink(),
                size: meta.size.unwrap_or(0),
                permissions: meta.permissions.unwrap_or(0),
                modified,
            });
        }
        out.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }

    pub async fn read_bytes(&self, remote_path: &str) -> Result<Vec<u8>, SshError> {
        let mut file = self
            .sftp
            .open(remote_path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf).await?;
        Ok(buf)
    }

    /// Reads at most `max_bytes` from `remote_path`, returning `(bytes, truncated)`.
    pub async fn read_bytes_capped(
        &self,
        remote_path: &str,
        max_bytes: usize,
    ) -> Result<(Vec<u8>, bool), SshError> {
        let mut file = self
            .sftp
            .open(remote_path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        let mut out = Vec::new();
        let mut chunk = [0u8; 32 * 1024];
        let mut truncated = false;
        loop {
            let n = file.read(&mut chunk).await?;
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
                let extra = file.read(&mut [0u8; 1]).await?;
                if extra > 0 {
                    truncated = true;
                }
                break;
            }
        }
        Ok((out, truncated))
    }

    /// Streams a local file to `remote_path`, invoking `on_progress(bytes_done, total_bytes)`.
    pub async fn upload_local_file<F>(
        &self,
        local_path: &str,
        remote_path: &str,
        mut on_progress: F,
    ) -> Result<u64, SshError>
    where
        F: FnMut(u64, u64) + Send,
    {
        let mut src = tokio::fs::File::open(local_path).await?;
        let total = src.metadata().await.map(|m| m.len()).unwrap_or(0);
        let mut dst = self
            .sftp
            .create(remote_path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = src.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n]).await?;
            done += n as u64;
            on_progress(done, total);
        }
        dst.flush().await?;
        Ok(done)
    }

    /// Streams `remote_path` to `local_path`, invoking `on_progress(bytes_done, total_bytes)`.
    pub async fn download_to_local_file<F>(
        &self,
        remote_path: &str,
        local_path: &str,
        mut on_progress: F,
    ) -> Result<u64, SshError>
    where
        F: FnMut(u64, u64) + Send,
    {
        let total = self
            .sftp
            .metadata(remote_path)
            .await
            .ok()
            .and_then(|m| m.size)
            .unwrap_or(0);
        let mut src = self
            .sftp
            .open(remote_path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        let mut dst = tokio::fs::File::create(local_path).await?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = src.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n]).await?;
            done += n as u64;
            on_progress(done, total);
        }
        dst.flush().await?;
        Ok(done)
    }
    pub async fn write_bytes(&self, remote_path: &str, bytes: &[u8]) -> Result<(), SshError> {
        let mut file = self
            .sftp
            .create(remote_path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))?;
        file.write_all(bytes).await?;
        file.flush().await?;
        Ok(())
    }

    pub async fn upload_temp_file(&self, file_name: &str, bytes: &[u8]) -> Result<String, SshError> {
        let safe: String = file_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
            .collect();
        let path = format!("/tmp/openterm-{}-{safe}", Uuid::new_v4().simple());
        self.write_bytes(&path, bytes).await?;
        Ok(path)
    }

    pub async fn mkdir(&self, path: &str) -> Result<(), SshError> {
        self.sftp
            .create_dir(path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))
    }

    pub async fn remove_file(&self, path: &str) -> Result<(), SshError> {
        self.sftp
            .remove_file(path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))
    }

    pub async fn remove_dir(&self, path: &str) -> Result<(), SshError> {
        self.sftp
            .remove_dir(path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))
    }

    pub async fn rename(&self, old_path: &str, new_path: &str) -> Result<(), SshError> {
        self.sftp
            .rename(old_path, new_path)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))
    }

    pub async fn chmod(&self, path: &str, mode: u32) -> Result<(), SshError> {
        let attrs = FileAttributes {
            permissions: Some(mode),
            ..FileAttributes::default()
        };
        self.sftp
            .set_metadata(path, attrs)
            .await
            .map_err(|e| SshError::Sftp(e.to_string()))
    }
}
