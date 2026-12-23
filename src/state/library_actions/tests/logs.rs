use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use hobel::TextEdit;
use openterm_core::SessionLog;
use uuid::Uuid;

use super::{state_with_hosts, undo};
use crate::state::library_ui::{clean_terminal_text, LogLoad};
use crate::state::pages::Page;
use crate::state::State;
use crate::storage::{KeyHome, Opened, Storage};

struct Dir(PathBuf, std::cell::OnceCell<Arc<Storage>>);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("openterm-logs-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir, std::cell::OnceCell::new())
    }

    fn storage(&self) -> Arc<Storage> {
        let (storage, opened) = Storage::open(self.0.clone(), KeyHome::File, |e| panic!("save failed: {e}"));
        assert!(matches!(opened, Opened::Empty));
        Arc::clone(self.1.get_or_init(|| Arc::new(storage)))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        // A save still on its way would bring the folder back.
        if let Some(storage) = self.1.get() {
            storage.flush();
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn log(s: &State, content: &str) -> SessionLog {
    SessionLog {
        id: Uuid::new_v4(),
        host_id: Some(s.vault.hosts[0].id),
        host_label: "atlas".into(),
        started_at: Utc::now(),
        ended_at: None,
        bookmarked: false,
        comment: String::new(),
        content: content.into(),
    }
}

#[test]
fn a_stored_log_opens_without_control_codes_and_can_be_searched_line_by_line() {
    let dir = Dir::new();
    let mut s = state_with_hosts();
    s.storage = Some(dir.storage());
    s.keep_session_log(
        Some(s.vault.hosts[0].id),
        "atlas".into(),
        Utc::now(),
        "\u{1b}[1;32msam@box\u{1b}[0m$ ls\r\nCargo.toml\r\nREADME.md\r\n".into(),
    );
    let id = s.vault.session_logs[0].id;
    assert!(s.vault.session_logs[0].content.is_empty(), "the text lives in its own file");

    s.open_log(id);

    assert_eq!(s.page(), Some(Page::LogDetail(id)));
    let view = &mut s.library.logs.view;
    assert_eq!(view.load, LogLoad::Ready);
    assert_eq!(view.lines.as_slice(), ["sam@box$ ls", "Cargo.toml", "README.md"]);

    view.search = TextEdit::new("readme");
    view.refilter();
    assert_eq!((view.shown(), view.shown_line(0)), (1, Some((2, "README.md"))));

    view.search = TextEdit::new("nothing like this");
    view.refilter();
    assert_eq!(view.shown(), 0);
}

#[test]
fn a_log_whose_file_is_gone_says_so_instead_of_showing_an_empty_page() {
    let dir = Dir::new();
    let mut s = state_with_hosts();
    s.storage = Some(dir.storage());
    let entry = log(&s, "");
    let id = entry.id;
    s.vault.session_logs.push(entry);

    s.open_log(id);

    std::assert_matches!(s.library.logs.view.load, LogLoad::Failed(_));
}

#[test]
fn deleting_a_log_removes_its_file_and_undo_writes_it_back() {
    let dir = Dir::new();
    let mut s = state_with_hosts();
    let storage = dir.storage();
    s.storage = Some(storage.clone());
    s.keep_session_log(None, "atlas".into(), Utc::now(), "uptime\r\n".into());
    let id = s.vault.session_logs[0].id;
    assert!(storage.read_log(id).is_ok());

    s.delete_log(id);

    assert!(s.vault.session_logs.is_empty());
    assert!(storage.read_log(id).is_err(), "the encrypted file is gone too");

    undo(&mut s);

    assert_eq!(s.vault.session_logs[0].id, id);
    assert_eq!(storage.read_log(id).unwrap(), "uptime\r\n");
    assert!(s.vault.session_logs[0].content.is_empty());
}

#[test]
fn bookmarks_and_notes_are_kept_and_a_note_is_trimmed() {
    let mut s = state_with_hosts();
    let entry = log(&s, "uptime\r\n");
    let id = entry.id;
    s.vault.session_logs.push(entry);

    s.toggle_log_bookmark(id);
    assert!(s.vault.session_logs[0].bookmarked);

    s.open_log(id);
    s.library.logs.view.comment = TextEdit::new("  Deployed the update  ");
    s.save_log_comment();
    assert_eq!(s.vault.session_logs[0].comment, "Deployed the update");
}

#[test]
fn terminal_output_is_reduced_to_what_was_readable() {
    let lines = clean_terminal_text(
        "build 10%\rbuild 100%\r\nok\u{1b}]0;title\u{7}\r\nhelo\u{8}\u{8}llo\r\n\u{1b}[2K\u{1b}[1Ggone\r\n\r\n",
    );
    assert_eq!(lines, ["build 100%", "ok", "hello", "gone"]);
}
