use std::sync::Arc;

use hobel::{TextEdit, Tx};
use openterm_ssh::sftp::{
    ConflictPolicy, FileStamp, LocalEntry, PathFile, SaveError, SftpErrorKind, SftpFailure, TransferFailure,
    TransferSummary, TransferUpdate,
};
use openterm_ssh::{SftpEntry, SshError, TransferStatus};
use uuid::Uuid;

use super::Load;
use crate::state::notify::NoticeKind;
use crate::state::overlays::{Confirm, Overlay, Picker};
use crate::state::sftp_state::{Preview, PreviewBody, RetrySpec};
use crate::state::shortcuts::Command;
use crate::state::{MainTab, Page, State};

const DIR: &str = "/mnt/pool1/data";

fn demo() -> (State, Uuid, Uuid) {
    let mut state = State { demo_scene: true, ..State::default() };
    crate::state::demo::apply_scene(&mut state, "sftp");
    let (tab, host) = (state.sftp_tabs[0].id, state.sftp_tabs[0].host_id);
    (state, tab, host)
}

fn confirm(s: &State) -> &Confirm {
    match &s.overlay {
        Overlay::Confirm(c) => c,
        _ => panic!("expected a confirm question"),
    }
}

fn picker(s: &State) -> &Picker {
    match &s.overlay {
        Overlay::Picker(p) => p,
        _ => panic!("expected a picker"),
    }
}

fn last_notice(s: &State) -> (NoticeKind, String) {
    let n = s.notices.items().last().expect("a notice");
    (n.kind, n.text.clone())
}

fn answer(s: &mut State, text: &str) {
    s.prompt_text = TextEdit::new(text);
    s.overlay_submit(&mut Tx::default());
}

fn dir_path(name: &str) -> String {
    format!("{DIR}/{name}")
}

fn upload(name: &str) -> LocalEntry {
    LocalEntry::File(Arc::new(PathFile(name.into())))
}

fn open_text(s: &mut State, tab_id: Uuid, editable: bool, original: &str) {
    s.files.preview = Some(Preview {
        tab_id,
        host_id: s.sftp_tabs[0].host_id,
        name: "nginx.conf".into(),
        path: dir_path("nginx.conf"),
        body: PreviewBody::Text { editable, truncated: false, original: original.into() },
        stamp: Some(FileStamp { size: original.len() as u64, modified: Some(100) }),
        mode: 0o644,
        saving: true,
    });
    s.edits.sftp_editor = TextEdit::new(original);
    s.open_page(Page::FilePreview);
}

fn finish(s: &mut State, id: Uuid, result: Result<Result<TransferSummary, TransferFailure>, SshError>) {
    s.transfer_finished(id, result);
}

fn policy_of(t: &crate::state::TransferProgress) -> ConflictPolicy {
    match &t.retry {
        RetrySpec::Upload { policy, .. } | RetrySpec::Download { policy, .. } => *policy,
    }
}

fn failure(kind: SftpErrorKind, detail: &str) -> TransferFailure {
    TransferFailure { failure: SftpFailure::remote(kind, detail), leftover_remote: vec!["x.part".into()] }
}

#[test]
fn back_undoes_selection_then_clipboard_then_folders_one_step_at_a_time() {
    let (mut s, tab, _) = demo();
    s.sftp_copy(tab, vec![dir_path("notes.md")]);
    s.sftp_start_select(tab, &dir_path("nginx.conf"));

    assert!(s.files_back());
    assert!(!s.sftp_tabs[0].selecting && s.sftp_tabs[0].selected.is_empty());
    assert_eq!(s.sftp_tabs[0].current_path, DIR, "clearing the selection must not also leave the folder");
    assert!(s.files.clipboard.is_some());

    assert!(s.files_back());
    assert!(s.files.clipboard.is_none());
    assert_eq!(s.sftp_tabs[0].current_path, DIR);

    assert!(s.files_back());
    assert_eq!(s.sftp_tabs[0].current_path, "/mnt/pool1");
    std::assert_matches!(s.sftp_tabs[0].load, Load::Loading);

    assert!(!s.files_back(), "with nothing left to undo Back must go on to the app");
}

