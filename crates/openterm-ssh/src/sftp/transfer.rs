//! Streamed uploads and downloads of files and folders.
//!
//! Data flows through bounded buffers with many requests in flight, so memory stays flat for
//! any size. A file is written under a hidden temporary name next to its target and renamed
//! when complete, so an interrupted transfer never looks like a finished file. Cancelling or
//! failing removes the temporary files again.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join_all;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use super::error::failure_of;
use super::local::{CHUNK, ChunkWriter, LocalDir, LocalEntry, LocalFile, LocalSink, create_private, read_chunks};
use super::meter::{Meter, RateEstimator, TransferUpdate};
use super::ops::Probe;
use super::{SftpClient, SftpEntry, SftpErrorKind, SftpFailure, base_name, is_part_name, join_path, keep_both_name, parent_path, part_name, short_id};

/// How many files of one folder move at the same time.
const FOLDER_CONCURRENCY: usize = 4;
/// How often progress is reported: ten times a second.
const TICK: Duration = Duration::from_millis(100);
/// How long cleaning up one temporary file may take before the connection counts as dead.
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
/// Deepest folder level a transfer walks into; guards against loops through bind mounts.
const MAX_DEPTH: usize = 48;

/// What to do when the target name is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConflictPolicy {
    /// Stop with [`SftpErrorKind::AlreadyExists`] so the user can choose.
    Fail,
    /// Replace the existing file; a folder merges into the existing one.
    Replace,
    /// Use a free name such as `report (2).pdf`.
    KeepBoth,
    /// Leave the existing one and move nothing.
    Skip,
}

/// What a caller hands to a transfer: a way to stop it and a way to hear about it.
#[derive(Clone)]
pub struct TransferControl {
    /// Cancelling stops the transfer at once and removes its temporary files.
    pub cancel: CancellationToken,
    /// Called about ten times a second with the current numbers, and once at the end.
    pub on_update: Arc<dyn Fn(TransferUpdate) + Send + Sync>,
}

/// A transfer that did not finish.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferFailure {
    /// Why. [`SftpErrorKind::Cancelled`] when the user stopped it.
    pub failure: SftpFailure,
    /// Temporary files on the server that could not be removed because the connection was
    /// gone. They are hidden from listings; the next successful connection may delete them.
    pub leftover_remote: Vec<String>,
}

/// What a finished transfer did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferSummary {
    /// Bytes moved.
    pub bytes: u64,
    /// Files moved.
    pub files: u32,
    /// Files left alone because [`ConflictPolicy::Skip`] found their name taken.
    pub skipped: u32,
    /// Where the data ended up: a remote path for uploads, a local one for downloads. Empty
    /// for a download into a stream.
    pub final_path: String,
}

/// An upload of one file or folder.
pub struct UploadRequest {
    /// What to upload.
    pub source: LocalEntry,
    /// The remote folder it goes into, under the source's own name.
    pub remote_dir: String,
    /// What to do when that name is taken.
    pub policy: ConflictPolicy,
}

/// Where a download writes.
pub enum DownloadDest {
    /// Exactly this file.
    File(PathBuf),
    /// A stream the user already chose and confirmed (a document from a save dialog).
    Stream(Arc<dyn LocalSink>),
    /// Into this folder under the remote name; a remote folder becomes a folder.
    Dir(PathBuf),
}

/// A download of one remote file or folder.
pub struct DownloadRequest {
    /// The remote path.
    pub remote_path: String,
    /// Where it goes.
    pub dest: DownloadDest,
    /// What to do when the local name is taken.
    pub policy: ConflictPolicy,
}

#[derive(Clone)]
struct Ctx {
    client: Arc<SftpClient>,
    meter: Arc<Meter>,
}

#[derive(Default)]
struct FileDone {
    bytes: u64,
    skipped: bool,
    final_path: String,
}

type Step<T> = Result<T, SftpFailure>;

