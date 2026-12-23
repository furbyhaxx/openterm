//! The host editor: opening it, the pickers it uses, saving and deleting.

use hobel::Tx;
use hobel_icons as icons;
use openterm_core::{Host, HostOsIcon};
use uuid::Uuid;

use crate::state::hosts_ui::{
    FormSection, GroupFilter, HostForm, SignIn, StartUp, ZellijMode, KEEPALIVE_CHOICES,
};
use crate::state::overlays::{PickItem, Picker};
use crate::state::pages::Page;
use crate::state::State;

/// Terminal font sizes the editor offers besides the app's own.
pub const FONT_SIZES: [u8; 10] = [9, 10, 11, 12, 13, 14, 16, 18, 20, 24];

/// Every system a host can be marked as, with the name the picker shows.
pub const OS_CHOICES: [(HostOsIcon, &str); 14] = [
    (HostOsIcon::Linux, "Linux"),
    (HostOsIcon::Arch, "Arch Linux"),
    (HostOsIcon::Debian, "Debian"),
    (HostOsIcon::Ubuntu, "Ubuntu"),
    (HostOsIcon::Alpine, "Alpine"),
    (HostOsIcon::Rocky, "Rocky Linux"),
    (HostOsIcon::Alma, "AlmaLinux"),
    (HostOsIcon::Fedora, "Fedora"),
    (HostOsIcon::Amazon, "Amazon Linux"),
    (HostOsIcon::Freebsd, "FreeBSD"),
    (HostOsIcon::Macos, "macOS"),
    (HostOsIcon::Windows, "Windows"),
    (HostOsIcon::Router, "Router or switch"),
    (HostOsIcon::Docker, "Container"),
];

/// The name of a system in the picker and the editor.
pub fn os_name(os: HostOsIcon) -> &'static str {
    OS_CHOICES.iter().find(|(o, _)| *o == os).map_or("Linux", |(_, n)| n)
}

impl State {
    /// Opens the editor on a blank host, in the group the list is showing.
    pub fn new_host(&mut self) {
        let group = match self.hosts_ui.filter {
            GroupFilter::Group(g) => Some(g),
            _ => None,
        };
        self.hosts_ui.host = HostForm::blank(group);
        self.open_page(Page::HostEditor);
    }

    pub fn edit_host(&mut self, host_id: Uuid) {
        let Some(host) = self.vault.hosts.iter().find(|h| h.id == host_id) else {
            return;
        };
        self.hosts_ui.host = HostForm::edit(host, &self.vault);
        self.open_page(Page::HostEditor);
    }

    /// Hosts that can be this host's jump host: not itself, and none that would loop back to it.
    pub fn jump_candidates(&self, host: Option<Uuid>) -> Vec<&Host> {
        let loops_back = |start: &Host| {
            let mut at = Some(start);
            for _ in 0..16 {
                let Some(h) = at else { return false };
                if Some(h.id) == host {
                    return true;
                }
                at = h.jump_host_id.and_then(|j| self.vault.hosts.iter().find(|x| x.id == j));
            }
            true
        };
        self.vault
            .hosts
            .iter()
            .filter(|h| Some(h.id) != host && !loops_back(h))
            .collect()
    }

    /// Checks the form and saves it. Problems show on their fields and nothing is saved.
    /// With `connect`, the host opens right after.
    pub fn save_host(&mut self, connect: bool, tx: &mut Tx) {
        self.hosts_ui.host.commit_tags();
        self.hosts_ui.host.tried_save = true;
        let errors = self.hosts_ui.host.errors();
        if let Some((section, key)) = errors.first() {
            if let Some(section) = section
                && !self.hosts_ui.host.is_open(section)
            {
                self.hosts_ui.host.toggle(section);
            }
            tx.focus(key, false);
            self.notify_error("Some fields need a change. They are marked in red.");
            return;
        }
        let form = &self.hosts_ui.host;
        let mut host = form
            .existing
            .and_then(|id| self.vault.hosts.iter().find(|h| h.id == id).cloned())
            .unwrap_or_else(|| Host::new("", "host"));
        form.apply(&mut host);
        let (id, label) = (host.id, host.label.clone());
        match self.vault.hosts.iter_mut().find(|h| h.id == id) {
            Some(slot) => *slot = host,
            None => self.vault.hosts.push(host),
        }
        self.persist_vault();
        self.hosts_ui.host.mark_clean();
        self.close_page();
        if connect {
            self.connect_or_show(id, tx);
        } else {
            self.notify_success(format!("Saved {label}"));
        }
    }

    /// Deletes the host being edited and leaves the editor; the notice can bring it back.
    pub fn delete_edited_host(&mut self) {
        if let Some(id) = self.hosts_ui.host.existing {
            self.hosts_ui.host.mark_clean();
            self.close_page();
            self.delete_host(id);
        }
    }

