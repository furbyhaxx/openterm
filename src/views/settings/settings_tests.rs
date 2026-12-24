use hobel::test::{A11yIssue, A11yIssueKind, By, TestApp};
use openterm_core::AppSettings;

use super::about::notes_opening;
use crate::state::demo::apply_scene;
use crate::state::State;

/// A window tall enough to show a whole section, so every control can be tapped.
fn settings_app() -> TestApp<State> {
    let mut state = State::default();
    apply_scene(&mut state, "settings");
    let mut app = TestApp::new((390.0, 2600.0), state, crate::views::view);
    app.runtime_mut().set_touch_controls(true);
    app.settle();
    app
}

fn open_section(app: &mut TestApp<State>, title: &str) {
    app.tap_key(&format!("settings-section/{title}"));
    app.settle();
}

/// A section, a name for the failure message, the tap and what it reads from the saved settings.
type Case = (&'static str, &'static str, Tap, fn(&AppSettings) -> String);

enum Tap {
    Key(&'static str),
    Segment(&'static str, usize),
}

fn tap(app: &mut TestApp<State>, how: &Tap) {
    match how {
        Tap::Key(key) => app.tap_key(key),
        Tap::Segment(row, i) => {
            let parent = app.key(row);
            let segment = format!("segment{i}");
            app.click(By::key(&segment).within(&parent));
        }
    }
    app.settle();
}

#[test]
fn the_phone_lists_the_sections_and_each_opens_its_own_page_with_a_way_back() {
    let mut app = settings_app();
    for title in ["Appearance", "Terminal", "Keyboard", "Security", "Sync", "Backup", "About"] {
        assert!(app.find_key(&format!("settings-section/{title}")).is_some(), "{title}");
    }
    assert!(app.find_key("set-cursor").is_none(), "the list holds no settings itself");

    open_section(&mut app, "Terminal");
    assert!(app.find_key("set-cursor").is_some());
    app.tap_key("page-back");
    app.settle();
    assert!(app.find_key("settings-section/Terminal").is_some());
}

#[test]
fn every_setting_a_user_can_tap_changes_what_is_saved() {
    let cases: [Case; 14] = [
        ("Appearance", "appearance", Tap::Key("set-appearance/light"), |s| format!("{:?}", s.appearance)),
        ("Terminal", "font size", Tap::Key("set-font-plus"), |s| s.terminal_font_size.to_string()),
        ("Terminal", "cursor shape", Tap::Segment("set-cursor", 1), |s| format!("{:?}", s.cursor_style)),
        ("Terminal", "cursor blink", Tap::Key("set-cursor-blink"), |s| s.cursor_blink.to_string()),
        ("Terminal", "bell", Tap::Segment("set-bell", 1), |s| format!("{:?}", s.bell_mode)),
        ("Terminal", "inline images", Tap::Key("set-images"), |s| s.image_protocols_enabled.to_string()),
        ("Terminal", "zellij bar", Tap::Key("set-zellij-bar"), |s| s.zellij_bar_enabled.to_string()),
        ("Terminal", "pinch", Tap::Key("set-pinch"), |s| s.pinch_zoom.to_string()),
        ("Terminal", "double tap", Tap::Key("set-double-tap"), |s| s.double_tap_tab.to_string()),
        ("Security", "secret clipboard", Tap::Key("set-clipboard"), |s| s.sensitive_clipboard.to_string()),
        ("Security", "terminal clipboard", Tap::Segment("set-osc52", 2), |s| format!("{:?}", s.osc52_policy)),
        ("Security", "session logs", Tap::Key("set-save-logs"), |s| s.save_session_logs.to_string()),
        ("About", "auto update", Tap::Key("set-auto-update"), |s| s.auto_update_enabled.to_string()),
        ("Keyboard", "joystick", Tap::Key("joy-enabled"), |s| s.keyboard.joystick_enabled.to_string()),
    ];
    for (section, name, how, read) in cases {
        let mut app = settings_app();
        open_section(&mut app, section);
        let before = read(&app.state().vault.settings);
        tap(&mut app, &how);
        let after = read(&app.state().vault.settings);
        assert_ne!(before, after, "{name}: tapping it left the saved value at {before}");
    }
}

#[test]
fn image_memory_is_offered_only_while_inline_images_are_on() {
    let mut app = settings_app();
    open_section(&mut app, "Terminal");
    let on = app.state().vault.settings.image_protocols_enabled;
    assert_eq!(app.find_key("set-image-cache").is_some(), on);
    tap(&mut app, &Tap::Key("set-images"));
    assert_eq!(app.find_key("set-image-cache").is_some(), !on);
}

#[test]
fn letting_servers_read_the_clipboard_comes_with_a_warning() {
    let mut app = settings_app();
    open_section(&mut app, "Security");
    assert!(app.find_text("Only allow reading on servers you fully trust.").is_none());
    tap(&mut app, &Tap::Segment("set-osc52", 1));
    assert!(app.find_text("Only allow reading on servers you fully trust.").is_some());
}

#[test]
fn a_wide_window_lists_the_sections_and_shows_the_chosen_one_beside_them() {
    let mut state = State::default();
    apply_scene(&mut state, "settings");
    let mut app = TestApp::new((1180.0, 820.0), state, crate::views::view);
    app.settle();
    assert!(app.find_key("set-cursor").is_none(), "only the first section shows");

    app.tap_key("settings-section/Terminal");
    app.settle();
    assert!(app.find_key("set-cursor").is_some());
    assert!(app.state().page().is_none(), "beside the list, not a page on top of it");
    assert!(app.find_key("set-appearance/dark").is_none());
}

#[test]
fn every_settings_screen_is_usable_with_a_finger_and_a_screen_reader() {
    let scenes = [
        "settings",
        "settings-appearance",
        "settings-terminal",
        "settings-keyboard",
        "settings-security",
        "settings-sync-unset",
        "settings-sync-ready",
        "settings-sync-failed",
        "settings-backup",
        "settings-about",
        "settings-about-update",
        "settings-about-ready",
        "settings-themes",
        "settings-key-bar",
        "backup-export",
        "backup-import",
    ];
    for scene in scenes {
        for (kind, mut app) in [
            ("phone", TestApp::phone(scene_state(scene), crate::views::view)),
            ("tablet", TestApp::tablet(scene_state(scene), crate::views::view)),
        ] {
            app.settle();
            let issues = usable_issues(&app);
            assert!(issues.is_empty(), "{scene} on a {kind}: {issues:#?}");
        }
    }
}

#[test]
fn release_notes_are_drawn_without_their_markdown_marks() {
    let mut app = TestApp::phone(scene_state("settings-about-ready"), crate::views::view);
    app.settle();
    assert!(app.find_text("Your hosts, keys and snippets stay.").is_some());
    for mark in ["**", "##", "](", "`"] {
        assert!(app.find_text(mark).is_none(), "{mark} is on the screen");
    }
}

#[test]
fn long_release_notes_end_at_a_whole_line_with_no_heading_left_alone() {
    let bullet = format!("- **{}**", "b".repeat(300));
    let notes = format!("Intro.\n\n## New\n\n{bullet}\n\n## Fixed\n\n{bullet}\n");
    assert_eq!(notes_opening(&notes), format!("Intro.\n\n## New\n\n{bullet}"));

    let one_long_line = "ü".repeat(2000);
    assert_eq!(notes_opening(&format!("{one_long_line}\nmore")), one_long_line);
    assert_eq!(notes_opening("\n## Only a heading\n"), "");
}

/// The a11y issues of a screen. A kit text field takes the press on its 48 pt box; the editor
/// node inside it is one line tall, so that size check is left out for text inputs. The tab bar
/// of open terminals is not part of the settings.
pub(crate) fn usable_issues(app: &TestApp<State>) -> Vec<A11yIssue> {
    app.a11y_issues()
        .into_iter()
        .filter(|i| {
            let text_input = matches!(i.role.as_str(), "TextInput" | "PasswordInput" | "MultilineTextInput")
                && matches!(i.kind, A11yIssueKind::TouchTargetTooSmall { .. });
            let terminal_tab = i.key.as_deref().is_some_and(|k| k.starts_with("ttab-"));
            !(text_input || terminal_tab)
        })
        .collect()
}

fn scene_state(scene: &str) -> State {
    let mut state = State::default();
    apply_scene(&mut state, scene);
    state
}