/// Uploads a file or folder. See the module docs for what happens on cancel and failure.
pub async fn upload(
    client: &Arc<SftpClient>,
    request: UploadRequest,
    control: TransferControl,
) -> Result<TransferSummary, TransferFailure> {
    let ctx = Ctx { client: Arc::clone(client), meter: Arc::default() };
    let work = run_upload(ctx.clone(), request);
    finish(&ctx, &control, work).await
}

/// Downloads a file or folder. See the module docs for what happens on cancel and failure.
pub async fn download(
    client: &Arc<SftpClient>,
    request: DownloadRequest,
    control: TransferControl,
) -> Result<TransferSummary, TransferFailure> {
    let ctx = Ctx { client: Arc::clone(client), meter: Arc::default() };
    let work = run_download(ctx.clone(), request);
    finish(&ctx, &control, work).await
}

async fn finish(
    ctx: &Ctx,
    control: &TransferControl,
    work: impl Future<Output = Step<TransferSummary>>,
) -> Result<TransferSummary, TransferFailure> {
    let result = drive(&ctx.meter, control, work).await;
    let leftover_remote = clean_parts(&ctx.client, &ctx.meter).await;
    result.map_err(|failure| TransferFailure { failure, leftover_remote })
}

/// Runs `work`, reporting progress on a timer, until it ends or the transfer is cancelled.
async fn drive<T>(meter: &Meter, control: &TransferControl, work: impl Future<Output = Step<T>>) -> Step<T> {
    tokio::pin!(work);
    let mut rate = RateEstimator::default();
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last = TransferUpdate::default();
    loop {
        tokio::select! {
            biased;
            () = control.cancel.cancelled() => return Err(SftpFailure::cancelled()),
            result = &mut work => {
                (control.on_update)(meter.snapshot(&rate));
                return result;
            }
            _ = ticker.tick() => {
                rate.push(std::time::Instant::now(), meter.bytes_done());
                let now = meter.snapshot(&rate);
                if now != last {
                    (control.on_update)(now.clone());
                    last = now;
                }
            }
        }
    }
}

/// Removes temporary files of a stopped transfer. Returns the remote ones that could not be
/// removed because the connection is gone.
async fn clean_parts(client: &SftpClient, meter: &Meter) -> Vec<String> {
    let mut leftover = Vec::new();
    let mut lost = false;
    for part in meter.take_remote_parts() {
        if lost {
            leftover.push(part);
            continue;
        }
        match tokio::time::timeout(CLEANUP_TIMEOUT, client.remove_file(&part)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                let failure = failure_of(e);
                if failure.kind != SftpErrorKind::NotFound {
                    lost = failure.kind == SftpErrorKind::ConnectionLost;
                    leftover.push(part);
                }
            }
            Err(_) => {
                lost = true;
                leftover.push(part);
            }
        }
    }
    for part in meter.take_local_parts() {
        let _ = tokio::fs::remove_file(part).await;
    }
    leftover
}

async fn blocking<T: Send + 'static>(job: impl FnOnce() -> io::Result<T> + Send + 'static) -> Step<T> {
    match tokio::task::spawn_blocking(job).await {
        Ok(result) => result.map_err(|e| SftpFailure::from_local_io(&e)),
        Err(e) => Err(SftpFailure::from_local_io(&io::Error::other(e))),
    }
}

fn exists_error(what: &str) -> SftpFailure {
    SftpFailure::remote(SftpErrorKind::AlreadyExists, what)
}

// ---------------------------------------------------------------------------------------------
// Upload

async fn run_upload(ctx: Ctx, request: UploadRequest) -> Step<TransferSummary> {
    match request.source {
        LocalEntry::File(file) => {
            ctx.meter.set_plan(1, file.size().unwrap_or(0));
            let target = join_path(&request.remote_dir, &file.name());
            ctx.meter.file_started(&file.name());
            let done = upload_file(&ctx, file, target, request.policy).await?;
            ctx.meter.file_finished();
            Ok(summary(&done))
        }
        LocalEntry::Dir(dir) => upload_dir(&ctx, dir, &request.remote_dir, request.policy).await,
    }
}

