use std::collections::HashMap;
use std::fmt;

use chrono::Utc;
use hobel::TextEdit;
use hobel_icons as icons;
use openterm_core::{extract_variables, render_snippet, Snippet, Tombstone};
use uuid::Uuid;

use crate::state::library_ui::{first_line, SnippetEditor, SnippetMode, SnippetPrompt};
use crate::state::overlays::{ActionSheet, PickItem, Picker};
use crate::state::pages::Page;
use crate::state::{ConnectionStatus, KeyboardAddonTab, State};

/// Why a snippet was not sent.
#[derive(Debug, PartialEq, Eq)]
pub enum SendError {
    Gone,
    NotConnected(String),
    NeedsPasteMode(String),
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("That terminal is closed. Nothing was sent."),
            Self::NotConnected(title) => write!(f, "{title} is not connected. Nothing was sent."),
            Self::NeedsPasteMode(title) => write!(
                f,
                "{title} would run each line of this snippet. Use Run, or make the snippet one line."
            ),
        }
    }
}

const SHELL_HISTORY_MAX: usize = 100;

fn new_folder(search: &str) -> Option<PickItem> {
    let name = search.trim();
    (!name.is_empty()).then(|| PickItem::new(format!("new:{name}"), format!("New folder “{name}”")).icon(&icons::FOLDER_PLUS))
}

impl State {
    pub fn open_snippet_editor(&mut self, id: Option<Uuid>) {
        let existing = id.and_then(|id| self.vault.snippets.iter().find(|s| s.id == id));
        self.library.snippets.editor = SnippetEditor::new(existing);
        self.open_page(Page::SnippetEditor);
    }

    /// The folders in use, in alphabetical order.
    pub fn snippet_folders(&self) -> Vec<String> {
        let mut folders: Vec<String> = self.vault.snippets.iter().filter_map(|s| s.folder.clone()).collect();
        folders.sort_by_key(|f| f.to_lowercase());
        folders.dedup();
        folders
    }

    pub fn pick_snippet_folder(&mut self) {
        let mut items = vec![PickItem::new("", "No folder").icon(&icons::X)];
        items.extend(
            self.snippet_folders()
                .into_iter()
                .map(|f| PickItem::new(format!("f:{f}"), f).icon(&icons::FOLDER)),
        );
        let mut picker = Picker::new("Folder", items, |s, id, _| {
            s.library.snippets.editor.folder = match id {
                "" => None,
                id => id.strip_prefix("new:").or_else(|| id.strip_prefix("f:")).map(str::to_owned),
            };
        })
        .searchable()
        .from_search(new_folder);
        if let Some(folder) = &self.library.snippets.editor.folder {
            picker = picker.selected(format!("f:{folder}"));
        }
        self.open_picker(picker);
    }

    /// Saves the snippet page; says what is missing instead when it is not complete.
    pub fn save_snippet(&mut self) {
        let editor = &mut self.library.snippets.editor;
        let label = editor.label.text.trim().to_owned();
        if label.is_empty() {
            editor.error = Some("Give the snippet a name.".into());
            return;
        }
        let script = editor.script.text.trim_end().to_owned();
        if script.trim().is_empty() {
            editor.error = Some("Write the script to run.".into());
            return;
        }
        let (folder, tags, existing) = (editor.folder.clone(), editor.tag_list(), editor.existing);
        let now = Utc::now();
        match existing.and_then(|id| self.vault.snippets.iter_mut().find(|s| s.id == id)) {
            Some(snippet) => {
                snippet.label = label;
                snippet.script = script;
                snippet.folder = folder;
                snippet.tags = tags;
                snippet.updated_at = now;
            }
            None => self.vault.snippets.push(Snippet {
                id: Uuid::new_v4(),
                label,
                script,
                folder,
                tags,
                updated_at: now,
            }),
        }
        self.persist_vault();
        self.library.snippets.editor = SnippetEditor::default();
        self.close_page();
        self.notify_success("Snippet saved.");
    }

