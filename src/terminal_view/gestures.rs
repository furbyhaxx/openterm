//! Touch and pointer gestures on the terminal: taps raise the keyboard, a double tap types Tab,
//! a long press selects a word, a finger drag scrolls (or wheels, or arrows, for programs that
//! asked), handles extend a selection, and a pinch changes the font size.

use hobel::{Drag, GesturePhase, Haptic, MagnifyEvent, Phase, PointerEvent, Tx, WheelEvent};
use openterm_term::{encode_key_bytes, encode_mouse_sgr, encode_paste, ExtraKey, KeyModState};
use uuid::Uuid;

use super::input::send_input;
use super::metrics::{font_size_of, Metrics, MAX_FONT_SIZE, MIN_FONT_SIZE};
use super::selection;
use super::view_state::{Gesture, Pinch};
use crate::state::{State, TerminalSession};

const LEFT_BUTTON: u8 = 0;
const MOTION_FLAG: u8 = 32;
const WHEEL_UP: u8 = 64;
const WHEEL_DOWN: u8 = 65;
const MAX_STEPS_PER_EVENT: u32 = 8;

fn session(s: &mut State, id: Uuid) -> Option<&mut TerminalSession> {
    s.sessions.iter_mut().find(|x| x.id == id)
}

pub fn grid_key(id: Uuid) -> String {
    format!("term-grid/{id}")
}

/// A tap: ends a selection, else raises the keyboard; clicks for programs that read the mouse.
pub fn tap(s: &mut State, id: Uuid, m: Metrics, tx: &mut Tx) {
    let touch = tx.touch_tap();
    let point = tx.press_point();
    let Some(sess) = session(s, id) else { return };
    let selecting = sess.view.selection.take().is_some();
    if touch
        && sess.term.mouse_reporting()
        && let Some(p) = point
    {
        let (col, row) = m.cell_at(p.x, p.y, sess.term.cols(), sess.term.rows());
        sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON, col, row, true));
        sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON, col, row, false));
    }
    if touch && !selecting && !s.soft_keyboard {
        s.set_soft_keyboard(true);
    }
    tx.focus(grid_key(id), false);
}

pub fn double_tap(s: &mut State, id: Uuid, tx: &mut Tx) {
    if !s.vault.settings.double_tap_tab {
        return;
    }
    if let Some(sess) = session(s, id) {
        let bytes = encode_key_bytes(ExtraKey::Tab, KeyModState::default(), sess.term.app_cursor());
        send_input(sess, bytes);
        tx.haptic(Haptic::Selection);
    }
}

/// A long press (or right click): selects the word under it.
pub fn long_press(s: &mut State, id: Uuid, m: Metrics, at: PointerEvent, tx: &mut Tx) {
    let Some(sess) = session(s, id) else { return };
    let (col, row) = m.cell_at(at.x, at.y, sess.term.cols(), sess.term.rows());
    selection::select_word(sess, col, row);
    tx.haptic(Haptic::Selection);
}

/// A finger or mouse button held on the terminal while it moves.
pub fn drag(s: &mut State, id: Uuid, m: Metrics, touch_ui: bool, d: &mut Drag, _tx: &mut Tx) {
    let Some(sess) = session(s, id) else { return };
    let cell = m.cell_at(d.x, d.y, sess.term.cols(), sess.term.rows());
    let touch = touch_ui || d.touch.is_some();
    match d.phase {
        Phase::Down => {
            sess.view.gesture = Some(if let Some(head) = touch.then(|| selection::grabbed_handle(sess, m, d.x, d.y)).flatten() {
                Gesture::Handle { head }
            } else if touch {
                Gesture::Scroll { applied: 0 }
            } else if sess.term.mouse_reporting() {
                sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON, cell.0, cell.1, true));
                Gesture::Report { cell }
            } else {
                selection::start(sess, cell);
                Gesture::Select
            });
        }
        Phase::Move => match sess.view.gesture {
            Some(Gesture::Scroll { applied }) => {
                let total = (d.dy / m.cell_h) as i32;
                sess.view.gesture = Some(Gesture::Scroll { applied: total });
                scroll_lines(sess, total - applied, cell);
            }
            Some(Gesture::Handle { head }) => selection::move_end(sess, head, cell),
            Some(Gesture::Select) => selection::move_end(sess, true, cell),
            Some(Gesture::Report { cell: last }) if last != cell => {
                if sess.term.mouse_drag_reporting() {
                    sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON | MOTION_FLAG, cell.0, cell.1, true));
                }
                sess.view.gesture = Some(Gesture::Report { cell });
            }
            _ => {}
        },
        Phase::Up => {
            match sess.view.gesture.take() {
                Some(Gesture::Report { .. }) => {
                    sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON, cell.0, cell.1, false));
                }
                Some(Gesture::Select) if sess.view.selection.is_some_and(|sel| sel.anchor == sel.head) => {
                    sess.view.selection = None;
                }
                _ => {}
            }
            sess.view.gesture = None;
        }
    }
}

