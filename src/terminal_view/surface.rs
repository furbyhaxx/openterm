//! The terminal canvas: the grid element with its cursor, input method caret, preedit,
//! selection, zoom readout and inline images, and the gestures wired onto it.

use hobel::{el, grid, row, text, Cx, Direction, El, ImePurpose, KeyEvent, SurfaceFit, Tx};
use openterm_core::find_theme;
use openterm_term::terminal::{CursorShapeKind, CursorSnapshot};
use uuid::Uuid;

use super::metrics::{font_size_of, Metrics};
use super::rows::{build_rows, Paint};
use super::{gestures, input, selection};
use crate::state::{State, TerminalSession};
use crate::theme::{hex, hexa, palette, Palette};
use crate::views::ui::{border_bottom, ts};

const CURSOR_ALPHA: f32 = 0.55;
const UNDERLINE_CURSOR: f32 = 2.5;
const BEAM_CURSOR: f32 = 2.0;
const ZOOM_READOUT_FONT: f32 = 15.0;

pub fn build_terminal_surface(sess: &TerminalSession, state: &State, cx: &Cx<State>) -> El {
    let theme_id = sess.theme_id.as_deref().unwrap_or(&state.vault.settings.terminal_theme_id);
    let theme = find_theme(theme_id);
    let (bg, fg) = (hex(theme.background), hex(theme.foreground));
    let metrics = Metrics::new(font_size_of(state, sess));
    let (cell_w, cell_h) = (metrics.cell_w, metrics.cell_h);
    let (cols, rows) = (sess.term.cols(), sess.term.rows());
    let sess_id = sess.id;
    let keyboard = state.soft_keyboard && state.active_session == Some(sess_id);
    let keyboard_up = cx.keyboard_inset() > 0.0;
    let touch_ui = cx.touch_controls();
    let p = palette(state.vault.settings.appearance, cx.system_dark());

    let paint = Paint { theme, metrics };
    let grid_rows = build_rows(&sess.term, &paint, sess.view.selection, &mut sess.view.rows.borrow_mut());
    let cursor = sess.term.cursor();

    let mut term_grid = grid(cols, cell_w, cell_h, grid_rows)
        .key(gestures::grid_key(sess_id))
        .dir(Direction::Ltr)
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .fill(bg)
        .focusable(true)
        .label(format!("Terminal {}", sess.title))
        .on_key(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if gestures::clipboard_chord(ev, 'c') {
                gestures::copy_selection(s, sess_id, tx);
                return true;
            }
            if gestures::clipboard_chord(ev, 'v') {
                gestures::paste_clipboard(s, sess_id, tx);
                return true;
            }
            input::handle_key_event(s, sess_id, ev)
        })
        .on_paste(move |s: &mut State, pasted: &str, _tx: &mut Tx| {
            if let Some(sess) = s.sessions.iter_mut().find(|x| x.id == sess_id) {
                gestures::paste_text(sess, pasted);
            }
        })
        .on_press_tx(move |s: &mut State, tx: &mut Tx| gestures::tap(s, sess_id, metrics, tx))
        .on_double_press_tx(move |s: &mut State, tx: &mut Tx| gestures::double_tap(s, sess_id, tx))
        .on_secondary_press_local(move |s: &mut State, at, tx: &mut Tx| gestures::long_press(s, sess_id, metrics, at, tx))
        .on_wheel(move |s: &mut State, ev, _tx: &mut Tx| gestures::wheel(s, sess_id, metrics, ev))
        .on_drag(move |s: &mut State, drag, tx: &mut Tx| gestures::drag(s, sess_id, metrics, touch_ui, drag, tx))
        .on_magnify(move |s: &mut State, ev, _tx: &mut Tx| gestures::pinch(s, sess_id, ev));

    if cursor.visible
        && let Some(cursor_el) = cursor_element(sess_id, cursor, metrics, hex(theme.cursor))
    {
        term_grid = term_grid.grid_caret(cursor.col, cursor.row).child(cursor_el);
    }
    if keyboard {
        let at = (cursor.col.min(cols - 1), cursor.row.min(rows - 1));
        term_grid = term_grid.child(
            el().key(format!("term-ime/{sess_id}"))
                .absolute(f32::from(at.0) * cell_w, f32::from(at.1) * cell_h)
                .w(cell_w)
                .h(cell_h)
                .ime_cursor()
                .ime_purpose(ImePurpose::Terminal)
                .a11y_hidden(),
        );
        if !sess.view.preedit.is_empty() {
            term_grid = term_grid.child(preedit_element(sess, metrics, (at.0, at.1), bg, fg));
        }
    }

    let mut root = el()
        .key(format!("term-root/{sess_id}"))
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .fill(bg)
        .child(term_grid);

    for (pl, vis_row) in sess.term.visible_placements() {
        if let Some((_, px)) = sess.pixel_cache.get(&pl.image_id) {
            root = root.child(
                el().key(format!("term-img/{sess_id}/{}-{}", pl.image_id, pl.placement_id))
                    .absolute(pl.col as f32 * cell_w, vis_row as f32 * cell_h)
                    .w(f32::from(pl.cols.max(1)) * cell_w)
                    .h(f32::from(pl.rows.max(1)) * cell_h)
                    .pixels_fit(px, SurfaceFit::Fit)
                    .radius(4.0),
            );
        }
    }
    for overlay in selection::overlay(sess, metrics, &p, f32::from(cols) * cell_w) {
        root = root.child(overlay);
    }
    if sess.view.pinch.is_some() {
        root = root.child(zoom_readout(sess, &p, metrics.size));
    }

    if keyboard {
        root = root.child(keyboard_watch(sess_id, keyboard_up));
    }

    root.on_drawn_layout_tx(move |s: &mut State, rect, tx| {
        if !apply_layout(s, sess_id, metrics, rect) {
            tx.live_only();
        }
    })
}

