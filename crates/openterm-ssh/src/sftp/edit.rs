//! Opening a remote file for preview or editing, and saving an edit without ever leaving a
//! half-written file behind or overwriting a change somebody else made meanwhile.

use std::fmt;

use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::AsyncWriteExt;

use super::{SftpClient, SftpErrorKind, SftpFailure, base_name, join_path, parent_path, part_name, short_id};
use crate::SshError;
use super::error::failure_of;
use super::ops::Probe;

/// Text files up to this size open in the editor.
pub const TEXT_EDIT_MAX_BYTES: u64 = 2 * 1024 * 1024;
/// A larger text file shows its first bytes, read-only.
const TEXT_PREVIEW_BYTES: usize = 256 * 1024;
/// Images up to this size are fetched for preview.
const IMAGE_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// How much of a file decides what kind it is.
const SNIFF_BYTES: usize = 8 * 1024;

/// What a file looked like when it was opened. A save compares it with the server's current
/// state to notice that somebody else changed the file meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileStamp {
    /// Size in bytes.
    pub size: u64,
    /// Modification time in seconds since the Unix epoch, when the server reports one.
    pub modified: Option<i64>,
}

/// What a file shows as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewContent {
    /// UTF-8 text. `editable` is false for a file that was cut short.
    Text {
        /// The text, or its beginning when `truncated`.
        text: String,
        /// The editor may save it back.
        editable: bool,
        /// Only the beginning of a larger file.
        truncated: bool,
    },
    /// A picture a viewer can decode.
    Image {
        /// The encoded file as the server has it.
        bytes: Vec<u8>,
        /// Its media type, such as `image/png`.
        mime: &'static str,
    },
    /// Something to download rather than show.
    Binary {
        /// What it is, such as `ELF executable`, or `Binary data`.
        kind: &'static str,
    },
}

/// A remote file opened for preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedFile {
    /// The real path after resolving links.
    pub path: String,
    /// The file's state at open time.
    pub stamp: FileStamp,
    /// Permission bits such as `0o644`.
    pub mode: u32,
    /// What to show.
    pub content: PreviewContent,
}

/// Why a save did not happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// The file changed (or vanished) on the server since it was opened. Saving again with
    /// `overwrite_changed` replaces it anyway.
    Changed {
        /// The file now, `None` when it was deleted.
        now: Option<FileStamp>,
    },
    /// The write failed.
    Failed(SftpFailure),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Changed { now: Some(_) } => f.write_str("the file changed on the server since you opened it"),
            Self::Changed { now: None } => f.write_str("the file was deleted on the server since you opened it"),
            Self::Failed(failure) => failure.fmt(f),
        }
    }
}