fn summary(done: &FileDone) -> TransferSummary {
    TransferSummary {
        bytes: done.bytes,
        files: u32::from(!done.skipped),
        skipped: u32::from(done.skipped),
        final_path: done.final_path.clone(),
    }
}

struct LocalTree {
    dirs: Vec<String>,
    files: Vec<(String, Arc<dyn LocalFile>)>,
}

async fn scan_local(root: Arc<dyn LocalDir>) -> Step<LocalTree> {
    blocking(move || {
        let mut tree = LocalTree { dirs: Vec::new(), files: Vec::new() };
        let mut stack = vec![(String::new(), root, 0usize)];
        while let Some((prefix, dir, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                continue;
            }
            for entry in dir.entries()? {
                match entry {
                    LocalEntry::File(file) => {
                        let rel = if prefix.is_empty() { file.name() } else { format!("{prefix}/{}", file.name()) };
                        tree.files.push((rel, file));
                    }
                    LocalEntry::Dir(sub) => {
                        let rel = if prefix.is_empty() { sub.name() } else { format!("{prefix}/{}", sub.name()) };
                        tree.dirs.push(rel.clone());
                        stack.push((rel, sub, depth + 1));
                    }
                }
            }
        }
        tree.dirs.sort();
        Ok(tree)
    })
    .await
}

async fn upload_dir(ctx: &Ctx, dir: Arc<dyn LocalDir>, remote_dir: &str, policy: ConflictPolicy) -> Step<TransferSummary> {
    let client = &ctx.client;
    ctx.meter.set_scanning(true);
    let tree = scan_local(dir.clone()).await?;
    let bytes: u64 = tree.files.iter().map(|(_, f)| f.size().unwrap_or(0)).sum();
    ctx.meter.set_plan(u32::try_from(tree.files.len()).unwrap_or(u32::MAX), bytes);
    ctx.meter.set_scanning(false);

    let mut root = join_path(remote_dir, &dir.name());
    if let Some(found) = client.lstat(&root).await.map_err(failure_of)? {
        let is_folder = if found.is_symlink {
            client.stat(&root).await.map_err(failure_of)?.is_some_and(|e| e.is_dir)
        } else {
            found.is_dir
        };
        if !is_folder {
            return Err(exists_error("a file with that name is in the way"));
        }
        match policy {
            ConflictPolicy::Fail => return Err(exists_error("a folder with that name exists")),
            ConflictPolicy::Skip => return Ok(TransferSummary { bytes: 0, files: 0, skipped: 1, final_path: root }),
            ConflictPolicy::KeepBoth => root = free_remote_name(client, &root).await?,
            ConflictPolicy::Replace => {}
        }
    }
    client.mkdir_p(&root).await.map_err(failure_of)?;
    for rel in &tree.dirs {
        let path = join_path(&root, rel);
        if let Err(e) = client.mkdir(&path).await {
            let failure = failure_of(e);
            if failure.kind != SftpErrorKind::AlreadyExists {
                return Err(failure);
            }
        }
    }

    let gate = Arc::new(Semaphore::new(FOLDER_CONCURRENCY));
    let mut tasks = JoinSet::new();
    for (rel, file) in tree.files {
        let (ctx, gate, target) = (ctx.clone(), Arc::clone(&gate), join_path(&root, &rel));
        tasks.spawn(async move {
            let _slot = gate.acquire().await.map_err(|_| SftpFailure::cancelled())?;
            ctx.meter.file_started(&rel);
            let done = upload_file(&ctx, file, target, ConflictPolicy::Replace).await?;
            ctx.meter.file_finished();
            Ok::<FileDone, SftpFailure>(done)
        });
    }
    let mut total = TransferSummary { bytes: 0, files: 0, skipped: 0, final_path: root };
    while let Some(joined) = tasks.join_next().await {
        let done = joined.map_err(|e| SftpFailure::from_local_io(&io::Error::other(e)))??;
        total.bytes += done.bytes;
        total.files += 1;
    }
    Ok(total)
}