    pub fn toggle_form_section(&mut self, section: FormSection) {
        self.hosts_ui.host.toggle(section);
    }

    pub fn remove_tag(&mut self, at: usize) {
        let tags = &mut self.hosts_ui.host.values.tags;
        if at < tags.len() {
            tags.remove(at);
        }
    }

    pub fn remove_env_row(&mut self, at: usize) {
        let env = &mut self.hosts_ui.host.env;
        if at < env.len() {
            env.remove(at);
        }
    }

    pub fn pick_sign_in(&mut self) {
        let methods: Vec<(SignIn, &str, &str)> = {
            let mut m = vec![
                (SignIn::Auto, "Automatic", "Keys on this device, then ask for a password."),
                (SignIn::Password, "Password", "Saved in your vault, encrypted."),
                (SignIn::Key, "Key from the keychain", "One of the keys in Vaults."),
            ];
            if cfg!(not(target_os = "android")) || self.hosts_ui.host.values.method == SignIn::KeyFile {
                m.push((SignIn::KeyFile, "Key file", "A private key file on this computer."));
            }
            m.push((SignIn::Login, "Shared login", "A user name and password or key used by several hosts."));
            m
        };
        let items = methods
            .iter()
            .map(|(m, title, detail)| PickItem::new(format!("{m:?}"), *title).detail(*detail))
            .collect();
        let selected = format!("{:?}", self.hosts_ui.host.values.method);
        let picker = Picker::new("Sign in with", items, move |s, id, _| {
            if let Some((m, ..)) = methods.iter().find(|(m, ..)| format!("{m:?}") == id) {
                s.hosts_ui.host.values.method = *m;
            }
        })
        .selected(selected);
        self.open_picker(picker);
    }

    pub fn pick_key(&mut self) {
        let items = self
            .vault
            .keys
            .iter()
            .map(|k| PickItem::new(k.id.to_string(), k.label.clone()).detail(k.kind.label()).icon(&icons::KEY))
            .collect();
        let mut picker = Picker::new("Key", items, |s, id, _| {
            s.hosts_ui.host.values.key_id = id.parse().ok();
        })
        .empty_hint("No keys yet. Add one under Vaults, Keychain.");
        if let Some(id) = self.hosts_ui.host.values.key_id {
            picker = picker.selected(id.to_string());
        }
        self.open_picker(picker);
    }

    pub fn pick_login(&mut self) {
        let items = self
            .vault
            .identities
            .iter()
            .map(|i| {
                let how = if i.key_id.is_some() { "key" } else { "password" };
                PickItem::new(i.id.to_string(), i.label.clone())
                    .detail(format!("{} · {how}", i.username))
                    .icon(&icons::USER)
            })
            .collect();
        let mut picker = Picker::new("Shared login", items, |s, id, _| {
            s.hosts_ui.host.values.identity_id = id.parse().ok();
        })
        .empty_hint("No shared logins yet.");
        if let Some(id) = self.hosts_ui.host.values.identity_id {
            picker = picker.selected(id.to_string());
        }
        self.open_picker(picker);
    }

    pub fn pick_host_group(&mut self) {
        let current = self.hosts_ui.host.values.group_id;
        let picker = self.group_picker("Group", current, |s, choice, _| match choice {
            super::GroupChoice::Group(g) => s.hosts_ui.host.values.group_id = g,
            super::GroupChoice::New => s.ask_new_group(|s, g, _| s.hosts_ui.host.values.group_id = Some(g)),
        });
        self.open_picker(picker);
    }

    pub fn pick_os(&mut self) {
        let items = OS_CHOICES
            .iter()
            .map(|(os, name)| PickItem::new(format!("{os:?}"), *name).detail(os.short_label()))
            .collect();
        let selected = format!("{:?}", self.hosts_ui.host.values.os);
        let picker = Picker::new("System", items, |s, id, _| {
            if let Some((os, _)) = OS_CHOICES.iter().find(|(os, _)| format!("{os:?}") == id) {
                s.hosts_ui.host.values.os = *os;
            }
        })
        .selected(selected);
        self.open_picker(picker);
    }

    pub fn pick_jump_host(&mut self) {
        let own = self.hosts_ui.host.existing;
        let mut items = vec![PickItem::new("none", "No jump host").icon(&icons::MINUS)];
        let mut hosts = self.jump_candidates(own);
        hosts.sort_by_key(|h| h.label.to_lowercase());
        items.extend(hosts.into_iter().map(|h| {
            PickItem::new(h.id.to_string(), h.label.clone())
                .detail(self.host_address(h))
                .icon(&icons::SERVER)
        }));
        let selected = self
            .hosts_ui
            .host
            .values
            .jump_host_id
            .map_or_else(|| "none".to_owned(), |j| j.to_string());
        let picker = Picker::new("Jump host", items, |s, id, _| {
            s.hosts_ui.host.values.jump_host_id = id.parse().ok();
        })
        .selected(selected);
        self.open_picker(picker);
    }

