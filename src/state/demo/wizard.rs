//! The import wizard's scenes and the sample server they browse.

use openterm_core::{encrypt_vault, Host, KeyKind, Vault};
use openterm_ssh::{
    generate_keypair, DiscoveredConfig, DiscoveredKey, DiscoveredKnownHosts, DiscoveredVault, RemoteDiscovery,
    SshError,
};

use super::sample;
use crate::state::import_wizard::{LoginAuth, ServerLogin};
use crate::state::State;

const ENCRYPTED_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABDcU4GfWj
7VsEmoj7P0Pv5/AAAAIAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAIFHVNQKpnxFtyZ44
AwjAvVefxjFg5hu5/IE+7xZuewI1AAAAoDHxXll+4JQWtVUaT6QCX4Qi4lIzykKKWi5NGn
1ghJTsUeFnj133Z8qROdsP6RnE28iZ6RknxPt3QhRjPmEIsmus10RpcC3d7ucsGbF9gUGY
PbxH+fdGryt0K30CYFc3O1W7obL5iz3va3I3PwMC7NgWrGsu+GxUXgxH/71wNAn7grIJZT
y6PQ3kNt774gf/EL37vEKJTE8nMunQhWHYliA=
-----END OPENSSH PRIVATE KEY-----
";
pub(crate) const VAULT_PASSPHRASE: &str = "vault-pass";

const CONFIG: &str = "\
Host bastion
  HostName bastion.example.com
  User jump
  IdentityFile ~/.ssh/id_work

Host web1
  HostName 10.0.0.11
  User deploy
  ProxyJump bastion
  LocalForward 8080 127.0.0.1:80

Host legacy
  HostName 10.0.0.99
  IdentityFile ~/old/dsa_key
";

/// A server holding a config, known hosts, a plain and a passphrase-protected key, and a vault bundle.
pub(crate) fn discovery() -> Result<RemoteDiscovery, SshError> {
    let plain = generate_keypair("plain", KeyKind::Ed25519)?.record;
    let mut bundle = Vault::default();
    bundle.snippets.clear();
    bundle.hosts.push(Host::new("from-bundle", "192.0.2.7"));

    Ok(RemoteDiscovery {
        home: "/home/u".into(),
        config: Some(DiscoveredConfig {
            path: "/home/u/.ssh/config".into(),
            included_files: Vec::new(),
            text: CONFIG.into(),
            host_count: 3,
        }),
        known_hosts: Some(DiscoveredKnownHosts {
            path: "/home/u/.ssh/known_hosts".into(),
            text: format!("a.example {}\n", plain.public_key_openssh),
            entries: 1,
            hashed: 0,
        }),
        keys: vec![
            DiscoveredKey {
                path: "/home/u/.ssh/id_ed25519".into(),
                name: "id_ed25519".into(),
                pem: plain.private_key_pem.clone().unwrap_or_default(),
                kind: KeyKind::Ed25519,
                fingerprint: Some(plain.fingerprint_sha256.clone()),
                public_key_openssh: Some(plain.public_key_openssh.clone()),
                encrypted: false,
            },
            DiscoveredKey {
                path: "/home/u/.ssh/id_work".into(),
                name: "id_work".into(),
                pem: ENCRYPTED_KEY.into(),
                kind: KeyKind::Ed25519,
                fingerprint: None,
                public_key_openssh: None,
                encrypted: true,
            },
        ],
        vaults: vec![DiscoveredVault {
            path: "/home/u/.config/openterm/vault.openterm.enc".into(),
            name: "vault.openterm.enc".into(),
            bytes: encrypt_vault(&bundle, VAULT_PASSPHRASE)?,
        }],
        notes: Vec::new(),
    })
}

pub(crate) fn demo_login() -> ServerLogin {
    ServerLogin {
        host: "10.0.2.2".into(),
        port: 22,
        user: "furby".into(),
        auth: LoginAuth::Password("hunter2".into()),
    }
}

fn at_select(s: &mut State) {
    sample(s);
    if let Ok(found) = discovery() {
        s.open_wizard_with(demo_login(), found);
    }
}

pub(super) fn connect(s: &mut State) {
    sample(s);
    s.open_import_wizard(crate::state::import_wizard::WizardSource::Server);
    let w = &mut s.import_wizard;
    w.host = hobel::TextEdit::new("10.0.2.2");
    w.user = hobel::TextEdit::new("furby");
}

pub(super) fn connect_failed(s: &mut State) {
    connect(s);
    s.import_wizard.error =
        Some("10.0.2.2 did not answer. Check the address and that the server is on.".into());
}

pub(super) fn select(s: &mut State) {
    at_select(s);
}

pub(super) fn review(s: &mut State) {
    at_select(s);
    s.import_wizard.keys[0].ticked = true;
    s.import_wizard.vault_pass = hobel::TextEdit::new(VAULT_PASSPHRASE);
    if let Some(jobs) = s.wizard_review_jobs() {
        let (attempt, checked) = jobs.run();
        s.wizard_review_ready(attempt, checked);
    }
}

pub(super) fn done(s: &mut State) {
    review(s);
    s.wizard_commit();
}
