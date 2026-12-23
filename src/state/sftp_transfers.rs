//! Uploads and downloads: choosing the local side, the queue, progress, cancel and retry.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use hobel::{FileDialogOptions, FileHandle, FolderEntry, FolderHandle, ShareFile, ShareRequest, Tx};
use openterm_ssh::sftp::{
    ConflictPolicy, DownloadDest, DownloadRequest, LocalDir, LocalEntry, LocalFile, LocalSink, PathDir,
    PathFile, TransferControl, TransferSummary, TransferUpdate, UploadRequest, base_name, download,
    parent_path, upload,
};
use openterm_ssh::{CancellationToken, SftpEntry, TransferDirection, TransferStatus};
use uuid::Uuid;

use super::overlays::{PickItem, Picker};
use super::sftp_format::{is_probably_text, mime_of, size_label};
use super::sftp_state::{LoadFailure, LocalDest, RetrySpec, TransferProgress};
use super::State;

/// Transfers that move data at the same time; the rest wait their turn.
const PARALLEL: usize = 3;
/// Largest file the share sheet is given, since it takes the bytes in memory.
const SHARE_MAX_BYTES: usize = 25 * 1024 * 1024;

/// A local file that sits behind a document provider rather than a path.
struct HandleFile(FileHandle);

impl LocalFile for HandleFile {
    fn name(&self) -> String {
        self.0.name().to_owned()
    }

    fn size(&self) -> Option<u64> {
        self.0.size()
    }

    fn modified(&self) -> Option<u32> {
        self.0.modified_ms().and_then(|ms| u32::try_from(ms / 1000).ok())
    }

    fn open_read(&self) -> io::Result<Box<dyn Read + Send>> {
        self.0.reader()
    }
}

/// A picked folder that sits behind a document provider rather than a path.
struct HandleDir(FolderHandle);

impl LocalDir for HandleDir {
    fn name(&self) -> String {
        self.0.name().to_owned()
    }

    fn entries(&self) -> io::Result<Vec<LocalEntry>> {
        Ok(self
            .0
            .list_entries()?
            .into_iter()
            .map(|child| match child {
                FolderEntry::File(file) => local_file(&file),
                FolderEntry::Folder(folder) => local_folder(&folder),
            })
            .collect())
    }
}

/// A file the user chose in a save dialog that has no path.
struct HandleSink(FileHandle);

impl LocalSink for HandleSink {
    fn open_write(&self) -> io::Result<Box<dyn Write + Send>> {
        self.0.writer()
    }
}

fn local_file(file: &FileHandle) -> LocalEntry {
    match file.path() {
        Some(path) => LocalEntry::File(Arc::new(PathFile(path.to_owned()))),
        None => LocalEntry::File(Arc::new(HandleFile(file.clone()))),
    }
}

fn local_folder(folder: &FolderHandle) -> LocalEntry {
    match folder.path() {
        Some(path) => LocalEntry::Dir(Arc::new(PathDir(path.to_owned()))),
        None => LocalEntry::Dir(Arc::new(HandleDir(folder.clone()))),
    }
}

fn entry_name(entry: &LocalEntry) -> (String, bool) {
    match entry {
        LocalEntry::File(f) => (f.name(), false),
        LocalEntry::Dir(d) => (d.name(), true),
    }
}

/// Whether the device can write into a folder it picked; Android's document picker cannot.
const FOLDER_DOWNLOADS: bool = !cfg!(target_os = "android");

impl State {
    /// Opens the file picker and uploads what was chosen into `remote_dir`, or into the folder
    /// of the host's tab.
    pub fn pick_and_upload(&mut self, host_id: Uuid, remote_dir: Option<String>, tx: &mut Tx) {
        tx.pick_files(
            FileDialogOptions {
                title: "Upload files".into(),
                ..FileDialogOptions::default()
            },
            move |state: &mut State, answer, _| match answer {
                Ok(Some(files)) => {
                    let entries = files.iter().map(local_file).collect();
                    state.sftp_upload_entries(host_id, remote_dir, entries);
                }
                Ok(None) => {}
                Err(e) => state.notify_error(format!("The file picker failed: {e}.")),
            },
        );
    }

