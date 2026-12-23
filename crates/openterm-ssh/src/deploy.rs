//! Installing a public key on a server, the way `ssh-copy-id` does.

use std::time::Duration;

use openterm_zellij::shell_quote;
use russh::client::Handle;
use russh::keys::PublicKey;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

use crate::SshError;
use crate::auth::HostKeyChecker;
use crate::exec::exec_collect;
use crate::session::{SshConnectSpec, SshEvent, open_authenticated_session};
use crate::sftp::{SftpClient, SftpFailure, join_path};

/// Longest `authorized_keys` the SFTP fallback reads to look for the key.
const AUTHORIZED_KEYS_MAX: usize = 4 * 1024 * 1024;
/// How long the install script may run.
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(20);

/// What [`deploy_public_key`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeployOutcome {
    /// The key was in `authorized_keys` already; nothing was added.
    AlreadyPresent,
    /// The key was appended.
    Added,
}

/// One line for the account's `sh`, so csh-family login shells cope too. `$1` is the key line,
/// `$2` its base64 part. It holds no single quote, so quoting it for the login shell is plain.
const INSTALL_SCRIPT: &str = concat!(
    r#"umask 077; d="${3:-${HOME}/.ssh}"; f="${d}/authorized_keys"; "#,
    r#"mkdir -p "$d" && chmod 700 "$d" && touch "$f" && chmod 600 "$f" || exit 21; "#,
    r#"if awk -v k="$2" "BEGIN{r=1} {for(i=1;i<=NF;i++) if(\$i==k){r=0;exit}} END{exit r}" "$f"; "#,
    r#"then echo OPENTERM_PRESENT; exit 0; fi; "#,
    r#"if [ -s "$f" ] && [ "$(tail -c1 "$f" | wc -l)" -eq 0 ]; then printf "\n" >> "$f" || exit 22; fi; "#,
    r#"printf "%s\n" "$1" >> "$f" || exit 23; "#,
    r#"if command -v restorecon >/dev/null 2>&1; then restorecon -F "$d" "$f" >/dev/null 2>&1; fi; "#,
    "echo OPENTERM_ADDED",
);

/// Adds `public_key_openssh` (an `authorized_keys` style line) to the account's
/// `~/.ssh/authorized_keys` unless it is there. `~/.ssh` ends up mode 700 and the file mode
/// 600. Runs a short script on the server and, where exec is not allowed (a restricted shell
/// or an SFTP-only account), edits the file over SFTP instead. Authenticates with `spec`; a
/// host that needs a password must have it in `spec.auth`.
pub async fn deploy_public_key(spec: &SshConnectSpec, public_key_openssh: &str) -> Result<DeployOutcome, SshError> {
    deploy_public_key_with_events(spec, public_key_openssh, None).await
}

/// Like [`deploy_public_key`], with host key and password questions sent to `events`.
pub async fn deploy_public_key_with_events(
    spec: &SshConnectSpec,
    public_key_openssh: &str,
    events: Option<&mpsc::Sender<SshEvent>>,
) -> Result<DeployOutcome, SshError> {
    deploy_in(spec, public_key_openssh, events, None).await
}

/// Deploys into `ssh_dir` instead of the account's `~/.ssh`; live tests use it so they never
/// touch the real account.
pub(crate) async fn deploy_in(
    spec: &SshConnectSpec,
    public_key_openssh: &str,
    events: Option<&mpsc::Sender<SshEvent>>,
    ssh_dir: Option<&str>,
) -> Result<DeployOutcome, SshError> {
    let key = PublicKey::from_openssh(public_key_openssh.trim())
        .map_err(|e| SshError::Ssh(format!("this is not a public key: {e}")))?;
    let line = key
        .to_openssh()
        .map_err(|e| SshError::Ssh(format!("this is not a public key: {e}")))?;
    let blob = line.split_whitespace().nth(1).unwrap_or_default().to_owned();

    let session = open_authenticated_session(spec, events).await?;
    if let Some(outcome) = install_with_exec(&session, &line, &blob, ssh_dir).await {
        return Ok(outcome);
    }
    let sftp = SftpClient::over(session).await?;
    install_with_sftp(&sftp, &line, &blob, ssh_dir).await
}

/// `None` when the server would not run the script, so the caller falls back to SFTP.
pub(crate) async fn install_with_exec(session: &Handle<HostKeyChecker>, line: &str, blob: &str, ssh_dir: Option<&str>) -> Option<DeployOutcome> {
    let command = format!(
        "sh -c {} sh {} {} {}",
        shell_quote(INSTALL_SCRIPT),
        shell_quote(line),
        shell_quote(blob),
        shell_quote(ssh_dir.unwrap_or(""))
    );
    let out = exec_collect(session, &command, None, SCRIPT_TIMEOUT).await.ok()?;
    if !out.success() {
        return None;
    }
    if out.stdout.contains("OPENTERM_PRESENT") {
        Some(DeployOutcome::AlreadyPresent)
    } else if out.stdout.contains("OPENTERM_ADDED") {
        Some(DeployOutcome::Added)
    } else {
        None
    }
}

async fn install_with_sftp(sftp: &SftpClient, line: &str, blob: &str, ssh_dir: Option<&str>) -> Result<DeployOutcome, SshError> {
    let dir = match ssh_dir {
        Some(dir) => dir.to_owned(),
        None => join_path(&sftp.canonicalize(".").await?, ".ssh"),
    };
    if sftp.stat(&dir).await?.is_none() {
        sftp.mkdir(&dir).await?;
    }
    sftp.chmod(&dir, 0o700).await?;
    let file = join_path(&dir, "authorized_keys");

    let existing = match sftp.stat(&file).await? {
        Some(_) => {
            let (bytes, truncated) = sftp.read_bytes_capped(&file, AUTHORIZED_KEYS_MAX).await?;
            if truncated {
                return Err(SshError::Sftp(SftpFailure::remote(
                    crate::sftp::SftpErrorKind::Unsupported,
                    "authorized_keys is too large to check",
                )));
            }
            bytes
        }
        None => Vec::new(),
    };
    let text = String::from_utf8_lossy(&existing);
    if text.lines().any(|l| l.split_whitespace().any(|field| field == blob)) {
        sftp.chmod(&file, 0o600).await?;
        return Ok(DeployOutcome::AlreadyPresent);
    }

    let mut appended = String::new();
    if !existing.is_empty() && !existing.ends_with(b"\n") {
        appended.push('\n');
    }
    appended.push_str(line);
    appended.push('\n');
    let attrs = FileAttributes { permissions: Some(0o600), ..FileAttributes::default() };
    let mut out = sftp
        .session()
        .open_with_flags_and_attributes(file.as_str(), OpenFlags::WRITE | OpenFlags::APPEND | OpenFlags::CREATE, attrs)
        .await?;
    let io_err = |e: std::io::Error| SshError::Sftp(SftpFailure::from_remote_io(&e));
    out.write_all(appended.as_bytes()).await.map_err(io_err)?;
    out.shutdown().await.map_err(io_err)?;
    sftp.chmod(&file, 0o600).await?;
    Ok(DeployOutcome::Added)
}
