//! Sample data for the file browser's `--scene` pictures.

use chrono::{Duration, Utc};
use openterm_ssh::sftp::{ConflictPolicy, LocalEntry, PathFile, SftpErrorKind, TransferUpdate};
use openterm_ssh::{CancellationToken, SftpEntry, TransferDirection, TransferStatus};
use uuid::Uuid;

use super::overlays::Confirm;
use super::pages::Page;
use super::sftp_state::{Load, LoadFailure, Preview, PreviewBody, RetrySpec, SftpTab, TransferProgress};
use super::State;

const DIR: &str = "/mnt/pool1/data";

fn entry(name: &str, is_dir: bool, size: u64, mode: u32, age_hours: i64) -> SftpEntry {
    SftpEntry {
        name: name.into(),
        path: format!("{DIR}/{name}"),
        is_dir,
        is_symlink: false,
        link_broken: false,
        size,
        permissions: mode,
        modified: Some(Utc::now() - Duration::hours(age_hours)),
    }
}

fn listing() -> Vec<SftpEntry> {
    let mut link = entry("current", true, 0, 0o777, 30);
    link.is_symlink = true;
    let mut broken = entry("old-release", false, 0, 0o777, 900);
    broken.is_symlink = true;
    broken.link_broken = true;
    vec![
        entry("backups", true, 4096, 0o755, 3),
        entry("openterm", true, 4096, 0o755, 26),
        entry("photos", true, 4096, 0o750, 24 * 40),
        link,
        entry(".config", true, 4096, 0o700, 24 * 90),
        entry("nginx.conf", false, 1924, 0o644, 5),
        entry("vault.openterm.enc", false, 4820, 0o600, 1),
        entry("notes.md", false, 12_480, 0o664, 72),
        entry("report-2026.pdf", false, 2_480_000, 0o644, 24 * 12),
        entry("holiday.jpg", false, 5_920_000, 0o644, 24 * 70),
        entry("site-backup.tar.gz", false, 312_000_000, 0o640, 24 * 400),
        broken,
    ]
}

/// The tab of `host_id` with a folder full of everything the list can show.
pub fn add_files(state: &mut State, host_id: Uuid, label: &str) {
    let mut tab = SftpTab::new(host_id, label.into(), DIR.into());
    tab.set_entries(listing());
    tab.load = Load::Ready;
    tab.back.push("/mnt/pool1".into());
    state.sftp_tabs.push(tab);
    state.local.files.bookmarks.insert(host_id, vec![DIR.into()]);
    for (name, direction, status, bytes, total) in [
        ("vault.openterm.enc", TransferDirection::Upload, TransferStatus::Done, 4820, 4820),
        ("site-backup.tar.gz", TransferDirection::Download, TransferStatus::Running, 118_000_000, 312_000_000),
        ("holiday.jpg", TransferDirection::Upload, TransferStatus::Failed("permission denied".into()), 0, 5_920_000),
        ("photos", TransferDirection::Upload, TransferStatus::Queued, 0, 0),
    ] {
        state.transfers.push(TransferProgress {
            id: Uuid::new_v4(),
            host_id,
            host_label: label.into(),
            direction,
            name: name.into(),
            is_dir: name == "photos",
            remote_dir: DIR.into(),
            update: TransferUpdate {
                bytes_done: bytes,
                total_bytes: total,
                rate_bps: if status == TransferStatus::Running { 6_400_000 } else { 0 },
                eta_secs: (status == TransferStatus::Running).then_some(31),
                files_done: 0,
                files_total: 0,
                current: String::new(),
                scanning: false,
            },
            status,
            final_path: None,
            skipped: 0,
            leftovers: 0,
            cancel: CancellationToken::new(),
            retry: RetrySpec::Upload {
                source: LocalEntry::File(std::sync::Arc::new(PathFile(name.into()))),
                remote_dir: DIR.into(),
                policy: ConflictPolicy::KeepBoth,
            },
            finished_at: None,
        });
    }
}

/// An upload on its way into the folder on screen.
pub fn uploading(state: &mut State) {
    if let Some(running) = state.transfers.iter_mut().find(|t| t.name == "site-backup.tar.gz") {
        running.direction = TransferDirection::Upload;
        running.name = "backup-2026-12.tar.gz".into();
    }
}

