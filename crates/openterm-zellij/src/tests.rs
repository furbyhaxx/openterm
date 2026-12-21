use super::*;

#[test]
fn parses_list_sessions_plain() {
    let raw = "\
dev [Created 12m 4s ago] (current)
ops [Created 2h ago] (EXITED - attach to resurrect)
No active zellij sessions found.
";
    let sessions = parse_list_sessions(raw);
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].name, "dev");
    assert!(sessions[0].current);
    assert!(!sessions[0].exited);
    assert_eq!(sessions[0].created.as_deref(), Some("12m 4s ago"));
    assert_eq!(sessions[1].name, "ops");
    assert!(sessions[1].exited);
    assert!(!sessions[1].current);
}

#[test]
fn parses_tabs_and_events_into_state() {
    let mut state = ZellijState::default();
    let init = r#"{"event":"initial_state","data":{"session_name":"main","mode":"locked","tabs":[{"tab_id":1,"position":0,"name":"code","active":true},{"tab_id":2,"position":1,"name":"logs","active":false}],"panes":[{"id":"terminal_1","tab_id":1,"title":"fish","is_focused":true}]}}"#;
    state.apply_event(parse_event_line(init).unwrap().unwrap());
    assert_eq!(state.active_session.as_deref(), Some("main"));
    assert_eq!(state.mode, ZellijInputMode::Locked);
    assert_eq!(state.tabs.len(), 2);
    assert_eq!(state.active_tab().unwrap().name, "code");

    let focus = r#"{"event":"tab_focused","data":{"tab_id":2}}"#;
    state.apply_event(parse_event_line(focus).unwrap().unwrap());
    assert_eq!(state.active_tab().unwrap().tab_id, 2);

    let rename = r#"{"event":"tab_renamed","data":{"tab_id":2,"name":"deploy"}}"#;
    state.apply_event(parse_event_line(rename).unwrap().unwrap());
    assert_eq!(state.active_tab().unwrap().name, "deploy");
}

#[test]
fn quotes_untrusted_session_names() {
    assert_eq!(shell_quote("main"), "main");
    assert_eq!(shell_quote("a'b;id"), "'a'\\''b;id'");
    assert_eq!(
        ZellijAction::NewTab {
            name: Some("db ops".into())
        }
        .to_command("prod;rm"),
        "zellij --session 'prod;rm' action new-tab --name 'db ops'"
    );
}
