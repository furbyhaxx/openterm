//! Live Zellij tests against `localhost`: a real PTY, a real `zellij` client and server.
//!
//! Each test creates sessions with a unique `ot-live-` name and always kills and deletes them.
//! They never touch any other session of the user.

use std::time::Duration;

use openterm_zellij::{
    AttachProbe, ZellijAction, ZellijEvent, ZellijState, attach_command, hangup_client_script,
};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::connect::local_spec;
use crate::zellij::{EventsEnd, ZellijNotice};
use crate::{SshCommand, SshEvent, connect_and_run_pty, exec_capture};

const WAIT: u64 = 12;

fn unique(tag: &str) -> String {
    format!(
        "ot-live-{tag}-{}",
        &Uuid::new_v4().simple().to_string()[..8]
    )
}

struct Pty {
    cmd: mpsc::Sender<SshCommand>,
    events: mpsc::Receiver<SshEvent>,
    log: Vec<ZellijNotice>,
    /// Raw PTY output, kept for failure messages.
    output: Vec<u8>,
    task: tokio::task::JoinHandle<()>,
}

impl Pty {
    async fn open() -> Self {
        let (cmd, cmd_rx) = mpsc::channel(64);
        let (ev_tx, events) = mpsc::channel(4096);
        let task = tokio::spawn(connect_and_run_pty(local_spec(true), cmd_rx, ev_tx));
        Self {
            cmd,
            events,
            log: Vec::new(),
            output: Vec::new(),
            task,
        }
    }

    /// fish waits ten seconds for a terminal to answer its device-attributes query, and asks
    /// again whenever a child process ends; the app's emulator answers every time, so this
    /// harness has to as well.
    fn answer_terminal_queries(&mut self, chunk: &[u8]) {
        let asked =
            chunk.windows(3).any(|w| w == b"\x1b[c") || chunk.windows(4).any(|w| w == b"\x1b[0c");
        if asked {
            let _ = self
                .cmd
                .try_send(SshCommand::Input(b"\x1b[?62;22c".to_vec()));
        }
    }

    async fn send(&self, command: SshCommand) {
        self.cmd
            .send(command)
            .await
            .expect("connection task is alive");
    }

    async fn type_line(&self, line: &str) {
        self.send(SshCommand::Input(format!("{line}\n").into_bytes()))
            .await;
    }

    async fn action(&self, action: ZellijAction, session: &str) {
        self.send(SshCommand::ExecDetached {
            script: action.to_command(session),
            label: action.describe().into(),
        })
        .await;
    }

