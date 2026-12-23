//! Short notices at the edge of the window. They expire on their own; a failed action or an Undo
//! stays a little longer.

use std::rc::Rc;

use hobel::Tx;

use super::State;

const INFO_SECS: f64 = 3.5;
const SECRET_ON_CLIPBOARD: std::time::Duration = std::time::Duration::from_secs(30);
const ERROR_SECS: f64 = 8.0;
const UNDO_SECS: f64 = 7.0;
const MAX_NOTICES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Success,
    Error,
}

type Run = Rc<dyn Fn(&mut State, &mut Tx)>;

/// The one button a notice may carry.
#[derive(Clone)]
pub struct NoticeAction {
    pub label: String,
    run: Run,
}

pub struct Notice {
    pub id: u64,
    pub kind: NoticeKind,
    pub text: String,
    pub action: Option<NoticeAction>,
    secs: f64,
    /// Set by the first poll after the notice shows.
    expires_at: Option<f64>,
}

/// The notices on screen, oldest first.
#[derive(Default)]
pub struct Notices {
    items: Vec<Notice>,
    issued: u64,
}

impl Notices {
    pub fn items(&self) -> &[Notice] {
        &self.items
    }

    fn push(&mut self, kind: NoticeKind, text: String, secs: f64, action: Option<NoticeAction>) {
        self.items.retain(|n| n.text != text);
        self.issued += 1;
        self.items.push(Notice {
            id: self.issued,
            kind,
            text,
            action,
            secs,
            expires_at: None,
        });
        if self.items.len() > MAX_NOTICES {
            self.items.remove(0);
        }
    }

    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|n| n.id != id);
    }

    /// Starts new timers and drops notices whose time is up.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        for n in &mut self.items {
            n.expires_at.get_or_insert(now + n.secs);
        }
        let before = self.items.len();
        self.items.retain(|n| n.expires_at.is_none_or(|t| t > now));
        if let Some(next) = self.items.iter().filter_map(|n| n.expires_at).reduce(f64::min) {
            tx.wake_at(next);
        }
        self.items.len() != before
    }
}

impl State {
    /// Says that something happened.
    pub fn notify(&mut self, text: impl Into<String>) {
        self.notices
            .push(NoticeKind::Info, text.into(), INFO_SECS, None);
    }

    /// Says that something the user asked for is done.
    pub fn notify_success(&mut self, text: impl Into<String>) {
        self.notices
            .push(NoticeKind::Success, text.into(), INFO_SECS, None);
    }

    /// Says what failed and what to do about it.
    pub fn notify_error(&mut self, text: impl Into<String>) {
        self.notices
            .push(NoticeKind::Error, text.into(), ERROR_SECS, None);
    }

    /// Copies `text` and says `done`, such as "Public key copied".
    pub fn copy_text(&mut self, text: impl Into<String>, done: impl Into<String>, tx: &mut Tx) {
        tx.copy(text);
        self.notify_success(done);
    }

    /// Copies a password or private key. With the setting on, it stays out of clipboard histories
    /// and leaves the clipboard by itself.
    pub fn copy_secret(&mut self, text: impl Into<String>, what: &str, tx: &mut Tx) {
        if self.vault.settings.sensitive_clipboard {
            tx.copy_secret(text, SECRET_ON_CLIPBOARD);
            let secs = SECRET_ON_CLIPBOARD.as_secs();
            self.notify_success(format!("{what} copied. It is cleared in {secs} seconds."));
        } else {
            self.copy_text(text, format!("{what} copied."), tx);
        }
    }

    /// A notice with a button, such as "Host deleted" with Undo.
    pub fn notify_action(
        &mut self,
        text: impl Into<String>,
        label: impl Into<String>,
        run: impl Fn(&mut State, &mut Tx) + 'static,
    ) {
        let action = NoticeAction {
            label: label.into(),
            run: Rc::new(run),
        };
        self.notices
            .push(NoticeKind::Info, text.into(), UNDO_SECS, Some(action));
    }

    /// Runs the button of notice `id` once and takes the notice away.
    pub fn run_notice_action(&mut self, id: u64, tx: &mut Tx) {
        let run = self
            .notices
            .items
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| n.action.as_ref())
            .map(|a| Rc::clone(&a.run));
        self.notices.dismiss(id);
        if let Some(run) = run {
            run(self, tx);
        }
    }
}
