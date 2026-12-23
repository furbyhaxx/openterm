use super::*;
use crate::model::{AppSettings, Vault};

#[test]
fn macro_escapes_decode_control_and_hex_bytes() {
    assert_eq!(decode_macro_escapes("\\x1b[A"), b"\x1b[A".to_vec());
    assert_eq!(decode_macro_escapes("ls -la\\r"), b"ls -la\r".to_vec());
    assert_eq!(decode_macro_escapes("\\e:wq\\n"), b"\x1b:wq\n".to_vec());
    assert_eq!(decode_macro_escapes("a\\tb\\\\c"), b"a\tb\\c".to_vec());
    assert_eq!(decode_macro_escapes("\\u{e9}\\u{1F600}"), "é😀".as_bytes().to_vec());
    assert_eq!(decode_macro_escapes("plain ünï"), "plain ünï".as_bytes().to_vec());
}

#[test]
fn malformed_macro_escapes_are_kept_as_typed() {
    assert_eq!(decode_macro_escapes("\\xZZ"), b"\\xZZ".to_vec());
    assert_eq!(decode_macro_escapes("\\x1"), b"\\x1".to_vec());
    assert_eq!(decode_macro_escapes("\\q"), b"\\q".to_vec());
    assert_eq!(decode_macro_escapes("\\u{zz}"), b"\\u{zz}".to_vec());
    assert_eq!(decode_macro_escapes("\\u{41"), b"\\u{41".to_vec());
    assert_eq!(decode_macro_escapes("end\\"), b"end\\".to_vec());
}

#[test]
fn vault_without_keyboard_settings_loads_with_defaults() {
    let mut json: serde_json::Value = serde_json::to_value(Vault::default()).unwrap();
    json["settings"].as_object_mut().unwrap().remove("keyboard");
    let vault: Vault = serde_json::from_value(json).unwrap();
    assert_eq!(vault.settings.keyboard, KeyboardSettings::default());
    assert!(vault.settings.keyboard.keys.contains(&BarKey::Esc));
    assert_eq!(
        vault.settings.keyboard.joystick_enabled,
        cfg!(any(target_os = "android", target_os = "ios")),
        "the joystick starts on only on touch platforms"
    );
}

#[test]
fn partial_keyboard_settings_fill_missing_fields_from_defaults() {
    let kb: KeyboardSettings =
        serde_json::from_str(r#"{"joystick_enabled":false,"joystick_size":150}"#).unwrap();
    assert!(!kb.joystick_enabled);
    assert_eq!(kb.joystick_size, 150);
    assert_eq!(kb.keys, KeyPreset::Default.keys());
    assert_eq!(kb.joystick_tap, JoystickTap::Enter);
    let empty: KeyboardSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, KeyboardSettings::default());
}

#[test]
fn custom_layout_with_macro_survives_a_vault_roundtrip() {
    let mut settings = AppSettings::default();
    settings.keyboard.keys = vec![
        BarKey::Esc,
        BarKey::F(5),
        BarKey::Char('|'),
        BarKey::CtrlKey('c'),
        BarKey::AltKey('x'),
        BarKey::Macro { label: "up".into(), text: "\\x1b[A\\r".into() },
    ];
    settings.keyboard.joystick_tap = JoystickTap::Tab;
    settings.keyboard.joystick_right = 40;
    let json = serde_json::to_string(&settings).unwrap();
    let back: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(back.keyboard, settings.keyboard);
}

#[test]
fn editing_the_bar_adds_removes_reorders_and_toggles() {
    let mut kb = KeyboardSettings {
        keys: vec![BarKey::Esc, BarKey::Tab, BarKey::Ctrl],
        ..KeyboardSettings::default()
    };
    kb.add(BarKey::Tab);
    assert_eq!(kb.keys.len(), 3, "a plain key is never added twice");
    kb.add(BarKey::Macro { label: "a".into(), text: "x".into() });
    kb.add(BarKey::Macro { label: "a".into(), text: "x".into() });
    assert_eq!(kb.keys.len(), 5, "macros may repeat");
    kb.keys.truncate(3);

    kb.move_up(0);
    kb.move_down(2);
    assert_eq!(kb.keys, vec![BarKey::Esc, BarKey::Tab, BarKey::Ctrl]);
    kb.move_down(0);
    assert_eq!(kb.keys, vec![BarKey::Tab, BarKey::Esc, BarKey::Ctrl]);
    kb.reorder(2, 0);
    assert_eq!(kb.keys, vec![BarKey::Ctrl, BarKey::Tab, BarKey::Esc]);
    kb.toggle(&BarKey::Tab);
    assert_eq!(kb.keys, vec![BarKey::Ctrl, BarKey::Esc]);
    kb.toggle(&BarKey::Tab);
    assert_eq!(kb.keys.last(), Some(&BarKey::Tab));
    kb.remove(0);
    kb.remove(99);
    assert_eq!(kb.keys, vec![BarKey::Esc, BarKey::Tab]);
}

#[test]
fn presets_match_until_the_bar_is_edited() {
    let mut kb = KeyboardSettings::default();
    assert_eq!(kb.matching_preset(), Some(KeyPreset::Default));
    kb.apply_preset(KeyPreset::Vim);
    assert_eq!(kb.matching_preset(), Some(KeyPreset::Vim));
    kb.remove(0);
    assert_eq!(kb.matching_preset(), None);
    for preset in KeyPreset::ALL {
        let keys = preset.keys();
        assert!(keys.contains(&BarKey::Esc), "{preset:?} keeps esc");
        assert!(keys.contains(&BarKey::Keyboard), "{preset:?} keeps the keyboard key");
    }
}

#[test]
fn the_default_bar_offers_every_key_the_brief_names() {
    let keys = KeyPreset::Default.keys();
    for ch in "|/~-_:;$*&><\\".chars() {
        assert!(keys.contains(&BarKey::Char(ch)), "missing {ch}");
    }
    for combo in ['c', 'd', 'z', 'l', 'r', 'a'] {
        assert!(keys.contains(&BarKey::CtrlKey(combo)), "missing ^{combo}");
    }
    let catalog: Vec<BarKey> = KeyGroup::ALL.iter().flat_map(|g| g.keys()).collect();
    for n in 1..=12 {
        assert!(catalog.contains(&BarKey::F(n)));
    }
    let mut labels: Vec<String> = catalog.iter().map(BarKey::label).collect();
    labels.sort();
    labels.dedup();
    assert_eq!(labels.len(), catalog.len(), "catalog labels are unique");
}
