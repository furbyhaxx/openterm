//! The app's commands: one table feeds the window shortcuts, the command palette and the
//! shortcut list in the settings.

use std::sync::LazyLock;

use hobel::{Icon, KeyEvent, Keybind, Tx};
use hobel_icons as icons;
use openterm_core::parse_quick_connect;
use uuid::Uuid;

use super::overlays::{Confirm, Overlay, PickItem, Picker};
use super::{ConnectionStatus, MainTab, State, VaultGate, VaultSection};
use crate::terminal_view::{MAX_FONT_SIZE, MIN_FONT_SIZE};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Palette,
    NewConnection,
    CloseTerminal,
    NextTerminal,
    PreviousTerminal,
    FindInTerminal,
    LargerText,
    SmallerText,
    #[cfg(target_os = "linux")]
    LocalShell,
    AddHost,
    ShowVaults,
    ShowFiles,
    ShowSettings,
}

pub struct CommandInfo {
    pub command: Command,
    pub label: &'static str,
    pub icon: &'static Icon,
    pub keys: Keybind,
}

fn info(command: Command, label: &'static str, icon: &'static Icon, keys: &str) -> CommandInfo {
    CommandInfo {
        command,
        label,
        icon,
        keys: Keybind::new(keys),
    }
}

/// Shells use most Ctrl keys, so everything that also works in a terminal needs Shift.
static COMMANDS: LazyLock<Vec<CommandInfo>> = LazyLock::new(|| {
    vec![
        info(Command::Palette, "Search everything", &icons::SEARCH, "ctrl+shift+p"),
        info(Command::NewConnection, "Connect to a host", &icons::PLUS, "ctrl+shift+t"),
        info(Command::CloseTerminal, "Close terminal", &icons::X, "ctrl+shift+w"),
        info(Command::NextTerminal, "Next terminal", &icons::ARROW_RIGHT, "ctrl+tab, ctrl+pagedown"),
        info(
            Command::PreviousTerminal,
            "Previous terminal",
            &icons::ARROW_LEFT,
            "ctrl+shift+tab, ctrl+pageup",
        ),
        info(Command::FindInTerminal, "Find in terminal", &icons::SEARCH, "ctrl+shift+f"),
        info(Command::LargerText, "Larger terminal text", &icons::ZOOM_IN, "ctrl+=, ctrl+shift+="),
        info(Command::SmallerText, "Smaller terminal text", &icons::ZOOM_OUT, "ctrl+-"),
        #[cfg(target_os = "linux")]
        info(Command::LocalShell, "Open a local shell", &icons::TERMINAL, "ctrl+shift+l"),
        info(Command::AddHost, "Add host", &icons::SERVER, "ctrl+shift+n"),
        info(Command::ShowVaults, "Show hosts", &icons::SERVER, "ctrl+shift+h"),
        info(Command::ShowFiles, "Show files", &icons::FOLDER, "ctrl+shift+e"),
        info(Command::ShowSettings, "Show settings", &icons::SETTINGS, "ctrl+comma"),
    ]
});

/// Every command with its keys, in the order the settings list them.
pub fn commands() -> &'static [CommandInfo] {
    &COMMANDS
}

/// Window-wide shortcuts. They come before the terminal and before any focused field.
pub fn on_key_capture(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let bare = !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt);
    if bare || s.gate != VaultGate::Open || s.host_key_prompt.is_some() || s.password_prompt.is_some() {
        return false;
    }
    let Some(info) = COMMANDS.iter().find(|c| c.keys.matches(ev)) else {
        return false;
    };
    if s.overlay.is_open() {
        let toggles = info.command == Command::Palette && matches!(s.overlay, Overlay::Picker(_));
        if toggles {
            s.close_overlay();
        }
        return toggles;
    }
    if !s.command_available(info.command) {
        return false;
    }
    s.run_command(info.command, tx);
    true
}

impl State {
    fn command_available(&self, command: Command) -> bool {
        match command {
            Command::CloseTerminal
            | Command::FindInTerminal
            | Command::LargerText
            | Command::SmallerText => self.active_session.is_some() && self.page().is_none(),
            Command::NextTerminal | Command::PreviousTerminal => !self.sessions.is_empty(),
            _ => true,
        }
    }

    /// Runs a command; one that leads away from an editor with typed changes asks first.
    pub fn run_command(&mut self, command: Command, tx: &mut Tx) {
        let stays = matches!(
            command,
            Command::Palette | Command::NewConnection | Command::LargerText | Command::SmallerText
        );
        if stays {
            self.do_command(command, tx);
        } else {
            self.leaving(tx, move |s, tx| s.do_command(command, tx));
        }
    }

