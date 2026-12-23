//! Hosts and groups: quick connect, saving, deleting, filtering.

use chrono::Utc;
use hobel::Tx;
use openterm_core::{parse_quick_connect, Host, QuickConnectTarget, Tombstone, ZellijPolicy};
use uuid::Uuid;

use super::pages::Page;
use super::{HostEditorDraft, State};

impl State {
    /// Whether closing `page` would lose typed changes.
    pub(super) fn hosts_page_dirty(&self, _page: Page) -> bool {
        false
    }

    pub fn quick_connect(&mut self, tx: &mut Tx) {
        let raw = self.quick_connect_input.trim().to_owned();
        if raw.is_empty() {
            return;
        }
        match parse_quick_connect(&raw) {
            Ok(target) => {
                self.quick_connect_input.clear();
                self.connect_target(target, tx);
            }
            Err(e) => self.notify_error(format!("This address does not work: {e}")),
        }
    }

    /// Connects to a typed or linked address, reusing the host that already has it.
    pub fn connect_target(&mut self, target: QuickConnectTarget, tx: &mut Tx) {
        let known = self.vault.hosts.iter().find(|h| {
            h.hostname == target.hostname
                && h.port == target.port
                && target.username.as_ref().is_none_or(|u| &h.username == u)
        });
        let id = match known {
            Some(h) => h.id,
            None => {
                let mut host = Host::new(target.hostname.clone(), target.hostname);
                host.port = target.port;
                if let Some(user) = target.username {
                    host.username = user;
                }
                host.default_sftp_path = target.path;
                let id = host.id;
                self.vault.hosts.insert(0, host);
                self.persist_vault();
                id
            }
        };
        if target.protocol == "sftp" {
            self.open_sftp_for_host(id);
        } else {
            self.connect_host(id, tx);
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

    pub fn delete_host(&mut self, host_id: Uuid) {
        self.vault.hosts.retain(|h| h.id != host_id);
        self.vault.tombstones.push(Tombstone {
            kind: "host".into(),
            id: host_id,
            deleted_at: Utc::now(),
        });
        self.persist_vault();
    }

    pub fn filtered_hosts(&self) -> Vec<&Host> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut hosts: Vec<&Host> = self
            .vault
            .hosts
            .iter()
            .filter(|h| {
                if let Some(gid) = self.selected_group_id
                    && h.group_id != Some(gid) {
                        return false;
                    }
                if let Some(tag) = &self.selected_tag
                    && !h.tags.iter().any(|t| t == tag) {
                        return false;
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
