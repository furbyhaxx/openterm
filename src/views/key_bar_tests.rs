use hobel::test::TestApp;
use hobel::Pick;
use openterm_core::BarKey;
use openterm_ssh::SshCommand;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::*;
use crate::state::demo::apply_scene;
use crate::state::MainTab;

struct Harness {
    app: TestApp<State>,
    sid: Uuid,
    rx: mpsc::Receiver<SshCommand>,
}

fn prepare(state: &mut State, keys: Option<Vec<BarKey>>) -> (Uuid, mpsc::Receiver<SshCommand>) {
    state.demo_scene = true;
    apply_scene(state, "terminal");
    state.vault.settings.keyboard.joystick_enabled = true;
    if let Some(keys) = keys {
        state.vault.settings.keyboard.keys = keys;
    }
    let (tx, rx) = mpsc::channel(512);
    let sess = &mut state.sessions[0];
    sess.cmd_tx = Some(tx);
    (sess.id, rx)
}

fn phone_with(keys: Option<Vec<BarKey>>) -> Harness {
    let mut state = State::default();
    let (sid, rx) = prepare(&mut state, keys);
    let mut app = TestApp::phone(state, crate::views::view);
    app.settle();
    Harness { app, sid, rx }
}

/// A harness built from the real app, so its `poll` timer hook runs.
fn touch_app() -> Harness {
    app_with_input(true)
}

fn app_with_input(touch: bool) -> Harness {
    let mut app = TestApp::from_app(crate::build_app());
    app.runtime_mut().set_touch_controls(touch);
    let mut prepared = None;
    app.runtime_mut().update(|s, _| prepared = Some(prepare(s, None)));
    let (sid, rx) = prepared.expect("prepared");
    app.settle();
    Harness { app, sid, rx }
}

impl Harness {
    fn sent(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        while let Ok(cmd) = self.rx.try_recv() {
            if let SshCommand::Input(bytes) = cmd {
                out.extend(bytes);
            }
        }
        out
    }

    /// Changes the state and re-runs the view, like a handler would.
    fn edit(&mut self, change: impl FnOnce(&mut State)) {
        self.app.runtime_mut().update(|s, _| change(s));
        self.app.settle();
    }

    fn session(&self) -> &TerminalSession {
        self.app.state().sessions.iter().find(|s| s.id == self.sid).unwrap()
    }

    fn phase(&self, which: StickyMod) -> ModPhase {
        modifier_phase(self.session().mods, which)
    }

