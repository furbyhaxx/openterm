use hobel::Tx;
use openterm_core::Host;

use super::shared_name;
use crate::state::overlays::Overlay;
use crate::state::{Page, State};

#[test]
fn a_link_connects_only_after_confirmation_and_reuses_the_known_host() {
    let mut s = State::default();
    let mut tx = Tx::default();
    let mut host = Host::new("box", "box.example");
    host.username = "alice".into();
    s.vault.hosts.push(host);

    s.handle_open_url("ssh://alice@box.example", &mut tx);
    assert!(s.sessions.is_empty(), "a web page must not open connections");
    let Overlay::Confirm(ask) = &s.overlay else { panic!("no question") };
    assert!(ask.body.contains("alice@box.example"));

    s.overlay_confirm(&mut tx);
    assert_eq!(s.sessions.len(), 1);
    assert_eq!(s.vault.hosts.len(), 1, "no duplicate host");
}

#[test]
fn shared_text_without_a_session_types_nothing() {
    let mut s = State::default();
    s.offer_shared_text("rm -rf ~\n".into());
    assert!(!s.overlay.is_open());
    assert_eq!(s.notices.items().len(), 1);
}

#[test]
fn a_shared_private_key_can_go_to_the_keychain_without_a_connection() {
    let mut s = State::default();
    let pem = b"-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----\n";
    s.offer_shared_file("work.pem".into(), pem.to_vec().into());
    let Overlay::Actions(sheet) = &s.overlay else { panic!("no choice") };
    assert_eq!(sheet.items.len(), 1);
    s.overlay_action(0, &mut Tx::default());
    assert_eq!(s.page(), Some(Page::KeyEditor));
    assert_eq!(s.library.keys.editor.label.text, "work");
}

#[test]
fn a_shared_file_named_by_a_number_gets_a_name_from_its_type() {
    assert_eq!(shared_name("notes.md", Some("text/plain")), "notes.md");
    assert_eq!(shared_name("19", Some("image/png")), "shared.png");
    assert_eq!(shared_name("19", Some("application/octet-stream")), "shared.bin");
    assert_eq!(shared_name("", None), "shared.bin");
}
