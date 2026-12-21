use serde::{Deserialize, Serialize};

use crate::protocol::{ZellijEvent, ZellijInputMode, ZellijPane, ZellijSession, ZellijTab};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZellijState {
    pub detected: bool,
    pub version: Option<String>,
    pub active_session: Option<String>,
    pub sessions: Vec<ZellijSession>,
    pub tabs: Vec<ZellijTab>,
    pub panes: Vec<ZellijPane>,
    pub mode: ZellijInputMode,
    pub events_connected: bool,
}

impl ZellijState {
    pub fn active_tab(&self) -> Option<&ZellijTab> {
        self.tabs.iter().find(|t| t.active)
    }

    pub fn focused_pane(&self) -> Option<&ZellijPane> {
        self.panes.iter().find(|p| p.focused)
    }

    pub fn panes_in_tab(&self, tab_id: u64) -> Vec<&ZellijPane> {
        self.panes
            .iter()
            .filter(|p| p.tab_id == Some(tab_id) && !p.exited)
            .collect()
    }

    pub fn apply_event(&mut self, event: ZellijEvent) {
        match event {
            ZellijEvent::InitialState {
                session,
                tabs,
                panes,
                mode,
            } => {
                if session.is_some() {
                    self.active_session = session;
                }
                self.tabs = tabs;
                self.tabs.sort_by_key(|t| t.position);
                self.panes = panes;
                self.mode = mode;
                self.events_connected = true;
                self.detected = true;
            }
            ZellijEvent::TabCreated { tab } => {
                self.tabs.retain(|t| t.tab_id != tab.tab_id);
                if tab.active {
                    for t in &mut self.tabs {
                        t.active = false;
                    }
                }
                self.tabs.push(tab);
                self.tabs.sort_by_key(|t| t.position);
            }
            ZellijEvent::TabClosed { tab_id } => {
                self.tabs.retain(|t| t.tab_id != tab_id);
                self.panes.retain(|p| p.tab_id != Some(tab_id));
            }
            ZellijEvent::TabRenamed { tab_id, name } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                    tab.name = name;
                }
            }
            ZellijEvent::TabFocused { tab_id } => {
                for t in &mut self.tabs {
                    t.active = t.tab_id == tab_id;
                }
            }
            ZellijEvent::TabMoved { tab_id, position } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                    tab.position = position;
                }
                self.tabs.sort_by_key(|t| t.position);
            }
            ZellijEvent::PaneOpened { pane } => {
                self.panes.retain(|p| p.id != pane.id);
                if pane.focused {
                    for p in &mut self.panes {
                        if p.tab_id == pane.tab_id {
                            p.focused = false;
                        }
                    }
                }
                self.panes.push(pane);
            }
            ZellijEvent::PaneClosed { pane_id } => {
                self.panes.retain(|p| p.id != pane_id);
            }
            ZellijEvent::PaneFocused { pane_id, tab_id } => {
                for p in &mut self.panes {
                    if tab_id.is_none() || p.tab_id == tab_id {
                        p.focused = p.id == pane_id;
                    }
                }
            }
            ZellijEvent::PaneRenamed { pane_id, title } => {
                if let Some(p) = self.panes.iter_mut().find(|p| p.id == pane_id) {
                    p.title = title;
                }
            }
            ZellijEvent::PaneFloatingChanged { pane_id, floating } => {
                if let Some(p) = self.panes.iter_mut().find(|p| p.id == pane_id) {
                    p.floating = floating;
                }
            }
            ZellijEvent::PaneFullscreenChanged {
                pane_id,
                fullscreen,
            } => {
                if let Some(p) = self.panes.iter_mut().find(|p| p.id == pane_id) {
                    p.fullscreen = fullscreen;
                }
            }
            ZellijEvent::PaneCwdChanged { pane_id, cwd } => {
                if let Some(p) = self.panes.iter_mut().find(|p| p.id == pane_id) {
                    p.cwd = Some(cwd);
                }
            }
            ZellijEvent::PaneCommandChanged { pane_id, command } => {
                if let Some(p) = self.panes.iter_mut().find(|p| p.id == pane_id) {
                    p.command = Some(command);
                }
            }
            ZellijEvent::ModeChanged { mode } => {
                self.mode = mode;
            }
            ZellijEvent::SessionRenamed { name } => {
                self.active_session = Some(name);
            }
            ZellijEvent::SessionEnding => {
                self.events_connected = false;
            }
            ZellijEvent::Unknown { .. } => {}
        }
    }
}