/// A wheel or trackpad scroll over the terminal.
pub fn wheel(s: &mut State, id: Uuid, m: Metrics, ev: WheelEvent) -> bool {
    let Some(sess) = session(s, id) else { return false };
    sess.view.wheel_lines += ev.dy / m.cell_h;
    let lines = sess.view.wheel_lines.trunc();
    sess.view.wheel_lines -= lines;
    if lines == 0.0 {
        return ev.dy != 0.0;
    }
    let cell = m.cell_at(ev.x, ev.y, sess.term.cols(), sess.term.rows());
    scroll_lines(sess, lines as i32, cell);
    true
}

/// Scrolls `lines` toward older output (positive) or newer: the scrollback, or for a program
/// that reads the mouse its wheel, or for a full-screen program the arrow keys.
fn scroll_lines(sess: &mut TerminalSession, lines: i32, cell: (u16, u16)) {
    if lines == 0 {
        return;
    }
    let up = lines > 0;
    let steps = lines.unsigned_abs().min(MAX_STEPS_PER_EVENT);
    if sess.term.mouse_reporting() {
        let button = if up { WHEEL_UP } else { WHEEL_DOWN };
        for _ in 0..steps {
            sess.send_bytes(encode_mouse_sgr(button, cell.0, cell.1, true));
        }
    } else if sess.term.alt_screen() && sess.term.alternate_scroll() {
        let key = if up { ExtraKey::Up } else { ExtraKey::Down };
        let bytes = encode_key_bytes(key, KeyModState::default(), sess.term.app_cursor());
        for _ in 0..steps {
            sess.send_bytes(bytes.clone());
        }
    } else {
        sess.term.scroll_display(lines);
    }
}

/// A pinch (or Ctrl + wheel): zooms the session's font, one point per step.
pub fn pinch(s: &mut State, id: Uuid, ev: MagnifyEvent) -> bool {
    if !s.vault.settings.pinch_zoom {
        return false;
    }
    let Some(current) = s.sessions.iter().find(|x| x.id == id).map(|x| font_size_of(s, x)) else {
        return false;
    };
    let Some(sess) = session(s, id) else { return false };
    let mut pinch = sess.view.pinch.unwrap_or(Pinch { base: f32::from(current), scale: 1.0 });
    pinch.scale *= 1.0 + ev.delta;
    let next = (pinch.base * pinch.scale).round().clamp(f32::from(MIN_FONT_SIZE), f32::from(MAX_FONT_SIZE)) as u8;
    sess.view.pinch = (ev.phase != GesturePhase::Ended && !ev.wheel).then_some(pinch);
    if next != current {
        sess.font_size = Some(next);
        fit_to_view(sess, Metrics::new(next));
    }
    true
}

/// Resizes the terminal and its PTY to the grid that fits the view with `m`'s cells.
pub fn fit_to_view(sess: &mut TerminalSession, m: Metrics) {
    let (w, h) = sess.view.size;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let (cols, rows) = m.grid_size(w, h);
    sess.term.set_cell_px(m.cell_w, m.cell_h);
    if (cols, rows) != (sess.term.cols(), sess.term.rows()) {
        sess.send_resize(cols, rows);
    }
}

/// Types `text` as a paste.
pub fn paste_text(sess: &mut TerminalSession, text: &str) {
    if !text.is_empty() {
        let bytes = encode_paste(text, sess.term.bracketed_paste());
        send_input(sess, bytes);
    }
}

pub fn copy_selection(s: &mut State, id: Uuid, tx: &mut Tx) {
    let Some(sess) = session(s, id) else { return };
    if let Some(sel) = sess.view.selection.take() {
        let text = selection::selected_text(&sess.term, sel);
        if !text.is_empty() {
            tx.copy(text);
        }
        tx.haptic(Haptic::Selection);
    }
}

/// Whether `ev` is the platform's copy or paste chord for `letter`: Ctrl+Shift+letter, or
/// Cmd+letter on macOS. Plain Ctrl+C and Ctrl+V belong to the shell.
pub fn clipboard_chord(ev: &hobel::KeyEvent, letter: char) -> bool {
    !ev.mods.alt
        && ev.is_command(letter)
        && ((ev.mods.ctrl && ev.mods.shift && !ev.mods.logo) || (ev.mods.cmd && !ev.mods.ctrl))
}

pub fn paste_clipboard(s: &mut State, id: Uuid, tx: &mut Tx) {
    if let Some(sess) = session(s, id) {
        sess.view.selection = None;
    }
    tx.read_clipboard(move |s: &mut State, data, _tx| {
        if let Some(sess) = session(s, id) {
            paste_text(sess, data.text());
        }
    });
}
