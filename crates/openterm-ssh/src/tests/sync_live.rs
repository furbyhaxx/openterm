//! Vault sync against a throwaway local `sshd`.

use std::os::unix::fs::PermissionsExt;

use openterm_core::{Host, Vault};

use super::sshd::TestSshd;
use crate::{SshError, sync_vault_over_ssh};

fn vault_with(host: &str) -> Vault {
    let mut vault = Vault::default();
    vault.hosts.push(Host::new(host, format!("{host}.example")));
    vault
}

fn labels(vault: &Vault) -> Vec<&str> {
    let mut labels: Vec<&str> = vault.hosts.iter().map(|h| h.label.as_str()).collect();
    labels.sort_unstable();
    labels
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn two_devices_meet_in_one_file_and_an_unreadable_file_is_never_replaced() {
    let sshd = TestSshd::start(false);
    let file = sshd.workdir("home").join("deep/er/vault.enc");
    let path = file.to_string_lossy().into_owned();
    let spec = sshd.spec();

    let phone = sync_vault_over_ssh(&spec, &path, &vault_with("phone"), "pass", true, None).await.unwrap();
    assert!(phone.created_remote);
    let desk = sync_vault_over_ssh(&spec, &path, &vault_with("desk"), "pass", true, None).await.unwrap();
    assert!(!desk.created_remote);
    assert_eq!(labels(&desk.merged), ["desk", "phone"]);
    let again = sync_vault_over_ssh(&spec, &path, &phone.merged, "pass", true, None).await.unwrap();
    assert_eq!(labels(&again.merged), ["desk", "phone"]);

    let before = std::fs::read(&file).unwrap();
    let wrong = sync_vault_over_ssh(&spec, &path, &vault_with("x"), "other", true, None).await;
    assert!(matches!(wrong, Err(SshError::Core(_))), "{wrong:?}");
    assert_eq!(std::fs::read(&file).unwrap(), before);

    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let unreadable = sync_vault_over_ssh(&spec, &path, &vault_with("x"), "pass", true, None).await;
    assert!(matches!(unreadable, Err(SshError::Sftp(_))), "{unreadable:?}");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before);
}
