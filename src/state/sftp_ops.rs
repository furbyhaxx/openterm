//! Changing things on the server: new folders, names, permissions, deleting, moving, copying.

use std::sync::Arc;

use hobel::Tx;
use openterm_ssh::sftp::{base_name, copy_name, join_path, parent_path};
use openterm_ssh::{CancellationToken, SftpClient, SshError};
use uuid::Uuid;

use super::overlays::{Confirm, Prompt};
use super::sftp_format::{is_valid_name, items_label};
use super::sftp_state::{FileClipboard, LoadFailure};
use super::State;

/// How many items a count walks before it gives up and says "more than".
const COUNT_CAP: u64 = 20_000;

/// What happened to one path of a batch.
struct Outcome {
    name: String,
    failure: Option<String>,
}

impl State {
    /// Runs one change on the server. The tab shows `busy` meanwhile, lists the folder again
    /// afterwards and says what happened.
    fn sftp_change<T, Fut>(
        &mut self,
        tab_id: Uuid,
        busy: String,
        retry: bool,
        work: impl Fn(Arc<SftpClient>) -> Fut + Send + Sync + 'static,
        report: impl FnOnce(&mut State, Result<T, SshError>) + Send + 'static,
    ) where
        T: Send + 'static,
        Fut: Future<Output = Result<T, SshError>> + Send + 'static,
    {
        let Some(tab) = self.sftp_tab_mut(tab_id) else {
            return;
        };
        tab.busy = Some(busy);
        let host_id = tab.host_id;
        self.sftp_run(host_id, tab_id, retry, work, move |state, _, result| {
            if let Some(tab) = state.sftp_tab_mut(tab_id) {
                tab.busy = None;
            }
            report(state, result);
            state.sftp_reload(tab_id);
        });
    }

    /// Asks for the name of a new folder in the tab's folder.
    pub fn sftp_ask_new_folder(&mut self, tab_id: Uuid) {
        self.ask_text(
            Prompt::new("New folder", "Name", "Create", move |state, name, _| {
                state.sftp_create_folder(tab_id, name);
            })
            .placeholder("projects"),
        );
    }