    pub fn duplicate_snippet(&mut self, id: Uuid) {
        let Some(pos) = self.vault.snippets.iter().position(|s| s.id == id) else {
            return;
        };
        let mut copy = self.vault.snippets[pos].clone();
        copy.id = Uuid::new_v4();
        copy.label = format!("{} copy", copy.label);
        copy.updated_at = Utc::now();
        self.vault.snippets.insert(pos + 1, copy);
        self.persist_vault();
        self.notify_success("Snippet duplicated.");
    }

    /// Deletes a snippet at once; Undo brings it back.
    pub fn delete_snippet(&mut self, id: Uuid) {
        let Some(pos) = self.vault.snippets.iter().position(|s| s.id == id) else {
            return;
        };
        let snippet = self.vault.snippets.remove(pos);
        self.vault.tombstones.push(Tombstone {
            kind: "snippet".into(),
            id,
            deleted_at: Utc::now(),
        });
        self.persist_vault();
        if self.page() == Some(Page::SnippetEditor) && self.library.snippets.editor.existing == Some(id) {
            self.close_page();
        }
        let text = format!("Deleted “{}”.", snippet.label);
        self.notify_action(text, "Undo", move |s, _| {
            let mut snippet = snippet.clone();
            snippet.updated_at = Utc::now();
            let at = pos.min(s.vault.snippets.len());
            s.vault.snippets.insert(at, snippet);
            s.vault.tombstones.retain(|t| !(t.kind == "snippet" && t.id == id));
            s.persist_vault();
        });
    }

    /// The terminals a snippet can go to: the ones that are connected.
    pub fn snippet_targets(&self) -> Vec<(Uuid, String)> {
        self.sessions
            .iter()
            .filter(|s| s.status == ConnectionStatus::Connected)
            .map(|s| (s.id, s.title.clone()))
            .collect()
    }

    pub fn snippet_actions(&mut self, id: Uuid) {
        let Some(snippet) = self.vault.snippets.iter().find(|s| s.id == id) else {
            return;
        };
        let script = snippet.script.clone();
        let mut sheet = ActionSheet::new(snippet.label.clone()).detail(first_line(&snippet.script).to_owned());
        match self.snippet_targets().as_slice() {
            [] => {}
            [(session, title)] => {
                let session = *session;
                sheet = sheet
                    .item(&icons::PLAY, format!("Run in {title}"), move |s, _| {
                        s.run_snippet(id, session, SnippetMode::Run);
                    })
                    .item(&icons::CORNER_DOWN_LEFT, format!("Insert in {title} without running"), move |s, _| {
                        s.run_snippet(id, session, SnippetMode::Insert);
                    });
            }
            _ => {
                sheet = sheet
                    .item(&icons::PLAY, "Run in…", move |s, _| s.pick_snippet_target(id, SnippetMode::Run))
                    .item(&icons::CORNER_DOWN_LEFT, "Insert without running…", move |s, _| {
                        s.pick_snippet_target(id, SnippetMode::Insert);
                    });
            }
        }
        sheet = sheet
            .item(&icons::COPY, "Copy", move |s, tx| s.copy_text(script.clone(), "Snippet copied.", tx))
            .item(&icons::PENCIL, "Edit", move |s, _| s.open_snippet_editor(Some(id)))
            .item(&icons::FILE_PLUS, "Duplicate", move |s, _| s.duplicate_snippet(id))
            .danger_item(&icons::TRASH_2, "Delete", move |s, _| s.delete_snippet(id));
        self.open_actions(sheet);
    }

    /// Asks which terminal gets the snippet.
    pub fn pick_snippet_target(&mut self, id: Uuid, mode: SnippetMode) {
        let items = self
            .sessions
            .iter()
            .filter(|s| s.status == ConnectionStatus::Connected)
            .map(|s| PickItem::new(s.id.to_string(), s.title.clone()).detail(s.address.clone()).icon(&icons::TERMINAL))
            .collect();
        let title = match mode {
            SnippetMode::Run => "Run in",
            SnippetMode::Insert => "Insert in",
        };
        self.open_picker(Picker::new(title, items, move |s, session, _| {
            if let Ok(session) = session.parse() {
                s.run_snippet(id, session, mode);
            }
        }));
    }

