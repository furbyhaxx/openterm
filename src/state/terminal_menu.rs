//! What the header and the menu of a terminal do: search, the tools panel, picking another
//! session, snippets, the text size, copying the output and the way into the files of the host.
//! Everything that sends is bound to the session it was asked for, so a session that is gone or
//! not connected takes nothing.

use hobel::Tx;
use hobel_icons as icons;
use uuid::Uuid;

use super::overlays::{ActionSheet, PickItem, Picker};
use super::{ConnectionStatus, KeyboardAddonTab, MainTab, State, TerminalSession};
use crate::terminal_view::{grid_key, MAX_FONT_SIZE, MIN_FONT_SIZE};

/// Id of the picker row that sets the text size back to the app's.
const DEFAULT_SIZE: &str = "default";
/// Id of the session picker row that opens a new connection.
const NEW_CONNECTION: &str = "new";

fn status_icon(status: ConnectionStatus) -> &'static hobel::Icon {
    match status {
        ConnectionStatus::Connected => &icons::CHECK_CIRCLE_2,
        ConnectionStatus::Connecting => &icons::LOADER_2,
        ConnectionStatus::Closed => &icons::UNLINK,
        ConnectionStatus::Error => &icons::ALERT_CIRCLE,
    }
}

impl State {
    fn terminal(&self, id: Uuid) -> Option<&TerminalSession> {
        self.sessions.iter().find(|s| s.id == id)
    }

    /// Opens the output search of session `id`, or closes it when it is open.
    pub fn toggle_terminal_search(&mut self, id: Uuid, tx: &mut Tx) {
        if self.terminal(id).is_some_and(|s| s.search_open) {
            self.terminal_search_close(id, tx);
        } else {
            self.open_terminal_search(id);
        }
    }

