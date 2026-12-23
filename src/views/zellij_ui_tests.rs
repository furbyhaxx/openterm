use hobel::TouchPhase;
use hobel::test::TestApp;
use openterm_ssh::SshCommand;
use tokio::sync::mpsc;

use crate::state::overlays::Overlay;
use crate::state::{KeyboardAddonTab, State};

fn demo_state() -> (State, mpsc::Receiver<SshCommand>) {
    let mut state = State {
        demo_scene: true,
        ..State::default()
    };
    crate::state::demo::apply_scene(&mut state, "terminal");
    let (tx, rx) = mpsc::channel(64);
    let sess = state
        .sessions
        .first_mut()
        .expect("the terminal scene has a session");
    sess.cmd_tx = Some(tx);
    state.active_session = Some(sess.id);
    (state, rx)
}

fn demo_app() -> (TestApp<State>, mpsc::Receiver<SshCommand>) {
    let (state, rx) = demo_state();
    let mut app = TestApp::phone(state, crate::views::view);
    app.settle();
    (app, rx)
}

/// The tablet shows the add-on panel in a full-height sidebar, where every row is on screen.
fn demo_tablet() -> (TestApp<State>, mpsc::Receiver<SshCommand>) {
    let (state, rx) = demo_state();
    let mut app = TestApp::tablet(state, crate::views::view);
    app.settle();
    (app, rx)
}

fn mutate(app: &mut TestApp<State>, change: impl FnOnce(&mut State)) {
    change(app.state_mut());
    app.runtime_mut().invalidate();
    app.settle();
}

fn scripts(rx: &mut mpsc::Receiver<SshCommand>) -> Vec<(String, String)> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|c| match c {
            SshCommand::ExecDetached { script, label } => Some((script, label)),
            _ => None,
        })
        .collect()
}

fn center(app: &TestApp<State>, key: &str) -> (f32, f32) {
    let [x, y, w, h] = app.key(key).rect;
    (x + w / 2.0, y + h / 2.0)
}

#[test]
fn tapping_a_tab_in_the_bar_switches_to_it_on_the_attached_session() {
    let (mut app, mut rx) = demo_app();
    app.tap_key("zj-tab/2");
    app.settle();
    assert_eq!(
        scripts(&mut rx),
        [(
            "zellij --session main action go-to-tab-by-id 2".to_owned(),
            "switch tab".to_owned()
        )]
    );
}

#[test]
fn long_pressing_a_tab_opens_its_menu_and_closing_goes_by_tab_id() {
    let (mut app, mut rx) = demo_app();
    let (x, y) = center(&app, "zj-tab/1");
    app.runtime_mut().touch(7, TouchPhase::Started, x, y, 0.0);
    app.advance(0.7);
    app.runtime_mut().touch(7, TouchPhase::Ended, x, y, 0.8);
    app.settle();
    assert!(
        matches!(&app.state().overlay, Overlay::Actions(sheet) if sheet.title == "code"),
        "the long press opens the menu of the tab"
    );
    assert!(
        scripts(&mut rx).is_empty(),
        "a long press must not also switch tabs"
    );

    app.tap_key("action/Close tab");
    app.settle();
    assert_eq!(
        scripts(&mut rx),
        [(
            "zellij --session main action close-tab-by-id 1".to_owned(),
            "close tab".to_owned()
        )]
    );
    assert!(!app.state().overlay.is_open());
}

#[test]
fn the_picker_lists_sessions_and_creating_one_types_the_attach_into_the_shell() {
    let (mut app, mut rx) = demo_app();
    let sid = app.state().sessions[0].id;
    mutate(&mut app, |state| {
        state.sessions[0].zellij.clear_attachment();
        state.open_zellij_picker(sid);
    });
    for name in ["main", "deploy", "old-build"] {
        assert!(
            app.find_key(&format!("pick/session:{name}")).is_some(),
            "row for {name}"
        );
    }

    app.tap_key("pick/session:old-build");
    app.settle();
    assert!(
        app.find_key("action/Resurrect").is_some(),
        "an exited session is offered for resurrection"
    );

    mutate(&mut app, |state| state.open_zellij_picker(sid));
    app.tap_key("pick/new");
    app.settle();
    mutate(&mut app, |state| state.prompt_text = hobel::TextEdit::new("ci"));
    app.tap_key("prompt-ok");
    app.settle();
    let typed: Vec<String> = std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|c| match c {
            SshCommand::Input(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(typed, ["zellij attach --create ci\n"]);
    assert!(!app.state().overlay.is_open());
}

#[test]
fn a_session_list_that_arrives_late_fills_the_open_picker() {
    let (mut app, _rx) = demo_app();
    let sid = app.state().sessions[0].id;
    mutate(&mut app, |state| {
        state.sessions[0].zellij.sessions.clear();
        state.open_zellij_picker(sid);
    });
    assert!(app.find_key("pick/session:deploy").is_none());

    mutate(&mut app, |state| {
        state.handle_ssh_event(
            sid,
            openterm_ssh::SshEvent::Zellij(openterm_ssh::ZellijNotice::Sessions(vec![
                openterm_zellij::ZellijSession {
                    name: "deploy".into(),
                    exited: false,
                    created: None,
                    clients: Some(1),
                },
            ])),
            &mut hobel::Tx::default(),
        );
    });
    assert!(app.find_key("pick/session:deploy").is_some());
}

#[test]
fn killing_a_session_asks_first() {
    let (mut app, mut rx) = demo_app();
    let sid = app.state().sessions[0].id;
    mutate(&mut app, |state| state.open_zellij_picker(sid));
    scripts(&mut rx);
    app.tap_key("pick/session:deploy");
    app.settle();
    app.tap_key("action/Kill session");
    app.settle();
    assert!(
        scripts(&mut rx).is_empty(),
        "nothing is killed before the confirmation"
    );
    assert!(app.find_text("Kill deploy?").is_some());

    app.tap_key("confirm-ok");
    app.settle();
    assert_eq!(
        scripts(&mut rx).first().map(|(s, _)| s.as_str()),
        Some("zellij kill-session deploy")
    );
}

#[test]
fn the_panel_lists_the_active_tabs_panes_and_focuses_one_by_tap() {
    let (mut app, mut rx) = demo_tablet();
    mutate(&mut app, |state| {
        state.sessions[0].addon = KeyboardAddonTab::Zellij
    });
    assert!(app.find_key("zj-pane/terminal_1").is_some());
    assert!(app.find_key("zj-pane/terminal_2").is_some());
    assert!(
        app.find_key("zj-pane/terminal_3").is_none(),
        "panes of other tabs are not listed"
    );

    app.tap_key("zj-pane/terminal_2");
    app.settle();
    assert_eq!(
        scripts(&mut rx),
        [(
            "zellij --session main action focus-pane-id terminal_2".to_owned(),
            "focus pane".to_owned()
        )]
    );
}

#[test]
fn every_zellij_control_meets_the_touch_target_size() {
    let (mut app, _rx) = demo_tablet();
    mutate(&mut app, |state| {
        state.sessions[0].addon = KeyboardAddonTab::Zellij;
    });
    let issues: Vec<String> = app
        .a11y_issues()
        .into_iter()
        .filter(|i| i.key.as_deref().is_some_and(|k| k.starts_with("zj")))
        .map(|i| i.to_string())
        .collect();
    assert!(issues.is_empty(), "{issues:#?}");
}
