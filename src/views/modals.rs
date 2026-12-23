//! The dialogs that sit above the whole app: the connection prompts, the snippet prompt and the
//! Zellij dialogs. Hosts, keys and other forms are pages, not dialogs.

mod frame;
mod host_key;
mod password;
mod update;

use hobel::{el, El};

use crate::state::State;
use crate::theme::{hexa, Palette, Ui};

pub use update::update_banner;

pub fn active_modal(s: &State, ui: &Ui) -> Option<El> {
    let p: &Palette = ui;
    if let Some(draft) = &s.host_editor {
        return Some(super::host_editor::host_editor_modal(s, draft, p));
    }
    if let Some(hk) = &s.host_key_prompt {
        return Some(host_key::host_key_modal(hk, ui));
    }
    if let Some(pw) = &s.password_prompt {
        return Some(password::password_modal(s, pw, ui));
    }

    if let Some(prompt) = &s.library.snippets.prompt {
        return Some(super::snippets::snippet_prompt_modal(prompt, ui));
    }

    if let Some(dialog) = super::zellij_ui::zellij_dialog_modal(s, p) {
        return Some(dialog);
    }
    if let Some(picker) = super::zellij_ui::zellij_picker_modal(s, p) {
        return Some(picker);
    }

    None
}

pub(crate) fn backdrop(inner: El) -> El {
    el().key("modal-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(hexa(0x000000, 165))
        .center()
        .padding(16.0)
        .child(inner)
}

#[cfg(test)]
#[path = "modals_tests.rs"]
mod modals_tests;
