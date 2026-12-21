use serde_json::Value;

use crate::model::{
    ZellijClient, ZellijError, ZellijEvent, ZellijInputMode, ZellijPane, ZellijSession, ZellijTab,
};

/// Parses `zellij list-sessions -n`: `name [Created 4days 9h 49m 41s ago] (EXITED - attach to resurrect)`.
///
/// The `(current)` marker is ignored: it reflects the environment of the process that ran the
/// command, which for an SSH exec channel is never the session of the interactive PTY.
pub fn parse_list_sessions(output: &str) -> Vec<ZellijSession> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("No active")
                && !line.starts_with("error")
                && !line.starts_with("Session ")
        })
        .filter_map(|line| {
            let (name, rest) = match line.find(" [Created ") {
                Some(at) => (&line[..at], &line[at..]),
                None => match line.split_once(char::is_whitespace) {
                    Some((name, rest)) => (name, rest),
                    None => (line, ""),
                },
            };
            if name.is_empty() {
                return None;
            }
            Some(ZellijSession {
                name: name.to_owned(),
                exited: rest.contains("EXITED"),
                created: extract_bracket_value(rest, "[Created "),
                clients: None,
            })
        })
        .collect()
}

fn extract_bracket_value(s: &str, prefix: &str) -> Option<String> {
    let start = s.find(prefix)? + prefix.len();
    let rest = &s[start..];
    let end = rest.find(']')?;
    let val = rest[..end].trim();
    (!val.is_empty()).then(|| val.to_owned())
}

/// Shortens Zellij's age text to its two largest units: `4days 9h 49m 41s ago` becomes `4d 9h`.
pub fn short_age(raw: &str) -> String {
    let units: Vec<String> = raw
        .split_whitespace()
        .filter(|t| *t != "ago")
        .take(2)
        .map(|t| {
            let split = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
            let (num, unit) = t.split_at(split);
            let unit = match unit {
                "days" | "day" | "d" => "d",
                "h" | "hours" | "hour" => "h",
                "m" | "min" | "mins" => "m",
                "s" | "sec" | "secs" => "s",
                other => other,
            };
            format!("{num}{unit}")
        })
        .collect();
    units.join(" ")
}

fn bool_of(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> bool {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_bool))
        .unwrap_or(false)
}

fn str_of<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| obj.get(*k).and_then(Value::as_str))
}

fn count_of(obj: &serde_json::Map<String, Value>, key: &str) -> usize {
    obj.get(key)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(0)
}

fn tab_from_value(v: &Value, fallback_pos: usize) -> Option<ZellijTab> {
    let obj = v.as_object()?;
    let counted = count_of(obj, "selectable_tiled_panes_count")
        + count_of(obj, "selectable_floating_panes_count");
    Some(ZellijTab {
        tab_id: obj
            .get("tab_id")
            .and_then(Value::as_u64)
            .unwrap_or(fallback_pos as u64),
        position: obj
            .get("position")
            .and_then(Value::as_u64)
            .map_or(fallback_pos, |p| p as usize),
        name: str_of(obj, &["name"]).unwrap_or("Tab").to_owned(),
        active: bool_of(obj, &["active"]),
        fullscreen: bool_of(obj, &["is_fullscreen_active"]),
        sync_input: bool_of(obj, &["is_sync_panes_active"]),
        floating_visible: bool_of(obj, &["are_floating_panes_visible"]),
        pane_count: counted,
    })
}

/// Pane ids are `terminal_<n>` strings in events; `list-panes` prints a bare number plus `is_plugin`.
fn pane_id_from_value(v: &Value, is_plugin: bool) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => {
            let kind = if is_plugin { "plugin" } else { "terminal" };
            Some(format!("{kind}_{n}"))
        }
        _ => None,
    }
}

fn command_of(obj: &serde_json::Map<String, Value>) -> Option<String> {
    ["pane_command", "terminal_command", "command"]
        .iter()
        .find_map(|k| match obj.get(*k)? {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Array(parts) => {
                let joined: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
                (!joined.is_empty()).then(|| joined.join(" "))
            }
            _ => None,
        })
}

