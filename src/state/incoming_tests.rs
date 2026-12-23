use hobel::Tx;
use openterm_core::Host;

use crate::state::overlays::Overlay;
use crate::state::State;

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
