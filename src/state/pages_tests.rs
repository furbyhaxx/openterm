use hobel::Tx;
use uuid::Uuid;

use super::Page;
use crate::state::overlays::Confirm;
use crate::state::{KeyboardAddonTab, MainTab, State, TerminalSession, VaultSection};

#[test]
fn back_closes_the_innermost_thing_first_and_ends_on_the_host_list() {
    let mut s = State::default();
    let mut tx = Tx::default();
    let id = Uuid::new_v4();
    let mut sess = TerminalSession::new(id, None, "box".into(), "box".into(), 80, 24, 100);
    sess.addon = KeyboardAddonTab::Keys;
    s.sessions.push(sess);
    s.go_to_section(VaultSection::Keychain);
    s.show_session(id);
    s.open_page(Page::KnownHosts);
    s.ask_confirm(Confirm::new("a", "b", "c", |_, _| {}));

    s.go_back(&mut tx);
    assert!(!s.overlay.is_open());
    s.go_back(&mut tx);
    assert_eq!(s.page(), None);
    s.go_back(&mut tx);
    assert_eq!(s.sessions[0].addon, KeyboardAddonTab::None);
    s.go_back(&mut tx);
    assert_eq!((s.active_session, s.sessions.len()), (None, 1), "the session keeps running");
    s.go_back(&mut tx);
    assert_eq!(s.vault_section, VaultSection::Hosts);
    assert!(!s.can_go_back(), "one more Back leaves the app");
    s.go_to_tab(MainTab::Settings);
    s.go_back(&mut tx);
    assert_eq!(s.main_tab, MainTab::Vault);
}
