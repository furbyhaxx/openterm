//! Touch and pointer gestures on the terminal: taps raise the keyboard or open a link's choice,
//! a double tap types Tab, a double click selects a word and a triple click a line, a long
//! press selects a word, a finger drag scrolls (or wheels, or arrows, for programs that
//! asked) and carries on after it lifts, handles and mouse drags extend a selection, and a
//! pinch changes the font size.

use hobel::{Drag, GesturePhase, Haptic, MagnifyEvent, Phase, PointerEvent, Tx, WheelEvent};
use openterm_term::{encode_key_bytes, encode_mouse_sgr, ExtraKey, KeyModState};
use uuid::Uuid;

use super::input::send_input;
use super::metrics::{font_size_of, Metrics, MAX_FONT_SIZE, MIN_FONT_SIZE};
use super::motion;
use super::selection;
use super::view_state::{EdgeScroll, Gesture, HoverLink, LinkMenu, Pinch};
use crate::state::{State, TerminalSession};

const LEFT_BUTTON: u8 = 0;
const MOTION_FLAG: u8 = 32;
const WHEEL_UP: u8 = 64;
const WHEEL_DOWN: u8 = 65;
const MAX_STEPS_PER_EVENT: u32 = 8;
/// Points a second a lifted finger must be moving at to carry the scroll on.
const FLING_MIN_SPEED: f32 = 140.0;

fn session(s: &mut State, id: Uuid) -> Option<&mut TerminalSession> {
    s.sessions.iter_mut().find(|x| x.id == id)
}

pub fn grid_key(id: Uuid) -> String {
    format!("term-grid/{id}")
}

/// Whether Ctrl (Cmd on macOS) is held, which opens a link a pointer clicks.
fn link_key_held(tx: &Tx) -> bool {
    let mods = tx.mods();
    mods.ctrl || mods.cmd
}

/// A tap: closes a link choice or ends a selection, else on touch opens the choice of a link
/// that was tapped or raises the keyboard; clicks for programs that read the mouse; Ctrl+click
/// opens a link.
pub fn tap(s: &mut State, id: Uuid, m: Metrics, tx: &mut Tx) {
    let touch = tx.touch_tap();
    let point = tx.press_point();
    let link_key = link_key_held(tx);
    let Some(sess) = session(s, id) else { return };
    sess.view.fling = None;
    let (cols, rows) = (sess.term.cols(), sess.term.rows());
    let cell = point.map(|p| m.cell_at(p.x, p.y, cols, rows));
    let link = cell.and_then(|(col, row)| sess.term.link_at(sess.term.viewport_abs_line(row), col));
    if !touch && link_key {
        if let Some(link) = link {
            s.open_link_target(&link.url, tx);
        }
        tx.focus(grid_key(id), false);
        return;
    }
    if sess.view.link_menu.take().is_some() {
        tx.focus(grid_key(id), false);
        return;
    }
    let selecting = sess.view.selection.take().is_some();
    if touch
        && !selecting
        && !sess.term.mouse_reporting()
        && let (Some(link), Some(cell)) = (link, cell)
    {
        sess.view.link_menu = Some(LinkMenu { url: link.url, text: link.text, cell });
        tx.haptic(Haptic::Selection);
        tx.focus(grid_key(id), false);
        return;
    }
    if touch
        && sess.term.mouse_reporting()
        && let Some((col, row)) = cell
    {
        sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON, col, row, true));
        sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON, col, row, false));
    }
    if touch && !selecting && !s.soft_keyboard {
        s.set_soft_keyboard(true);
    }
    tx.focus(grid_key(id), false);
}

