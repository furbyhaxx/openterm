use chrono::{DateTime, Utc};
use hobel::FileDialogOptions;
use hobel_icons as icons;
use openterm_core::SessionLog;
use uuid::Uuid;

use crate::state::library_ui::{clean_terminal_text, LogLoad, LogView};
use crate::state::overlays::ActionSheet;
use crate::state::pages::Page;
use crate::state::State;

/// Bookmarked logs stay beyond this number.
const MAX_LOGS: usize = 50;

/// What reading a log gave.
pub enum LogRead {
    Lines(Vec<String>),
    Failed(String),
}

impl State {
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
            if let Some(storage) = &self.storage {
                storage.delete_log(dropped.id);
            }
        }
        self.persist_vault();
    }

    /// Opens the page of a log and reads its text off the UI thread.
    pub fn open_log(&mut self, id: Uuid) {
        let Some(log) = self.vault.session_logs.iter().find(|l| l.id == id) else {
            return;
        };
        let mut view = LogView::open(id, &log.comment);
        let legacy = (!log.content.is_empty()).then(|| log.content.clone());
        if let Some(text) = legacy {
            view.set_lines(clean_terminal_text(&text));
            self.library.logs.view = view;
            self.open_page(Page::LogDetail(id));
            return;
        }
        self.library.logs.view = view;
        self.open_page(Page::LogDetail(id));
        let Some(storage) = self.storage.clone() else {
            self.log_read(id, LogRead::Lines(Vec::new()));
            return;
        };
        let Some(handle) = self.handle.clone() else {
            let read = match storage.read_log(id) {
                Ok(text) => LogRead::Lines(clean_terminal_text(&text)),
                Err(e) => LogRead::Failed(e),
            };
            self.log_read(id, read);
            return;
        };
        let started = hobel::task::spawn("log-read", move || {
            let read = match storage.read_log(id) {
                Ok(text) => LogRead::Lines(clean_terminal_text(&text)),
                Err(e) => LogRead::Failed(e),
            };
            handle.update_if(move |s, tx| {
                s.log_read(id, read);
                tx.instant();
                true
            });
        });
        if started.is_err() {
            self.log_read(id, LogRead::Failed("The reading could not be started.".into()));
        }
    }

    /// Shows the text of log `id` once it arrived, unless the page moved on.
    pub fn log_read(&mut self, id: Uuid, read: LogRead) {
        let view = &mut self.library.logs.view;
        if view.id != Some(id) {
            return;
        }
        match read {
            LogRead::Lines(lines) => view.set_lines(lines),
            LogRead::Failed(why) => view.load = LogLoad::Failed(why),
        }
    }

    pub fn toggle_log_bookmark(&mut self, id: Uuid) {
        if let Some(log) = self.vault.session_logs.iter_mut().find(|l| l.id == id) {
            log.bookmarked = !log.bookmarked;
            self.persist_vault();
        }
    }

    /// Saves the note typed on the log page.
    pub fn save_log_comment(&mut self) {
        let view = &self.library.logs.view;
        let (Some(id), comment) = (view.id, view.comment.text.trim().to_owned()) else {
            return;
        };
        if let Some(log) = self.vault.session_logs.iter_mut().find(|l| l.id == id)
            && log.comment != comment
        {
            log.comment = comment;
            self.persist_vault();
        }
    }

    /// Deletes a log at once; Undo writes it back.
    pub fn delete_log(&mut self, id: Uuid) {
        let Some(pos) = self.vault.session_logs.iter().position(|l| l.id == id) else {
            return;
        };
        let mut log = self.vault.session_logs.remove(pos);
        if log.content.is_empty()
            && let Some(storage) = &self.storage
        {
            if let Ok(text) = storage.read_log(id) {
                log.content = text;
            }
            storage.delete_log(id);
        }
        self.persist_vault();
        self.pages.retain(|p| *p != Page::LogDetail(id));
        let text = format!("Deleted the log of {}.", log.host_label);
        self.notify_action(text, "Undo", move |s, _| {
            let mut log = log.clone();
            if let Some(storage) = &s.storage
                && !log.content.is_empty()
                && storage.write_log(log.id, &log.content).is_ok()
            {
                log.content.clear();
            }
            let at = pos.min(s.vault.session_logs.len());
            s.vault.session_logs.insert(at, log);
            s.persist_vault();
        });
    }

    pub fn log_actions(&mut self, id: Uuid) {
        let Some(log) = self.vault.session_logs.iter().find(|l| l.id == id) else {
            return;
        };
        let marked = log.bookmarked;
        let sheet = ActionSheet::new(log.host_label.clone())
            .item(&icons::FILE_TEXT, "Open", move |s, _| s.open_log(id))
            .item(
                &icons::BOOKMARK,
                if marked { "Remove bookmark" } else { "Bookmark" },
                move |s, _| s.toggle_log_bookmark(id),
            )
            .danger_item(&icons::TRASH_2, "Delete", move |s, _| s.delete_log(id));
        self.open_actions(sheet);
    }

    pub fn log_more_actions(&mut self, id: Uuid) {
        let Some(log) = self.vault.session_logs.iter().find(|l| l.id == id) else {
            return;
        };
        let name = format!("{}.log", log.host_label.replace(['/', '\\', ' '], "-"));
        let sheet = ActionSheet::new("Log")
            .item(&icons::SHARE, "Share as text", |s, tx| {
                tx.share_text(s.library.logs.view.text());
            })
            .item(&icons::DOWNLOAD, "Save as file…", move |_, tx| {
                let options = FileDialogOptions {
                    title: "Save log".into(),
                    file_name: Some(name.clone()),
                    ..FileDialogOptions::default()
                };
                tx.pick_save_file(options, |s: &mut State, res, _| match res {
                    Ok(Some(file)) => match file.write_bytes(s.library.logs.view.text().as_bytes()) {
                        Ok(()) => s.notify_success("Log saved."),
                        Err(e) => s.notify_error(format!("The log could not be saved: {e}")),
                    },
                    Ok(None) => {}
                    Err(e) => s.notify_error(format!("The file could not be created: {e}")),
                });
            })
            .danger_item(&icons::TRASH_2, "Delete log", move |s, _| s.delete_log(id));
        self.open_actions(sheet);
    }
}