fn pane_from_value(v: &Value) -> Option<ZellijPane> {
    let obj = v.as_object()?;
    let is_plugin = obj
        .get("is_plugin")
        .and_then(Value::as_bool)
        .or_else(|| {
            obj.get("pane_id")
                .and_then(Value::as_str)
                .map(|s| s.starts_with("plugin_"))
        })
        .unwrap_or(false);
    let id = obj
        .get("pane_id")
        .or_else(|| obj.get("id"))
        .and_then(|v| pane_id_from_value(v, is_plugin))?;
    Some(ZellijPane {
        id,
        tab_id: obj.get("tab_id").and_then(Value::as_u64),
        title: str_of(obj, &["title"]).unwrap_or("").to_owned(),
        command: command_of(obj),
        cwd: str_of(obj, &["pane_cwd", "cwd"])
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        focused: bool_of(obj, &["is_focused"]),
        floating: bool_of(obj, &["is_floating"]),
        fullscreen: bool_of(obj, &["is_fullscreen"]),
        exited: bool_of(obj, &["exited"]),
        is_plugin,
        selectable: obj
            .get("is_selectable")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        suppressed: bool_of(obj, &["is_suppressed"]),
    })
}

fn client_from_value(v: &Value) -> Option<ZellijClient> {
    let obj = v.as_object()?;
    Some(ZellijClient {
        client_id: u32::try_from(obj.get("client_id").and_then(Value::as_u64)?).ok()?,
        is_web: bool_of(obj, &["is_web_client"]),
        tab_id: obj.get("tab_id").and_then(Value::as_u64),
        pane_id: obj
            .get("pane_id")
            .and_then(|v| pane_id_from_value(v, false)),
        mode: str_of(obj, &["mode"])
            .map(ZellijInputMode::from_name)
            .unwrap_or_default(),
    })
}

fn json_array(output: &str, wrapper: &str) -> Result<Vec<Value>, ZellijError> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    match serde_json::from_str::<Value>(trimmed)? {
        Value::Array(items) => Ok(items),
        Value::Object(mut map) => match map.remove(wrapper) {
            Some(Value::Array(items)) => Ok(items),
            _ => Err(ZellijError::Format(format!("missing {wrapper} array"))),
        },
        _ => Err(ZellijError::Format("expected JSON array or object".into())),
    }
}

/// Parses `zellij action list-tabs --all --json`.
pub fn parse_list_tabs(output: &str) -> Result<Vec<ZellijTab>, ZellijError> {
    Ok(json_array(output, "tabs")?
        .iter()
        .enumerate()
        .filter_map(|(i, v)| tab_from_value(v, i))
        .collect())
}

/// Parses `zellij action list-panes --all --json`.
pub fn parse_list_panes(output: &str) -> Result<Vec<ZellijPane>, ZellijError> {
    Ok(json_array(output, "panes")?
        .iter()
        .filter_map(pane_from_value)
        .collect())
}

