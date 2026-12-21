//! Zellij runtime on an open SSH connection: probes, the events stream and actions, each on its
//! own exec channel next to the interactive PTY channel.

use std::time::{Duration, Instant};

use openterm_zellij::{
    ATTACH_PROBE_SCRIPT, AttachProbe, DETECT_SCRIPT, LIST_SESSIONS_SCRIPT, SESSIONS_PROBE_SCRIPT,
    ZellijEvent, ZellijPane, ZellijSession, ZellijTab, action_failure, events_script, exec_script,
    list_panes_script, list_tabs_script, parse_attach_probe, parse_event_line, parse_list_panes,
    parse_list_sessions, parse_list_tabs, parse_sessions_probe, parse_version,
};
use russh::ChannelMsg;
use russh::client::Handle;
use tokio::sync::mpsc;

use crate::SshError;
use crate::auth::HostKeyChecker;
use crate::session::SshEvent;

/// How long one exec channel may run before it is given up on.
const EXEC_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a session that is about to be created is waited for.
const CREATION_GRACE: Duration = Duration::from_secs(20);
/// Reconnects of the events stream that deliver nothing before giving up.
const MAX_SILENT_RECONNECTS: u32 = 4;
/// Stderr kept for error messages.
const STDERR_CAP: usize = 2048;

/// Something the Zellij side of a connection reports.
#[derive(Debug)]
pub enum ZellijNotice {
    /// Zellij is installed; `version` is the `zellij --version` line.
    Detected { version: String },
    /// Zellij is not installed on the host.
    Absent,
    /// Sessions on the host with their client counts.
    Sessions(Vec<ZellijSession>),
    /// Which session the PTY's `zellij` client is attached to.
    Attachment(AttachProbe),
    /// One event of a session's stream.
    Event { session: String, event: ZellijEvent },
    /// The events stream of a session ended for good.
    EventsEnded { session: String, reason: EventsEnd },
    /// Tabs and panes read with `list-tabs` and `list-panes`.
    Snapshot {
        session: String,
        tabs: Vec<ZellijTab>,
        panes: Vec<ZellijPane>,
    },
    /// An action finished: its stdout, or why it failed.
    ActionDone {
        label: String,
        result: Result<String, String>,
    },
}

/// Why an events stream ended for good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventsEnd {
    /// The session no longer exists.
    SessionGone,
    /// The stream could not be kept up; Zellij's own words.
    Failed(String),
}

/// Output of a finished exec channel.
#[derive(Debug, Default)]
pub struct ExecCapture {
    /// Standard output.
    pub stdout: String,
    /// Standard error.
    pub stderr: String,
    /// Exit status, when the server sent one.
    pub status: Option<u32>,
}

type Conn = Handle<HostKeyChecker>;

async fn open_exec(
    conn: &Conn,
    script: &str,
) -> Result<russh::Channel<russh::client::Msg>, SshError> {
    let channel = conn
        .channel_open_session()
        .await
        .map_err(|e| SshError::Ssh(e.to_string()))?;
    channel
        .exec(true, exec_script(script))
        .await
        .map_err(|e| SshError::Ssh(e.to_string()))?;
    Ok(channel)
}

