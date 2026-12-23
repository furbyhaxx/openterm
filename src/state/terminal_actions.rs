//! What happens to a terminal session outside the canvas: the pump that carries connection
//! events to the UI thread without letting them pile up, terminal output and its side effects
//! (title, bell, clipboard), the paste guard, links and the search of the scrollback.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use hobel::{AppHandle, Haptic, Tx};
use openterm_core::{BellMode, Osc52Policy};
use openterm_ssh::SshEvent;
use openterm_term::{encode_paste, openable_scheme, TermEvent};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::ssh_actions::sync_pixel_cache;
use super::overlays::Confirm;
use super::{State, TerminalSession};
use crate::terminal_view::{self, input::send_input};

/// Output bytes the pump holds for the UI thread; the oldest is dropped beyond this.
const MAX_QUEUED_BYTES: usize = 4 * 1024 * 1024;
/// Output bytes one UI callback feeds to the terminal before it lets the frame run.
const SLICE_BYTES: usize = 256 * 1024;
/// Output bytes merged into one queue entry.
const MERGE_BYTES: usize = 64 * 1024;
/// Longest paste, in characters, typed straight into a shell that did not ask for bracketed
/// paste; a longer one, or one with a line break, asks first.
pub const PASTE_DIRECT_CHARS: usize = 500;
/// Bells closer together than this make one.
const BELL_MIN_GAP: f64 = 0.15;
/// How long a visual bell holds at full strength before it fades.
const BELL_HOLD: Duration = Duration::from_millis(70);

enum Item {
    Event(SshEvent),
    Data(Vec<u8>),
    /// Output that was dropped here, in bytes.
    Lost(usize),
}

#[derive(Default)]
struct PumpQueue {
    items: VecDeque<Item>,
    data_bytes: usize,
    /// A UI callback is queued or running; it drains the queue.
    scheduled: bool,
}

impl PumpQueue {
    fn push(&mut self, event: SshEvent) {
        match event {
            SshEvent::Data(bytes) => {
                self.data_bytes += bytes.len();
                match self.items.back_mut() {
                    Some(Item::Data(last)) if last.len() < MERGE_BYTES => last.extend_from_slice(&bytes),
                    _ => self.items.push_back(Item::Data(bytes)),
                }
                self.evict();
            }
            other => self.items.push_back(Item::Event(other)),
        }
    }

    /// Drops the oldest output while more than [`MAX_QUEUED_BYTES`] wait, leaving a marker
    /// where it was. Events other than output are never dropped.
    fn evict(&mut self) {
        while self.data_bytes > MAX_QUEUED_BYTES {
            let Some(at) = self.items.iter().position(|i| matches!(i, Item::Data(_))) else { break };
            let Some(Item::Data(bytes)) = self.items.remove(at) else { break };
            self.data_bytes -= bytes.len();
            if let Some(Item::Lost(n)) = at.checked_sub(1).and_then(|p| self.items.get_mut(p)) {
                *n += bytes.len();
            } else {
                self.items.insert(at, Item::Lost(bytes.len()));
            }
        }
    }

    /// The next entries up to [`SLICE_BYTES`] of output, and whether more are left.
    fn take_slice(&mut self) -> (Vec<Item>, bool) {
        let mut budget = SLICE_BYTES;
        let mut out = Vec::new();
        while budget > 0 {
            match self.items.pop_front() {
                Some(Item::Data(mut bytes)) => {
                    if bytes.len() > budget {
                        let rest = bytes.split_off(budget);
                        self.items.push_front(Item::Data(rest));
                    }
                    budget -= bytes.len();
                    self.data_bytes -= bytes.len();
                    out.push(Item::Data(bytes));
                }
                Some(other) => out.push(other),
                None => break,
            }
        }
        let more = !self.items.is_empty();
        if !more {
            self.scheduled = false;
        }
        (out, more)
    }
}

/// Carries the events of a session's connection to the UI thread in order. Output that
/// arrives faster than the UI feeds it to the terminal waits in a queue of bounded size and
/// is fed in slices, one UI callback at a time; beyond the bound the oldest output is dropped
/// and the terminal says so. Ends when `events` closes.
pub(crate) fn spawn_event_pump(
    rt: &tokio::runtime::Runtime,
    handle: AppHandle<State>,
    session_id: Uuid,
    mut events: mpsc::Receiver<SshEvent>,
) {
    let queue = Arc::new(Mutex::new(PumpQueue::default()));
    rt.spawn(async move {
        while let Some(event) = events.recv().await {
            let schedule = {
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                q.push(event);
                !std::mem::replace(&mut q.scheduled, true)
            };
            if schedule {
                post_drain(&handle, &queue, session_id);
            }
        }
    });
}

