//! The file browser: tabs, folders, navigation, selection and the connection behind them.

use std::sync::Arc;

use hobel::Tx;
use openterm_ssh::sftp::{SftpErrorKind, SftpPool, join_path, parent_path};
use openterm_ssh::{SftpClient, SshConnectSpec, SshError, SshEvent};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::overlays::Prompt;
use super::sftp_state::{Load, LoadFailure, RECENT_FOLDERS, SftpTab};
use super::types::{MainTab, PendingHostKeyPrompt};
use super::State;

/// Runs `work` on a live client, connecting again once when the connection drops under it and
/// the work is safe to repeat.
async fn run_with_pool<T, Fut>(
    pool: &SftpPool,
    spec: &SshConnectSpec,
    events: &mpsc::Sender<SshEvent>,
    retry: bool,
    work: impl Fn(Arc<SftpClient>) -> Fut,
) -> Result<T, SshError>
where
    Fut: Future<Output = Result<T, SshError>>,
{
    let mut attempt = 0;
    loop {
        let client = pool.get(spec, Some(events)).await?;
        match work(Arc::clone(&client)).await {
            Err(e) if LoadFailure::of(&e).kind == SftpErrorKind::ConnectionLost => {
                pool.invalidate(&client).await;
                attempt += 1;
                if !retry || attempt >= 2 {
                    return Err(e);
                }
            }
            other => return other,
        }
    }
}

impl State {
    /// The connection of `host_id`, shared by its tabs and transfers.
    pub(super) fn files_pool(&mut self, host_id: Uuid) -> Arc<SftpPool> {
        Arc::clone(self.files.pools.entry(host_id).or_default())
    }

