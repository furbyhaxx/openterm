//! What went wrong on the SFTP side, sorted into causes a person can act on.

use std::fmt;
use std::io;

use russh_sftp::client::error::Error as ClientError;
use russh_sftp::protocol::StatusCode;
use crate::SshError;


/// Why an SFTP operation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SftpErrorKind {
    /// The path does not exist (any more).
    NotFound,
    /// The account may not do this.
    PermissionDenied,
    /// Something with that name is already there.
    AlreadyExists,
    /// A folder to delete still has content.
    NotEmpty,
    /// The disk or quota is full.
    NoSpace,
    /// The SSH connection dropped or the server stopped answering.
    ConnectionLost,
    /// The user cancelled.
    Cancelled,
    /// The server does not offer what was asked for.
    Unsupported,
    /// Anything else; the server's own text is in [`SftpFailure::detail`].
    Other,
}

impl SftpErrorKind {
    /// A new connection may fix this, so the operation is worth retrying.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::ConnectionLost)
    }
}

/// Which end of a transfer failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FailureSide {
    /// The server.
    Remote,
    /// This device.
    Local,
}

/// An SFTP failure: the cause, the side it happened on and the raw text behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SftpFailure {
    /// The cause.
    pub kind: SftpErrorKind,
    /// The server or this device.
    pub side: FailureSide,
    /// The raw message of the library or the server; may be technical.
    pub detail: String,
}

impl SftpFailure {
    /// A failure on the server with raw text `detail`.
    pub fn remote(kind: SftpErrorKind, detail: impl Into<String>) -> Self {
        Self { kind, side: FailureSide::Remote, detail: detail.into() }
    }

    /// The user stopped the operation.
    pub fn cancelled() -> Self {
        Self { kind: SftpErrorKind::Cancelled, side: FailureSide::Local, detail: "cancelled".into() }
    }

    /// Sorts a library error by its status code, falling back to its text.
    pub fn from_client(err: &ClientError) -> Self {
        let kind = match err {
            ClientError::Status(status) => match status.status_code {
                StatusCode::NoSuchFile => SftpErrorKind::NotFound,
                StatusCode::PermissionDenied => SftpErrorKind::PermissionDenied,
                StatusCode::NoConnection | StatusCode::ConnectionLost => SftpErrorKind::ConnectionLost,
                StatusCode::OpUnsupported => SftpErrorKind::Unsupported,
                _ => classify_text(&status.error_message),
            },
            ClientError::Timeout => SftpErrorKind::ConnectionLost,
            ClientError::Limited(_) => SftpErrorKind::Unsupported,
            other => classify_text(&other.to_string()),
        };
        Self::remote(kind, err.to_string())
    }

    /// Sorts an error that surfaced through a remote file's reader or writer.
    pub fn from_remote_io(err: &io::Error) -> Self {
        if let Some(client) = err.get_ref().and_then(|e| e.downcast_ref::<ClientError>()) {
            return Self::from_client(client);
        }
        let kind = match err.kind() {
            io::ErrorKind::TimedOut => SftpErrorKind::ConnectionLost,
            io::ErrorKind::BrokenPipe
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::UnexpectedEof
            | io::ErrorKind::NotConnected => SftpErrorKind::ConnectionLost,
            _ => classify_text(&err.to_string()),
        };
        Self::remote(kind, err.to_string())
    }

    /// Sorts an error of this device's own file system.
    pub fn from_local_io(err: &io::Error) -> Self {
        let kind = match err.kind() {
            io::ErrorKind::NotFound => SftpErrorKind::NotFound,
            io::ErrorKind::PermissionDenied => SftpErrorKind::PermissionDenied,
            io::ErrorKind::AlreadyExists => SftpErrorKind::AlreadyExists,
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => SftpErrorKind::NoSpace,
            _ => classify_text(&err.to_string()),
        };
        Self { kind, side: FailureSide::Local, detail: err.to_string() }
    }