#[test]
fn an_answer_for_a_folder_the_user_already_left_is_dropped() {
    let (mut s, tab, _) = demo();
    s.sftp_open_dir(tab, dir_path("backups"));
    let stale = s.sftp_tabs[0].generation - 1;
    let late = vec![SftpEntry {
        name: "ghost".into(),
        path: dir_path("ghost"),
        is_dir: false,
        is_symlink: false,
        link_broken: false,
        size: 1,
        permissions: 0o644,
        modified: None,
    }];

    s.sftp_loaded(tab, stale, Ok((DIR.into(), late)));

    let t = &s.sftp_tabs[0];
    assert_eq!(t.current_path, dir_path("backups"));
    assert!(t.entries.is_empty());
    std::assert_matches!(t.load, Load::Loading);
}

#[test]
fn a_reload_keeps_only_the_selected_rows_that_still_exist() {
    let (mut s, tab, _) = demo();
    s.sftp_start_select(tab, &dir_path("nginx.conf"));
    s.sftp_toggle_select(tab, &dir_path("notes.md"));
    let mut listing = s.sftp_tabs[0].entries.clone();
    listing.retain(|e| e.name != "notes.md");
    s.sftp_reload(tab);
    let generation = s.sftp_tabs[0].generation;

    s.sftp_loaded(tab, generation, Ok((DIR.into(), listing)));

    let t = &s.sftp_tabs[0];
    std::assert_matches!(t.load, Load::Ready);
    assert_eq!(t.selected.iter().collect::<Vec<_>>(), [&dir_path("nginx.conf")]);
    assert!(t.selecting);
}

#[test]
fn a_reload_that_removes_every_selected_row_ends_selection_mode() {
    let (mut s, tab, _) = demo();
    s.sftp_start_select(tab, &dir_path("notes.md"));
    s.sftp_reload(tab);
    let generation = s.sftp_tabs[0].generation;

    s.sftp_loaded(tab, generation, Ok((DIR.into(), Vec::new())));

    assert!(!s.sftp_tabs[0].selecting, "an empty selection must not leave the selection bars up");
}

#[test]
fn a_failed_listing_shows_the_cause_and_keeps_the_path() {
    let (mut s, tab, _) = demo();
    s.sftp_reload(tab);
    let generation = s.sftp_tabs[0].generation;
    let err = SshError::Sftp(SftpFailure::remote(SftpErrorKind::PermissionDenied, "Permission denied"));

    s.sftp_loaded(tab, generation, Err(err));

    let Load::Failed(f) = &s.sftp_tabs[0].load else { panic!("expected a failure") };
    assert_eq!(f.kind, SftpErrorKind::PermissionDenied);
    assert!(!f.is_retryable(), "a permission problem does not go away by trying again");
    assert_eq!(s.sftp_tabs[0].current_path, DIR);
}

#[test]
fn opening_the_folder_that_failed_to_load_does_not_leave_itself_as_the_way_back() {
    let (mut s, tab, _) = demo();
    s.sftp_tabs[0].load = Load::Failed(super::LoadFailure {
        kind: SftpErrorKind::PermissionDenied,
        words: "permission denied".into(),
    });

    s.sftp_open_dir(tab, DIR.into());

    assert_eq!(s.sftp_tabs[0].back, ["/mnt/pool1"], "Back would otherwise reload the same folder");
    std::assert_matches!(s.sftp_tabs[0].load, Load::Loading);
}

#[test]
fn a_new_folder_name_with_a_slash_or_a_taken_name_is_refused_before_asking_the_server() {
    let (mut s, tab, _) = demo();
    for (name, said) in [
        ("a/b", "A folder name can't contain a slash."),
        ("backups", "\"backups\" already exists in this folder."),
    ] {
        s.sftp_ask_new_folder(tab);
        answer(&mut s, name);
        assert_eq!(last_notice(&s), (NoticeKind::Error, said.to_owned()));
        assert!(s.sftp_tabs[0].busy.is_none(), "{name} must not start a server request");
    }

    s.sftp_ask_new_folder(tab);
    answer(&mut s, "projects");
    assert_eq!(s.sftp_tabs[0].busy.as_deref(), Some("Creating projects"));
}

#[test]
fn renaming_to_an_unchanged_name_does_nothing_and_to_a_taken_name_is_refused() {
    let (mut s, tab, _) = demo();
    let before = s.notices.items().len();

    s.sftp_ask_rename(tab, dir_path("nginx.conf"));
    answer(&mut s, "nginx.conf");
    assert!(s.sftp_tabs[0].busy.is_none());
    assert_eq!(s.notices.items().len(), before, "keeping the name is not an error");

    s.sftp_ask_rename(tab, dir_path("nginx.conf"));
    answer(&mut s, "notes.md");
    assert_eq!(last_notice(&s).0, NoticeKind::Error);
    assert!(s.sftp_tabs[0].busy.is_none(), "overwriting a sibling by renaming is not allowed");

    s.sftp_ask_rename(tab, dir_path("nginx.conf"));
    answer(&mut s, "nginx.old");
    assert_eq!(s.sftp_tabs[0].busy.as_deref(), Some("Renaming nginx.conf"));
}

