use chrono::Utc;
use hobel_icons as icons;
use openterm_core::{Identity, Tombstone};
use uuid::Uuid;

use crate::state::library_ui::LoginEditor;
use crate::state::overlays::{ActionSheet, PickItem, Picker};
use crate::state::pages::Page;
use crate::state::State;

impl State {
    pub fn open_login_editor(&mut self, id: Option<Uuid>) {
        let existing = id.and_then(|id| self.vault.identities.iter().find(|i| i.id == id));
        self.library.keys.login = LoginEditor::new(existing);
        self.open_page(Page::LoginEditor(id));
    }

    pub fn login_actions(&mut self, id: Uuid) {
        let Some(login) = self.vault.identities.iter().find(|i| i.id == id) else {
            return;
        };
        let sheet = ActionSheet::new(login.label.clone())
            .detail(format!("Login for {}", login.username))
            .item(&icons::PENCIL, "Edit", move |s, _| s.open_login_editor(Some(id)))
            .danger_item(&icons::TRASH_2, "Delete login", move |s, _| s.delete_login(id));
        self.open_actions(sheet);
    }

    /// Which key a login uses.
    pub fn pick_login_key(&mut self) {
        let mut items = vec![PickItem::new("", "No key").icon(&icons::X)];
        items.extend(self.vault.keys.iter().map(|k| {
            PickItem::new(k.id.to_string(), k.label.clone())
                .detail(k.kind.label())
                .icon(&icons::KEY)
        }));
        let mut picker = Picker::new("Key", items, |s, id, _| {
            s.library.keys.login.key_id = id.parse().ok();
        });
        if let Some(key) = self.library.keys.login.key_id {
            picker = picker.selected(key.to_string());
        }
        self.open_picker(picker);
    }

    /// Saves the login page; says what is missing instead when it is not complete.
    pub fn save_login(&mut self) {
        let editor = &mut self.library.keys.login;
        let username = editor.username.text.trim().to_owned();
        if username.is_empty() {
            editor.error = Some("Enter the user name.".into());
            return;
        }
        let key_id = editor
            .key_id
            .filter(|id| self.vault.keys.iter().any(|k| k.id == *id));
        let password = Some(editor.password.text.clone()).filter(|p| !p.is_empty());
        if password.is_none() && key_id.is_none() {
            editor.error = Some("Add a password or choose a key.".into());
            return;
        }
        let label = match editor.label.text.trim() {
            "" => username.clone(),
            label => label.to_owned(),
        };
        let now = Utc::now();
        match editor.existing.and_then(|id| self.vault.identities.iter_mut().find(|i| i.id == id)) {
            Some(login) => {
                login.label = label;
                login.username = username;
                login.password = password;
                login.key_id = key_id;
                login.updated_at = now;
            }
            None => self.vault.identities.push(Identity {
                id: Uuid::new_v4(),
                label,
                username,
                password,
                key_id,
                updated_at: now,
            }),
        }
        self.persist_vault();
        self.library.keys.login = LoginEditor::default();
        self.close_page();
        self.notify_success("Login saved.");
    }

    /// Deletes a login at once; Undo brings it and its hosts back.
    pub fn delete_login(&mut self, id: Uuid) {
        let Some(pos) = self.vault.identities.iter().position(|i| i.id == id) else {
            return;
        };
        let login = self.vault.identities.remove(pos);
        let now = Utc::now();
        let mut users = Vec::new();
        for host in self.vault.hosts.iter_mut().filter(|h| h.identity_id == Some(id)) {
            host.identity_id = None;
            host.updated_at = now;
            users.push(host.id);
        }
        self.vault.tombstones.push(Tombstone {
            kind: "identity".into(),
            id,
            deleted_at: now,
        });
        self.persist_vault();
        self.pages.retain(|p| *p != Page::LoginEditor(Some(id)));
        let text = format!("Deleted login “{}”.", login.label);
        self.notify_action(text, "Undo", move |s, _| {
            let mut login = login.clone();
            login.updated_at = Utc::now();
            let at = pos.min(s.vault.identities.len());
            s.vault.identities.insert(at, login);
            s.vault.tombstones.retain(|t| !(t.kind == "identity" && t.id == id));
            for host in s.vault.hosts.iter_mut().filter(|h| users.contains(&h.id)) {
                host.identity_id = Some(id);
                host.updated_at = Utc::now();
            }
            s.persist_vault();
        });
    }
}
