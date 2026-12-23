//! Opening a remote file on the preview page: text to read and edit, pictures, and the rest.

use std::sync::Arc;

use hobel::{ImageCache, TextEdit};
use openterm_ssh::sftp::{FileStamp, OpenedFile, PreviewContent, SaveError, base_name};
use openterm_ssh::SshError;
use uuid::Uuid;

use super::overlays::Confirm;
use super::pages::Page;
use super::sftp_state::{LoadFailure, Preview, PreviewBody};
use super::State;

impl State {
    /// Opens the file at `path` on the preview page.
    pub fn sftp_open_file(&mut self, tab_id: Uuid, path: String) {
        let Some(host_id) = self.sftp_tab(tab_id).map(|t| t.host_id) else {
            return;
        };
        self.files.preview = Some(Preview {
            tab_id,
            host_id,
            name: base_name(&path).to_owned(),
            path: path.clone(),
            body: PreviewBody::Loading,
            stamp: None,
            mode: 0,
            saving: false,
        });
        self.edits.sftp_editor = TextEdit::new("");
        self.open_page(Page::FilePreview);
        self.preview_fetch(tab_id, host_id, path);
    }

    /// Reads the open file again, dropping unsaved edits.
    pub fn preview_reload(&mut self) {
        let Some(p) = self.files.preview.as_mut() else {
            return;
        };
        p.body = PreviewBody::Loading;
        let (tab_id, host_id, path) = (p.tab_id, p.host_id, p.path.clone());
        self.preview_fetch(tab_id, host_id, path);
    }

    fn preview_fetch(&mut self, tab_id: Uuid, host_id: Uuid, path: String) {
        let asked = path.clone();
        self.sftp_run(
            host_id,
            tab_id,
            true,
            move |client| {
                let path = path.clone();
                async move { client.open_for_preview(&path).await }
            },
            move |state, _, result| state.preview_opened(&asked, result),
        );
    }

    fn preview_opened(&mut self, asked: &str, result: Result<OpenedFile, SshError>) {
        if self.files.preview.as_ref().is_none_or(|p| p.path != asked) {
            return;
        }
        let image_cache = self.image_cache();
        let Some(p) = self.files.preview.as_mut() else {
            return;
        };
        match result {
            Err(e) => p.body = PreviewBody::Failed(LoadFailure::of(&e).words),
            Ok(opened) => {
                p.path = opened.path;
                p.stamp = Some(opened.stamp);
                p.mode = opened.mode;
                p.body = match opened.content {
                    PreviewContent::Text { text, editable, truncated } => {
                        self.edits.sftp_editor = TextEdit::new(text.clone());
                        PreviewBody::Text { editable, truncated, original: text }
                    }
                    PreviewContent::Image { bytes, .. } => match image_cache {
                        Some(cache) => PreviewBody::Image(cache.load(bytes)),
                        None => PreviewBody::Failed("pictures can't be shown here".into()),
                    },
                    PreviewContent::Binary { kind } => PreviewBody::Binary(kind),
                };
            }
        }
    }

    fn image_cache(&mut self) -> Option<Arc<ImageCache>> {
        if self.files.images.is_none() {
            let handle = self.handle.clone()?;
            self.files.images = Some(Arc::new(ImageCache::new(Arc::new(move || handle.wake()))));
        }
        self.files.images.clone()
    }

    /// Unsaved edits are on the page.
    pub fn preview_dirty(&self) -> bool {
        match self.files.preview.as_ref().map(|p| &p.body) {
            Some(PreviewBody::Text { editable: true, original, .. }) => self.edits.sftp_editor.text != *original,
            _ => false,
        }
    }

    /// Saves the edits. A file that changed on the server meanwhile is not overwritten unless
    /// `overwrite_changed` says so.
    pub fn preview_save(&mut self, overwrite_changed: bool) {
        let text = self.edits.sftp_editor.text.clone();
        let Some(p) = self.files.preview.as_mut() else {
            return;
        };
        let Some(stamp) = p.stamp.clone() else {
            return;
        };
        if p.saving {
            return;
        }
        p.saving = true;
        let (tab_id, host_id, path) = (p.tab_id, p.host_id, p.path.clone());
        let bytes = text.clone().into_bytes();
        let saved_path = path.clone();
        self.sftp_run(
            host_id,
            tab_id,
            false,
            move |client| {
                let (path, bytes, stamp) = (path.clone(), bytes.clone(), stamp.clone());
                async move { Ok(client.save_text(&path, &bytes, &stamp, overwrite_changed).await) }
            },
            move |state, _, result| state.preview_saved(tab_id, &saved_path, text, result),
        );
    }

    pub(super) fn preview_saved(
        &mut self,
        tab_id: Uuid,
        path: &str,
        text: String,
        result: Result<Result<FileStamp, SaveError>, SshError>,
    ) {
        let Some(p) = self.files.preview.as_mut().filter(|p| p.path == path) else {
            return;
        };
        p.saving = false;
        let name = p.name.clone();
        let outcome = match result {
            Ok(Ok(stamp)) => SaveOutcome::Saved(stamp),
            Ok(Err(SaveError::Changed { now })) => SaveOutcome::Changed { still_there: now.is_some() },
            Ok(Err(SaveError::Failed(failure))) => SaveOutcome::Failed(failure.words()),
            Err(e) => SaveOutcome::Failed(LoadFailure::of(&e).words),
        };
        match outcome {
            SaveOutcome::Saved(stamp) => {
                p.stamp = Some(stamp);
                if let PreviewBody::Text { original, .. } = &mut p.body {
                    *original = text;
                }
                self.notify_success(format!("Saved {name}."));
                self.sftp_reload(tab_id);
            }
            SaveOutcome::Changed { still_there } => {
                let (body, label) = if still_there {
                    (
                        format!(
                            "{name} was changed on the server after you opened it. Saving now replaces those changes with yours."
                        ),
                        "Overwrite",
                    )
                } else {
                    (format!("{name} was deleted on the server after you opened it. Save it again?"), "Save again")
                };
                self.ask_confirm(
                    Confirm::new("The file changed on the server", body, label, |state, _| state.preview_save(true))
                        .danger(),
                );
            }
            SaveOutcome::Failed(words) => self.notify_error(format!("Couldn't save {name}: {words}.")),
        }
    }
}

/// What a save came to.
enum SaveOutcome {
    Saved(FileStamp),
    Changed { still_there: bool },
    Failed(String),
}
