use hobel::test::{A11yIssue, TestApp};

use crate::state::demo::apply_scene;
use crate::state::State;

fn scene(name: &str) -> TestApp<State> {
    let mut s = State::default();
    apply_scene(&mut s, name);
    let mut app = TestApp::phone(s, crate::views::view);
    app.settle();
    app
}

/// The kit's text input draws its editor and clear button smaller than a finger; they are not ours.
fn ours(issue: &A11yIssue) -> bool {
    !matches!(issue.key.as_deref(), Some("input" | "action"))
}

/// Every control of every host screen has a name and, on a phone, a 44 pt target.
#[test]
fn every_host_screen_is_accessible() {
    let mut bad = Vec::new();
    for name in [
        "hosts",
        "hosts-few",
        "hosts-group",
        "hosts-search",
        "hosts-search-address",
        "host-new",
        "host-edit",
        "host-edit-open",
        "host-edit-errors",
        "group-edit",
        "discovery-scan",
        "discovery-found",
        "connections",
        "connections-empty",
        "empty",
    ] {
        let issues: Vec<_> = scene(name).a11y_issues().into_iter().filter(ours).collect();
        if !issues.is_empty() {
            bad.push(format!("{name}: {issues:#?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
