use crate::model::{
    ZellijClient, ZellijEvent, ZellijInputMode, ZellijPane, ZellijSession, ZellijTab,
};

/// What the owner of a [`ZellijState`] should do after an event changed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZellijEffect {
    /// Nothing beyond redrawing.
    None,
    /// Clients came or went: check again which session the PTY is attached to.
    Reprobe,
    /// The session was renamed; reconnect the events stream under the new name.
    SessionRenamed(String),
    /// The server is shutting down.
    SessionEnded,
}

/// Live view of the Zellij session a terminal is attached to.
///
/// Zellij keeps focus and input mode per client, and `zellij action` commands go to the client
/// that was active last, so the tab, pane and mode shown here follow one *viewed* client: the
/// PTY's own client when it could be told apart from other attached devices, otherwise the
/// client that produced the latest event.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZellijState {
    /// Zellij is installed on the host.
    pub detected: bool,
    /// Output of `zellij --version`.
    pub version: Option<String>,
    /// Session the PTY is attached to; `None` at a plain shell.
    pub active_session: Option<String>,
    /// Attach was requested and no event has confirmed it yet.
    pub pending_session: Option<String>,
    /// Sessions known on the host.
    pub sessions: Vec<ZellijSession>,
    /// Tabs of the attached session.
    pub tabs: Vec<ZellijTab>,
    /// Panes of the attached session.
    pub panes: Vec<ZellijPane>,
    /// Clients attached to the session.
    pub clients: Vec<ZellijClient>,
    /// Input mode of the viewed client.
    pub mode: ZellijInputMode,
    /// The events stream delivered its snapshot and is live.
    pub events_connected: bool,
    /// Client id of this PTY, when it is certain.
    pub own_client: Option<u32>,
    last_client: Option<u32>,
    expect_own_client: bool,
}

impl ZellijState {
    /// Records that an attach to `session` was started by this app and waits for its events.
    pub fn begin_attach(&mut self, session: &str) {
        self.clear_attachment();
        self.pending_session = Some(session.to_owned());
        self.expect_own_client = true;
    }

    /// Records that a process probe found the PTY attached to `session`.
    pub fn confirm_attached(&mut self, session: &str) {
        if self.active_session.as_deref() != Some(session) {
            self.clear_attachment();
            self.active_session = Some(session.to_owned());
        }
        self.pending_session = None;
        self.expect_own_client = false;
    }

    /// Forgets everything about the attached session; the sessions list and detection stay.
    pub fn clear_attachment(&mut self) {
        self.active_session = None;
        self.pending_session = None;
        self.tabs.clear();
        self.panes.clear();
        self.clients.clear();
        self.mode = ZellijInputMode::Normal;
        self.events_connected = false;
        self.own_client = None;
        self.last_client = None;
        self.expect_own_client = false;
    }

    /// Tab the viewed client has focused.
    pub fn active_tab(&self) -> Option<&ZellijTab> {
        self.tabs.iter().find(|t| t.active)
    }

    /// Pane the viewed client has focused.
    pub fn focused_pane(&self) -> Option<&ZellijPane> {
        self.panes.iter().find(|p| p.focused)
    }

    /// Panes the user can work in on one tab, tiled before floating.
    pub fn panes_in_tab(&self, tab_id: u64) -> Vec<&ZellijPane> {
        let mut panes: Vec<&ZellijPane> = self
            .panes
            .iter()
            .filter(|p| p.tab_id == Some(tab_id) && p.is_user_pane())
            .collect();
        panes.sort_by_key(|p| p.floating);
        panes
    }

    /// The client whose focus and mode the state mirrors.
    pub fn view_client(&self) -> Option<&ZellijClient> {
        let by_id = |id: u32| self.clients.iter().find(|c| c.client_id == id);
        self.own_client
            .and_then(by_id)
            .or_else(|| self.last_client.and_then(by_id))
            .or_else(|| {
                let mut live = self.live_clients();
                match (live.next(), live.next()) {
                    (Some(only), None) => Some(only),
                    _ => None,
                }
            })
    }