#[test]
fn deleting_a_file_asks_first_and_names_what_goes() {
    let (mut s, tab, _) = demo();

    s.sftp_ask_delete(tab, vec![dir_path("nginx.conf")]);
    let c = confirm(&s);
    assert_eq!(c.title, "Delete nginx.conf?");
    assert!(c.danger && c.confirm_label == "Delete");
    assert!(s.sftp_tabs[0].busy.is_none(), "nothing runs before the answer");

    s.sftp_ask_delete(tab, vec![dir_path("nginx.conf"), dir_path("notes.md")]);
    assert_eq!(confirm(&s).title, "Delete 2 items?");
}

#[test]
fn deleting_a_folder_counts_what_is_inside_before_asking() {
    let (mut s, tab, _) = demo();

    s.sftp_ask_delete(tab, vec![dir_path("photos")]);

    assert!(!s.overlay.is_open(), "the question waits for the count");
    assert_eq!(s.sftp_tabs[0].busy.as_deref(), Some("Counting what is inside"));
}

#[test]
fn a_capped_count_says_more_than_instead_of_a_wrong_number() {
    let (mut s, tab, _) = demo();

    s.confirm_delete(tab, vec![dir_path("photos")], Some((5000, false)));
    assert!(confirm(&s).body.starts_with("More than 5000 items inside"), "{}", confirm(&s).body);

    s.confirm_delete(tab, vec![dir_path("photos")], Some((14, true)));
    assert!(confirm(&s).body.starts_with("14 items inside"), "{}", confirm(&s).body);

    s.confirm_delete(tab, vec![dir_path("photos")], Some((0, true)));
    assert!(!confirm(&s).body.contains("inside"), "an empty folder has nothing to announce");
}

#[test]
fn an_upload_of_a_name_that_is_taken_asks_and_the_answer_decides_the_policy() {
    let (mut s, _, host) = demo();
    let before = s.transfers.len();

    s.sftp_upload_entries(host, None, vec![upload("nginx.conf")]);

    assert_eq!(picker(&s).title, "nginx.conf is already in this folder");
    assert_eq!(s.transfers.len(), before, "nothing is queued before the answer");
    s.overlay_pick("skip", &mut Tx::default());
    let queued = s.transfers.last().expect("queued");
    assert_eq!(policy_of(queued), ConflictPolicy::Skip);
    assert_eq!(queued.status, TransferStatus::Queued);
    assert_eq!(queued.remote_dir, DIR);
}

#[test]
fn an_upload_of_a_new_name_is_queued_without_asking() {
    let (mut s, _, host) = demo();
    let before = s.transfers.len();

    s.sftp_upload_entries(host, None, vec![upload("brand-new.txt")]);

    assert!(!s.overlay.is_open());
    assert_eq!(s.transfers.len(), before + 1);
    assert_eq!(policy_of(s.transfers.last().expect("queued")), ConflictPolicy::KeepBoth);
}

#[test]
fn cancelling_stops_a_queued_transfer_at_once_and_a_running_one_when_the_engine_answers() {
    let (mut s, _, host) = demo();
    s.sftp_upload_entries(host, None, vec![upload("a.bin"), upload("b.bin")]);
    let n = s.transfers.len();
    let (queued, running) = (s.transfers[n - 2].id, s.transfers[n - 1].id);
    s.transfers[n - 1].status = TransferStatus::Running;

    s.transfer_cancel(queued);
    s.transfer_cancel(running);

    assert_eq!(s.transfers[n - 2].status, TransferStatus::Cancelled);
    assert!(s.transfers[n - 2].finished_at.is_some());
    assert_eq!(s.transfers[n - 1].status, TransferStatus::Running, "the running upload still has to clean up");
    assert!(s.transfers[n - 1].cancel.is_cancelled());
}

