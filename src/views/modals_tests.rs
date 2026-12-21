use hobel::test::TestApp;
use openterm_ssh::PasswordPromptInfo;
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
