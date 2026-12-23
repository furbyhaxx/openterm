//! What the Keychain, Snippets, Forwards and Logs screens keep while a page of theirs is open.

mod forwards;
mod keys;
mod logs;
mod snippets;

pub use forwards::*;
pub use keys::*;
pub use logs::*;
pub use snippets::*;

#[derive(Default)]
pub struct LibraryUi {
    pub keys: KeysUi,
    pub snippets: SnippetsUi,
    pub forwards: ForwardsUi,
    pub logs: LogsUi,
}