fn client_id_of(data: &Value) -> Option<u32> {
    data.get("client_id")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

/// Parses one JSONL line of `zellij events`; blank and non-JSON lines give `None`.
pub fn parse_event_line(line: &str) -> Result<Option<ZellijEvent>, ZellijError> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') {
        return Ok(None);
    }
    let data: Value = serde_json::from_str(trimmed)?;
    let event = data.get("event").and_then(Value::as_str).unwrap_or("");
    let pane_id = || {
        data.get("pane_id")
            .and_then(|v| pane_id_from_value(v, false))
    };
    let tab_id = || data.get("tab_id").and_then(Value::as_u64);
    let flag = |key: &str| data.get(key).and_then(Value::as_bool).unwrap_or(false);

    let parsed = match event {
        "initial_state" => ZellijEvent::InitialState {
            session: data
                .get("session_name")
                .and_then(Value::as_str)
                .map(str::to_owned),
            tabs: data
                .get("tabs")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .enumerate()
                        .filter_map(|(i, v)| tab_from_value(v, i))
                        .collect()
                })
                .unwrap_or_default(),
            panes: data
                .get("panes")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(pane_from_value).collect())
                .unwrap_or_default(),
            clients: data
                .get("clients")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(client_from_value).collect())
                .unwrap_or_default(),
        },
        "tab_created" => match data.get("tab").and_then(|t| tab_from_value(t, 0)) {
            Some(tab) => ZellijEvent::TabCreated { tab },
            None => return Ok(None),
        },
        "tab_closed" => match tab_id() {
            Some(tab_id) => ZellijEvent::TabClosed { tab_id },
            None => return Ok(None),
        },
        "tab_renamed" => match tab_id() {
            Some(tab_id) => ZellijEvent::TabRenamed {
                tab_id,
                name: data
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            },
            None => return Ok(None),
        },
        "tab_focused" => match tab_id() {
            Some(tab_id) => ZellijEvent::TabFocused {
                client_id: client_id_of(&data),
                tab_id,
            },
            None => return Ok(None),
        },
        "tab_moved" => match tab_id() {
            Some(tab_id) => ZellijEvent::TabMoved {
                tab_id,
                position: data
                    .get("position")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as usize,
            },
            None => return Ok(None),
        },
        "pane_opened" => match data.get("pane").and_then(pane_from_value) {
            Some(pane) => ZellijEvent::PaneOpened { pane },
            None => return Ok(None),
        },
        "pane_closed" => match pane_id() {
            Some(pane_id) => ZellijEvent::PaneClosed { pane_id },
            None => return Ok(None),
        },
        "pane_exited" => match pane_id() {
            Some(pane_id) => ZellijEvent::PaneExited { pane_id },
            None => return Ok(None),
        },
        "pane_focused" => match pane_id() {
            Some(pane_id) => ZellijEvent::PaneFocused {
                client_id: client_id_of(&data),
                pane_id,
                tab_id: tab_id(),
            },
            None => return Ok(None),
        },
        "pane_renamed" => match pane_id() {
            Some(pane_id) => ZellijEvent::PaneRenamed {
                pane_id,
                title: data
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            },
            None => return Ok(None),
        },
        "pane_floating_changed" => match pane_id() {
            Some(pane_id) => ZellijEvent::PaneFloatingChanged {
                pane_id,
                floating: flag("is_floating"),
            },
            None => return Ok(None),
        },
        "pane_fullscreen_changed" => match pane_id() {
            Some(pane_id) => ZellijEvent::PaneFullscreenChanged {
                pane_id,
                fullscreen: flag("is_fullscreen"),
            },
            None => return Ok(None),
        },
        "pane_cwd_changed" => match pane_id() {
            Some(pane_id) => ZellijEvent::PaneCwdChanged {
                pane_id,
                cwd: data
                    .get("cwd")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            },
            None => return Ok(None),
        },
        "pane_command_changed" => match (pane_id(), data.as_object().and_then(command_of)) {
            (Some(pane_id), Some(command)) => ZellijEvent::PaneCommandChanged { pane_id, command },
            _ => return Ok(None),
        },
        "mode_changed" => ZellijEvent::ModeChanged {
            client_id: client_id_of(&data),
            mode: data
                .get("mode")
                .and_then(Value::as_str)
                .map(ZellijInputMode::from_name)
                .unwrap_or_default(),
        },
        "client_attached" => match client_id_of(&data) {
            Some(client_id) => ZellijEvent::ClientAttached {
                client_id,
                is_web: flag("is_web_client"),
            },
            None => return Ok(None),
        },
        "client_detached" => match client_id_of(&data) {
            Some(client_id) => ZellijEvent::ClientDetached { client_id },
            None => return Ok(None),
        },
        "session_renamed" => ZellijEvent::SessionRenamed {
            name: data
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        },
        "session_ending" => ZellijEvent::SessionEnding,
        other => ZellijEvent::Unknown {
            event: other.to_owned(),
        },
    };
    Ok(Some(parsed))
}
