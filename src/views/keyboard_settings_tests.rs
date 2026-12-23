use hobel::test::{By, TestApp};
use openterm_core::{BarKey, KeyGroup, KeyPreset};
use openterm_ssh::SshCommand;
use tokio::sync::mpsc;

use super::*;
use crate::state::demo::apply_scene;
use crate::state::pages::{Page, SettingsPage};

/// Settings on a window tall enough to show the whole page, so every control can be tapped.
fn settings_app() -> TestApp<State> {
    let mut state = State { demo_scene: true, ..State::default() };
    apply_scene(&mut state, "settings-keyboard");
    state.vault.settings.keyboard.joystick_enabled = true;
    state.active_session = None;
    state.main_tab = MainTab::Settings;
    let mut app = TestApp::new((390.0, 4200.0), state, crate::views::view);
    app.runtime_mut().set_touch_controls(true);
    app.runtime_mut().set_has_hardware_keyboard(false);
    app.settle();
    app
}

fn pick(app: &mut TestApp<State>, row: &str, i: usize) {
    let parent = app.key(row);
    let segment = format!("segment{i}");
    app.click(By::key(&segment).within(&parent));
    app.settle();
}

fn open_editor() -> TestApp<State> {
    let mut app = settings_app();
    app.tap_key("kb-customize");
    app.settle();
    app
}

fn bar(app: &TestApp<State>) -> Vec<BarKey> {
    app.state().vault.settings.keyboard.keys.clone()
}

#[test]
fn customize_page_opens_from_the_settings_card_and_closes_again() {
    let mut app = settings_app();
    app.tap_key("kb-customize");
    assert_eq!(app.state().page(), Some(Page::Settings(SettingsPage::KeyBar)));
    app.settle();
    assert!(app.find_key("page-back").is_some());
    app.tap_key("page-back");
    assert_eq!(app.state().page(), Some(Page::Settings(SettingsPage::Keyboard)));
    app.settle();
    assert!(app.find_key("kb-customize").is_some());
}

#[test]
fn removing_and_reordering_keys_edits_the_saved_bar() {
    let mut app = open_editor();
    let first = bar(&app);
    app.tap_key("kb-down/0");
    app.settle();
    assert_eq!(bar(&app)[..2], [first[1].clone(), first[0].clone()]);
    app.tap_key("kb-up/1");
    app.settle();
    assert_eq!(bar(&app), first);

    app.tap_key("kb-remove/0");
    app.settle();
    assert_eq!(bar(&app), first[1..].to_vec());
    assert!(app.state().vault.settings.keyboard.matching_preset().is_none());
}

#[test]
fn the_first_key_cannot_move_up_and_the_last_cannot_move_down() {
    let mut app = open_editor();
    let first = bar(&app);
    app.tap_key("kb-up/0");
    let last = first.len() - 1;
    app.tap_key(&format!("kb-down/{last}"));
    assert_eq!(bar(&app), first);
}

#[test]
fn catalog_keys_toggle_onto_and_off_the_bar() {
    let mut app = open_editor();
    let before = bar(&app);
    assert!(!before.contains(&BarKey::F(1)));
    let function = KeyGroup::ALL.iter().position(|g| *g == KeyGroup::Function).unwrap();
    app.tap_key(&format!("kb-add/{function}/0"));
    app.settle();
    assert_eq!(bar(&app).last(), Some(&BarKey::F(1)));
    app.tap_key(&format!("kb-add/{function}/0"));
    app.settle();
    assert_eq!(bar(&app), before);
}

#[test]
fn folded_catalog_sections_open_on_tap() {
    let mut app = open_editor();
    let ctrl = KeyGroup::ALL.iter().position(|g| *g == KeyGroup::Ctrl).unwrap();
    assert!(app.find_key(&format!("kb-add/{ctrl}/0")).is_none(), "ctrl combos start folded");
    app.tap_key(&format!("kb-group/{ctrl}"));
    app.settle();
    assert!(app.find_key(&format!("kb-add/{ctrl}/0")).is_some());
    app.tap_key(&format!("kb-add/{ctrl}/22"));
    app.settle();
    assert_eq!(bar(&app).last(), Some(&BarKey::CtrlKey('w')));
}