    /// Runs `work` against the host's connection off the UI thread, then `done` on it. `conn_id`
    /// names whoever asked, for the password question a new connection may raise. `retry` says
    /// that `work` may run twice.
    pub(super) fn sftp_run<T, Fut>(
        &mut self,
        host_id: Uuid,
        conn_id: Uuid,
        retry: bool,
        work: impl Fn(Arc<SftpClient>) -> Fut + Send + Sync + 'static,
        done: impl FnOnce(&mut State, &mut Tx, Result<T, SshError>) + Send + 'static,
    ) where
        T: Send + 'static,
        Fut: Future<Output = Result<T, SshError>> + Send + 'static,
    {
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == host_id).cloned() else {
            return;
        };
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        let pool = self.files_pool(host_id);
        let spec = self.build_connect_spec(&host, 80, 24);
        let (events, mut questions) = mpsc::channel::<SshEvent>(8);
        let asker = handle.clone();
        rt.spawn(async move {
            while let Some(event) = questions.recv().await {
                match event {
                    SshEvent::HostKeyPrompt { info, reply } => asker.update(move |state, _| {
                        state.host_key_prompt = Some(PendingHostKeyPrompt {
                            session_id: conn_id,
                            info,
                            reply: Some(reply),
                        });
                    }),
                    SshEvent::PasswordPrompt { info, reply } => asker.update(move |state, tx| {
                        state.open_password_prompt(conn_id, Some(host_id), info, reply, tx);
                    }),
                    _ => {}
                }
            }
        });
        rt.spawn(async move {
            let result = run_with_pool(&pool, &spec, &events, retry, work).await;
            drop(events);
            handle.update(move |state, tx| {
                if result.is_ok() {
                    state.accept_submitted_password(conn_id);
                }
                done(state, tx, result);
            });
        });
    }

    /// The tab with this id.
    pub fn sftp_tab(&self, id: Uuid) -> Option<&SftpTab> {
        self.sftp_tabs.iter().find(|t| t.id == id)
    }

    /// The tab with this id, for changing.
    pub fn sftp_tab_mut(&mut self, id: Uuid) -> Option<&mut SftpTab> {
        self.sftp_tabs.iter_mut().find(|t| t.id == id)
    }

    /// The tab on screen.
    pub fn active_sftp(&self) -> Option<&SftpTab> {
        self.sftp_tabs.get(self.active_sftp_tab)
    }

    /// Opens the host's files, in its tab when it has one.
    pub fn open_sftp_for_host(&mut self, host_id: Uuid) {
        self.open_files_at(host_id, None);
    }

    /// Brings the host's files to the front and goes to `path`, or to the host's start folder
    /// when there is none and the tab is new.
    pub fn open_files_at(&mut self, host_id: Uuid, path: Option<String>) {
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == host_id).cloned() else {
            return;
        };
        self.go_to_tab(MainTab::Sftp);
        if let Some(pos) = self.sftp_tabs.iter().position(|t| t.host_id == host_id) {
            self.sftp_activate(pos);
            if let Some(path) = path {
                let id = self.sftp_tabs[pos].id;
                self.sftp_open_dir(id, path);
            }
            return;
        }
        let path = path
            .or_else(|| host.default_sftp_path.clone().filter(|p| !p.is_empty()))
            .unwrap_or_else(|| ".".into());
        let tab = SftpTab::new(host_id, host.label.clone(), path.clone());
        let id = tab.id;
        self.sftp_tabs.push(tab);
        self.sftp_activate(self.sftp_tabs.len() - 1);
        self.sftp_load(id, path);
    }

    /// Brings the tab at `index` to the front.
    pub fn sftp_activate(&mut self, index: usize) {
        if index < self.sftp_tabs.len() {
            self.active_sftp_tab = index;
        }
    }

    /// Closes a tab and, when it was the host's last one with no transfer running, its
    /// connection.
    pub fn close_sftp_tab(&mut self, tab_id: Uuid) {
        let Some(pos) = self.sftp_tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        let host_id = self.sftp_tabs.remove(pos).host_id;
        if self.active_sftp_tab >= self.sftp_tabs.len() {
            self.active_sftp_tab = self.sftp_tabs.len().saturating_sub(1);
        }
        let in_use = self.sftp_tabs.iter().any(|t| t.host_id == host_id)
            || self.transfers.iter().any(|t| t.host_id == host_id && t.is_active());
        if !in_use && let Some(pool) = self.files.pools.remove(&host_id) {
            if let Some(rt) = &self.rt {
                rt.spawn(async move { pool.close().await });
            }
        }
        if self.files.preview.as_ref().is_some_and(|p| p.tab_id == tab_id) {
            self.files.preview = None;
            if self.page() == Some(super::pages::Page::FilePreview) {
                self.close_page();
            }
        }
    }

    /// Reads `path` for the tab. The answer replaces the list unless the tab moved on.
    pub fn sftp_load(&mut self, tab_id: Uuid, path: String) {
        let Some(tab) = self.sftp_tab_mut(tab_id) else {
            return;
        };
        tab.generation += 1;
        let generation = tab.generation;
        let host_id = tab.host_id;
        if tab.current_path != path {
            tab.set_entries(Vec::new());
            tab.selected.clear();
            tab.selecting = false;
        }
        tab.current_path = path.clone();
        tab.load = Load::Loading;
        self.sftp_run(
            host_id,
            tab_id,
            true,
            move |client| {
                let path = path.clone();
                async move {
                    let resolved = client.canonicalize(&path).await.unwrap_or(path);
                    let entries = client.list_dir(&resolved).await?;
                    Ok((resolved, entries))
                }
            },
            move |state, _, result| state.sftp_loaded(tab_id, generation, result),
        );
    }

    fn sftp_loaded(
        &mut self,
        tab_id: Uuid,
        generation: u64,
        result: Result<(String, Vec<openterm_ssh::SftpEntry>), SshError>,
    ) {
        let Some(tab) = self.sftp_tab_mut(tab_id) else {
            return;
        };
        if tab.generation != generation {
            return;
        }
        match result {
            Ok((path, entries)) => {
                tab.current_path = path.clone();
                tab.set_entries(entries);
                let listed = std::mem::take(&mut tab.selected);
                tab.selected = listed
                    .into_iter()
                    .filter(|p| tab.entries.iter().any(|e| &e.path == p))
                    .collect();
                tab.selecting &= !tab.selected.is_empty();
                tab.load = Load::Ready;
                let host_id = tab.host_id;
                self.remember_folder(host_id, &path);
            }
            Err(e) => tab.load = Load::Failed(LoadFailure::of(&e)),
        }
    }

    /// Lists the folder again.
    pub fn sftp_reload(&mut self, tab_id: Uuid) {
        if let Some(path) = self.sftp_tab(tab_id).map(|t| t.current_path.clone()) {
            self.sftp_load(tab_id, path);
        }
    }

    /// Goes into `path`; Back comes back to the folder left.
    pub fn sftp_open_dir(&mut self, tab_id: Uuid, path: String) {
        let Some(tab) = self.sftp_tab_mut(tab_id) else {
            return;
        };
        if tab.current_path == path && matches!(tab.load, Load::Ready) {
            return;
        }
        let left = tab.current_path.clone();
        if left != path && tab.back.last() != Some(&left) {
            tab.back.push(left);
        }
        self.sftp_load(tab_id, path);
    }

    /// Goes to the folder above.
    pub fn sftp_up(&mut self, tab_id: Uuid) {
        if let Some(path) = self.sftp_tab(tab_id).map(|t| parent_path(&t.current_path)) {
            self.sftp_open_dir(tab_id, path);
        }
    }

    /// One step back inside the file browser: the half-typed thing, the selection, then the
    /// folder visited before. False when the browser has nothing to undo.
    pub fn files_back(&mut self) -> bool {
        let Some(tab) = self.sftp_tabs.get_mut(self.active_sftp_tab) else {
            return false;
        };
        if tab.selecting {
            tab.selecting = false;
            tab.selected.clear();
        } else if tab.filter_open {
            tab.filter_open = false;
            self.edits.sftp_filter = hobel::TextEdit::default();
        } else if self.files.clipboard.is_some() {
            self.files.clipboard = None;
        } else if let Some(previous) = tab.back.pop() {
            let id = tab.id;
            self.sftp_load(id, previous);
        } else {
            return false;
        }
        true
    }

    /// Selects or unselects one row and starts selecting when nothing was selected.
    pub fn sftp_toggle_select(&mut self, tab_id: Uuid, path: &str) {
        let Some(tab) = self.sftp_tab_mut(tab_id) else {
            return;
        };
        if !tab.selected.remove(path) {
            tab.selected.insert(path.to_owned());
        }
        tab.selecting = !tab.selected.is_empty();
    }

    /// Starts selecting with `path` selected.
    pub fn sftp_start_select(&mut self, tab_id: Uuid, path: &str) {
        if let Some(tab) = self.sftp_tab_mut(tab_id) {
            tab.selecting = true;
            tab.selected.insert(path.to_owned());
        }
    }

    /// Selects every listed name that passes the filter and hidden-files setting.
    pub fn sftp_select_all(&mut self, tab_id: Uuid) {
        let filter = self.edits.sftp_filter.text.clone();
        let Some(tab) = self.sftp_tab_mut(tab_id) else {
            return;
        };
        let mut view = tab.view.clone();
        view.filter = filter.trim().to_owned();
        let rows = openterm_ssh::sftp::arrange(&tab.entries, &[], &tab.current_path, &view);
        tab.selected = rows.into_iter().map(|r| r.entry.path).collect();
        tab.selecting = !tab.selected.is_empty();
    }

    /// Stops selecting.
    pub fn sftp_clear_selection(&mut self, tab_id: Uuid) {
        if let Some(tab) = self.sftp_tab_mut(tab_id) {
            tab.selecting = false;
            tab.selected.clear();
        }
    }

    /// Opens or closes the filter field; closing forgets the text.
    pub fn sftp_toggle_filter(&mut self, tab_id: Uuid) {
        let Some(tab) = self.sftp_tab_mut(tab_id) else {
            return;
        };
        tab.filter_open = !tab.filter_open;
        if !tab.filter_open {
            self.edits.sftp_filter = hobel::TextEdit::default();
        }
    }

    /// Shows or hides names that start with a dot.
    pub fn sftp_toggle_hidden(&mut self, tab_id: Uuid) {
        if let Some(tab) = self.sftp_tab_mut(tab_id) {
            tab.view.show_hidden = !tab.view.show_hidden;
        }
    }

    /// Sorts by `key`; choosing the sort already in use reverses it.
    pub fn sftp_sort_by(&mut self, tab_id: Uuid, key: openterm_ssh::sftp::SortKey) {
        if let Some(tab) = self.sftp_tab_mut(tab_id) {
            if tab.view.sort == key {
                tab.view.descending = !tab.view.descending;
            } else {
                tab.view.sort = key;
                tab.view.descending = false;
            }
        }
    }

    /// Asks for a folder path to go to.
    pub fn sftp_ask_path(&mut self, tab_id: Uuid) {
        let Some(current) = self.sftp_tab(tab_id).map(|t| t.current_path.clone()) else {
            return;
        };
        self.ask_text(
            Prompt::new("Go to folder", "Path", "Go", move |state, typed, _| {
                let base = state.sftp_tab(tab_id).map(|t| t.current_path.clone()).unwrap_or_default();
                let path = if typed.starts_with('/') || typed.starts_with('~') {
                    typed
                } else {
                    join_path(&base, &typed)
                };
                state.sftp_open_dir(tab_id, path);
            })
            .initial(current)
            .placeholder("/var/www"),
        );
    }

    /// Whether the tab's folder is starred.
    pub fn sftp_is_bookmarked(&self, tab: &SftpTab) -> bool {
        self.local
            .files
            .bookmarks
            .get(&tab.host_id)
            .is_some_and(|list| list.contains(&tab.current_path))
    }

    /// Stars or unstars the tab's folder.
    pub fn sftp_toggle_bookmark(&mut self, tab_id: Uuid) {
        let Some((host_id, path)) = self
            .sftp_tab(tab_id)
            .map(|t| (t.host_id, t.current_path.clone()))
        else {
            return;
        };
        let list = self.local.files.bookmarks.entry(host_id).or_default();
        let starred = if let Some(at) = list.iter().position(|p| *p == path) {
            list.remove(at);
            false
        } else {
            list.push(path);
            true
        };
        if list.is_empty() {
            self.local.files.bookmarks.remove(&host_id);
        }
        self.save_local();
        self.notify(if starred { "Folder starred." } else { "Star removed." });
    }

    fn remember_folder(&mut self, host_id: Uuid, path: &str) {
        let list = self.local.files.recent.entry(host_id).or_default();
        if list.first().is_some_and(|p| p == path) {
            return;
        }
        list.retain(|p| p != path);
        list.insert(0, path.to_owned());
        list.truncate(RECENT_FOLDERS);
        self.save_local();
    }

    pub(super) fn save_local(&self) {
        if let Some(storage) = &self.storage {
            storage.save_local_state(&self.local);
        }
    }
}

