//! Local files for transfers. They may sit behind a document provider rather than a path (an
//! Android `content://` document), so a file is something that opens a blocking stream.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// Bytes moved between the blocking thread of a local file and the transfer task per hop.
pub(crate) const CHUNK: usize = 128 * 1024;

/// A local file that can be uploaded.
pub trait LocalFile: Send + Sync + 'static {
    /// The file's name without folders.
    fn name(&self) -> String;
    /// Size in bytes, when known.
    fn size(&self) -> Option<u64>;
    /// Unix permission bits such as `0o644`, when the file has them.
    fn mode(&self) -> Option<u32> {
        None
    }
    /// Last modification time in seconds since the Unix epoch, when known.
    fn modified(&self) -> Option<u32> {
        None
    }
    /// Opens a fresh stream at byte 0. Called on a blocking thread.
    fn open_read(&self) -> io::Result<Box<dyn Read + Send>>;
}

/// A local folder that can be uploaded.
pub trait LocalDir: Send + Sync + 'static {
    /// The folder's name without parents.
    fn name(&self) -> String;
    /// The immediate children. Called on a blocking thread.
    fn entries(&self) -> io::Result<Vec<LocalEntry>>;
}

/// A child of a [`LocalDir`].
#[derive(Clone)]
pub enum LocalEntry {
    /// A file.
    File(Arc<dyn LocalFile>),
    /// A folder.
    Dir(Arc<dyn LocalDir>),
}

/// A place a download writes to that is not a plain path, such as a document the user picked
/// in a save dialog. The user already confirmed replacing it.
pub trait LocalSink: Send + Sync + 'static {
    /// Opens a stream that replaces the file's content. Called on a blocking thread.
    fn open_write(&self) -> io::Result<Box<dyn Write + Send>>;
}

/// A file on this device's file system.
#[derive(Clone, Debug)]
pub struct PathFile(pub PathBuf);

impl LocalFile for PathFile {
    fn name(&self) -> String {
        self.0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn size(&self) -> Option<u64> {
        fs::metadata(&self.0).ok().map(|m| m.len())
    }

    fn mode(&self) -> Option<u32> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::metadata(&self.0).ok().map(|m| m.permissions().mode() & 0o777)
        }
        #[cfg(not(unix))]
        {
            None
        }
    }

    fn modified(&self) -> Option<u32> {
        let since = fs::metadata(&self.0).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        u32::try_from(since.as_secs()).ok()
    }

    fn open_read(&self) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(fs::File::open(&self.0)?))
    }
}

/// A folder on this device's file system. Links to folders are skipped so a link loop cannot
/// run forever.
#[derive(Clone, Debug)]
pub struct PathDir(pub PathBuf);

impl LocalDir for PathDir {
    fn name(&self) -> String {
        self.0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn entries(&self) -> io::Result<Vec<LocalEntry>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.0)? {
            let path = entry?.path();
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let is_link = fs::symlink_metadata(&path)?.file_type().is_symlink();
            if meta.is_dir() {
                if !is_link {
                    out.push(LocalEntry::Dir(Arc::new(PathDir(path))));
                }
            } else if meta.is_file() {
                out.push(LocalEntry::File(Arc::new(PathFile(path))));
            }
        }
        out.sort_by_key(|e| match e {
            LocalEntry::File(f) => f.name(),
            LocalEntry::Dir(d) => d.name(),
        });
        Ok(out)
    }
}

/// Reads `reader` on a blocking thread and hands out chunks. At most four chunks are queued, so
/// a slow network holds back the disk. The thread ends when the receiver is dropped.
pub(crate) fn read_chunks(mut reader: Box<dyn Read + Send>) -> mpsc::Receiver<io::Result<Vec<u8>>> {
    let (tx, rx) = mpsc::channel(4);
    tokio::task::spawn_blocking(move || {
        loop {
            let mut buf = vec![0u8; CHUNK];
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    buf.truncate(n);
                    if tx.blocking_send(Ok(buf)).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => {
                    let _ = tx.blocking_send(Err(e));
                    break;
                }
            }
        }
    });
    rx
}

/// Writes chunks to a blocking stream on its own thread; at most four chunks wait.
pub(crate) struct ChunkWriter {
    tx: Option<mpsc::Sender<Vec<u8>>>,
    done: JoinHandle<io::Result<()>>,
}

impl ChunkWriter {
    pub(crate) fn spawn(mut writer: Box<dyn Write + Send>) -> Self {
        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(4);
        let done = tokio::task::spawn_blocking(move || {
            while let Some(chunk) = rx.blocking_recv() {
                writer.write_all(&chunk)?;
            }
            writer.flush()
        });
        Self { tx: Some(tx), done }
    }

    /// Queues a chunk. When the writer thread has already failed, returns its error.
    pub(crate) async fn write(&mut self, chunk: Vec<u8>) -> io::Result<()> {
        let sent = match &self.tx {
            Some(tx) => tx.send(chunk).await.is_ok(),
            None => false,
        };
        if sent {
            return Ok(());
        }
        self.tx = None;
        match (&mut self.done).await {
            Ok(Err(e)) => Err(e),
            Ok(Ok(())) => Err(io::Error::other("the local writer stopped early")),
            Err(e) => Err(io::Error::other(e)),
        }
    }

    /// Waits until everything queued is written and flushed.
    pub(crate) async fn finish(mut self) -> io::Result<()> {
        self.tx = None;
        match self.done.await {
            Ok(result) => result,
            Err(e) => Err(io::Error::other(e)),
        }
    }
}

/// Creates a new file that must not exist yet, readable only by its owner until finished.
pub(crate) fn create_private(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
