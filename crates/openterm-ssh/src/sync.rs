use chrono::Utc;
use openterm_core::{decrypt_vault, encrypt_vault, merge_vaults, MergeReport, Vault};

use tokio::sync::mpsc;

use crate::session::{SshConnectSpec, SshEvent};
use crate::sftp::SftpClient;
use crate::SshError;

#[derive(Clone, Debug)]
pub struct SyncOutcome {
    pub merged: Vault,
    pub report: MergeReport,
    pub remote_path: String,
    pub created_remote: bool,
}

async fn resolve_remote_path(sftp: &SftpClient, path: &str) -> Result<String, SshError> {
    if path.starts_with('/') {
        return Ok(path.to_owned());
    }
    let home = sftp.canonicalize(".").await.unwrap_or_else(|_| ".".into());
    Ok(format!("{}/{}", home.trim_end_matches('/'), path))
}

/// Merges `local` with the encrypted vault at `remote_path` and writes the result back. The file
/// is created when the server has none; any other trouble reading it stops the sync, so a vault
/// that could not be read is never replaced. The version before this sync stays beside it as
/// `<file>.bak`. `questions` receives host-key and password questions; without it both are refused.
pub async fn sync_vault_over_ssh(
    spec: &SshConnectSpec,
    remote_path: &str,
    local: &Vault,
    passphrase: &str,
    include_secrets: bool,
    questions: Option<&mpsc::Sender<SshEvent>>,
) -> Result<SyncOutcome, SshError> {
    let sftp = SftpClient::connect_with_events(spec, questions).await?;
    let resolved = resolve_remote_path(&sftp, remote_path).await?;
    let previous = match sftp.stat(&resolved).await? {
        Some(_) => Some(sftp.read_bytes(&resolved).await?),
        None => None,
    };
    let (mut merged, report) = match &previous {
        Some(bytes) => merge_vaults(local, &decrypt_vault(bytes, passphrase)?, include_secrets),
        None => (local.clone(), MergeReport::default()),
    };
    merged.sync.last_synced_at = Some(Utc::now());
    merged.updated_at = Utc::now();
    let bundle = encrypt_vault(&merged, passphrase)?;

    if let Some(bytes) = &previous {
        sftp.write_bytes(&format!("{resolved}.bak"), bytes).await?;
    } else if let Some((parent, _)) = resolved.rsplit_once('/')
        && !parent.is_empty()
    {
        mkdir_p(&sftp, parent).await?;
    }
    let tmp = format!("{resolved}.tmp");
    sftp.write_bytes(&tmp, &bundle).await?;
    sftp.rename_replace(&tmp, &resolved).await?;

    Ok(SyncOutcome {
        merged,
        report,
        remote_path: resolved,
        created_remote: previous.is_none(),
    })
}

async fn mkdir_p(sftp: &SftpClient, dir: &str) -> Result<(), SshError> {
    let mut cur = String::new();
    for part in dir.split('/').filter(|p| !p.is_empty()) {
        cur.push('/');
        cur.push_str(part);
        let _ = sftp.mkdir(&cur).await;
    }
    Ok(())
}
