use chrono::Utc;
use hobel::Tx;
use openterm_core::{merge_vaults, Identity, KnownHostEntry, SshKeyRecord};
use uuid::Uuid;

use super::{said, state_with_hosts, undo};
use crate::state::library_actions::KeyFailure;
use crate::state::library_ui::{KeyMode, LoginEditor};
use crate::state::overlays::Overlay;
use crate::state::pages::Page;
use crate::state::State;

fn key(label: &str, private: bool) -> SshKeyRecord {
    SshKeyRecord {
        id: Uuid::new_v4(),
        label: label.into(),
        kind: openterm_core::KeyKind::Ed25519,
        fingerprint_sha256: "SHA256:abc".into(),
        public_key_openssh: "ssh-ed25519 AAAA test".into(),
        private_key_pem: private.then(|| "-----BEGIN OPENSSH PRIVATE KEY-----".into()),
        passphrase: None,
        certificate_openssh: None,
        source_path: None,
        updated_at: Utc::now(),
    }
}

fn login(label: &str, key_id: Option<Uuid>) -> Identity {
    Identity {
        id: Uuid::new_v4(),
        label: label.into(),
        username: "furbyhaxx".into(),
        password: None,
        key_id,
        updated_at: Utc::now(),
    }
}

fn confirm_body(s: &State) -> String {
    match &s.overlay {
        Overlay::Confirm(c) => c.body.clone(),
        _ => panic!("a confirmation is open"),
    }
}

#[test]
fn deleting_a_key_names_everyone_who_loses_it_and_unlinks_them() {
    let mut s = state_with_hosts();
    let k = key("Pixel 10", true);
    let id = k.id;
    let work = login("Work login", Some(id));
    s.vault.hosts[0].key_id = Some(id);
    s.vault.hosts[1].identity_id = Some(work.id);
    s.vault.keys.push(k);
    s.vault.identities.push(work);
    s.open_key_detail(id);

    s.ask_delete_key(id);

    let body = confirm_body(&s);
    assert!(body.contains("devsrv01") && body.contains("pve01") && body.contains("Work login"), "{body}");
    assert!(body.contains("cannot be recovered"), "a private key is not coming back: {body}");
    assert_eq!(s.vault.keys.len(), 1, "nothing is deleted before the answer");

    s.overlay_confirm(&mut Tx::default());

    assert!(s.vault.keys.is_empty());
    assert_eq!(s.vault.hosts[0].key_id, None);
    assert_eq!(s.vault.identities[0].key_id, None);
    assert!(s.vault.tombstones.iter().any(|t| t.kind == "key" && t.id == id));
    assert_eq!(s.page(), None, "the page of the deleted key closes");
}

#[test]
fn an_unused_public_key_says_that_nobody_loses_it() {
    let mut s = state_with_hosts();
    let k = key("colleague-laptop", false);
    let id = k.id;
    s.vault.keys.push(k);

    s.ask_delete_key(id);

    let body = confirm_body(&s);
    assert!(body.contains("No host or login uses this key"));
    assert!(!body.contains("cannot be recovered"), "there is no private key to lose");
}

#[test]
fn a_protected_key_asks_for_its_passphrase_and_a_wrong_one_is_told_apart() {
    let mut s = state_with_hosts();
    s.open_key_editor(KeyMode::Import);

    s.finish_key_job(Err(KeyFailure::PassphraseNeeded));
    assert!(s.library.keys.editor.needs_passphrase);
    assert!(s.library.keys.editor.passphrase_error.as_deref().unwrap().contains("protected"));

    s.finish_key_job(Err(KeyFailure::WrongPassphrase));
    assert!(s.library.keys.editor.passphrase_error.as_deref().unwrap().contains("does not open"));
    assert!(s.vault.keys.is_empty());
    assert_eq!(s.page(), Some(Page::KeyEditor), "the user stays to try again");

    s.finish_key_job(Ok(key("id_ed25519", true)));
    assert_eq!(s.vault.keys.len(), 1);
    std::assert_matches!(s.page(), Some(Page::KeyDetail(_)), "the new key opens");
    assert!(said(&s, "Key imported"));
}

#[test]
fn deleting_a_login_and_undoing_it_relinks_its_hosts() {
    let mut s = state_with_hosts();
    let l = login("Work login", None);
    let id = l.id;
    s.vault.identities.push(l);
    s.vault.hosts[0].identity_id = Some(id);
    s.vault.hosts[1].identity_id = Some(id);

    s.delete_login(id);

    assert!(s.vault.identities.is_empty());
    assert!(s.vault.hosts.iter().all(|h| h.identity_id.is_none()));
    assert!(s.vault.tombstones.iter().any(|t| t.kind == "identity" && t.id == id));

    undo(&mut s);

    assert_eq!(s.vault.identities.len(), 1);
    assert!(s.vault.hosts.iter().all(|h| h.identity_id == Some(id)));
    assert!(s.vault.tombstones.iter().all(|t| t.id != id));
}

#[test]
fn a_login_needs_a_user_name_and_a_way_to_sign_in() {
    let mut s = state_with_hosts();
    s.open_login_editor(None);

    s.save_login();
    assert_eq!(s.library.keys.login.error.as_deref(), Some("Enter the user name."));

    s.library.keys.login = LoginEditor::default();
    s.library.keys.login.username = hobel::TextEdit::new("furbyhaxx");
    s.save_login();
    assert_eq!(s.library.keys.login.error.as_deref(), Some("Add a password or choose a key."));
    assert!(s.vault.identities.is_empty());

    s.library.keys.login.password = hobel::TextEdit::new("hunter2");
    s.save_login();
    assert_eq!(s.vault.identities[0].label, "furbyhaxx", "an empty name falls back to the user name");
    assert_eq!(s.page(), None);
}

#[test]
fn removing_a_known_host_can_be_undone_in_place() {
    let mut s = state_with_hosts();
    for name in ["a.lan", "b.lan", "c.lan"] {
        s.vault.known_hosts.push(KnownHostEntry {
            id: Uuid::new_v4(),
            host_pattern: name.into(),
            algorithm: "ssh-ed25519".into(),
            public_key_base64: "AAAA".into(),
            fingerprint_sha256: "SHA256:x".into(),
            trusted_at: Utc::now(),
        });
    }
    let b = s.vault.known_hosts[1].id;

    let other_device = s.vault.clone();
    s.remove_known_host(b);
    assert_eq!(s.vault.known_hosts.len(), 2);
    let (synced, _) = merge_vaults(&s.vault, &other_device, true);
    assert_eq!(synced.known_hosts.len(), 2, "a sync must not bring it back");

    undo(&mut s);
    let names: Vec<_> = s.vault.known_hosts.iter().map(|k| k.host_pattern.as_str()).collect();
    assert_eq!(names, ["a.lan", "b.lan", "c.lan"]);
}
