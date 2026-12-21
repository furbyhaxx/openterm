use chrono::Utc;
use uuid::Uuid;

use super::*;
use crate::KeyKind;

const HOME: &str = "/home/furby";

fn key(remote_path: &str, label: &str, fingerprint: &str) -> ImportKey {
    ImportKey {
        remote_path: remote_path.into(),
        record: SshKeyRecord {
            id: Uuid::new_v4(),
            label: label.into(),
            kind: KeyKind::Ed25519,
            fingerprint_sha256: fingerprint.into(),
            public_key_openssh: format!("ssh-ed25519 AAAA{label}"),
            private_key_pem: Some("PEM".into()),
            passphrase: None,
            certificate_openssh: None,
            source_path: None,
            updated_at: Utc::now(),
        },
    }
}

const CONFIG: &str = "\
Host bastion
  HostName bastion.example.com
  User jump
  IdentityFile ~/.ssh/id_work

Host web1
  HostName 10.0.0.11
  ProxyJump bastion
  IdentityFile /home/furby/.ssh/id_ed25519
  LocalForward 8080 127.0.0.1:80

Host db1
  HostName 10.0.0.12
  ProxyJump ops@bastion.example.com:2222
  IdentityFile ~/legacy/id_dsa

Host plain
  HostName 10.0.0.13
";

fn source() -> ImportSource {
    ImportSource {
        home: HOME.into(),
        config: Some(CONFIG.into()),
        known_hosts: Some(
            "devsrv01 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n\
             |1|c2FsdA==|aGFzaA== ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl\n\
             [10.0.0.11]:2222 ssh-rsa AAAAB3NzaC1yc2E=\n"
                .into(),
        ),
        keys: vec![
            key("~/.ssh/id_ed25519", "id_ed25519", "SHA256:default"),
            key("/home/furby/.ssh/id_work", "id_work", "SHA256:work"),
            key("~/.ssh/id_unused", "id_unused", "SHA256:unused"),
        ],
        ..ImportSource::default()
    }
}

fn host<'a>(v: &'a Vault, label: &str) -> &'a Host {
    v.hosts.iter().find(|h| h.label == label).unwrap()
}

fn key_id(v: &Vault, fingerprint: &str) -> Uuid {
    v.keys.iter().find(|k| k.fingerprint_sha256 == fingerprint).unwrap().id
}

#[test]
fn identity_files_map_to_imported_keys_and_default_key_fills_the_rest() {
    let mut vault = Vault::default();
    let src = source();
    apply_import(&mut vault, &src, &ImportChoice::all(&src));

    assert_eq!(host(&vault, "bastion").key_id, Some(key_id(&vault, "SHA256:work")));
    assert_eq!(host(&vault, "bastion").identity_file_path, None);
    assert_eq!(host(&vault, "web1").key_id, Some(key_id(&vault, "SHA256:default")));
    assert_eq!(host(&vault, "plain").key_id, Some(key_id(&vault, "SHA256:default")));

    let db1 = host(&vault, "db1");
    assert_eq!(db1.key_id, None);
    assert_eq!(db1.identity_file_path, None);
    assert!(db1.notes.contains("~/legacy/id_dsa"), "unmapped path survives as a note: {}", db1.notes);
}

#[test]
fn proxy_jump_alias_links_to_the_jump_host() {
    let mut vault = Vault::default();
    let src = source();
    apply_import(&mut vault, &src, &ImportChoice::all(&src));

    let bastion = host(&vault, "bastion").id;
    let web1 = host(&vault, "web1");
    assert_eq!(web1.jump_host_id, Some(bastion));
    assert_eq!(web1.proxy_jump_spec.as_deref(), Some("bastion"));

    let db1 = host(&vault, "db1");
    assert_eq!(db1.jump_host_id, None, "user@host:port hops stay a spec");
    assert_eq!(db1.proxy_jump_spec.as_deref(), Some("ops@bastion.example.com:2222"));
}

#[test]
fn unticked_keys_are_not_added_and_hosts_fall_back_to_a_note() {
    let mut vault = Vault::default();
    let src = source();
    let mut choice = ImportChoice::all(&src);
    choice.keys = false;
    let summary = apply_import(&mut vault, &src, &choice);

    assert!(vault.keys.is_empty());
    assert!(summary.keys.is_empty());
    assert_eq!(host(&vault, "web1").key_id, None);
    assert!(host(&vault, "web1").notes.contains("id_ed25519"));
}

