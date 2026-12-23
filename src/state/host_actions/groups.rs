//! Groups: the editor, the group menu and deleting one without losing its hosts.

use chrono::Utc;
use hobel::Tx;
use hobel_icons as icons;
use openterm_core::Group;
use uuid::Uuid;

use crate::state::hosts_ui::{GroupFilter, GroupForm};
use crate::state::overlays::{ActionSheet, PickItem, Picker, Prompt};
use crate::state::pages::Page;
use crate::state::State;

impl State {
    /// Opens the group editor on a blank group, inside the group the list is showing.
    pub fn new_group(&mut self) {
        let parent = match self.hosts_ui.filter {
            GroupFilter::Group(g) => Some(g),
            _ => None,
        };
        self.hosts_ui.group = GroupForm::blank(parent);
        self.open_page(Page::GroupEditor);
    }

    /// Asks for a name, makes the group and hands it to `then`.
    pub fn ask_new_group(&mut self, then: impl Fn(&mut State, Uuid, &mut Tx) + 'static) {
        let prompt = Prompt::new("New group", "Name", "Create", move |s, name, tx| {
            match s.create_group(&name) {
                Ok(id) => then(s, id, tx),
                Err(message) => s.notify_error(message),
            }
        })
        .placeholder("Homelab");
        self.ask_text(prompt);
    }

    fn create_group(&mut self, name: &str) -> Result<Uuid, String> {
        if self.vault.groups.iter().any(|g| g.parent_id.is_none() && g.name.eq_ignore_ascii_case(name)) {
            return Err(format!("A group named {name} is already there."));
        }
        let id = Uuid::new_v4();
        self.vault.groups.push(Group {
            id,
            name: name.to_owned(),
            parent_id: None,
            default_identity_id: None,
            default_theme_id: None,
            default_zellij: None,
            updated_at: Utc::now(),
        });
        self.persist_vault();
        Ok(id)
    }

    /// Asks for a new name for a group.
    pub fn ask_rename_group(&mut self, gid: Uuid) {
        let Some(group) = self.vault.groups.iter().find(|g| g.id == gid) else {
            return;
        };
        let (parent, old) = (group.parent_id, group.name.clone());
        let prompt = Prompt::new("Rename group", "Name", "Rename", move |s, name, _| {
            let taken = s
                .vault
                .groups
                .iter()
                .any(|g| g.id != gid && g.parent_id == parent && g.name.eq_ignore_ascii_case(&name));
            if taken {
                s.notify_error(format!("A group named {name} is already there."));
            } else if let Some(g) = s.vault.groups.iter_mut().find(|g| g.id == gid) {
                g.name = name;
                g.updated_at = Utc::now();
                s.persist_vault();
            }
        })
        .initial(old);
        self.ask_text(prompt);
    }

    pub fn edit_group(&mut self, gid: Uuid) {
        let Some(group) = self.vault.groups.iter().find(|g| g.id == gid) else {
            return;
        };
        self.hosts_ui.group = GroupForm::edit(group);
        self.open_page(Page::GroupEditor);
    }

    /// Shows the hosts of one group and the groups inside it.
    pub fn filter_group(&mut self, filter: GroupFilter) {
        self.hosts_ui.filter = filter;
    }

    /// The group chip's menu: rename, defaults, delete.
    pub fn open_group_menu(&mut self, gid: Uuid) {
        let Some(group) = self.vault.groups.iter().find(|g| g.id == gid) else {
            return;
        };
        let n = self.group_count(gid);
        let detail = if n == 1 { "1 host".to_owned() } else { format!("{n} hosts") };
        let sheet = ActionSheet::new(self.group_path(gid))
            .detail(detail)
            .item(&icons::PENCIL, "Rename", move |s, _| s.ask_rename_group(gid))
            .item(&icons::SLIDERS_HORIZONTAL, "Edit defaults", move |s, _| s.edit_group(gid))
            .item(&icons::FOLDER_PLUS, "New group inside", move |s, _| {
                s.hosts_ui.filter = GroupFilter::Group(gid);
                s.new_group();
            })
            .danger_item(&icons::TRASH_2, format!("Delete {}", group.name), move |s, _| {
                s.delete_group(gid);
            });
        self.open_actions(sheet);
    }

    /// The groups a group can be put in: not itself, and not one of its own.
    pub fn parent_candidates(&self, gid: Option<Uuid>) -> Vec<&Group> {
        let banned = gid.map(|g| self.group_subtree(g)).unwrap_or_default();
        self.vault.groups.iter().filter(|g| !banned.contains(&g.id)).collect()
    }