    pub fn pick_keepalive(&mut self) {
        let items = KEEPALIVE_CHOICES
            .iter()
            .map(|secs| PickItem::new(secs.to_string(), format!("Every {secs} seconds")))
            .collect();
        let picker = Picker::new("Keepalive", items, |s, id, _| {
            if let Ok(secs) = id.parse() {
                s.hosts_ui.host.values.keepalive = secs;
            }
        })
        .selected(self.hosts_ui.host.values.keepalive.to_string());
        self.open_picker(picker);
    }

    pub fn pick_startup(&mut self) {
        let items = vec![
            PickItem::new("Nothing", "Nothing").detail("Just open the shell."),
            PickItem::new("Snippet", "A snippet").detail("Run one from your snippets."),
            PickItem::new("Command", "A command").detail("Type the command here."),
        ];
        let picker = Picker::new("Run on connect", items, |s, id, _| {
            s.hosts_ui.host.values.startup = match id {
                "Snippet" => StartUp::Snippet,
                "Command" => StartUp::Command,
                _ => StartUp::Nothing,
            };
        })
        .selected(format!("{:?}", self.hosts_ui.host.values.startup));
        self.open_picker(picker);
    }

    pub fn pick_snippet(&mut self) {
        let items = self
            .vault
            .snippets
            .iter()
            .map(|s| PickItem::new(s.id.to_string(), s.label.clone()).detail(s.script.lines().next().unwrap_or_default().to_owned()).icon(&icons::CODE))
            .collect();
        let mut picker = Picker::new("Snippet", items, |s, id, _| {
            s.hosts_ui.host.values.startup_snippet_id = id.parse().ok();
        })
        .empty_hint("No snippets yet. Add one under Vaults, Snippets.");
        if let Some(id) = self.hosts_ui.host.values.startup_snippet_id {
            picker = picker.selected(id.to_string());
        }
        self.open_picker(picker);
    }

    pub fn pick_font_size(&mut self) {
        let mut items = vec![PickItem::new("default", "App default")];
        items.extend(FONT_SIZES.iter().map(|n| PickItem::new(n.to_string(), format!("{n} pt"))));
        let current = self
            .hosts_ui
            .host
            .values
            .font_size
            .map_or_else(|| "default".to_owned(), |n| n.to_string());
        let picker = Picker::new("Font size", items, |s, id, _| {
            s.hosts_ui.host.values.font_size = id.parse().ok();
        })
        .selected(current);
        self.open_picker(picker);
    }

    pub fn pick_host_zellij(&mut self) {
        let picker = zellij_picker(false, self.hosts_ui.host.values.zellij, |s, mode| {
            s.hosts_ui.host.values.zellij = mode;
        });
        self.open_picker(picker);
    }

    pub fn pick_group_zellij(&mut self) {
        let picker = zellij_picker(true, self.hosts_ui.group.zellij, |s, mode| {
            s.hosts_ui.group.zellij = mode;
        });
        self.open_picker(picker);
    }

    pub fn pick_group_login(&mut self) {
        let mut items = vec![PickItem::new("none", "None").icon(&icons::MINUS)];
        items.extend(self.vault.identities.iter().map(|i| {
            PickItem::new(i.id.to_string(), i.label.clone())
                .detail(i.username.clone())
                .icon(&icons::USER)
        }));
        let selected = self
            .hosts_ui
            .group
            .identity_id
            .map_or_else(|| "none".to_owned(), |i| i.to_string());
        let picker = Picker::new("Default login", items, |s, id, _| {
            s.hosts_ui.group.identity_id = id.parse().ok();
        })
        .selected(selected);
        self.open_picker(picker);
    }
}

/// The Zellij choices of a host or of a group's defaults.
fn zellij_picker(for_group: bool, current: ZellijMode, set: fn(&mut State, ZellijMode)) -> Picker {
    let first = if for_group {
        PickItem::new("Default", "Detect").detail("Use Zellij when the server has it.")
    } else {
        PickItem::new("Default", "Default").detail("Follow the group's choice, otherwise detect Zellij.")
    };
    let items = vec![
        first,
        PickItem::new("Off", "Off").detail("Never look for Zellij."),
        PickItem::new("Attach", "Attach to a session").detail("Attach to the named session, or create it."),
        PickItem::new("Picker", "Ask each time").detail("Choose a session when connecting."),
    ];
    Picker::new("Zellij", items, move |s, id, _| {
        let mode = match id {
            "Off" => ZellijMode::Off,
            "Attach" => ZellijMode::Attach,
            "Picker" => ZellijMode::Picker,
            _ => ZellijMode::Default,
        };
        set(s, mode);
    })
    .selected(format!("{current:?}"))
}