    /// Opens the folder picker and uploads the folder with everything in it.
    pub fn pick_and_upload_folder(&mut self, host_id: Uuid, remote_dir: Option<String>, tx: &mut Tx) {
        tx.pick_folder(
            FileDialogOptions {
                title: "Upload a folder".into(),
                ..FileDialogOptions::default()
            },
            move |state: &mut State, folder, _| {
                if let Some(folder) = folder {
                    state.sftp_upload_entries(host_id, remote_dir, vec![local_folder(&folder)]);
                }
            },
        );
    }

    /// Uploads paths dropped on the window.
    pub fn sftp_upload_paths(&mut self, host_id: Uuid, paths: &[PathBuf]) {
        let entries = paths
            .iter()
            .map(|p| {
                if p.is_dir() {
                    LocalEntry::Dir(Arc::new(PathDir(p.clone())))
                } else {
                    LocalEntry::File(Arc::new(PathFile(p.clone())))
                }
            })
            .collect();
        self.sftp_upload_entries(host_id, None, entries);
    }

    /// Where an upload for `host_id` lands when nobody said: the folder on screen, else the
    /// host's start folder.
    fn upload_target(&self, host_id: Uuid, remote_dir: Option<String>) -> String {
        remote_dir
            .or_else(|| {
                self.sftp_tabs
                    .iter()
                    .find(|t| t.host_id == host_id)
                    .map(|t| t.current_path.clone())
            })
            .or_else(|| {
                self.vault
                    .hosts
                    .iter()
                    .find(|h| h.id == host_id)
                    .and_then(|h| h.default_sftp_path.clone())
                    .filter(|p| !p.is_empty())
            })
            .unwrap_or_else(|| ".".into())
    }

    /// Queues the uploads, asking first when a name in the folder is taken.
    pub fn sftp_upload_entries(&mut self, host_id: Uuid, remote_dir: Option<String>, entries: Vec<LocalEntry>) {
        if entries.is_empty() {
            return;
        }
        let dir = self.upload_target(host_id, remote_dir);
        let taken: Vec<String> = self
            .sftp_tabs
            .iter()
            .filter(|t| t.host_id == host_id && t.current_path == dir)
            .flat_map(|t| t.entries.iter().map(|e| e.name.clone()))
            .collect();
        let clashes: Vec<String> = entries
            .iter()
            .map(|e| entry_name(e).0)
            .filter(|name| taken.contains(name))
            .collect();
        if clashes.is_empty() {
            self.queue_uploads(host_id, &dir, entries, ConflictPolicy::KeepBoth);
            return;
        }
        let title = match clashes.as_slice() {
            [one] => format!("{one} is already in this folder"),
            many => format!("{} of these are already in this folder", many.len()),
        };
        let picker = Picker::new(
            title,
            vec![
                PickItem::new("replace", "Replace").detail("Overwrite what is on the server"),
                PickItem::new("both", "Keep both").detail("Add a number to the new name"),
                PickItem::new("skip", "Skip").detail("Don't upload the ones that exist"),
            ],
            move |state, id, _| {
                let policy = match id {
                    "replace" => ConflictPolicy::Replace,
                    "skip" => ConflictPolicy::Skip,
                    _ => ConflictPolicy::KeepBoth,
                };
                state.queue_uploads(host_id, &dir, entries.clone(), policy);
            },
        );
        self.open_picker(picker);
    }

    fn queue_uploads(&mut self, host_id: Uuid, dir: &str, entries: Vec<LocalEntry>, policy: ConflictPolicy) {
        for source in entries {
            let (name, is_dir) = entry_name(&source);
            let size = match &source {
                LocalEntry::File(f) => f.size().unwrap_or(0),
                LocalEntry::Dir(_) => 0,
            };
            let retry = RetrySpec::Upload { source, remote_dir: dir.to_owned(), policy };
            self.enqueue_transfer(host_id, name, is_dir, dir.to_owned(), size, retry);
        }
        self.pump_transfers();
    }

    fn enqueue_transfer(
        &mut self,
        host_id: Uuid,
        name: String,
        is_dir: bool,
        remote_dir: String,
        size: u64,
        retry: RetrySpec,
    ) {
        let direction = match retry {
            RetrySpec::Upload { .. } => TransferDirection::Upload,
            RetrySpec::Download { .. } => TransferDirection::Download,
        };
        let host_label = self
            .vault
            .hosts
            .iter()
            .find(|h| h.id == host_id)
            .map(|h| h.label.clone())
            .unwrap_or_default();
        self.transfers.push(TransferProgress {
            id: Uuid::new_v4(),
            host_id,
            host_label,
            direction,
            name,
            is_dir,
            remote_dir,
            status: TransferStatus::Queued,
            update: TransferUpdate { total_bytes: size, ..TransferUpdate::default() },
            final_path: None,
            skipped: 0,
            leftovers: 0,
            cancel: CancellationToken::new(),
            retry,
            finished_at: None,
        });
    }

