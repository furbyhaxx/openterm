//! File operations: rename, folders, permissions, deletion with counts, copy.

use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use openterm_zellij::shell_quote;
use russh_sftp::client::error::Error as ClientError;
use russh_sftp::protocol::{FileAttributes, OpenFlags, StatusCode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use super::{
    SftpClient, SftpEntry, SftpErrorKind, SftpFailure, base_name, join_path,
};
use crate::SshError;
use crate::exec::{ExecOutput, exec_collect};

/// How many deletions run on the wire at once.
const DELETE_PIPELINE: usize = 16;
/// How long a remote `cp` may take.
const COPY_TIMEOUT: Duration = Duration::from_secs(600);

/// What a folder tree holds, as found by [`SftpClient::count_tree`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeCount {
    /// Files, links and other non-folders.
    pub files: u64,
    /// Folders below the start, not counting it.
    pub dirs: u64,
    /// Sum of the file sizes.
    pub bytes: u64,
    /// `false` when counting stopped at the cap, so the real numbers are larger.
    pub complete: bool,
}

impl TreeCount {
    /// Files and folders together: what "delete N items" means.
    pub fn items(&self) -> u64 {
        self.files + self.dirs
    }
}

fn is_missing(err: &ClientError) -> bool {
    matches!(err, ClientError::Status(s) if s.status_code == StatusCode::NoSuchFile)
}

