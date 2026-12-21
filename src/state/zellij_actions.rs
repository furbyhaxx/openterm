//! Zellij behaviour of a terminal session: which session the PTY is attached to, attaching,
//! detaching, actions, and the probes and event stream that keep the view current.

use std::time::{Duration, Instant};

use hobel::Tx;
use openterm_ssh::{EventsEnd, SshCommand, ZellijNotice};
use openterm_zellij::{
    AltScreenScanner, AttachProbe, ZellijAction, ZellijEffect, attach_command,
    hangup_client_script, shell_quote,
};
use uuid::Uuid;

use super::{State, TerminalSession};

/// Action labels after which the list of sessions on the host may have changed.
const SESSION_LABELS: &[&str] = &[
    "rename session",
    "kill session",
    "delete session",
    "switch session",
];
const HANGUP_DETACH: &str = "hangup-detach";
const HANGUP_SWITCH: &str = "hangup-switch";
/// How long an attach this app just typed is believed before a probe may contradict it.
const INTENT_TRUST: Duration = Duration::from_secs(6);

/// A question or menu shown over the terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZellijDialog {
    /// Long-press menu of one tab.
    TabMenu { tab_id: u64 },
    /// Name entry for one tab.
    RenameTab { tab_id: u64 },
    /// Name entry for a session.
    RenameSession { name: String },
    /// Confirmation before a session is killed or, when `exited`, deleted.
    ConfirmKill { name: String, exited: bool },
}

/// Bookkeeping of the Zellij link of one terminal session; nothing here is drawn directly.
#[derive(Default)]
pub struct ZellijLink {
    alt_screen: AltScreenScanner,
    probe_inflight: bool,
    probe_dirty: bool,
    args_retry_done: bool,
    intent_at: Option<Instant>,
    /// Process id of this PTY's `zellij` client on the host, from the last probe.
    client_pid: Option<u32>,
    /// Session to attach to once this PTY's client has hung up, and whether to create it.
    switch_to: Option<(String, bool)>,
    /// Session the events stream was last started for.
    events_for: Option<String>,
    /// The second row of the bar is folded away.
    pub actions_collapsed: bool,
}

impl ZellijLink {
    /// Forgets what belonged to the previous connection; the user's layout choice stays.
    pub fn reset_transport(&mut self) {
        *self = Self {
            actions_collapsed: self.actions_collapsed,
            ..Self::default()
        };
    }
}

fn invalid_session_name(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        Some("Enter a session name.")
    } else if name.contains('/') || name.chars().any(char::is_control) {
        Some("Session names cannot contain '/' or control characters.")
    } else {
        None
    }
}

fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or(text)
}