/// The first `name (N)` next to `path` that nothing uses.
async fn free_remote_name(client: &SftpClient, path: &str) -> Step<String> {
    let parent = parent_path(path);
    let taken: Vec<String> = client
        .list_raw(&parent)
        .await
        .map_err(failure_of)?
        .into_iter()
        .map(|e| e.name)
        .collect();
    Ok(join_path(&parent, &keep_both_name(base_name(path), |n| taken.iter().any(|t| t == n))))
}

async fn upload_file(ctx: &Ctx, file: Arc<dyn LocalFile>, target: String, policy: ConflictPolicy) -> Step<FileDone> {
    let client = &ctx.client;
    let mut final_path = target;
    let mut replacing: Option<SftpEntry> = None;
    if let Some(found) = client.lstat(&final_path).await.map_err(failure_of)? {
        if found.is_dir && !found.is_symlink {
            return Err(exists_error("a folder with that name is in the way"));
        }
        match policy {
            ConflictPolicy::Fail => return Err(exists_error(&format!("{final_path} exists"))),
            ConflictPolicy::Skip => return Ok(FileDone { skipped: true, final_path, ..FileDone::default() }),
            ConflictPolicy::KeepBoth => final_path = free_remote_name(client, &final_path).await?,
            ConflictPolicy::Replace => replacing = Some(found),
        }
    }
    let mode = replacing
        .as_ref()
        .filter(|e| !e.is_symlink)
        .map(|e| e.mode() & 0o777)
        .or_else(|| file.mode())
        .unwrap_or(0o644);

    let parent = parent_path(&final_path);
    let part = join_path(&parent, &part_name(base_name(&final_path), &short_id()));
    let opener = Arc::clone(&file);
    let reader = blocking(move || opener.open_read()).await?;
    let mut chunks = read_chunks(reader);

    let private = FileAttributes { permissions: Some(0o600), ..FileAttributes::default() };
    let mut dst = client
        .session()
        .open_with_flags_and_attributes(part.as_str(), OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE, private)
        .await
        .map_err(|e| SftpFailure::from_client(&e))?;
    ctx.meter.track_remote_part(&part);

    let mut bytes = 0u64;
    let written: Step<()> = async {
        while let Some(chunk) = chunks.recv().await {
            let chunk = chunk.map_err(|e| SftpFailure::from_local_io(&e))?;
            dst.write_all(&chunk).await.map_err(|e| SftpFailure::from_remote_io(&e))?;
            bytes += chunk.len() as u64;
            ctx.meter.add_bytes(chunk.len() as u64);
        }
        let stamp = FileAttributes {
            permissions: Some(mode),
            atime: file.modified(),
            mtime: file.modified(),
            ..FileAttributes::default()
        };
        if dst.set_metadata(stamp).await.is_err() {
            let only_mode = FileAttributes { permissions: Some(mode), ..FileAttributes::default() };
            dst.set_metadata(only_mode).await.map_err(|e| SftpFailure::from_client(&e))?;
        }
        dst.shutdown().await.map_err(|e| SftpFailure::from_remote_io(&e))
    }
    .await;
    if let Err(failure) = written {
        drop(dst);
        let diagnosed = client.diagnose(failure, Probe::Space(&parent)).await;
        return Err(diagnosed);
    }

    let renamed = if replacing.is_some() {
        client.rename_replace(&part, &final_path).await
    } else {
        client.rename(&part, &final_path).await
    };
    renamed.map_err(failure_of)?;
    ctx.meter.release_remote_part(&part);
    Ok(FileDone { bytes, skipped: false, final_path })
}

// ---------------------------------------------------------------------------------------------
// Download

