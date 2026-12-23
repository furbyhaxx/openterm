use hobel::Tx;
use openterm_ssh::{EventsEnd, SshCommand, ZellijNotice};
use openterm_zellij::{AttachProbe, ZellijAction, ZellijEvent};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::state::{ConnectionStatus, State, TerminalSession};

fn last_notice(state: &State) -> Option<&str> {
    state.notices.items().last().map(|n| n.text.as_str())
}

fn state_with_session() -> (State, Uuid, mpsc::Receiver<SshCommand>) {
    let mut state = State::default();
    let id = Uuid::new_v4();
    let mut sess = TerminalSession::new(id, None, "host".into(), "u@h".into(), 80, 24, 100);
    let (tx, rx) = mpsc::channel(64);
    sess.cmd_tx = Some(tx);
    sess.status = ConnectionStatus::Connected;
    sess.zellij.detected = true;
    state.sessions.push(sess);
    state.active_session = Some(id);
    (state, id, rx)
}

fn drain(rx: &mut mpsc::Receiver<SshCommand>) -> Vec<SshCommand> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn typed(commands: &[SshCommand]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| match c {
            SshCommand::Input(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        })
        .collect()
}

fn initial_state(session: &str) -> ZellijEvent {
    openterm_zellij::parse_event_line(&format!(
        r#"{{"event":"initial_state","session_name":"{session}","tabs":[{{"tab_id":0,"position":0,"name":"Tab #1"}}],"panes":[],"clients":[{{"client_id":4,"is_web_client":false,"tab_id":0,"pane_id":"terminal_0","mode":"normal"}}]}}"#
    ))
    .unwrap()
    .unwrap()
}

fn attached(state: &mut State, id: Uuid, name: &str) {
    state.handle_zellij_notice(
        id,
        ZellijNotice::Attachment(AttachProbe::Attached {
            session: name.into(),
            pid: 4242,
            from_args: false,
        }),
        &mut Tx::default(),
    );
    state.handle_zellij_notice(
        id,
        ZellijNotice::Event {
            session: name.into(),
            event: initial_state(name),
        },
        &mut Tx::default(),
    );
}

#[test]
fn actions_without_an_attached_session_are_refused_instead_of_hitting_a_guessed_one() {
    let (mut state, id, mut rx) = state_with_session();
    state.zellij_run(id, ZellijAction::NewTab { name: None });
    assert_eq!(
        last_notice(&state),
        Some("Not attached to a Zellij session.")
    );
    assert!(
        drain(&mut rx).is_empty(),
        "no command may be sent without a real session name"
    );
}

#[test]
fn a_session_the_user_started_by_hand_is_found_through_the_probe_and_followed() {
    let (mut state, id, mut rx) = state_with_session();
    state.handle_zellij_notice(
        id,
        ZellijNotice::Attachment(AttachProbe::Attached {
            session: "work".into(),
            pid: 4242,
            from_args: false,
        }),
        &mut Tx::default(),
    );
    let sess = &state.sessions[0];
    assert_eq!(sess.zellij.active_session.as_deref(), Some("work"));
    let started = drain(&mut rx);
    assert!(started.iter().any(|c| matches!(
        c,
        SshCommand::StartZellijEvents { session, expect_creation: false } if session == "work"
    )));

    state.handle_zellij_notice(
        id,
        ZellijNotice::Event {
            session: "work".into(),
            event: initial_state("work"),
        },
        &mut Tx::default(),
    );
    state.zellij_run(id, ZellijAction::ClosePane);
    let sent = drain(&mut rx);
    assert!(
        sent.iter().any(|c| matches!(
            c,
            SshCommand::ExecDetached { script, .. }
                if script == "zellij --session work action close-pane"
        )),
        "actions target the resolved session: {sent:?}"
    );
}

#[test]
fn a_stale_command_line_does_not_override_a_known_session() {
    let (mut state, id, _rx) = state_with_session();
    attached(&mut state, id, "moved-here");
    state.handle_zellij_notice(
        id,
        ZellijNotice::Attachment(AttachProbe::Attached {
            session: "started-as".into(),
            pid: 4242,
            from_args: true,
        }),
        &mut Tx::default(),
    );
    assert_eq!(
        state.sessions[0].zellij.active_session.as_deref(),
        Some("moved-here")
    );
}

#[test]
fn events_of_another_session_are_dropped() {
    let (mut state, id, _rx) = state_with_session();
    attached(&mut state, id, "work");
    let consumed = state.handle_zellij_notice(
        id,
        ZellijNotice::Event {
            session: "old".into(),
            event: initial_state("old"),
        },
        &mut Tx::default(),
    );
    assert!(!consumed);
    assert_eq!(
        state.sessions[0].zellij.active_session.as_deref(),
        Some("work")
    );
}

