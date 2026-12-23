//! Sample terminals for `--scene`: every state a session can be in besides "connected and idle".
//! Each starts from the `terminal` scene and changes the front session.

use openterm_term::OpenTerm;

use super::demo::SCENES;
use super::types::{ConnectionStatus, KeyboardAddonTab, TerminalSession};
use super::State;
use crate::terminal_view::LinkMenu;

const LINK: &str = "https://docs.rs/alacritty_terminal";

fn front(s: &mut State) -> &mut TerminalSession {
    let (_, terminal) = SCENES.iter().find(|(name, _)| *name == "terminal").expect("the terminal scene");
    terminal(s);
    s.sessions.first_mut().expect("the terminal scene has a session")
}

fn blank(sess: &mut TerminalSession) {
    sess.term = OpenTerm::new(sess.term.cols(), sess.term.rows(), 2000);
    sess.zellij = Default::default();
}

/// A session that has not connected yet.
pub fn connecting(s: &mut State) {
    let sess = front(s);
    blank(sess);
    sess.status = ConnectionStatus::Connecting;
    sess.status_text = "Opening the connection to 10.0.55.50:22".into();
}

/// A connection that could not be made.
pub fn failed(s: &mut State) {
    let sess = front(s);
    blank(sess);
    sess.status = ConnectionStatus::Error;
    sess.status_text = "10.0.55.50:22 refused the connection. Is SSH running on that port?".into();
}

/// A session whose shell ended; its output stays to be read.
pub fn closed(s: &mut State) {
    let sess = front(s);
    sess.zellij = Default::default();
    sess.term.feed(b"\x1b[1;32m>\x1b[0m exit\r\nlogout\r\n");
    sess.status = ConnectionStatus::Closed;
    sess.status_text = "The shell ended normally.".into();
}

/// The output search with a few matches.
pub fn search(s: &mut State) {
    let sess = front(s);
    sess.search_open = true;
    sess.term.feed(b"\x1b[1;32m>\x1b[0m cargo test\r\n   Compiling openterm v0.2.0\r\n\x1b[32m    Finished\x1b[0m test\r\n");
    sess.term.search_set("cargo");
    s.edits.term_search = hobel::TextEdit::new("cargo");
}

/// Reading old output while new lines arrive below.
pub fn newlines(s: &mut State) {
    let sess = front(s);
    for i in 1..=60 {
        sess.term.feed(format!("build step {i} of 60 finished\r\n").as_bytes());
    }
    sess.term.scroll_display(12);
    for i in 1..=7 {
        sess.term.feed(format!("\x1b[33mwarning:\x1b[0m unused import number {i}\r\n").as_bytes());
    }
}

/// A link under the finger, with its choice of what to do.
pub fn link(s: &mut State) {
    let sess = front(s);
    sess.term.feed(format!("See {LINK} for the API\r\n\x1b[1;32m>\x1b[0m ").as_bytes());
    let row = sess.term.cursor().row.saturating_sub(1);
    sess.view.link_menu = Some(LinkMenu {
        url: LINK.into(),
        text: LINK.into(),
        cell: (12, row),
    });
}

/// The tools panel on its Zellij tab.
pub fn zellij(s: &mut State) {
    front(s).addon = KeyboardAddonTab::Zellij;
}

/// The tools panel on its keys tab.
pub fn tools(s: &mut State) {
    front(s).addon = KeyboardAddonTab::Keys;
}
