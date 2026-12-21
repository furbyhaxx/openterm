/// POSIX-safe single-quoting for remote SSH shell commands.
pub fn shell_quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b':'))
    {
        return arg.to_owned();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('\'');
    for ch in arg.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Wraps a POSIX script for an SSH exec channel.
///
/// sshd hands exec commands to the user's login shell, which may not be POSIX (fish), and runs
/// it without the interactive `PATH`, so `zellij` installed in `~/.local/bin` would not be found.
pub fn exec_script(script: &str) -> String {
    let path = "PATH=\"$HOME/.local/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH\"; export PATH";
    format!("sh -c {}", shell_quote(&format!("{path}; {script}")))
}

/// Script that makes the `zellij` client with process id `pid` exit and waits until it has.
///
/// The client treats SIGHUP like a detach, so only this PTY's client leaves the session; `zellij
/// action detach` goes to whichever client was active last, and to none when this one never
/// received input.
pub fn hangup_client_script(pid: u32) -> String {
    format!(
        "kill -HUP {pid} 2>/dev/null; i=0; while kill -0 {pid} 2>/dev/null && [ $i -lt 40 ]; do sleep 0.1; i=$((i+1)); done"
    )
}

/// Script that prints `zellij 0.46.1` when Zellij is installed.
pub const DETECT_SCRIPT: &str = "command -v zellij >/dev/null 2>&1 && zellij --version";

/// Line to type into the PTY to attach to `session`, creating it when `create` is set.
pub fn attach_command(session: &str, create: bool) -> String {
    let q = shell_quote(session);
    if create {
        format!("zellij attach --create {q}")
    } else {
        format!("zellij attach {q}")
    }
}

/// Script that streams the session's JSONL events until the session ends.
pub fn events_script(session: &str) -> String {
    format!("zellij --session {} events", shell_quote(session))
}

/// Script that prints the session's tabs as JSON.
pub fn list_tabs_script(session: &str) -> String {
    format!(
        "zellij --session {} action list-tabs --all --json",
        shell_quote(session)
    )
}

/// Script that prints the session's panes as JSON.
pub fn list_panes_script(session: &str) -> String {
    format!(
        "zellij --session {} action list-panes --all --json",
        shell_quote(session)
    )
}

/// Script that prints the sessions as `zellij list-sessions` shows them, without colors.
pub const LIST_SESSIONS_SCRIPT: &str = "zellij list-sessions -n 2>/dev/null";

/// An action sent to a session through `zellij --session <name> action ...`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZellijAction {
    /// Open a tab, optionally named.
    NewTab { name: Option<String> },
    /// Close the active tab.
    CloseTab,
    /// Close one tab.
    CloseTabById(u64),
    /// Focus one tab.
    GoToTabById(u64),
    /// Focus the next tab.
    NextTab,
    /// Focus the previous tab.
    PrevTab,
    /// Rename one tab.
    RenameTabById { id: u64, name: String },
    /// Move the active tab one position.
    MoveTab { right: bool },
    /// Split the focused pane to the right.
    NewPaneRight,
    /// Split the focused pane downwards.
    NewPaneDown,
    /// Open a floating pane.
    NewFloatingPane,
    /// Close the focused pane.
    ClosePane,
    /// Focus the next pane.
    FocusNextPane,
    /// Focus the previous pane.
    FocusPrevPane,
    /// Focus one pane by id (`terminal_3`).
    FocusPaneId(String),
    /// Zoom the focused pane.
    ToggleFullscreen,
    /// Show or hide the floating panes, opening one when there is none.
    ToggleFloatingPanes,
    /// Float the focused pane or embed it again.
    ToggleEmbedOrFloating,
    /// Mirror typed input to every pane of the active tab.
    ToggleSyncTab,
    /// Grow or shrink the focused pane at one border.
    Resize { grow: bool, direction: &'static str },
    /// Scroll the focused pane up a line block.
    ScrollUp,
    /// Scroll the focused pane down a line block.
    ScrollDown,
    /// Scroll the focused pane up a page.
    PageScrollUp,
    /// Scroll the focused pane down a page.
    PageScrollDown,
    /// Scroll the focused pane to the bottom.
    ScrollToBottom,
    /// Detach the last active client.
    Detach,
    /// Move the last active client to another session.
    SwitchSession(String),
    /// Rename the session the action is sent to.
    RenameSession(String),
    /// Kill a session (not an `action`).
    KillSession(String),
    /// Delete a dead session (not an `action`).
    DeleteSession(String),
}

impl ZellijAction {
    /// The shell script for this action against `session`.
    pub fn to_command(&self, session: &str) -> String {
        self.to_command_targeting(session, None)
    }

    /// Like [`ZellijAction::to_command`], pinning pane actions to `pane` instead of whatever the
    /// last active client has focused.
    pub fn to_command_targeting(&self, session: &str, pane: Option<&str>) -> String {
        let prefix = format!("zellij --session {} action", shell_quote(session));
        let pane_flag = pane
            .map(|id| format!(" --pane-id {}", shell_quote(id)))
            .unwrap_or_default();
        match self {
            Self::NewTab { name: Some(n) } => format!("{prefix} new-tab --name {}", shell_quote(n)),
            Self::NewTab { name: None } => format!("{prefix} new-tab"),
            Self::CloseTab => format!("{prefix} close-tab"),
            Self::CloseTabById(id) => format!("{prefix} close-tab-by-id {id}"),
            Self::GoToTabById(id) => format!("{prefix} go-to-tab-by-id {id}"),
            Self::NextTab => format!("{prefix} go-to-next-tab"),
            Self::PrevTab => format!("{prefix} go-to-previous-tab"),
            Self::RenameTabById { id, name } => {
                format!("{prefix} rename-tab-by-id {id} {}", shell_quote(name))
            }
            Self::MoveTab { right } => {
                format!(
                    "{prefix} move-tab {}",
                    if *right { "right" } else { "left" }
                )
            }
            Self::NewPaneRight => format!("{prefix} new-pane --direction right"),
            Self::NewPaneDown => format!("{prefix} new-pane --direction down"),
            Self::NewFloatingPane => format!("{prefix} new-pane --floating"),
            Self::ClosePane => format!("{prefix} close-pane{pane_flag}"),
            Self::FocusNextPane => format!("{prefix} focus-next-pane"),
            Self::FocusPrevPane => format!("{prefix} focus-previous-pane"),
            Self::FocusPaneId(id) => format!("{prefix} focus-pane-id {}", shell_quote(id)),
            Self::ToggleFullscreen => format!("{prefix} toggle-fullscreen{pane_flag}"),
            Self::ToggleFloatingPanes => format!("{prefix} toggle-floating-panes"),
            Self::ToggleEmbedOrFloating => format!("{prefix} toggle-pane-embed-or-floating"),
            Self::ToggleSyncTab => format!("{prefix} toggle-active-sync-tab"),
            Self::Resize { grow, direction } => {
                let op = if *grow { "increase" } else { "decrease" };
                format!("{prefix} resize{pane_flag} {op} {direction}")
            }
            Self::ScrollUp => format!("{prefix} scroll-up"),
            Self::ScrollDown => format!("{prefix} scroll-down"),
            Self::PageScrollUp => format!("{prefix} page-scroll-up"),
            Self::PageScrollDown => format!("{prefix} page-scroll-down"),
            Self::ScrollToBottom => format!("{prefix} scroll-to-bottom"),
            Self::Detach => format!("{prefix} detach"),
            Self::SwitchSession(name) => format!("{prefix} switch-session {}", shell_quote(name)),
            Self::RenameSession(name) => format!("{prefix} rename-session {}", shell_quote(name)),
            Self::KillSession(name) => format!("zellij kill-session {}", shell_quote(name)),
            Self::DeleteSession(name) => {
                format!("zellij delete-session --force {}", shell_quote(name))
            }
        }
    }

    /// Whether the action targets the session by name instead of the attached one.
    pub fn names_own_session(&self) -> bool {
        matches!(self, Self::KillSession(_) | Self::DeleteSession(_))
    }

    /// Whether the action changes which sessions exist or where the PTY is attached.
    pub fn changes_sessions(&self) -> bool {
        matches!(
            self,
            Self::Detach
                | Self::SwitchSession(_)
                | Self::RenameSession(_)
                | Self::KillSession(_)
                | Self::DeleteSession(_)
        )
    }

    /// Short human label for error messages.
    pub fn describe(&self) -> &'static str {
        match self {
            Self::NewTab { .. } => "new tab",
            Self::CloseTab | Self::CloseTabById(_) => "close tab",
            Self::GoToTabById(_) | Self::NextTab | Self::PrevTab => "switch tab",
            Self::RenameTabById { .. } => "rename tab",
            Self::MoveTab { .. } => "move tab",
            Self::NewPaneRight | Self::NewPaneDown | Self::NewFloatingPane => "new pane",
            Self::ClosePane => "close pane",
            Self::FocusNextPane | Self::FocusPrevPane | Self::FocusPaneId(_) => "focus pane",
            Self::ToggleFullscreen => "fullscreen",
            Self::ToggleFloatingPanes | Self::ToggleEmbedOrFloating => "floating panes",
            Self::ToggleSyncTab => "sync input",
            Self::Resize { .. } => "resize pane",
            Self::ScrollUp
            | Self::ScrollDown
            | Self::PageScrollUp
            | Self::PageScrollDown
            | Self::ScrollToBottom => "scroll",
            Self::Detach => "detach",
            Self::SwitchSession(_) => "switch session",
            Self::RenameSession(_) => "rename session",
            Self::KillSession(_) => "kill session",
            Self::DeleteSession(_) => "delete session",
        }
    }
}
