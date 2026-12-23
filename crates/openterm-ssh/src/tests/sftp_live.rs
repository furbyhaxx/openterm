//! SFTP against a throwaway local `sshd`: transfers, file operations, editing, reconnecting.

use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::sshd::TestSshd;
use crate::sftp::{
    ConflictPolicy, DownloadDest, DownloadRequest, FileStamp, LocalEntry, LocalFile, PathDir, PathFile,
    PreviewContent, SaveError, SftpErrorKind, SftpPool, TransferControl, TransferUpdate, UploadRequest,
    download, is_part_name, upload,
};
use crate::{SftpClient, SshError};

const MIB: u64 = 1024 * 1024;

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i.wrapping_mul(31) % 251) as u8).collect()
}

fn names(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn quiet(cancel: &CancellationToken) -> TransferControl {
    TransferControl { cancel: cancel.clone(), on_update: Arc::new(|_| {}) }
}

fn kind_of(err: &SshError) -> SftpErrorKind {
    match err {
        SshError::Sftp(f) => f.kind,
        other => panic!("not an SFTP error: {other}"),
    }
}

async fn connect(sshd: &TestSshd) -> Arc<SftpClient> {
    Arc::new(SftpClient::connect(&sshd.spec()).await.expect("connect"))
}

fn file_upload(path: &Path, remote_dir: &Path, policy: ConflictPolicy) -> UploadRequest {
    UploadRequest {
        source: LocalEntry::File(Arc::new(PathFile(path.to_owned()))),
        remote_dir: remote_dir.to_string_lossy().into_owned(),
        policy,
    }
}

/// A file that produces `size` bytes slowly without touching the disk.
struct SlowFile {
    size: u64,
    delay: Duration,
}

impl LocalFile for SlowFile {
    fn name(&self) -> String {
        "slow.bin".into()
    }
    fn size(&self) -> Option<u64> {
        Some(self.size)
    }
    fn open_read(&self) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(SlowReader { left: self.size, delay: self.delay }))
    }
}

struct SlowReader {
    left: u64,
    delay: Duration,
}

