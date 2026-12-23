//! Keys, logins, snippets, port forwards and session logs: opening their pages, saving, deleting
//! with an Undo and sending to terminals.

mod deploy;
mod forwards;
mod keys;
mod logins;
mod logs;
mod snippets;
pub(crate) mod ssh_seam;

use super::pages::Page;
use super::State;

pub use deploy::*;
pub use forwards::*;
pub use keys::*;
pub use snippets::*;

/// "devsrv01", "devsrv01 and stor01", "devsrv01, stor01 and fw01", "a, b, c and 2 more".
pub fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, c, rest @ ..] => format!("{a}, {b}, {c} and {} more", rest.len()),
    }
}

impl State {
    /// Whether closing `page` would lose typed changes.
    pub(super) fn library_page_dirty(&self, page: Page) -> bool {
        let ui = &self.library;
        match page {
            Page::KeyEditor => ui.keys.editor.is_dirty(),
            Page::KeyDetail(_) => ui.keys.detail.is_dirty(),
            Page::LoginEditor(_) => ui.keys.login.is_dirty(),
            Page::SnippetEditor => ui.snippets.editor.is_dirty(),
            Page::ForwardEditor => ui.forwards.editor.is_dirty(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
