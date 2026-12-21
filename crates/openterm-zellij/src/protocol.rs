use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ZellijError {
    #[error("failed to parse zellij JSON payload: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unexpected zellij payload: {0}")]
    Format(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZellijSession {
    pub name: String,
    pub exited: bool,
    pub current: bool,
    pub created: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZellijTab {
    pub tab_id: u64,
    pub position: usize,
    pub name: String,
    pub active: bool,
    pub fullscreen: bool,
    pub sync_input: bool,
    pub floating_visible: bool,
    pub pane_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZellijPane {
    pub id: String,
    pub tab_id: Option<u64>,
    pub title: String,
    pub command: Option<String>,
    pub cwd: Option<String>,
    pub focused: bool,
    pub floating: bool,
    pub fullscreen: bool,
    pub exited: bool,
    pub is_plugin: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZellijInputMode {
    #[default]
    Normal,
    Locked,
    Pane,
    Tab,
    Resize,
    Move,
    Search,
    EnterSearch,
    RenameTab,
    RenamePane,
    Session,
    Scroll,
    Tmux,
    Prompt,
}

impl ZellijInputMode {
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

    pub fn cli_name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Locked => "locked",
            Self::Pane => "pane",
            Self::Tab => "tab",
            Self::Resize => "resize",
            Self::Move => "move",
            Self::Search | Self::EnterSearch => "search",
            Self::Session => "session",
            Self::Scroll => "scroll",
            Self::RenameTab => "renametab",
            Self::RenamePane => "renamepane",
            Self::Tmux => "tmux",
            Self::Prompt => "prompt",
        }
    }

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZellijEvent {
    InitialState {
        session: Option<String>,
        tabs: Vec<ZellijTab>,
        panes: Vec<ZellijPane>,
        mode: ZellijInputMode,
    },
    TabCreated {
        tab: ZellijTab,
    },
    TabClosed {
        tab_id: u64,
    },
    TabRenamed {
        tab_id: u64,
        name: String,
    },
    TabFocused {
        tab_id: u64,
    },
    TabMoved {
        tab_id: u64,
        position: usize,
    },
    PaneOpened {
        pane: ZellijPane,
    },
    PaneClosed {
        pane_id: String,
    },
    PaneFocused {
        pane_id: String,
        tab_id: Option<u64>,
    },
    PaneRenamed {
        pane_id: String,
        title: String,
    },
    PaneFloatingChanged {
        pane_id: String,
        floating: bool,
    },
    PaneFullscreenChanged {
        pane_id: String,
        fullscreen: bool,
    },
    PaneCwdChanged {
        pane_id: String,
        cwd: String,
    },
    PaneCommandChanged {
        pane_id: String,
        command: String,
    },
    ModeChanged {
        mode: ZellijInputMode,
    },
    SessionRenamed {
        name: String,
    },
    SessionEnding,
    Unknown {
        event: String,
    },
}

/// Parses output from `zellij list-sessions -n` (no ANSI colors).
pub fn parse_list_sessions(output: &str) -> Vec<ZellijSession> {
    let mut sessions = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("No active")
            || trimmed.starts_with("error:")
        {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let Some(name) = parts.next() else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let rest = parts.next().unwrap_or("");
        let exited = rest.contains("EXITED");
        let current = rest.contains("(current)");
        let created = extract_bracket_value(rest, "[Created ");
        sessions.push(ZellijSession {
            name: name.to_owned(),
            exited,
            current,
            created,
        });
    }
    sessions
}

fn extract_bracket_value(s: &str, prefix: &str) -> Option<String> {
    let start = s.find(prefix)? + prefix.len();
    let rest = &s[start..];
    let end = rest.find(']')?;
    let val = rest[..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_owned())
    }
}

fn tab_from_value(v: &Value, fallback_pos: usize) -> Option<ZellijTab> {
    let obj = v.as_object()?;
    let tab_id = obj
        .get("tab_id")
        .or_else(|| obj.get("id"))
        .and_then(Value::as_u64)
        .unwrap_or(fallback_pos as u64);
    let position = obj
        .get("position")
        .and_then(Value::as_u64)
        .map(|p| p as usize)
        .unwrap_or(fallback_pos);
    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Tab")
        .to_owned();
    let active = obj
        .get("active")
        .or_else(|| obj.get("is_active"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let fullscreen = obj
        .get("is_fullscreen_active")
        .or_else(|| obj.get("fullscreen"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let sync_input = obj
        .get("is_sync_panes_active")
        .or_else(|| obj.get("sync"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let floating_visible = obj
        .get("are_floating_panes_visible")
        .or_else(|| obj.get("floating_visible"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let pane_count = obj
        .get("pane_count")
        .or_else(|| obj.get("panes_count"))
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(0);
    Some(ZellijTab {
        tab_id,
        position,
        name,
        active,
        fullscreen,
        sync_input,
        floating_visible,
        pane_count,
    })
}

fn pane_id_from_value(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        return Some(s.to_owned());
    }
    if let Some(n) = v.as_u64() {
        return Some(format!("terminal_{n}"));
    }
    None
}

fn pane_from_value(v: &Value) -> Option<ZellijPane> {
    let obj = v.as_object()?;
    let id = obj
        .get("id")
        .or_else(|| obj.get("pane_id"))
        .and_then(pane_id_from_value)?;
    let tab_id = obj.get("tab_id").and_then(Value::as_u64);
    let title = obj
        .get("title")
        .or_else(|| obj.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let command = obj
        .get("terminal_command")
        .or_else(|| obj.get("command"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let cwd = obj
        .get("cwd")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let focused = obj
        .get("is_focused")
        .or_else(|| obj.get("focused"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let floating = obj
        .get("is_floating")
        .or_else(|| obj.get("floating"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let fullscreen = obj
        .get("is_fullscreen")
        .or_else(|| obj.get("fullscreen"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let exited = obj
        .get("exited")
        .or_else(|| obj.get("is_exited"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let is_plugin = obj
        .get("is_plugin")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| id.starts_with("plugin_"));
    Some(ZellijPane {
        id,
        tab_id,
        title,
        command,
        cwd,
        focused,
        floating,
        fullscreen,
        exited,
        is_plugin,
    })
}

/// Parses output from `zellij action list-tabs --all --json`.
pub fn parse_list_tabs(output: &str) -> Result<Vec<ZellijTab>, ZellijError> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let val: Value = serde_json::from_str(trimmed)?;
    let arr = match val {
        Value::Array(items) => items,
        Value::Object(mut map) => match map.remove("tabs") {
            Some(Value::Array(items)) => items,
            _ => return Err(ZellijError::Format("missing tabs array".into())),
        },
        _ => return Err(ZellijError::Format("expected JSON array or object".into())),
    };
    Ok(arr
        .iter()
        .enumerate()
        .filter_map(|(i, v)| tab_from_value(v, i))
        .collect())
}

/// Parses output from `zellij action list-panes --all --json`.
pub fn parse_list_panes(output: &str) -> Result<Vec<ZellijPane>, ZellijError> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let val: Value = serde_json::from_str(trimmed)?;
    let arr = match val {
        Value::Array(items) => items,
        Value::Object(mut map) => match map.remove("panes") {
            Some(Value::Array(items)) => items,
            _ => return Err(ZellijError::Format("missing panes array".into())),
        },
        _ => return Err(ZellijError::Format("expected JSON array or object".into())),
    };
    Ok(arr.iter().filter_map(pane_from_value).collect())
}

/// Parses a single JSONL line from `zellij events`.
pub fn parse_event_line(line: &str) -> Result<Option<ZellijEvent>, ZellijError> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return Ok(None);
    }
    let val: Value = serde_json::from_str(trimmed)?;
    let event = val
        .get("event")
        .or_else(|| val.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let data = val.get("data").unwrap_or(&val);

    let parsed = match event {
        "initial_state" => {
            let session = data
                .get("session_name")
                .or_else(|| data.get("session"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            let tabs = data
                .get("tabs")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .enumerate()
                        .filter_map(|(i, v)| tab_from_value(v, i))
                        .collect()
                })
                .unwrap_or_default();
            let panes = data
                .get("panes")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(pane_from_value).collect())
                .unwrap_or_default();
            let mode = data
                .get("mode")
                .or_else(|| data.get("input_mode"))
                .and_then(Value::as_str)
                .map(ZellijInputMode::from_name)
                .unwrap_or_default();
            ZellijEvent::InitialState {
                session,
                tabs,
                panes,
                mode,
            }
        }
        "tab_created" => {
            if let Some(tab) = tab_from_value(data.get("tab").unwrap_or(data), 0) {
                ZellijEvent::TabCreated { tab }
            } else {
                return Ok(None);
            }
        }
        "tab_closed" => {
            let Some(tab_id) = data.get("tab_id").and_then(Value::as_u64) else {
                return Ok(None);
            };
            ZellijEvent::TabClosed { tab_id }
        }
        "tab_renamed" => {
            let Some(tab_id) = data.get("tab_id").and_then(Value::as_u64) else {
                return Ok(None);
            };
            let name = data
                .get("name")
                .or_else(|| data.get("new_name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            ZellijEvent::TabRenamed { tab_id, name }
        }
        "tab_focused" => {
            let Some(tab_id) = data.get("tab_id").and_then(Value::as_u64) else {
                return Ok(None);
            };
            ZellijEvent::TabFocused { tab_id }
        }
        "tab_moved" => {
            let Some(tab_id) = data.get("tab_id").and_then(Value::as_u64) else {
                return Ok(None);
            };
            let position = data
                .get("position")
                .or_else(|| data.get("new_position"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            ZellijEvent::TabMoved { tab_id, position }
        }
        "pane_opened" => {
            if let Some(pane) = pane_from_value(data.get("pane").unwrap_or(data)) {
                ZellijEvent::PaneOpened { pane }
            } else {
                return Ok(None);
            }
        }
        "pane_closed" | "pane_exited" => {
            let Some(pane_id) = data.get("pane_id").and_then(pane_id_from_value) else {
                return Ok(None);
            };
            ZellijEvent::PaneClosed { pane_id }
        }
        "pane_focused" => {
            let Some(pane_id) = data.get("pane_id").and_then(pane_id_from_value) else {
                return Ok(None);
            };
            let tab_id = data.get("tab_id").and_then(Value::as_u64);
            ZellijEvent::PaneFocused { pane_id, tab_id }
        }
        "pane_renamed" => {
            let Some(pane_id) = data.get("pane_id").and_then(pane_id_from_value) else {
                return Ok(None);
            };
            let title = data
                .get("title")
                .or_else(|| data.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            ZellijEvent::PaneRenamed { pane_id, title }
        }
        "pane_floating_changed" => {
            let Some(pane_id) = data.get("pane_id").and_then(pane_id_from_value) else {
                return Ok(None);
            };
            let floating = data
                .get("is_floating")
                .or_else(|| data.get("floating"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            ZellijEvent::PaneFloatingChanged { pane_id, floating }
        }
        "pane_fullscreen_changed" => {
            let Some(pane_id) = data.get("pane_id").and_then(pane_id_from_value) else {
                return Ok(None);
            };
            let fullscreen = data
                .get("is_fullscreen")
                .or_else(|| data.get("fullscreen"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            ZellijEvent::PaneFullscreenChanged {
                pane_id,
                fullscreen,
            }
        }
        "pane_cwd_changed" => {
            let Some(pane_id) = data.get("pane_id").and_then(pane_id_from_value) else {
                return Ok(None);
            };
            let cwd = data
                .get("cwd")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            ZellijEvent::PaneCwdChanged { pane_id, cwd }
        }
        "pane_command_changed" => {
            let Some(pane_id) = data.get("pane_id").and_then(pane_id_from_value) else {
                return Ok(None);
            };
            let command = data
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            ZellijEvent::PaneCommandChanged { pane_id, command }
        }
        "mode_changed" => {
            let mode = data
                .get("mode")
                .or_else(|| data.get("new_mode"))
                .and_then(Value::as_str)
                .map(ZellijInputMode::from_name)
                .unwrap_or_default();
            ZellijEvent::ModeChanged { mode }
        }
        "session_renamed" => {
            let name = data
                .get("name")
                .or_else(|| data.get("new_name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            ZellijEvent::SessionRenamed { name }
        }
        "session_ending" => ZellijEvent::SessionEnding,
        other => ZellijEvent::Unknown {
            event: other.to_owned(),
        },
    };
    Ok(Some(parsed))
}
