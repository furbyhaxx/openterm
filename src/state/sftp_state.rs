//! What the file browser keeps: tabs with their listings, transfers, the open file and the
//! things remembered per device.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use hobel::{Image, ImageCache};
use openterm_ssh::sftp::{
    ConflictPolicy, FileStamp, ListingView, LocalEntry, LocalSink, PendingRow, Row, SftpErrorKind,
    SftpPool, TransferUpdate, arrange,
};
use openterm_ssh::{CancellationToken, SftpEntry, SshError, TransferDirection, TransferStatus};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Most folders remembered as recent, per host.
pub const RECENT_FOLDERS: usize = 8;

/// File browser memory that stays on this device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesLocal {
    /// Folders the user starred, per host.
    pub bookmarks: BTreeMap<Uuid, Vec<String>>,
    /// Folders opened last, newest first, per host.
    pub recent: BTreeMap<Uuid, Vec<String>>,
    /// The folder of the last save dialog, offered again next time.
    pub download_dir: Option<String>,
}

/// Why a folder could not be shown, in words the screen can use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadFailure {
    /// The cause, to pick the title and the way out.
    pub kind: SftpErrorKind,
    /// What went wrong, as a fragment such as `permission denied`.
    pub words: String,
}

impl LoadFailure {
    /// Sorts a connection or SFTP error.
    pub fn of(err: &SshError) -> Self {
        let (kind, words) = match err {
            SshError::Sftp(f) => (f.kind, f.words()),
            SshError::Closed => (SftpErrorKind::ConnectionLost, "the connection closed".to_owned()),
            SshError::AuthFailed { user, host } => {
                (SftpErrorKind::Other, format!("signing in as {user} on {host} failed"))
            }
            SshError::HostKeyRejected { host, .. } => {
                (SftpErrorKind::Other, format!("the host key of {host} was not accepted"))
            }
            SshError::HostKeyChanged { host, .. } => (
                SftpErrorKind::Other,
                format!("the host key of {host} changed since you last connected"),
            ),
            SshError::SignInCancelled => (SftpErrorKind::Cancelled, "sign-in was cancelled".to_owned()),
            SshError::Ssh(text) => (openterm_ssh::sftp::classify_text(text), text.clone()),
            SshError::Io(e) => (openterm_ssh::sftp::classify_text(&e.to_string()), e.to_string()),
            SshError::Core(e) => (SftpErrorKind::Other, e.to_string()),
        };
        Self { kind, words }
    }

    /// A new connection may fix it.
    pub fn is_retryable(&self) -> bool {
        self.kind.is_retryable()
    }
}

/// What a tab shows in place of its list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Load {
    /// Waiting for the server.
    Loading,
    /// The list is current.
    Ready,
    /// The folder could not be read.
    Failed(LoadFailure),
}

/// The rows of one view of a folder, kept until something they depend on changes.
#[derive(Default)]
pub struct Arranged {
    entries_rev: u64,
    pending: Vec<PendingRow>,
    view: ListingView,
    rows: Rc<Vec<Row>>,
    version: u64,
    built: bool,
}

/// One open host in the file browser.
pub struct SftpTab {
    /// Identifies the tab.
    pub id: Uuid,
    /// The host it browses.
    pub host_id: Uuid,
    /// The host's name.
    pub title: String,
    /// The folder shown, or being opened.
    pub current_path: String,
    /// Whether the list is current, loading or failed.
    pub load: Load,
    /// What the server listed, unsorted.
    pub entries: Vec<SftpEntry>,
    /// Bumped whenever `entries` changes.
    pub entries_rev: u64,
    /// Order and hidden files; the filter text lives in the text field.
    pub view: ListingView,
    /// The filter field is open.
    pub filter_open: bool,
    /// Taps select rows instead of opening them.
    pub selecting: bool,
    /// Paths of the selected rows.
    pub selected: BTreeSet<String>,
    /// Folders visited before this one, oldest first.
    pub back: Vec<String>,
    /// A slow operation in progress, in words.
    pub busy: Option<String>,
    /// Answers older than this are stale.
    pub generation: u64,
    arranged: RefCell<Arranged>,
}

impl SftpTab {
    /// A tab that starts loading `path`.
    pub fn new(host_id: Uuid, title: String, path: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            host_id,
            title,
            current_path: path,
            load: Load::Loading,
            entries: Vec::new(),
            entries_rev: 0,
            view: ListingView::default(),
            filter_open: false,
            selecting: false,
            selected: BTreeSet::new(),
            back: Vec::new(),
            busy: None,
            generation: 0,
            arranged: RefCell::new(Arranged::default()),
        }
    }

    /// Replaces the listing.
    pub fn set_entries(&mut self, entries: Vec<SftpEntry>) {
        self.entries = entries;
        self.entries_rev += 1;
    }

    /// The rows to show: the listing ordered and filtered, with the uploads that are on their
    /// way into this folder. The number changes whenever the rows do.
    pub fn rows(&self, pending: &[PendingRow], filter: &str) -> (Rc<Vec<Row>>, u64) {
        let mut view = self.view.clone();
        view.filter = filter.trim().to_owned();
        let mut cache = self.arranged.borrow_mut();
        if !cache.built
            || cache.entries_rev != self.entries_rev
            || cache.view != view
            || cache.pending != pending
        {
            cache.rows = Rc::new(arrange(&self.entries, pending, &self.current_path, &view));
            cache.entries_rev = self.entries_rev;
            cache.view = view;
            cache.pending = pending.to_vec();
            cache.version += 1;
            cache.built = true;
        }
        (Rc::clone(&cache.rows), cache.version)
    }

    /// The listed entry at `path`.
    pub fn entry(&self, path: &str) -> Option<&SftpEntry> {
        self.entries.iter().find(|e| e.path == path)
    }
}

