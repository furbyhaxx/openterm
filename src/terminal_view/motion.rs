//! Everything on the terminal that moves by itself on the app's timer: a flung scroll, a
//! selection drag held at an edge, the cursor blink. Each asks for a wake only while it runs,
//! so an idle terminal draws nothing.

use hobel::Tx;
use openterm_core::CursorStyle;
use openterm_term::{CursorShapeKind, OpenTerm};
use uuid::Uuid;

use super::metrics::{font_size_of, Metrics};
use super::selection;
use super::view_state::{Applied, Gesture, PtySize};
use crate::state::{ConnectionStatus, State, TerminalSession};

/// How fast a flung scroll slows down: its speed falls by this share every second.
const FLING_FRICTION: f32 = 2.6;
/// A flung scroll slower than this many points a second stops.
const FLING_STOP_SPEED: f32 = 24.0;
/// A step never covers more time than this, so a stalled frame does not jump the scrollback.
const MAX_STEP_SECS: f64 = 0.05;
/// A size that stays this long is the one the program hears of; the soft keyboard passes many on
/// its way up.
const PTY_SIZE_SETTLES_SECS: f64 = 0.1;

/// Whether a finger's scroll moves the scrollback, rather than being sent to the program as
/// wheel steps or arrow keys.
pub fn scrolls_scrollback(term: &OpenTerm) -> bool {
    !term.mouse_reporting() && !(term.alt_screen() && term.alternate_scroll())
}

/// The cursor shape of the user's default style.
pub fn default_shape(style: CursorStyle) -> CursorShapeKind {
    match style {
        CursorStyle::Block => CursorShapeKind::Block,
        CursorStyle::Bar => CursorShapeKind::Beam,
        CursorStyle::Underline => CursorShapeKind::Underline,
    }
}

/// Whether the cursor of `sess` should blink right now: its style asks for it, the program is
/// not hiding it, the window has focus and the session is connected and in front.
pub fn blinking(s: &State, sess: &TerminalSession) -> bool {
    let cursor = sess.term.cursor();
    let wants = if cursor.program_set { cursor.blinking } else { s.vault.settings.cursor_blink };
    wants
        && cursor.visible
        && sess.view.window_focused
        && sess.status == ConnectionStatus::Connected
        && s.active_session == Some(sess.id)
}

/// Input or output just happened on session `id`: its cursor shows solid and blinks again
/// from there.
pub fn note_activity(s: &mut State, id: Uuid, tx: &mut Tx) {
    let wants = s.sessions.iter().find(|x| x.id == id).is_some_and(|sess| blinking(s, sess));
    if let Some(sess) = s.sessions.iter_mut().find(|x| x.id == id) {
        let due = sess.view.blink.restart(tx.clock());
        if wants {
            tx.wake_at(due);
        }
    }
}

/// The window gained or lost keyboard focus: a cursor blinks only in a focused window.
pub fn on_focus(s: &mut State, focused: bool, tx: &mut Tx) {
    for sess in &mut s.sessions {
        sess.view.window_focused = focused;
    }
    if let Some(id) = s.active_session {
        note_activity(s, id, tx);
    }
}

/// Modifier keys changed: Ctrl (Cmd on macOS) makes a link under the pointer clickable.
pub fn on_modifiers(s: &mut State, mods: hobel::Mods, tx: &mut Tx) {
    let held = mods.ctrl || mods.cmd;
    let mut changed = false;
    for sess in &mut s.sessions {
        if sess.view.link_key != held {
            sess.view.link_key = held;
            changed |= sess.view.hover.is_some();
        }
    }
    if !changed {
        tx.live_only();
    }
}

/// The app's timer hook for the terminal: advances flings, edge scrolls and cursor blinks.
/// Returns whether the view must run again.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let wanted = Applied {
        scrollback: s.vault.settings.scrollback_lines,
        image_mib: s.vault.settings.image_cache_max_mib,
    };
    for i in 0..s.sessions.len() {
        let blink = blinking(s, &s.sessions[i]);
        let size = font_size_of(s, &s.sessions[i]);
        let sess = &mut s.sessions[i];
        if sess.view.applied != Some(wanted) {
            sess.view.applied = Some(wanted);
            sess.term.set_scrollback_limit(wanted.scrollback as usize);
            sess.term.images.set_max_bytes(usize::from(wanted.image_mib) << 20);
            changed = true;
        }
        let m = Metrics::new(size);
        changed |= step_fling(sess, m, clock, tx);
        changed |= step_edge_scroll(sess, clock, tx);
        step_pty_size(sess, clock, tx);
        if let Some(due) = sess.view.blink.step(clock, blink) {
            tx.wake_at(due);
        }
    }
    changed
}

fn step_pty_size(sess: &mut TerminalSession, clock: f64, tx: &mut Tx) {
    let due = match sess.view.pty_size {
        PtySize::Told => return,
        PtySize::Changed => clock + PTY_SIZE_SETTLES_SECS,
        PtySize::Due(due) => due,
    };
    if clock >= due {
        sess.send_size();
    } else {
        sess.view.pty_size = PtySize::Due(due);
        tx.wake_at(due);
    }
}

fn step_fling(sess: &mut TerminalSession, m: Metrics, clock: f64, tx: &mut Tx) -> bool {
    let Some(mut fling) = sess.view.fling else { return false };
    if clock < fling.at {
        tx.wake_at(fling.at);
        return false;
    }
    let dt = (clock - fling.at).min(MAX_STEP_SECS) as f32;
    fling.at = clock;
    fling.speed *= (-FLING_FRICTION * dt).exp();
    fling.carry += fling.speed * dt;
    let lines = (fling.carry / m.cell_h).trunc();
    fling.carry -= lines * m.cell_h;
    let before = sess.term.display_offset();
    if lines != 0.0 {
        sess.term.scroll_display(lines as i32);
        sess.view.link_menu = None;
    }
    let after = sess.term.display_offset();
    let at_end = (fling.speed > 0.0 && after == sess.term.history_size()) || (fling.speed < 0.0 && after == 0);
    if fling.speed.abs() < FLING_STOP_SPEED || at_end || !scrolls_scrollback(&sess.term) {
        sess.view.fling = None;
    } else {
        sess.view.fling = Some(fling);
        tx.wake_at(clock);
    }
    before != after
}

fn step_edge_scroll(sess: &mut TerminalSession, clock: f64, tx: &mut Tx) -> bool {
    let Some(mut edge) = sess.view.edge_scroll else { return false };
    let Some(gesture) = sess.view.gesture else {
        sess.view.edge_scroll = None;
        return false;
    };
    if clock < edge.at {
        tx.wake_at(edge.at);
        return false;
    }
    let dt = (clock - edge.at).min(MAX_STEP_SECS) as f32;
    edge.at = clock;
    edge.carry += edge.rate * dt;
    let lines = edge.carry.trunc();
    edge.carry -= lines;
    let (before, selected) = (sess.term.display_offset(), sess.view.selection);
    if lines != 0.0 {
        sess.term.scroll_display(lines as i32);
    }
    let row = if edge.rate > 0.0 { 0 } else { sess.term.rows() - 1 };
    let cell = (edge.col, row);
    match gesture {
        Gesture::Handle { head } => selection::move_end(sess, head, cell),
        Gesture::Select => selection::move_end(sess, true, cell),
        Gesture::SelectBy { lines, origin } => selection::extend_by(sess, lines, origin, cell),
        _ => {}
    }
    sess.view.edge_scroll = Some(edge);
    tx.wake_at(clock);
    before != sess.term.display_offset() || selected != sess.view.selection
}