#[derive(Debug)]
enum Sniffed {
    Text,
    Image(&'static str),
    Binary(&'static str),
}

fn classify_bytes(head: &[u8]) -> Sniffed {
    const IMAGES: [(&[u8], &str); 5] = [
        (b"\x89PNG\r\n\x1a\n", "image/png"),
        (b"\xff\xd8\xff", "image/jpeg"),
        (b"GIF8", "image/gif"),
        (b"BM", "image/bmp"),
        (b"RIFF", "image/webp"),
    ];
    for (magic, mime) in IMAGES {
        if head.starts_with(magic) && (magic != b"RIFF" || head.get(8..12) == Some(b"WEBP")) && (magic != b"BM" || head.len() > 14) {
            return Sniffed::Image(mime);
        }
    }
    const BINARIES: [(&[u8], &str); 10] = [
        (b"\x7fELF", "ELF executable"),
        (b"\x1f\x8b", "gzip archive"),
        (b"PK\x03\x04", "zip archive"),
        (b"%PDF-", "PDF document"),
        (b"SQLite format 3\0", "SQLite database"),
        (b"7z\xbc\xaf\x27\x1c", "7-Zip archive"),
        (b"\x28\xb5\x2f\xfd", "Zstandard archive"),
        (b"\xfd7zXZ\0", "xz archive"),
        (b"BZh", "bzip2 archive"),
        (b"MZ", "Windows executable"),
    ];
    for (magic, kind) in BINARIES {
        if head.starts_with(magic) {
            return Sniffed::Binary(kind);
        }
    }
    if head.contains(&0) {
        return Sniffed::Binary("Binary data");
    }
    match std::str::from_utf8(head) {
        Ok(_) => Sniffed::Text,
        // The sniff window may cut a multi-byte character in two.
        Err(e) if e.error_len().is_none() && head.len() - e.valid_up_to() < 4 => Sniffed::Text,
        Err(_) => Sniffed::Binary("Text in another encoding"),
    }
}

impl SftpClient {
    /// Opens `path` for preview: follows links, decides what the file is by its first bytes and
    /// reads what the preview needs. Text up to [`TEXT_EDIT_MAX_BYTES`] comes back editable.
    pub async fn open_for_preview(&self, path: &str) -> Result<OpenedFile, SshError> {
        let real = self.canonicalize(path).await.unwrap_or_else(|_| path.to_owned());
        let Some(meta) = self.stat(&real).await? else {
            return Err(SshError::Sftp(SftpFailure::remote(SftpErrorKind::NotFound, real)));
        };
        if meta.is_dir {
            return Err(SshError::Sftp(SftpFailure::remote(SftpErrorKind::Unsupported, "a folder has no preview")));
        }
        let stamp = FileStamp { size: meta.size, modified: meta.modified.map(|t| t.timestamp()) };
        let (head, _) = self.read_bytes_capped(&real, SNIFF_BYTES).await?;
        let content = match classify_bytes(&head) {
            Sniffed::Image(mime) if meta.size <= IMAGE_MAX_BYTES => {
                let (bytes, _) = self.read_bytes_capped(&real, IMAGE_MAX_BYTES as usize).await?;
                PreviewContent::Image { bytes, mime }
            }
            Sniffed::Image(_) => PreviewContent::Binary { kind: "Large image" },
            Sniffed::Binary(kind) => PreviewContent::Binary { kind },
            Sniffed::Text => {
                let whole = meta.size <= TEXT_EDIT_MAX_BYTES;
                let limit = if whole { TEXT_EDIT_MAX_BYTES as usize } else { TEXT_PREVIEW_BYTES };
                let (bytes, truncated) = self.read_bytes_capped(&real, limit).await?;
                match String::from_utf8(bytes) {
                    Ok(text) => PreviewContent::Text { text, editable: whole && !truncated, truncated },
                    Err(e) => match e.utf8_error().error_len() {
                        None if truncated => {
                            let valid = e.utf8_error().valid_up_to();
                            let mut bytes = e.into_bytes();
                            bytes.truncate(valid);
                            PreviewContent::Text { text: String::from_utf8_lossy(&bytes).into_owned(), editable: false, truncated }
                        }
                        _ => PreviewContent::Binary { kind: "Text in another encoding" },
                    },
                }
            }
        };
        Ok(OpenedFile { path: real, mode: meta.mode(), stamp, content })
    }

    /// Replaces the content of `path` with `content`: written to a hidden temporary sibling that
    /// takes the old permission bits, then renamed over the file, so a reader sees the old or
    /// the new file and never half of one. When the file differs from `opened` the save stops
    /// with [`SaveError::Changed`] unless `overwrite_changed` is set. Links are followed; the
    /// file keeps its mode but belongs to the saving account afterwards. Returns the new state.
    pub async fn save_text(
        &self,
        path: &str,
        content: &[u8],
        opened: &FileStamp,
        overwrite_changed: bool,
    ) -> Result<FileStamp, SaveError> {
        let failed = |e: SshError| SaveError::Failed(failure_of(e));
        let real = self.canonicalize(path).await.unwrap_or_else(|_| path.to_owned());
        let current = self.stat(&real).await.map_err(failed)?;
        let mode = match &current {
            Some(cur) => {
                let now = FileStamp { size: cur.size, modified: cur.modified.map(|t| t.timestamp()) };
                if now != *opened && !overwrite_changed {
                    return Err(SaveError::Changed { now: Some(now) });
                }
                cur.mode() & 0o777
            }
            None if overwrite_changed => 0o644,
            None => return Err(SaveError::Changed { now: None }),
        };

        let dir = parent_path(&real);
        let part = join_path(&dir, &part_name(base_name(&real), &short_id()));
        let private = FileAttributes { permissions: Some(0o600), ..FileAttributes::default() };
        let mut file = self
            .session()
            .open_with_flags_and_attributes(part.as_str(), OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE, private)
            .await
            .map_err(|e| failed(e.into()))?;
        let written = async {
            file.write_all(content).await.map_err(|e| SftpFailure::from_remote_io(&e))?;
            let keep = FileAttributes { permissions: Some(mode), ..FileAttributes::default() };
            file.set_metadata(keep).await.map_err(|e| SftpFailure::from_client(&e))?;
            file.shutdown().await.map_err(|e| SftpFailure::from_remote_io(&e))
        }
        .await;
        if let Err(failure) = written {
            drop(file);
            let _ = self.remove_file(&part).await;
            return Err(SaveError::Failed(self.diagnose(failure, Probe::Space(&dir)).await));
        }
        if let Err(e) = self.rename_replace(&part, &real).await {
            let _ = self.remove_file(&part).await;
            return Err(failed(e));
        }
        let saved = self.stat(&real).await.map_err(failed)?;
        Ok(saved
            .map(|e| FileStamp { size: e.size, modified: e.modified.map(|t| t.timestamp()) })
            .unwrap_or(FileStamp { size: content.len() as u64, modified: None }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_file_is_decides_by_its_first_bytes() {
        std::assert_matches!(classify_bytes(b"#!/bin/sh\necho hi\n"), Sniffed::Text);
        std::assert_matches!(classify_bytes(b""), Sniffed::Text);
        std::assert_matches!(classify_bytes(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), Sniffed::Image("image/png"));
        std::assert_matches!(classify_bytes(b"\x7fELF\x02\x01\x01"), Sniffed::Binary("ELF executable"));
        std::assert_matches!(classify_bytes(b"line one\0line two"), Sniffed::Binary("Binary data"));
        std::assert_matches!(classify_bytes(b"caf\xe9 au lait"), Sniffed::Binary("Text in another encoding"));
    }

    #[test]
    fn a_sniff_window_that_cuts_a_character_in_two_is_still_text() {
        let text = "ü".repeat(10);
        let cut = &text.as_bytes()[..text.len() - 1];
        std::assert_matches!(classify_bytes(cut), Sniffed::Text);
    }
}
