//! Hosts: connecting, the search and quick-connect field, and what a host's menu does.

mod connections;
mod defaults;
mod discovery;
mod editor;
mod groups;

pub use connections::uptime;
pub use discovery::found_label;
pub use editor::{os_name, FONT_SIZES, OS_CHOICES};

use chrono::Utc;
use hobel::{TextEdit, Tx};
use hobel_icons as icons;
use openterm_core::{parse_quick_connect, Host, QuickConnectTarget};
use uuid::Uuid;

use super::import_wizard::WizardSource;
use super::overlays::{ActionSheet, PickItem, Picker};
use super::pages::Page;
use super::types::ConnectionStatus;
use super::State;

impl State {
    /// Whether closing `page` would lose typed changes.
    pub(super) fn hosts_page_dirty(&self, page: Page) -> bool {
        match page {
            Page::HostEditor => self.hosts_ui.host.is_dirty(),
            Page::GroupEditor => self.hosts_ui.group.is_dirty(),
            _ => false,
        }
    }

    /// `user@host:port` as the list shows it: the user the host will sign in as.
    pub fn host_address(&self, host: &Host) -> String {
        let user = self.effective_username(host);
        if host.port == 22 {
            format!("{user}@{}", host.hostname)
        } else {
            format!("{user}@{}:{}", host.hostname, host.port)
        }
    }

    /// Runs the address row or, without one, the first host: what Enter does in the search field.
    pub fn run_first_row(&mut self, tx: &mut Tx) {
        let list = self.host_list();
        if let Some(quick) = list.quick {
            self.connect_quick_target(quick.target, tx);
        } else if let Some(host) = list.first_host() {
            let id = host.id;
            self.connect_or_show(id, tx);
        }
    }

    /// Connects to an address typed or pasted somewhere.
    pub fn connect_address(&mut self, raw: &str, tx: &mut Tx) {
        match parse_quick_connect(raw) {
            Ok(target) => self.connect_quick_target(target, tx),
            Err(e) => self.notify_error(format!("This address does not work: {e}")),
        }
    }

    /// Connects to the address the search field offered.
    pub fn connect_quick_target(&mut self, target: QuickConnectTarget, tx: &mut Tx) {
        self.hosts_ui.query = TextEdit::default();
        self.connect_target(target, tx);
    }

    /// The host a typed address names, when it is saved already: same address and port, and the
    /// same user when one was given. A bare word also finds a host by its name.
    pub fn find_host_for(&self, target: &QuickConnectTarget) -> Option<Uuid> {
        let by_address = |h: &&Host| {
            h.hostname.eq_ignore_ascii_case(&target.hostname)
                && h.port == target.port
                && target
                    .username
                    .as_ref()
                    .is_none_or(|u| &self.effective_username(h) == u)
        };
        let newest = |a: &&Host, b: &&Host| a.last_connected_at.cmp(&b.last_connected_at);
        self.vault
            .hosts
            .iter()
            .filter(by_address)
            .max_by(newest)
            .or_else(|| {
                let bare = target.username.is_none() && target.port == 22 && target.path.is_none();
                bare.then(|| {
                    self.vault
                        .hosts
                        .iter()
                        .find(|h| h.label.eq_ignore_ascii_case(&target.hostname))
                })
                .flatten()
            })
            .map(|h| h.id)
    }

    /// Connects to a typed or linked address, reusing the host that already has it.
    pub fn connect_target(&mut self, target: QuickConnectTarget, tx: &mut Tx) {
        let id = match self.find_host_for(&target) {
            Some(id) => id,
            None => {
                let mut host = Host::new(target.hostname.clone(), target.hostname);
                host.port = target.port;
                host.username = target.username.unwrap_or_default();
                host.default_sftp_path = target.path;
                let id = host.id;
                self.vault.hosts.push(host);
                self.persist_vault();
                id
            }
        };
        if target.protocol == "sftp" {
            self.browse_files(id);
        } else {
            self.connect_or_show(id, tx);
        }
    }

    /// The newest terminal open to `host_id`.
    pub fn open_session_for(&self, host_id: Uuid) -> Option<Uuid> {
        self.sessions
            .iter()
            .rev()
            .find(|s| s.host_id == Some(host_id))
            .map(|s| s.id)
    }

