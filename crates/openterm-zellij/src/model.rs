use thiserror::Error;

/// Failure to read Zellij CLI output.
#[derive(Debug, Error)]
pub enum ZellijError {
    /// The payload was not valid JSON.
    #[error("failed to parse zellij JSON payload: {0}")]
    Json(#[from] serde_json::Error),
    /// The payload was JSON but not shaped like Zellij's output.
    #[error("unexpected zellij payload: {0}")]
    Format(String),
}

/// One entry of `zellij list-sessions`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZellijSession {
    /// Session name as passed to `--session`.
    pub name: String,
    /// The server is gone; the session can only be resurrected.
    pub exited: bool,
    /// Age text as Zellij prints it, for example `4days 9h 49m 41s ago`.
    pub created: Option<String>,
    /// Number of attached clients, when it was queried.
    pub clients: Option<u32>,
}

/// A tab with the fields both `list-tabs` and the events stream carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZellijTab {
    /// Stable tab id used by every `*-by-id` action.
    pub tab_id: u64,
    /// Position in the tab bar.
    pub position: usize,
    /// Tab title.
    pub name: String,
    /// The tab the viewed client has focused (derived, see `ZellijState`).
    pub active: bool,
    /// A pane in this tab is fullscreen.
    pub fullscreen: bool,
    /// Typed input goes to every pane of the tab.
    pub sync_input: bool,
    /// Floating panes are shown.
    pub floating_visible: bool,
    /// Selectable terminal and floating panes in the tab.
    pub pane_count: usize,
}

/// A pane of a tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZellijPane {
    /// `terminal_<n>` or `plugin_<n>`; the id `focus-pane-id` and `--pane-id` take.
    pub id: String,
    /// Tab holding the pane.
    pub tab_id: Option<u64>,
    /// Pane title.
    pub title: String,
    /// Running command line, when known.
    pub command: Option<String>,
    /// Working directory, when known.
    pub cwd: Option<String>,
    /// The viewed client's focused pane (derived, see `ZellijState`).
    pub focused: bool,
    /// Pane floats above the tiled layout.
    pub floating: bool,
    /// Pane is fullscreen.
    pub fullscreen: bool,
    /// Command inside the pane has exited.
    pub exited: bool,
    /// Pane shows a plugin rather than a terminal.
    pub is_plugin: bool,
    /// The user can focus the pane (tab and status bars are not selectable).
    pub selectable: bool,
    /// The pane is hidden away (for example the `zellij:link` helper).
    pub suppressed: bool,
}

impl ZellijPane {
    /// A real pane the user works in: not a bar, not a hidden helper.
    pub fn is_user_pane(&self) -> bool {
        self.selectable && !self.suppressed
    }

    /// Title for a list: Zellij's generic `Pane #3` becomes the command it runs.
    pub fn display_title(&self) -> String {
        let generic = self.title.is_empty() || self.title.starts_with("Pane #");
        match (&self.command, generic) {
            (Some(command), true) => command
                .split_whitespace()
                .next()
                .and_then(|program| program.rsplit('/').next())
                .unwrap_or(command)
                .to_owned(),
            _ => self.title.clone(),
        }
    }
}

/// A client attached to a session, as the events stream describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZellijClient {
    /// Zellij's client id.
    pub client_id: u32,
    /// Attached through the web client rather than a terminal.
    pub is_web: bool,
    /// Tab the client has focused.
    pub tab_id: Option<u64>,
    /// Pane the client has focused.
    pub pane_id: Option<String>,
    /// Input mode of the client.
    pub mode: ZellijInputMode,
}

/// Zellij input mode of a client.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ZellijInputMode {
    /// Default mode.
    #[default]
    Normal,
    /// Keys go to the focused pane.
    Locked,
    /// Pane management.
    Pane,
    /// Tab management.
    Tab,
    /// Resizing panes.
    Resize,
    /// Moving panes.
    Move,
    /// Searching scrollback.
    Search,
    /// Typing a search term.
    EnterSearch,
    /// Renaming a tab.
    RenameTab,
    /// Renaming a pane.
    RenamePane,
    /// Session management.
    Session,
    /// Scrolling.
    Scroll,
    /// tmux compatibility mode.
    Tmux,
    /// Prompt.
    Prompt,
}

impl ZellijInputMode {
    /// Parses a mode name as Zellij prints it in events (`locked`, `renametab`, ...).
    pub fn from_name(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "locked" => Self::Locked,
            "pane" => Self::Pane,
            "tab" => Self::Tab,
            "resize" => Self::Resize,
            "move" => Self::Move,
            "search" => Self::Search,
            "entersearch" | "enter_search" => Self::EnterSearch,
            "renametab" | "rename_tab" => Self::RenameTab,
            "renamepane" | "rename_pane" => Self::RenamePane,
            "session" => Self::Session,
            "scroll" => Self::Scroll,
            "tmux" => Self::Tmux,
            "prompt" => Self::Prompt,
            _ => Self::Normal,
        }
    }

    /// Upper-case label for the mode pill.
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Locked => "LOCKED",
            Self::Pane => "PANE",
            Self::Tab => "TAB",
            Self::Resize => "RESIZE",
            Self::Move => "MOVE",
            Self::Search | Self::EnterSearch => "SEARCH",
            Self::RenameTab => "RENAME TAB",
            Self::RenamePane => "RENAME PANE",
            Self::Session => "SESSION",
            Self::Scroll => "SCROLL",
            Self::Tmux => "TMUX",
            Self::Prompt => "PROMPT",
        }
    }
}

/// One line of `zellij events`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZellijEvent {
    /// Full snapshot sent when the stream starts.
    InitialState {
        /// Session the stream belongs to.
        session: Option<String>,
        /// All tabs.
        tabs: Vec<ZellijTab>,
        /// All panes.
        panes: Vec<ZellijPane>,
        /// Attached clients with their focus and mode.
        clients: Vec<ZellijClient>,
    },
    /// A tab was created.
    TabCreated { tab: ZellijTab },
    /// A tab was closed.
    TabClosed { tab_id: u64 },
    /// A tab got a new name.
    TabRenamed { tab_id: u64, name: String },
    /// A client focused a tab.
    TabFocused { client_id: Option<u32>, tab_id: u64 },
    /// A tab changed position.
    TabMoved { tab_id: u64, position: usize },
    /// A pane was opened.
    PaneOpened { pane: ZellijPane },
    /// A pane was closed.
    PaneClosed { pane_id: String },
    /// The command of a pane exited and the pane stays open.
    PaneExited { pane_id: String },
    /// A client focused a pane.
    PaneFocused {
        client_id: Option<u32>,
        pane_id: String,
        tab_id: Option<u64>,
    },
    /// A pane got a new title.
    PaneRenamed { pane_id: String, title: String },
    /// A pane was floated or embedded.
    PaneFloatingChanged { pane_id: String, floating: bool },
    /// A pane entered or left fullscreen.
    PaneFullscreenChanged { pane_id: String, fullscreen: bool },
    /// A pane changed its working directory.
    PaneCwdChanged { pane_id: String, cwd: String },
    /// A pane runs a different command.
    PaneCommandChanged { pane_id: String, command: String },
    /// A client changed its input mode.
    ModeChanged {
        client_id: Option<u32>,
        mode: ZellijInputMode,
    },
    /// A client attached.
    ClientAttached { client_id: u32, is_web: bool },
    /// A client detached.
    ClientDetached { client_id: u32 },
    /// The session got a new name.
    SessionRenamed { name: String },
    /// The session is shutting down.
    SessionEnding,
    /// An event type this version does not model.
    Unknown { event: String },
}
