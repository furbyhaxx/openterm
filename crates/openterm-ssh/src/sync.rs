use chrono::Utc;
use openterm_core::{decrypt_vault, encrypt_vault, merge_vaults, MergeReport, Vault};

use crate::session::SshConnectSpec;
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

pub async fn pull_remote_vault(
    spec: &SshConnectSpec,
    remote_path: &str,
    passphrase: &str,
) -> Result<Vault, SshError> {
    let sftp = SftpClient::connect(spec).await?;
    let resolved = resolve_remote_path(&sftp, remote_path).await?;
    let bytes = sftp.read_bytes(&resolved).await?;
    Ok(decrypt_vault(&bytes, passphrase)?)
}

pub async fn push_remote_vault(
    spec: &SshConnectSpec,
    remote_path: &str,
    vault: &Vault,
    passphrase: &str,
) -> Result<String, SshError> {
    let sftp = SftpClient::connect(spec).await?;
    let resolved = resolve_remote_path(&sftp, remote_path).await?;
    if let Some((parent, _)) = resolved.rsplit_once('/') {
        if !parent.is_empty() {
            let _ = mkdir_p(&sftp, parent).await;
        }
    }
    let bundle = encrypt_vault(vault, passphrase)?;
    let tmp = format!("{resolved}.tmp");
    let bak = format!("{resolved}.bak");
    sftp.write_bytes(&tmp, &bundle).await?;
    let _ = sftp.remove_file(&bak).await;
    let _ = sftp.rename(&resolved, &bak).await;
    sftp.rename(&tmp, &resolved).await?;
    Ok(resolved)
}

pub async fn sync_vault_over_ssh(
    spec: &SshConnectSpec,
    remote_path: &str,
    local: &Vault,
    passphrase: &str,
    include_secrets: bool,
) -> Result<SyncOutcome, SshError> {
    let sftp = SftpClient::connect(spec).await?;
    let resolved = resolve_remote_path(&sftp, remote_path).await?;
    let (mut merged, report, created_remote) = match sftp.read_bytes(&resolved).await {
        Ok(bytes) => {
            let remote = decrypt_vault(&bytes, passphrase)?;
            let (m, r) = merge_vaults(local, &remote, include_secrets);
            (m, r, false)
        }
        Err(_) => (local.clone(), MergeReport::default(), true),
    };
    merged.sync.last_synced_at = Some(Utc::now());
    merged.updated_at = Utc::now();

    if let Some((parent, _)) = resolved.rsplit_once('/') {
        if !parent.is_empty() {
            let _ = mkdir_p(&sftp, parent).await;
        }
    }
    let bundle = encrypt_vault(&merged, passphrase)?;
    let tmp = format!("{resolved}.tmp");
    let bak = format!("{resolved}.bak");
    sftp.write_bytes(&tmp, &bundle).await?;
    if !created_remote {
        let _ = sftp.remove_file(&bak).await;
        let _ = sftp.rename(&resolved, &bak).await;
    }
    sftp.rename(&tmp, &resolved).await?;

    Ok(SyncOutcome {
        merged,
        report,
        remote_path: resolved,
        created_remote,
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