    /// One short sentence fragment in plain English, such as `permission denied`.
    pub fn words(&self) -> String {
        let device = match self.side {
            FailureSide::Remote => "the server",
            FailureSide::Local => "this device",
        };
        match self.kind {
            SftpErrorKind::NotFound => "it no longer exists".into(),
            SftpErrorKind::PermissionDenied => "permission denied".into(),
            SftpErrorKind::AlreadyExists => "something with that name already exists".into(),
            SftpErrorKind::NotEmpty => "the folder is not empty".into(),
            SftpErrorKind::NoSpace => format!("{device} has no space left"),
            SftpErrorKind::ConnectionLost => "the connection was lost".into(),
            SftpErrorKind::Cancelled => "cancelled".into(),
            SftpErrorKind::Unsupported => format!("{device} does not support this"),
            SftpErrorKind::Other => {
                let detail = self.detail.trim();
                if detail.is_empty() || detail.eq_ignore_ascii_case("failure") {
                    format!("{device} reported a failure")
                } else {
                    detail.to_owned()
                }
            }
        }
    }
}

impl fmt::Display for SftpFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words())
    }
}

impl From<String> for SftpFailure {
    fn from(detail: String) -> Self {
        let kind = classify_text(&detail);
        Self::remote(kind, detail)
    }
}

impl From<&str> for SftpFailure {
    fn from(detail: &str) -> Self {
        detail.to_owned().into()
    }
}

impl From<ClientError> for SshError {
    fn from(err: ClientError) -> Self {
        Self::Sftp(SftpFailure::from_client(&err))
    }
}

/// The SFTP failure behind any error an SFTP operation can return.
pub(crate) fn failure_of(err: SshError) -> SftpFailure {
    match err {
        SshError::Sftp(failure) => failure,
        SshError::Io(e) => SftpFailure::from_local_io(&e),
        SshError::Closed => SftpFailure::remote(SftpErrorKind::ConnectionLost, "connection closed"),
        other => other.to_string().into(),
    }
}

/// Reads a cause out of free text such as an `errno` description.
pub fn classify_text(text: &str) -> SftpErrorKind {
    let low = text.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| low.contains(n));
    if has(&["permission denied", "operation not permitted", "read-only file system", "access denied"]) {
        SftpErrorKind::PermissionDenied
    } else if has(&["no such file", "not found", "does not exist"]) {
        SftpErrorKind::NotFound
    } else if has(&["file exists", "already exists"]) {
        SftpErrorKind::AlreadyExists
    } else if has(&["not empty"]) {
        SftpErrorKind::NotEmpty
    } else if has(&["no space", "quota", "disk full", "not enough space"]) {
        SftpErrorKind::NoSpace
    } else if has(&["unsupported", "not supported"]) {
        SftpErrorKind::Unsupported
    } else if has(&[
        "timeout",
        "timed out",
        "closed",
        "eof",
        "broken pipe",
        "connection",
        "reset",
        "disconnect",
        "channel",
    ]) {
        SftpErrorKind::ConnectionLost
    } else {
        SftpErrorKind::Other
    }
}

#[cfg(test)]
mod tests {
    use russh_sftp::protocol::Status;

    use super::*;

    fn status(code: StatusCode, message: &str) -> ClientError {
        ClientError::Status(Status {
            id: 0,
            status_code: code,
            error_message: message.into(),
            language_tag: "en".into(),
        })
    }

    #[test]
    fn status_codes_map_to_causes() {
        let kind = |code, msg| SftpFailure::from_client(&status(code, msg)).kind;
        assert_eq!(kind(StatusCode::NoSuchFile, "No such file"), SftpErrorKind::NotFound);
        assert_eq!(kind(StatusCode::PermissionDenied, "Permission denied"), SftpErrorKind::PermissionDenied);
        assert_eq!(kind(StatusCode::NoConnection, ""), SftpErrorKind::ConnectionLost);
        assert_eq!(kind(StatusCode::Failure, "Failure"), SftpErrorKind::Other);
    }

    #[test]
    fn writer_errors_carry_only_text_and_still_sort() {
        let io_err = io::Error::other("No space left on device");
        assert_eq!(SftpFailure::from_remote_io(&io_err).kind, SftpErrorKind::NoSpace);
        let wrapped = io::Error::from(ClientError::Timeout);
        assert_eq!(SftpFailure::from_remote_io(&wrapped).kind, SftpErrorKind::ConnectionLost);
    }
}
