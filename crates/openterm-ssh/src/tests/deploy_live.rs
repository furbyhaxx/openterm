//! Key deployment against a throwaway local `sshd`, into a scratch `.ssh` and never the real one.

use std::os::unix::fs::PermissionsExt;

use super::sshd::TestSshd;
use crate::deploy::deploy_in;
use crate::{DeployOutcome, KeySpec, generate_key};

fn mode_of(path: &std::path::Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

async fn deploys_once_with_strict_permissions(sftp_only: bool) {
    let sshd = TestSshd::start(sftp_only);
    let dir = sshd.workdir("home").join(".ssh");
    let dir_text = dir.to_string_lossy().into_owned();
    let key = generate_key("new", "me@phone", KeySpec::Ed25519).unwrap().record.public_key_openssh;
    let other = generate_key("other", "", KeySpec::EcdsaP256).unwrap().record.public_key_openssh;
    let file = dir.join("authorized_keys");

    let first = deploy_in(&sshd.spec(), &key, None, Some(&dir_text)).await.unwrap();
    assert_eq!(first, DeployOutcome::Added);
    assert_eq!(mode_of(&dir), 0o700);
    assert_eq!(mode_of(&file), 0o600);

    let second = deploy_in(&sshd.spec(), &key, None, Some(&dir_text)).await.unwrap();
    assert_eq!(second, DeployOutcome::AlreadyPresent, "running it again adds nothing");
    // The same key under a different comment is the same key.
    let recommented = format!("{} other-comment", key.split_whitespace().take(2).collect::<Vec<_>>().join(" "));
    assert_eq!(deploy_in(&sshd.spec(), &recommented, None, Some(&dir_text)).await.unwrap(), DeployOutcome::AlreadyPresent);
    assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1);

    // A file without a final newline and with loose permissions is repaired, not broken.
    std::fs::write(&file, "ssh-rsa AAAAexisting old@host").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
    assert_eq!(deploy_in(&sshd.spec(), &other, None, Some(&dir_text)).await.unwrap(), DeployOutcome::Added);
    let text = std::fs::read_to_string(&file).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text:?}");
    assert_eq!(lines[0], "ssh-rsa AAAAexisting old@host");
    assert_eq!(lines[1], other.trim());
    assert_eq!(mode_of(&file), 0o600);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn deploying_a_key_twice_adds_it_once_and_sets_700_and_600() {
    deploys_once_with_strict_permissions(false).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn deploying_works_over_sftp_where_the_account_cannot_run_commands() {
    deploys_once_with_strict_permissions(true).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn a_key_with_shell_metacharacters_in_its_comment_is_stored_as_text_only() {
    let sshd = TestSshd::start(false);
    let dir = sshd.workdir("home").join(".ssh");
    let marker = sshd.workdir("home").join("pwned");
    let comment = format!("x';touch {};echo '$(touch {})`id`", marker.display(), marker.display());
    let mut record = generate_key("k", "", KeySpec::Ed25519).unwrap().record;
    record.public_key_openssh = format!("{} {comment}", record.public_key_openssh.trim());
    let session = crate::session::open_authenticated_session(&sshd.spec(), None).await.unwrap();
    let blob = record.public_key_openssh.split_whitespace().nth(1).unwrap();
    let outcome = crate::deploy::install_with_exec(&session, &record.public_key_openssh, blob, Some(&dir.to_string_lossy())).await;
    assert_eq!(outcome, Some(DeployOutcome::Added), "the install script ran over exec, not the SFTP fallback");
    assert!(!marker.exists(), "the comment ran as a command");
    let stored = std::fs::read_to_string(dir.join("authorized_keys")).unwrap();
    assert!(stored.trim_end().ends_with(&comment), "{stored}");
}