    /// Shows the output search of session `id`; its field takes the keyboard.
    pub fn open_terminal_search(&mut self, id: Uuid) {
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == id) {
            sess.search_open = true;
        }
    }

    /// Shows or hides the tools panel of session `id`.
    pub fn toggle_terminal_tools(&mut self, id: Uuid) {
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == id) {
            sess.addon = match sess.addon {
                KeyboardAddonTab::None => KeyboardAddonTab::Keys,
                _ => KeyboardAddonTab::None,
            };
        }
    }

    /// A list of every open session to bring one to the front, or to start a new connection.
    pub fn open_session_picker(&mut self) {
        let mut items: Vec<PickItem> = self
            .sessions
            .iter()
            .map(|s| {
                PickItem::new(s.id.to_string(), s.title.clone())
                    .detail(format!("{} · {}", s.address, s.status.word()))
                    .icon(status_icon(s.status))
            })
            .collect();
        items.push(PickItem::new(NEW_CONNECTION, "New connection").icon(&icons::PLUS));
        let mut picker = Picker::new("Sessions", items, |s, id, _tx| {
            if id == NEW_CONNECTION {
                s.go_to_tab(MainTab::Connections);
            } else if let Ok(id) = id.parse() {
                s.show_session(id);
            }
        });
        if let Some(active) = self.active_session {
            picker = picker.selected(active.to_string());
        }
        self.open_picker(picker);
    }

    /// The actions of session `id`.
    pub fn open_terminal_menu(&mut self, id: Uuid) {
        let Some(sess) = self.terminal(id) else { return };
        let down = matches!(sess.status, ConnectionStatus::Closed | ConnectionStatus::Error);
        let host = sess.host_id;
        let mut sheet = ActionSheet::new(sess.title.clone()).detail(format!("{} · {}", sess.address, sess.status.word()));
        sheet = sheet
            .item(&icons::SEARCH, "Search", move |s, _tx| s.open_terminal_search(id))
            .item(&icons::CODE, "Snippets", move |s, _tx| s.open_snippet_picker(id));
        if host.is_some() {
            sheet = sheet.item(&icons::FOLDER_OPEN, "Files here", move |s, _tx| s.open_terminal_files(id));
            sheet = sheet.item(&icons::UPLOAD, "Upload files here", move |s, tx| s.upload_to_terminal(id, tx));
        }
        sheet = sheet
            .item(&icons::TYPE, "Text size", move |s, _tx| s.open_text_size_picker(id))
            .item(&icons::COPY, "Copy all output", move |s, tx| s.copy_terminal_output(id, tx));
        if down {
            sheet = sheet.item(&icons::REFRESH_CW, "Reconnect", move |s, tx| s.reconnect_session(id, tx));
        }
        if let Some(host) = host {
            sheet = sheet.item(&icons::PLUS, "Duplicate", move |s, tx| s.connect_host(host, tx));
        }
        sheet = sheet.danger_item(&icons::X, "Close", move |s, _tx| s.ask_close_session(id));
        self.open_actions(sheet);
    }

    /// A list of the saved snippets; the one picked runs in session `id`.
    fn open_snippet_picker(&mut self, id: Uuid) {
        let items = self
            .vault
            .snippets
            .iter()
            .map(|snip| {
                let first = snip.script.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
                PickItem::new(snip.id.to_string(), snip.label.clone()).detail(first)
            })
            .collect();
        let picker = Picker::new("Run a snippet", items, move |s, snippet, _tx| {
            if let Ok(snippet) = snippet.parse() {
                s.run_snippet_in_session(id, snippet);
            }
        })
        .empty_hint("No snippets yet. Add one in the Snippets section of the vault.");
        self.open_picker(picker);
    }

    /// Whether session `id` can take input now; says why not when it cannot.
    fn session_takes_input(&mut self, id: Uuid) -> bool {
        match self.terminal(id).map(|s| s.status) {
            None => {
                self.notify_error("That terminal was closed, so nothing was sent.");
                false
            }
            Some(ConnectionStatus::Connected) => self.active_session == Some(id),
            Some(_) => {
                self.notify_error("The terminal is not connected, so nothing was sent. Reconnect first.");
                false
            }
        }
    }

    /// Runs snippet `snippet` in session `id`, if that session is still the front, connected one.
    pub fn run_snippet_in_session(&mut self, id: Uuid, snippet: Uuid) {
        if self.session_takes_input(id) {
            self.run_snippet_on_active(snippet);
        }
    }

    /// Types `command` and Enter into session `id`, if that session is still the front,
    /// connected one.
    pub fn run_command_in_session(&mut self, id: Uuid, command: &str) {
        if self.session_takes_input(id) {
            self.send_command_to_active(command);
        }
    }

    /// A list of text sizes; the one picked is kept for session `id` alone.
    fn open_text_size_picker(&mut self, id: Uuid) {
        let default = self.vault.settings.terminal_font_size;
        let current = self.terminal(id).and_then(|s| s.font_size);
        let mut items = vec![PickItem::new(DEFAULT_SIZE, "App default").detail(format!("{default} pt"))];
        items.extend((MIN_FONT_SIZE..=MAX_FONT_SIZE).map(|n| PickItem::new(n.to_string(), format!("{n} pt"))));
        let picker = Picker::new("Text size", items, move |s, pick, _tx| {
            let size = if pick == DEFAULT_SIZE { None } else { pick.parse().ok() };
            if let Some(sess) = s.sessions.iter_mut().find(|x| x.id == id) {
                sess.font_size = size;
            }
        })
        .selected(current.map_or_else(|| DEFAULT_SIZE.to_owned(), |n| n.to_string()));
        self.open_picker(picker);
    }

    /// Copies everything the terminal holds, scrollback included.
    pub fn copy_terminal_output(&mut self, id: Uuid, tx: &mut Tx) {
        let text = self.terminal(id).map(|s| s.term.all_text()).unwrap_or_default();
        if text.trim().is_empty() {
            self.notify("There is no output to copy yet.");
        } else {
            self.copy_text(text, "Output copied.", tx);
        }
    }

    /// Opens the files of the host of session `id`.
    pub fn open_terminal_files(&mut self, id: Uuid) {
        if let Some((host, folder)) = self.terminal_folder(id) {
            self.open_files_at(host, folder);
        }
    }

    fn upload_to_terminal(&mut self, id: Uuid, tx: &mut Tx) {
        if let Some((host, folder)) = self.terminal_folder(id) {
            self.pick_and_upload(host, folder, tx);
        }
    }

    /// The host of session `id` and the folder its shell is in, when the shell reports it.
    fn terminal_folder(&self, id: Uuid) -> Option<(Uuid, Option<String>)> {
        let sess = self.terminal(id)?;
        Some((sess.host_id?, sess.term.cwd_path()))
    }

    /// Hands the keyboard back to the terminal grid of session `id` once it shows.
    pub fn focus_terminal(&self, id: Uuid, tx: &mut Tx) {
        tx.focus_when_shown(grid_key(id), false);
    }
}
