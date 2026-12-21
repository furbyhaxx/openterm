use std::sync::Arc;

use openterm_ssh::{
    SftpClient, SshError, SshEvent, TransferDirection, TransferProgress, TransferStatus,
};
use tokio::sync::{mpsc, Mutex};
use uuid::Uuid;

use super::types::{MainTab, PendingHostKeyPrompt, SftpTab};
use super::State;

const SFTP_PREVIEW_MAX_BYTES: usize = 512 * 1024;

fn is_transient_sftp_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("disconnect")
        || lower.contains("closed")
        || lower.contains("eof")
        || lower.contains("broken pipe")
        || lower.contains("reset")
        || lower.contains("timed out")
        || lower.contains("channel")
}

impl State {
    fn sftp_pool_slot(&mut self, tab_id: Uuid) -> Arc<Mutex<Option<SftpClient>>> {
        Arc::clone(
            self.sftp_clients
                .entry(tab_id)
                .or_insert_with(|| Arc::new(Mutex::new(None))),
        )
    }

    pub fn open_sftp_for_host(&mut self, host_id: Uuid) {
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == host_id).cloned() else {
            return;
        };
        let path = host
            .default_sftp_path
            .clone()
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| ".".into());
        let tab_id = Uuid::new_v4();
        self.sftp_tabs.push(SftpTab {
            id: tab_id,
            host_id,
            title: host.label.clone(),
            current_path: path.clone(),
            entries: Vec::new(),
            loading: true,
            error: None,
            preview_path: None,
            preview_text: String::new(),
            preview_truncated: false,
            editing: false,
            filter: String::new(),
            new_dir_open: false,
            new_dir_name: String::new(),
            rename_target: None,
        });
        self.active_sftp_tab = self.sftp_tabs.len() - 1;
        self.active_session = None;
        self.main_tab = MainTab::Sftp;
        self.load_sftp_dir(tab_id, path);
    }

    fn spawn_sftp_op<T, F, Fut>(
        &mut self,
        tab_id: Uuid,
        op: F,
        apply: impl FnOnce(&mut State, Result<T, SshError>) -> bool + Send + 'static,
    ) where
        T: Send + 'static,
        F: Fn(SftpClient) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(SftpClient, T), SshError>> + Send + 'static,
    {
        let Some(tab) = self.sftp_tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == tab.host_id).cloned() else {
            return;
        };
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        let slot = self.sftp_pool_slot(tab_id);
        let spec = self.build_connect_spec(&host, 80, 24);
        let host_id = host.id;
        let (ev_tx, mut ev_rx) = mpsc::channel::<SshEvent>(16);
        let h_prompt = handle.clone();
        rt.spawn(async move {
            while let Some(ev) = ev_rx.recv().await {
                match ev {
                    SshEvent::HostKeyPrompt { info, reply } => {
                        h_prompt.update_if(move |state, _| {
                            state.host_key_prompt = Some(PendingHostKeyPrompt {
                                session_id: tab_id,
                                info,
                                reply: Some(reply),
                            });
                            true
                        });
                    }
                    SshEvent::PasswordPrompt { info, reply } => {
                        h_prompt.update_if(move |state, tx| {
                            state.open_password_prompt(tab_id, Some(host_id), info, reply, tx);
                            true
                        });
                    }
                    _ => {}
                }
            }
        });
        rt.spawn(async move {
            let mut last_err = None;
            for attempt in 0..2 {
                let maybe_client = {
                    let mut guard = slot.lock().await;
                    match guard.take() {
                        Some(c) if !c.is_closed() => Ok(c),
                        _ => SftpClient::connect_with_events(&spec, Some(&ev_tx)).await,
                    }
                };
                let client = match maybe_client {
                    Ok(c) => c,
                    Err(e) => {
                        last_err = Some(e);
                        break;
                    }
                };
                match op(client).await {
                    Ok((returned, val)) => {
                        *slot.lock().await = Some(returned);
                        handle.update_if(move |state, _| {
                            state.accept_submitted_password(tab_id);
                            apply(state, Ok(val))
                        });
                        return;
                    }
                    Err(e) => {
                        let retry = attempt == 0 && is_transient_sftp_error(&e.to_string());
                        last_err = Some(e);
                        if !retry {
                            break;
                        }
                    }
                }
            }
            let err = last_err.unwrap_or(SshError::Closed);
            handle.update_if(move |state, _| apply(state, Err(err)));
        });
    }

    pub fn load_sftp_dir(&mut self, tab_id: Uuid, path: String) {
        if let Some(tab) = self.sftp_tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.loading = true;
            tab.error = None;
        }
        let path_clone = path.clone();
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let p = path_clone.clone();
                async move {
                    let resolved = client.canonicalize(&p).await.unwrap_or(p);
                    let entries = client.list_dir(&resolved).await?;
                    Ok((client, (resolved, entries)))
                }
            },
            move |state, res| {
                if let Some(tab) = state.sftp_tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.loading = false;
                    match res {
                        Ok((resolved, entries)) => {
                            tab.current_path = resolved;
                            tab.entries = entries;
                            tab.error = None;
                        }
                        Err(e) => {
                            tab.error = Some(e.to_string());
                        }
                    }
                    return true;
                }
                false
            },
        );
    }

    pub fn preview_sftp_file(&mut self, tab_id: Uuid, remote_path: String) {
        if let Some(tab) = self.sftp_tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.loading = true;
            tab.error = None;
        }
        let rp = remote_path.clone();
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let p = rp.clone();
                async move {
                    let (bytes, truncated) =
                        client.read_bytes_capped(&p, SFTP_PREVIEW_MAX_BYTES).await?;
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    Ok((client, (text, truncated)))
                }
            },
            move |state, res| {
                if let Some(tab) = state.sftp_tabs.iter_mut().find(|t| t.id == tab_id) {
                    tab.loading = false;
                    match res {
                        Ok((text, truncated)) => {
                            tab.preview_path = Some(remote_path);
                            tab.preview_text = text.clone();
                            tab.preview_truncated = truncated;
                            tab.editing = false;
                            state.edits.sftp_editor = hobel::TextEdit::new(&text);
                        }
                        Err(e) => {
                            tab.error = Some(e.to_string());
                        }
                    }
                    return true;
                }
                false
            },
        );
    }

    pub fn save_sftp_file(&mut self, tab_id: Uuid, remote_path: String, content: String) {
        let rp = remote_path.clone();
        let bytes = Arc::new(content.clone().into_bytes());
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let p = rp.clone();
                let b = Arc::clone(&bytes);
                async move {
                    client.write_bytes(&p, &b).await?;
                    Ok((client, ()))
                }
            },
            move |state, res| {
                if let Some(tab) = state.sftp_tabs.iter_mut().find(|t| t.id == tab_id) {
                    match res {
                        Ok(()) => {
                            tab.preview_text = content;
                            tab.editing = false;
                            state.toast = Some(format!("Saved {remote_path}"));
                        }
                        Err(e) => {
                            tab.error = Some(e.to_string());
                        }
                    }
                    return true;
                }
                false
            },
        );
    }

    pub fn create_sftp_dir(&mut self, tab_id: Uuid, name: String) {
        let clean = name.trim().to_owned();
        if clean.is_empty() {
            return;
        }
        let Some(cur) = self
            .sftp_tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| t.current_path.clone())
        else {
            return;
        };
        let target = format!("{}/{clean}", cur.trim_end_matches('/'));
        let target_clone = target.clone();
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let p = target_clone.clone();
                async move {
                    client.mkdir(&p).await?;
                    Ok((client, ()))
                }
            },
            move |state, res| {
                match res {
                    Ok(()) => {
                        if let Some(t) = state.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                            t.new_dir_open = false;
                            t.new_dir_name.clear();
                        }
                        state.edits.sftp_new_dir = hobel::TextEdit::default();
                        state.toast = Some(format!("Created {target}"));
                        state.load_sftp_dir(tab_id, cur);
                    }
                    Err(e) => {
                        if let Some(t) = state.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                            t.error = Some(e.to_string());
                        }
                    }
                }
                true
            },
        );
    }

    pub fn rename_sftp_entry(&mut self, tab_id: Uuid, old_path: String, new_name: String) {
        let clean = new_name.trim().to_owned();
        if clean.is_empty() {
            return;
        }
        let Some(cur) = self
            .sftp_tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| t.current_path.clone())
        else {
            return;
        };
        let parent = old_path
            .rsplit_once('/')
            .map(|(p, _)| if p.is_empty() { "/" } else { p })
            .unwrap_or("/");
        let new_path = format!("{}/{clean}", parent.trim_end_matches('/'));
        let op_old = old_path.clone();
        let op_new = new_path.clone();
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let o = op_old.clone();
                let n = op_new.clone();
                async move {
                    client.rename(&o, &n).await?;
                    Ok((client, ()))
                }
            },
            move |state, res| {
                if let Some(t) = state.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                    t.rename_target = None;
                }
                state.edits.sftp_rename = hobel::TextEdit::default();
                match res {
                    Ok(()) => {
                        state.toast = Some(format!("Renamed to {clean}"));
                        state.load_sftp_dir(tab_id, cur);
                    }
                    Err(e) => {
                        if let Some(t) = state.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                            t.error = Some(e.to_string());
                        }
                    }
                }
                true
            },
        );
    }

    pub fn delete_sftp_entry(&mut self, tab_id: Uuid, remote_path: String, is_dir: bool) {
        let Some(cur) = self
            .sftp_tabs
            .iter()
            .find(|t| t.id == tab_id)
            .map(|t| t.current_path.clone())
        else {
            return;
        };
        let rp = remote_path.clone();
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let p = rp.clone();
                async move {
                    if is_dir {
                        client.remove_dir(&p).await?;
                    } else {
                        client.remove_file(&p).await?;
                    }
                    Ok((client, ()))
                }
            },
            move |state, res| {
                match res {
                    Ok(()) => {
                        state.toast = Some(format!("Deleted {remote_path}"));
                        state.load_sftp_dir(tab_id, cur);
                    }
                    Err(e) => {
                        if let Some(t) = state.sftp_tabs.iter_mut().find(|x| x.id == tab_id) {
                            t.error = Some(e.to_string());
                        }
                    }
                }
                true
            },
        );
    }

    pub fn upload_sftp_file(&mut self, tab_id: Uuid, local_path: String, file_name: String) {
        let Some(tab) = self.sftp_tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let cur = tab.current_path.clone();
        let host_label = tab.title.clone();
        let remote_path = format!("{}/{}", cur.trim_end_matches('/'), file_name);
        let xfer_id = Uuid::new_v4();
        let total = std::fs::metadata(&local_path).map(|m| m.len()).unwrap_or(0);
        self.transfers.insert(
            0,
            TransferProgress {
                id: xfer_id,
                direction: TransferDirection::Upload,
                host_label,
                file_name: file_name.clone(),
                local_path: local_path.clone(),
                remote_path: remote_path.clone(),
                bytes_done: 0,
                total_bytes: total,
                status: TransferStatus::Running,
            },
        );
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let lp = local_path.clone();
                let rp = remote_path.clone();
                let h = handle.clone();
                async move {
                    let bytes = client
                        .upload_local_file(&lp, &rp, move |done, tot| {
                            let h2 = h.clone();
                            h2.update_if(move |st, _| {
                                if let Some(tr) = st.transfers.iter_mut().find(|x| x.id == xfer_id) {
                                    tr.bytes_done = done;
                                    tr.total_bytes = tot;
                                    return true;
                                }
                                false
                            });
                        })
                        .await?;
                    Ok((client, bytes))
                }
            },
            move |state, res| {
                if let Some(tr) = state.transfers.iter_mut().find(|x| x.id == xfer_id) {
                    match &res {
                        Ok(bytes) => {
                            tr.bytes_done = *bytes;
                            tr.total_bytes = tr.total_bytes.max(*bytes);
                            tr.status = TransferStatus::Done;
                        }
                        Err(e) => {
                            tr.status = TransferStatus::Failed(e.to_string());
                        }
                    }
                }
                if res.is_ok() {
                    state.toast = Some(format!("Uploaded {file_name}"));
                    state.load_sftp_dir(tab_id, cur);
                }
                true
            },
        );
    }

    pub fn download_sftp_file(
        &mut self,
        tab_id: Uuid,
        remote_path: String,
        file_name: String,
        local_path: String,
    ) {
        let Some(tab) = self.sftp_tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let host_label = tab.title.clone();
        let xfer_id = Uuid::new_v4();
        self.transfers.insert(
            0,
            TransferProgress {
                id: xfer_id,
                direction: TransferDirection::Download,
                host_label,
                file_name: file_name.clone(),
                local_path: local_path.clone(),
                remote_path: remote_path.clone(),
                bytes_done: 0,
                total_bytes: 0,
                status: TransferStatus::Running,
            },
        );
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let rp = remote_path.clone();
                let lp = local_path.clone();
                let h = handle.clone();
                async move {
                    let bytes = client
                        .download_to_local_file(&rp, &lp, move |done, tot| {
                            let h2 = h.clone();
                            h2.update_if(move |st, _| {
                                if let Some(tr) = st.transfers.iter_mut().find(|x| x.id == xfer_id) {
                                    tr.bytes_done = done;
                                    tr.total_bytes = tot;
                                    return true;
                                }
                                false
                            });
                        })
                        .await?;
                    Ok((client, bytes))
                }
            },
            move |state, res| {
                if let Some(tr) = state.transfers.iter_mut().find(|x| x.id == xfer_id) {
                    match &res {
                        Ok(bytes) => {
                            tr.bytes_done = *bytes;
                            tr.total_bytes = tr.total_bytes.max(*bytes);
                            tr.status = TransferStatus::Done;
                        }
                        Err(e) => {
                            tr.status = TransferStatus::Failed(e.to_string());
                        }
                    }
                }
                if res.is_ok() {
                    state.toast = Some(format!("Downloaded {file_name}"));
                }
                true
            },
        );
    }

    pub fn upload_sftp_bytes(&mut self, tab_id: Uuid, file_name: String, bytes: Vec<u8>) {
        let Some(tab) = self.sftp_tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        let cur = tab.current_path.clone();
        let host_label = tab.title.clone();
        let remote_path = format!("{}/{}", cur.trim_end_matches('/'), file_name);
        let total = bytes.len() as u64;
        let xfer_id = Uuid::new_v4();
        self.transfers.insert(
            0,
            TransferProgress {
                id: xfer_id,
                direction: TransferDirection::Upload,
                host_label,
                file_name: file_name.clone(),
                local_path: file_name.clone(),
                remote_path: remote_path.clone(),
                bytes_done: 0,
                total_bytes: total,
                status: TransferStatus::Running,
            },
        );
        let data = Arc::new(bytes);
        self.spawn_sftp_op(
            tab_id,
            move |client| {
                let rp = remote_path.clone();
                let d = Arc::clone(&data);
                async move {
                    client.write_bytes(&rp, &d).await?;
                    Ok((client, d.len() as u64))
                }
            },
            move |state, res| {
                if let Some(tr) = state.transfers.iter_mut().find(|x| x.id == xfer_id) {
                    match &res {
                        Ok(n) => {
                            tr.bytes_done = *n;
                            tr.total_bytes = *n;
                            tr.status = TransferStatus::Done;
                        }
                        Err(e) => {
                            tr.status = TransferStatus::Failed(e.to_string());
                        }
                    }
                }
                if res.is_ok() {
                    state.toast = Some(format!("Uploaded {file_name}"));
                    state.load_sftp_dir(tab_id, cur);
                }
                true
            },
        );
    }
}