    fn sftp_create_folder(&mut self, tab_id: Uuid, name: String) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        if !is_valid_name(&name) {
            self.notify_error("A folder name can't contain a slash.");
            return;
        }
        if tab.entries.iter().any(|e| e.name == name) {
            self.notify_error(format!("\"{name}\" already exists in this folder."));
            return;
        }
        let path = join_path(&tab.current_path, &name);
        self.sftp_change(
            tab_id,
            format!("Creating {name}"),
            false,
            move |client| {
                let path = path.clone();
                async move { client.mkdir(&path).await }
            },
            move |state, result| match result {
                Ok(()) => state.notify_success(format!("Created {name}.")),
                Err(e) => state.notify_error(format!("Couldn't create {name}: {}.", LoadFailure::of(&e).words)),
            },
        );
    }

    /// Asks for the new name of the file or folder at `path`.
    pub fn sftp_ask_rename(&mut self, tab_id: Uuid, path: String) {
        let old_name = base_name(&path).to_owned();
        self.ask_text(
            Prompt::new("Rename", "Name", "Rename", move |state, name, _| {
                state.sftp_rename(tab_id, path.clone(), name);
            })
            .initial(old_name),
        );
    }

    fn sftp_rename(&mut self, tab_id: Uuid, old_path: String, new_name: String) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let old_name = base_name(&old_path).to_owned();
        if new_name == old_name {
            return;
        }
        if !is_valid_name(&new_name) {
            self.notify_error("A name can't contain a slash.");
            return;
        }
        if tab.entries.iter().any(|e| e.name == new_name) {
            self.notify_error(format!("\"{new_name}\" already exists in this folder."));
            return;
        }
        let target = join_path(&parent_path(&old_path), &new_name);
        self.sftp_change(
            tab_id,
            format!("Renaming {old_name}"),
            false,
            move |client| {
                let (from, to) = (old_path.clone(), target.clone());
                async move { client.rename(&from, &to).await }
            },
            move |state, result| match result {
                Ok(()) => state.notify_success(format!("Renamed to {new_name}.")),
                Err(e) => state.notify_error(format!("Couldn't rename {old_name}: {}.", LoadFailure::of(&e).words)),
            },
        );
    }

    /// Changes the permission bits of one entry.
    pub fn sftp_chmod(&mut self, tab_id: Uuid, path: String, mode: u32) {
        let name = base_name(&path).to_owned();
        self.sftp_change(
            tab_id,
            format!("Changing permissions of {name}"),
            false,
            move |client| {
                let path = path.clone();
                async move { client.chmod(&path, mode).await }
            },
            move |state, result| match result {
                Ok(()) => state.notify_success(format!("Permissions of {name} are now {mode:o}.")),
                Err(e) => state.notify_error(format!(
                    "Couldn't change the permissions of {name}: {}.",
                    LoadFailure::of(&e).words
                )),
            },
        );
    }

    /// Asks before deleting `paths`. Folders are counted first so the question says how much
    /// goes with them.
    pub fn sftp_ask_delete(&mut self, tab_id: Uuid, paths: Vec<String>) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let folders: Vec<String> = paths
            .iter()
            .filter(|p| tab.entry(p).is_some_and(|e| e.is_dir && !e.is_symlink))
            .cloned()
            .collect();
        if folders.is_empty() {
            self.confirm_delete(tab_id, paths, None);
            return;
        }
        let host_id = tab.host_id;
        if let Some(tab) = self.sftp_tab_mut(tab_id) {
            tab.busy = Some("Counting what is inside".into());
        }
        self.sftp_run(
            host_id,
            tab_id,
            true,
            move |client| {
                let folders = folders.clone();
                async move {
                    let cancel = CancellationToken::new();
                    let (mut items, mut complete) = (0u64, true);
                    for folder in &folders {
                        let count = client.count_tree(folder, COUNT_CAP, &cancel).await?;
                        items += count.items();
                        complete &= count.complete;
                    }
                    Ok((items, complete))
                }
            },
            move |state, _, result| {
                if let Some(tab) = state.sftp_tab_mut(tab_id) {
                    tab.busy = None;
                }
                match result {
                    Ok(inside) => state.confirm_delete(tab_id, paths, Some(inside)),
                    Err(e) => state.notify_error(format!(
                        "Couldn't look inside before deleting: {}.",
                        LoadFailure::of(&e).words
                    )),
                }
            },
        );
    }

    pub(super) fn confirm_delete(&mut self, tab_id: Uuid, paths: Vec<String>, inside: Option<(u64, bool)>) {
        let title = match paths.as_slice() {
            [one] => format!("Delete {}?", base_name(one)),
            many => format!("Delete {}?", items_label(many.len())),
        };
        let body = match inside {
            Some((items, complete)) if items > 0 => format!(
                "{}{} inside will be deleted from the server too. This can't be undone.",
                if complete { "" } else { "More than " },
                items_label(usize::try_from(items).unwrap_or(usize::MAX))
            ),
            _ => "It will be deleted from the server. This can't be undone.".to_owned(),
        };
        let total = inside.map_or(0, |(items, _)| items);
        self.ask_confirm(
            Confirm::new(title, body, "Delete", move |state, _| {
                state.sftp_delete(tab_id, paths.clone(), total);
            })
            .danger(),
        );
    }

    fn sftp_delete(&mut self, tab_id: Uuid, paths: Vec<String>, inside: u64) {
        let count = paths.len();
        let busy = match inside {
            0 => format!("Deleting {}", items_label(count)),
            n => format!("Deleting {} and what is inside", items_label(count)).replace(
                "what is inside",
                &format!("{n} more"),
            ),
        };
        self.sftp_change(
            tab_id,
            busy,
            false,
            move |client| {
                let paths = paths.clone();
                async move {
                    let cancel = CancellationToken::new();
                    let mut outcomes = Vec::new();
                    for path in paths {
                        let result = client.remove_tree(&path, &cancel, |_| {}).await;
                        outcomes.push(Outcome {
                            name: base_name(&path).to_owned(),
                            failure: result.err().map(|e| LoadFailure::of(&e).words),
                        });
                    }
                    Ok(outcomes)
                }
            },
            move |state, result| match result {
                Ok(outcomes) => state.report_batch("Deleted", "delete", &outcomes),
                Err(e) => state.notify_error(format!("Couldn't delete: {}.", LoadFailure::of(&e).words)),
            },
        );
    }

    fn report_batch(&mut self, done: &str, verb: &str, outcomes: &[Outcome]) {
        let failed: Vec<&Outcome> = outcomes.iter().filter(|o| o.failure.is_some()).collect();
        let worked = outcomes.len() - failed.len();
        match failed.first() {
            None => self.notify_success(match outcomes {
                [one] => format!("{done} {}.", one.name),
                _ => format!("{done} {}.", items_label(worked)),
            }),
            Some(first) => {
                let why = first.failure.as_deref().unwrap_or_default();
                self.notify_error(if worked == 0 {
                    format!("Couldn't {verb} {}: {why}.", first.name)
                } else {
                    format!(
                        "{done} {worked} of {}. Couldn't {verb} {}: {why}.",
                        outcomes.len(),
                        first.name
                    )
                });
            }
        }
    }

    /// Remembers `paths` to be moved by the next paste.
    pub fn sftp_cut(&mut self, tab_id: Uuid, paths: Vec<String>) {
        self.fill_clipboard(tab_id, paths, true);
    }

    /// Remembers `paths` to be copied by the next paste.
    pub fn sftp_copy(&mut self, tab_id: Uuid, paths: Vec<String>) {
        self.fill_clipboard(tab_id, paths, false);
    }

    fn fill_clipboard(&mut self, tab_id: Uuid, paths: Vec<String>, cut: bool) {
        let Some(tab) = self.sftp_tab_mut(tab_id) else {
            return;
        };
        let host_id = tab.host_id;
        tab.selecting = false;
        tab.selected.clear();
        self.files.clipboard = Some(FileClipboard { host_id, paths, cut });
    }

    /// Moves or copies the remembered files into the tab's folder.
    pub fn sftp_paste(&mut self, tab_id: Uuid) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        let Some(clip) = self.files.clipboard.clone().filter(|c| c.host_id == tab.host_id) else {
            return;
        };
        let target_dir = tab.current_path.clone();
        let taken: Vec<String> = tab.entries.iter().map(|e| e.name.clone()).collect();
        self.files.clipboard = None;
        let (verb, done, cut) = if clip.cut { ("move", "Moved", true) } else { ("copy", "Copied", false) };
        let busy = format!("{}ing {}", if cut { "Mov" } else { "Copy" }, items_label(clip.paths.len()));
        self.sftp_change(
            tab_id,
            busy,
            false,
            move |client| {
                let (paths, dir, taken) = (clip.paths.clone(), target_dir.clone(), taken.clone());
                async move {
                    let mut outcomes = Vec::new();
                    let mut taken = taken;
                    for source in paths {
                        let name = base_name(&source).to_owned();
                        let failure = place(&client, &source, &dir, &name, cut, &mut taken).await;
                        outcomes.push(Outcome { name, failure });
                    }
                    Ok(outcomes)
                }
            },
            move |state, result| match result {
                Ok(outcomes) => state.report_batch(done, verb, &outcomes),
                Err(e) => state.notify_error(format!("Couldn't {verb}: {}.", LoadFailure::of(&e).words)),
            },
        );
    }

    /// Copies a path to the system clipboard.
    pub fn sftp_copy_path(&mut self, path: String, tx: &mut Tx) {
        self.copy_text(path, "Path copied.", tx);
    }
}

/// Moves or copies `source` into `dir`. `None` when it worked, otherwise why not.
async fn place(
    client: &SftpClient,
    source: &str,
    dir: &str,
    name: &str,
    cut: bool,
    taken: &mut Vec<String>,
) -> Option<String> {
    if dir == source || dir.starts_with(&format!("{}/", source.trim_end_matches('/'))) {
        return Some("a folder can't go into itself".into());
    }
    let same_folder = parent_path(source) == dir;
    let target_name = if cut {
        if same_folder {
            return None;
        }
        if taken.iter().any(|n| n == name) {
            return Some("something with that name is already in the folder".into());
        }
        name.to_owned()
    } else {
        copy_name(name, |candidate| taken.iter().any(|n| n == candidate))
    };
    let target = join_path(dir, &target_name);
    let result = if cut { client.rename(source, &target).await } else { client.copy(source, &target).await };
    match result {
        Ok(()) => {
            taken.push(target_name);
            None
        }
        Err(e) => Some(LoadFailure::of(&e).words),
    }
}