/// Runs `script` on a fresh exec channel and collects stdout, stderr and the exit status.
pub async fn exec_capture(conn: &Conn, script: &str) -> Result<ExecCapture, SshError> {
    let run = async {
        let mut channel = open_exec(conn, script).await?;
        let mut out = ExecCapture::default();
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        while let Some(msg) = channel.wait().await {
            match msg {
                ChannelMsg::Data { ref data } => stdout.extend_from_slice(data),
                ChannelMsg::ExtendedData { ref data, .. } => stderr.extend_from_slice(data),
                ChannelMsg::ExitStatus { exit_status } => out.status = Some(exit_status),
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        out.stdout = String::from_utf8_lossy(&stdout).into_owned();
        out.stderr = String::from_utf8_lossy(&stderr).into_owned();
        Ok(out)
    };
    tokio::time::timeout(EXEC_TIMEOUT, run)
        .await
        .map_err(|_| SshError::Ssh("remote command timed out".into()))?
}

async fn notify(tx: &mpsc::Sender<SshEvent>, notice: ZellijNotice) {
    let _ = tx.send(SshEvent::Zellij(notice)).await;
}

/// Reports whether Zellij is installed.
pub async fn detect(conn: &Conn, tx: &mpsc::Sender<SshEvent>) {
    let found = exec_capture(conn, DETECT_SCRIPT)
        .await
        .ok()
        .and_then(|out| parse_version(&out.stdout));
    match found {
        Some(version) => notify(tx, ZellijNotice::Detected { version }).await,
        None => notify(tx, ZellijNotice::Absent).await,
    }
}

/// Lists the host's sessions with their client counts.
pub async fn probe_sessions(conn: &Conn, tx: &mpsc::Sender<SshEvent>) {
    if let Ok(out) = exec_capture(conn, SESSIONS_PROBE_SCRIPT).await {
        notify(
            tx,
            ZellijNotice::Sessions(parse_sessions_probe(&out.stdout)),
        )
        .await;
    }
}

/// Finds the session the PTY's `zellij` client is attached to, after `delay` so a client that
/// was just started has opened its socket.
pub async fn probe_attachment(conn: &Conn, tx: &mpsc::Sender<SshEvent>, delay: Duration) {
    tokio::time::sleep(delay).await;
    let probe = match exec_capture(conn, ATTACH_PROBE_SCRIPT).await {
        Ok(out) => parse_attach_probe(&out.stdout),
        Err(_) => AttachProbe::Unsupported,
    };
    notify(tx, ZellijNotice::Attachment(probe)).await;
}

/// Runs one Zellij command and reports its stdout or its failure.
pub async fn run_action(conn: &Conn, tx: &mpsc::Sender<SshEvent>, script: &str, label: String) {
    let result = match exec_capture(conn, script).await {
        Ok(out) => match action_failure(&out.stderr, out.status) {
            Some(why) => Err(why),
            None => Ok(out.stdout.trim().to_owned()),
        },
        Err(e) => Err(e.to_string()),
    };
    notify(tx, ZellijNotice::ActionDone { label, result }).await;
}

/// Reads tabs and panes of `session` with the list commands.
pub async fn resync(conn: &Conn, tx: &mpsc::Sender<SshEvent>, session: String) {
    let (tabs_script, panes_script) = (list_tabs_script(&session), list_panes_script(&session));
    let (tabs, panes) = tokio::join!(
        exec_capture(conn, &tabs_script),
        exec_capture(conn, &panes_script),
    );
    let parsed = tabs
        .map_err(|e| e.to_string())
        .and_then(|t| parse_list_tabs(&t.stdout).map_err(|e| e.to_string()))
        .and_then(|tabs| {
            let panes = panes
                .map_err(|e| e.to_string())
                .and_then(|p| parse_list_panes(&p.stdout).map_err(|e| e.to_string()))?;
            Ok((tabs, panes))
        });
    match parsed {
        Ok((tabs, panes)) => {
            notify(
                tx,
                ZellijNotice::Snapshot {
                    session,
                    tabs,
                    panes,
                },
            )
            .await
        }
        Err(why) => {
            notify(
                tx,
                ZellijNotice::ActionDone {
                    label: "refresh".into(),
                    result: Err(why),
                },
            )
            .await;
        }
    }
}

struct StreamEnd {
    delivered: bool,
    stderr: String,
}

async fn stream_events_once(
    conn: &Conn,
    tx: &mpsc::Sender<SshEvent>,
    session: &str,
) -> Result<StreamEnd, SshError> {
    let mut channel = open_exec(conn, &events_script(session)).await?;
    let mut end = StreamEnd {
        delivered: false,
        stderr: String::new(),
    };
    let mut pending = Vec::new();
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { ref data } => {
                pending.extend_from_slice(data);
                while let Some(newline) = pending.iter().position(|&b| b == b'\n') {
                    let raw: Vec<u8> = pending.drain(..=newline).collect();
                    if let Ok(Some(event)) = parse_event_line(&String::from_utf8_lossy(&raw)) {
                        end.delivered = true;
                        notify(
                            tx,
                            ZellijNotice::Event {
                                session: session.to_owned(),
                                event,
                            },
                        )
                        .await;
                    }
                }
            }
            ChannelMsg::ExtendedData { ref data, .. } if end.stderr.len() < STDERR_CAP => {
                end.stderr.push_str(&String::from_utf8_lossy(data));
            }
            ChannelMsg::Close => break,
            _ => {}
        }
    }
    Ok(end)
}

async fn session_is_running(conn: &Conn, session: &str) -> bool {
    match exec_capture(conn, LIST_SESSIONS_SCRIPT).await {
        Ok(out) => parse_list_sessions(&out.stdout)
            .iter()
            .any(|s| s.name == session && !s.exited),
        Err(_) => true,
    }
}

/// Streams `zellij --session <session> events`, reconnecting while the session lives.
///
/// Every reconnect starts with a fresh `initial_state`, so state rebuilt from the stream never
/// drifts. When `expect_creation` is set the session may not exist yet (the PTY was just told
/// to create it) and is waited for briefly. Ends by reporting why through
/// [`ZellijNotice::EventsEnded`].
pub async fn run_events(
    conn: &Conn,
    tx: &mpsc::Sender<SshEvent>,
    session: String,
    expect_creation: bool,
) {
    let started = Instant::now();
    let (mut silent, mut ever_delivered) = (0u32, false);
    loop {
        let end = match stream_events_once(conn, tx, &session).await {
            Ok(end) => end,
            Err(e) => StreamEnd {
                delivered: false,
                stderr: e.to_string(),
            },
        };
        if tx.is_closed() {
            return;
        }
        ever_delivered |= end.delivered;
        if !session_is_running(conn, &session).await {
            if expect_creation && !ever_delivered && started.elapsed() < CREATION_GRACE {
                tokio::time::sleep(Duration::from_millis(400)).await;
                continue;
            }
            let reason = if ever_delivered {
                EventsEnd::SessionGone
            } else {
                EventsEnd::Failed(first_line(&end.stderr, "session not found"))
            };
            notify(tx, ZellijNotice::EventsEnded { session, reason }).await;
            return;
        }
        silent = if end.delivered { 0 } else { silent + 1 };
        if silent >= MAX_SILENT_RECONNECTS {
            let reason = EventsEnd::Failed(first_line(&end.stderr, "events stream unavailable"));
            notify(tx, ZellijNotice::EventsEnded { session, reason }).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(500 * u64::from(silent + 1))).await;
    }
}

fn first_line(text: &str, fallback: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}
