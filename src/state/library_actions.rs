//! Keys, snippets, port forwards and session logs: creating, running, deleting.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use openterm_core::{render_snippet, KeyKind, PortForwardRule, SessionLog, Tombstone};
use openterm_ssh::generate_keypair;
use uuid::Uuid;

use super::pages::Page;
use super::{ForwardDraft, KeyDraft, KeyboardAddonTab, SnippetPrompt, State};

/// Bookmarked logs stay beyond this number.
const MAX_LOGS: usize = 50;

impl State {
    /// Whether closing `page` would lose typed changes.
    pub(super) fn library_page_dirty(&self, _page: Page) -> bool {
        false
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

    /// Stores what a finished terminal showed. The text goes into its own encrypted file.
    pub fn keep_session_log(
        &mut self,
        host_id: Option<Uuid>,
        host_label: String,
        started_at: DateTime<Utc>,
        content: String,
    ) {
        let id = Uuid::new_v4();
        let content = match &self.storage {
            Some(storage) => {
                if let Err(e) = storage.write_log(id, &content) {
                    self.notify_error(format!("The session log could not be saved: {e}"));
                    return;
                }
                String::new()
            }
            None => content,
        };
        self.vault.session_logs.insert(
            0,
            SessionLog {
                id,
                host_id,
                host_label,
                started_at,
                ended_at: Some(Utc::now()),
                bookmarked: false,
                comment: String::new(),
                content,
            },
        );
        while self.vault.session_logs.len() > MAX_LOGS {
            let Some(oldest) = self.vault.session_logs.iter().rposition(|l| !l.bookmarked) else {
                break;
            };
            let dropped = self.vault.session_logs.remove(oldest);
            self.forget_log_file(dropped.id);
        }
        self.persist_vault();
    }

    fn forget_log_file(&self, id: Uuid) {
        if let Some(storage) = &self.storage {
            storage.delete_log(id);
        }
    }

    pub fn delete_log(&mut self, log_id: Uuid) {
        self.vault.session_logs.retain(|l| l.id != log_id);
        self.forget_log_file(log_id);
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
        if let Some(id) = self.active_session
            && let Some(sess) = self.sessions.iter_mut().find(|s| s.id == id) {
                let bytes = format!("{cmd}\n").into_bytes();
                sess.send_bytes(bytes);
                sess.addon = KeyboardAddonTab::None;
                if sess.cmd_tx.is_none() {
                    sess.term.feed(format!("{cmd}\r\n").as_bytes());
                }
            }
    }
}