    /// Starts queued transfers while fewer than the allowed number run.
    fn pump_transfers(&mut self) {
        let running = self
            .transfers
            .iter()
            .filter(|t| t.status == TransferStatus::Running)
            .count();
        let room = PARALLEL.saturating_sub(running);
        let next: Vec<Uuid> = self
            .transfers
            .iter()
            .filter(|t| t.status == TransferStatus::Queued)
            .take(room)
            .map(|t| t.id)
            .collect();
        for id in next {
            self.start_transfer(id);
        }
    }

    fn start_transfer(&mut self, id: Uuid) {
        let Some(transfer) = self.transfers.iter_mut().find(|t| t.id == id) else {
            return;
        };
        let (Some(handle), host_id) = (self.handle.clone(), transfer.host_id) else {
            return;
        };
        transfer.status = TransferStatus::Running;
        let cancel = transfer.cancel.clone();
        let retry = transfer.retry.clone();
        let on_update = {
            let handle = handle.clone();
            Arc::new(move |update: TransferUpdate| {
                handle.update(move |state, _| state.transfer_progress(id, update));
            })
        };
        self.sftp_run(
            host_id,
            id,
            false,
            move |client| {
                let control = TransferControl { cancel: cancel.clone(), on_update: on_update.clone() };
                let retry = retry.clone();
                let signal = cancel.clone();
                async move {
                    let _service = crate::session_service::transfer(move || signal.cancel());
                    Ok(match retry {
                        RetrySpec::Upload { source, remote_dir, policy } => {
                            upload(&client, UploadRequest { source, remote_dir, policy }, control).await
                        }
                        RetrySpec::Download { remote_path, dest, policy } => {
                            let dest = match dest {
                                LocalDest::File(path) => DownloadDest::File(path),
                                LocalDest::Stream(sink) => DownloadDest::Stream(sink),
                                LocalDest::Dir(path) => DownloadDest::Dir(path),
                            };
                            download(&client, DownloadRequest { remote_path, dest, policy }, control).await
                        }
                    })
                }
            },
            move |state, _, result| state.transfer_finished(id, result),
        );
    }

    pub(super) fn transfer_progress(&mut self, id: Uuid, update: TransferUpdate) {
        if let Some(t) = self.transfers.iter_mut().find(|t| t.id == id && t.is_active()) {
            t.update = update;
        }
    }

    pub(super) fn transfer_finished(
        &mut self,
        id: Uuid,
        result: Result<Result<TransferSummary, openterm_ssh::sftp::TransferFailure>, openterm_ssh::SshError>,
    ) {
        let Some(t) = self.transfers.iter_mut().find(|t| t.id == id) else {
            return;
        };
        t.finished_at = Some(Utc::now());
        let (name, direction, host_id, remote_dir) = (t.name.clone(), t.direction, t.host_id, t.remote_dir.clone());
        let verb = if direction == TransferDirection::Upload { "upload" } else { "download" };
        let mut failed = None;
        match result {
            Ok(Ok(summary)) => {
                t.status = TransferStatus::Done;
                t.update.bytes_done = summary.bytes;
                t.update.total_bytes = t.update.total_bytes.max(summary.bytes);
                t.skipped = summary.skipped;
                t.final_path = Some(summary.final_path.clone()).filter(|p| !p.is_empty());
            }
            Ok(Err(failure)) if failure.failure.kind == openterm_ssh::sftp::SftpErrorKind::Cancelled => {
                t.status = TransferStatus::Cancelled;
                t.leftovers = failure.leftover_remote.len();
            }
            Ok(Err(failure)) => {
                let words = failure.failure.words();
                t.leftovers = failure.leftover_remote.len();
                t.status = TransferStatus::Failed(words.clone());
                failed = Some(words);
            }
            Err(e) => {
                let words = LoadFailure::of(&e).words;
                t.status = TransferStatus::Failed(words.clone());
                failed = Some(words);
            }
        }
        let status = t.status.clone();
        let skipped = t.skipped;
        let final_path = t.final_path.clone();
        match (status, failed) {
            (TransferStatus::Done, _) if skipped > 0 && final_path.is_none() => {
                self.notify(format!("{name} was already there, so it was skipped."));
            }
            (TransferStatus::Done, _) => self.transfers_unsaid.push((direction, name)),
            (_, Some(words)) => self.notify_action(
                format!("Couldn't {verb} {name}: {words}."),
                "Retry",
                move |state, _| state.transfer_retry(id),
            ),
            _ => {}
        }
        if direction == TransferDirection::Upload {
            let reload: Vec<Uuid> = self
                .sftp_tabs
                .iter()
                .filter(|t| t.host_id == host_id && t.current_path == remote_dir)
                .map(|t| t.id)
                .collect();
            for tab in reload {
                self.sftp_reload(tab);
            }
        }
        self.tell_finished_transfers();
        self.pump_transfers();
    }

