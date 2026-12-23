use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use hobel::Tx;
use openterm_core::{parse_quick_connect, Host, PortForwardRule, ZellijPolicy};
use openterm_ssh::{
    connect_and_run_pty, spawn_port_forward,
    SshAuthMethod, SshCommand, SshConnectSpec, SshEvent, SshError,
};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::import_wizard::friendly_error;
use super::types::{ActiveForward, ConnectionStatus, TerminalSession};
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

/// Whether trying again by itself is pointless: somebody has to change something first.
fn was_refused(err: &SshError) -> bool {
    match err {
        SshError::AuthFailed { .. }
        | SshError::HostKeyRejected { .. }
        | SshError::HostKeyChanged { .. }
        | SshError::SignInCancelled => true,
        SshError::Ssh(msg) => msg.to_ascii_lowercase().contains("unknown server key"),
        _ => false,
    }
}

/// Why a session that was open has ended.
fn closed_text(reason: &str) -> String {
    match reason {
        "exit 0" => "The shell ended normally.".into(),
        "disconnected" => "The connection was lost.".into(),
        other => match other.strip_prefix("exit ") {
            Some(code) => format!("The shell ended with code {code}."),
            None => {
                let mut chars = other.chars();
                chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
            }
        },
    }
}

/// How many keychain keys a host without a chosen sign-in tries. Servers hang up after six
/// failed attempts, and the password question needs room for a few.
const KEYS_TO_TRY: usize = 3;

impl State {
    /// The keychain keys to try on a host that names none: those most hosts use first, then the
    /// newest.
    fn keys_to_try(&self) -> Vec<SshAuthMethod> {
        let used = |id: Uuid| self.vault.hosts.iter().filter(|h| h.key_id == Some(id)).count();
        let mut keys: Vec<_> = self.vault.keys.iter().filter(|k| k.private_key_pem.is_some()).collect();
        keys.sort_by_key(|k| std::cmp::Reverse((used(k.id), k.updated_at)));
        keys.into_iter()
            .take(KEYS_TO_TRY)
            .filter_map(|k| {
                Some(SshAuthMethod::KeyPem { pem: k.private_key_pem.clone()?, passphrase: k.passphrase.clone() })
            })
            .collect()
    }

    pub fn build_connect_spec(&self, host: &Host, cols: u32, rows: u32) -> SshConnectSpec {
        let mut auth = Vec::new();
        let identity = self.effective_identity(host);
        if let Some(key_id) = host.key_id.or_else(|| identity.and_then(|i| i.key_id))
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
        if let Some(pw) = host
            .password
            .clone()
            .or_else(|| identity.and_then(|i| i.password.clone()))
            && !pw.is_empty() {
                auth.push(SshAuthMethod::Password(pw));
            }
        if auth.is_empty() {
            auth.extend(self.keys_to_try());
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
                tmp.username = target.username.unwrap_or_else(|| self.effective_username(host));
                Some(Box::new(self.build_connect_spec(&tmp, 80, 24)))
            });

        let jump_host = jump_host.map(|mut jump| {
            if jump.socks5_proxy.is_none() {
                jump.socks5_proxy = host.socks5_proxy.clone();
            }
            jump
        });

        let zellij = self.effective_zellij(host);
        let (zellij_detect, zellij_auto_attach) = match &zellij {
            ZellijPolicy::Off => (false, None),
            ZellijPolicy::Detect => (true, None),
            ZellijPolicy::AutoAttach { session } => (true, Some(session.clone())),
            ZellijPolicy::PromptPicker => (true, None),
        };

        let user = self.effective_username(host);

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
            socks5_proxy: host.socks5_proxy.clone(),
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

    /// `label`, or "label 2" and so on while a terminal with that name is open.
    pub(crate) fn new_terminal_title(&self, label: &str) -> String {
        let taken = |title: &str| self.sessions.iter().any(|s| s.title == title);
        if !taken(label) {
            return label.to_owned();
        }
        (2..)
            .map(|n| format!("{label} {n}"))
            .find(|title| !taken(title))
            .unwrap_or_default()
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
            self.new_terminal_title(&host.label),
            self.host_address(&host),
            cols,
            rows,
            self.vault.settings.scrollback_lines as usize,
        );
        sess.theme_id = self.effective_theme(&host);
        sess.font_size = host.font_size;
        sess.term.image_protocols_enabled = self.vault.settings.image_protocols_enabled;
        let spec = self.build_connect_spec(&host, u32::from(cols), u32::from(rows));
        sess.last_spec = Some(spec.clone());
        self.sessions.push(sess);
        self.show_session(session_id);
        self.remember_open_hosts();