impl TerminalSession {
    fn send_cmd(&self, command: SshCommand) -> bool {
        self.cmd_tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(command).is_ok())
    }

    /// Runs a Zellij shell script on its own exec channel; failures come back as a toast.
    pub fn exec_zellij(&self, script: String) {
        self.send_cmd(SshCommand::ExecDetached {
            script,
            label: "command".into(),
        });
    }

    /// Sends `action` to the session this PTY is attached to.
    ///
    /// Pane actions are pinned to the focused pane the view knows, so they hit the pane on
    /// screen even when another attached device was active last. Fails with a user-facing
    /// message when the PTY is not attached to a session or not connected.
    pub fn run_zellij(&mut self, action: ZellijAction) -> Result<(), String> {
        let session = match self.zellij.active_session.clone() {
            Some(name) => name,
            None if action.names_own_session() => String::new(),
            None => return Err("Not attached to a Zellij session.".into()),
        };
        self.run_zellij_in(&session, action)
    }

    /// Sends `action` to a named session, which need not be the attached one.
    pub fn run_zellij_in(&mut self, session: &str, action: ZellijAction) -> Result<(), String> {
        let pane = (self.zellij.active_session.as_deref() == Some(session))
            .then(|| self.zellij.focused_pane().map(|p| p.id.clone()))
            .flatten();
        let script = action.to_command_targeting(session, pane.as_deref());
        self.run_zellij_script(script, action.describe())?;
        if action.changes_sessions() {
            self.request_attachment_probe(900);
        }
        Ok(())
    }

    fn run_zellij_script(&self, script: String, label: &str) -> Result<(), String> {
        if self.send_cmd(SshCommand::ExecDetached {
            script,
            label: label.into(),
        }) {
            Ok(())
        } else {
            Err("Not connected.".into())
        }
    }

    /// Asks which session this PTY's `zellij` client is attached to; calls made while a probe
    /// runs collapse into one follow-up probe.
    pub fn request_attachment_probe(&mut self, delay_ms: u64) {
        if !self.zellij.detected {
            return;
        }
        if self.zellij_link.probe_inflight {
            self.zellij_link.probe_dirty = true;
        } else if self.send_cmd(SshCommand::ProbeZellijAttachment { delay_ms }) {
            self.zellij_link.probe_inflight = true;
        }
    }

    /// Watches PTY output for a full-screen client starting or stopping, the cheapest sign
    /// that the attached session may have changed.
    pub fn watch_for_zellij_client(&mut self, output: &[u8]) {
        if !self.zellij.detected {
            return;
        }
        match self.zellij_link.alt_screen.scan(output) {
            Some(true) => self.request_attachment_probe(700),
            Some(false) => self.request_attachment_probe(300),
            None => {}
        }
    }

    fn start_events(&mut self, session: &str, expect_creation: bool) {
        self.zellij_link.events_for = Some(session.to_owned());
        self.send_cmd(SshCommand::StartZellijEvents {
            session: session.to_owned(),
            expect_creation,
        });
    }

    fn stop_events(&mut self) {
        self.zellij_link.events_for = None;
        self.send_cmd(SshCommand::StopZellijEvents);
    }

    /// Types the attach command at the shell prompt and starts following the session.
    fn type_attach(&mut self, name: &str, create: bool) {
        self.send_bytes(format!("{}\n", attach_command(name, create)).into_bytes());
        self.zellij.begin_attach(name);
        self.zellij_link.intent_at = Some(Instant::now());
        self.start_events(name, create);
        self.request_attachment_probe(1500);
    }

    fn drop_attachment(&mut self) {
        self.zellij.clear_attachment();
        self.stop_events();
        self.send_cmd(SshCommand::ProbeZellijSessions);
    }

    fn adopt_session(&mut self, session: &str) {
        self.zellij.confirm_attached(session);
        self.start_events(session, false);
        self.send_cmd(SshCommand::ProbeZellijSessions);
    }

    fn apply_attachment_probe(&mut self, probe: AttachProbe) {
        self.zellij_link.probe_inflight = false;
        if std::mem::take(&mut self.zellij_link.probe_dirty) {
            self.request_attachment_probe(300);
        }
        let fresh_intent = self
            .zellij_link
            .intent_at
            .is_some_and(|at| at.elapsed() < INTENT_TRUST);
        match probe {
            AttachProbe::Unsupported | AttachProbe::Unresolved => {}
            AttachProbe::NoClient => {
                self.zellij_link.client_pid = None;
                let believed =
                    self.zellij.active_session.is_some() || self.zellij.pending_session.is_some();
                if believed && !fresh_intent {
                    self.drop_attachment();
                }
            }
            AttachProbe::Attached {
                session,
                pid,
                from_args,
            } => {
                self.zellij_link.client_pid = Some(pid);
                let known = self.zellij.active_session.as_deref() == Some(session.as_str())
                    || self.zellij.pending_session.as_deref() == Some(session.as_str());
                let following = self.zellij_link.events_for.as_deref() == Some(session.as_str());
                if from_args {
                    // The command line says where the client started, not where it is now, so it
                    // is believed only when nothing better is known; the socket usually answers
                    // within seconds, once Zellij has written the session's metadata.
                    let nothing_known = self.zellij.active_session.is_none()
                        && self.zellij.pending_session.is_none();
                    if nothing_known {
                        self.adopt_session(&session);
                    }
                    if !std::mem::replace(&mut self.zellij_link.args_retry_done, true) {
                        self.request_attachment_probe(2500);
                    }
                } else if !(known && following) {
                    self.adopt_session(&session);
                }
            }
        }
    }
}

