use std::collections::HashMap;

use chrono::{Duration, Utc};
use uuid::Uuid;

use super::*;
use crate::ssh_config::config_to_hosts;

#[test]
fn vault_encrypt_decrypt_roundtrip_and_wrong_passphrase() {
    let mut vault = Vault::default();
    vault.hosts.push(Host::new("devsrv01", "10.0.55.50"));
    let bundle = encrypt_vault(&vault, "correct horse battery staple").unwrap();
    assert!(bundle.starts_with(b"OTV1"));
    let decoded = decrypt_vault(&bundle, "correct horse battery staple").unwrap();
    assert_eq!(decoded.hosts.len(), 1);
    assert_eq!(decoded.hosts[0].hostname, "10.0.55.50");
    assert!(decrypt_vault(&bundle, "wrong").is_err());
}

#[test]
fn parses_ssh_config_defaults_aliases_and_forwards() {
    let cfg = r#"
Host *
  IdentityFile "~/.ssh/id_ed25519"
  ServerAliveInterval 30

Host fw01 fw01.viitrium.net
  HostName 10.10.10.10
  User vyos
  Port 10022
  ProxyJump bastion
  LocalForward 8080 127.0.0.1:80
  DynamicForward 1080
"#;
    let (hosts, forwards) = config_to_hosts(cfg);
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].label, "fw01");
    assert_eq!(hosts[0].hostname, "10.10.10.10");
    assert_eq!(hosts[0].username, "vyos");
    assert_eq!(hosts[0].port, 10022);
    assert_eq!(hosts[0].proxy_jump_spec.as_deref(), Some("bastion"));
    assert_eq!(
        hosts[0].identity_file_path.as_deref(),
        Some("~/.ssh/id_ed25519")
    );
    assert_eq!(forwards.len(), 2);
    assert_eq!(forwards[0].kind, ForwardKind::Local);
    assert_eq!(forwards[1].kind, ForwardKind::DynamicSocks5);
}

#[test]
fn merges_vaults_with_lww_and_tombstones() {
    let now = Utc::now();
    let mut local = Vault::default();
    let mut h1 = Host::new("alpha", "10.0.0.1");
    h1.updated_at = now;
    let mut h2 = Host::new("beta", "10.0.0.2");
    h2.updated_at = now;
    local.hosts = vec![h1.clone(), h2.clone()];

    let mut remote = Vault::default();
    let mut h1_new = h1.clone();
    h1_new.port = 2222;
    h1_new.updated_at = now + Duration::seconds(10);
    remote.hosts = vec![h1_new];
    remote.tombstones.push(Tombstone {
        kind: "host".into(),
        id: h2.id,
        deleted_at: now + Duration::seconds(5),
    });

    let (merged, report) = merge_vaults(&local, &remote, true);
    assert_eq!(merged.hosts.len(), 1);
    assert_eq!(merged.hosts[0].port, 2222);
    assert_eq!(report.hosts_updated, 1);
}

#[test]
fn merging_a_new_vault_keeps_edited_snippets_and_the_settings_of_this_device() {
    let mut local = Vault::default();
    local.settings.terminal_font_size = 19;
    local.snippets[0].script = "uptime".into();
    local.snippets[0].updated_at = Utc::now();
    let gone = local.snippets.remove(1).id;
    local.tombstones.push(Tombstone { kind: "snippet".into(), id: gone, deleted_at: Utc::now() });
    local.snippets[1].id = Uuid::new_v4();
    let mut remote = Vault::default();
    remote.updated_at = Utc::now() + Duration::seconds(60);
    remote.known_hosts.push(KnownHostEntry {
        id: Uuid::new_v4(),
        host_pattern: "box".into(),
        algorithm: "ssh-ed25519".into(),
        fingerprint_sha256: "SHA256:abc".into(),
        public_key_base64: String::new(),
        trusted_at: Utc::now(),
    });

    let (merged, report) = merge_vaults(&local, &remote, true);
    local.snippets.sort_by_key(|s| s.id);
    assert_eq!(merged.snippets, local.snippets);
    assert_eq!(merged.settings, local.settings);
    assert_eq!((report.snippets_merged, report.known_hosts_added), (0, 1));
}

#[test]
fn parses_quick_connect_targets() {
    let t = parse_quick_connect("ssh admin@10.0.55.50 -p 2222").unwrap();
    assert_eq!(t.username.as_deref(), Some("admin"));
    assert_eq!(t.hostname, "10.0.55.50");
    assert_eq!(t.port, 2222);

    assert!(parse_quick_connect("rm -rf build dist").is_err());

    let u = parse_quick_connect("sftp://furby@devsrv01:22/home/furby").unwrap();
    assert_eq!(u.protocol, "sftp");
    assert_eq!(u.path.as_deref(), Some("/home/furby"));
}

#[test]
fn extracts_and_renders_snippet_vars() {
    let tmpl = "docker logs {{container}} --tail {{lines}}";
    assert_eq!(extract_variables(tmpl), vec!["container", "lines"]);
    let mut vals = HashMap::new();
    vals.insert("container".into(), "api".into());
    vals.insert("lines".into(), "50".into());
    assert_eq!(render_snippet(tmpl, &vals), "docker logs api --tail 50");
}