impl SftpClient {
    /// Describes `path`, following a final symbolic link. `None` when nothing is there.
    pub async fn stat(&self, path: &str) -> Result<Option<SftpEntry>, SshError> {
        match self.session().metadata(path).await {
            Ok(meta) => Ok(Some(SftpEntry::from_attrs(base_name(path).to_owned(), path.to_owned(), &meta))),
            Err(e) if is_missing(&e) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Like [`SftpClient::stat`] but describes a final symbolic link itself.
    pub async fn lstat(&self, path: &str) -> Result<Option<SftpEntry>, SshError> {
        match self.session().symlink_metadata(path).await {
            Ok(meta) => Ok(Some(SftpEntry::from_attrs(base_name(path).to_owned(), path.to_owned(), &meta))),
            Err(e) if is_missing(&e) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Whether anything is at `path`.
    pub async fn exists(&self, path: &str) -> Result<bool, SshError> {
        Ok(self.lstat(path).await?.is_some())
    }

    /// Bytes available to this account on the file system holding `path`, when the server
    /// can tell.
    pub async fn free_space(&self, path: &str) -> Option<u64> {
        let info = self.session().fs_info(path).await.ok()??;
        Some(info.blocks_avail.saturating_mul(info.fragment_size.max(1)))
    }

    /// Turns the server's bare "Failure" into the cause, by looking at what is there.
    pub(crate) async fn diagnose(&self, failure: SftpFailure, probe: Probe<'_>) -> SftpFailure {
        if failure.kind != SftpErrorKind::Other {
            return failure;
        }
        let kind = match probe {
            Probe::Exists(path) => match self.lstat(path).await {
                Ok(Some(_)) => Some(SftpErrorKind::AlreadyExists),
                _ => None,
            },
            Probe::NotEmpty(path) => match self.list_raw(path).await {
                Ok(children) if !children.is_empty() => Some(SftpErrorKind::NotEmpty),
                _ => None,
            },
            Probe::Space(path) => match self.free_space(path).await {
                Some(free) if free < 64 * 1024 => Some(SftpErrorKind::NoSpace),
                _ => None,
            },
        };
        match kind {
            Some(kind) => SftpFailure { kind, ..failure },
            None => failure,
        }
    }

    pub(crate) async fn fail_with(&self, err: ClientError, probe: Probe<'_>) -> SshError {
        SshError::Sftp(self.diagnose(SftpFailure::from_client(&err), probe).await)
    }

    /// Creates one folder.
    pub async fn mkdir(&self, path: &str) -> Result<(), SshError> {
        match self.session().create_dir(path).await {
            Ok(()) => Ok(()),
            Err(e) => Err(self.fail_with(e, Probe::Exists(path)).await),
        }
    }

    /// Creates a folder and every missing parent; an existing folder is fine.
    pub async fn mkdir_p(&self, path: &str) -> Result<(), SshError> {
        let mut cur = String::new();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            cur.push('/');
            cur.push_str(part);
            if let Err(e) = self.mkdir(&cur).await {
                match self.stat(&cur).await {
                    Ok(Some(found)) if found.is_dir => {}
                    _ => return Err(e),
                }
            }
        }
        Ok(())
    }

    /// Renames or moves `old_path` to `new_path` and fails when `new_path` exists.
    pub async fn rename(&self, old_path: &str, new_path: &str) -> Result<(), SshError> {
        match self.session().rename(old_path, new_path).await {
            Ok(()) => Ok(()),
            Err(e) => Err(self.fail_with(e, Probe::Exists(new_path)).await),
        }
    }

    /// Renames and replaces `new_path` if it exists: atomically through the server's
    /// `posix-rename` extension, otherwise by removing the old target first.
    pub async fn rename_replace(&self, old_path: &str, new_path: &str) -> Result<(), SshError> {
        if self.session().posix_rename(old_path, new_path).await? {
            return Ok(());
        }
        if let Some(existing) = self.lstat(new_path).await? {
            if existing.is_dir && !existing.is_symlink {
                return Err(SshError::Sftp(SftpFailure::remote(
                    SftpErrorKind::AlreadyExists,
                    "a folder is in the way",
                )));
            }
            self.remove_file(new_path).await?;
        }
        self.rename(old_path, new_path).await
    }

    /// Sets the permission bits of `path`.
    pub async fn chmod(&self, path: &str, mode: u32) -> Result<(), SshError> {
        let attrs = FileAttributes {
            permissions: Some(mode & 0o7777),
            ..FileAttributes::default()
        };
        Ok(self.session().set_metadata(path, attrs).await?)
    }

    /// Deletes one file or link.
    pub async fn remove_file(&self, path: &str) -> Result<(), SshError> {
        Ok(self.session().remove_file(path).await?)
    }

    /// Deletes one empty folder.
    pub async fn remove_dir(&self, path: &str) -> Result<(), SshError> {
        match self.session().remove_dir(path).await {
            Ok(()) => Ok(()),
            Err(e) => Err(self.fail_with(e, Probe::NotEmpty(path)).await),
        }
    }

    /// Lists a folder as it is: links stay links, temporary files stay visible.
    pub(crate) async fn list_raw(&self, path: &str) -> Result<Vec<SftpEntry>, SshError> {
        let base = path.trim_end_matches('/');
        Ok(self
            .session()
            .read_dir(path)
            .await?
            .map(|entry| {
                let name = entry.file_name().to_string();
                let full = join_path(base, &name);
                SftpEntry::from_attrs(name, full, &entry.metadata())
            })
            .collect())
    }

    /// Counts what is below `path` without following links, stopping after `cap` items.
    pub async fn count_tree(&self, path: &str, cap: u64, cancel: &CancellationToken) -> Result<TreeCount, SshError> {
        let mut count = TreeCount { complete: true, ..TreeCount::default() };
        let mut stack = vec![path.to_owned()];
        while let Some(dir) = stack.pop() {
            if cancel.is_cancelled() {
                return Err(SshError::Sftp(SftpFailure::cancelled()));
            }
            for entry in self.list_raw(&dir).await? {
                if entry.is_dir && !entry.is_symlink {
                    count.dirs += 1;
                    stack.push(entry.path);
                } else {
                    count.files += 1;
                    count.bytes += entry.size;
                }
                if count.items() >= cap {
                    count.complete = false;
                    return Ok(count);
                }
            }
        }
        Ok(count)
    }

    /// Deletes a file, link or whole folder tree. Links are removed, never followed.
    /// `on_removed` receives the running number of removed items. Returns that number.
    pub async fn remove_tree(
        &self,
        path: &str,
        cancel: &CancellationToken,
        mut on_removed: impl FnMut(u64) + Send,
    ) -> Result<u64, SshError> {
        let Some(top) = self.lstat(path).await? else {
            return Ok(0);
        };
        let mut removed = 0u64;
        if !top.is_dir || top.is_symlink {
            self.remove_file(path).await?;
            on_removed(1);
            return Ok(1);
        }
        let mut dirs = Vec::new();
        let mut stack = vec![path.to_owned()];
        while let Some(dir) = stack.pop() {
            let mut files = Vec::new();
            for entry in self.list_raw(&dir).await? {
                if entry.is_dir && !entry.is_symlink {
                    stack.push(entry.path);
                } else {
                    files.push(entry.path);
                }
            }
            dirs.push(dir);
            let mut results = stream::iter(files)
                .map(|file| async move { self.remove_file(&file).await })
                .buffer_unordered(DELETE_PIPELINE);
            while let Some(result) = results.next().await {
                result?;
                removed += 1;
                on_removed(removed);
                if cancel.is_cancelled() {
                    return Err(SshError::Sftp(SftpFailure::cancelled()));
                }
            }
        }
        for dir in dirs.into_iter().rev() {
            self.remove_dir(&dir).await?;
            removed += 1;
            on_removed(removed);
        }
        Ok(removed)
    }

    /// Runs a shell command on the server.
    pub async fn exec(&self, command: &str) -> Result<ExecOutput, SshError> {
        exec_collect(self.ssh(), command, None, COPY_TIMEOUT).await
    }

    /// Copies a file or folder on the server, keeping modes and times (`cp -a`). Without a
    /// usable shell a single file is copied through SFTP instead; a folder cannot be.
    pub async fn copy(&self, source: &str, target: &str) -> Result<(), SshError> {
        let command = format!("cp -a -- {} {}", shell_quote(source), shell_quote(target));
        let ran = self.exec(&command).await;
        if let Ok(out) = &ran {
            if out.success() {
                return Ok(());
            }
            let kind = classify_cp_failure(out);
            if kind != SftpErrorKind::Other {
                return Err(SshError::Sftp(SftpFailure::remote(kind, out.stderr.trim())));
            }
        }
        let Some(src) = self.stat(source).await? else {
            return Err(SshError::Sftp(SftpFailure::remote(SftpErrorKind::NotFound, source)));
        };
        if src.is_dir {
            return Err(SshError::Sftp(SftpFailure::remote(
                SftpErrorKind::Unsupported,
                "copying a folder needs a shell on the server",
            )));
        }
        self.copy_file_through_sftp(source, target, src.mode()).await
    }

    async fn copy_file_through_sftp(&self, source: &str, target: &str, mode: u32) -> Result<(), SshError> {
        let io_err = |e: std::io::Error| SshError::Sftp(SftpFailure::from_remote_io(&e));
        let mut from = self.session().open(source).await?;
        let attrs = FileAttributes {
            permissions: Some(mode & 0o777),
            ..FileAttributes::default()
        };
        let mut to = self
            .session()
            .open_with_flags_and_attributes(target, OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE, attrs)
            .await?;
        let mut buf = vec![0u8; 128 * 1024];
        let copied: Result<(), SshError> = async {
            loop {
                let n = from.read(&mut buf).await.map_err(io_err)?;
                if n == 0 {
                    return Ok(());
                }
                to.write_all(&buf[..n]).await.map_err(io_err)?;
            }
        }
        .await;
        let closed = match copied {
            Ok(()) => to.shutdown().await.map_err(io_err),
            Err(e) => Err(e),
        };
        if closed.is_err() {
            drop(to);
            let _ = self.remove_file(target).await;
        }
        closed
    }
}

/// What a failed `cp` said, as a cause. `Other` means it is not worth trusting.
fn classify_cp_failure(out: &ExecOutput) -> SftpErrorKind {
    if out.status.is_none() || out.status == Some(126) || out.status == Some(127) {
        return SftpErrorKind::Other;
    }
    super::error::classify_text(&out.stderr)
}

/// What to look at to find the cause behind a bare "Failure".
pub(crate) enum Probe<'a> {
    /// The path exists.
    Exists(&'a str),
    /// The folder has children.
    NotEmpty(&'a str),
    /// The file system holding the path is full.
    Space(&'a str),
}