    /// Says once what arrived, when nothing is left to move.
    fn tell_finished_transfers(&mut self) {
        if self.transfers.iter().any(TransferProgress::is_active) {
            return;
        }
        let done = std::mem::take(&mut self.transfers_unsaid);
        let verb = |direction| if direction == TransferDirection::Upload { "Uploaded" } else { "Downloaded" };
        match done.as_slice() {
            [] => {}
            [(direction, name)] => self.notify_success(format!("{} {name}.", verb(*direction))),
            [(first, _), rest @ ..] if rest.iter().all(|(d, _)| d == first) => {
                self.notify_success(format!("{} {} items.", verb(*first), done.len()));
            }
            _ => self.notify_success(format!("{} transfers finished.", done.len())),
        }
    }

    /// Stops a transfer that waits or runs.
    pub fn transfer_cancel(&mut self, id: Uuid) {
        let Some(t) = self.transfers.iter_mut().find(|t| t.id == id) else {
            return;
        };
        t.cancel.cancel();
        if t.status == TransferStatus::Queued {
            t.status = TransferStatus::Cancelled;
            t.finished_at = Some(Utc::now());
            self.tell_finished_transfers();
        }
    }

    /// Runs a failed or cancelled transfer again from the start.
    pub fn transfer_retry(&mut self, id: Uuid) {
        let Some(t) = self.transfers.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if t.is_active() {
            return;
        }
        t.cancel = CancellationToken::new();
        t.status = TransferStatus::Queued;
        t.update = TransferUpdate { total_bytes: t.update.total_bytes, ..TransferUpdate::default() };
        t.finished_at = None;
        t.final_path = None;
        self.pump_transfers();
    }

    /// Takes finished transfers off the list.
    pub fn transfers_clear_finished(&mut self) {
        self.transfers.retain(|t| t.is_active());
    }

    /// Stops everything that is waiting or running.
    pub fn transfers_cancel_all(&mut self) {
        let ids: Vec<Uuid> = self.transfers.iter().filter(|t| t.is_active()).map(|t| t.id).collect();
        for id in ids {
            self.transfer_cancel(id);
        }
    }