impl State {
    /// Sends `action` for terminal session `sid`, telling the user when it cannot be sent.
    pub fn zellij_run(&mut self, sid: Uuid, action: ZellijAction) {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == sid) else {
            return;
        };
        if let Err(why) = sess.run_zellij(action) {
            self.toast = Some(why);
        }
    }

    /// Opens the session picker and refreshes its list.
    pub fn open_zellij_picker(&mut self) {
        self.zellij_picker_open = true;
        if let Some(sess) = self.active_session_mut() {
            sess.send_cmd(SshCommand::ProbeZellijSessions);
        }
    }

    /// Re-reads the sessions and, when attached, tabs and panes.
    pub fn zellij_refresh(&mut self, sid: Uuid) {
        let Some(sess) = self.sessions.iter().find(|s| s.id == sid) else {
            return;
        };
        sess.send_cmd(SshCommand::ProbeZellijSessions);
        if let Some(session) = sess.zellij.active_session.clone() {
            sess.send_cmd(SshCommand::ResyncZellij { session });
        }
    }

    /// Attaches the PTY to `name`, creating it when `create` is set.
    ///
    /// At a shell prompt the attach is typed into the PTY. Inside a session this PTY's own
    /// client is made to exit (`zellij action switch-session` goes to the client that was
    /// active last, which may be another device or none at all) and the attach is typed at the
    /// prompt that returns.
    pub fn zellij_attach(&mut self, sid: Uuid, name: &str, create: bool) {
        let name = name.trim();
        if let Some(why) = invalid_session_name(name) {
            self.toast = Some(why.into());
            return;
        }
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == sid) else {
            return;
        };
        if sess.cmd_tx.is_none() {
            self.toast = Some("Not connected.".into());
            return;
        }
        if sess.zellij.active_session.as_deref() == Some(name) {
            self.toast = Some(format!("Already attached to {name}."));
            return;
        }
        if sess.zellij.pending_session.is_some() {
            self.toast = Some("Still attaching, one moment.".into());
            return;
        }
        let result = if let Some(current) = sess.zellij.active_session.clone() {
            match sess.zellij_link.client_pid {
                Some(pid) => {
                    sess.zellij_link.switch_to = Some((name.to_owned(), create));
                    sess.zellij_link.intent_at = Some(Instant::now());
                    sess.zellij.clear_attachment();
                    sess.stop_events();
                    sess.run_zellij_script(hangup_client_script(pid), HANGUP_SWITCH)
                }
                None => {
                    let switch = ZellijAction::SwitchSession(name.to_owned()).to_command(&current);
                    let script = if create {
                        format!(
                            "zellij attach --create-background {} >/dev/null 2>&1; {switch}",
                            shell_quote(name)
                        )
                    } else {
                        switch
                    };
                    let sent = sess.run_zellij_script(script, "switch session");
                    sess.request_attachment_probe(1200);
                    sent
                }
            }
        } else {
            sess.type_attach(name, create);
            Ok(())
        };
        if let Err(why) = result {
            self.toast = Some(why);
        }
    }

    /// Detaches this PTY's client from its session; the session keeps running.
    pub fn zellij_detach(&mut self, sid: Uuid) {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == sid) else {
            return;
        };
        let result = match sess.zellij_link.client_pid {
            Some(pid) if sess.zellij.active_session.is_some() => {
                sess.run_zellij_script(hangup_client_script(pid), HANGUP_DETACH)
            }
            _ => sess.run_zellij(ZellijAction::Detach),
        };
        if let Err(why) = result {
            self.toast = Some(why);
        }
    }

    /// Renames one tab of the attached session.
    pub fn zellij_rename_tab(&mut self, sid: Uuid, tab_id: u64, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.toast = Some("Enter a tab name.".into());
            return;
        }
        self.zellij_run(
            sid,
            ZellijAction::RenameTabById {
                id: tab_id,
                name: name.to_owned(),
            },
        );
    }

    /// Moves one tab a position left or right; the move acts on the focused tab, so the tab is
    /// focused first in the same script.
    pub fn zellij_move_tab(&mut self, sid: Uuid, tab_id: u64, right: bool) {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == sid) else {
            return;
        };
        let Some(session) = sess.zellij.active_session.clone() else {
            self.toast = Some("Not attached to a Zellij session.".into());
            return;
        };
        let script = format!(
            "{}; {}",
            ZellijAction::GoToTabById(tab_id).to_command(&session),
            ZellijAction::MoveTab { right }.to_command(&session)
        );
        if let Err(why) = sess.run_zellij_script(script, "move tab") {
            self.toast = Some(why);
        }
    }

    /// Renames the session `old`.
    pub fn zellij_rename_session(&mut self, sid: Uuid, old: &str, new: &str) {
        let new = new.trim();
        if let Some(why) = invalid_session_name(new) {
            self.toast = Some(why.into());
            return;
        }
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == sid) else {
            return;
        };
        if let Err(why) = sess.run_zellij_in(old, ZellijAction::RenameSession(new.to_owned())) {
            self.toast = Some(why);
        }
    }

    /// Kills a running session, or deletes one that already exited.
    pub fn zellij_kill_session(&mut self, sid: Uuid, name: &str, exited: bool) {
        let action = if exited {
            ZellijAction::DeleteSession(name.to_owned())
        } else {
            ZellijAction::KillSession(name.to_owned())
        };
        self.zellij_run(sid, action);
    }

    /// Focuses a pane, first switching to its tab when it lives in another one.
    pub fn zellij_focus_pane(&mut self, sid: Uuid, pane_id: &str) {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == sid) else {
            return;
        };
        let Some(session) = sess.zellij.active_session.clone() else {
            self.toast = Some("Not attached to a Zellij session.".into());
            return;
        };
        let tab = sess
            .zellij
            .panes
            .iter()
            .find(|p| p.id == pane_id)
            .and_then(|p| p.tab_id);
        let on_active_tab = sess.zellij.active_tab().map(|t| t.tab_id) == tab;
        let focus = ZellijAction::FocusPaneId(pane_id.to_owned()).to_command(&session);
        let script = match tab {
            Some(tab_id) if !on_active_tab => format!(
                "{}; {focus}",
                ZellijAction::GoToTabById(tab_id).to_command(&session)
            ),
            _ => focus,
        };
        if let Err(why) = sess.run_zellij_script(script, "focus pane") {
            self.toast = Some(why);
        }
    }

    /// Handles what the Zellij side of a session's connection reports.
    pub(super) fn handle_zellij_notice(
        &mut self,
        session_id: Uuid,
        notice: ZellijNotice,
        tx: &mut Tx,
    ) -> bool {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        let mut toast = None;
        let tab_before = sess.zellij.active_tab().map(|t| t.tab_id);
        match notice {
            ZellijNotice::Detected { version } => {
                sess.zellij.detected = true;
                sess.zellij.version = Some(version);
                let pending = sess.zellij.pending_session.clone();
                if let Some(name) = &pending {
                    sess.start_events(name, true);
                }
                sess.send_cmd(SshCommand::ProbeZellijSessions);
                sess.request_attachment_probe(if pending.is_some() { 1500 } else { 300 });
            }
            ZellijNotice::Absent => {
                sess.zellij.detected = false;
                if sess.zellij.pending_session.take().is_some() {
                    toast = Some("Zellij is not installed on this host.".to_owned());
                }
            }
            ZellijNotice::Sessions(list) => sess.zellij.sessions = list,
            ZellijNotice::Attachment(probe) => sess.apply_attachment_probe(probe),
            ZellijNotice::Event { session, event } => {
                let current = sess
                    .zellij
                    .active_session
                    .as_deref()
                    .or(sess.zellij.pending_session.as_deref());
                if current != Some(session.as_str()) {
                    return false;
                }
                match sess.zellij.apply_event(event) {
                    ZellijEffect::Reprobe => sess.request_attachment_probe(500),
                    ZellijEffect::SessionRenamed(new) => {
                        sess.start_events(&new, false);
                        sess.send_cmd(SshCommand::ProbeZellijSessions);
                    }
                    ZellijEffect::SessionEnded | ZellijEffect::None => {}
                }
            }
            ZellijNotice::EventsEnded { session, reason } => {
                let current = sess
                    .zellij
                    .active_session
                    .as_deref()
                    .or(sess.zellij.pending_session.as_deref());
                if current != Some(session.as_str()) {
                    return false;
                }
                sess.drop_attachment();
                sess.request_attachment_probe(300);
                toast = Some(match reason {
                    EventsEnd::SessionGone => format!("Zellij session {session} ended."),
                    EventsEnd::Failed(why) => {
                        format!("Zellij session {session}: {}", first_line(&why))
                    }
                });
            }
            ZellijNotice::Snapshot {
                session,
                tabs,
                panes,
            } => {
                if sess.zellij.active_session.as_deref() != Some(session.as_str()) {
                    return false;
                }
                sess.zellij.apply_snapshot(tabs, panes);
            }
            ZellijNotice::ActionDone { label, result } => match (label.as_str(), result) {
                (HANGUP_SWITCH, Ok(_)) => {
                    if let Some((name, create)) = sess.zellij_link.switch_to.take() {
                        sess.type_attach(&name, create);
                    }
                }
                (HANGUP_SWITCH, Err(why)) => {
                    sess.zellij_link.switch_to = None;
                    toast = Some(format!("Zellij switch failed: {}", first_line(&why)));
                }
                (HANGUP_DETACH, Ok(_)) => {
                    sess.drop_attachment();
                    sess.request_attachment_probe(600);
                }
                (_, Err(why)) => {
                    toast = Some(format!("Zellij {label}: {}", first_line(&why)));
                }
                (_, Ok(_)) => {
                    if SESSION_LABELS.contains(&label.as_str()) {
                        sess.send_cmd(SshCommand::ProbeZellijSessions);
                    }
                }
            },
        }
        let tab_after = sess.zellij.active_tab().map(|t| t.tab_id);
        if let Some(tab_id) = tab_after.filter(|t| Some(*t) != tab_before) {
            tx.scroll_into_view_in("zj-tabs", format!("zj-tab/{tab_id}"));
        }
        if toast.is_some() {
            self.toast = toast;
        }
        true
    }
}

#[cfg(test)]
#[path = "zellij_actions_tests.rs"]
mod tests;