        self.spawn_session_transport(session_id, spec);
        tx.instant();
    }

    fn spawn_session_transport(&mut self, session_id: Uuid, mut spec: SshConnectSpec) {
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) {
            spec.cols = u32::from(sess.term.cols());
            spec.rows = u32::from(sess.term.rows());
            spec.known_hosts = self.vault.known_hosts.clone();
            sess.retry = None;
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
            let (ev_tx, ev_rx) = mpsc::channel::<SshEvent>(256);
            let close = cmd_tx.downgrade();
            sess.cmd_tx = Some(cmd_tx);
            sess.status = ConnectionStatus::Connecting;
            sess.status_text = if sess.reconnect_attempt > 0 {
                format!("Attempt {} of {MAX_RECONNECT_ATTEMPTS}", sess.reconnect_attempt)
            } else {
                format!("Opening the connection to {}:{}", spec.host, spec.port)
            };
            sess.last_spec = Some(spec.clone());

            rt.spawn(async move {
                crate::session_service::run_session(
                    session_id,
                    spec.host.clone(), close, ev_tx.clone(), connect_and_run_pty(spec, cmd_rx, ev_tx),
                ).await;
            });

            super::terminal_actions::spawn_event_pump(&rt, handle, session_id, ev_rx);
        }
    }

    pub fn reconnect_session(&mut self, session_id: Uuid, tx: &mut Tx) {
        let info = self.sessions.iter_mut().find(|s| s.id == session_id && s.last_spec.is_some()).map(|sess| {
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

    pub fn check_dropped_sessions(&mut self, tx: &mut Tx) -> bool {
        let to_reconnect: Vec<Uuid> = self
            .sessions
            .iter()
            .filter(|s| {
                !s.user_closed
                    && s.auto_reconnect
                    && s.reconnect_attempt > 0
                    && s.cmd_tx.is_none()
                    && matches!(s.status, ConnectionStatus::Closed | ConnectionStatus::Error)
            })
            .map(|s| s.id)
            .collect();
        let changed = !to_reconnect.is_empty();
        for sid in to_reconnect {
            self.reconnect_session(sid, tx);
        }
        changed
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
                "{} Trying again in {delay} s ({} of {MAX_RECONNECT_ATTEMPTS}).",
                sess.status_text, sess.reconnect_attempt
            );
            (sess.reconnect_attempt, sess.last_spec.clone())
        };
        let Some(spec) = spec else {
            return;
        };
        let delay = reconnect_backoff_secs(attempt);
        let (retry, keep) = tokio::sync::oneshot::channel();
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) {
            sess.retry = Some(retry);
        }
        let host = spec.host.clone();
        rt.spawn(async move {
            if !crate::session_service::wait_for_retry(host, Duration::from_secs(delay), keep).await {
                return;
            }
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
                crate::session_service::session_connected(session_id);
                sess.status_text = format!("Connected to {server_addr}");
                sess.reconnect_attempt = 0;
                if was_reconnect {
                    sess.term.feed(
                        format!("\r\n\x1b[32m[Reconnected to {server_addr}]\x1b[0m\r\n").as_bytes(),
                    );
                }
                sess.send_size();
                self.accept_submitted_password(session_id);
                true
            }
            SshEvent::Data(bytes) => self.handle_terminal_data(session_id, &bytes, tx),
            SshEvent::HostKeyPrompt { info, reply } => {
                self.ask_host_key(session_id, info, reply);
                true
            }
            SshEvent::PasswordPrompt { info, reply } => {
                let host_id = sess.host_id;
                self.open_password_prompt(session_id, host_id, info, reply, tx);
                true
            }
            SshEvent::Zellij(notice) => self.handle_zellij_notice(session_id, notice, tx),
            SshEvent::Error(err) => {
                sess.status = ConnectionStatus::Error;
                sess.status_text = match &sess.last_spec {
                    Some(spec) => friendly_error(&err, &spec.host, spec.port),
                    None => format!("The shell could not be started: {err}"),
                };
                if was_refused(&err) {
                    sess.auto_reconnect = false;
                }
                true
            }
            SshEvent::Closed {
                reason,
                user_initiated,
            } => {
                if sess.status != ConnectionStatus::Error {
                    sess.status = ConnectionStatus::Closed;
                    sess.status_text = closed_text(&reason);
                }
                sess.cmd_tx = None;
                let log_content = std::mem::take(&mut sess.log_buffer);
                let host_id = sess.host_id;
                let host_label = sess.title.clone();
                let started_at = sess.started_at;
                let want_reconnect = !user_initiated
                    && !sess.user_closed
                    && sess.auto_reconnect
                    && reason != "exit 0";
                if !want_reconnect {
                    sess.reconnect_attempt = 0;
                }
                if self.vault.settings.save_session_logs && !log_content.trim().is_empty() {
                    self.keep_session_log(host_id, host_label, started_at, log_content);
                }
                if want_reconnect {
                    self.schedule_reconnect(session_id);
                }
                true
            }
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
        let questions = self.connection_questions(host.id, rule_id);
        let address = (host.hostname, host.port);
        rt.spawn(async move {
            let res = spawn_port_forward(spec, rule, questions.as_ref())
                .await
                .map(crate::session_service::ManagedForward::new);
            let ended = res.as_ref().ok().map(|f| f.ended());
            let watcher = handle.clone();
            handle.update_if(move |state, _| {
                if res.is_ok() {
                    state.accept_submitted_password(rule_id);
                }
                if let Some(f) = state.active_forwards.iter_mut().find(|f| f.rule.id == rule_id) {
                    match res {
                        Ok(fh) => {
                            f.handle = Some(fh);
                            f.status = "Active".into();
                            f.active = true;
                        }
                        Err(e) => {
                            f.status = friendly_error(&e, &address.0, address.1);
                            f.active = false;
                        }
                    }
                    return true;
                }
                false
            });
            if let Some(ended) = ended {
                ended.await;
                watcher.update_if(move |state, _| state.forward_lost(rule_id));
            }
        });
    }

    /// The forward ended by itself; one the user stopped has no handle any more.
    fn forward_lost(&mut self, rule_id: Uuid) -> bool {
        let Some(f) = self
            .active_forwards
            .iter_mut()
            .find(|f| f.rule.id == rule_id && f.handle.is_some())
        else {
            return false;
        };
        f.handle = None;
        f.active = false;
        f.status = "The connection to the server was lost.".into();
        let rule = f.rule.clone();
        self.notify_action(format!("Forward {} stopped: the connection was lost.", rule.label), "Restart", move |s, _| {
            s.start_port_forward(rule.clone());
        });
        true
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

}

#[cfg(test)]
#[path = "password_prompt_tests.rs"]
mod password_prompt_tests;