async fn run_download(ctx: Ctx, request: DownloadRequest) -> Step<TransferSummary> {
    let client = &ctx.client;
    let Some(remote) = client.stat(&request.remote_path).await.map_err(failure_of)? else {
        return Err(SftpFailure::remote(SftpErrorKind::NotFound, request.remote_path));
    };
    let name = base_name(&request.remote_path).to_owned();
    if remote.is_dir {
        let DownloadDest::Dir(parent) = request.dest else {
            return Err(SftpFailure::remote(SftpErrorKind::Unsupported, "a folder needs a destination folder"));
        };
        return download_dir(&ctx, &request.remote_path, parent.join(&name), request.policy).await;
    }
    ctx.meter.set_plan(1, remote.size);
    ctx.meter.file_started(&name);
    let sink = match request.dest {
        DownloadDest::File(path) => FileSink::Path(path),
        DownloadDest::Dir(parent) => FileSink::Path(parent.join(&name)),
        DownloadDest::Stream(stream) => FileSink::Stream(stream),
    };
    let done = download_file(&ctx, &request.remote_path, remote.mode(), sink, request.policy).await?;
    ctx.meter.file_finished();
    Ok(summary(&done))
}

enum FileSink {
    Path(PathBuf),
    Stream(Arc<dyn LocalSink>),
}

struct RemoteTree {
    dirs: Vec<String>,
    files: Vec<RemoteFile>,
}

struct RemoteFile {
    rel: String,
    path: String,
    mode: u32,
    size: u64,
}

async fn scan_remote(client: &SftpClient, root: &str) -> Step<RemoteTree> {
    let mut tree = RemoteTree { dirs: Vec::new(), files: Vec::new() };
    let mut level = vec![(String::new(), root.to_owned())];
    for _ in 0..=MAX_DEPTH {
        if level.is_empty() {
            break;
        }
        let mut next = Vec::new();
        for batch in level.chunks(16) {
            let listed = join_all(batch.iter().map(|(_, path)| client.list_raw(path))).await;
            for ((prefix, _), entries) in batch.iter().zip(listed) {
                for entry in entries.map_err(failure_of)? {
                    if is_part_name(&entry.name) {
                        continue;
                    }
                    let rel = if prefix.is_empty() { entry.name.clone() } else { format!("{prefix}/{}", entry.name) };
                    let entry = if entry.is_symlink {
                        match client.stat(&entry.path).await.map_err(failure_of)? {
                            Some(target) => SftpEntry { is_symlink: true, ..target },
                            None => continue,
                        }
                    } else {
                        entry
                    };
                    if entry.is_dir {
                        if !entry.is_symlink {
                            tree.dirs.push(rel.clone());
                            next.push((rel, entry.path));
                        }
                    } else {
                        tree.files.push(RemoteFile { rel, mode: entry.mode(), size: entry.size, path: entry.path });
                    }
                }
            }
        }
        level = next;
    }
    Ok(tree)
}