#[test]
fn retrying_gives_the_transfer_a_fresh_cancel_token_and_ignores_active_ones() {
    let (mut s, _, host) = demo();
    s.sftp_upload_entries(host, None, vec![upload("a.bin")]);
    let n = s.transfers.len() - 1;
    let id = s.transfers[n].id;
    let waiting = s.transfers[n].cancel.clone();
    s.transfer_retry(id);
    assert!(!s.transfers[n].cancel.is_cancelled());
    assert_eq!(s.transfers[n].status, TransferStatus::Queued, "a waiting transfer is left alone");

    s.transfer_cancel(id);
    assert!(waiting.is_cancelled());
    s.transfer_retry(id);

    let t = &s.transfers[n];
    assert_eq!(t.status, TransferStatus::Queued);
    assert!(!t.cancel.is_cancelled(), "a reused cancelled token would stop the retry immediately");
    assert!(t.finished_at.is_none());
}

#[test]
fn clearing_finished_transfers_keeps_the_ones_still_moving() {
    let (mut s, _, _) = demo();
    let active = s.transfers.iter().filter(|t| t.is_active()).count();
    assert!(active < s.transfers.len(), "the scene has finished transfers too");

    s.transfers_clear_finished();

    assert_eq!(s.transfers.len(), active);
    assert!(s.transfers.iter().all(|t| t.is_active()));
}

#[test]
fn a_failed_transfer_says_why_offers_a_retry_and_a_cancelled_one_stays_quiet() {
    let (mut s, _, host) = demo();
    s.sftp_upload_entries(host, None, vec![upload("a.bin"), upload("b.bin")]);
    let n = s.transfers.len();
    let (failed, stopped) = (s.transfers[n - 2].id, s.transfers[n - 1].id);

    finish(&mut s, failed, Ok(Err(failure(SftpErrorKind::PermissionDenied, "Permission denied"))));
    let last = s.notices.items().last().expect("notice");
    assert!(last.text.to_lowercase().contains("permission denied"), "{}", last.text);
    assert!(last.text.starts_with("Couldn't upload a.bin"), "{}", last.text);
    assert!(last.action.as_ref().is_some_and(|a| a.label == "Retry"));
    std::assert_matches!(s.transfers[n - 2].status, TransferStatus::Failed(_));
    assert_eq!(s.transfers[n - 2].leftovers, 1);

    let notices = s.notices.items().len();
    finish(&mut s, stopped, Ok(Err(failure(SftpErrorKind::Cancelled, "cancelled"))));
    assert_eq!(s.transfers[n - 1].status, TransferStatus::Cancelled);
    assert_eq!(s.notices.items().len(), notices, "stopping a transfer on purpose is not an error");
}

#[test]
fn a_finished_upload_reloads_the_folder_it_landed_in() {
    let (mut s, tab, host) = demo();
    s.sftp_upload_entries(host, None, vec![upload("a.bin")]);
    let id = s.transfers.last().expect("queued").id;
    s.sftp_tabs[0].load = Load::Ready;
    let generation = s.sftp_tabs[0].generation;

    let summary = TransferSummary { bytes: 10, files: 1, skipped: 0, final_path: dir_path("a.bin") };
    finish(&mut s, id, Ok(Ok(summary)));

    assert_eq!(s.transfers.iter().find(|t| t.id == id).map(|t| t.status.clone()), Some(TransferStatus::Done));
    assert_eq!(s.sftp_tab(tab).map(|t| t.generation), Some(generation + 1));
    std::assert_matches!(s.sftp_tabs[0].load, Load::Loading);
}

#[test]
fn a_skipped_upload_says_it_was_already_there_instead_of_claiming_success() {
    let (mut s, _, host) = demo();
    s.sftp_upload_entries(host, None, vec![upload("nginx.conf")]);
    s.overlay_pick("skip", &mut Tx::default());
    let id = s.transfers.last().expect("queued").id;

    let summary = TransferSummary { bytes: 0, files: 0, skipped: 1, final_path: String::new() };
    finish(&mut s, id, Ok(Ok(summary)));

    assert_eq!(last_notice(&s), (NoticeKind::Info, "nginx.conf was already there, so it was skipped.".to_owned()));
}

#[test]
fn a_late_progress_tick_does_not_change_a_finished_transfer() {
    let (mut s, _, _) = demo();
    let done = s.transfers.iter().find(|t| t.status == TransferStatus::Done).expect("a finished one");
    let (id, bytes) = (done.id, done.update.bytes_done);

    s.transfer_progress(id, TransferUpdate { bytes_done: bytes + 1, total_bytes: bytes + 2, ..TransferUpdate::default() });

    let t = s.transfers.iter().find(|t| t.id == id).expect("still listed");
    assert_eq!(t.update.bytes_done, bytes);
}