fn tab_mut(state: &mut State) -> &mut SftpTab {
    &mut state.sftp_tabs[0]
}

/// Two rows selected.
pub fn selecting(state: &mut State) {
    let tab = tab_mut(state);
    tab.selecting = true;
    tab.selected.insert(format!("{DIR}/nginx.conf"));
    tab.selected.insert(format!("{DIR}/notes.md"));
}

/// The folder is still being read.
pub fn loading(state: &mut State) {
    let tab = tab_mut(state);
    tab.set_entries(Vec::new());
    tab.load = Load::Loading;
}

/// The folder has nothing in it.
pub fn empty(state: &mut State) {
    state.transfers.clear();
    let tab = tab_mut(state);
    tab.set_entries(Vec::new());
}

/// The account may not read the folder.
pub fn denied(state: &mut State) {
    let tab = tab_mut(state);
    tab.set_entries(Vec::new());
    tab.load = Load::Failed(LoadFailure {
        kind: SftpErrorKind::PermissionDenied,
        words: "permission denied".into(),
    });
}

/// The connection dropped.
pub fn lost(state: &mut State) {
    let tab = tab_mut(state);
    tab.set_entries(Vec::new());
    tab.load = Load::Failed(LoadFailure {
        kind: SftpErrorKind::ConnectionLost,
        words: "the connection was lost".into(),
    });
}

/// The menu of one file.
pub fn entry_menu(state: &mut State) {
    let id = state.sftp_tabs[0].id;
    state.sftp_entry_actions(id, format!("{DIR}/nginx.conf"));
}

/// Deleting a folder asks first.
pub fn delete_question(state: &mut State) {
    state.ask_confirm(
        Confirm::new(
            "Delete backups?",
            "1,204 items inside will be deleted from the server too. This can't be undone.",
            "Delete",
            |_, _| {},
        )
        .danger(),
    );
}

/// The folder's own menu.
pub fn folder_menu(state: &mut State) {
    let id = state.sftp_tabs[0].id;
    state.sftp_folder_actions(id);
}

/// A text file open in the editor.
pub fn preview_text(state: &mut State) {
    let host_id = state.sftp_tabs[0].host_id;
    let text = "server {\n    listen 443 ssl http2;\n    server_name storage.lan;\n\n    root /srv/www;\n    index index.html;\n\n    location /api/ {\n        proxy_pass http://127.0.0.1:8080;\n    }\n}\n";
    state.edits.sftp_editor = hobel::TextEdit::new(text);
    state.files.preview = Some(Preview {
        tab_id: state.sftp_tabs[0].id,
        host_id,
        name: "nginx.conf".into(),
        path: format!("{DIR}/nginx.conf"),
        body: PreviewBody::Text { editable: true, truncated: false, original: text.replace("443", "80") },
        stamp: Some(openterm_ssh::sftp::FileStamp { size: 1924, modified: None }),
        mode: 0o644,
        saving: false,
    });
    state.open_page(Page::FilePreview);
}

/// A file that cannot be shown.
pub fn preview_binary(state: &mut State) {
    preview_text(state);
    if let Some(p) = state.files.preview.as_mut() {
        p.name = "site-backup.tar.gz".into();
        p.path = format!("{DIR}/site-backup.tar.gz");
        p.body = PreviewBody::Binary("gzip archive");
        p.stamp = Some(openterm_ssh::sftp::FileStamp { size: 312_000_000, modified: None });
        p.mode = 0o640;
    }
}

/// The page that lists transfers.
pub fn transfers_page(state: &mut State) {
    state.open_page(Page::Transfers);
}

/// Files waiting to be pasted.
pub fn pasting(state: &mut State) {
    let host_id = state.sftp_tabs[0].host_id;
    state.files.clipboard = Some(super::sftp_state::FileClipboard {
        host_id,
        paths: vec![format!("{DIR}/nginx.conf"), format!("{DIR}/notes.md")],
        cut: true,
    });
}

/// The question about a name that is taken.
pub fn upload_conflict(state: &mut State) {
    let host_id = state.sftp_tabs[0].host_id;
    state.sftp_upload_entries(
        host_id,
        None,
        vec![LocalEntry::File(std::sync::Arc::new(PathFile("nginx.conf".into())))],
    );
}
