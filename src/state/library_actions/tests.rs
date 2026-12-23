use hobel::Tx;
use openterm_core::Host;
use openterm_ssh::SshCommand;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::state::{ConnectionStatus, State, TerminalSession};

mod forwards;
mod keys;
mod logs;
mod snippets;

fn state_with_hosts() -> State {
    let mut s = State::default();
    s.vault.snippets.clear();
    s.vault.hosts.push(Host::new("devsrv01", "10.0.55.50"));
    s.vault.hosts.push(Host::new("pve01", "10.10.190.21"));
    s
}

/// A connected terminal whose input can be read back.
fn connected(s: &mut State, title: &str) -> (Uuid, mpsc::Receiver<SshCommand>) {
    let id = Uuid::new_v4();
    let (tx, rx) = mpsc::channel(16);
    let mut session = TerminalSession::new(id, None, title.into(), title.into(), 80, 24, 100);
    session.status = ConnectionStatus::Connected;
    session.cmd_tx = Some(tx);
    s.sessions.push(session);
    (id, rx)
}

fn typed(rx: &mut mpsc::Receiver<SshCommand>) -> Option<String> {
    match rx.try_recv() {
        Ok(SshCommand::Input(bytes)) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        _ => None,
    }
}

/// Presses the Undo of the newest notice that has one.
fn undo(s: &mut State) {
    let id = s
        .notices
        .items()
        .iter()
        .rev()
        .find(|n| n.action.is_some())
        .map(|n| n.id)
        .expect("a notice with Undo");
    s.run_notice_action(id, &mut Tx::default());
}

fn said(s: &State, needle: &str) -> bool {
    s.notices.items().iter().any(|n| n.text.contains(needle))
}
