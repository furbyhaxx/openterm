//! Tests over output recorded from a real Zellij 0.46.1 server (`tests/fixtures/`).

use crate::*;

const LIST_TABS: &str = include_str!("../tests/fixtures/list-tabs-0.46.1.json");
const LIST_PANES: &str = include_str!("../tests/fixtures/list-panes-0.46.1.json");
const LIST_SESSIONS: &str = include_str!("../tests/fixtures/list-sessions-0.46.1.txt");
const EVENTS: &str = include_str!("../tests/fixtures/events-0.46.1.jsonl");
const EVENTS_CLIENTS: &str = include_str!("../tests/fixtures/events-clients-0.46.1.jsonl");
const EVENTS_TWO_CLIENTS: &str =
    include_str!("../tests/fixtures/events-client-switch-0.46.1.jsonl");

fn replay(state: &mut ZellijState, jsonl: &str) -> Vec<ZellijEffect> {
    jsonl
        .lines()
        .filter_map(|line| parse_event_line(line).expect("recorded line parses"))
        .map(|event| state.apply_event(event))
        .collect()
}

#[test]
fn list_tabs_reads_tab_ids_names_and_pane_counts() {
    let tabs = parse_list_tabs(LIST_TABS).unwrap();
    let summary: Vec<_> = tabs
        .iter()
        .map(|t| {
            (
                t.tab_id,
                t.name.as_str(),
                t.active,
                t.pane_count,
                t.floating_visible,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [(0, "Tab #1", false, 2, true), (1, "Tab #2", true, 1, false)]
    );
}

#[test]
fn list_panes_tells_plugin_and_terminal_panes_with_equal_numbers_apart() {
    let panes = parse_list_panes(LIST_PANES).unwrap();
    let ids: Vec<_> = panes.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "plugin_0",
            "plugin_2",
            "plugin_3",
            "plugin_4",
            "terminal_0",
            "plugin_7",
            "plugin_8",
            "terminal_4"
        ]
    );
    let user: Vec<_> = panes
        .iter()
        .filter(|p| p.is_user_pane())
        .map(|p| p.id.as_str())
        .collect();
    assert_eq!(user, ["plugin_4", "terminal_0", "terminal_4"]);

    let shell = panes.iter().find(|p| p.id == "terminal_0").unwrap();
    assert_eq!(shell.command.as_deref(), Some("/bin/sh"));
    assert_eq!(shell.cwd.as_deref(), Some("/home/user/project"));
    assert_eq!(shell.display_title(), "sh");
    assert!(shell.focused && !shell.floating);

    let about = panes.iter().find(|p| p.id == "plugin_4").unwrap();
    assert!(about.is_plugin && about.floating);
    assert_eq!(about.display_title(), "About Zellij");
}

#[test]
fn list_sessions_ignores_the_current_marker_and_reads_ages() {
    let sessions = parse_list_sessions(LIST_SESSIONS);
    let names: Vec<_> = sessions.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["main", "build", "dev"]);
    assert_eq!(sessions[0].created.as_deref(), Some("4days 9h 53m 30s ago"));
    assert_eq!(short_age("4days 9h 53m 30s ago"), "4d 9h");
    assert_eq!(short_age("8m 13s ago"), "8m 13s");
    assert_eq!(short_age("1s ago"), "1s");
    assert!(sessions.iter().all(|s| !s.exited && s.clients.is_none()));
}

#[test]
fn list_sessions_flags_exited_sessions_and_skips_error_text() {
    let raw = "work [Created 2h 3m 1s ago] (EXITED - attach to resurrect)\n\
               Session 'nope' not found. The following sessions are active:\n\
               No active zellij sessions found.\n";
    let sessions = parse_list_sessions(raw);
    assert_eq!(sessions.len(), 1);
    assert!(sessions[0].exited);
    assert_eq!(sessions[0].name, "work");
}

#[test]
fn replaying_a_recorded_stream_ends_on_the_focused_tab_and_pane() {
    let mut state = ZellijState::default();
    replay(&mut state, EVENTS);
    assert_eq!(state.active_session.as_deref(), Some("dev"));
    assert!(state.events_connected);

    let tabs: Vec<_> = state
        .tabs
        .iter()
        .map(|t| (t.tab_id, t.name.as_str(), t.active, t.pane_count))
        .collect();
    assert_eq!(tabs, [(0, "Tab #1", false, 2), (1, "Tab #2", true, 1)]);
    assert_eq!(
        state.focused_pane().map(|p| p.id.as_str()),
        Some("terminal_4")
    );
    assert_eq!(state.mode, ZellijInputMode::Locked);
    let in_tab: Vec<_> = state.panes_in_tab(1).iter().map(|p| p.id.clone()).collect();
    assert_eq!(in_tab, ["terminal_4"]);
}