async fn download_dir(ctx: &Ctx, remote: &str, local: PathBuf, policy: ConflictPolicy) -> Step<TransferSummary> {
    ctx.meter.set_scanning(true);
    let tree = scan_remote(&ctx.client, remote).await?;
    let bytes: u64 = tree.files.iter().map(|f| f.size).sum();
    ctx.meter.set_plan(u32::try_from(tree.files.len()).unwrap_or(u32::MAX), bytes);
    ctx.meter.set_scanning(false);

    let mut root = local;
    let existing = tokio::fs::symlink_metadata(&root).await.ok();
    if let Some(found) = existing {
        if !found.is_dir() {
            return Err(SftpFailure { side: super::FailureSide::Local, ..exists_error("a file with that name is in the way") });
        }
        match policy {
            ConflictPolicy::Fail => return Err(SftpFailure { side: super::FailureSide::Local, ..exists_error("a folder with that name exists") }),
            ConflictPolicy::Skip => {
                return Ok(TransferSummary { bytes: 0, files: 0, skipped: 1, final_path: root.to_string_lossy().into_owned() });
            }
            ConflictPolicy::KeepBoth => root = free_local_name(&root),
            ConflictPolicy::Replace => {}
        }
    }
    let dirs: Vec<PathBuf> = std::iter::once(root.clone()).chain(tree.dirs.iter().map(|d| root.join(d))).collect();
    blocking(move || dirs.iter().try_for_each(std::fs::create_dir_all)).await?;

    let gate = Arc::new(Semaphore::new(FOLDER_CONCURRENCY));
    let mut tasks = JoinSet::new();
    for file in tree.files {
        let (ctx, gate, target) = (ctx.clone(), Arc::clone(&gate), root.join(&file.rel));
        tasks.spawn(async move {
            let _slot = gate.acquire().await.map_err(|_| SftpFailure::cancelled())?;
            ctx.meter.file_started(&file.rel);
            let done = download_file(&ctx, &file.path, file.mode, FileSink::Path(target), ConflictPolicy::Replace).await?;
            ctx.meter.file_finished();
            Ok::<FileDone, SftpFailure>(done)
        });
    }
    let mut total = TransferSummary { bytes: 0, files: 0, skipped: 0, final_path: root.to_string_lossy().into_owned() };
    while let Some(joined) = tasks.join_next().await {
        let done = joined.map_err(|e| SftpFailure::from_local_io(&io::Error::other(e)))??;
        total.bytes += done.bytes;
        total.files += 1;
    }
    Ok(total)
}

fn free_local_name(path: &Path) -> PathBuf {
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    parent.join(keep_both_name(&name, |n| parent.join(n).exists()))
}

async fn download_file(ctx: &Ctx, remote: &str, mode: u32, sink: FileSink, policy: ConflictPolicy) -> Step<FileDone> {
    let (writer, final_path, part) = match sink {
        FileSink::Stream(stream) => {
            let writer = blocking(move || stream.open_write()).await?;
            (ChunkWriter::spawn(writer), PathBuf::new(), None)
        }
        FileSink::Path(mut target) => {
            if tokio::fs::symlink_metadata(&target).await.is_ok() {
                match policy {
                    ConflictPolicy::Fail => {
                        return Err(SftpFailure { side: super::FailureSide::Local, ..exists_error("a file with that name exists") });
                    }
                    ConflictPolicy::Skip => {
                        return Ok(FileDone { skipped: true, final_path: target.to_string_lossy().into_owned(), ..FileDone::default() });
                    }
                    ConflictPolicy::KeepBoth => target = free_local_name(&target),
                    ConflictPolicy::Replace => {}
                }
            }
            let dir = target.parent().map(Path::to_path_buf).unwrap_or_default();
            let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let part = dir.join(part_name(&name, &short_id()));
            let created = {
                let part = part.clone();
                blocking(move || create_private(&part)).await?
            };
            ctx.meter.track_local_part(part.clone());
            (ChunkWriter::spawn(Box::new(created)), target, Some(part))
        }
    };
    let mut writer = writer;
    let mut src = ctx.client.session().open(remote).await.map_err(|e| SftpFailure::from_client(&e))?;
    let mut bytes = 0u64;
    loop {
        let mut buf = vec![0u8; CHUNK];
        let n = src.read(&mut buf).await.map_err(|e| SftpFailure::from_remote_io(&e))?;
        if n == 0 {
            break;
        }
        buf.truncate(n);
        writer.write(buf).await.map_err(|e| SftpFailure::from_local_io(&e))?;
        bytes += n as u64;
        ctx.meter.add_bytes(n as u64);
    }
    writer.finish().await.map_err(|e| SftpFailure::from_local_io(&e))?;

    if let Some(part) = part {
        let target = final_path.clone();
        let from = part.clone();
        blocking(move || {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&from, std::fs::Permissions::from_mode(mode & 0o777))?;
            }
            #[cfg(not(unix))]
            let _ = mode;
            std::fs::rename(&from, &target)
        })
        .await?;
        ctx.meter.release_local_part(&part);
    }
    Ok(FileDone { bytes, skipped: false, final_path: final_path.to_string_lossy().into_owned() })
}
