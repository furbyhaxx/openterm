use hobel::test::TestApp;
use hobel::Key;
use openterm_ssh::{HostKeyVerdict, PasswordPromptInfo};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::state::overlays::{PickItem, Picker};
use crate::state::{PendingPasswordPrompt, State};

fn with_password_prompt(app: &mut TestApp<State>) -> oneshot::Receiver<Option<String>> {
    let (reply, answer) = oneshot::channel();
    let prompt = PendingPasswordPrompt {
        conn_id: Uuid::new_v4(),
        host_id: Some(Uuid::new_v4()),
        info: PasswordPromptInfo { user: "alice".into(), host: "box".into(), port: 22, attempt: 1 },
        save: false,
        reply: Some(reply),
    };
    app.runtime_mut().update(|s, _| s.password_prompt = Some(prompt));
    app.settle();
    answer
}

#[test]
fn password_dialog_takes_typing_at_once_above_the_soft_keyboard_on_phone_and_tablet() {
    for (mut app, keyboard) in [
        (TestApp::phone(State::default(), crate::views::view), 300.0),
        (TestApp::tablet(State::default(), crate::views::view), 420.0),
    ] {
        let mut answer = with_password_prompt(&mut app);
        app.type_text("secret");
        assert_eq!(app.state().edits.password_prompt.text, "secret");
        app.set_keyboard_inset(keyboard);
        app.settle();
        let screen_h = app.key("root-shell").rect[3];
        let submit = app.key("password-prompt-submit").rect;
        assert!(
            submit[1] + submit[3] <= screen_h - keyboard,
            "Sign in ({submit:?}) must end above the keyboard top {}",
            screen_h - keyboard
        );
        app.tap_key("password-prompt-cancel");
        assert_eq!(answer.try_recv().unwrap(), None);
    }
}

fn scene_app(scene: &str, arm: impl FnOnce(&mut State)) -> TestApp<State> {
    let mut state = State::default();
    crate::state::demo::apply_scene(&mut state, scene);
    arm(&mut state);
    let mut app = TestApp::phone(state, crate::views::view);
    app.settle();
    app
}

fn open_host_key(scene: &str) -> (TestApp<State>, oneshot::Receiver<HostKeyVerdict>) {
    let (reply, answer) = oneshot::channel();
    let app = scene_app(scene, |s| {
        if let Some(prompt) = s.host_key_prompt.as_mut() {
            prompt.reply = Some(reply);
        }
    });
    (app, answer)
}

#[test]
fn a_changed_host_key_is_only_trusted_by_an_explicit_tap() {
    let (mut app, mut answer) = open_host_key("host-key-changed");
    let known = app.state().vault.known_hosts.len();
    for key in ["host-key-reject", "host-key-once", "host-key-trust"] {
        assert!(app.find_key(key).is_some(), "{key}");
    }
    assert!(app.find_key("host-key-old-fp").is_some() && app.find_key("host-key-new-fp").is_some());

    app.tap_point(6.0, 6.0);
    app.settle();
    assert!(app.state().host_key_prompt.is_some(), "a tap beside the dialog must not decide");
    assert!(answer.try_recv().is_err());
    let tab = app.state().main_tab;
    app.tap_key("bottom-tab/Settings");
    app.settle();
    assert_eq!(app.state().main_tab, tab, "nothing behind the dialog takes a tap");

    app.press_key(Key::Escape);
    app.settle();
    assert_eq!(answer.try_recv(), Ok(HostKeyVerdict::Reject), "Escape refuses the key");
    assert_eq!(app.state().vault.known_hosts.len(), known, "nothing was saved");
}