    /// Clients with a focus; Zellij also lists a placeholder client without tab or pane.
    fn live_clients(&self) -> impl Iterator<Item = &ZellijClient> {
        self.clients
            .iter()
            .filter(|c| c.tab_id.is_some() || c.pane_id.is_some())
    }

    /// Replaces tabs and panes with a fresh `list-tabs` and `list-panes` read.
    ///
    /// Those lists carry the focus of the client that was active last, so it is kept when no
    /// client is known to view.
    pub fn apply_snapshot(&mut self, tabs: Vec<ZellijTab>, panes: Vec<ZellijPane>) {
        self.tabs = tabs;
        self.tabs.sort_by_key(|t| t.position);
        self.panes = panes;
        self.recount_panes();
        if self.view_client().is_some() {
            self.sync_view();
        }
    }

    /// Applies one event and reports what the owner should do next.
    pub fn apply_event(&mut self, event: ZellijEvent) -> ZellijEffect {
        let effect = self.reduce(event);
        self.recount_panes();
        self.sync_view();
        effect
    }

    fn reduce(&mut self, event: ZellijEvent) -> ZellijEffect {
        match event {
            ZellijEvent::InitialState {
                session,
                tabs,
                panes,
                clients,
            } => {
                if let Some(name) = session {
                    self.active_session = Some(name);
                }
                self.pending_session = None;
                self.tabs = tabs;
                self.tabs.sort_by_key(|t| t.position);
                self.panes = panes;
                self.clients = clients;
                self.last_client = None;
                self.own_client = None;
                self.events_connected = true;
                self.detected = true;
                if !self.expect_own_client {
                    self.own_client = {
                        let mut terminals = self.live_clients().filter(|c| !c.is_web);
                        match (terminals.next(), terminals.next()) {
                            (Some(only), None) => Some(only.client_id),
                            _ => None,
                        }
                    };
                }
            }
            ZellijEvent::TabCreated { tab } => {
                self.tabs.retain(|t| t.tab_id != tab.tab_id);
                self.tabs.push(tab);
                self.tabs.sort_by_key(|t| t.position);
            }
            ZellijEvent::TabClosed { tab_id } => {
                self.tabs.retain(|t| t.tab_id != tab_id);
                self.panes.retain(|p| p.tab_id != Some(tab_id));
                for client in &mut self.clients {
                    if client.tab_id == Some(tab_id) {
                        client.tab_id = None;
                        client.pane_id = None;
                    }
                }
            }
            ZellijEvent::TabRenamed { tab_id, name } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                    tab.name = name;
                }
            }
            ZellijEvent::TabMoved { tab_id, position } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
                    tab.position = position;
                }
                self.tabs.sort_by_key(|t| t.position);
            }
            ZellijEvent::TabFocused { client_id, tab_id } => {
                if let Some(client) = self.client_entry(client_id) {
                    client.tab_id = Some(tab_id);
                }
            }
            ZellijEvent::PaneOpened { pane } => {
                self.panes.retain(|p| p.id != pane.id);
                self.panes.push(pane);
            }
            ZellijEvent::PaneClosed { pane_id } => {
                self.panes.retain(|p| p.id != pane_id);
                for client in &mut self.clients {
                    if client.pane_id.as_deref() == Some(pane_id.as_str()) {
                        client.pane_id = None;
                    }
                }
            }
            ZellijEvent::PaneExited { pane_id } => {
                self.with_pane(&pane_id, |p| p.exited = true);
            }
            ZellijEvent::PaneFocused {
                client_id,
                pane_id,
                tab_id,
            } => {
                if let Some(client) = self.client_entry(client_id) {
                    client.pane_id = Some(pane_id);
                    if tab_id.is_some() {
                        client.tab_id = tab_id;
                    }
                }
            }
            ZellijEvent::PaneRenamed { pane_id, title } => {
                self.with_pane(&pane_id, |p| p.title = title);
            }
            ZellijEvent::PaneFloatingChanged { pane_id, floating } => {
                self.with_pane(&pane_id, |p| p.floating = floating);
            }
            ZellijEvent::PaneFullscreenChanged {
                pane_id,
                fullscreen,
            } => {
                self.with_pane(&pane_id, |p| p.fullscreen = fullscreen);
            }
            ZellijEvent::PaneCwdChanged { pane_id, cwd } => {
                self.with_pane(&pane_id, |p| p.cwd = Some(cwd));
            }
            ZellijEvent::PaneCommandChanged { pane_id, command } => {
                self.with_pane(&pane_id, |p| p.command = Some(command));
            }
            ZellijEvent::ModeChanged { client_id, mode } => {
                if let Some(client) = self.client_entry(client_id) {
                    client.mode = mode;
                }
            }
            ZellijEvent::ClientAttached { client_id, is_web } => {
                if !self.clients.iter().any(|c| c.client_id == client_id) {
                    self.clients.push(ZellijClient {
                        client_id,
                        is_web,
                        tab_id: None,
                        pane_id: None,
                        mode: ZellijInputMode::Normal,
                    });
                }
                if self.expect_own_client && !is_web {
                    self.own_client = Some(client_id);
                    self.expect_own_client = false;
                }
                return ZellijEffect::Reprobe;
            }
            ZellijEvent::ClientDetached { client_id } => {
                self.clients.retain(|c| c.client_id != client_id);
                if self.own_client == Some(client_id) {
                    self.own_client = None;
                }
                if self.last_client == Some(client_id) {
                    self.last_client = None;
                }
                return ZellijEffect::Reprobe;
            }
            ZellijEvent::SessionRenamed { name } => {
                self.active_session = Some(name.clone());
                return ZellijEffect::SessionRenamed(name);
            }
            ZellijEvent::SessionEnding => {
                self.events_connected = false;
                return ZellijEffect::SessionEnded;
            }
            ZellijEvent::Unknown { .. } => {}
        }
        ZellijEffect::None
    }

    /// Finds or creates the client an event names and marks it as the latest active one.
    fn client_entry(&mut self, client_id: Option<u32>) -> Option<&mut ZellijClient> {
        let id = client_id?;
        self.last_client = Some(id);
        if let Some(at) = self.clients.iter().position(|c| c.client_id == id) {
            return self.clients.get_mut(at);
        }
        self.clients.push(ZellijClient {
            client_id: id,
            is_web: false,
            tab_id: None,
            pane_id: None,
            mode: ZellijInputMode::Normal,
        });
        self.clients.last_mut()
    }

    fn with_pane(&mut self, pane_id: &str, change: impl FnOnce(&mut ZellijPane)) {
        if let Some(pane) = self.panes.iter_mut().find(|p| p.id == pane_id) {
            change(pane);
        }
    }

    fn recount_panes(&mut self) {
        for tab in &mut self.tabs {
            let mut count = 0;
            let mut fullscreen = false;
            for pane in self.panes.iter().filter(|p| p.tab_id == Some(tab.tab_id)) {
                if pane.is_user_pane() {
                    count += 1;
                }
                fullscreen |= pane.fullscreen;
            }
            tab.pane_count = count;
            tab.fullscreen = fullscreen;
        }
    }

    fn sync_view(&mut self) {
        let view = self.view_client().cloned();
        let tab = view.as_ref().and_then(|c| c.tab_id);
        let pane = view.as_ref().and_then(|c| c.pane_id.clone());
        for t in &mut self.tabs {
            t.active = Some(t.tab_id) == tab;
        }
        for p in &mut self.panes {
            p.focused = pane.as_deref() == Some(p.id.as_str());
        }
        self.mode = view.map(|c| c.mode).unwrap_or_default();
    }
}
