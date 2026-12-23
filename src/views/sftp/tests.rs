use hobel::test::TestApp;
use hobel::TouchPhase;
use openterm_ssh::{TransferDirection, TransferStatus};

use super::{crumbs, pending_for};
use crate::state::overlays::Overlay;
use crate::state::pages::Page;
use crate::state::State;

const DIR: &str = "/mnt/pool1/data";

fn scene(name: &str) -> State {
    let mut state = State { demo_scene: true, ..State::default() };
    crate::state::demo::apply_scene(&mut state, name);
    state
}

fn app(name: &str, size: (f32, f32)) -> TestApp<State> {
    let mut app = TestApp::new(size, scene(name), crate::views::view);
    app.settle();
    app
}

fn wide(name: &str) -> TestApp<State> {
    app(name, (1000.0, 760.0))
}

fn phone(name: &str) -> TestApp<State> {
    app(name, (390.0, 844.0))
}

fn row_key(name: &str) -> String {
    format!("file/{DIR}/{name}")
}

fn mutate(app: &mut TestApp<State>, change: impl FnOnce(&mut State, &mut hobel::Tx)) {
    app.runtime_mut().update(|s, tx| change(s, tx));
    app.settle();
}

#[test]
fn the_ellipsis_of_a_long_path_jumps_to_the_first_folder_it_hides() {
    assert_eq!(
        crumbs("/srv/media/shows/season-1", 2),
        [
            ("…".to_owned(), "/srv/media".to_owned()),
            ("shows".to_owned(), "/srv/media/shows".to_owned()),
            ("season-1".to_owned(), "/srv/media/shows/season-1".to_owned()),
        ]
    );
}

#[test]
fn a_short_or_relative_path_is_shown_whole() {
    assert_eq!(crumbs("/", 2), [("/".to_owned(), "/".to_owned())]);
    assert_eq!(
        crumbs("/home/me", 2),
        [("/".to_owned(), "/".to_owned()), ("home".to_owned(), "/home".to_owned()), ("me".to_owned(), "/home/me".to_owned())]
    );
    assert_eq!(crumbs(".", 2), [(".".to_owned(), ".".to_owned())], "a path not yet resolved has no parts to jump to");
}

#[test]
fn only_uploads_still_moving_into_the_open_folder_become_rows_of_it() {
    let mut s = scene("files-uploading");
    let tab = s.sftp_tabs[0].id;
    let host = s.sftp_tabs[0].host_id;
    let names = |s: &State| -> Vec<String> {
        pending_for(s, s.sftp_tab(tab).expect("tab")).into_iter().map(|p| p.name).collect()
    };
    assert_eq!(names(&s), ["backup-2026-12.tar.gz", "photos"]);

    let finished = s.transfers.iter_mut().find(|t| t.name == "backup-2026-12.tar.gz").expect("upload");
    finished.status = TransferStatus::Done;
    assert_eq!(names(&s), ["photos"], "a finished upload is a real row now, not a placeholder");

    let other_folder = s.transfers.iter_mut().find(|t| t.name == "photos").expect("upload");
    other_folder.remote_dir = "/elsewhere".into();
    assert!(names(&s).is_empty());

    let mut download = s.transfers[0].clone();
    download.host_id = host;
    download.direction = TransferDirection::Download;
    download.status = TransferStatus::Running;
    download.remote_dir = DIR.into();
    s.transfers.push(download);
    assert!(names(&s).is_empty(), "a download is not in the folder yet");
}

#[test]
fn tapping_a_folder_goes_into_it_and_back_returns() {
    let mut app = wide("sftp");
    app.tap_key(&row_key("backups"));
    app.settle();

    let t = &app.state().sftp_tabs[0];
    assert_eq!(t.current_path, format!("{DIR}/backups"));
    assert_eq!(t.back.last().map(String::as_str), Some(DIR));

    mutate(&mut app, |s, _| {
        assert!(s.files_back());
    });
    assert_eq!(app.state().sftp_tabs[0].current_path, DIR);
}

#[test]
fn tapping_a_file_opens_the_preview_page() {
    let mut app = wide("sftp");
    app.tap_key(&row_key("nginx.conf"));
    app.settle();

    assert_eq!(app.state().page(), Some(Page::FilePreview));
    assert_eq!(app.state().files.preview.as_ref().map(|p| p.name.as_str()), Some("nginx.conf"));
}

