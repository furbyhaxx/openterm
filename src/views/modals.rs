//! The dialogs that sit above the whole app: the connection prompts, the snippet prompt and the
//! Zellij dialogs. Hosts, keys and other forms are pages, not dialogs.

pub(crate) mod frame;
mod host_key;
mod password;
mod update;

use hobel::El;

use crate::state::State;
use crate::theme::Ui;

pub use update::update_banner;

pub fn active_modal(s: &State, ui: &Ui) -> Option<El> {
    if let Some(hk) = &s.host_key_prompt {
        return Some(host_key::host_key_modal(hk, ui));
    }
    if let Some(pw) = &s.password_prompt {
        return Some(password::password_modal(s, pw, ui));
    }

    if let Some(prompt) = &s.library.snippets.prompt {
        return Some(super::snippets::snippet_prompt_modal(prompt, ui));
    }

    None
}

#[cfg(test)]
#[path = "modals_tests.rs"]
mod modals_tests;
