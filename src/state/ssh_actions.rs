use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use hobel::Tx;
use openterm_core::{parse_quick_connect, Host, PortForwardRule, SessionLog, ZellijPolicy};
use openterm_ssh::{
    connect_and_run_pty, scan_subnet_ssh, spawn_port_forward, sync_vault_over_ssh, HostKeyVerdict,
    SftpClient, SshAuthMethod, SshCommand, SshConnectSpec, SshEvent,
};
use openterm_term::TermEvent;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::types::{
    make_known_host, ActiveForward, ConnectionStatus, MainTab, PendingHostKeyPrompt,
    PendingPasswordPrompt, SubmittedPassword, TerminalSession,
};
use super::State;

const MAX_RECONNECT_ATTEMPTS: u32 = 8;
/// Key of the password prompt's text field.
pub const PASSWORD_FIELD_KEY: &str = "password-prompt-field";

fn reconnect_backoff_secs(attempt: u32) -> u64 {
    match attempt {
        0 | 1 => 1,
        2 => 2,
        3 => 4,
        4 => 8,
        5 => 15,
        _ => 30,
    }
}

pub fn sync_pixel_cache(sess: &mut TerminalSession) {
    let live_ids: Vec<(u32, u64)> = sess
        .term
        .visible_placements()
        .into_iter()
        .filter_map(|(pl, _)| {
            sess.term
                .images
                .get(pl.image_id)
                .map(|img| (pl.image_id, img.generation))
        })
        .collect();

    for (id, generation) in &live_ids {
        let up_to_date = sess
            .pixel_cache
            .get(id)
            .is_some_and(|(g, _)| g == generation);
        if !up_to_date
            && let Some(img) = sess.term.images.get(*id) {
                let px = hobel::Pixels::new();
                px.set_shared(img.width, img.height, Arc::clone(&img.rgba));
                sess.pixel_cache.insert(*id, (*generation, px));
            }
    }
    sess.pixel_cache
        .retain(|id, _| sess.term.images.get(*id).is_some());
}

impl State {
    pub fn build_connect_spec(&self, host: &Host, cols: u32, rows: u32) -> SshConnectSpec {
        let mut auth = Vec::new();
        if let Some(key_id) = host.key_id.or_else(|| {
            host.identity_id
                .and_then(|id| self.vault.identities.iter().find(|i| i.id == id))
                .and_then(|i| i.key_id)
        })
            && let Some(k) = self.vault.keys.iter().find(|k| k.id == key_id) {
                if let Some(pem) = &k.private_key_pem {
                    auth.push(SshAuthMethod::KeyPem {
                        pem: pem.clone(),
                        passphrase: k.passphrase.clone(),
                    });
                }
                if let Some(path) = &k.source_path {
                    auth.push(SshAuthMethod::KeyFile {
                        path: path.clone(),
                        passphrase: k.passphrase.clone(),
                    });
                }
            }
        if let Some(path) = &host.identity_file_path {
            auth.push(SshAuthMethod::KeyFile {
                path: path.clone(),
                passphrase: None,
            });
        }
        if let Some(pw) = host.password.clone().or_else(|| {
            host.identity_id
                .and_then(|id| self.vault.identities.iter().find(|i| i.id == id))
                .and_then(|i| i.password.clone())
        })
            && !pw.is_empty() {
                auth.push(SshAuthMethod::Password(pw));
            }
        if let Some(pw) = self.session_passwords.get(&host.id) {
            auth.push(SshAuthMethod::Password(pw.clone()));
        }
        auth.push(SshAuthMethod::AutoLocalKeys);

        let jump_host = host
            .jump_host_id
            .and_then(|jid| self.vault.hosts.iter().find(|h| h.id == jid))
            .map(|jh| Box::new(self.build_connect_spec(jh, 80, 24)))
            .or_else(|| {
                let raw = host.proxy_jump_spec.as_deref()?.trim();
                if raw.is_empty() || raw.eq_ignore_ascii_case("none") {
                    return None;
                }
                let first_hop = raw.split(',').next()?.trim();
                if let Some(jh) = self
                    .vault
                    .hosts
                    .iter()
                    .find(|h| h.id != host.id && (h.label == first_hop || h.hostname == first_hop))
                {
                    return Some(Box::new(self.build_connect_spec(jh, 80, 24)));
                }
                let target = parse_quick_connect(first_hop).ok()?;
                let mut tmp = Host::new(target.hostname.clone(), target.hostname);
                tmp.port = target.port;
                tmp.username = target.username.unwrap_or_else(|| host.username.clone());
                Some(Box::new(self.build_connect_spec(&tmp, 80, 24)))
            });

        let (zellij_detect, zellij_auto_attach) = match &host.zellij {
            ZellijPolicy::Off => (false, None),
            ZellijPolicy::Detect => (true, None),
            ZellijPolicy::AutoAttach { session } => (true, Some(session.clone())),
            ZellijPolicy::PromptPicker => (true, None),
        };

        let user = if !host.username.is_empty() {
            host.username.clone()
        } else {
            host.identity_id
                .and_then(|id| self.vault.identities.iter().find(|i| i.id == id))
                .map(|i| i.username.clone())
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| "root".into())
        };

