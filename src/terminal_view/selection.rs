//! Text selection on the terminal: word, line and select-all, handles, edge scrolling, and the
//! card with Select all, Copy and Paste.

use hobel::{el, El, Tx};
use openterm_term::OpenTerm;

use super::gestures::{copy_selection, paste_clipboard};
use super::metrics::Metrics;
use super::popup;
use super::view_state::{Selection, TextPos};
use crate::state::{State, TerminalSession};
use crate::theme::Palette;

const HANDLE_SIZE: f32 = 18.0;
const HANDLE_REACH: f32 = 30.0;
const BUTTON_WIDTH: f32 = 84.0;
/// Rows from the top or bottom edge where a selection drag starts scrolling.
const EDGE_ROWS: f32 = 0.5;
/// Lines a second a selection drag scrolls at the edge, and how much faster it gets per row
/// the pointer is beyond it.
const EDGE_BASE_RATE: f32 = 6.0;
const EDGE_RATE_PER_ROW: f32 = 14.0;
const EDGE_MAX_RATE: f32 = 70.0;

/// The text position of the cell at screen `cell`.
pub fn pos_at(term: &OpenTerm, cell: (u16, u16)) -> TextPos {
    (term.line_serial(term.viewport_abs_line(cell.1)), cell.0)
}

/// The screen row a text line is at; outside `0..rows` when scrolled out of view.
fn screen_row(term: &OpenTerm, line: i64) -> i64 {
    i64::from(term.line_from_serial(line)) + term.display_offset() as i64
}

pub fn start(sess: &mut TerminalSession, cell: (u16, u16)) {
    let at = pos_at(&sess.term, cell);
    sess.view.selection = Some(Selection { anchor: at, head: at });
}

/// The ends of the word under screen cell `cell`.
pub fn word_span(term: &OpenTerm, cell: (u16, u16)) -> (TextPos, TextPos) {
    let line = term.viewport_abs_line(cell.1);
    let (first, last) = term.word_bounds(line, cell.0);
    let serial = term.line_serial(line);
    ((serial, first), (serial, last))
}

/// The ends of the logical line (its wrapped rows included) under screen cell `cell`.
pub fn line_span(term: &OpenTerm, cell: (u16, u16)) -> (TextPos, TextPos) {
    let (a, b) = term.logical_line_span(term.viewport_abs_line(cell.1));
    ((term.line_serial(a.0), a.1), (term.line_serial(b.0), b.1))
}

pub fn select_word(sess: &mut TerminalSession, col: u16, row: u16) {
    let (anchor, head) = word_span(&sess.term, (col, row));
    sess.view.selection = Some(Selection { anchor, head });
}

/// Selects the whole line (a wrapped one in full) under screen `cell`, and returns it.
pub fn select_line(sess: &mut TerminalSession, cell: (u16, u16)) -> (TextPos, TextPos) {
    let span = line_span(&sess.term, cell);
    sess.view.selection = Some(Selection { anchor: span.0, head: span.1 });
    span
}

/// Selects everything, scrollback included.
pub fn select_all(sess: &mut TerminalSession) {
    let (a, b) = sess.term.text_extent();
    sess.view.selection = Some(Selection {
        anchor: (sess.term.line_serial(a.0), a.1),
        head: (sess.term.line_serial(b.0), b.1),
    });
}

/// Moves the head (or the anchor) of the selection to `cell`.
pub fn move_end(sess: &mut TerminalSession, head: bool, cell: (u16, u16)) {
    let end = pos_at(&sess.term, cell);
    if let Some(sel) = &mut sess.view.selection {
        if head {
            sel.head = end;
        } else {
            sel.anchor = end;
        }
    }
}

/// Grows the selection to the word (or line) under `cell` and the `origin` one it began with.
pub fn extend_by(sess: &mut TerminalSession, lines: bool, origin: (TextPos, TextPos), cell: (u16, u16)) {
    let under = if lines { line_span(&sess.term, cell) } else { word_span(&sess.term, cell) };
    let (a, b) = if under.0 < origin.0 { (under.0, origin.1) } else { (origin.0, under.1.max(origin.1)) };
    sess.view.selection = Some(Selection { anchor: a, head: b });
}

/// The text of the selection, without trailing blank lines.
pub fn selected_text(term: &OpenTerm, sel: Selection) -> String {
    let ((r0, c0), (r1, c1)) = sel.ordered();
    let text = term.selection_text((term.line_from_serial(r0), c0), (term.line_from_serial(r1), c1));
    text.trim_end_matches(['\n', ' ']).to_owned()
}

