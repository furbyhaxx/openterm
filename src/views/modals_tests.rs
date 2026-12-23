use hobel::test::TestApp;
use hobel::Key;
use openterm_ssh::{HostKeyVerdict, PasswordPromptInfo};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::state::{PendingPasswordPrompt, State};

fn with_password_prompt(app: &mut TestApp<State>) -> oneshot::Receiver<Option<String>> {
    let (reply, answer) = oneshot::channel();
    app.state_mut().password_prompt = Some(PendingPasswordPrompt {
        conn_id: Uuid::new_v4(),
        host_id: Some(Uuid::new_v4()),
        info: PasswordPromptInfo { user: "alice".into(), host: "box".into(), port: 22, attempt: 1 },
        save: false,
        reply: Some(reply),
    });
    app.settle();
    answer
}

#[test]
fn password_dialog_stays_above_the_soft_keyboard_on_phone_and_tablet() {
    for (mut app, keyboard) in [
        (TestApp::phone(State::default(), crate::views::view), 300.0),
        (TestApp::tablet(State::default(), crate::views::view), 420.0),
    ] {
        let mut answer = with_password_prompt(&mut app);
        app.set_keyboard_inset(keyboard);
        app.settle();
        let screen_h = app.key("root-shell").rect[3];
        let submit = app.key("password-prompt-submit").rect;
        assert!(
            submit[1] + submit[3] <= screen_h - keyboard,
            "Sign in ({submit:?}) must end above the keyboard top {}",
            screen_h - keyboard
        );
        app.tap_key("password-prompt-submit");
        assert_eq!(answer.try_recv().unwrap(), None, "an empty field cancels");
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