/// A double tap types Tab on touch; a double click on a pointer selects a word instead (see
/// [`drag`]).
pub fn double_tap(s: &mut State, id: Uuid, touch_ui: bool, tx: &mut Tx) {
    if !touch_ui || !s.vault.settings.double_tap_tab {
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
    sess.view.link_menu = None;
    tx.haptic(Haptic::Selection);
    refresh_clipboard_hint(tx);
}

/// Asks whether the clipboard holds text, so the selection card offers Paste only then.
pub fn refresh_clipboard_hint(tx: &mut Tx) {
    tx.clipboard_formats(|s: &mut State, formats, _tx| {
        let has_text = formats.iter().any(|f| f.starts_with("text/") || f == "UTF8_STRING" || f == "STRING");
        for sess in &mut s.sessions {
            sess.view.clipboard_text = has_text;
        }
    });
}

/// A finger or mouse button held on the terminal while it moves.
pub fn drag(s: &mut State, id: Uuid, m: Metrics, touch_ui: bool, d: &mut Drag, tx: &mut Tx) {
    let link_key = link_key_held(tx);
    let clock = tx.clock();
    let Some(sess) = session(s, id) else { return };
    let cell = m.cell_at(d.x, d.y, sess.term.cols(), sess.term.rows());
    let touch = touch_ui || d.touch.is_some();
    match d.phase {
        Phase::Down => {
            sess.view.fling = None;
            sess.view.edge_scroll = None;
            sess.view.link_menu = None;
            sess.view.gesture = if let Some(head) = touch.then(|| selection::grabbed_handle(sess, m, d.x, d.y)).flatten() {
                Some(Gesture::Handle { head })
            } else if touch {
                sess.view.drag_trail = Default::default();
                sess.view.drag_trail.push(clock, 0.0);
                Some(Gesture::Scroll { applied: 0 })
            } else if link_key && sess.term.link_at(sess.term.viewport_abs_line(cell.1), cell.0).is_some() {
                None
            } else if sess.term.mouse_reporting() {
                sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON, cell.0, cell.1, true));
                Some(Gesture::Report { cell })
            } else if d.clicks >= 2 {
                let lines = d.clicks >= 3;
                let origin = if lines { selection::line_span(&sess.term, cell) } else { selection::word_span(&sess.term, cell) };
                sess.view.selection = Some(super::view_state::Selection { anchor: origin.0, head: origin.1 });
                refresh_clipboard_hint(tx);
                Some(Gesture::SelectBy { lines, origin })
            } else {
                selection::start(sess, cell);
                Some(Gesture::Select)
            };
        }
        Phase::Move => match sess.view.gesture {
            Some(Gesture::Scroll { applied }) => {
                let total = (d.dy / m.cell_h) as i32;
                sess.view.gesture = Some(Gesture::Scroll { applied: total });
                sess.view.drag_trail.push(clock, d.dy);
                scroll_lines(sess, total - applied, cell);
            }
            Some(Gesture::Handle { head }) => {
                selection::move_end(sess, head, cell);
                follow_edge(sess, m, d, cell, clock, tx);
            }
            Some(Gesture::Select) => {
                selection::move_end(sess, true, cell);
                follow_edge(sess, m, d, cell, clock, tx);
            }
            Some(Gesture::SelectBy { lines, origin }) => {
                selection::extend_by(sess, lines, origin, cell);
                follow_edge(sess, m, d, cell, clock, tx);
            }
            Some(Gesture::Report { cell: last }) if last != cell => {
                if sess.term.mouse_drag_reporting() {
                    sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON | MOTION_FLAG, cell.0, cell.1, true));
                }
                sess.view.gesture = Some(Gesture::Report { cell });
            }
            _ => {}
        },
        Phase::Up => {
            sess.view.edge_scroll = None;
            match sess.view.gesture.take() {
                Some(Gesture::Report { .. }) => {
                    sess.send_bytes(encode_mouse_sgr(LEFT_BUTTON, cell.0, cell.1, false));
                }
                Some(Gesture::Select) if sess.view.selection.is_some_and(|sel| sel.anchor == sel.head) => {
                    sess.view.selection = None;
                }
                Some(Gesture::Select | Gesture::Handle { .. } | Gesture::SelectBy { .. }) => refresh_clipboard_hint(tx),
                Some(Gesture::Scroll { .. }) if !d.cancelled() => start_fling(sess, clock, tx),
                _ => {}
            }
        }
    }
}

/// Starts scrolling on by itself when a selection drag sits at the top or bottom edge.
fn follow_edge(sess: &mut TerminalSession, m: Metrics, d: &Drag, cell: (u16, u16), clock: f64, tx: &mut Tx) {
    let rate = selection::edge_rate(d.y, d.h, m);
    if rate == 0.0 {
        sess.view.edge_scroll = None;
        return;
    }
    let (carry, at) = sess.view.edge_scroll.map_or((0.0, clock), |e| (e.carry, e.at));
    sess.view.edge_scroll = Some(EdgeScroll { rate, carry, at, col: cell.0 });
    tx.wake_at(clock);
}

/// Lets go of a scroll drag: a finger that was still moving carries the scrollback on.
fn start_fling(sess: &mut TerminalSession, clock: f64, tx: &mut Tx) {
    let speed = sess.view.drag_trail.speed(clock);
    sess.view.drag_trail = Default::default();
    if speed.abs() >= FLING_MIN_SPEED && motion::scrolls_scrollback(&sess.term) {
        sess.view.fling = Some(super::view_state::Fling { speed, carry: 0.0, at: clock });
        tx.wake_at(clock);
    }
}

/// The pointer moved over the terminal: the link under it is underlined, and clickable while
/// Ctrl is held.
pub fn hover(s: &mut State, id: Uuid, m: Metrics, ev: PointerEvent, tx: &mut Tx) {
    let link_key = link_key_held(tx);
    let Some(sess) = session(s, id) else { return };
    let cell = m.cell_at(ev.x, ev.y, sess.term.cols(), sess.term.rows());
    let allowed = ev.touch.is_none() && !ev.pressing && (!sess.term.mouse_reporting() || link_key);
    let link = if allowed { sess.term.link_at(sess.term.viewport_abs_line(cell.1), cell.0) } else { None };
    let next = link.map(|span| HoverLink { span, cell });
    if sess.view.hover == next && sess.view.link_key == link_key {
        tx.live_only();
        return;
    }
    sess.view.hover = next;
    sess.view.link_key = link_key;
}

/// The pointer left the terminal.
pub fn hover_leave(s: &mut State, id: Uuid, tx: &mut Tx) {
    match session(s, id) {
        Some(sess) if sess.view.hover.is_some() => sess.view.hover = None,
        _ => tx.live_only(),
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
    sess.view.fling = None;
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
        sess.view.link_menu = None;
        sess.term.scroll_display(lines);
    }
}

/// Jumps from reading the scrollback back to the live end of the output.
pub fn jump_to_live(s: &mut State, id: Uuid) {
    if let Some(sess) = session(s, id) {
        sess.view.fling = None;
        sess.term.scroll_to_bottom();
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

/// Pastes the clipboard's text into session `id` (after a confirmation when it needs one).
pub fn paste_clipboard(s: &mut State, id: Uuid, tx: &mut Tx) {
    if let Some(sess) = session(s, id) {
        sess.view.selection = None;
    }
    tx.read_clipboard(move |s: &mut State, data, _tx| {
        s.request_paste(id, data.text());
    });
}
