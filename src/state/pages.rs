//! Full-screen pages on top of the main tabs, and what Back does.

use hobel::Tx;
use uuid::Uuid;

use super::overlays::Confirm;
use super::{KeyboardAddonTab, MainTab, State, VaultSection};

/// A page that covers the current tab on phones and fills the content pane on wide windows.
/// Its fields live in the owning feature's state; the page only says what is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    HostEditor,
    GroupEditor,
    Discovery,
    KeyDetail(Uuid),
    KeyEditor,
    LoginEditor(Option<Uuid>),
    KnownHosts,
    SnippetEditor,
    ForwardEditor,
    LogDetail(Uuid),
    FilePreview,
    Transfers,
    Settings(SettingsPage),
    ImportWizard,
}

/// A section of the settings, or a page that opens from one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsPage {
    #[default]
    Appearance,
    Terminal,
    Keyboard,
    Security,
    Sync,
    Backup,
    About,
    TerminalThemes,
    KeyBar,
    ExportBackup,
    ImportBackup,
}

impl State {
    pub fn open_page(&mut self, page: Page) {
        if self.pages.last() != Some(&page) {
            self.pages.push(page);
        }
    }

    pub fn close_page(&mut self) {
        self.pages.pop();
    }

    pub fn page(&self) -> Option<Page> {
        self.pages.last().copied()
    }

    /// Shows a main tab from its first screen.
    pub fn go_to_tab(&mut self, tab: MainTab) {
        self.main_tab = tab;
        self.pages.clear();
        self.active_session = None;
    }

    /// Shows a section of the Vaults tab from its first screen.
    pub fn go_to_section(&mut self, section: VaultSection) {
        self.go_to_tab(MainTab::Vault);
        self.vault_section = section;
    }

    /// Whether `page` holds typed changes that are not saved.
    fn page_dirty(&self, page: Page) -> bool {
        match page {
            Page::HostEditor | Page::GroupEditor => self.hosts_page_dirty(page),
            Page::KeyEditor
            | Page::KeyDetail(_)
            | Page::LoginEditor(_)
            | Page::SnippetEditor
            | Page::ForwardEditor => self.library_page_dirty(page),
            Page::FilePreview => self.preview_dirty(),
            _ => false,
        }
    }

    fn ask_discard(&mut self, then: impl Fn(&mut State, &mut Tx) + 'static) {
        self.ask_confirm(
            Confirm::new("Discard changes?", "What you typed here is not saved yet.", "Discard", then).danger(),
        );
    }

    /// Runs `go`, which leaves the open pages for somewhere else. Typed changes on one of them
    /// are only given up after the user says so.
    pub fn leaving(&mut self, tx: &mut Tx, go: impl Fn(&mut State, &mut Tx) + 'static) {
        if self.pages.iter().any(|&page| self.page_dirty(page)) {
            self.ask_discard(move |s, tx| {
                s.pages.clear();
                go(s, tx);
            });
        } else {
            go(self, tx);
        }
    }

    /// Closes `page`, asking first when that would lose typed changes.
    fn leave_page(&mut self, page: Page) {
        if page == Page::ImportWizard {
            self.wizard_back();
            return;
        }
        if self.page_dirty(page) {
            self.ask_discard(|s, _| s.close_page());
        } else {
            self.close_page();
        }
    }

    /// Whether Back has somewhere to go inside the app.
    pub fn can_go_back(&self) -> bool {
        self.overlay.is_open()
            || !self.pages.is_empty()
            || self.active_session.is_some()
            || self.main_tab != MainTab::Vault
            || self.vault_section != VaultSection::Hosts
    }

    /// One step back: the innermost open thing closes first.
    pub fn go_back(&mut self, tx: &mut Tx) {
        if self.overlay.is_open() {
            self.close_overlay();
        } else if let Some(page) = self.page() {
            self.leave_page(page);
        } else if let Some(sess) = self.active_session_mut() {
            if sess.search_open {
                let id = sess.id;
                self.terminal_search_close(id, tx);
            } else if sess.addon != KeyboardAddonTab::None {
                sess.addon = KeyboardAddonTab::None;
            } else {
                self.set_soft_keyboard(false);
                self.active_session = None;
            }
        } else if self.main_tab != MainTab::Vault {
            if self.main_tab != MainTab::Sftp || !self.files_back() {
                self.main_tab = MainTab::Vault;
            }
        } else {
            self.vault_section = VaultSection::Hosts;
        }
    }
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod tests;