    /// A tap on a host: shows its terminal when one is open, bringing it back if it dropped, and
    /// connects otherwise.
    pub fn connect_or_show(&mut self, host_id: Uuid, tx: &mut Tx) {
        self.hosts_ui.query = TextEdit::default();
        let Some(id) = self.open_session_for(host_id) else {
            self.connect_host(host_id, tx);
            return;
        };
        let dropped = self
            .sessions
            .iter()
            .any(|s| s.id == id && matches!(s.status, ConnectionStatus::Closed | ConnectionStatus::Error));
        if dropped {
            self.reconnect_session(id, tx);
        }
        self.show_session(id);
    }

    /// Opens the file browser on a host.
    pub fn browse_files(&mut self, host_id: Uuid) {
        self.hosts_ui.query = TextEdit::default();
        self.pages.clear();
        self.open_sftp_for_host(host_id);
    }

    /// The Hosts header's menu: what can be added or brought in.
    pub fn open_hosts_menu(&mut self) {
        let mut sheet = ActionSheet::new("Hosts")
            .item(&icons::PLUS, "Add host", |s, _| s.new_host())
            .item(&icons::FOLDER_PLUS, "New group", |s, _| s.new_group())
            .item(&icons::WIFI, "Find hosts on the network", |s, _| s.open_discovery())
            .item(&icons::DOWNLOAD, "Import from a server", |s, _| {
                s.open_import_wizard(WizardSource::Server);
            });
        if self.import_wizard.local_source {
            sheet = sheet.item(&icons::DOWNLOAD, "Import from this computer", |s, _| {
                s.open_import_wizard(WizardSource::ThisDevice);
            });
        }
        self.open_actions(sheet);
    }