#[test]
fn trusting_a_new_host_once_saves_nothing_and_trust_and_save_remembers_it() {
    let (mut app, mut answer) = open_host_key("host-key-new");
    let known = app.state().vault.known_hosts.len();
    app.tap_key("host-key-once");
    assert_eq!(answer.try_recv(), Ok(HostKeyVerdict::TrustOnce));
    assert_eq!(app.state().vault.known_hosts.len(), known, "once means this connection only");

    let (mut app, mut answer) = open_host_key("host-key-new");
    app.tap_key("host-key-trust");
    assert_eq!(answer.try_recv(), Ok(HostKeyVerdict::TrustAndRemember));
    assert_eq!(app.state().vault.known_hosts.len(), known + 1);
}

#[test]
fn the_typed_password_goes_to_the_connection_that_asked_and_enter_sends_it() {
    let (reply, mut answer) = oneshot::channel();
    let mut app = scene_app("password-prompt", |s| {
        if let Some(prompt) = s.password_prompt.as_mut() {
            prompt.reply = Some(reply);
        }
    });
    app.tap_key(crate::state::ssh_actions::PASSWORD_FIELD_KEY);
    app.type_text("hunter2");
    app.press_key(Key::Enter);
    app.settle();
    assert_eq!(answer.try_recv().unwrap(), Some("hunter2".to_owned()));
    assert!(app.state().password_prompt.is_none());
}

fn picker_app(chosen: Option<&str>) -> TestApp<State> {
    let items = vec![PickItem::new("one", "First"), PickItem::new("two", "Second")];
    let mut picker = Picker::new("Key", items, |s, id, _| s.notify(id.to_owned()));
    if let Some(id) = chosen {
        picker = picker.selected(id);
    }
    let mut app = TestApp::new((420.0, 800.0), State::default(), crate::views::view);
    app.state_mut().open_picker(picker);
    app.settle();
    app
}

#[test]
fn a_picker_row_reached_with_tab_or_an_arrow_is_chosen_with_enter_or_space() {
    for (step, key) in [(Key::Tab, Key::Enter), (Key::Down, Key::Text(" ".into()))] {
        let mut app = picker_app(Some("one"));
        app.press_key(Key::Tab);
        app.press_key(step);
        app.settle();
        assert!(app.key("pick/two").focus_visible);
        app.press_key(key.clone());
        app.settle();
        let said: Vec<_> = app.state().notices.items().iter().map(|n| n.text.clone()).collect();
        assert_eq!(said, ["two"], "{key:?}");
    }
}

#[test]
fn a_page_keeps_its_place_behind_a_question() {
    let mut app = scene_app("host-edit-open", |_| {});
    app.tap_key("he-label");
    app.type_text("x");
    app.settle();
    app.drag((195.0, 700.0), (195.0, 300.0), 12);
    app.settle();
    let place = |app: &TestApp<State>| app.key("he-pin").rect[1];
    let before = place(&app);
    app.press_back();
    app.settle();
    assert_eq!(place(&app), before, "behind the question");
    app.tap_key("overlay-cancel");
    app.settle();
    assert_eq!(place(&app), before, "after it");
}

#[test]
fn a_picker_opened_by_touch_leaves_the_keyboard_closed() {
    let mut app = scene_app("host-edit-open", |_| {});
    app.tap_key("he-signin");
    app.settle();
    assert!(app.state().overlay.is_open());
    let focused = app.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert!(focused.is_some_and(|k| k.starts_with("pick/")), "a row has the focus, the search field has not");
}

#[test]
fn tall_dialogs_scroll_on_a_phone_held_sideways() {
    for (scene, last) in [("host-key-new", "host-key-reject"), ("host-key-changed", "host-key-trust")] {
        let mut state = State::default();
        crate::state::demo::apply_scene(&mut state, scene);
        let mut app = TestApp::new((860.0, 390.0), state, crate::views::view).touch(true);
        app.settle();
        let card = app.key("host-key-dialog").rect;
        assert!(card[1] >= 0.0, "{scene}: the title is on the screen");
        app.drag((430.0, 340.0), (430.0, 20.0), 12);
        app.settle();
        let button = app.key(last).rect;
        assert!(button[1] + button[3] <= 390.0, "{scene}: {last} ends at {}", button[1] + button[3]);
    }
}