impl Read for SlowReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        std::thread::sleep(self.delay);
        let n = buf.len().min(self.left as usize);
        buf[..n].fill(7);
        self.left -= n as u64;
        Ok(n)
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn cancelling_an_upload_leaves_no_file_and_no_temporary_behind() {
    let sshd = TestSshd::start(false);
    let remote = sshd.workdir("remote");
    let client = connect(&sshd).await;
    let cancel = CancellationToken::new();
    let in_flight_ok = Arc::new(AtomicBool::new(false));
    let control = {
        let (cancel, remote, ok) = (cancel.clone(), remote.clone(), Arc::clone(&in_flight_ok));
        TransferControl {
            cancel: cancel.clone(),
            on_update: Arc::new(move |u: TransferUpdate| {
                if u.bytes_done > MIB && !cancel.is_cancelled() {
                    // While bytes move there is a hidden temporary and no file of the final name.
                    let listed = names(&remote);
                    ok.store(
                        !listed.contains(&"slow.bin".to_owned()) && listed.iter().any(|n| is_part_name(n)),
                        Ordering::SeqCst,
                    );
                    cancel.cancel();
                }
            }),
        }
    };
    let request = UploadRequest {
        source: LocalEntry::File(Arc::new(SlowFile { size: 64 * MIB, delay: Duration::from_millis(3) })),
        remote_dir: remote.to_string_lossy().into_owned(),
        policy: ConflictPolicy::Fail,
    };
    let failed = upload(&client, request, control).await.unwrap_err();
    assert_eq!(failed.failure.kind, SftpErrorKind::Cancelled);
    assert!(in_flight_ok.load(Ordering::SeqCst), "during the transfer only a hidden .part existed");
    assert_eq!(names(&remote), Vec::<String>::new(), "cancel removed the temporary and wrote no file");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn a_connection_that_drops_mid_upload_never_leaves_a_finished_looking_file() {
    let mut sshd = TestSshd::start(false);
    let remote = sshd.workdir("remote");
    let client = connect(&sshd).await;
    let sshd_cell = Arc::new(Mutex::new(Some(())));
    let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let cancel = CancellationToken::new();
    let control = TransferControl {
        cancel: cancel.clone(),
        on_update: Arc::new(move |u: TransferUpdate| {
            if u.bytes_done > MIB && sshd_cell.lock().unwrap().take().is_some() {
                let _ = stop_tx.send(());
            }
        }),
    };
    let request = UploadRequest {
        source: LocalEntry::File(Arc::new(SlowFile { size: 64 * MIB, delay: Duration::from_millis(3) })),
        remote_dir: remote.to_string_lossy().into_owned(),
        policy: ConflictPolicy::Fail,
    };
    let task = tokio::spawn({
        let client = Arc::clone(&client);
        async move { upload(&client, request, control).await }
    });
    tokio::task::spawn_blocking(move || stop_rx.recv_timeout(Duration::from_secs(20)).unwrap()).await.unwrap();
    sshd.stop();
    let failed = tokio::time::timeout(Duration::from_secs(30), task).await.unwrap().unwrap().unwrap_err();
    assert_ne!(failed.failure.kind, SftpErrorKind::Cancelled);
    let left = names(&remote);
    assert!(!left.contains(&"slow.bin".to_owned()), "no file with the final name: {left:?}");
    assert!(left.iter().all(|n| is_part_name(n)), "only hidden temporaries remain: {left:?}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn replacing_a_file_keeps_its_mode_and_a_clash_without_replace_changes_nothing() {
    let sshd = TestSshd::start(false);
    let (remote, local) = (sshd.workdir("remote"), sshd.workdir("local"));
    let client = connect(&sshd).await;
    let target = remote.join("config.toml");
    std::fs::write(&target, "old").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
    let new = local.join("config.toml");
    std::fs::write(&new, "new content").unwrap();
    std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).unwrap();
    let cancel = CancellationToken::new();

    let clash = upload(&client, file_upload(&new, &remote, ConflictPolicy::Fail), quiet(&cancel)).await.unwrap_err();
    assert_eq!(clash.failure.kind, SftpErrorKind::AlreadyExists);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");

    let skipped = upload(&client, file_upload(&new, &remote, ConflictPolicy::Skip), quiet(&cancel)).await.unwrap();
    assert_eq!((skipped.files, skipped.skipped), (0, 1));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");

    let done = upload(&client, file_upload(&new, &remote, ConflictPolicy::Replace), quiet(&cancel)).await.unwrap();
    assert_eq!(done.bytes, "new content".len() as u64);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "new content");
    assert_eq!(mode_of(&target), 0o640, "the replaced file keeps its own mode");

    let both = upload(&client, file_upload(&new, &remote, ConflictPolicy::KeepBoth), quiet(&cancel)).await.unwrap();
    assert!(both.final_path.ends_with("config (2).toml"), "{}", both.final_path);
    assert_eq!(mode_of(&remote.join("config (2).toml")), 0o755, "a new file takes the local mode");
    assert_eq!(names(&remote), ["config (2).toml", "config.toml"]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn a_download_arrives_whole_with_its_mode_and_cancelling_one_removes_the_partial_file() {
    let sshd = TestSshd::start(false);
    let (remote, local) = (sshd.workdir("remote"), sshd.workdir("local"));
    let client = connect(&sshd).await;
    let source = remote.join("data.bin");
    let data = pattern(3 * MIB as usize + 17);
    std::fs::write(&source, &data).unwrap();
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o750)).unwrap();
    let request = |dest: DownloadDest| DownloadRequest {
        remote_path: source.to_string_lossy().into_owned(),
        dest,
        policy: ConflictPolicy::Fail,
    };

    let done = download(&client, request(DownloadDest::Dir(local.clone())), quiet(&CancellationToken::new())).await.unwrap();
    assert_eq!(done.bytes, data.len() as u64);
    assert_eq!(std::fs::read(local.join("data.bin")).unwrap(), data);
    assert_eq!(mode_of(&local.join("data.bin")), 0o750);

    let clash = download(&client, request(DownloadDest::Dir(local.clone())), quiet(&CancellationToken::new())).await.unwrap_err();
    assert_eq!(clash.failure.kind, SftpErrorKind::AlreadyExists);

    // A large sparse file takes long enough to stop in the middle.
    let big = remote.join("big.bin");
    std::fs::File::create(&big).unwrap().set_len(1024 * MIB).unwrap();
    let cancel = CancellationToken::new();
    let watcher = {
        let (cancel, local) = (cancel.clone(), local.clone());
        tokio::spawn(async move {
            while !names(&local).iter().any(|n| is_part_name(n)) {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            cancel.cancel();
        })
    };
    let stopped = download(
        &client,
        DownloadRequest { remote_path: big.to_string_lossy().into_owned(), dest: DownloadDest::Dir(local.clone()), policy: ConflictPolicy::Fail },
        quiet(&cancel),
    )
    .await
    .unwrap_err();
    watcher.await.unwrap();
    assert_eq!(stopped.failure.kind, SftpErrorKind::Cancelled);
    assert_eq!(names(&local), ["data.bin"], "no partial big.bin and no leftover temporary");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn a_folder_goes_up_and_comes_down_with_files_empty_folders_and_modes() {
    let sshd = TestSshd::start(false);
    let (remote, local, back) = (sshd.workdir("remote"), sshd.workdir("local"), sshd.workdir("back"));
    let client = connect(&sshd).await;
    let tree = local.join("project");
    std::fs::create_dir_all(tree.join("src/deep")).unwrap();
    std::fs::create_dir_all(tree.join("empty")).unwrap();
    std::fs::write(tree.join("README.md"), "hello").unwrap();
    std::fs::write(tree.join("src/main.rs"), pattern(300_000)).unwrap();
    std::fs::write(tree.join("src/deep/run.sh"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(tree.join("src/deep/run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink(&tree, tree.join("loop")).unwrap();
    let cancel = CancellationToken::new();
    let updates = Arc::new(Mutex::new(Vec::<TransferUpdate>::new()));
    let control = {
        let updates = Arc::clone(&updates);
        TransferControl { cancel: cancel.clone(), on_update: Arc::new(move |u| updates.lock().unwrap().push(u)) }
    };

    let up = upload(
        &client,
        UploadRequest { source: LocalEntry::Dir(Arc::new(PathDir(tree.clone()))), remote_dir: remote.to_string_lossy().into_owned(), policy: ConflictPolicy::Fail },
        control,
    )
    .await
    .unwrap();
    assert_eq!(up.files, 3);
    let last = updates.lock().unwrap().last().cloned().unwrap();
    assert_eq!((last.files_done, last.files_total), (3, 3));
    assert_eq!(last.bytes_done, last.total_bytes);
    assert_eq!(names(&remote.join("project")), ["README.md", "empty", "src"], "the link to itself is not followed");
    assert_eq!(mode_of(&remote.join("project/src/deep/run.sh")), 0o755);

    let down = download(
        &client,
        DownloadRequest { remote_path: remote.join("project").to_string_lossy().into_owned(), dest: DownloadDest::Dir(back.clone()), policy: ConflictPolicy::Fail },
        quiet(&cancel),
    )
    .await
    .unwrap();
    assert_eq!(down.files, 3);
    assert_eq!(std::fs::read(back.join("project/src/main.rs")).unwrap(), pattern(300_000));
    assert!(back.join("project/empty").is_dir());
    assert_eq!(mode_of(&back.join("project/src/deep/run.sh")), 0o755);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn listings_resolve_links_hide_temporaries_and_deletes_count_first() {
    let sshd = TestSshd::start(false);
    let remote = sshd.workdir("remote");
    let client = connect(&sshd).await;
    std::fs::create_dir_all(remote.join("real/inner")).unwrap();
    std::fs::write(remote.join("real/a.txt"), "a").unwrap();
    std::fs::write(remote.join("real/inner/b.txt"), "bb").unwrap();
    std::fs::write(remote.join("file.txt"), "x").unwrap();
    std::fs::write(remote.join(".file.txt.0a1b2c3d.part"), "half").unwrap();
    std::os::unix::fs::symlink(remote.join("real"), remote.join("link-to-dir")).unwrap();
    std::os::unix::fs::symlink(remote.join("file.txt"), remote.join("link-to-file")).unwrap();
    std::os::unix::fs::symlink(remote.join("nothing"), remote.join("dangling")).unwrap();

    let entries = client.list_dir(&remote.to_string_lossy()).await.unwrap();
    let by = |n: &str| entries.iter().find(|e| e.name == n).unwrap_or_else(|| panic!("{n} missing"));
    assert!(entries.iter().all(|e| !is_part_name(&e.name)), "temporaries are hidden");
    assert!(by("link-to-dir").is_dir && by("link-to-dir").is_symlink, "a link to a folder is a folder");
    assert!(!by("link-to-file").is_dir && by("link-to-file").is_symlink);
    assert!(by("dangling").link_broken);
    assert_eq!(entries.first().map(|e| e.is_dir), Some(true), "folders come first");

    let cancel = CancellationToken::new();
    let tree = client.count_tree(&remote.join("real").to_string_lossy(), 1000, &cancel).await.unwrap();
    assert_eq!((tree.files, tree.dirs, tree.bytes, tree.complete), (2, 1, 3, true));
    let capped = client.count_tree(&remote.join("real").to_string_lossy(), 2, &cancel).await.unwrap();
    assert!(!capped.complete);
    let removed = client.remove_tree(&remote.join("real").to_string_lossy(), &cancel, |_| {}).await.unwrap();
    assert_eq!(removed, 4, "two files and two folders");
    assert!(!remote.join("real").exists());
    assert!(remote.join("link-to-dir").symlink_metadata().is_ok(), "the link itself is not followed into");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn operations_report_why_they_failed() {
    let sshd = TestSshd::start(false);
    let remote = sshd.workdir("remote");
    let client = connect(&sshd).await;
    let at = |name: &str| remote.join(name).to_string_lossy().into_owned();
    std::fs::create_dir_all(remote.join("full")).unwrap();
    std::fs::write(remote.join("full/x"), "x").unwrap();
    std::fs::write(remote.join("a"), "a").unwrap();
    std::fs::write(remote.join("b"), "b").unwrap();

    assert_eq!(kind_of(&client.mkdir(&at("full")).await.unwrap_err()), SftpErrorKind::AlreadyExists);
    assert_eq!(kind_of(&client.rename(&at("a"), &at("b")).await.unwrap_err()), SftpErrorKind::AlreadyExists);
    assert_eq!(kind_of(&client.remove_dir(&at("full")).await.unwrap_err()), SftpErrorKind::NotEmpty);
    assert_eq!(kind_of(&client.remove_file(&at("missing")).await.unwrap_err()), SftpErrorKind::NotFound);

    client.chmod(&at("a"), 0o600).await.unwrap();
    assert_eq!(mode_of(&remote.join("a")), 0o600);
    client.copy(&at("a"), &at("a-copy")).await.unwrap();
    assert_eq!(std::fs::read_to_string(remote.join("a-copy")).unwrap(), "a");
    assert_eq!(mode_of(&remote.join("a-copy")), 0o600, "cp -a keeps the mode");
    client.mkdir_p(&at("x/y/z")).await.unwrap();
    client.mkdir_p(&at("x/y/z")).await.unwrap();
    assert!(remote.join("x/y/z").is_dir());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn an_edit_saves_atomically_keeps_the_mode_and_refuses_to_overwrite_a_change_made_meanwhile() {
    let sshd = TestSshd::start(false);
    let remote = sshd.workdir("remote");
    let client = connect(&sshd).await;
    let file = remote.join("notes.txt");
    std::fs::write(&file, "one\n").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    let path = file.to_string_lossy().into_owned();

    let opened = client.open_for_preview(&path).await.unwrap();
    assert_eq!(opened.mode, 0o640);
    let PreviewContent::Text { text, editable, .. } = &opened.content else { panic!("{:?}", opened.content) };
    assert_eq!((text.as_str(), *editable), ("one\n", true));

    let stamp = client.save_text(&path, b"one\ntwo\n", &opened.stamp, false).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo\n");
    assert_eq!(mode_of(&file), 0o640);
    assert_eq!(names(&remote), ["notes.txt"], "the temporary was renamed away");

    // Somebody else edits the file after it was opened.
    std::fs::write(&file, "theirs, longer\n").unwrap();
    let refused = client.save_text(&path, b"mine\n", &stamp, false).await.unwrap_err();
    std::assert_matches!(refused, SaveError::Changed { now: Some(_) });
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "theirs, longer\n");
    client.save_text(&path, b"mine\n", &stamp, true).await.unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine\n");

    std::fs::remove_file(&file).unwrap();
    let gone = client.save_text(&path, b"x", &FileStamp { size: 5, modified: None }, false).await.unwrap_err();
    assert_eq!(gone, SaveError::Changed { now: None });
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn previews_tell_text_images_and_binaries_apart_and_cap_big_text() {
    let sshd = TestSshd::start(false);
    let remote = sshd.workdir("remote");
    let client = connect(&sshd).await;
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0u8; 40]].concat();
    std::fs::write(remote.join("pic.png"), &png).unwrap();
    std::fs::write(remote.join("tool"), [b"\x7fELF".as_slice(), &[1u8; 100]].concat()).unwrap();
    std::fs::write(remote.join("big.log"), "line of text\n".repeat(200_000)).unwrap();
    let open = |name: &'static str| {
        let path = remote.join(name).to_string_lossy().into_owned();
        let client = Arc::clone(&client);
        async move { client.open_for_preview(&path).await }
    };

    assert_eq!(open("pic.png").await.unwrap().content, PreviewContent::Image { bytes: png, mime: "image/png" });
    assert_eq!(open("tool").await.unwrap().content, PreviewContent::Binary { kind: "ELF executable" });
    let PreviewContent::Text { editable, truncated, text } = open("big.log").await.unwrap().content else { panic!() };
    assert!(!editable && truncated && text.len() < 300_000, "a 2.6 MB log opens read-only and cut");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn the_pool_connects_again_on_demand_after_the_server_went_away() {
    let mut sshd = TestSshd::start(false);
    let spec = sshd.spec();
    let pool = SftpPool::new();

    let first = pool.get(&spec, None).await.unwrap();
    let again = pool.get(&spec, None).await.unwrap();
    assert!(Arc::ptr_eq(&first, &again), "tabs of one host share a connection");
    let home = first.canonicalize(".").await.unwrap();

    sshd.restart();
    let lost = first.list_dir(&home).await.unwrap_err();
    assert_eq!(kind_of(&lost), SftpErrorKind::ConnectionLost, "{lost}");
    pool.invalidate(&first).await;
    let second = tokio::time::timeout(Duration::from_secs(15), pool.get(&spec, None)).await.unwrap().unwrap();
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(second.canonicalize(".").await.unwrap(), home, "the new connection sees the same account");
}