impl State {
    /// Stops every transfer and drops every connection, as when the app is told to quit.
    pub fn sftp_stop_all(&mut self) {
        self.transfers_cancel_all();
        for (_, pool) in self.files.pools.drain() {
            if let Some(rt) = &self.rt {
                rt.spawn(async move { pool.close().await });
            }
        }
    }
}

impl State {
    /// A tap on a row: select it while selecting, otherwise open it.
    pub fn sftp_tap(&mut self, tab_id: Uuid, path: &str) {
        let Some(tab) = self.sftp_tab(tab_id) else {
            return;
        };
        if tab.selecting {
            self.sftp_toggle_select(tab_id, path);
        } else if let Some(entry) = tab.entry(path) {
            if entry.is_dir {
                self.sftp_open_dir(tab_id, path.to_owned());
            } else {
                self.sftp_open_file(tab_id, path.to_owned());
            }
        }
    }

    /// A long press or right click on a row: its menu, or its selection while selecting.
    pub fn sftp_long_press(&mut self, tab_id: Uuid, path: &str) {
        if self.sftp_tab(tab_id).is_some_and(|t| t.selecting) {
            self.sftp_toggle_select(tab_id, path);
        } else {
            self.sftp_entry_actions(tab_id, path.to_owned());
        }
    }
}

#[cfg(test)]
#[path = "sftp_tests.rs"]
mod tests;
