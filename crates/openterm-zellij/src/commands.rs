use crate::protocol::ZellijInputMode;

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

pub fn detect_command() -> &'static str {
    "command -v zellij >/dev/null 2>&1 && zellij --version"
}

pub fn list_sessions_command() -> &'static str {
    "zellij list-sessions -n 2>/dev/null"
}

pub fn attach_command(session: &str, create: bool) -> String {
    let q = shell_quote(session);
    if create {
        format!("zellij attach --create {q}")
    } else {
        format!("zellij attach {q}")
    }
}

pub fn events_command(session: &str) -> String {
    format!("zellij --session {} events", shell_quote(session))
}

pub fn list_tabs_command(session: &str) -> String {
    format!(
        "zellij --session {} action list-tabs --all --json",
        shell_quote(session)
    )
}

pub fn list_panes_command(session: &str) -> String {
    format!(
        "zellij --session {} action list-panes --all --json",
        shell_quote(session)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZellijAction {
    NewTab { name: Option<String> },
    CloseTab,
    CloseTabById(u64),
    GoToTabById(u64),
    NextTab,
    PrevTab,
    RenameTab(String),
    NewPaneRight,
    NewPaneDown,
    ClosePane,
    FocusNextPane,
    FocusPrevPane,
    FocusPaneId(String),
    ToggleFullscreen,
    ToggleFloatingPanes,
    ToggleSyncTab,
    SwitchMode(ZellijInputMode),
    Detach,
    Resize { grow: bool, direction: &'static str },
    ScrollUp,
    ScrollDown,
    PageScrollUp,
    PageScrollDown,
    KillSession(String),
    SwitchSession(String),
}

impl ZellijAction {
    pub fn to_command(&self, session: &str) -> String {
        let prefix = format!("zellij --session {} action", shell_quote(session));
        match self {
            Self::NewTab { name: Some(n) } => format!("{prefix} new-tab --name {}", shell_quote(n)),
            Self::NewTab { name: None } => format!("{prefix} new-tab"),
            Self::CloseTab => format!("{prefix} close-tab"),
            Self::CloseTabById(id) => format!("{prefix} close-tab-by-id {id}"),
            Self::GoToTabById(id) => format!("{prefix} go-to-tab-by-id {id}"),
            Self::NextTab => format!("{prefix} go-to-next-tab"),
            Self::PrevTab => format!("{prefix} go-to-previous-tab"),
            Self::RenameTab(name) => format!("{prefix} rename-tab {}", shell_quote(name)),
            Self::NewPaneRight => format!("{prefix} new-pane --direction right"),
            Self::NewPaneDown => format!("{prefix} new-pane --direction down"),
            Self::ClosePane => format!("{prefix} close-pane"),
            Self::FocusNextPane => format!("{prefix} focus-next-pane"),
            Self::FocusPrevPane => format!("{prefix} focus-previous-pane"),
            Self::FocusPaneId(id) => format!("{prefix} focus-pane-id {}", shell_quote(id)),
            Self::ToggleFullscreen => format!("{prefix} toggle-fullscreen"),
            Self::ToggleFloatingPanes => format!("{prefix} toggle-floating-panes"),
            Self::ToggleSyncTab => format!("{prefix} toggle-active-sync-tab"),
            Self::SwitchMode(mode) => format!("{prefix} switch-mode {}", mode.cli_name()),
            Self::Detach => format!("{prefix} detach"),
            Self::Resize { grow, direction } => {
                let op = if *grow { "increase" } else { "decrease" };
                format!("{prefix} resize {op} {direction}")
            }
            Self::ScrollUp => format!("{prefix} scroll-up"),
            Self::ScrollDown => format!("{prefix} scroll-down"),
            Self::PageScrollUp => format!("{prefix} page-scroll-up"),
            Self::PageScrollDown => format!("{prefix} page-scroll-down"),
            Self::KillSession(name) => format!("zellij kill-session {}", shell_quote(name)),
            Self::SwitchSession(name) => format!("{prefix} switch-session {}", shell_quote(name)),
        }
    }
}
