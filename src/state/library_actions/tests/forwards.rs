use chrono::Utc;
use hobel::TextEdit;
use openterm_core::{ForwardKind, PortForwardRule};
use uuid::Uuid;

use super::{said, state_with_hosts, undo};
use crate::state::library_ui::{ForwardEditor, ForwardState};
use crate::state::pages::Page;
use crate::state::State;

fn rule(s: &State, label: &str, kind: ForwardKind, bind_port: u16) -> PortForwardRule {
    PortForwardRule {
        id: Uuid::new_v4(),
        label: label.into(),
        host_id: s.vault.hosts[0].id,
        kind,
        bind_host: "127.0.0.1".into(),
        bind_port,
        target_host: "localhost".into(),
        target_port: 80,
        auto_start: false,
        updated_at: Utc::now(),
    }
}

fn fill(s: &mut State, bind_port: &str, target_port: &str) {
    let ed = &mut s.library.forwards.editor;
    ed.bind_port = TextEdit::new(bind_port);
    ed.target_port = TextEdit::new(target_port);
}

#[test]
fn a_forward_without_a_server_stays_on_its_page_and_says_what_is_missing() {
    let mut s = state_with_hosts();
    s.open_forward_editor(None);
    s.library.forwards.editor.host_id = None;
    fill(&mut s, "8080", "80");

    s.save_forward();

    assert_eq!(s.page(), Some(Page::ForwardEditor));
    assert!(s.vault.port_forwards.is_empty());
    let issues = s.library.forwards.editor.check(&[], &s.vault.hosts).unwrap_err();
    assert!(issues.host.is_some() && issues.bind_port.is_none() && issues.target_port.is_none());
}

#[test]
fn a_complete_forward_is_saved_with_its_server_and_target() {
    let mut s = state_with_hosts();
    s.open_forward_editor(None);
    s.library.forwards.editor.host_id = Some(s.vault.hosts[1].id);
    s.library.forwards.editor.target_host = TextEdit::new("grafana");
    fill(&mut s, "3000", "3000");

    s.save_forward();

    assert_eq!(s.page(), None);
    let [saved] = s.vault.port_forwards.as_slice() else {
        panic!("one forward expected");
    };
    assert_eq!(saved.host_id, s.vault.hosts[1].id);
    assert_eq!((saved.target_host.as_str(), saved.target_port, saved.bind_port), ("grafana", 3000, 3000));
    assert!(said(&s, "Forward saved"));
}

#[test]
fn ports_must_be_real_and_may_not_clash() {
    let s = state_with_hosts();
    let others = [rule(&s, "Grafana UI", ForwardKind::Local, 3000)];
    let mut ed = ForwardEditor::new(None, Some(s.vault.hosts[0].id));

    for (bind, target) in [("0", "80"), ("70000", "80"), ("abc", "80"), ("3000", "0"), ("3000", "")] {
        ed.bind_port = TextEdit::new(bind);
        ed.target_port = TextEdit::new(target);
        assert!(ed.check(&[], &s.vault.hosts).is_err(), "{bind} -> {target}");
    }

    fill_editor(&mut ed, "3000", "80");
    let issues = ed.check(&others, &s.vault.hosts).unwrap_err();
    assert_eq!(issues.bind_port.as_deref(), Some("Port 3000 is already used by “Grafana UI”."));

    let mut same = ForwardEditor::new(Some(&others[0]), Some(s.vault.hosts[0].id));
    fill_editor(&mut same, "3000", "80");
    assert!(same.check(&others, &s.vault.hosts).is_ok(), "a forward does not clash with itself");

    let mut remote = ForwardEditor::new(None, Some(s.vault.hosts[0].id));
    remote.kind = ForwardKind::Remote;
    fill_editor(&mut remote, "3000", "80");
    assert!(remote.check(&others, &s.vault.hosts).is_ok(), "a remote port opens on the server, not here");
}

fn fill_editor(ed: &mut ForwardEditor, bind_port: &str, target_port: &str) {
    ed.bind_port = TextEdit::new(bind_port);
    ed.target_port = TextEdit::new(target_port);
}

#[test]
fn a_socks_forward_needs_no_target() {
    let s = state_with_hosts();
    let mut ed = ForwardEditor::new(None, Some(s.vault.hosts[0].id));
    ed.kind = ForwardKind::DynamicSocks5;
    ed.target_host = TextEdit::new("");
    ed.bind_port = TextEdit::new("1080");
    let rule = ed.check(&[], &s.vault.hosts).unwrap();
    assert_eq!((rule.target_host.as_str(), rule.target_port), ("", 0));
}

#[test]
fn deleting_a_forward_stops_it_and_undo_brings_it_back_stopped_in_place() {
    let mut s = state_with_hosts();
    let rules = [
        rule(&s, "A", ForwardKind::Local, 3001),
        rule(&s, "B", ForwardKind::Local, 3002),
        rule(&s, "C", ForwardKind::Local, 3003),
    ];
    let b = rules[1].id;
    s.vault.port_forwards = rules.to_vec();
    s.active_forwards.push(crate::state::ActiveForward {
        rule: rules[1].clone(),
        handle: None,
        status: "Active".into(),
        active: true,
    });
    assert_eq!(s.forward_state(b), ForwardState::Running);
    assert_eq!(s.open_connections(), 1);

    s.delete_forward(b);

    assert_eq!(s.vault.port_forwards.len(), 2);
    assert!(s.active_forwards.is_empty());
    assert!(s.vault.tombstones.iter().any(|t| t.kind == "forward" && t.id == b));

    undo(&mut s);

    let labels: Vec<_> = s.vault.port_forwards.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(labels, ["A", "B", "C"]);
    assert!(s.vault.tombstones.iter().all(|t| t.id != b), "the sync must not delete it again");
    assert_eq!(s.forward_state(b), ForwardState::Stopped);
}

#[test]
fn leaving_the_forward_page_asks_only_after_a_change() {
    let mut s = state_with_hosts();
    s.open_forward_editor(None);
    assert!(!s.library_page_dirty(Page::ForwardEditor));
    s.library.forwards.editor.bind_port = TextEdit::new("8080");
    assert!(s.library_page_dirty(Page::ForwardEditor));
}