/// Lines a second the view scrolls at when a selection drag is at `y` in a grid `height` tall:
/// positive toward older output, negative toward newer, zero away from the edges.
pub fn edge_rate(y: f32, height: f32, m: Metrics) -> f32 {
    let margin = m.cell_h * EDGE_ROWS;
    let rows_beyond = |d: f32| (d / m.cell_h).max(0.0);
    if y < margin {
        (EDGE_BASE_RATE + EDGE_RATE_PER_ROW * rows_beyond(margin - y)).min(EDGE_MAX_RATE)
    } else if y > height - margin {
        -(EDGE_BASE_RATE + EDGE_RATE_PER_ROW * rows_beyond(y - (height - margin))).min(EDGE_MAX_RATE)
    } else {
        0.0
    }
}

/// Where the two handles hang, in the grid's points: below the left edge of the first selected
/// cell and below the right edge of the last. `None` for an end scrolled out of view.
fn handle_points(term: &OpenTerm, sel: Selection, m: Metrics) -> [Option<(f32, f32)>; 2] {
    let ((r0, c0), (r1, c1)) = sel.ordered();
    let rows = i64::from(term.rows());
    let at = |line: i64, col: u16, past: bool| {
        let row = screen_row(term, line);
        (0..rows).contains(&row).then(|| ((f32::from(col) + f32::from(u8::from(past))) * m.cell_w, (row + 1) as f32 * m.cell_h))
    };
    [at(r0, c0, false), at(r1, c1, true)]
}

/// The selection field a finger at (`x`, `y`) grabs a handle of: `Some(true)` the head.
pub fn grabbed_handle(sess: &TerminalSession, m: Metrics, x: f32, y: f32) -> Option<bool> {
    let sel = sess.view.selection?;
    let anchor_first = sel.anchor <= sel.head;
    let reach = |p: Option<(f32, f32)>| {
        let (hx, hy) = p?;
        let d = ((x - hx).powi(2) + (y - hy - HANDLE_SIZE / 2.0).powi(2)).sqrt();
        (d <= HANDLE_REACH).then_some(d)
    };
    let [start, end] = handle_points(&sess.term, sel, m);
    match (reach(start), reach(end)) {
        (Some(a), Some(b)) if b < a => Some(anchor_first),
        (Some(_), _) => Some(!anchor_first),
        (None, Some(_)) => Some(anchor_first),
        (None, None) => None,
    }
}

/// Handles and the card of the session's selection; empty without one.
pub fn overlay(sess: &TerminalSession, m: Metrics, p: &Palette, grid_w: f32) -> Vec<El> {
    let Some(sel) = sess.view.selection else { return Vec::new() };
    let id = sess.id;
    let [start, end] = handle_points(&sess.term, sel, m);
    let mut out = Vec::new();
    for (name, point) in [("start", start), ("end", end)] {
        if let Some((x, y)) = point {
            out.push(
                el().key(format!("term-handle/{name}/{id}"))
                    .absolute(x - HANDLE_SIZE / 2.0, y + 1.0)
                    .w(HANDLE_SIZE)
                    .h(HANDLE_SIZE)
                    .radius(HANDLE_SIZE / 2.0)
                    .fill(p.term_accent)
                    .a11y_hidden(),
            );
        }
    }
    if sess.view.gesture.is_some() {
        return out;
    }
    let has_text = !selected_text(&sess.term, sel).trim().is_empty();
    let mut items = vec![popup::button(format!("term-select-all/{id}"), "Select all", p, move |s: &mut State, _tx: &mut Tx| {
        if let Some(sess) = s.sessions.iter_mut().find(|x| x.id == id) {
            select_all(sess);
        }
    })];
    if has_text {
        items.push(popup::button(format!("term-copy/{id}"), "Copy", p, move |s: &mut State, tx: &mut Tx| copy_selection(s, id, tx)));
    }
    if sess.view.clipboard_text {
        items.push(popup::button(format!("term-paste/{id}"), "Paste", p, move |s: &mut State, tx: &mut Tx| paste_clipboard(s, id, tx)));
    }
    let width = BUTTON_WIDTH * items.len() as f32 + (items.len() - 1) as f32;
    let size = (width, popup::BUTTON_HEIGHT);
    let (x, top, bottom) = match (start, end) {
        (Some((sx, sy)), Some((ex, _))) if sx < ex => ((sx + ex) / 2.0, sy - m.cell_h, sy + HANDLE_SIZE),
        (Some((sx, sy)), _) => (sx, sy - m.cell_h, sy + HANDLE_SIZE),
        (None, Some((ex, ey))) => (ex, ey - m.cell_h, ey + HANDLE_SIZE),
        (None, None) => (grid_w / 2.0, m.cell_h, m.cell_h * 2.0),
    };
    let at = popup::place(x, top, bottom, size, (grid_w, f32::from(sess.term.rows()) * m.cell_h));
    out.push(popup::card(format!("term-sel-menu/{id}"), at, width, p).child(popup::buttons(items, p)));
    out
}