    fn stick_center(&self) -> (f32, f32) {
        let r = self.app.key(&format!("joystick-stick/{}", self.sid)).rect;
        (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
    }

    /// One event of the finger (id 9) that works the stick.
    fn finger(&mut self, phase: hobel::TouchPhase, x: f32, y: f32) {
        self.app.runtime_mut().touch(9, phase, x, y, 0.0);
        self.app.tick();
    }
}

#[test]
fn modifier_keys_arm_lock_and_release_with_taps() {
    let mut h = phone_with(Some(vec![BarKey::Ctrl, BarKey::Char('c')]));
    h.app.tap_key("ek/0");
    assert_eq!(h.phase(StickyMod::Ctrl), ModPhase::OneShot);

    h.app.tap_key("ek/0");
    assert_eq!(h.phase(StickyMod::Ctrl), ModPhase::Locked, "a quick second tap locks");
    for _ in 0..2 {
        h.app.tap_key("ek/1");
    }
    assert_eq!(h.sent(), vec![0x03, 0x03], "a locked ctrl applies to every key");
    assert_eq!(h.phase(StickyMod::Ctrl), ModPhase::Locked);

    h.app.tap_key("ek/0");
    assert_eq!(h.phase(StickyMod::Ctrl), ModPhase::Off);
    h.app.tap_key("ek/1");
    assert_eq!(h.sent(), b"c".to_vec());
}

#[test]
fn a_one_shot_modifier_is_spent_by_the_next_key_only() {
    let mut h = phone_with(Some(vec![BarKey::Alt, BarKey::Char('x')]));
    h.app.tap_key("ek/0");
    h.app.tap_key("ek/1");
    h.app.tap_key("ek/1");
    assert_eq!(h.sent(), b"\x1bxx".to_vec());
    assert_eq!(h.phase(StickyMod::Alt), ModPhase::Off);

    h.app.tap_key("ek/0");
    h.app.advance(1.0);
    h.app.tap_key("ek/0");
    assert_eq!(h.phase(StickyMod::Alt), ModPhase::Off, "a slow second tap cancels instead of locking");
}

#[test]
fn locked_and_one_shot_modifiers_look_different() {
    let mut h = phone_with(Some(vec![BarKey::Ctrl]));
    let st = h.app.state();
    let sess = h.session();
    assert_eq!(look_of(st, sess, &BarKey::Ctrl), Look::Normal);
    h.app.tap_key("ek/0");
    assert_eq!(look_of(h.app.state(), h.session(), &BarKey::Ctrl), Look::Armed);
    h.app.tap_key("ek/0");
    assert_eq!(look_of(h.app.state(), h.session(), &BarKey::Ctrl), Look::Locked);
}

#[test]
fn keyboard_and_joystick_keys_toggle_their_state() {
    let mut h = phone_with(Some(vec![BarKey::Keyboard, BarKey::Joystick]));
    assert!(!h.app.state().soft_keyboard);
    h.app.tap_key("ek/0");
    assert!(h.app.state().soft_keyboard);
    assert!(h.sent().is_empty(), "the keyboard key sends nothing to the shell");
    h.app.tap_key("ek/0");
    assert!(!h.app.state().soft_keyboard);

    let joystick = format!("joystick/{}", h.sid);
    assert!(h.app.find_key(&joystick).is_some());
    h.app.tap_key("ek/1");
    assert!(!h.app.state().vault.settings.keyboard.joystick_enabled);
    assert!(h.app.find_key(&joystick).is_none());
    h.app.tap_key("ek/1");
    assert!(h.app.find_key(&joystick).is_some());
}

#[test]
fn the_bar_follows_the_saved_layout_and_sends_macros() {
    let macro_key = BarKey::Macro { label: "gs".into(), text: "git status\\r".into() };
    let mut h = phone_with(Some(vec![macro_key, BarKey::F(5), BarKey::Up]));
    h.app.tap_key("ek/0");
    h.app.tap_key("ek/1");
    h.app.tap_key("ek/2");
    assert_eq!(h.sent(), b"git status\r\x1b[15~\x1b[A".to_vec());
    assert!(h.app.find_key("ek/3").is_none());
}

#[test]
fn arrow_keys_follow_application_cursor_mode() {
    let mut h = phone_with(Some(vec![BarKey::Up]));
    h.app.tap_key("ek/0");
    assert_eq!(h.sent(), b"\x1b[A".to_vec());
    h.edit(|s| s.sessions[0].term.feed(b"\x1b[?1h"));
    h.app.tick();
    h.app.tap_key("ek/0");
    assert_eq!(h.sent(), b"\x1bOA".to_vec());
}

#[test]
fn an_empty_bar_leads_to_the_keyboard_settings() {
    let mut h = phone_with(Some(Vec::new()));
    h.app.tap_key("ek/customize");
    let st = h.app.state();
    assert_eq!(st.page(), Some(crate::state::pages::Page::Settings(crate::state::pages::SettingsPage::KeyBar)));
    assert_eq!(st.main_tab, MainTab::Settings);
    assert!(st.active_session.is_none());
}

#[test]
fn the_key_grid_shares_modifier_behaviour_and_has_no_zellij_buttons() {
    let mut h = phone_with(None);
    h.edit(|s| s.sessions[0].addon = crate::state::KeyboardAddonTab::Keys);
    h.app.tick();
    assert!(h.app.find_text("Z: split┃").is_none());
    assert!(h.app.find_text("Z: +tab").is_none());

    // kg/4 is ctrl, kg/0 is esc.
    h.app.tap_key("kg/4");
    assert_eq!(h.phase(StickyMod::Ctrl), ModPhase::OneShot);
    h.app.tap_key("kg/0");
    assert_eq!(h.sent(), b"\x1b".to_vec());
    assert_eq!(h.phase(StickyMod::Ctrl), ModPhase::Off);
}

#[test]
fn keys_of_the_bar_and_joystick_meet_the_touch_target_guidelines() {
    let h = phone_with(None);
    let issues = h.app.a11y_issues();
    let mine: Vec<_> = issues
        .iter()
        .filter(|i| format!("{i:?}").contains("ek/") || format!("{i:?}").contains("joystick"))
        .collect();
    assert!(mine.is_empty(), "{mine:#?}");
    for i in 0..6 {
        let info = h.app.key(&format!("ek/{i}"));
        assert!(info.rect[3] >= 44.0, "key {i} is {} pt tall", info.rect[3]);
        assert!(info.rect[2] >= 44.0, "key {i} is {} pt wide", info.rect[2]);
    }
}

#[test]
fn dragging_the_stick_sends_arrows_that_keep_repeating_while_held_and_stop_on_release() {
    use hobel::TouchPhase::{Ended, Moved, Started};
    let mut h = touch_app();
    let (cx, cy) = h.stick_center();
    h.finger(Started, cx, cy);
    assert!(h.sent().is_empty(), "touching the middle sends nothing yet");

    h.finger(Moved, cx + 40.0, cy);
    assert_eq!(h.sent(), b"\x1b[C".to_vec(), "the first arrow fires at once");

    h.app.advance(1.0);
    let held = h.sent();
    assert!(held.len() >= 3 * 3 && held.chunks(3).all(|c| c == b"\x1b[C"), "keeps repeating: {held:?}");

    h.finger(Moved, cx - 40.0, cy);
    assert_eq!(h.sent(), b"\x1b[D".to_vec(), "turning the stick switches arrows at once");

    h.finger(Ended, cx - 40.0, cy);
    h.app.advance(1.0);
    assert!(h.sent().is_empty(), "no arrows after release");
}

#[test]
fn pushing_further_repeats_faster() {
    use hobel::TouchPhase::{Moved, Started};
    let count_for = |reach: f32, speed: u8| {
        let mut h = touch_app();
        h.edit(|s| s.vault.settings.arrow_gesture_speed = speed);
        let (cx, cy) = h.stick_center();
        h.finger(Started, cx, cy);
        h.finger(Moved, cx, cy + reach);
        h.sent();
        h.app.advance(1.0);
        h.sent().len() / 3
    };
    let (gentle, hard) = (count_for(40.0, 2), count_for(60.0, 2));
    assert!(gentle >= 1, "{gentle}");
    assert!(hard > gentle * 2, "gentle {gentle} vs hard {hard}");
}

#[test]
fn the_repeat_speed_setting_scales_how_fast_a_held_direction_repeats() {
    use hobel::TouchPhase::{Moved, Started};
    let count_for = |speed: u8| {
        let mut h = touch_app();
        h.edit(|s| s.vault.settings.arrow_gesture_speed = speed);
        let (cx, cy) = h.stick_center();
        h.finger(Started, cx, cy);
        h.finger(Moved, cx, cy + 50.0);
        h.sent();
        h.app.advance(1.0);
        h.sent().len() / 3
    };
    let (slow, normal, fast) = (count_for(1), count_for(2), count_for(4));
    assert!(slow < normal && normal < fast, "slow {slow}, normal {normal}, fast {fast}");
}

#[test]
fn a_desktop_with_a_mouse_gets_no_joystick() {
    let h = app_with_input(false);
    assert!(h.app.find_key(&format!("joystick-stick/{}", h.sid)).is_none());
}

#[test]
fn tapping_the_middle_sends_the_configured_key() {
    let mut h = touch_app();
    let (cx, cy) = h.stick_center();
    h.app.tap_point(cx + 2.0, cy + 3.0);
    assert_eq!(h.sent(), b"\r".to_vec());

    h.edit(|s| s.vault.settings.keyboard.joystick_tap = openterm_core::JoystickTap::Tab);
    h.app.tick();
    h.app.tap_point(cx, cy + 3.0);
    assert_eq!(h.sent(), b"\t".to_vec());

    h.edit(|s| s.vault.settings.keyboard.joystick_tap = openterm_core::JoystickTap::Nothing);
    h.app.tick();
    h.app.tap_point(cx, cy + 3.0);
    assert!(h.sent().is_empty());
}

#[test]
fn the_joystick_leaves_taps_outside_its_circle_to_the_terminal() {
    let h = touch_app();
    let r = h.app.key(&format!("joystick-stick/{}", h.sid)).rect;
    let hit = |x: f32, y: f32| {
        h.app
            .runtime()
            .element_at_with(x, y, Pick::new().interactive(true))
            .and_then(|p| p.key().map(str::to_owned))
            .unwrap_or_default()
    };
    for (x, y) in [(r[0] + 3.0, r[1] + 3.0), (r[0] + r[2] - 3.0, r[1] + r[3] - 3.0), (r[0] + 3.0, r[1] + r[3] - 3.0)] {
        assert!(!hit(x, y).starts_with("joystick"), "corner ({x}, {y}) hit {}", hit(x, y));
    }
    assert!(hit(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0).starts_with("joystick-hit"));
    assert!(hit(r[0] + r[2] * 0.8, r[1] + r[3] / 2.0).starts_with("joystick-hit"));
}

#[test]
fn dragging_the_grip_moves_the_joystick_and_remembers_the_spot() {
    let mut h = touch_app();
    let before = h.app.state().vault.settings.keyboard.clone();
    let grip = h.app.key(&format!("joystick-grip/{}", h.sid)).rect;
    let (gx, gy) = (grip[0] + grip[2] / 2.0, grip[1] + grip[3] / 2.0);
    let stick_before = h.stick_center();

    h.app.drag((gx, gy), (gx - 150.0, gy - 200.0), 8);
    let after = &h.app.state().vault.settings.keyboard;
    assert_eq!(after.joystick_right, before.joystick_right + 150);
    assert_eq!(after.joystick_bottom, before.joystick_bottom + 200);
    let stick_after = h.stick_center();
    assert!((stick_before.0 - stick_after.0 - 150.0).abs() < 1.5, "{stick_before:?} -> {stick_after:?}");
    assert!((stick_before.1 - stick_after.1 - 200.0).abs() < 1.5);
    assert!(h.sent().is_empty(), "moving the joystick sends no keys");

    h.app.drag((gx - 150.0, gy - 200.0), (gx + 2000.0, gy + 2000.0), 4);
    let last = &h.app.state().vault.settings.keyboard;
    assert_eq!((last.joystick_right, last.joystick_bottom), (0, 0), "stays inside the terminal area");
}

#[test]
fn a_finger_drives_the_stick_and_taps_the_middle() {
    let mut h = app_with_input(true);
    let (cx, cy) = h.stick_center();
    h.app.tap_point(cx, cy + 4.0);
    assert_eq!(h.sent(), b"\r".to_vec(), "a finger tap in the middle sends enter");

    let rt = h.app.runtime_mut();
    rt.touch(9, hobel::TouchPhase::Started, cx, cy, 0.0);
    h.app.tick();
    h.app.runtime_mut().touch(9, hobel::TouchPhase::Moved, cx, cy - 45.0, 0.0);
    h.app.tick();
    assert_eq!(h.sent(), b"\x1b[A".to_vec(), "dragging up sends the up arrow at once");
    h.app.advance(0.8);
    assert!(h.sent().len() >= 6, "a finger held still keeps repeating");
    h.app.runtime_mut().touch(9, hobel::TouchPhase::Ended, cx, cy - 45.0, 0.0);
    h.app.advance(0.5);
    assert!(h.sent().is_empty());
}