    fn do_command(&mut self, command: Command, tx: &mut Tx) {
        match command {
            Command::Palette => self.open_palette(),
            Command::NewConnection => self.open_host_palette(),
            Command::CloseTerminal => {
                if let Some(id) = self.active_session {
                    self.ask_close_session(id);
                }
            }
            Command::NextTerminal => self.step_session(1),
            Command::PreviousTerminal => self.step_session(-1),
            Command::FindInTerminal => {
                if let Some(id) = self.active_session {
                    self.open_terminal_search(id);
                }
            }
            Command::LargerText => self.step_terminal_text(1),
            Command::SmallerText => self.step_terminal_text(-1),
            #[cfg(target_os = "linux")]
            Command::LocalShell => self.open_local_shell(tx),
            Command::AddHost => {
                self.go_to_section(VaultSection::Hosts);
                self.new_host();
            }
            Command::ShowVaults => self.go_to_section(VaultSection::Hosts),
            Command::ShowFiles => self.go_to_tab(MainTab::Sftp),
            Command::ShowSettings => self.go_to_tab(MainTab::Settings),
        }
        tx.instant();
    }

    /// Closes a terminal; one that is still connected asks first.
    pub fn ask_close_session(&mut self, id: Uuid) {
        let Some(sess) = self.sessions.iter().find(|x| x.id == id) else { return };
        if sess.status != ConnectionStatus::Connected {
            self.close_session(id);
            return;
        }
        self.ask_confirm(
            Confirm::new(
                format!("Close {}?", sess.title),
                "Programs running in this terminal stop, unless they run inside Zellij, tmux or screen.",
                "Close",
                move |s, _| s.close_session(id),
            )
            .danger(),
        );
    }

    fn step_session(&mut self, step: isize) {
        let len = self.sessions.len();
        if len == 0 {
            return;
        }
        let at = self
            .active_session
            .and_then(|id| self.sessions.iter().position(|x| x.id == id));
        let next = match at {
            Some(at) => (at + len).saturating_add_signed(step) % len,
            None if step < 0 => len - 1,
            None => 0,
        };
        self.show_session(self.sessions[next].id);
    }

    fn step_terminal_text(&mut self, step: i8) {
        let default = self.vault.settings.terminal_font_size;
        let Some(sess) = self.active_session_mut() else { return };
        let size = sess
            .font_size
            .unwrap_or(default)
            .saturating_add_signed(step)
            .clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        sess.font_size = Some(size);
    }

    /// Hosts, open terminals, snippets and commands in one searchable list.
    pub fn open_palette(&mut self) {
        let sessions = self.sessions.iter().map(|x| {
            PickItem::new(format!("session:{}", x.id), &x.title)
                .detail(format!("Open terminal, {}", x.status.word().to_lowercase()))
                .icon(&icons::TERMINAL)
        });
        let snippets = self.vault.snippets.iter().filter(|_| self.active_session.is_some()).map(|x| {
            PickItem::new(format!("snippet:{}", x.id), &x.label)
                .detail("Run snippet in this terminal")
                .icon(&icons::CODE)
        });
        let commands = COMMANDS
            .iter()
            .filter(|c| c.command != Command::Palette && self.command_available(c.command))
            .map(|c| {
                PickItem::new(format!("command:{:?}", c.command), c.label)
                    .icon(c.icon)
                    .hint(c.keys.label())
            });
        let items = sessions
            .chain(self.host_items())
            .chain(snippets)
            .chain(commands)
            .collect();
        self.show_palette("Search everything", items);
    }

    pub fn open_host_palette(&mut self) {
        let items = self.host_items().collect();
        self.show_palette("Connect to", items);
    }

    fn host_items(&self) -> impl Iterator<Item = PickItem> + '_ {
        let mut hosts: Vec<_> = self.vault.hosts.iter().collect();
        hosts.sort_by_key(|h| std::cmp::Reverse((h.pinned, h.last_connected_at)));
        hosts.into_iter().map(|h| {
            PickItem::new(format!("host:{}", h.id), &h.label)
                .detail(h.display_address())
                .icon(&icons::SERVER)
        })
    }

    fn show_palette(&mut self, title: &str, items: Vec<PickItem>) {
        self.open_picker(
            Picker::new(title, items, |s, id, tx| s.palette_picked(id, tx))
                .searchable()
                .from_search(address_item)
                .empty_hint("Type an address such as user@host."),
        );
    }

    fn palette_picked(&mut self, id: &str, tx: &mut Tx) {
        let Some((kind, value)) = id.split_once(':') else { return };
        let uuid = value.parse::<Uuid>();
        match (kind, uuid) {
            ("session", Ok(id)) => self.leaving(tx, move |s, _| s.show_session(id)),
            ("host", Ok(id)) => self.leaving(tx, move |s, tx| s.connect_host(id, tx)),
            ("snippet", Ok(id)) => self.run_snippet_on_active(id),
            ("connect", _) => {
                if let Ok(target) = parse_quick_connect(value) {
                    self.leaving(tx, move |s, tx| s.connect_target(target.clone(), tx));
                }
            }
            ("command", _) => {
                if let Some(c) = COMMANDS.iter().find(|c| format!("{:?}", c.command) == value) {
                    self.run_command(c.command, tx);
                }
            }
            _ => {}
        }
    }
}

/// "Connect to ..." for search text that is an address.
fn address_item(search: &str) -> Option<PickItem> {
    let address = search.contains(['@', ':']) || search.starts_with("ssh ");
    if !address || parse_quick_connect(search).is_err() {
        return None;
    }
    Some(PickItem::new(format!("connect:{search}"), format!("Connect to {search}")).icon(&icons::LINK))
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod tests;