#[test]
fn unsaved_edits_are_dirty_only_when_the_file_can_be_edited() {
    let (mut s, tab, _) = demo();
    open_text(&mut s, tab, true, "server {}");
    assert!(!s.preview_dirty());

    s.edits.sftp_editor = TextEdit::new("server { listen 80; }");
    assert!(s.preview_dirty());

    open_text(&mut s, tab, false, "server {}");
    s.edits.sftp_editor = TextEdit::new("changed");
    assert!(!s.preview_dirty(), "a read-only view has nothing to lose");
}

#[test]
fn leaving_a_preview_with_unsaved_edits_asks_before_discarding() {
    let (mut s, tab, _) = demo();
    open_text(&mut s, tab, true, "a");
    s.edits.sftp_editor = TextEdit::new("b");

    s.go_back(&mut Tx::default());

    assert_eq!(s.page(), Some(Page::FilePreview));
    assert_eq!(confirm(&s).title, "Discard changes?");
    s.overlay_confirm(&mut Tx::default());
    assert_eq!(s.page(), None);
}

#[test]
fn a_shortcut_away_from_unsaved_edits_asks_before_discarding() {
    let (mut s, tab, _) = demo();
    open_text(&mut s, tab, true, "a");
    s.edits.sftp_editor = TextEdit::new("b");

    s.run_command(Command::ShowSettings, &mut Tx::default());

    assert_eq!(s.page(), Some(Page::FilePreview));
    assert_eq!(confirm(&s).title, "Discard changes?");
    s.overlay_confirm(&mut Tx::default());
    assert_eq!((s.page(), s.main_tab), (None, MainTab::Settings));
}

#[test]
fn a_file_changed_on_the_server_is_not_overwritten_without_asking() {
    let (mut s, tab, _) = demo();
    open_text(&mut s, tab, true, "a");
    s.edits.sftp_editor = TextEdit::new("b");
    let path = dir_path("nginx.conf");
    let changed = SaveError::Changed { now: Some(FileStamp { size: 9, modified: Some(200) }) };

    s.preview_saved(tab, &path, "b".into(), Ok(Err(changed)));
    let c = confirm(&s);
    assert_eq!(c.title, "The file changed on the server");
    assert_eq!(c.confirm_label, "Overwrite");
    assert!(s.preview_dirty(), "the edits stay until the user decides");
    assert!(!s.files.preview.as_ref().is_some_and(|p| p.saving));

    s.preview_saved(tab, &path, "b".into(), Ok(Err(SaveError::Changed { now: None })));
    assert_eq!(confirm(&s).confirm_label, "Save again", "a deleted file is a different question");
}

#[test]
fn a_saved_file_is_no_longer_dirty_and_remembers_its_new_stamp() {
    let (mut s, tab, _) = demo();
    open_text(&mut s, tab, true, "a");
    s.edits.sftp_editor = TextEdit::new("b");
    let stamp = FileStamp { size: 1, modified: Some(300) };

    s.preview_saved(tab, &dir_path("nginx.conf"), "b".into(), Ok(Ok(stamp.clone())));

    assert!(!s.preview_dirty());
    assert_eq!(s.files.preview.as_ref().and_then(|p| p.stamp.clone()), Some(stamp));
    assert_eq!(last_notice(&s), (NoticeKind::Success, "Saved nginx.conf.".to_owned()));
}

#[test]
fn a_failed_save_keeps_the_edits_and_says_why() {
    let (mut s, tab, _) = demo();
    open_text(&mut s, tab, true, "a");
    s.edits.sftp_editor = TextEdit::new("b");
    let denied = SftpFailure::remote(SftpErrorKind::PermissionDenied, "Permission denied");

    s.preview_saved(tab, &dir_path("nginx.conf"), "b".into(), Ok(Err(SaveError::Failed(denied))));

    assert!(s.preview_dirty());
    let (kind, text) = last_notice(&s);
    assert_eq!(kind, NoticeKind::Error);
    assert!(text.starts_with("Couldn't save nginx.conf:"), "{text}");
}

#[test]
fn closing_the_tab_of_the_open_file_closes_its_preview_page() {
    let (mut s, tab, _) = demo();
    open_text(&mut s, tab, true, "a");

    s.close_sftp_tab(tab);

    assert!(s.files.preview.is_none());
    assert_eq!(s.page(), None);
    assert!(s.sftp_tabs.is_empty());
}
