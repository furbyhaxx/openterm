//! The questions around Zellij sessions and tabs: the session list, what can be done with one
//! session or tab, and the name and confirmation prompts behind them. Everything is an overlay of
//! the shared kind; nothing here keeps state of its own.

use hobel_icons as icons;
use openterm_ssh::SshCommand;
use openterm_zellij::{short_age, ZellijAction, ZellijSession};
use uuid::Uuid;

use super::overlays::{ActionSheet, Confirm, Overlay, PickItem, Picker, Prompt};
use super::{State, TerminalSession};

const PICKER_TITLE: &str = "Zellij sessions";
/// Id of the picker row that makes a new session.
const NEW_SESSION: &str = "new";
/// Prefix of the picker ids that name an existing session.
const SESSION_ID: &str = "session:";

/// "created 4d ago · 1 attached · exited" for one session.
fn session_meta(zs: &ZellijSession) -> String {
    let mut meta = Vec::new();
    if let Some(created) = &zs.created {
        meta.push(format!("created {} ago", short_age(created)));
    }
    if let Some(clients) = zs.clients {
        meta.push(format!("{clients} attached"));
    }
    if zs.exited {
        meta.push("exited".to_owned());
    }
    meta.join(" · ")
}

fn session_items(sess: &TerminalSession) -> Vec<PickItem> {
    let attached = sess.zellij.active_session.as_deref();
    let mut items: Vec<PickItem> = sess
        .zellij
        .sessions
        .iter()
        .map(|zs| {
            let mut item = PickItem::new(format!("{SESSION_ID}{}", zs.name), zs.name.clone())
                .icon(if zs.exited { &icons::HISTORY } else { &icons::LAYOUT_GRID });
            let meta = session_meta(zs);
            if !meta.is_empty() {
                item = item.detail(meta);
            }
            if attached == Some(zs.name.as_str()) {
                item = item.hint("Attached");
            }
            item
        })
        .collect();
    items.push(PickItem::new(NEW_SESSION, "New session").icon(&icons::PLUS));
    items
}

impl State {
    fn zellij_picker(&self, sid: Uuid) -> Option<Picker> {
        let sess = self.sessions.iter().find(|s| s.id == sid)?;
        let mut picker = Picker::new(PICKER_TITLE, session_items(sess), move |s, id, _tx| {
            if id == NEW_SESSION {
                s.ask_zellij_new_session(sid);
            } else if let Some(name) = id.strip_prefix(SESSION_ID) {
                s.open_zellij_session_menu(sid, name);
            }
        });
        if let Some(name) = &sess.zellij.active_session {
            picker = picker.selected(format!("{SESSION_ID}{name}"));
        }
        Some(picker)
    }

    /// Lists the Zellij sessions of the host of session `sid`, and reads them again.
    pub fn open_zellij_picker(&mut self, sid: Uuid) {
        let Some(picker) = self.zellij_picker(sid) else { return };
        if let Some(sess) = self.sessions.iter().find(|s| s.id == sid) {
            sess.send_cmd(SshCommand::ProbeZellijSessions);
        }
        self.open_picker(picker);
    }

    /// Redraws an open session list after the host answered with its sessions.
    pub(super) fn refresh_zellij_picker(&mut self, sid: Uuid) {
        let cursor = match &self.overlay {
            Overlay::Picker(p) if p.title == PICKER_TITLE && self.active_session == Some(sid) => p.cursor,
            _ => return,
        };
        if let Some(mut picker) = self.zellij_picker(sid) {
            picker.cursor = cursor;
            self.overlay = Overlay::Picker(picker);
        }
    }