    /// Downloads the entries at `paths`. A file goes where a save dialog says; folders and
    /// several items go into one folder the user picks.
    pub fn sftp_download_paths(&mut self, tab_id: Uuid, paths: Vec<String>, tx: &mut Tx) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let host_id = tab.host_id;
        let entries: VecDeque<SftpEntry> = paths.iter().filter_map(|p| tab.entry(p).cloned()).collect();
        self.sftp_clear_selection(tab_id);
        match entries.len() {
            0 => {}
            1 if !entries[0].is_dir => self.save_next(host_id, entries, tx),
            _ if FOLDER_DOWNLOADS => self.download_into_folder(host_id, entries.into(), tx),
            _ => {
                let (files, folders): (Vec<_>, Vec<_>) = entries.into_iter().partition(|e| !e.is_dir);
                if !folders.is_empty() {
                    self.notify_error(
                        "Folders can't be saved on this device yet. Open the folder and download its files.",
                    );
                }
                self.save_next(host_id, files.into(), tx);
            }
        }
    }

    /// One save dialog per file, in turn.
    fn save_next(&mut self, host_id: Uuid, mut queue: VecDeque<SftpEntry>, tx: &mut Tx) {
        let Some(entry) = queue.pop_front() else {
            return;
        };
        let directory = self.local.files.download_dir.clone().map(PathBuf::from);
        let options = FileDialogOptions {
            title: format!("Save {}", entry.name),
            file_name: Some(entry.name.clone()),
            directory,
            ..FileDialogOptions::default()
        };
        tx.pick_save_file(options, move |state: &mut State, answer, tx| {
            match answer {
                Ok(Some(file)) => {
                    let dest = match file.path() {
                        Some(path) => {
                            state.remember_download_dir(path.parent().map(PathBuf::from));
                            LocalDest::File(path.to_owned())
                        }
                        None => LocalDest::Stream(Arc::new(HandleSink(file))),
                    };
                    state.queue_download(host_id, &entry, dest, ConflictPolicy::Replace);
                }
                Ok(None) => return,
                Err(e) => {
                    state.notify_error(format!("The save dialog failed: {e}."));
                    return;
                }
            }
            state.save_next(host_id, queue, tx);
        });
    }

    fn download_into_folder(&mut self, host_id: Uuid, entries: Vec<SftpEntry>, tx: &mut Tx) {
        let directory = self.local.files.download_dir.clone().map(PathBuf::from);
        let options = FileDialogOptions {
            title: "Save into folder".into(),
            directory,
            ..FileDialogOptions::default()
        };
        tx.pick_folder(options, move |state: &mut State, folder, _| {
            let Some(path) = folder.and_then(|f| f.path().map(PathBuf::from)) else {
                return;
            };
            state.remember_download_dir(Some(path.clone()));
            for entry in entries {
                state.queue_download(host_id, &entry, LocalDest::Dir(path.clone()), ConflictPolicy::KeepBoth);
            }
        });
    }

    fn remember_download_dir(&mut self, dir: Option<PathBuf>) {
        if let Some(dir) = dir {
            self.local.files.download_dir = Some(dir.to_string_lossy().into_owned());
            self.save_local();
        }
    }

    pub(super) fn queue_download(&mut self, host_id: Uuid, entry: &SftpEntry, dest: LocalDest, policy: ConflictPolicy) {
        let retry = RetrySpec::Download { remote_path: entry.path.clone(), dest, policy };
        self.enqueue_transfer(host_id, entry.name.clone(), entry.is_dir, parent_path(&entry.path), entry.size, retry);
        self.pump_transfers();
    }

    /// Downloads a remote file by path, for pages that hold only the path.
    pub fn sftp_download_file_to_dialog(&mut self, host_id: Uuid, path: &str, tx: &mut Tx) {
        let entry = SftpEntry {
            name: base_name(path).to_owned(),
            path: path.to_owned(),
            is_dir: false,
            is_symlink: false,
            link_broken: false,
            size: 0,
            permissions: 0o644,
            modified: None,
        };
        self.save_next(host_id, VecDeque::from([entry]), tx);
    }

    /// Hands a file to the system share sheet.
    pub fn sftp_share(&mut self, tab_id: Uuid, path: String, tx: &mut Tx) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let host_id = tab.host_id;
        let size = tab.entry(&path).map_or(0, |e| e.size);
        self.sftp_share_path(host_id, tab_id, path, size, tx);
    }

    /// Hands the file at `path` to the system share sheet.
    pub fn sftp_share_path(&mut self, host_id: Uuid, conn_id: Uuid, path: String, size: u64, _tx: &mut Tx) {
        let name = base_name(&path).to_owned();
        if usize::try_from(size).map_or(true, |s| s > SHARE_MAX_BYTES) {
            self.notify_error(format!(
                "{name} is {}, too large to share. Download it instead.",
                size_label(size)
            ));
            return;
        }
        self.notify(format!("Getting {name} ready to share."));
        self.sftp_run(
            host_id,
            conn_id,
            true,
            move |client| {
                let path = path.clone();
                async move { client.read_bytes_capped(&path, SHARE_MAX_BYTES).await }
            },
            move |state, tx, result| match result {
                Ok((bytes, false)) => {
                    let mime = if is_probably_text(&name) && mime_of(&name) == "application/octet-stream" {
                        "text/plain"
                    } else {
                        mime_of(&name)
                    };
                    tx.share(ShareRequest::text(String::new()).file(ShareFile::from_bytes(name, mime, bytes)));
                }
                Ok((_, true)) => state.notify_error(format!("{name} is too large to share. Download it instead.")),
                Err(e) => state.notify_error(format!("Couldn't get {name}: {}.", LoadFailure::of(&e).words)),
            },
        );
    }
}