#[test]
fn replaying_pane_lifecycle_tracks_closed_and_renamed_panes() {
    let mut state = ZellijState::default();
    replay(&mut state, EVENTS_CLIENTS);
    let tabs: Vec<_> = state
        .tabs
        .iter()
        .map(|t| (t.tab_id, t.name.as_str()))
        .collect();
    assert_eq!(
        tabs,
        [(0, "Tab #1"), (2, "three")],
        "tab_moved reorders, tab_closed removes"
    );
    assert!(
        state.panes.iter().all(|p| p.tab_id != Some(1)),
        "panes of a closed tab are gone"
    );
    assert_eq!(
        state.clients.len(),
        2,
        "the placeholder client 1 and the attached client 3"
    );
    assert_eq!(state.mode, ZellijInputMode::Locked);
}

#[test]
fn a_single_client_in_the_snapshot_is_this_ptys_client() {
    let mut state = ZellijState::default();
    state.confirm_attached("dev");
    let line = r#"{"event":"initial_state","session_name":"dev","tabs":[{"tab_id":0,"position":0,"name":"Tab #1"}],"panes":[],"clients":[{"client_id":4,"is_web_client":false,"tab_id":0,"pane_id":"terminal_0","mode":"normal"}]}"#;
    state.apply_event(parse_event_line(line).unwrap().unwrap());
    assert_eq!(state.own_client, Some(4));
    assert_eq!(state.active_tab().map(|t| t.tab_id), Some(0));
}

#[test]
fn a_client_that_attaches_after_our_attach_is_ours_and_pins_the_view() {
    let mut state = ZellijState::default();
    state.begin_attach("dev");
    assert_eq!(state.pending_session.as_deref(), Some("dev"));
    assert!(
        state.active_session.is_none(),
        "unconfirmed attach is not shown as attached"
    );

    let snapshot = r#"{"event":"initial_state","session_name":"dev","tabs":[{"tab_id":0,"position":0,"name":"A"},{"tab_id":1,"position":1,"name":"B"}],"panes":[],"clients":[{"client_id":1,"is_web_client":false,"tab_id":0,"pane_id":null,"mode":"normal"}]}"#;
    state.apply_event(parse_event_line(snapshot).unwrap().unwrap());
    assert_eq!(state.active_session.as_deref(), Some("dev"));
    assert_eq!(state.own_client, None, "another device may hold client 1");

    let effect = state.apply_event(ZellijEvent::ClientAttached {
        client_id: 9,
        is_web: false,
    });
    assert_eq!(effect, ZellijEffect::Reprobe);
    assert_eq!(state.own_client, Some(9));

    state.apply_event(ZellijEvent::TabFocused {
        client_id: Some(9),
        tab_id: 1,
    });
    state.apply_event(ZellijEvent::TabFocused {
        client_id: Some(1),
        tab_id: 0,
    });
    assert_eq!(
        state.active_tab().map(|t| t.tab_id),
        Some(1),
        "other clients' focus is ignored"
    );

    assert_eq!(
        state.apply_event(ZellijEvent::ClientDetached { client_id: 9 }),
        ZellijEffect::Reprobe
    );
    assert_eq!(state.own_client, None);
}

#[test]
fn without_a_known_own_client_the_latest_active_client_is_viewed() {
    let mut state = ZellijState::default();
    let effects = replay(&mut state, EVENTS_TWO_CLIENTS);
    assert!(
        effects.contains(&ZellijEffect::Reprobe),
        "client_attached asks for a re-probe"
    );
    assert!(effects.contains(&ZellijEffect::SessionRenamed("dev".into())));
    assert_eq!(state.active_session.as_deref(), Some("dev"));
    assert!(
        !state.clients.iter().any(|c| c.client_id == 27),
        "client_detached removed client 27"
    );
}

#[test]
fn session_ending_marks_the_stream_dead() {
    let mut state = ZellijState::default();
    replay(&mut state, EVENTS);
    assert_eq!(
        state.apply_event(ZellijEvent::SessionEnding),
        ZellijEffect::SessionEnded
    );
    assert!(!state.events_connected);
    state.clear_attachment();
    assert!(state.active_session.is_none() && state.tabs.is_empty() && state.panes.is_empty());
}

#[test]
fn command_changed_event_joins_the_argv_array() {
    let line = r#"{"event":"pane_command_changed","pane_id":"terminal_1","tab_id":1,"command":["htop","-d","5"],"is_foreground":true}"#;
    assert_eq!(
        parse_event_line(line).unwrap(),
        Some(ZellijEvent::PaneCommandChanged {
            pane_id: "terminal_1".into(),
            command: "htop -d 5".into()
        })
    );
    assert_eq!(parse_event_line("not json").unwrap(), None);
    assert_eq!(parse_event_line("").unwrap(), None);
}

#[test]
fn sessions_probe_output_carries_client_counts() {
    let out = "work [Created 2h ago] \nold [Created 3d 1h ago] (EXITED - attach to resurrect)\n@@clients\nwork\t2\n";
    let sessions = parse_sessions_probe(out);
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].clients, Some(2));
    assert_eq!(sessions[1].clients, None);
    assert!(sessions[1].exited);
}

