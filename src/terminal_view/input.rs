//! Keyboard input into the active terminal: keys from a hardware or soft keyboard, and what
//! the input method composes (`App::on_ime`).

use hobel::{Ime, Key, KeyEvent, Tx};
use openterm_term::{encode_key_bytes, ExtraKey, KeyModState};
use uuid::Uuid;

use super::{gestures, motion};
use crate::state::{State, TerminalSession};

const BACKSPACE: u8 = 0x7f;
const ENTER: u8 = b'\r';

/// Types `bytes` into the session: the screen follows the cursor again and a selection ends.
/// Nothing happens while the session is not connected.
pub fn send_input(sess: &mut TerminalSession, bytes: Vec<u8>) {
    if !sess.send_bytes(bytes) {
        return;
    }
    if sess.term.display_offset() > 0 {
        sess.term.scroll_to_bottom();
    }
    sess.view.selection = None;
}

/// Window-wide keymap hook: while a terminal shows, keys belong to it, also after a click on one
/// of the buttons around it. Text fields and whatever covers the terminal keep theirs.
pub fn on_key_capture(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let covered = s.overlay.is_open()
        || s.page().is_some()
        || s.host_key_prompt.is_some()
        || s.password_prompt.is_some()
        || s.library.snippets.prompt.is_some();
    if covered || tx.text_focused() {
        return false;
    }
    let Some(sess) = s.active_session_ref() else {
        return false;
    };
    let id = sess.id;
    if cfg!(target_os = "android") && ev.key == Key::Escape && !s.soft_keyboard {
        // Android's Back arrives as Escape too. Only a full-screen program, such as vim, has more
        // use for the Escape of a real keyboard than the user has for Back.
        let for_program = sess.view.hardware_keyboard.get() && sess.term.alt_screen();
        if !for_program {
            return false;
        }
    }
    if gestures::clipboard_chord(ev, 'c') {
        gestures::copy_selection(s, id, tx);
        return true;
    }
    if gestures::clipboard_chord(ev, 'v') {
        gestures::paste_clipboard(s, id, tx);
        return true;
    }
    handle_key_event(s, id, ev, tx)
}

/// Sends one key event to session `sess_id`; false when the key means nothing to a terminal.
pub fn handle_key_event(s: &mut State, sess_id: Uuid, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let handled = encode_key(s, sess_id, ev);
    if handled {
        motion::note_activity(s, sess_id, tx);
    }
    handled
}

fn encode_key(s: &mut State, sess_id: Uuid, ev: &KeyEvent) -> bool {
    let Some(target) = s.sessions.iter_mut().find(|x| x.id == sess_id) else {
        return false;
    };
    let mut mods = target.mods;
    mods.ctrl |= ev.mods.ctrl;
    mods.alt |= ev.mods.alt;
    mods.shift |= ev.mods.shift;
    let app_cursor = target.term.app_cursor();

    let extra = match &ev.key {
        Key::Escape => ExtraKey::Esc,
        Key::Tab => ExtraKey::Tab,
        Key::Up => ExtraKey::Up,
        Key::Down => ExtraKey::Down,
        Key::Left => ExtraKey::Left,
        Key::Right => ExtraKey::Right,
        Key::Home => ExtraKey::Home,
        Key::End => ExtraKey::End,
        Key::PageUp => ExtraKey::PageUp,
        Key::PageDown => ExtraKey::PageDown,
        Key::Delete => ExtraKey::Delete,
        Key::Function(n) => ExtraKey::F(*n),
        Key::Backspace => return typed(target, vec![BACKSPACE]),
        Key::Enter => return typed(target, vec![ENTER]),
        Key::Text(text) => {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) => ExtraKey::Char(ch),
                _ => return typed(target, text.as_bytes().to_vec()),
            }
        }
        _ => return false,
    };
    let bytes = encode_key_bytes(extra, mods, app_cursor);
    !bytes.is_empty() && typed(target, bytes)
}

fn typed(sess: &mut TerminalSession, bytes: Vec<u8>) -> bool {
    send_input(sess, bytes);
    sess.mods.consume_oneshot();
    true
}

/// Window-wide input method hook: what Android's keyboard types arrives here as compositions
/// and commits. Latin text goes into the shell as it is composed, so the shell echoes it and
/// key-bar keys keep their order; other scripts show as an underlined preedit at the cursor
/// until they are committed.
pub fn on_ime(s: &mut State, ime: &Ime, tx: &mut Tx) -> bool {
    match ime {
        Ime::Disabled => {
            if let Some(sess) = s.active_session_mut() {
                sess.view.ime_sent.clear();
                sess.view.preedit.clear();
            }
            s.set_soft_keyboard(false);
            true
        }
        Ime::Preedit(text, ..) => {
            let handled = s.active_session_mut().is_some_and(|sess| {
                preedit(sess, text);
                true
            });
            note_active(s, handled, tx);
            handled
        }
        Ime::Commit(text) => {
            let handled = s.active_session_mut().is_some_and(|sess| {
                commit(sess, text);
                true
            });
            note_active(s, handled, tx);
            handled
        }
        Ime::Enabled | Ime::Select(_) => false,
    }
}

fn note_active(s: &mut State, handled: bool, tx: &mut Tx) {
    if handled && let Some(id) = s.active_session {
        motion::note_activity(s, id, tx);
    }
}

fn preedit(sess: &mut TerminalSession, text: &str) {
    let sent = std::mem::take(&mut sess.view.ime_sent);
    if text.is_ascii() {
        sess.view.preedit.clear();
        type_edit(sess, &sent, text);
        sess.view.ime_sent = text.to_owned();
    } else {
        type_edit(sess, &sent, "");
        sess.view.preedit = text.to_owned();
    }
}

fn commit(sess: &mut TerminalSession, text: &str) {
    let sent = std::mem::take(&mut sess.view.ime_sent);
    sess.view.preedit.clear();
    type_edit(sess, &sent, text);
}

fn type_edit(sess: &mut TerminalSession, from: &str, to: &str) {
    let (bytes, used_mods) = edit_bytes(from, to, sess.mods, sess.term.app_cursor());
    send_input(sess, bytes);
    if used_mods {
        sess.mods.consume_oneshot();
    }
}

/// The bytes that turn what the shell already got (`from`) into `to`: backspaces over what
/// changed, then the new tail. A lone new character takes the key bar's Ctrl and Alt; the flag
/// says whether it did.
pub fn edit_bytes(from: &str, to: &str, mods: KeyModState, app_cursor: bool) -> (Vec<u8>, bool) {
    let common = from.chars().zip(to.chars()).take_while(|(a, b)| a == b).count();
    let erase = from.chars().count() - common;
    let tail: String = to.chars().skip(common).collect();
    let mut out = vec![BACKSPACE; erase];
    let mut tail_chars = tail.chars();
    if let (Some(ch), None) = (tail_chars.next(), tail_chars.next())
        && erase == 0
        && (mods.ctrl_active() || mods.alt_active() || mods.shift_active())
    {
        out.extend(encode_key_bytes(ExtraKey::Char(ch), mods, app_cursor));
        return (out, true);
    }
    out.extend(tail.replace('\n', "\r").into_bytes());
    (out, false)
}