/// How a transfer is started again.
#[derive(Clone)]
pub enum RetrySpec {
    /// Send `source` into `remote_dir`.
    Upload {
        /// What to send.
        source: LocalEntry,
        /// The folder it lands in.
        remote_dir: String,
        /// What to do with a name that is taken.
        policy: ConflictPolicy,
    },
    /// Fetch `remote_path`.
    Download {
        /// The remote file or folder.
        remote_path: String,
        /// Where it goes.
        dest: LocalDest,
        /// What to do with a name that is taken.
        policy: ConflictPolicy,
    },
}

/// Where a download writes.
#[derive(Clone)]
pub enum LocalDest {
    /// Exactly this file.
    File(std::path::PathBuf),
    /// A file the user chose in a save dialog.
    Stream(Arc<dyn LocalSink>),
    /// Into this folder under the remote name.
    Dir(std::path::PathBuf),
}

/// One upload or download, running or finished.
#[derive(Clone)]
pub struct TransferProgress {
    /// Identifies the transfer.
    pub id: Uuid,
    /// The host it belongs to.
    pub host_id: Uuid,
    /// The host's name.
    pub host_label: String,
    /// Which way the data moves.
    pub direction: TransferDirection,
    /// The file or folder name.
    pub name: String,
    /// A folder is transferred.
    pub is_dir: bool,
    /// The remote folder an upload lands in, or the folder a download comes from.
    pub remote_dir: String,
    /// Where the transfer stands.
    pub status: TransferStatus,
    /// The latest numbers.
    pub update: TransferUpdate,
    /// Where the data ended up, once done.
    pub final_path: Option<String>,
    /// Files left alone because their name was taken.
    pub skipped: u32,
    /// Server files of an interrupted transfer that could not be removed.
    pub leftovers: usize,
    /// Stops the transfer.
    pub cancel: CancellationToken,
    /// How to run it again.
    pub retry: RetrySpec,
    /// When it ended.
    pub finished_at: Option<DateTime<Utc>>,
}

impl TransferProgress {
    /// Waiting or moving data.
    pub fn is_active(&self) -> bool {
        matches!(self.status, TransferStatus::Queued | TransferStatus::Running)
    }

    /// Progress from 0 to 1, or `None` while the size is still unknown.
    pub fn fraction(&self) -> Option<f32> {
        let total = self.update.total_bytes;
        (total > 0).then(|| (self.update.bytes_done as f32 / total as f32).clamp(0.0, 1.0))
    }
}

/// Files copied or cut in one tab, waiting for a folder to be pasted into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileClipboard {
    /// The host the paths belong to.
    pub host_id: Uuid,
    /// The files and folders.
    pub paths: Vec<String>,
    /// Moving them rather than copying.
    pub cut: bool,
}

/// What an opened file shows.
#[derive(Clone)]
pub enum PreviewBody {
    /// Waiting for the server.
    Loading,
    /// The file could not be opened.
    Failed(String),
    /// Text, edited in the editor field.
    Text {
        /// Saving is possible.
        editable: bool,
        /// Only the beginning of a larger file.
        truncated: bool,
        /// The text as the server has it, to tell edits from no edits.
        original: String,
    },
    /// A picture.
    Image(Image),
    /// Something to download instead of show.
    Binary(&'static str),
}

/// The file on the preview page.
#[derive(Clone)]
pub struct Preview {
    /// The tab it was opened from.
    pub tab_id: Uuid,
    /// The host it lives on.
    pub host_id: Uuid,
    /// Its name.
    pub name: String,
    /// Its path, links resolved once opened.
    pub path: String,
    /// What it shows.
    pub body: PreviewBody,
    /// State of the file when it was opened.
    pub stamp: Option<FileStamp>,
    /// Permission bits.
    pub mode: u32,
    /// A save is under way.
    pub saving: bool,
}

/// The file browser's state next to the tabs and transfers every screen reads.
#[derive(Default)]
pub struct Files {
    /// One SFTP connection per host, shared by its tabs and transfers.
    pub pools: HashMap<Uuid, Arc<SftpPool>>,
    /// The file on the preview page.
    pub preview: Option<Preview>,
    /// Files waiting to be pasted.
    pub clipboard: Option<FileClipboard>,
    /// Decodes preview pictures.
    pub images: Option<Arc<ImageCache>>,
}
