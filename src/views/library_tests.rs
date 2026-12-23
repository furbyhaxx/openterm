//! The library screens on a phone and a tablet: what a user can reach and read.

use hobel::test::TestApp;
use openterm_ssh::SshCommand;
use tokio::sync::mpsc;

use crate::state::demo::SCENES;
use crate::state::{ConnectionStatus, State};

const LIBRARY_SCENES: &[&str] = &[
    "keychain",
    "keychain-empty",
    "key-detail",
    "key-deploy",
    "key-deploy-failed",
    "key-editor",
    "key-import",
    "login-editor",
    "known-hosts",
    "known-hosts-empty",
    "snippets",
    "snippets-empty",
    "snippet-editor",
    "snippet-prompt",
    "snippet-actions",
    "forwards",
    "forwards-empty",
    "forward-editor",
    "forward-errors",
    "forward-actions",
    "logs",
    "logs-empty",
    "logs-off",
    "log-detail",
    "log-search",
];

fn scene(name: &str) -> State {
    let (_, build) = SCENES.iter().find(|(n, _)| *n == name).expect("a scene of that name");
    let mut s = State::default();
    build(&mut s);
    s
}

/// The kit's text field draws its editor and its clear button inside a 44 pt box that takes the
/// tap, and the shell's terminal tabs are not part of these screens.
fn inside_a_field(issue: &hobel::test::A11yIssue) -> bool {
    let key = issue.key.as_deref().unwrap_or_default();
    let small = matches!(issue.kind, hobel::test::A11yIssueKind::TouchTargetTooSmall { .. });
    small && (matches!(issue.role.as_str(), "TextInput" | "PasswordInput") || key == "action" || key.starts_with("ttab-"))
}

#[test]
fn every_library_screen_names_its_controls_and_keeps_44_pt_targets() {
    let mut failures = Vec::new();
    for name in LIBRARY_SCENES {
        for (device, mut app) in [
            ("phone", TestApp::phone(scene(name), crate::views::view)),
            ("tablet", TestApp::tablet(scene(name), crate::views::view)),
        ] {
            app.settle();
            let issues: Vec<_> = app.a11y_issues().into_iter().filter(|i| !inside_a_field(i)).collect();
            if !issues.is_empty() {
                failures.push(format!("{name} on a {device}: {issues:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn saving_a_forward_without_its_target_shows_what_to_fix_on_the_page() {
    let mut app = TestApp::phone(scene("forward-errors"), crate::views::view);
    app.settle();
    assert!(app.find_text("Choose the server this goes through.").is_some());
    assert!(
        app.find_text("Enter where the connection should end up.").is_some(),
        "the empty target address is marked"
    );

    app.tap_key("forward-save");
    app.settle();

    assert!(app.state().vault.port_forwards.len() == 4, "nothing was added");
    assert!(app.find_key("forward-save").is_some(), "the page is still open");
}

#[test]
fn a_snippet_with_a_variable_asks_for_it_and_types_into_the_chosen_terminal() {
    let mut state = scene("snippet-prompt");
    let (tx, mut rx) = mpsc::channel(8);
    let session = &mut state.sessions[0];
    session.status = ConnectionStatus::Connected;
    session.cmd_tx = Some(tx);
    let id = session.id;
    let snippet = state.vault.snippets[0].id;
    state.library.snippets.prompt = None;
    state.run_snippet(snippet, id, crate::state::library_ui::SnippetMode::Run);
    let mut app = TestApp::phone(state, crate::views::view);
    app.settle();

    app.tap_key("snip-var/0");
    app.type_text("nginx");
    app.tap_key("snippet-prompt-run");
    app.settle();

    let Ok(SshCommand::Input(bytes)) = rx.try_recv() else {
        panic!("the command was not typed");
    };
    assert_eq!(String::from_utf8_lossy(&bytes), "sudo systemctl restart nginx\n");
    assert!(app.find_key("snippet-prompt").is_none(), "the question closes");
}