    /// The host's menu: what a long press, a right click or its more button opens.
    pub fn open_host_menu(&mut self, host_id: Uuid) {
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == host_id).cloned() else {
            return;
        };
        let is_open = self.open_session_for(host_id).is_some();
        let address = self.host_address(&host);
        let mut sheet = ActionSheet::new(host.label.clone())
            .detail(address.clone())
            .item(&icons::TERMINAL, "Connect", move |s, tx| s.connect_or_show(host_id, tx));
        if is_open {
            sheet = sheet.item(&icons::PLUS, "New session", move |s, tx| s.connect_host(host_id, tx));
        }
        sheet = sheet
            .item(&icons::FOLDER, "Browse files", move |s, _| s.browse_files(host_id))
            .item(&icons::PENCIL, "Edit", move |s, _| s.edit_host(host_id))
            .item(&icons::COPY, "Duplicate", move |s, _| s.duplicate_host(host_id))
            .item(&icons::CLIPBOARD, "Copy address", move |s, tx| {
                s.copy_text(address.clone(), "Address copied.", tx);
            });
        if let Some(password) = host.password.clone().filter(|p| !p.is_empty()) {
            sheet = sheet.item(&icons::KEY, "Copy password", move |s, tx| {
                s.copy_secret(password.clone(), "Password", tx);
            });
        }
        let (pin_icon, pin_label) = if host.pinned {
            (&icons::PIN_OFF, "Unpin")
        } else {
            (&icons::PIN, "Pin to top")
        };
        sheet = sheet
            .item(pin_icon, pin_label, move |s, _| s.toggle_pin(host_id))
            .item(&icons::FOLDER_OPEN, "Move to group", move |s, _| s.pick_group_for_host(host_id))
            .danger_item(&icons::TRASH_2, "Delete", move |s, _| s.delete_host(host_id));
        self.open_actions(sheet);
    }

    /// Asks which group `host_id` belongs in.
    pub fn pick_group_for_host(&mut self, host_id: Uuid) {
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == host_id) else {
            return;
        };
        let current = self.host_group(host);
        let picker = self.group_picker(
            "Move to group",
            current,
            move |s, group, _| match group {
                GroupChoice::Group(g) => s.move_host_to_group(host_id, g),
                GroupChoice::New => {
                    s.ask_new_group(move |s, g, _| s.move_host_to_group(host_id, Some(g)));
                }
            },
        );
        self.open_picker(picker);
    }

    /// A picker of all groups with "No group" and "New group" around them.
    pub(super) fn group_picker(
        &self,
        title: &str,
        current: Option<Uuid>,
        choose: impl Fn(&mut State, GroupChoice, &mut Tx) + 'static,
    ) -> Picker {
        let mut items = vec![PickItem::new("none", "No group").icon(&icons::MINUS)];
        let mut groups: Vec<(String, Uuid)> = self
            .vault
            .groups
            .iter()
            .map(|g| (self.group_path(g.id), g.id))
            .collect();
        groups.sort_by_key(|(path, _)| path.to_lowercase());
        for (path, id) in groups {
            let n = self.group_count(id);
            let detail = if n == 1 { "1 host".to_owned() } else { format!("{n} hosts") };
            items.push(PickItem::new(id.to_string(), path).detail(detail).icon(&icons::FOLDER));
        }
        items.push(PickItem::new("new", "New group…").icon(&icons::FOLDER_PLUS));
        Picker::new(title, items, move |s, id, tx| {
            let choice = match id {
                "new" => GroupChoice::New,
                "none" => GroupChoice::Group(None),
                id => match id.parse::<Uuid>() {
                    Ok(g) => GroupChoice::Group(Some(g)),
                    Err(_) => return,
                },
            };
            choose(s, choice, tx);
        })
        .selected(current.map_or_else(|| "none".to_owned(), |g| g.to_string()))
    }

    pub fn move_host_to_group(&mut self, host_id: Uuid, group: Option<Uuid>) {
        if let Some(h) = self.vault.hosts.iter_mut().find(|h| h.id == host_id) {
            h.group_id = group;
            h.updated_at = Utc::now();
            self.persist_vault();
        }
    }

    pub fn toggle_pin(&mut self, host_id: Uuid) {
        if let Some(h) = self.vault.hosts.iter_mut().find(|h| h.id == host_id) {
            h.pinned = !h.pinned;
            h.updated_at = Utc::now();
            let text = if h.pinned { format!("Pinned {}", h.label) } else { format!("Unpinned {}", h.label) };
            self.persist_vault();
            self.notify(text);
        }
    }

    /// Copies the host under a new name and offers to edit it.
    pub fn duplicate_host(&mut self, host_id: Uuid) {
        let Some(at) = self.vault.hosts.iter().position(|h| h.id == host_id) else {
            return;
        };
        let mut copy = self.vault.hosts[at].clone();
        copy.id = Uuid::new_v4();
        copy.label = self.copy_label(&copy.label);
        copy.pinned = false;
        copy.last_connected_at = None;
        copy.updated_at = Utc::now();
        let (id, label) = (copy.id, copy.label.clone());
        self.vault.hosts.push(copy);
        self.persist_vault();
        self.notify_action(format!("Created {label}"), "Edit", move |s, _| s.edit_host(id));
    }

    /// `name copy`, `name copy 2`, … the first one no host has.
    fn copy_label(&self, label: &str) -> String {
        let taken = |l: &str| self.vault.hosts.iter().any(|h| h.label.eq_ignore_ascii_case(l));
        let base = format!("{label} copy");
        if !taken(&base) {
            return base;
        }
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|l| !taken(l))
            .unwrap_or(base)
    }

    /// Deletes the host at once; the notice can bring it back.
    pub fn delete_host(&mut self, host_id: Uuid) {
        let Some(at) = self.vault.hosts.iter().position(|h| h.id == host_id) else {
            return;
        };
        let host = self.vault.hosts.remove(at);
        self.vault.mark_deleted("host", host_id);
        self.persist_vault();
        let text = format!("Deleted {}", host.label);
        self.notify_action(text, "Undo", move |s, _| s.restore_host(host.clone()));
    }

    fn restore_host(&mut self, mut host: Host) {
        self.vault.unmark_deleted("host", host.id);
        host.updated_at = Utc::now();
        self.vault.hosts.push(host);
        self.persist_vault();
    }
}

/// What the user picked in a [`State::group_picker`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupChoice {
    Group(Option<Uuid>),
    New,
}

#[cfg(test)]
#[path = "host_actions_tests.rs"]
mod tests;