    /// Sends a snippet to the terminal the user is looking at.
    pub fn run_snippet_on_active(&mut self, snippet_id: Uuid) {
        if let Some(session) = self.active_session {
            self.run_snippet(snippet_id, session, SnippetMode::Run);
        }
    }

    /// Sends a snippet to `session`, after asking for its `{{variables}}`. The terminal is fixed
    /// here: if it is gone by the time the question is answered, nothing is sent.
    pub fn run_snippet(&mut self, snippet_id: Uuid, session: Uuid, mode: SnippetMode) {
        let Some(snippet) = self.vault.snippets.iter().find(|s| s.id == snippet_id) else {
            return;
        };
        let Some(title) = self.sessions.iter().find(|s| s.id == session).map(|s| s.title.clone()) else {
            self.notify_error(SendError::Gone.to_string());
            return;
        };
        let vars = extract_variables(&snippet.script);
        if vars.is_empty() {
            let script = snippet.script.clone();
            self.deliver_snippet(session, &script, mode);
            return;
        }
        self.library.snippets.prompt = Some(SnippetPrompt {
            snippet_id,
            session_id: session,
            session_title: title,
            label: snippet.label.clone(),
            template: snippet.script.clone(),
            inputs: vars.iter().map(|_| TextEdit::default()).collect(),
            vars,
            mode,
        });
    }

    pub fn submit_snippet_prompt(&mut self) {
        let Some(prompt) = self.library.snippets.prompt.take() else {
            return;
        };
        let values: HashMap<String, String> = prompt
            .vars
            .iter()
            .cloned()
            .zip(prompt.inputs.iter().map(|e| e.text.clone()))
            .collect();
        let text = render_snippet(&prompt.template, &values);
        self.deliver_snippet(prompt.session_id, &text, prompt.mode);
    }

    fn deliver_snippet(&mut self, session: Uuid, text: &str, mode: SnippetMode) {
        match self.send_to_session(session, text, mode) {
            Ok(()) => self.show_session(session),
            Err(e) => self.notify_error(e.to_string()),
        }
    }

    /// Types `text` into `session`, with Enter after it for [`SnippetMode::Run`]. Only a connected
    /// terminal takes it; nothing is kept for later.
    pub fn send_to_session(&mut self, session: Uuid, text: &str, mode: SnippetMode) -> Result<(), SendError> {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session) else {
            return Err(SendError::Gone);
        };
        if sess.status != ConnectionStatus::Connected || sess.cmd_tx.is_none() {
            return Err(SendError::NotConnected(sess.title.clone()));
        }
        let bytes = match mode {
            SnippetMode::Run => format!("{text}\n").into_bytes(),
            SnippetMode::Insert if !text.contains('\n') => text.as_bytes().to_vec(),
            SnippetMode::Insert if sess.term.bracketed_paste() => openterm_term::encode_paste(text, true),
            SnippetMode::Insert => return Err(SendError::NeedsPasteMode(sess.title.clone())),
        };
        sess.send_bytes(bytes);
        sess.addon = KeyboardAddonTab::None;
        if mode == SnippetMode::Run {
            self.remember_command(text);
        }
        Ok(())
    }

    /// Runs a command from the history in the terminal the user is looking at.
    pub fn send_command_to_active(&mut self, cmd: &str) {
        if let Some(session) = self.active_session {
            self.deliver_snippet(session, cmd, SnippetMode::Run);
        }
    }

    fn remember_command(&mut self, cmd: &str) {
        let history = &mut self.vault.shell_history;
        if !history.iter().any(|c| c == cmd) {
            history.insert(0, cmd.to_owned());
            history.truncate(SHELL_HISTORY_MAX);
        }
    }
}