    /// Drains events until `found` accepts the log, or fails the test after `WAIT` seconds.
    async fn until<T>(&mut self, what: &str, found: impl Fn(&[ZellijNotice]) -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(WAIT);
        loop {
            if let Some(hit) = found(&self.log) {
                return hit;
            }
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(left, self.events.recv()).await {
                Ok(Some(SshEvent::Zellij(notice))) => self.log.push(notice),
                Ok(Some(SshEvent::Closed { reason, .. })) => {
                    panic!("closed while waiting for {what}: {reason}")
                }
                Ok(Some(SshEvent::Data(bytes))) => {
                    self.answer_terminal_queries(&bytes);
                    self.output.extend_from_slice(&bytes);
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => {
                    let head = &self.output[..self.output.len().min(700)];
                    panic!(
                        "timed out waiting for {what}; log: {:#?}\nPTY head: {:?}",
                        self.log,
                        String::from_utf8_lossy(head)
                    )
                }
            }
        }
    }

    async fn close(mut self) {
        let _ = self.cmd.send(SshCommand::Close).await;
        while self.events.recv().await.is_some() {}
        let _ = self.task.await;
    }
}

/// The state the events of `session` built so far.
fn state_of(log: &[ZellijNotice], session: &str) -> ZellijState {
    let mut state = ZellijState::default();
    state.begin_attach(session);
    for notice in log {
        if let ZellijNotice::Event { session: s, event } = notice
            && s == session
        {
            state.apply_event(event.clone());
        }
    }
    state
}

/// Kills and deletes the named sessions on this host, also when a test panics.
struct Sessions(Vec<String>);

impl Sessions {
    fn cleanup(&self) {
        for name in &self.0 {
            for args in [
                ["kill-session", name.as_str()],
                ["delete-session", name.as_str()],
            ] {
                let mut cmd = std::process::Command::new("zellij");
                cmd.args(args)
                    .env_remove("ZELLIJ")
                    .env_remove("ZELLIJ_SESSION_NAME")
                    .env_remove("ZELLIJ_PANE_ID")
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                let _ = cmd.status();
            }
        }
    }
}

impl Drop for Sessions {
    fn drop(&mut self) {
        self.cleanup();
    }
}

fn attached_to(log: &[ZellijNotice]) -> Option<AttachProbe> {
    log.iter().rev().find_map(|n| match n {
        ZellijNotice::Attachment(probe) => Some(probe.clone()),
        _ => None,
    })
}

#[tokio::test]
#[ignore = "requires local sshd, ~/.ssh/id_ed25519 and zellij"]
async fn live_attach_is_resolved_and_tabs_follow_the_events_stream() {
    let name = unique("tabs");
    let sessions = Sessions(vec![name.clone()]);
    let mut pty = Pty::open().await;
    pty.until("zellij detection", |log| {
        log.iter()
            .find_map(|n| matches!(n, ZellijNotice::Detected { .. }).then_some(()))
    })
    .await;

    pty.type_line(&attach_command(&name, true)).await;
    pty.send(SshCommand::StartZellijEvents {
        session: name.clone(),
        expect_creation: true,
    })
    .await;
    pty.until("initial_state of the new session", |log| {
        log.iter().find_map(|n| match n {
            ZellijNotice::Event {
                event: ZellijEvent::InitialState { session, .. },
                ..
            } if session.as_deref() == Some(name.as_str()) => Some(()),
            _ => None,
        })
    })
    .await;

    pty.send(SshCommand::ProbeZellijAttachment { delay_ms: 1200 })
        .await;
    let probe = pty.until("attachment probe", attached_to).await;
    assert!(
        matches!(&probe, AttachProbe::Attached { session, from_args: false, .. } if *session == name),
        "the PTY's client resolves to its session through the server socket, got {probe:?}"
    );

    pty.action(
        ZellijAction::NewTab {
            name: Some("live-tab".into()),
        },
        &name,
    )
    .await;
    pty.until("the new tab in the event stream", |log| {
        state_of(log, &name)
            .tabs
            .iter()
            .find(|t| t.name == "live-tab")
            .map(|t| t.tab_id)
    })
    .await;

    let first_tab = state_of(&pty.log, &name)
        .tabs
        .iter()
        .map(|t| t.tab_id)
        .min()
        .unwrap();
    pty.action(ZellijAction::GoToTabById(first_tab), &name)
        .await;
    pty.until("focus on the first tab", |log| {
        let state = state_of(log, &name);
        (state.active_tab().map(|t| t.tab_id) == Some(first_tab)).then_some(())
    })
    .await;
    let state = state_of(&pty.log, &name);
    assert_eq!(state.tabs.len(), 2, "tabs: {:?}", state.tabs);
    assert!(state.tabs.iter().any(|t| t.name == "live-tab" && !t.active));
    assert!(
        state.focused_pane().is_some(),
        "the viewed client's pane is known"
    );

    pty.send(SshCommand::ProbeZellijSessions).await;
    let clients = pty
        .until("sessions probe", |log| {
            log.iter().find_map(|n| match n {
                ZellijNotice::Sessions(list) => {
                    list.iter().find(|s| s.name == name).map(|s| s.clients)
                }
                _ => None,
            })
        })
        .await;
    assert_eq!(
        clients,
        Some(1),
        "the PTY's own client is the only one attached"
    );

    pty.action(
        ZellijAction::NewTab { name: None },
        &format!("{name}-missing"),
    )
    .await;
    let failure = pty
        .until("failure of an action on a missing session", |log| {
            log.iter().find_map(|n| match n {
                ZellijNotice::ActionDone {
                    result: Err(why), ..
                } => Some(why.clone()),
                _ => None,
            })
        })
        .await;
    assert!(
        failure.contains("not found"),
        "unexpected failure text: {failure}"
    );

    pty.action(ZellijAction::KillSession(name.clone()), &name)
        .await;
    let ended = pty
        .until("end of the events stream after kill", |log| {
            log.iter().find_map(|n| match n {
                ZellijNotice::EventsEnded { session, reason } if *session == name => {
                    Some(reason.clone())
                }
                _ => None,
            })
        })
        .await;
    assert_eq!(ended, EventsEnd::SessionGone);

    sessions.cleanup();
    pty.close().await;
    let left = exec_capture_names().await;
    assert!(
        !left.contains(&name),
        "session {name} must be gone, sessions: {left:?}"
    );
}

async fn exec_capture_names() -> Vec<String> {
    let session = crate::session::open_authenticated_session(&local_spec(true), None)
        .await
        .expect("connect");
    let out = exec_capture(&session, openterm_zellij::LIST_SESSIONS_SCRIPT)
        .await
        .expect("list sessions");
    openterm_zellij::parse_list_sessions(&out.stdout)
        .into_iter()
        .map(|s| s.name)
        .collect()
}

/// Asks for the attachment until `want` holds; a probe can catch a client mid-move.
async fn probe_until(
    pty: &mut Pty,
    what: &str,
    want: impl Fn(&AttachProbe) -> bool,
) -> AttachProbe {
    for _ in 0..10 {
        pty.send(SshCommand::ProbeZellijAttachment { delay_ms: 400 })
            .await;
        tokio::time::sleep(Duration::from_millis(900)).await;
        while let Ok(event) = pty.events.try_recv() {
            if let SshEvent::Zellij(notice) = event {
                pty.log.push(notice);
            }
        }
        if let Some(probe) = attached_to(&pty.log).filter(|p| want(p)) {
            return probe;
        }
    }
    panic!("never saw {what}; last probe: {:?}", attached_to(&pty.log));
}

#[tokio::test]
#[ignore = "requires local sshd, ~/.ssh/id_ed25519 and zellij"]
async fn live_switching_by_hangup_moves_only_this_client_and_the_probe_follows() {
    let (first, second) = (unique("a"), unique("b"));
    let sessions = Sessions(vec![first.clone(), second.clone()]);
    let mut pty = Pty::open().await;
    pty.until("zellij detection", |log| {
        log.iter()
            .find_map(|n| matches!(n, ZellijNotice::Detected { .. }).then_some(()))
    })
    .await;

    pty.type_line(&attach_command(&first, true)).await;
    pty.send(SshCommand::StartZellijEvents {
        session: first.clone(),
        expect_creation: true,
    })
    .await;
    pty.until("session A is live", |log| {
        state_of(log, &first).events_connected.then_some(())
    })
    .await;
    let AttachProbe::Attached { pid, .. } = probe_until(
        &mut pty,
        "attachment to A",
        |p| matches!(p, AttachProbe::Attached { session, .. } if *session == first),
    )
    .await
    else {
        unreachable!("probe_until returned a non-matching probe");
    };

    pty.send(SshCommand::ExecDetached {
        script: format!("zellij attach --create-background {second}"),
        label: "create".into(),
    })
    .await;
    pty.until("session B exists", |log| {
        log.iter().find_map(|n| {
            matches!(n, ZellijNotice::ActionDone { label, result: Ok(_) } if label == "create")
                .then_some(())
        })
    })
    .await;

    // Detach this client alone, then attach to B from the shell prompt that comes back.
    pty.send(SshCommand::ExecDetached {
        script: hangup_client_script(pid),
        label: "hangup".into(),
    })
    .await;
    pty.until("the client to hang up", |log| {
        log.iter().find_map(|n| {
            matches!(n, ZellijNotice::ActionDone { label, result: Ok(_) } if label == "hangup")
                .then_some(())
        })
    })
    .await;
    pty.type_line(&attach_command(&second, false)).await;
    let moved = probe_until(&mut pty, "attachment to B through the socket", |p| {
        matches!(p, AttachProbe::Attached { session, from_args: false, .. } if *session == second)
    })
    .await;

    let AttachProbe::Attached { pid, .. } = moved else {
        unreachable!()
    };
    pty.send(SshCommand::ExecDetached {
        script: hangup_client_script(pid),
        label: "hangup".into(),
    })
    .await;
    probe_until(&mut pty, "no client after the second hangup", |p| {
        *p == AttachProbe::NoClient
    })
    .await;

    sessions.cleanup();
    pty.close().await;
    let left = exec_capture_names().await;
    assert!(
        !left.contains(&first) && !left.contains(&second),
        "sessions must be gone, sessions: {left:?}"
    );
}
