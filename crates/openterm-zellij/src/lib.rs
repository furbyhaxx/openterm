//! Zellij 0.46+ integration: CLI output parsers, the live session state reducer, shell command
//! builders and the probes that find out which session a PTY is attached to.

mod altscreen;
mod commands;
mod model;
mod parse;
mod probe;
mod state;

#[cfg(test)]
mod tests;

pub use altscreen::AltScreenScanner;
pub use commands::{
    attach_command, events_script, exec_script, hangup_client_script, list_panes_script, list_tabs_script, shell_quote,
    ZellijAction, DETECT_SCRIPT, LIST_SESSIONS_SCRIPT,
};
pub use model::{
    ZellijClient, ZellijError, ZellijEvent, ZellijInputMode, ZellijPane, ZellijSession, ZellijTab,
};
pub use parse::{
    parse_event_line, parse_list_panes, parse_list_sessions, parse_list_tabs, short_age,
};
pub use probe::{
    action_failure, parse_attach_probe, parse_sessions_probe, parse_version, session_from_args,
    AttachProbe, AttachedClient, ATTACH_PROBE_SCRIPT, SESSIONS_PROBE_SCRIPT,
};
pub use state::{ZellijEffect, ZellijState};