#[test]
fn a_long_press_opens_the_row_menu_and_its_select_entry_starts_selecting() {
    let mut app = phone("sftp");
    let [x, y, w, h] = app.key(&row_key("notes.md")).rect;
    let (cx, cy) = (x + w / 2.0 - 40.0, y + h / 2.0);
    app.runtime_mut().touch(3, TouchPhase::Started, cx, cy, 0.0);
    app.advance(0.7);
    app.runtime_mut().touch(3, TouchPhase::Ended, cx, cy, 0.8);
    app.settle();

    let Overlay::Actions(sheet) = &app.state().overlay else { panic!("the long press must open the row menu") };
    assert_eq!(sheet.title, "notes.md");
    assert!(!app.state().sftp_tabs[0].selecting, "holding a row opens its menu, selection is one entry of it");
    let select = sheet.items.iter().position(|i| i.label == "Select").expect("a Select entry");
    mutate(&mut app, |s, tx| s.overlay_action(select, tx));

    let t = &app.state().sftp_tabs[0];
    assert!(t.selecting);
    assert_eq!(t.selected.iter().collect::<Vec<_>>(), [&format!("{DIR}/notes.md")]);
}

#[test]
fn while_selecting_a_tap_toggles_the_row_and_the_bar_acts_on_every_selected_one() {
    let mut app = phone("files-selecting");
    assert!(app.find_key("files-selection-bar").is_some());
    assert_eq!(app.state().sftp_tabs[0].selected.len(), 2);

    app.tap_key(&row_key("holiday.jpg"));
    app.settle();
    let t = &app.state().sftp_tabs[0];
    assert_eq!(t.selected.len(), 3, "a tap selects instead of opening the file");
    assert_eq!(t.current_path, DIR);

    app.tap_key("files-bar-delete");
    app.settle();
    let Overlay::Confirm(c) = &app.state().overlay else { panic!("delete must ask first") };
    assert_eq!(c.title, "Delete 3 items?");
}

#[test]
fn the_selection_bar_is_gone_once_nothing_is_selected() {
    let mut app = phone("files-selecting");
    mutate(&mut app, |s, _| {
        let id = s.sftp_tabs[0].id;
        s.sftp_clear_selection(id);
    });

    assert!(app.find_key("files-selection-bar").is_none());
    assert!(app.find_key("files-selection-header").is_none());
}

#[test]
fn an_upload_in_flight_shows_as_a_row_with_a_cancel_that_stops_it() {
    let mut app = wide("files-uploading");
    let upload = app.state().transfers.iter().find(|t| t.name == "backup-2026-12.tar.gz").expect("upload").id;
    assert!(app.find_key(&format!("pending/{upload}")).is_some());

    app.tap_key(&format!("cancel-upload/{upload}"));
    app.settle();

    assert!(app.state().transfers.iter().any(|t| t.id == upload && t.cancel.is_cancelled()));
}

#[test]
fn a_folder_that_cannot_be_read_offers_the_way_out_that_fits_the_cause() {
    let mut app = phone("files-denied");
    assert!(app.find_key("files-denied").is_some());
    assert!(app.find_key("files-retry").is_some());
    app.tap_key("files-go-up");
    app.settle();
    assert_ne!(app.state().sftp_tabs[0].current_path, DIR, "Go to the parent folder must leave the unreadable one");

    let lost = phone("files-lost");
    assert!(lost.find_key("files-lost").is_some());
    assert!(lost.find_key("files-go-up").is_none(), "going up does not fix a dead connection");
}

#[test]
fn the_wide_window_lists_a_table_with_sortable_columns_and_the_phone_does_not() {
    let mut app = wide("sftp");
    assert!(app.find_key("files-columns").is_some());
    app.tap_key("sort/Size");
    app.settle();
    assert_eq!(app.state().sftp_tabs[0].view.sort, openterm_ssh::sftp::SortKey::Size);

    assert!(phone("sftp").find_key("files-columns").is_none());
}

#[test]
fn the_transfers_page_retries_a_failed_one_and_clears_the_finished() {
    let mut app = wide("transfers");
    let failed = app
        .state()
        .transfers
        .iter()
        .find(|t| matches!(t.status, TransferStatus::Failed(_)))
        .expect("a failed transfer")
        .id;
    assert!(app.find_key("transfers-cancel-all").is_some(), "two are moving, so Cancel all is offered");

    app.tap_key(&format!("transfer-retry/{failed}"));
    app.settle();
    let t = app.state().transfers.iter().find(|t| t.id == failed).expect("still listed");
    assert_eq!(t.status, TransferStatus::Queued);

    app.tap_key("transfers-clear");
    app.settle();
    assert!(app.state().transfers.iter().all(|t| t.is_active()));
    assert!(app.find_key("transfers-clear").is_none(), "nothing finished is left to clear");
}