#[test]
fn presets_replace_the_bar_and_reset_restores_the_default() {
    let mut app = open_editor();
    app.tap_key("kb-preset/Vim");
    app.settle();
    assert_eq!(bar(&app), KeyPreset::Vim.keys());
    app.tap_key("kb-preset/Minimal");
    app.settle();
    assert_eq!(bar(&app), KeyPreset::Minimal.keys());
    app.tap_key("kb-reset");
    app.settle();
    assert_eq!(bar(&app), KeyPreset::Default.keys());
}

#[test]
fn a_custom_macro_key_is_added_with_its_label_and_text() {
    let mut app = open_editor();
    app.tap_key("kb-macro-label");
    app.type_text("gs");
    app.tap_key("kb-macro-text");
    app.type_text("git status\\r");
    app.settle();
    app.tap_key("kb-macro-add");
    app.settle();
    assert_eq!(
        bar(&app).last(),
        Some(&BarKey::Macro { label: "gs".into(), text: "git status\\r".into() })
    );
    assert!(app.state().settings_ui.keyboard.text.text.is_empty(), "the form clears for the next key");
    assert!(app.find_key("kb-row/0").is_some());
}

#[test]
fn an_empty_macro_is_refused() {
    let mut app = open_editor();
    let before = bar(&app);
    app.tap_key("kb-macro-add");
    assert_eq!(bar(&app), before);
    assert!(app.state().settings_ui.keyboard.error.is_some());
    assert!(app.find_text("Type the text to send.").is_some());
}

#[test]
fn a_custom_layout_shows_up_on_the_terminal_bar_and_sends_its_bytes() {
    let mut app = open_editor();
    app.tap_key("kb-preset/Minimal");
    for _ in 0..KeyPreset::Minimal.keys().len() {
        app.tap_key("kb-remove/0");
    }
    app.tap_key("kb-macro-label");
    app.type_text("wq");
    app.tap_key("kb-macro-text");
    app.type_text("\\e:wq\\r");
    app.tap_key("kb-macro-add");
    app.settle();

    let (tx, mut rx) = mpsc::channel(32);
    let sid = app.state().sessions[0].id;
    app.runtime_mut().update(|s, _| {
        s.sessions[0].cmd_tx = Some(tx);
        s.active_session = Some(sid);
        s.pages.clear();
    });
    app.settle();
    assert_eq!(bar(&app).len(), 1, "{:?}", bar(&app));
    app.tap_key("ek/0");
    let mut input = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        if let SshCommand::Input(bytes) = cmd {
            input.extend(bytes);
        }
    }
    assert_eq!(input, b"\x1b:wq\r".to_vec());
}

#[test]
fn joystick_settings_change_the_saved_values() {
    let mut app = settings_app();
    pick(&mut app, "joy-size", 2);
    pick(&mut app, "joy-tap", 1);
    let kb = &app.state().vault.settings.keyboard;
    assert_eq!(kb.joystick_size, 160);
    assert_eq!(kb.joystick_tap, JoystickTap::Tab);

    app.runtime_mut().update(|s, _| {
        s.vault.settings.keyboard.joystick_right = 90;
        s.vault.settings.keyboard.joystick_bottom = 200;
    });
    app.settle();
    app.tap_key("joy-reset");
    let kb = &app.state().vault.settings.keyboard;
    assert_eq!((kb.joystick_right, kb.joystick_bottom), (12, 12));
    assert_eq!(kb.joystick_size, 160, "resetting the position keeps the size");
}

#[test]
fn the_keyboard_settings_meet_the_touch_target_guidelines() {
    let app = open_editor();
    let issues = app.a11y_issues();
    let mine: Vec<_> = issues.iter().filter(|i| format!("{i:?}").contains("kb-")).collect();
    assert!(mine.is_empty(), "{mine:#?}");
    let page_issues = settings_app().a11y_issues();
    let card: Vec<_> = page_issues
        .iter()
        .filter(|i| {
            let d = format!("{i:?}");
            d.contains("joy-") || d.contains("kb-customize")
        })
        .collect();
    assert!(card.is_empty(), "{card:#?}");
}