#[test]
fn attach_probe_prefers_the_socket_name_over_a_stale_command_line() {
    let out = "@@proc\nC\t812\tab12cd\tother\tzellij\x1fattach\x1fmain\x1f\n";
    assert_eq!(
        parse_attach_probe(out),
        AttachProbe::Attached {
            session: "other".into(),
            pid: 812,
            from_args: false
        },
        "a switch-session moved the client; its argv still says main"
    );
}

#[test]
fn attach_probe_falls_back_to_the_command_line_without_a_socket() {
    let out = "@@proc\nC\t812\t\t\tzellij\x1fattach\x1f--create\x1fmain\x1f\n";
    assert_eq!(
        parse_attach_probe(out),
        AttachProbe::Attached {
            session: "main".into(),
            pid: 812,
            from_args: true
        }
    );
    assert_eq!(
        parse_attach_probe("@@proc\nC\t9\t\t\tzellij\x1f\n"),
        AttachProbe::Unresolved
    );
    assert_eq!(parse_attach_probe("@@proc\n"), AttachProbe::NoClient);
    assert_eq!(parse_attach_probe(""), AttachProbe::Unsupported);
}

#[test]
fn session_names_are_read_from_every_attach_spelling() {
    let args = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(
        session_from_args(&args("zellij attach main")),
        Some("main".into())
    );
    assert_eq!(
        session_from_args(&args("zellij a -c main")),
        Some("main".into())
    );
    assert_eq!(
        session_from_args(&args("zellij attach --create-background x")),
        Some("x".into())
    );
    assert_eq!(
        session_from_args(&args("zellij -s main")),
        Some("main".into())
    );
    assert_eq!(
        session_from_args(&args("zellij --session=main")),
        Some("main".into())
    );
    assert_eq!(
        session_from_args(&args("zellij -c cfg.kdl attach main")),
        Some("main".into())
    );
    assert_eq!(
        session_from_args(&args("zellij attach --index 1 main")),
        Some("main".into())
    );
    assert_eq!(session_from_args(&args("zellij attach")), None);
    assert_eq!(session_from_args(&args("zellij --layout compact")), None);
    assert_eq!(session_from_args(&args("zellij")), None);
}

#[test]
fn a_missing_session_is_a_failure_even_with_exit_status_zero() {
    let stderr = "Session 'nonexist' not found. The following sessions are active:\n";
    assert_eq!(
        action_failure(stderr, Some(0)).as_deref(),
        Some(stderr.trim())
    );
    assert_eq!(action_failure("", Some(0)), None);
    assert_eq!(
        action_failure("", Some(2)).as_deref(),
        Some("exit status 2")
    );
    assert_eq!(
        action_failure("error: unexpected argument\n", None).as_deref(),
        Some("error: unexpected argument")
    );
}

#[test]
fn alt_screen_switches_are_found_even_when_split_between_chunks() {
    let mut scan = AltScreenScanner::default();
    assert_eq!(scan.scan(b"hello \x1b[?1049hZ"), Some(true));
    assert_eq!(scan.scan(b"plain output"), None);
    assert_eq!(scan.scan(b"bye\x1b[?10"), None);
    assert_eq!(scan.scan(b"49l$ "), Some(false));
    assert_eq!(scan.scan(b"\x1b[?25l\x1b[?1049;25h"), Some(true));
    assert_eq!(
        scan.scan(b"\x1b[?1049h\x1b[?1049l"),
        Some(false),
        "the last switch wins"
    );
}

#[test]
fn actions_quote_untrusted_names_and_pin_pane_targets() {
    assert_eq!(shell_quote("main"), "main");
    assert_eq!(shell_quote("a'b;id"), "'a'\\''b;id'");
    assert_eq!(
        ZellijAction::NewTab {
            name: Some("db ops".into())
        }
        .to_command("prod;rm"),
        "zellij --session 'prod;rm' action new-tab --name 'db ops'"
    );
    assert_eq!(
        ZellijAction::ClosePane.to_command_targeting("main", Some("terminal_3")),
        "zellij --session main action close-pane --pane-id terminal_3"
    );
    assert_eq!(
        ZellijAction::Resize {
            grow: true,
            direction: "left"
        }
        .to_command_targeting("main", Some("terminal_3")),
        "zellij --session main action resize --pane-id terminal_3 increase left"
    );
    assert_eq!(
        ZellijAction::RenameTabById {
            id: 4,
            name: "ci".into()
        }
        .to_command("main"),
        "zellij --session main action rename-tab-by-id 4 ci"
    );
    assert_eq!(
        ZellijAction::KillSession("x y".into()).to_command("main"),
        "zellij kill-session 'x y'"
    );
    assert_eq!(
        exec_script("zellij --version"),
        "sh -c 'PATH=\"$HOME/.local/bin:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH\"; export PATH; zellij --version'"
    );
}
