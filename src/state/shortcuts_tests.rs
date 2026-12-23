use hobel::test::TestApp;
use hobel::{Key, KeyEvent, Mods, Tx};

use super::{on_key_capture, Command};
use crate::state::demo::apply_scene;
use crate::state::overlays::{Overlay, Prompt};
use crate::state::{ConnectionStatus, MainTab, State};

fn demo() -> State {
    let mut s = State::default();
    apply_scene(&mut s, "terminal");
    s
}

fn press(s: &mut State, key: Key, ctrl: bool, shift: bool) -> bool {
    let mods = Mods {
        ctrl,
        cmd: ctrl,
        shift,
        ..Mods::default()
    };
    on_key_capture(s, &KeyEvent { key, mods }, &mut Tx::default())
}

#[test]
fn keys_a_shell_needs_never_reach_a_command() {
    let mut s = demo();
    for ch in ['c', 'd', 'k', 'l', 'p', 'r', 'w', 'z'] {
        assert!(!press(&mut s, Key::Command(ch), true, false), "ctrl+{ch}");
    }
    assert!(!s.overlay.is_open());
    assert!(s.active_session.is_some());
}

#[test]
fn closing_a_connected_terminal_asks_and_a_dead_one_closes_at_once() {
    let mut s = demo();
    let id = s.active_session.expect("a terminal is open");
    assert!(press(&mut s, Key::Command('w'), true, true));
    assert!(matches!(s.overlay, Overlay::Confirm(_)));
    assert_eq!(s.sessions.len(), 1);

    s.close_overlay();
    s.sessions[0].status = ConnectionStatus::Closed;
    s.ask_close_session(id);
    assert!(s.sessions.is_empty());
}

#[test]
fn the_palette_finds_a_command_by_typing_and_enter_runs_it() {
    let mut app = TestApp::new((1280.0, 800.0), demo(), crate::views::view);
    app.state_mut().run_command(Command::Palette, &mut Tx::default());
    app.settle();
    app.type_text("sett");
    app.settle();
    app.press_key(Key::Enter);
    app.settle();
    assert_eq!(app.state().main_tab, MainTab::Settings);
    assert!(!app.state().overlay.is_open());
}

#[test]
fn an_address_in_the_palette_becomes_the_first_row() {
    let mut s = demo();
    s.open_palette();
    let Overlay::Picker(p) = &s.overlay else { panic!("no palette") };
    assert_eq!(p.matching("root@10.0.0.9")[0].id, "connect:root@10.0.0.9");
    assert!(p.matching("devsrv")[0].id.starts_with("session:"));
}

#[test]
fn a_prompt_is_ready_to_type_and_enter_submits_it() {
    let mut app = TestApp::new((1280.0, 800.0), demo(), crate::views::view);
    app.state_mut().ask_text(Prompt::new("Rename", "Name", "Rename", |s, text, _| s.notify(text)).initial("old"));
    app.settle();
    app.type_text("new name");
    app.press_key(Key::Enter);
    app.settle();
    let said: Vec<_> = app.state().notices.items().iter().map(|n| n.text.clone()).collect();
    assert_eq!(said, ["new name"], "typing replaces the old text");
}
