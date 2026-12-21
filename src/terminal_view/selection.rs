//! Text selection on the terminal: word select, handles, and the Copy / Paste popup.

use hobel::{el, row, text, El, Tx};
use openterm_term::OpenTerm;

use super::gestures::{copy_selection, paste_clipboard};
use super::metrics::Metrics;
use super::view_state::Selection;
use crate::state::{State, TerminalSession};
use crate::theme::Palette;
use crate::views::ui::ts;

const HANDLE_SIZE: f32 = 18.0;
const HANDLE_REACH: f32 = 30.0;
const MENU_HEIGHT: f32 = 48.0;
const MENU_BUTTON_WIDTH: f32 = 84.0;
const MENU_GAP: f32 = 8.0;
const MENU_FONT: f32 = 14.0;

/// Row of the oldest scrollback line is `0`: the row `vis_row` of the screen is at.
fn top_row(term: &OpenTerm, vis_row: u16) -> i32 {
    term.viewport_abs_line(vis_row) + term.history_size() as i32
}

/// The screen row a selection row is at; outside `0..rows` when scrolled out of view.
fn screen_row(term: &OpenTerm, top: i32) -> i32 {
    top - term.history_size() as i32 + term.display_offset() as i32
}

pub fn start(sess: &mut TerminalSession, cell: (u16, u16)) {
    let row = top_row(&sess.term, cell.1);
    sess.view.selection = Some(Selection { anchor: (row, cell.0), head: (row, cell.0) });
}

pub fn select_word(sess: &mut TerminalSession, col: u16, row: u16) {
    let (first, last) = sess.term.word_bounds(sess.term.viewport_abs_line(row), col);
    let top = top_row(&sess.term, row);
    sess.view.selection = Some(Selection { anchor: (top, first), head: (top, last) });
}

/// Moves the head (or the anchor) of the selection to `cell`.
pub fn move_end(sess: &mut TerminalSession, head: bool, cell: (u16, u16)) {
    let end = (top_row(&sess.term, cell.1), cell.0);
    if let Some(sel) = &mut sess.view.selection {
        if head {
            sel.head = end;
        } else {
            sel.anchor = end;
        }
    }
}

pub fn selected_text(term: &OpenTerm, sel: Selection) -> String {
    let history = term.history_size() as i32;
    let ((r0, c0), (r1, c1)) = sel.ordered();
    term.selection_text((r0 - history, c0), (r1 - history, c1))
}

/// Where the two handles hang, in the grid's points: below the left edge of the first selected
/// cell and below the right edge of the last. `None` for an end scrolled out of view.
fn handle_points(term: &OpenTerm, sel: Selection, m: Metrics) -> [Option<(f32, f32)>; 2] {
    let ((r0, c0), (r1, c1)) = sel.ordered();
    let rows = i32::from(term.rows());
    let at = |top: i32, col: u16, past: bool| {
        let row = screen_row(term, top);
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

/// Handles and the popup of the session's selection; empty without one.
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
    let width = MENU_BUTTON_WIDTH * 2.0 + 1.0;
    let anchor = match (start, end) {
        (Some((sx, sy)), Some((ex, _))) if sx < ex => Some(((sx + ex) / 2.0, sy - m.cell_h)),
        (Some((sx, sy)), _) => Some((sx, sy - m.cell_h)),
        (None, Some((ex, ey))) => Some((ex, ey - m.cell_h)),
        (None, None) => None,
    };
    let (cx, top) = anchor.unwrap_or((grid_w / 2.0, m.cell_h));
    let y = if top - MENU_HEIGHT - MENU_GAP >= 0.0 { top - MENU_HEIGHT - MENU_GAP } else { top + m.cell_h + HANDLE_SIZE + MENU_GAP };
    let x = (cx - width / 2.0).clamp(MENU_GAP, (grid_w - width - MENU_GAP).max(MENU_GAP));
    out.push(
        row()
            .key(format!("term-sel-menu/{id}"))
            .absolute(x, y)
            .w(width)
            .h(MENU_HEIGHT)
            .radius(12.0)
            .clip_soft(0.0)
            .fill(p.surface_elevated)
            .border(1.0, p.border)
            .child(menu_button(format!("term-copy/{id}"), "Copy", p, move |s: &mut State, tx: &mut Tx| copy_selection(s, id, tx)))
            .child(el().w(1.0).h_full().fill(p.border))
            .child(menu_button(format!("term-paste/{id}"), "Paste", p, move |s: &mut State, tx: &mut Tx| paste_clipboard(s, id, tx))),
    );
    out
}

fn menu_button(key: String, label: &'static str, p: &Palette, on_press: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .w(MENU_BUTTON_WIDTH)
        .h_full()
        .items_center()
        .justify_center()
        .on_press_tx(on_press)
        .label(label)
        .child(text(label).font(ts(MENU_FONT, 600.0)).color(p.text))
}
