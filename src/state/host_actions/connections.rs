//! The Connections tab: what is open, and closing or restarting it.

use chrono::{DateTime, Utc};
use openterm_ssh::TransferStatus;
use uuid::Uuid;

use crate::state::overlays::Confirm;
use crate::state::library_ui::ForwardState;
use crate::state::{ActiveForward, State};

impl State {
    /// Forwards that run, start or failed; a stopped one is only listed under Forwards.
    pub fn open_forwards(&self) -> impl Iterator<Item = &ActiveForward> {
        self.active_forwards.iter().filter(|f| self.forward_state(f.rule.id) != ForwardState::Stopped)
    }

    /// Terminals, file tabs and forwards the Connections tab lists.
    pub fn open_connections(&self) -> usize {
        self.sessions.len() + self.sftp_tabs.len() + self.open_forwards().count()
    }

    /// Closes a file tab. Running transfers stop with it, so that asks first.
    pub fn ask_close_files_tab(&mut self, tab_id: Uuid) {
        let moving = self
            .transfers
            .iter()
            .any(|t| matches!(t.status, TransferStatus::Running | TransferStatus::Queued));
        if !moving {
            self.close_sftp_tab(tab_id);
            return;
        }
        self.ask_confirm(
            Confirm::new(
                "Close this file tab?",
                "Files are still being transferred. They stop when the tab closes.",
                "Close",
                move |s, _| s.close_sftp_tab(tab_id),
            )
            .danger(),
        );
    }

    /// Opens the failed file tab's host again in a fresh tab.
    pub fn reopen_files_tab(&mut self, tab_id: Uuid) {
        let Some(host_id) = self.sftp_tabs.iter().find(|t| t.id == tab_id).map(|t| t.host_id) else {
            return;
        };
        self.close_sftp_tab(tab_id);
        self.browse_files(host_id);
    }

    /// Hosts used before, newest first.
    pub fn recent_hosts(&self, limit: usize) -> Vec<&openterm_core::Host> {
        let mut hosts: Vec<_> = self.vault.hosts.iter().filter(|h| h.last_connected_at.is_some()).collect();
        hosts.sort_by_key(|h| std::cmp::Reverse(h.last_connected_at));
        hosts.truncate(limit);
        hosts
    }
}

/// "2 h 14 min", how long a connection has been open.
pub fn uptime(since: DateTime<Utc>) -> String {
    let secs = (Utc::now() - since).num_seconds().max(0);
    match secs {
        0..=59 => format!("{secs} s"),
        60..=3599 => format!("{} min", secs / 60),
        3600..=86_399 => format!("{} h {} min", secs / 3600, secs % 3600 / 60),
        _ => format!("{} d {} h", secs / 86_400, secs % 86_400 / 3600),
    }
}
