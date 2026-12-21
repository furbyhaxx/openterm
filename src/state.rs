pub mod demo;
pub mod sftp_actions;
pub mod ssh_actions;
pub mod types;
pub mod updater_actions;

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use hobel::{AppHandle, Tx};
use openterm_core::{
    config_to_hosts, parse_known_hosts, parse_quick_connect, render_snippet, Host, KeyKind,
    PortForwardRule, Snippet, Tombstone, Vault, ZellijPolicy,
};
use openterm_ssh::{generate_keypair, load_default_local_keys, TransferProgress};
use uuid::Uuid;

use crate::updater::UpdaterState;
pub use types::*;

pub struct State {
    pub handle: Option<AppHandle<State>>,
    pub rt: Option<Arc<tokio::runtime::Runtime>>,
    pub vault: Vault,
    pub main_tab: MainTab,
    pub vault_section: VaultSection,
    pub search_query: String,
    pub quick_connect_input: String,
    pub selected_group_id: Option<Uuid>,
    pub selected_tag: Option<String>,
    pub sessions: Vec<TerminalSession>,
    pub active_session: Option<Uuid>,
    pub sftp_tabs: Vec<SftpTab>,
    pub sftp_clients: HashMap<Uuid, Arc<tokio::sync::Mutex<Option<openterm_ssh::SftpClient>>>>,
    pub active_sftp_tab: usize,
    pub sftp_view_mode: SftpViewMode,
    pub transfers: Vec<TransferProgress>,
    pub active_forwards: Vec<ActiveForward>,
    pub host_editor: Option<HostEditorDraft>,
    pub host_key_prompt: Option<PendingHostKeyPrompt>,
    pub snippet_prompt: Option<SnippetPrompt>,
    pub snippet_editor: Option<Snippet>,
    pub key_draft: KeyDraft,
    pub forward_draft: ForwardDraft,
    pub sync_draft: SyncDraft,
    pub zellij_picker_open: bool,
    pub zellij_new_session_name: String,
    pub lan_prefix: String,
    pub lan_scanning: bool,
    pub lan_results: Vec<String>,
    pub toast: Option<String>,
    pub updater: UpdaterState,
    pub demo_scene: bool,
    pub pending_persist: bool,
    pub last_persist_at: f64,
    pub edits: FormEdits,
    pub vault_dirty_msg: String,
    /// The terminal keeps the soft keyboard up while this is true (its caret holds the IME).
    pub soft_keyboard: bool,
    /// The keyboard's inset was seen above zero since `soft_keyboard` was last set, so a later
    /// zero inset means the user closed it (Android's Back sends the app no event for that).
    pub soft_keyboard_seen: bool,
}

impl Default for State {
    fn default() -> Self {
        let vault = Vault::default();
        let auto_update = vault.settings.auto_update_enabled;
        Self {
            handle: None,
            rt: None,
            vault,
            main_tab: MainTab::Vault,
            vault_section: VaultSection::Hosts,
            search_query: String::new(),
            quick_connect_input: String::new(),
            selected_group_id: None,
            selected_tag: None,
            sessions: Vec::new(),
            active_session: None,
            sftp_tabs: Vec::new(),
            sftp_clients: HashMap::new(),
            active_sftp_tab: 0,
            sftp_view_mode: SftpViewMode::Browser,
            transfers: Vec::new(),
            active_forwards: Vec::new(),
            host_editor: None,
            host_key_prompt: None,
            snippet_prompt: None,
            snippet_editor: None,
            key_draft: KeyDraft::default(),
            forward_draft: ForwardDraft::default(),
            sync_draft: SyncDraft::default(),
            zellij_picker_open: false,
            zellij_new_session_name: "main".into(),
            lan_prefix: "10.0.55".into(),
            lan_scanning: false,
            lan_results: Vec::new(),
            toast: None,
            updater: UpdaterState::new(auto_update),
            demo_scene: false,
            pending_persist: false,
            last_persist_at: 0.0,
            soft_keyboard: false,
            soft_keyboard_seen: false,
            vault_dirty_msg: String::new(),
            edits: FormEdits {
                lan_prefix: hobel::TextEdit::new("10.0.55"),
                sync_path: hobel::TextEdit::new(".config/openterm/vault.openterm.enc"),
                zellij_new_name: hobel::TextEdit::new("main"),
                fwd_port: hobel::TextEdit::new("8080"),
                ..FormEdits::default()
            },
        }
    }
}

impl State {
    /// Show or hide the on-screen keyboard over the active terminal.
    pub fn toggle_soft_keyboard(&mut self) {
        self.set_soft_keyboard(!self.soft_keyboard);
    }

