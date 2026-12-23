use chrono::Utc;
use hobel_icons as icons;
use openterm_core::{ForwardKind, PortForwardRule, Tombstone};
use uuid::Uuid;

use crate::state::library_ui::{kind_name, ForwardEditor, ForwardState};
use crate::state::overlays::{ActionSheet, PickItem, Picker};
use crate::state::pages::Page;
use crate::state::State;

/// The words the engine puts in `ActiveForward::status`.
const STATUS_STARTING: &str = "Starting...";
const STATUS_STOPPED: &str = "Stopped";

/// The address a rule listens on, as someone would type it into an app.
pub fn forward_address(rule: &PortForwardRule) -> String {
    let host = rule.bind_host.trim();
    if rule.kind == ForwardKind::DynamicSocks5 {
        format!("socks5://{host}:{}", rule.bind_port)
    } else {
        format!("{host}:{}", rule.bind_port)
    }
}

impl State {
    pub fn forward_state(&self, id: Uuid) -> ForwardState {
        match self.active_forwards.iter().find(|f| f.rule.id == id) {
            None => ForwardState::Stopped,
            Some(f) if f.active => ForwardState::Running,
            Some(f) if f.status == STATUS_STOPPED => ForwardState::Stopped,
            Some(f) if f.status == STATUS_STARTING => ForwardState::Starting,
            Some(f) => ForwardState::Failed(f.status.clone()),
        }
    }

    pub fn open_forward_editor(&mut self, id: Option<Uuid>) {
        let existing = id.and_then(|id| self.vault.port_forwards.iter().find(|r| r.id == id));
        let first_host = self.vault.hosts.first().map(|h| h.id);
        self.library.forwards.editor = ForwardEditor::new(existing, first_host);
        self.open_page(Page::ForwardEditor);
    }

    pub fn pick_forward_host(&mut self) {
        let items = self
            .vault
            .hosts
            .iter()
            .map(|h| PickItem::new(h.id.to_string(), h.label.clone()).detail(h.display_address()).icon(&icons::SERVER))
            .collect();
        let mut picker = Picker::new("Server", items, |s, id, _| {
            s.library.forwards.editor.host_id = id.parse().ok();
        });
        if let Some(host) = self.library.forwards.editor.host_id {
            picker = picker.selected(host.to_string());
        }
        self.open_picker(picker);
    }

    /// Saves the forward page; the page shows what is wrong when it cannot.
    pub fn save_forward(&mut self) {
        let editor = &mut self.library.forwards.editor;
        editor.tried = true;
        let Ok(rule) = editor.check(&self.vault.port_forwards, &self.vault.hosts) else {
            return;
        };
        let restart = self.vault.port_forwards.iter().any(|r| r.id == rule.id)
            && !matches!(self.forward_state(rule.id), ForwardState::Stopped | ForwardState::Failed(_));
        match self.vault.port_forwards.iter_mut().find(|r| r.id == rule.id) {
            Some(slot) => *slot = rule.clone(),
            None => self.vault.port_forwards.push(rule.clone()),
        }
        self.persist_vault();
        self.library.forwards.editor = ForwardEditor::default();
        self.close_page();
        if restart {
            self.stop_port_forward(rule.id);
            self.start_port_forward(rule);
            self.notify_success("Forward saved and restarted.");
        } else {
            self.notify_success("Forward saved.");
        }
    }

    pub fn duplicate_forward(&mut self, id: Uuid) {
        let Some(pos) = self.vault.port_forwards.iter().position(|r| r.id == id) else {
            return;
        };
        let mut copy = self.vault.port_forwards[pos].clone();
        copy.id = Uuid::new_v4();
        copy.label = format!("{} copy", copy.label);
        copy.updated_at = Utc::now();
        self.vault.port_forwards.insert(pos + 1, copy);
        self.persist_vault();
        self.notify_success("Forward duplicated. Change its port before you start it.");
    }

    /// Stops and deletes a forward at once; Undo brings the rule back, stopped.
    pub fn delete_forward(&mut self, rule_id: Uuid) {
        let Some(pos) = self.vault.port_forwards.iter().position(|r| r.id == rule_id) else {
            return;
        };
        self.stop_port_forward(rule_id);
        self.active_forwards.retain(|f| f.rule.id != rule_id);
        let rule = self.vault.port_forwards.remove(pos);
        self.vault.tombstones.push(Tombstone {
            kind: "forward".into(),
            id: rule_id,
            deleted_at: Utc::now(),
        });
        self.persist_vault();
        if self.page() == Some(Page::ForwardEditor) && self.library.forwards.editor.existing == Some(rule_id) {
            self.close_page();
        }
        let text = format!("Deleted “{}”.", rule.label);
        self.notify_action(text, "Undo", move |s, _| {
            let mut rule = rule.clone();
            rule.updated_at = Utc::now();
            let at = pos.min(s.vault.port_forwards.len());
            s.vault.port_forwards.insert(at, rule);
            s.vault.tombstones.retain(|t| !(t.kind == "forward" && t.id == rule_id));
            s.persist_vault();
        });
    }

    /// The start or stop button of a rule.
    pub fn toggle_forward(&mut self, id: Uuid) {
        match self.forward_state(id) {
            ForwardState::Running | ForwardState::Starting => self.stop_port_forward(id),
            ForwardState::Stopped | ForwardState::Failed(_) => {
                if let Some(rule) = self.vault.port_forwards.iter().find(|r| r.id == id).cloned() {
                    self.start_port_forward(rule);
                }
            }
        }
    }

    pub fn forward_actions(&mut self, id: Uuid) {
        let Some(rule) = self.vault.port_forwards.iter().find(|r| r.id == id) else {
            return;
        };
        let address = forward_address(rule);
        let mut sheet = ActionSheet::new(rule.label.clone())
            .detail(format!("{} forward", kind_name(rule.kind)))
            .item(&icons::PENCIL, "Edit", move |s, _| s.open_forward_editor(Some(id)))
            .item(&icons::FILE_PLUS, "Duplicate", move |s, _| s.duplicate_forward(id))
            .item(&icons::COPY, "Copy address", {
                let address = address.clone();
                move |s, tx| s.copy_text(address.clone(), "Address copied.", tx)
            });
        if rule.kind == ForwardKind::Local {
            let url = format!("http://localhost:{}", rule.bind_port);
            sheet = sheet.item(&icons::EXTERNAL_LINK, "Open in browser", move |s, tx| {
                if let Err(e) = tx.open_url(&url) {
                    s.notify_error(format!("The browser could not be opened: {e}"));
                }
            });
        }
        sheet = sheet.danger_item(&icons::TRASH_2, "Delete", move |s, _| s.delete_forward(id));
        self.open_actions(sheet);
    }

    /// Starts the rules that are set to start when OpenTerm opens.
    pub fn start_auto_forwards(&mut self) {
        let rules: Vec<PortForwardRule> = self
            .vault
            .port_forwards
            .iter()
            .filter(|r| r.auto_start && self.forward_state(r.id) == ForwardState::Stopped)
            .cloned()
            .collect();
        for rule in rules {
            self.start_port_forward(rule);
        }
    }
}