fn cursor_element(sess_id: Uuid, cursor: CursorSnapshot, m: Metrics, color: hobel::Color) -> Option<El> {
    let (w, h, dy) = match cursor.shape {
        CursorShapeKind::Block => (m.cell_w, m.cell_h, 0.0),
        CursorShapeKind::Underline => (m.cell_w, UNDERLINE_CURSOR, m.cell_h - UNDERLINE_CURSOR),
        CursorShapeKind::Beam => (BEAM_CURSOR, m.cell_h, 0.0),
        CursorShapeKind::Hidden => return None,
    };
    Some(
        el().key(format!("term-cursor/{sess_id}"))
            .absolute(f32::from(cursor.col) * m.cell_w, f32::from(cursor.row) * m.cell_h + dy)
            .w(w)
            .h(h)
            .fill(color.alpha(CURSOR_ALPHA))
            .a11y_hidden(),
    )
}

/// The input method's composition (not Latin, so not typed yet) underlined at the cursor.
fn preedit_element(sess: &TerminalSession, m: Metrics, at: (u16, u16), bg: hobel::Color, fg: hobel::Color) -> El {
    border_bottom(
        row()
            .key(format!("term-preedit/{}", sess.id))
            .absolute(f32::from(at.0) * m.cell_w, f32::from(at.1) * m.cell_h)
            .h(m.cell_h)
            .fill(bg),
        1.0,
        fg,
    )
    .child(text(sess.view.preedit.clone()).font(m.font).color(fg))
}

/// The font size and grid a pinch lands on, centred at the top of the terminal.
fn zoom_readout(sess: &TerminalSession, p: &Palette, size: u8) -> El {
    let size = format!("{size} pt  ");
    row()
        .key(format!("term-zoom/{}", sess.id))
        .absolute(0.0, 16.0)
        .w_full()
        .justify_center()
        .child(
            row()
                .px(16.0)
                .py(10.0)
                .radius(12.0)
                .fill(hexa(0x000000, 0xD0))
                .border(1.0, p.border)
                .child(
                    text(format!("{size}{}×{}", sess.term.cols(), sess.term.rows()))
                        .font(ts(ZOOM_READOUT_FONT, 600.0))
                        .color(hex(0xF1F5F9)),
                ),
        )
}

/// A zero-size marker that mounts each time the keyboard's inset flips between zero and above.
/// Android sends the app nothing when the user closes the keyboard (Back, the hide arrow), so
/// the inset going back to zero after it was up is how the app learns it is gone.
fn keyboard_watch(sess_id: Uuid, keyboard_up: bool) -> El {
    el().key(format!("term-kb-watch/{sess_id}/{keyboard_up}"))
        .absolute(0.0, 0.0)
        .size(0.0, 0.0)
        .a11y_hidden()
        .on_mount(move |s: &mut State, _tx: &mut Tx| {
            if keyboard_up {
                s.soft_keyboard_seen = true;
            } else if s.soft_keyboard_seen {
                s.set_soft_keyboard(false);
            }
        })
}

/// Follows the grid's laid-out size: resizes the terminal and its PTY to the cells that fit.
/// Whether the view must run again.
fn apply_layout(s: &mut State, sess_id: Uuid, m: Metrics, rect: [f32; 4]) -> bool {
    let Some(sess) = s.sessions.iter_mut().find(|x| x.id == sess_id) else {
        return false;
    };
    sess.view.size = (rect[2], rect[3]);
    let (cols, rows) = m.grid_size(rect[2], rect[3]);
    sess.term.set_cell_px(m.cell_w, m.cell_h);
    let resized = (cols, rows) != (sess.term.cols(), sess.term.rows());
    if resized {
        sess.send_resize(cols, rows);
    }
    resized
}