        SshConnectSpec {
            host: host.hostname.clone(),
            port: host.port,
            user,
            auth,
            known_hosts: self.vault.known_hosts.clone(),
            keepalive_secs: if host.keepalive_secs == 0 {
                15
            } else {
                host.keepalive_secs
            },
            forward_agent: host.forward_agent,
            env_vars: host.env_vars.clone(),
            cols,
            rows,
            startup_command: host.startup_command.clone().or_else(|| {
                host.startup_snippet_id
                    .and_then(|sid| self.vault.snippets.iter().find(|s| s.id == sid))
                    .map(|s| s.script.clone())
            }),
            zellij_auto_attach,
            zellij_detect,
            jump_host,
            auto_trust_unknown: false,
        }
    }

    pub fn connect_host(&mut self, host_id: Uuid, tx: &mut Tx) {
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == host_id).cloned() else {
            return;
        };
        if let Some(h) = self.vault.hosts.iter_mut().find(|h| h.id == host_id) {
            h.last_connected_at = Some(Utc::now());
        }
        self.persist_vault();

        let session_id = Uuid::new_v4();
        let (cols, rows) = (80u16, 28u16);
        let mut sess = TerminalSession::new(
            session_id,
            Some(host.id),
            host.label.clone(),
            host.display_address(),
            cols,
            rows,
            self.vault.settings.scrollback_lines as usize,
        );
        sess.theme_id = host.theme_id.clone();
        sess.font_size = host.font_size;
        sess.term.image_protocols_enabled = self.vault.settings.image_protocols_enabled;
        let spec = self.build_connect_spec(&host, u32::from(cols), u32::from(rows));
        sess.last_spec = Some(spec.clone());
        self.sessions.push(sess);
        self.active_session = Some(session_id);

        self.spawn_session_transport(session_id, spec);
        tx.instant();
    }

    fn spawn_session_transport(&mut self, session_id: Uuid, mut spec: SshConnectSpec) {
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) {
            spec.cols = u32::from(sess.term.cols().max(20));
            spec.rows = u32::from(sess.term.rows().max(6));
            spec.known_hosts = self.vault.known_hosts.clone();
            sess.zellij_link.reset_transport();
            if spec.startup_command.is_none()
                && let Some(active) = &sess.zellij.active_session
            {
                spec.zellij_auto_attach = Some(active.clone());
            }
            match (&spec.startup_command, &spec.zellij_auto_attach) {
                (None, Some(name)) => sess.zellij.begin_attach(name),
                _ => sess.zellij.clear_attachment(),
            }
            let (cmd_tx, cmd_rx) = mpsc::channel::<SshCommand>(64);
            let (ev_tx, mut ev_rx) = mpsc::channel::<SshEvent>(256);
            sess.cmd_tx = Some(cmd_tx);
            sess.status = ConnectionStatus::Connecting;
            sess.status_text = if sess.reconnect_attempt > 0 {
                format!("Reconnecting (attempt {})...", sess.reconnect_attempt)
            } else {
                format!("Connecting to {}:{}...", spec.host, spec.port)
            };
            sess.last_spec = Some(spec.clone());

            rt.spawn(async move {
                connect_and_run_pty(spec, cmd_rx, ev_tx).await;
            });

            rt.spawn(async move {
                while let Some(ev) = ev_rx.recv().await {
                    let h = handle.clone();
                    h.update_if(move |state, tx| state.handle_ssh_event(session_id, ev, tx));
                }
            });
        }
    }

    pub fn reconnect_session(&mut self, session_id: Uuid, tx: &mut Tx) {
        let info = self.sessions.iter_mut().find(|s| s.id == session_id).map(|sess| {
            sess.user_closed = false;
            sess.auto_reconnect = true;
            sess.reconnect_attempt = 0;
            (
                sess.host_id,
                u32::from(sess.term.cols()),
                u32::from(sess.term.rows()),
                sess.last_spec.clone(),
            )
        });
        let spec = info.and_then(|(hid, cols, rows, fallback)| {
            hid.and_then(|id| self.vault.hosts.iter().find(|h| h.id == id).cloned())
                .map(|h| self.build_connect_spec(&h, cols, rows))
                .or(fallback)
        });
        if let Some(s) = spec {
            self.spawn_session_transport(session_id, s);
            tx.instant();
        }
    }

    pub fn check_dropped_sessions(&mut self, tx: &mut Tx) {
        let to_reconnect: Vec<Uuid> = self
            .sessions
            .iter()
            .filter(|s| {
                !s.user_closed
                    && s.auto_reconnect
                    && s.cmd_tx.is_none()
                    && matches!(s.status, ConnectionStatus::Closed | ConnectionStatus::Error)
            })
            .map(|s| s.id)
            .collect();
        for sid in to_reconnect {
            self.reconnect_session(sid, tx);
        }
    }

    fn schedule_reconnect(&mut self, session_id: Uuid) {
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        let (attempt, spec) = {
            let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
                return;
            };
            if sess.user_closed
                || !sess.auto_reconnect
                || sess.reconnect_attempt >= MAX_RECONNECT_ATTEMPTS
            {
                return;
            }
            sess.reconnect_attempt += 1;
            let delay = reconnect_backoff_secs(sess.reconnect_attempt);
            sess.status_text = format!(
                "Network lost — reconnecting in {delay}s ({}/{MAX_RECONNECT_ATTEMPTS})",
                sess.reconnect_attempt
            );
            (sess.reconnect_attempt, sess.last_spec.clone())
        };
        let Some(spec) = spec else {
            return;
        };
        let delay = reconnect_backoff_secs(attempt);
        rt.spawn(async move {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            handle.update_if(move |state, _| {
                let should_go = state.sessions.iter().any(|s| {
                    s.id == session_id
                        && !s.user_closed
                        && s.auto_reconnect
                        && s.cmd_tx.is_none()
                        && s.reconnect_attempt == attempt
                });
                if should_go {
                    state.spawn_session_transport(session_id, spec);
                    return true;
                }
                false
            });
        });
    }

    pub fn handle_ssh_event(&mut self, session_id: Uuid, ev: SshEvent, tx: &mut Tx) -> bool {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
            return false;
        };
        match ev {
            SshEvent::Banner(b) => {
                sess.banner = Some(b);
                true
            }
            SshEvent::Connected { server_addr } => {
                let was_reconnect = sess.reconnect_attempt > 0;
                sess.status = ConnectionStatus::Connected;
                sess.status_text = format!("Connected to {server_addr}");
                sess.reconnect_attempt = 0;
                if was_reconnect {
                    sess.term.feed(
                        format!("\r\n\x1b[32m[Reconnected to {server_addr}]\x1b[0m\r\n").as_bytes(),
                    );
                }
                let cols = sess.term.cols();
                let rows = sess.term.rows();
                sess.send_resize(cols, rows);
                self.accept_submitted_password(session_id);
                true
            }
            SshEvent::Data(bytes) => {
                if self.vault.settings.save_session_logs && sess.log_buffer.len() < 256 * 1024 {
                    let s = String::from_utf8_lossy(&bytes);
                    sess.log_buffer.push_str(&s);
                }
                sess.term.feed(&bytes);
                sess.watch_for_zellij_client(&bytes);
                sync_pixel_cache(sess);
                let term_events = sess.term.drain_events();
                let mut clip_write = None;
                for tev in term_events {
                    match tev {
                        TermEvent::PtyWrite(resp) => sess.send_bytes(resp),
                        TermEvent::Title(t) => {
                            if !t.is_empty() {
                                sess.title = t;
                            }
                        }
                        TermEvent::Bell => {
                            tx.haptic(hobel::Haptic::Selection);
                        }
                        TermEvent::ClipboardWrite(b64) => {
                            clip_write = Some(b64);
                        }
                        _ => {}
                    }
                }
                if let Some(b64) = clip_write
                    && !matches!(
                        self.vault.settings.osc52_policy,
                        openterm_core::Osc52Policy::Disabled
                    ) {
                        use base64::Engine as _;
                        if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64)
                            && let Ok(text) = String::from_utf8(decoded) {
                                tx.copy(&text);
                            }
                    }
                true
            }
            SshEvent::HostKeyPrompt { info, reply } => {
                self.host_key_prompt = Some(PendingHostKeyPrompt {
                    session_id,
                    info,
                    reply: Some(reply),
                });
                true
            }
            SshEvent::PasswordPrompt { info, reply } => {
                let host_id = sess.host_id;
                self.open_password_prompt(session_id, host_id, info, reply, tx);
                true
            }
            SshEvent::Zellij(notice) => self.handle_zellij_notice(session_id, notice, tx),
            SshEvent::Error(msg) => {
                sess.status = ConnectionStatus::Error;
                sess.status_text = msg.clone();
                sess.term
                    .feed(format!("\r\n\x1b[31m[OpenTerm error: {msg}]\x1b[0m\r\n").as_bytes());
                true
            }
            SshEvent::Closed {
                reason,
                user_initiated,
            } => {
                let auth_or_key_fail = reason.to_ascii_lowercase().contains("auth")
                    || reason.to_ascii_lowercase().contains("host key")
                    || reason.to_ascii_lowercase().contains("reject");
                if sess.status != ConnectionStatus::Error {
                    sess.status = ConnectionStatus::Closed;
                }
                sess.status_text = format!("Closed ({reason})");
                sess.cmd_tx = None;
                let log_content = std::mem::take(&mut sess.log_buffer);
                let host_id = sess.host_id;
                let host_label = sess.title.clone();
                let started_at = sess.started_at;
                let want_reconnect = !user_initiated
                    && !sess.user_closed
                    && sess.auto_reconnect
                    && !auth_or_key_fail
                    && reason != "exit 0";
                if self.vault.settings.save_session_logs && !log_content.trim().is_empty() {
                    self.vault.session_logs.insert(
                        0,
                        SessionLog {
                            id: Uuid::new_v4(),
                            host_id,
                            host_label,
                            started_at,
                            ended_at: Some(Utc::now()),
                            bookmarked: false,
                            comment: String::new(),
                            content: log_content,
                        },
                    );
                    if self.vault.session_logs.len() > 50 {
                        self.vault.session_logs.truncate(50);
                    }
                    self.persist_vault();
                }
                if want_reconnect {
                    self.schedule_reconnect(session_id);
                }
                true
            }
        }
    }

    pub fn resolve_host_key_prompt(&mut self, verdict: HostKeyVerdict) {
        let Some(mut prompt) = self.host_key_prompt.take() else {
            return;
        };
        if verdict == HostKeyVerdict::TrustAndRemember {
            let entry = make_known_host(&prompt.info);
            self.vault
                .known_hosts
                .retain(|k| !(k.host_pattern == entry.host_pattern && k.algorithm == entry.algorithm));
            self.vault.known_hosts.push(entry);
            self.persist_vault();
        }
        if let Some(reply) = prompt.reply.take() {
            let _ = reply.send(verdict);
        }
    }

    /// Shows the password prompt for connection `conn_id` and puts the cursor in its field.
    pub fn open_password_prompt(
        &mut self,
        conn_id: Uuid,
        host_id: Option<Uuid>,
        info: openterm_ssh::PasswordPromptInfo,
        reply: tokio::sync::oneshot::Sender<Option<String>>,
        tx: &mut Tx,
    ) {
        let save = self
            .submitted_password
            .as_ref()
            .is_some_and(|p| p.conn_id == conn_id && p.save);
        self.edits.password_prompt = hobel::TextEdit::default();
        self.password_prompt = Some(PendingPasswordPrompt {
            conn_id,
            host_id,
            info,
            save,
            reply: Some(reply),
        });
        tx.focus(PASSWORD_FIELD_KEY, false);
    }

    /// Sends the typed password (`Some`) or a cancel (`None`) back to the waiting connection.
    pub fn resolve_password_prompt(&mut self, submit: bool) {
        let Some(mut prompt) = self.password_prompt.take() else {
            return;
        };
        let password = std::mem::take(&mut self.edits.password_prompt.text);
        self.edits.password_prompt = hobel::TextEdit::default();
        let answer = (submit && !password.is_empty()).then_some(password);
        if let Some(pw) = &answer {
            self.submitted_password = Some(SubmittedPassword {
                conn_id: prompt.conn_id,
                host_id: prompt.host_id,
                password: pw.clone(),
                save: prompt.save,
            });
        }
        if let Some(reply) = prompt.reply.take() {
            let _ = reply.send(answer);
        }
    }

    /// Connection `conn_id` signed in: remember the password it was given for this run, and in
    /// the vault when the user asked to save it.
    pub fn accept_submitted_password(&mut self, conn_id: Uuid) {
        let Some(sub) = self.submitted_password.take_if(|s| s.conn_id == conn_id) else {
            return;
        };
        let Some(host_id) = sub.host_id else { return };
        if sub.save
            && let Some(host) = self.vault.hosts.iter_mut().find(|h| h.id == host_id)
        {
            host.password = Some(sub.password.clone());
            self.persist_vault();
        }
        self.session_passwords.insert(host_id, sub.password);
    }

    pub fn handle_open_url(&mut self, url: &str, tx: &mut Tx) {
        if url.starts_with("ssh://") || url.starts_with("sftp://") {
            self.edits.quick_connect = hobel::TextEdit::new(url);
            if let Ok(target) = parse_quick_connect(url) {
                let mut h = Host::new(target.hostname.clone(), target.hostname);
                h.port = target.port;
                h.username = target.username.unwrap_or_else(|| "root".into());
                let hid = h.id;
                self.vault.hosts.push(h);
                self.persist_vault();
                if target.protocol == "sftp" {
                    self.open_sftp_for_host(hid);
                } else {
                    self.connect_host(hid, tx);
                }
                return;
            }
        }
        self.toast = Some(format!("Opened link: {url}"));
    }

    pub fn handle_received_share(&mut self, shared: hobel::SharedContent, _tx: &mut Tx) {
        if let Some(txt) = shared.text() {
            if let Some(sess) = self.active_session_mut() {
                let bytes = openterm_term::encode_paste(txt, sess.term.bracketed_paste());
                sess.send_bytes(bytes);
                self.toast = Some("Pasted shared text.".into());
            } else {
                self.edits.quick_connect = hobel::TextEdit::new(txt);
                self.main_tab = MainTab::Connections;
            }
        } else if let Some(first) = shared.files().first() {
            let name = first.name().to_owned();
            let name = if name.is_empty() { "shared.bin".into() } else { name };
            let bytes = match first.read_bytes() {
                Ok(b) => b,
                Err(e) => {
                    self.toast = Some(format!("Share read failed: {e}"));
                    return;
                }
            };
            let Some(host_id) = self.active_session_ref().and_then(|s| s.host_id) else {
                self.toast = Some("Open an SSH session first to upload shared files.".into());
                return;
            };
            let Some(host) = self.vault.hosts.iter().find(|h| h.id == host_id).cloned() else {
                return;
            };
            let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
                return;
            };
            let spec = self.build_connect_spec(&host, 80, 24);
            let sess_id = self.active_session;
            rt.spawn(async move {
                let res = async {
                    let client = SftpClient::connect(&spec).await?;
                    client.upload_temp_file(&name, &bytes).await
                }
                .await;
                handle.update_if(move |state, _| {
                    match res {
                        Ok(remote_path) => {
                            if let Some(sid) = sess_id
                                && let Some(s) = state.sessions.iter().find(|x| x.id == sid) {
                                    let q = openterm_zellij::shell_quote(&remote_path);
                                    s.send_bytes(format!("{q} ").into_bytes());
                                }
                            state.toast = Some(format!("Uploaded {remote_path}"));
                        }
                        Err(e) => {
                            state.toast = Some(format!("Upload failed: {e}"));
                        }
                    }
                    true
                });
            });
        }
    }

    pub fn start_port_forward(&mut self, rule: PortForwardRule) {
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == rule.host_id).cloned() else {
            return;
        };
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        let rule_id = rule.id;
        self.active_forwards.retain(|f| f.rule.id != rule_id);
        self.active_forwards.push(ActiveForward {
            rule: rule.clone(),
            handle: None,
            status: "Starting...".into(),
            active: false,
        });
        let spec = self.build_connect_spec(&host, 80, 24);
        rt.spawn(async move {
            let res = spawn_port_forward(spec, rule).await;
            handle.update_if(move |state, _| {
                if let Some(f) = state.active_forwards.iter_mut().find(|f| f.rule.id == rule_id) {
                    match res {
                        Ok(fh) => {
                            f.handle = Some(fh);
                            f.status = "Active".into();
                            f.active = true;
                        }
                        Err(e) => {
                            f.status = e.to_string();
                            f.active = false;
                        }
                    }
                    return true;
                }
                false
            });
        });
    }

    pub fn stop_port_forward(&mut self, rule_id: Uuid) {
        if let Some(f) = self.active_forwards.iter_mut().find(|f| f.rule.id == rule_id) {
            if let Some(h) = f.handle.take() {
                h.stop();
            }
            f.active = false;
            f.status = "Stopped".into();
        }
    }

    pub fn run_ssh_sync(&mut self) {
        let Some(remote_id) = self.vault.sync.remote_host_id else {
            self.sync_draft.status = "Select an SSH host for sync first.".into();
            return;
        };
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == remote_id).cloned() else {
            self.sync_draft.status = "Configured sync host no longer exists.".into();
            return;
        };
        if self.sync_draft.passphrase.trim().is_empty() {
            self.sync_draft.status = "Enter a vault encryption passphrase.".into();
            return;
        }
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        let passphrase = self.sync_draft.passphrase.clone();
        crate::platform::store_sync_passphrase(&passphrase);
        let remote_path = self.vault.sync.remote_path.clone();
        let include_secrets = self.vault.sync.sync_keys_and_passwords;
        let local_snapshot = self.vault.clone();
        let spec = self.build_connect_spec(&host, 80, 24);
        self.sync_draft.busy = true;
        self.sync_draft.status = format!("Syncing via {}...", host.label);
        rt.spawn(async move {
            let res = sync_vault_over_ssh(
                &spec,
                &remote_path,
                &local_snapshot,
                &passphrase,
                include_secrets,
            )
            .await;
            handle.update_if(move |state, _| {
                state.sync_draft.busy = false;
                match res {
                    Ok(outcome) => {
                        state.vault = outcome.merged;
                        state.persist_vault();
                        state.sync_draft.status = format!(
                            "Synced {} (+{} hosts, {} updated)",
                            outcome.remote_path,
                            outcome.report.hosts_added,
                            outcome.report.hosts_updated
                        );
                    }
                    Err(e) => {
                        state.sync_draft.status = format!("Sync failed: {e}");
                    }
                }
                true
            });
        });
    }

    pub fn scan_lan_ssh(&mut self, prefix: String) {
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        self.lan_scanning = true;
        self.lan_results.clear();
        rt.spawn(async move {
            let found = scan_subnet_ssh(&prefix, 22).await;
            handle.update_if(move |state, _| {
                state.lan_scanning = false;
                state.lan_results = found;
                true
            });
        });
    }
}

#[cfg(test)]
#[path = "password_prompt_tests.rs"]
mod password_prompt_tests;