fn post_drain(handle: &AppHandle<State>, queue: &Arc<Mutex<PumpQueue>>, session_id: Uuid) {
    let (h, q) = (handle.clone(), Arc::clone(queue));
    handle.update_if(move |state, tx| drain(state, &h, &q, session_id, tx));
}

fn drain(state: &mut State, handle: &AppHandle<State>, queue: &Arc<Mutex<PumpQueue>>, session_id: Uuid, tx: &mut Tx) -> bool {
    let (items, more) = queue.lock().unwrap_or_else(|e| e.into_inner()).take_slice();
    let mut changed = false;
    for item in items {
        changed |= match item {
            Item::Event(event) => state.handle_ssh_event(session_id, event, tx),
            Item::Data(bytes) => state.handle_ssh_event(session_id, SshEvent::Data(bytes), tx),
            Item::Lost(bytes) => state.note_output_lost(session_id, bytes),
        };
    }
    if more {
        post_drain(handle, queue, session_id);
    }
    changed
}

impl State {
    fn note_output_lost(&mut self, session_id: Uuid, bytes: usize) -> bool {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) else { return false };
        sess.term.mark_output_lost(bytes);
        true
    }

    /// Output of a session's shell: feeds the terminal and carries out what the terminal asks
    /// for besides drawing (title, bell, clipboard, replies to queries).
    pub(crate) fn handle_terminal_data(&mut self, session_id: Uuid, bytes: &[u8], tx: &mut Tx) -> bool {
        let (save_logs, bell, osc52) = {
            let settings = &self.vault.settings;
            (settings.save_session_logs, settings.bell_mode, settings.osc52_policy)
        };
        let clock = tx.clock();
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) else { return false };
        if save_logs && sess.log_buffer.len() < 256 * 1024 {
            sess.log_buffer.push_str(&String::from_utf8_lossy(bytes));
        }
        sess.term.feed(bytes);
        sess.watch_for_zellij_client(bytes);
        sync_pixel_cache(sess);
        let mut clipboard_write = None;
        let mut clipboard_query = false;
        for event in sess.term.drain_events() {
            match event {
                TermEvent::PtyWrite(reply) => {
                    sess.send_bytes(reply);
                }
                TermEvent::Title(title) if !title.is_empty() => sess.title = title,
                TermEvent::Bell => ring_bell(sess, bell, clock, tx),
                TermEvent::ClipboardWrite(b64) => clipboard_write = Some(b64),
                TermEvent::ClipboardQuery => clipboard_query = true,
                _ => {}
            }
        }
        if let Some(b64) = clipboard_write
            && osc52 != Osc52Policy::Disabled
            && let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(b64)
            && let Ok(text) = String::from_utf8(decoded)
        {
            tx.copy(&text);
        }
        if clipboard_query && osc52 == Osc52Policy::AllowBoth {
            tx.read_clipboard(move |s: &mut State, data, _tx| {
                let reply = format!("\x1b]52;c;{}\x1b\\", base64::engine::general_purpose::STANDARD.encode(data.text()));
                if let Some(sess) = s.sessions.iter_mut().find(|x| x.id == session_id) {
                    sess.send_bytes(reply.into_bytes());
                }
            });
        }
        terminal_view::note_activity(self, session_id, tx);
        true
    }

    /// Types `text` into session `session_id` as a paste. Short text, and anything for a shell
    /// that asked for bracketed paste, goes in at once; text with a line break or longer than
    /// [`PASTE_DIRECT_CHARS`] into a shell that did not asks first through a confirm overlay.
    /// A session that is not connected takes nothing.
    pub fn request_paste(&mut self, session_id: Uuid, text: &str) -> PasteOutcome {
        let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) else {
            return PasteOutcome::Dropped;
        };
        if text.is_empty() {
            return PasteOutcome::Dropped;
        }
        let needs_confirm = !sess.term.bracketed_paste()
            && (text.contains(['\n', '\r']) || text.chars().count() > PASTE_DIRECT_CHARS);
        if !needs_confirm {
            return if send_paste(sess, text) { PasteOutcome::Sent } else { PasteOutcome::Dropped };
        }
        if sess.status != super::ConnectionStatus::Connected {
            sess.view.note_dropped_input();
            return PasteOutcome::Dropped;
        }
        let lines = text.lines().count().max(1);
        let chars = text.chars().count();
        let preview = text
            .lines()
            .take(3)
            .map(|l| l.chars().take(72).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        let more = if lines > 3 { "\n…" } else { "" };
        let body = format!(
            "{lines} {} and {chars} characters. This shell does not take a paste as one block, so it runs each line as it arrives.\n\n{preview}{more}",
            if lines == 1 { "line" } else { "lines" },
        );
        let text = text.to_owned();
        self.ask_confirm(Confirm::new("Paste into the terminal?", body, "Paste", move |s, _| {
            s.paste_confirmed(session_id, &text);
        }));
        PasteOutcome::NeedsConfirm
    }

    fn paste_confirmed(&mut self, session_id: Uuid, text: &str) {
        let sent = self
            .sessions
            .iter_mut()
            .find(|s| s.id == session_id)
            .is_some_and(|sess| send_paste(sess, text));
        if !sent {
            self.notify_error("The session is not connected, so nothing was pasted.");
        }
    }

    /// Opens a link: `ssh://` and `sftp://` as a connection, web and mail links in the system's
    /// handler. Other links, which this app cannot hand to the system, are copied instead.
    pub fn open_link_target(&mut self, url: &str, tx: &mut Tx) {
        match openable_scheme(url) {
            Some("ssh" | "sftp") => self.handle_open_url(url, tx),
            Some("http" | "https" | "mailto") => {
                if let Err(e) = tx.open_url(url) {
                    self.notify_error(format!("Could not open the link: {e}"));
                }
            }
            Some(_) => {
                tx.copy(url.to_owned());
                self.notify("This device cannot open that kind of link. Copied it instead.");
            }
            None => {}
        }
    }

    /// Opens the link of the choice a tap raised in session `session_id`, and closes the choice.
    pub fn open_link(&mut self, session_id: Uuid, tx: &mut Tx) {
        if let Some(menu) = self.sessions.iter_mut().find(|s| s.id == session_id).and_then(|s| s.view.link_menu.take()) {
            self.open_link_target(&menu.url, tx);
        }
    }

    /// Copies the link of the choice a tap raised in session `session_id`, and closes the choice.
    pub fn copy_link(&mut self, session_id: Uuid, tx: &mut Tx) {
        if let Some(menu) = self.sessions.iter_mut().find(|s| s.id == session_id).and_then(|s| s.view.link_menu.take()) {
            tx.copy(menu.url);
            tx.haptic(Haptic::Selection);
        }
    }

    /// Closes the choice a tap on a link raised.
    pub fn close_link_menu(&mut self, session_id: Uuid) {
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) {
            sess.view.link_menu = None;
        }
    }

    /// The search field's text changed: searches the scrollback of session `session_id` for it.
    pub fn terminal_search_changed(&mut self, session_id: Uuid) {
        let query = self.edits.term_search.text.clone();
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) {
            sess.term.search_set(&query);
        }
    }

    /// Moves to the next (`forward`, toward newer output) or previous match.
    pub fn terminal_search_step(&mut self, session_id: Uuid, forward: bool) {
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) {
            if forward {
                sess.term.search_next();
            } else {
                sess.term.search_prev();
            }
        }
    }

    /// Closes the search bar of session `session_id`, clears its highlights and gives the
    /// keyboard back to the terminal.
    pub fn terminal_search_close(&mut self, session_id: Uuid, tx: &mut Tx) {
        if let Some(sess) = self.sessions.iter_mut().find(|s| s.id == session_id) {
            sess.search_open = false;
            sess.term.search_clear();
        }
        self.focus_terminal(session_id, tx);
    }
}

/// What became of a paste that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteOutcome {
    /// It was typed into the session.
    Sent,
    /// It waits for [`State::confirm_paste`] or [`State::cancel_paste`].
    NeedsConfirm,
    /// Nothing was typed: no text, no such session, or the session is not connected.
    Dropped,
}

fn send_paste(sess: &mut TerminalSession, text: &str) -> bool {
    let before = sess.view.dropped_input();
    send_input(sess, encode_paste(text, sess.term.bracketed_paste()));
    sess.view.dropped_input() == before
}

fn ring_bell(sess: &mut TerminalSession, mode: BellMode, clock: f64, tx: &mut Tx) {
    if clock - sess.view.last_bell < BELL_MIN_GAP {
        return;
    }
    sess.view.last_bell = clock;
    match mode {
        BellMode::Haptic => tx.haptic(Haptic::Selection),
        BellMode::Visual => {
            sess.view.bell.pulse(1.0, 0.0, BELL_HOLD);
        }
        BellMode::Silent => {}
    }
}
