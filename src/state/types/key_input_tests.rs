use super::*;

fn tapped(mods: &mut KeyModState, taps: &mut ModTaps, which: StickyMod, now: f64) -> ModPhase {
    tap_modifier(mods, taps, which, now);
    modifier_phase(*mods, which)
}

#[test]
fn single_tap_is_one_shot_and_the_next_key_spends_it() {
    let (mut mods, mut taps) = (KeyModState::default(), ModTaps::default());
    assert_eq!(tapped(&mut mods, &mut taps, StickyMod::Ctrl, 1.0), ModPhase::OneShot);
    assert!(mods.ctrl_active());

    let bytes = bar_key_bytes(&BarKey::Char('c'), mods, false).unwrap();
    assert_eq!(bytes, vec![0x03]);
    mods.consume_oneshot();
    assert_eq!(modifier_phase(mods, StickyMod::Ctrl), ModPhase::Off);
    assert_eq!(bar_key_bytes(&BarKey::Char('c'), mods, false).unwrap(), b"c".to_vec());
}

#[test]
fn double_tap_locks_and_survives_keys_until_tapped_off() {
    let (mut mods, mut taps) = (KeyModState::default(), ModTaps::default());
    tapped(&mut mods, &mut taps, StickyMod::Alt, 2.0);
    assert_eq!(tapped(&mut mods, &mut taps, StickyMod::Alt, 2.2), ModPhase::Locked);

    for _ in 0..3 {
        assert_eq!(bar_key_bytes(&BarKey::Char('x'), mods, false).unwrap(), b"\x1bx".to_vec());
        mods.consume_oneshot();
    }
    assert_eq!(modifier_phase(mods, StickyMod::Alt), ModPhase::Locked);
    assert_eq!(tapped(&mut mods, &mut taps, StickyMod::Alt, 9.0), ModPhase::Off);
    assert!(!mods.alt_active());
}

#[test]
fn a_slow_second_tap_cancels_the_one_shot_instead_of_locking() {
    let (mut mods, mut taps) = (KeyModState::default(), ModTaps::default());
    tapped(&mut mods, &mut taps, StickyMod::Shift, 1.0);
    assert_eq!(
        tapped(&mut mods, &mut taps, StickyMod::Shift, 1.0 + DOUBLE_TAP_SECS + 0.1),
        ModPhase::Off
    );
    assert_eq!(tapped(&mut mods, &mut taps, StickyMod::Shift, 5.0), ModPhase::OneShot);
}

#[test]
fn modifiers_are_independent_and_lock_does_not_leak_into_other_modifiers() {
    let (mut mods, mut taps) = (KeyModState::default(), ModTaps::default());
    tapped(&mut mods, &mut taps, StickyMod::Ctrl, 1.0);
    tapped(&mut mods, &mut taps, StickyMod::Ctrl, 1.1);
    tapped(&mut mods, &mut taps, StickyMod::Alt, 1.2);
    assert_eq!(modifier_phase(mods, StickyMod::Ctrl), ModPhase::Locked);
    assert_eq!(modifier_phase(mods, StickyMod::Alt), ModPhase::OneShot);
    assert_eq!(modifier_phase(mods, StickyMod::Shift), ModPhase::Off);

    mods.consume_oneshot();
    assert_eq!(modifier_phase(mods, StickyMod::Ctrl), ModPhase::Locked);
    assert_eq!(modifier_phase(mods, StickyMod::Alt), ModPhase::Off);
}

#[test]
fn bar_keys_encode_to_the_bytes_a_terminal_expects() {
    let none = KeyModState::default();
    let enc = |key: BarKey, mods, cursor| bar_key_bytes(&key, mods, cursor).unwrap();
    assert_eq!(enc(BarKey::Esc, none, false), b"\x1b".to_vec());
    assert_eq!(enc(BarKey::Enter, none, false), b"\r".to_vec());
    assert_eq!(enc(BarKey::Backspace, none, false), vec![0x7f]);
    assert_eq!(enc(BarKey::Up, none, false), b"\x1b[A".to_vec());
    assert_eq!(enc(BarKey::Up, none, true), b"\x1bOA".to_vec());
    assert_eq!(enc(BarKey::F(5), none, false), b"\x1b[15~".to_vec());
    assert_eq!(enc(BarKey::CtrlKey('c'), none, false), vec![0x03]);
    assert_eq!(enc(BarKey::CtrlKey('r'), none, false), vec![0x12]);
    assert_eq!(enc(BarKey::AltKey('n'), none, false), b"\x1bn".to_vec());
    assert_eq!(enc(BarKey::Char('|'), none, false), b"|".to_vec());
    assert_eq!(
        enc(BarKey::Macro { label: "w".into(), text: "\\e:w\\r".into() }, none, false),
        b"\x1b:w\r".to_vec()
    );

    let ctrl = KeyModState { ctrl: true, ..none };
    assert_eq!(enc(BarKey::Right, ctrl, false), b"\x1b[1;5C".to_vec());
    let alt_locked = KeyModState { locked_alt: true, ..none };
    assert_eq!(enc(BarKey::Enter, alt_locked, false), b"\x1b\r".to_vec());
}

#[test]
fn modifiers_and_app_actions_send_nothing() {
    let none = KeyModState::default();
    for key in [
        BarKey::Ctrl,
        BarKey::Alt,
        BarKey::Shift,
        BarKey::Keyboard,
        BarKey::Joystick,
        BarKey::Copy,
        BarKey::Paste,
    ] {
        assert_eq!(bar_key_bytes(&key, none, false), None, "{key:?}");
    }
}
