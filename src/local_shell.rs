use crate::state::{State, TerminalSession};
use hobel::Tx;
use openterm_pty::{LocalShellSpec, spawn_local_shell};
use tokio::sync::mpsc;
use uuid::Uuid;

impl State {
    /// Open an independent login shell without storing a vault host or reconnecting after exit.
    pub fn open_local_shell(&mut self, tx: &mut Tx) {
        let (Some(rt), Some(handle)) = (&self.rt, self.handle.clone()) else {
            return;
        };
        let spec = LocalShellSpec::default();
        let title = spec
            .shell
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let id = Uuid::new_v4();
        let mut session = TerminalSession::new(
            id,
            None,
            title,
            "localhost".into(),
            spec.cols,
            spec.rows,
            self.vault.settings.scrollback_lines as usize,
        );
        session.auto_reconnect = false;
        session.term.image_protocols_enabled = self.vault.settings.image_protocols_enabled;
        let (commands, rx) = mpsc::channel(64);
        let (events, mut output) = mpsc::channel(256);
        session.cmd_tx = Some(commands);
        self.sessions.push(session);
        self.active_session = Some(id);
        rt.spawn(spawn_local_shell(spec, rx, events));
        rt.spawn(async move {
            while let Some(event) = output.recv().await {
                handle.update_if(move |state, tx| state.handle_ssh_event(id, event, tx));
            }
        });
        tx.instant();
    }
}
