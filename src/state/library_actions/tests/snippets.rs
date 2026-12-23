use chrono::Utc;
use hobel::TextEdit;
use openterm_core::Snippet;
use uuid::Uuid;

use super::{connected, said, state_with_hosts, typed, undo};
use crate::state::library_ui::SnippetMode;
use crate::state::pages::Page;
use crate::state::State;

fn snippet(s: &mut State, label: &str, script: &str) -> Uuid {
    let id = Uuid::new_v4();
    s.vault.snippets.push(Snippet {
        id,
        label: label.into(),
        script: script.into(),
        folder: None,
        tags: Vec::new(),
        updated_at: Utc::now(),
    });
    id
}

#[test]
fn a_snippet_reaches_only_the_terminal_that_was_chosen_with_its_values_filled_in() {
    let mut s = state_with_hosts();
    let (first, mut first_rx) = connected(&mut s, "devsrv01");
    let (second, mut second_rx) = connected(&mut s, "pve01");
    s.active_session = Some(first);
    let id = snippet(&mut s, "Restart", "sudo systemctl restart {{service}}");

    s.run_snippet(id, second, SnippetMode::Run);
    let prompt = s.library.snippets.prompt.as_mut().expect("the variable is asked for");
    assert_eq!(prompt.vars, ["service"]);
    assert_eq!(prompt.session_title, "pve01");
    prompt.inputs[0] = TextEdit::new("nginx");
    s.submit_snippet_prompt();

    assert_eq!(typed(&mut second_rx).as_deref(), Some("sudo systemctl restart nginx\n"));
    assert_eq!(typed(&mut first_rx), None, "the terminal in front is not the target");
    assert_eq!(s.active_session, Some(second), "the chosen terminal comes to the front");
    assert!(s.library.snippets.prompt.is_none());
}

#[test]
fn insert_types_without_pressing_enter_and_refuses_a_script_it_cannot_paste() {
    let mut s = state_with_hosts();
    let (session, mut rx) = connected(&mut s, "devsrv01");
    let one = snippet(&mut s, "Disk", "df -h");
    let many = snippet(&mut s, "Update", "sudo pacman -Syu\nflatpak update -y");

    s.run_snippet(one, session, SnippetMode::Insert);
    assert_eq!(typed(&mut rx).as_deref(), Some("df -h"));

    s.run_snippet(many, session, SnippetMode::Insert);
    assert_eq!(typed(&mut rx), None, "two lines without paste mode would run the first one");
    assert!(said(&s, "devsrv01"), "the user is told which terminal refused");

    s.run_snippet(many, session, SnippetMode::Run);
    assert_eq!(typed(&mut rx).as_deref(), Some("sudo pacman -Syu\nflatpak update -y\n"));
}

#[test]
fn a_terminal_that_closed_while_the_question_was_open_gets_nothing() {
    let mut s = state_with_hosts();
    let (gone, mut gone_rx) = connected(&mut s, "devsrv01");
    let (other, mut other_rx) = connected(&mut s, "pve01");
    let id = snippet(&mut s, "Restart", "sudo systemctl restart {{service}}");
    s.run_snippet(id, gone, SnippetMode::Run);
    s.library.snippets.prompt.as_mut().unwrap().inputs[0] = TextEdit::new("nginx");
    s.close_session(gone);
    s.active_session = Some(other);

    s.submit_snippet_prompt();

    assert_eq!(typed(&mut gone_rx), None);
    assert_eq!(typed(&mut other_rx), None, "it must not fall through to another terminal");
    assert!(said(&s, "That terminal is closed"));
}

#[test]
fn deleting_a_snippet_is_instant_and_undo_puts_it_back_where_it_was() {
    let mut s = state_with_hosts();
    let a = snippet(&mut s, "A", "a");
    let b = snippet(&mut s, "B", "b");
    let c = snippet(&mut s, "C", "c");
    s.open_snippet_editor(Some(b));

    s.delete_snippet(b);

    assert_eq!(s.vault.snippets.iter().map(|x| x.id).collect::<Vec<_>>(), [a, c]);
    assert!(s.vault.tombstones.iter().any(|t| t.kind == "snippet" && t.id == b));
    assert_eq!(s.page(), None, "the page of a deleted snippet closes");

    undo(&mut s);

    assert_eq!(s.vault.snippets.iter().map(|x| x.id).collect::<Vec<_>>(), [a, b, c]);
    assert!(s.vault.tombstones.iter().all(|t| t.id != b));
}

#[test]
fn a_snippet_needs_a_name_and_a_script_and_keeps_its_page_until_it_has_both() {
    let mut s = state_with_hosts();
    s.open_snippet_editor(None);

    s.save_snippet();
    assert!(s.library.snippets.editor.error.is_some());
    s.library.snippets.editor.label = TextEdit::new("Restart");
    s.save_snippet();
    assert_eq!(s.page(), Some(Page::SnippetEditor));
    assert!(s.vault.snippets.is_empty());

    s.library.snippets.editor.script = TextEdit::new("sudo reboot\n\n");
    s.library.snippets.editor.tags = TextEdit::new(" system, , boot ");
    s.save_snippet();

    assert_eq!(s.page(), None);
    let saved = &s.vault.snippets[0];
    assert_eq!(saved.script, "sudo reboot", "trailing blank lines are not part of the script");
    assert_eq!(saved.tags, ["system", "boot"]);
}