    /// Asks which group the group being edited sits in.
    pub fn pick_parent_group(&mut self) {
        let form = &self.hosts_ui.group;
        let mut items = vec![PickItem::new("none", "No parent").detail("Top level").icon(&icons::MINUS)];
        let mut groups: Vec<(String, Uuid)> = self
            .parent_candidates(form.existing)
            .into_iter()
            .map(|g| (self.group_path(g.id), g.id))
            .collect();
        groups.sort_by_key(|(path, _)| path.to_lowercase());
        items.extend(
            groups
                .into_iter()
                .map(|(path, id)| PickItem::new(id.to_string(), path).icon(&icons::FOLDER)),
        );
        let selected = form.parent.map_or_else(|| "none".to_owned(), |g| g.to_string());
        let picker = Picker::new("Parent group", items, |s, id, _| {
            s.hosts_ui.group.parent = id.parse::<Uuid>().ok();
        })
        .selected(selected);
        self.open_picker(picker);
    }

    pub fn save_group(&mut self) {
        self.hosts_ui.group.tried_save = true;
        let siblings: Vec<&Group> = self.vault.groups.iter().collect();
        if !self.hosts_ui.group.errors(&siblings).is_empty() {
            return;
        }
        let form = self.hosts_ui.group.clone();
        let name = form.name.text.trim().to_owned();
        match form.existing {
            Some(id) => {
                let Some(group) = self.vault.groups.iter_mut().find(|g| g.id == id) else {
                    self.close_page();
                    return;
                };
                group.name = name.clone();
                group.parent_id = form.parent;
                group.default_identity_id = form.identity_id;
                group.default_theme_id = form.theme_id.clone();
                group.default_zellij = form.zellij_policy();
                group.updated_at = Utc::now();
            }
            None => self.vault.groups.push(Group {
                id: Uuid::new_v4(),
                name: name.clone(),
                parent_id: form.parent,
                default_identity_id: form.identity_id,
                default_theme_id: form.theme_id.clone(),
                default_zellij: form.zellij_policy(),
                updated_at: Utc::now(),
            }),
        }
        self.persist_vault();
        self.close_page();
        self.notify_success(format!("Saved {name}"));
    }

    /// Deletes a group. Its hosts stay and become ungrouped; groups inside move up. The notice
    /// puts everything back.
    pub fn delete_group(&mut self, gid: Uuid) {
        let Some(at) = self.vault.groups.iter().position(|g| g.id == gid) else {
            return;
        };
        let group = self.vault.groups.remove(at);
        let now = Utc::now();
        let hosts: Vec<Uuid> = self
            .vault
            .hosts
            .iter_mut()
            .filter(|h| h.group_id == Some(gid))
            .map(|h| {
                h.group_id = None;
                h.updated_at = now;
                h.id
            })
            .collect();
        let children: Vec<Uuid> = self
            .vault
            .groups
            .iter_mut()
            .filter(|g| g.parent_id == Some(gid))
            .map(|g| {
                g.parent_id = group.parent_id;
                g.updated_at = now;
                g.id
            })
            .collect();
        self.vault.mark_deleted("group", gid);
        if self.hosts_ui.filter == GroupFilter::Group(gid) {
            self.hosts_ui.filter = GroupFilter::All;
        }
        self.persist_vault();
        let text = format!("Deleted group {}", group.name);
        self.notify_action(text, "Undo", move |s, _| {
            s.restore_group(group.clone(), &hosts, &children);
        });
    }

    /// Deletes the group being edited and leaves the editor; the notice can bring it back.
    pub fn delete_edited_group(&mut self) {
        if let Some(id) = self.hosts_ui.group.existing {
            self.hosts_ui.group.mark_clean();
            self.close_page();
            self.delete_group(id);
        }
    }

    fn restore_group(&mut self, mut group: Group, hosts: &[Uuid], children: &[Uuid]) {
        let now = Utc::now();
        let gid = group.id;
        self.vault.unmark_deleted("group", gid);
        for h in self.vault.hosts.iter_mut().filter(|h| hosts.contains(&h.id)) {
            h.group_id = Some(gid);
            h.updated_at = now;
        }
        for g in self.vault.groups.iter_mut().filter(|g| children.contains(&g.id)) {
            g.parent_id = Some(gid);
            g.updated_at = now;
        }
        group.updated_at = now;
        self.vault.groups.push(group);
        self.persist_vault();
    }
}