    /// Raises (`true`) or drops the soft keyboard over the active terminal.
    pub fn set_soft_keyboard(&mut self, on: bool) {
        self.soft_keyboard = on;
        self.soft_keyboard_seen = false;
    }

    pub fn on_ready(&mut self, handle: AppHandle<State>, tx: &mut Tx) {
        self.handle = Some(handle.clone());
        if self.rt.is_none() {
            if let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                self.rt = Some(Arc::new(rt));
            }
        }
        if !self.demo_scene {
            let h = handle.clone();
            hobel::task::spawn("vault-load", move || {
                let loaded = crate::platform::load_vault_from_disk();
                let saved_pw = crate::platform::load_sync_passphrase();
                h.update_if(move |state, tx| {
                    if let Some(v) = loaded {
                        state.updater.enabled = v.settings.auto_update_enabled;
                        state.vault = v;
                    } else {
                        state.import_local_ssh_config_silent();
                    }
                    if let Some(pw) = saved_pw {
                        state.edits.sync_pass = hobel::TextEdit::new(&pw);
                        state.sync_draft.passphrase = pw;
                    }
                    state.edits.sync_path = hobel::TextEdit::new(&state.vault.sync.remote_path);
                    state.restore_staged_update();
                    let bar_icons = if matches!(state.vault.settings.appearance, openterm_core::AppearanceMode::Light) {
                        hobel::SystemBarIcons::Dark
                    } else {
                        hobel::SystemBarIcons::Light
                    };
                    tx.set_system_bars_appearance(hobel::SystemBarsAppearance::both(bar_icons));
                    state.schedule_initial_update_check();
                    tx.instant();
                    true
                });
            })
            .ok();
        }
        let _ = tx;
    }

    pub fn persist_vault(&mut self) {
        self.vault.updated_at = Utc::now();
        if self.demo_scene {
            return;
        }
        let snapshot = self.vault.clone();
        hobel::task::spawn("vault-save", move || {
            let _ = crate::platform::save_vault_to_disk(&snapshot);
        })
        .ok();
    }

    pub fn import_local_ssh_config_silent(&mut self) -> usize {
        let mut added = 0usize;
        if let Ok(cfg) = crate::platform::read_local_ssh_config() {
            let (hosts, forwards) = config_to_hosts(&cfg);
            for h in hosts {
                if !self
                    .vault
                    .hosts
                    .iter()
                    .any(|e| e.label == h.label && e.hostname == h.hostname)
                {
                    self.vault.hosts.push(h);
                    added += 1;
                }
            }
            for f in forwards {
                self.vault.port_forwards.push(f);
            }
        }
        if let Ok(kh) = crate::platform::read_local_known_hosts() {
            let entries = parse_known_hosts(&kh);
            for entry in entries {
                if !self
                    .vault
                    .known_hosts
                    .iter()
                    .any(|k| k.host_pattern == entry.host_pattern && k.algorithm == entry.algorithm)
                {
                    self.vault.known_hosts.push(entry);
                }
            }
        }
        for k in load_default_local_keys() {
            if !self.vault.keys.iter().any(|e| e.label == k.label) {
                self.vault.keys.push(k);
            }
        }
        if added > 0 {
            self.persist_vault();
        }
        added
    }

    pub fn import_local_ssh_config_manual(&mut self) {
        let added = self.import_local_ssh_config_silent();
        self.toast = Some(if added > 0 {
            format!("Imported {added} hosts from ~/.ssh/config")
        } else {
            "No new hosts found in ~/.ssh/config".into()
        });
    }

    pub fn quick_connect(&mut self, tx: &mut Tx) {
        let raw = self.quick_connect_input.trim().to_owned();
        if raw.is_empty() {
            return;
        }
        match parse_quick_connect(&raw) {
            Ok(target) => {
                let mut host = Host::new(target.hostname.clone(), target.hostname);
                host.port = target.port;
                if let Some(u) = target.username {
                    host.username = u;
                }
                if let Some(p) = target.path {
                    host.default_sftp_path = Some(p);
                }
                let id = host.id;
                let is_sftp = target.protocol == "sftp";
                self.vault.hosts.insert(0, host);
                self.quick_connect_input.clear();
                self.persist_vault();
                if is_sftp {
                    self.open_sftp_for_host(id);
                } else {
                    self.connect_host(id, tx);
                }
            }
            Err(e) => {
                self.toast = Some(format!("Invalid target: {e}"));
            }
        }
    }

    pub fn save_host_draft(&mut self) {
        let Some(draft) = self.host_editor.take() else {
            return;
        };
        let port = draft.port.trim().parse::<u16>().unwrap_or(22);
        let tags: Vec<String> = draft
            .tags
            .split(',')
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect();
        let zellij = match draft.zellij_mode {
            ZellijPolicy::AutoAttach { .. } => ZellijPolicy::AutoAttach {
                session: if draft.zellij_session.trim().is_empty() {
                    "main".into()
                } else {
                    draft.zellij_session.trim().to_owned()
                },
            },
            ref other => other.clone(),
        };
        let hostname = draft.hostname.trim().to_owned();
        if hostname.is_empty() {
            self.toast = Some("Hostname is required.".into());
            return;
        }
        let label = if draft.label.trim().is_empty() {
            hostname.clone()
        } else {
            draft.label.trim().to_owned()
        };

        if let Some(existing_id) = draft.existing_id {
            if let Some(h) = self.vault.hosts.iter_mut().find(|h| h.id == existing_id) {
                h.label = label;
                h.hostname = hostname;
                h.port = port;
                apply_draft_fields(h, draft, tags, zellij);
            }
        } else {
            let mut h = Host::new(label, hostname);
            h.port = port;
            apply_draft_fields(&mut h, draft, tags, zellij);
            self.vault.hosts.push(h);
        }
        self.persist_vault();
    }

    pub fn delete_key(&mut self, key_id: Uuid) {
        self.vault.keys.retain(|k| k.id != key_id);
        self.vault.tombstones.push(Tombstone {
            kind: "key".into(),
            id: key_id,
            deleted_at: Utc::now(),
        });
        self.persist_vault();
    }

    pub fn delete_known_host(&mut self, entry_id: Uuid) {
        self.vault.known_hosts.retain(|k| k.id != entry_id);
        self.persist_vault();
    }

    pub fn delete_snippet(&mut self, snippet_id: Uuid) {
        self.vault.snippets.retain(|s| s.id != snippet_id);
        self.vault.tombstones.push(Tombstone {
            kind: "snippet".into(),
            id: snippet_id,
            deleted_at: Utc::now(),
        });
        self.persist_vault();
    }

    pub fn delete_forward(&mut self, rule_id: Uuid) {
        self.stop_port_forward(rule_id);
        self.active_forwards.retain(|f| f.rule.id != rule_id);
        self.vault.port_forwards.retain(|r| r.id != rule_id);
        self.vault.tombstones.push(Tombstone {
            kind: "forward".into(),
            id: rule_id,
            deleted_at: Utc::now(),
        });
        self.persist_vault();
    }

    pub fn delete_log(&mut self, log_id: Uuid) {
        self.vault.session_logs.retain(|l| l.id != log_id);
        self.persist_vault();
    }

    pub fn delete_host(&mut self, host_id: Uuid) {
        self.vault.hosts.retain(|h| h.id != host_id);
        self.vault.tombstones.push(Tombstone {
            kind: "host".into(),
            id: host_id,
            deleted_at: Utc::now(),
        });
        self.persist_vault();
    }

    pub fn generate_ssh_key(&mut self, kind: KeyKind) {
        let label = if self.key_draft.label.trim().is_empty() {
            format!("OpenTerm {}", kind.label())
        } else {
            self.key_draft.label.trim().to_owned()
        };
        match generate_keypair(label, kind) {
            Ok(generated) => {
                self.vault.keys.push(generated.record);
                self.key_draft = KeyDraft::default();
                self.persist_vault();
                self.toast = Some("SSH key generated.".into());
            }
            Err(e) => {
                self.toast = Some(format!("Key generation failed: {e}"));
            }
        }
    }

    pub fn save_forward_draft(&mut self) {
        let Some(host_id) = self
            .forward_draft
            .host_id
            .or_else(|| self.vault.hosts.first().map(|h| h.id))
        else {
            self.toast = Some("Add a host first.".into());
            return;
        };
        let bind_port = self.forward_draft.bind_port.parse::<u16>().unwrap_or(8080);
        let target_port = self.forward_draft.target_port.parse::<u16>().unwrap_or(80);
        let label = if self.forward_draft.label.trim().is_empty() {
            format!("{} :{bind_port}", self.forward_draft.kind.flag())
        } else {
            self.forward_draft.label.trim().to_owned()
        };
        let rule = PortForwardRule {
            id: Uuid::new_v4(),
            label,
            host_id,
            kind: self.forward_draft.kind,
            bind_host: self.forward_draft.bind_host.trim().to_owned(),
            bind_port,
            target_host: self.forward_draft.target_host.trim().to_owned(),
            target_port,
            auto_start: false,
            updated_at: Utc::now(),
        };
        self.vault.port_forwards.push(rule);
        self.forward_draft = ForwardDraft::default();
        self.persist_vault();
    }

    pub fn run_snippet_on_active(&mut self, snippet_id: Uuid) {
        let Some(snip) = self
            .vault
            .snippets
            .iter()
            .find(|s| s.id == snippet_id)
            .cloned()
        else {
            return;
        };
        let vars = openterm_core::extract_variables(&snip.script);
        if !vars.is_empty() {
            self.edits.snippet_vars = (0..vars.len())
                .map(|_| hobel::TextEdit::default())
                .collect();
            self.snippet_prompt = Some(SnippetPrompt {
                snippet_id,
                label: snip.label,
                template: snip.script,
                vars: vars.into_iter().map(|v| (v, String::new())).collect(),
            });
            return;
        }
        self.send_command_to_active(&snip.script);
    }

    pub fn submit_snippet_prompt(&mut self) {
        let Some(prompt) = self.snippet_prompt.take() else {
            return;
        };
        let map: HashMap<String, String> = prompt.vars.into_iter().collect();
        let rendered = render_snippet(&prompt.template, &map);
        self.send_command_to_active(&rendered);
    }

    pub fn send_command_to_active(&mut self, cmd: &str) {
        if !self.vault.shell_history.contains(&cmd.to_owned()) {
            self.vault.shell_history.insert(0, cmd.to_owned());
            if self.vault.shell_history.len() > 100 {
                self.vault.shell_history.truncate(100);
            }
        }
        if let Some(id) = self.active_session {
            if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == id) {
                let bytes = format!("{cmd}\n").into_bytes();
                sess.send_bytes(bytes);
                sess.addon = KeyboardAddonTab::None;
                if sess.cmd_tx.is_none() {
                    sess.term.feed(format!("{cmd}\r\n").as_bytes());
                }
            }
        }
    }

    pub fn active_session_mut(&mut self) -> Option<&mut TerminalSession> {
        let id = self.active_session?;
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    pub fn active_session_ref(&self) -> Option<&TerminalSession> {
        let id = self.active_session?;
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn close_session(&mut self, session_id: Uuid) {
        if let Some(pos) = self.sessions.iter().position(|s| s.id == session_id) {
            let mut sess = self.sessions.remove(pos);
            sess.user_closed = true;
            sess.auto_reconnect = false;
            if let Some(tx) = sess.cmd_tx.take() {
                let _ = tx.try_send(openterm_ssh::SshCommand::Close);
            }
            if self.active_session == Some(session_id) {
                self.active_session = self.sessions.first().map(|s| s.id);
            }
        }
    }

    pub fn close_sftp_tab(&mut self, tab_id: Uuid) {
        self.sftp_clients.remove(&tab_id);
        if let Some(pos) = self.sftp_tabs.iter().position(|t| t.id == tab_id) {
            self.sftp_tabs.remove(pos);
            if self.active_sftp_tab >= self.sftp_tabs.len() && !self.sftp_tabs.is_empty() {
                self.active_sftp_tab = self.sftp_tabs.len() - 1;
            }
        }
    }

    pub fn filtered_hosts(&self) -> Vec<&Host> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut hosts: Vec<&Host> = self
            .vault
            .hosts
            .iter()
            .filter(|h| {
                if let Some(gid) = self.selected_group_id {
                    if h.group_id != Some(gid) {
                        return false;
                    }
                }
                if let Some(tag) = &self.selected_tag {
                    if !h.tags.iter().any(|t| t == tag) {
                        return false;
                    }
                }
                if !q.is_empty() {
                    return h.label.to_ascii_lowercase().contains(&q)
                        || h.hostname.to_ascii_lowercase().contains(&q)
                        || h.username.to_ascii_lowercase().contains(&q)
                        || h.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q));
                }
                true
            })
            .collect();
        hosts.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| a.label.cmp(&b.label)));
        hosts
    }
}

fn apply_draft_fields(h: &mut Host, draft: HostEditorDraft, tags: Vec<String>, zellij: ZellijPolicy) {
    h.username = draft.username.trim().to_owned();
    h.password = (!draft.password.is_empty()).then_some(draft.password);
    h.identity_file_path = (!draft.identity_file_path.trim().is_empty())
        .then_some(draft.identity_file_path.trim().to_owned());
    h.proxy_jump_spec = (!draft.proxy_jump.trim().is_empty())
        .then_some(draft.proxy_jump.trim().to_owned());
    h.startup_command = (!draft.startup_command.trim().is_empty())
        .then_some(draft.startup_command.trim().to_owned());
    h.default_sftp_path = (!draft.default_sftp_path.trim().is_empty())
        .then_some(draft.default_sftp_path.trim().to_owned());
    h.tags = tags;
    h.os_icon = draft.os_icon;
    h.zellij = zellij;
    h.forward_agent = draft.forward_agent;
    h.pinned = draft.pinned;
    h.group_id = draft.group_id;
    h.key_id = draft.key_id;
    h.identity_id = draft.identity_id;
    h.theme_id = draft.theme_id;
    h.updated_at = Utc::now();
}