    /// What can be done with the Zellij session `name`: attach, detach, rename, kill.
    pub fn open_zellij_session_menu(&mut self, sid: Uuid, name: &str) {
        let Some(sess) = self.sessions.iter().find(|s| s.id == sid) else { return };
        let Some(zs) = sess.zellij.sessions.iter().find(|z| z.name == name) else { return };
        let (exited, here) = (zs.exited, sess.zellij.active_session.as_deref() == Some(name));
        let mut sheet = ActionSheet::new(name);
        let meta = session_meta(zs);
        if !meta.is_empty() {
            sheet = sheet.detail(meta);
        }
        let (attach, rename, kill) = (name.to_owned(), name.to_owned(), name.to_owned());
        sheet = if here {
            sheet.item(&icons::LOG_OUT, "Detach", move |s, _tx| s.zellij_detach(sid))
        } else {
            let label = if exited { "Resurrect" } else { "Attach" };
            sheet.item(&icons::PLAY, label, move |s, _tx| s.zellij_attach(sid, &attach, false))
        };
        let (verb, icon) = if exited { ("Delete", &icons::TRASH_2) } else { ("Kill", &icons::X) };
        sheet = sheet
            .item(&icons::PENCIL, "Rename", move |s, _tx| s.ask_zellij_rename_session(sid, &rename))
            .danger_item(icon, format!("{verb} session"), move |s, _tx| {
                s.ask_zellij_kill_session(sid, &kill, exited);
            });
        self.open_actions(sheet);
    }

    /// What can be done with one tab: rename, move, close.
    pub fn open_zellij_tab_menu(&mut self, sid: Uuid, tab_id: u64) {
        let Some(sess) = self.sessions.iter().find(|s| s.id == sid) else { return };
        let Some(tab) = sess.zellij.tabs.iter().find(|t| t.tab_id == tab_id) else { return };
        let panes = if tab.pane_count == 1 { "1 pane".to_owned() } else { format!("{} panes", tab.pane_count) };
        let name = tab.name.clone();
        let sheet = ActionSheet::new(name.clone())
            .detail(panes)
            .item(&icons::PENCIL, "Rename", move |s, _tx| s.ask_zellij_rename_tab(sid, tab_id, &name))
            .item(&icons::ARROW_LEFT, "Move left", move |s, _tx| s.zellij_move_tab(sid, tab_id, false))
            .item(&icons::ARROW_RIGHT, "Move right", move |s, _tx| s.zellij_move_tab(sid, tab_id, true))
            .danger_item(&icons::X, "Close tab", move |s, _tx| {
                s.zellij_run(sid, ZellijAction::CloseTabById(tab_id));
            });
        self.open_actions(sheet);
    }

    /// Asks for the name of a session to create and attach to.
    pub fn ask_zellij_new_session(&mut self, sid: Uuid) {
        self.ask_text(
            Prompt::new("New Zellij session", "Name", "Create", move |s, name, _tx| {
                s.zellij_attach(sid, &name, true);
            })
            .placeholder("work"),
        );
    }

    fn ask_zellij_rename_session(&mut self, sid: Uuid, old: &str) {
        let from = old.to_owned();
        self.ask_text(
            Prompt::new("Rename session", "Name", "Rename", move |s, name, _tx| {
                s.zellij_rename_session(sid, &from, &name);
            })
            .initial(old),
        );
    }

    fn ask_zellij_rename_tab(&mut self, sid: Uuid, tab_id: u64, old: &str) {
        self.ask_text(
            Prompt::new("Rename tab", "Name", "Rename", move |s, name, _tx| {
                s.zellij_rename_tab(sid, tab_id, &name);
            })
            .initial(old),
        );
    }

    fn ask_zellij_kill_session(&mut self, sid: Uuid, name: &str, exited: bool) {
        let (verb, detail) = if exited {
            ("Delete", "The saved session is removed for good.")
        } else {
            ("Kill", "Everything running inside it stops.")
        };
        let target = name.to_owned();
        self.ask_confirm(
            Confirm::new(format!("{verb} {name}?"), detail, verb, move |s, _tx| {
                s.zellij_kill_session(sid, &target, exited);
            })
            .danger(),
        );
    }
}