#[test]
fn existing_keychain_key_is_reused_by_fingerprint() {
    let mut vault = Vault::default();
    let mut already = key("~/.ssh/other", "My laptop key", "SHA256:default").record;
    already.private_key_pem = Some("OTHER".into());
    let existing_id = already.id;
    vault.keys.push(already);

    let src = source();
    let summary = apply_import(&mut vault, &src, &ImportChoice::all(&src));

    assert_eq!(summary.keys_existing, 1);
    assert_eq!(summary.keys.len(), 2);
    assert_eq!(vault.keys.len(), 3);
    assert_eq!(host(&vault, "web1").key_id, Some(existing_id));
}

#[test]
fn existing_hosts_are_skipped_together_with_their_forwards() {
    let mut vault = Vault::default();
    vault.hosts.push(Host::new("web1", "10.0.0.11"));
    let src = source();
    let summary = apply_import(&mut vault, &src, &ImportChoice::all(&src));

    assert_eq!(summary.hosts_existing, 1);
    assert_eq!(summary.forwards, 0, "the only forward belongs to the skipped web1");
    assert!(vault.port_forwards.is_empty());
    assert_eq!(vault.hosts.iter().filter(|h| h.label == "web1").count(), 1);
}

#[test]
fn forwards_follow_their_new_host() {
    let mut vault = Vault::default();
    let src = source();
    let summary = apply_import(&mut vault, &src, &ImportChoice::all(&src));

    assert_eq!(summary.forwards, 1);
    assert_eq!(vault.port_forwards[0].host_id, host(&vault, "web1").id);
}

#[test]
fn known_hosts_skip_hashed_entries_and_duplicates() {
    let mut vault = Vault::default();
    let src = source();
    let first = apply_import(&mut vault, &src, &ImportChoice::all(&src));
    assert_eq!(first.known_hosts, 2);
    assert_eq!(first.known_hosts_hashed, 1);

    let again = apply_import(&mut vault, &src, &ImportChoice::all(&src));
    assert_eq!(again.known_hosts, 0);
    assert_eq!(again.known_hosts_existing, 2);
    assert_eq!(vault.known_hosts.len(), 2);
}

#[test]
fn preview_matches_apply_and_leaves_the_vault_alone() {
    let vault = Vault::default();
    let src = source();
    let preview = preview_import(&vault, &src);
    assert!(vault.hosts.is_empty() && vault.keys.is_empty());

    let mut applied = vault.clone();
    let done = apply_import(&mut applied, &src, &ImportChoice::all(&src));
    assert_eq!(preview.hosts, done.hosts);
    assert_eq!(preview.keys, done.keys);
    assert_eq!(preview.total(), done.total());
    assert_eq!(done.hosts.len(), 4);
}

#[test]
fn vault_bundles_merge_only_when_chosen() {
    let mut remote = Vault::default();
    remote.snippets.clear();
    remote.hosts.push(Host::new("from-bundle", "192.0.2.7"));
    let src = ImportSource {
        vaults: vec![ImportVault {
            label: "vault.openterm.enc".into(),
            vault: remote,
        }],
        ..ImportSource::default()
    };

    let mut vault = Vault::default();
    let mut off = ImportChoice::all(&src);
    off.vaults = vec![false];
    apply_import(&mut vault, &src, &off);
    assert!(vault.hosts.is_empty());

    let summary = apply_import(&mut vault, &src, &ImportChoice::all(&src));
    assert_eq!(vault.hosts.len(), 1);
    assert_eq!(summary.vault_merges[0].1.hosts_added, 1);
    assert_eq!(summary.total(), 1);
}

#[test]
fn unpicked_key_files_still_link_when_the_keychain_holds_them() {
    let mut vault = Vault::default();
    let held = key("~/.ssh/elsewhere", "Imported earlier", "SHA256:work").record;
    let held_id = held.id;
    vault.keys.push(held);

    let src = ImportSource {
        home: HOME.into(),
        config: Some(CONFIG.into()),
        other_keys: vec![
            ("/home/furby/.ssh/id_work".into(), "SHA256:work".into()),
            ("/home/furby/.ssh/id_ed25519".into(), "SHA256:not-held".into()),
        ],
        ..ImportSource::default()
    };
    apply_import(&mut vault, &src, &ImportChoice::all(&src));

    assert_eq!(host(&vault, "bastion").key_id, Some(held_id));
    assert_eq!(host(&vault, "web1").key_id, None, "its key is neither picked nor in the keychain");
    assert_eq!(vault.keys.len(), 1);
}
