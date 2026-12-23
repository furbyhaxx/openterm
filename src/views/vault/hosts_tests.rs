use hobel::test::TestApp;
use hobel::TextEdit;
use openterm_core::Host;

use crate::state::overlays::Overlay;
use crate::state::pages::Page;
use crate::state::{ConnectionStatus, State};

fn phone(state: State) -> TestApp<State> {
    let mut app = TestApp::phone(state, crate::views::view);
    app.settle();
    app
}

fn with_hosts() -> State {
    let mut s = State::default();
    s.vault.hosts = vec![Host::new("pve01", "10.10.190.21"), Host::new("nas", "10.10.190.41")];
    s
}

#[test]
fn typing_an_address_offers_it_and_a_tap_connects_and_saves_it() {
    let mut app = phone(with_hosts());
    app.tap_key("hosts-search");
    app.type_text("deploy@build.example.com:2222");
    app.settle();
    assert!(app.find_key("quick-connect").is_some(), "the address is the first row");
    assert!(app.find_key(&format!("host/{}", app.state().vault.hosts[0].id)).is_none());

    app.tap_key("quick-connect");
    app.settle();
    let s = app.state();
    assert_eq!(s.vault.hosts.len(), 3);
    assert_eq!(s.sessions.len(), 1);
    assert_eq!(s.sessions[0].address, "deploy@build.example.com:2222");
    assert!(s.hosts_ui.query.text.is_empty());
}

#[test]
fn a_search_that_matches_a_host_shows_only_that_host() {
    let mut app = phone(with_hosts());
    app.tap_key("hosts-search");
    app.type_text("nas");
    app.settle();
    let ids: Vec<_> = app.state().vault.hosts.iter().map(|h| h.id).collect();
    assert!(app.find_key(&format!("host/{}", ids[0])).is_none());
    assert!(app.find_key(&format!("host/{}", ids[1])).is_some());
    assert!(app.find_key("quick-connect").is_none());
}

#[test]
fn the_editor_shows_what_is_wrong_and_back_asks_before_throwing_input_away() {
    let mut app = phone(with_hosts());
    app.tap_key("vault-add-host");
    app.settle();
    assert_eq!(app.state().page(), Some(Page::HostEditor));

    app.tap_key("he-save");
    app.settle();
    assert_eq!(app.state().page(), Some(Page::HostEditor), "an empty form does not save");
    assert!(app.find_text("Enter a hostname or an IP address.").is_some(), "and says why");

    app.state_mut().hosts_ui.host.inputs.hostname = TextEdit::new("nas.lan");
    app.settle();
    app.tap_key("page-back");
    app.settle();
    assert!(matches!(app.state().overlay, Overlay::Confirm(_)), "typed input is not dropped silently");
    assert_eq!(app.state().vault.hosts.len(), 2);

    app.tap_key("overlay-cancel");
    app.settle();
    assert_eq!(app.state().page(), Some(Page::HostEditor), "Cancel keeps the form as it was");

    app.tap_key("he-save");
    app.settle();
    assert_eq!(app.state().page(), None);
    assert_eq!(app.state().vault.hosts.len(), 3);
    assert!(app.state().vault.hosts.iter().any(|h| h.hostname == "nas.lan"));
}

#[test]
fn discarding_the_editor_from_the_back_dialog_leaves_the_vault_alone() {
    let mut app = phone(with_hosts());
    app.tap_key("vault-add-host");
    app.settle();
    app.state_mut().hosts_ui.host.inputs.hostname = TextEdit::new("nas.lan");
    app.settle();
    app.tap_key("page-back");
    app.settle();
    app.tap_key("confirm-ok");
    app.settle();
    assert_eq!(app.state().page(), None);
    assert_eq!(app.state().vault.hosts.len(), 2);
}

#[test]
fn closing_a_connected_terminal_from_connections_asks_first() {
    let mut s = with_hosts();
    let id = s.vault.hosts[0].id;
    s.connect_host(id, &mut hobel::Tx::default());
    s.sessions[0].status = ConnectionStatus::Connected;
    let sid = s.sessions[0].id;
    s.active_session = None;
    s.main_tab = crate::state::MainTab::Connections;
    let mut app = phone(s);

    app.tap_key(&format!("conn-close/{sid}"));
    app.settle();
    assert!(matches!(app.state().overlay, Overlay::Confirm(_)));
    assert_eq!(app.state().sessions.len(), 1, "the terminal is still there until the user agrees");
}