#[test]
fn an_empty_probe_clears_a_session_nobody_just_asked_for() {
    let (mut state, id, mut rx) = state_with_session();
    attached(&mut state, id, "work");
    drain(&mut rx);
    state.handle_zellij_notice(
        id,
        ZellijNotice::Attachment(AttachProbe::NoClient),
        &mut Tx::default(),
    );
    let sess = &state.sessions[0];
    assert!(sess.zellij.active_session.is_none() && sess.zellij.tabs.is_empty());
    assert!(
        drain(&mut rx)
            .iter()
            .any(|c| matches!(c, SshCommand::StopZellijEvents))
    );
}

#[test]
fn an_attach_just_typed_survives_a_probe_that_runs_before_the_client_starts() {
    let (mut state, id, mut rx) = state_with_session();
    state.zellij_attach(id, "work", true);
    let sent = drain(&mut rx);
    assert_eq!(typed(&sent), ["zellij attach --create work\n"]);
    assert!(sent.iter().any(|c| matches!(
        c,
        SshCommand::StartZellijEvents { session, expect_creation: true } if session == "work"
    )));
    state.handle_zellij_notice(
        id,
        ZellijNotice::Attachment(AttachProbe::NoClient),
        &mut Tx::default(),
    );
    assert_eq!(
        state.sessions[0].zellij.pending_session.as_deref(),
        Some("work")
    );
}

#[test]
fn switching_hangs_up_this_ptys_client_and_attaches_at_the_prompt_that_returns() {
    let (mut state, id, mut rx) = state_with_session();
    attached(&mut state, id, "first");
    drain(&mut rx);

    state.zellij_attach(id, "second", false);
    let sent = drain(&mut rx);
    assert!(
        typed(&sent).is_empty(),
        "nothing is typed into a running Zellij client"
    );
    assert!(sent.iter().any(|c| matches!(
        c,
        SshCommand::ExecDetached { script, .. } if script.starts_with("kill -HUP 4242")
    )));

    state.handle_zellij_notice(
        id,
        ZellijNotice::ActionDone {
            label: "hangup-switch".into(),
            result: Ok(String::new()),
        },
        &mut Tx::default(),
    );
    let sent = drain(&mut rx);
    assert_eq!(typed(&sent), ["zellij attach second\n"]);
    assert_eq!(
        state.sessions[0].zellij.pending_session.as_deref(),
        Some("second")
    );
}

#[test]
fn detaching_hangs_up_only_this_ptys_client_and_clears_the_view() {
    let (mut state, id, mut rx) = state_with_session();
    attached(&mut state, id, "work");
    drain(&mut rx);
    state.zellij_detach(id);
    assert!(drain(&mut rx).iter().any(|c| matches!(
        c,
        SshCommand::ExecDetached { script, label } if script.starts_with("kill -HUP 4242") && label == "hangup-detach"
    )));
    state.handle_zellij_notice(
        id,
        ZellijNotice::ActionDone {
            label: "hangup-detach".into(),
            result: Ok(String::new()),
        },
        &mut Tx::default(),
    );
    assert!(state.sessions[0].zellij.active_session.is_none());
}

#[test]
fn failed_actions_and_ended_sessions_reach_the_user() {
    let (mut state, id, _rx) = state_with_session();
    attached(&mut state, id, "work");
    state.handle_zellij_notice(
        id,
        ZellijNotice::ActionDone {
            label: "new pane".into(),
            result: Err("Session 'work' not found. The following sessions are active:".into()),
        },
        &mut Tx::default(),
    );
    assert_eq!(
        last_notice(&state),
        Some("Zellij new pane: Session 'work' not found. The following sessions are active:")
    );

    state.handle_zellij_notice(
        id,
        ZellijNotice::EventsEnded {
            session: "work".into(),
            reason: EventsEnd::SessionGone,
        },
        &mut Tx::default(),
    );
    assert_eq!(last_notice(&state), Some("Zellij session work ended."));
    assert!(state.sessions[0].zellij.active_session.is_none());
}

#[test]
fn session_names_with_slashes_are_rejected_before_anything_is_typed() {
    let (mut state, id, mut rx) = state_with_session();
    state.zellij_attach(id, "a/b", true);
    assert!(last_notice(&state).is_some_and(|t| t.contains("cannot contain")));
    assert!(drain(&mut rx).is_empty());
}

#[test]
fn the_session_list_is_re_read_only_after_a_session_action_has_finished() {
    let (mut state, id, mut rx) = state_with_session();
    attached(&mut state, id, "work");
    drain(&mut rx);
    state.zellij_rename_session(id, "work", "renamed");
    let sent = drain(&mut rx);
    assert!(
        !sent
            .iter()
            .any(|c| matches!(c, SshCommand::ProbeZellijSessions)),
        "a list read now would race the rename: {sent:?}"
    );
    state.handle_zellij_notice(
        id,
        ZellijNotice::ActionDone {
            label: "rename session".into(),
            result: Ok(String::new()),
        },
        &mut Tx::default(),
    );
    assert!(
        drain(&mut rx)
            .iter()
            .any(|c| matches!(c, SshCommand::ProbeZellijSessions))
    );
}
