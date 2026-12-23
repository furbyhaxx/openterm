//! The terminal canvas: the grid element with its cursor, input method caret, preedit,
//! selection, link choice, inline images and bell flash, the pill that leads back to live
//! output, and the gestures wired onto it.

use hobel::{col, el, grid, row, text, Cursor, Cx, Direction, El, ImePurpose, KeyEvent, Spring, SurfaceFit, Tx};
use hobel_icons as icons;
use openterm_core::{find_theme, BellMode};
use openterm_term::terminal::CursorShapeKind;
use uuid::Uuid;

use super::metrics::{font_size_of, Metrics};
use super::rows::{build_rows, Paint};
use super::view_state::LinkMenu;
use super::{gestures, input, motion, popup, selection};
use crate::state::{ConnectionStatus, State, TerminalSession};
use crate::theme::{hex, palette, Palette};
use crate::views::ui::{border_bottom, icon_el, mono, ts, TOUCH};

const CURSOR_ALPHA: f32 = 0.55;
const UNDERLINE_CURSOR: f32 = 2.5;
const BEAM_CURSOR: f32 = 2.0;
const ZOOM_READOUT_FONT: f32 = 15.0;
/// Space between the window edge and the first column and row of text.
const TEXT_PAD_X: f32 = 8.0;
const TEXT_PAD_Y: f32 = 4.0;
/// The bell's flash at its strongest, as a share of the text colour laid over the screen.
const BELL_FLASH_ALPHA: f32 = 0.16;
const PILL_GAP: f32 = 12.0;
const LINK_CARD_WIDTH: f32 = 320.0;
const LINK_LINE_H: f32 = 18.0;
const LINK_HEADER_PAD: f32 = 12.0;

pub fn build_terminal_surface(sess: &TerminalSession, state: &State, cx: &Cx<State>) -> El {
    let settings = &state.vault.settings;
    let theme_id = sess.theme_id.as_deref().unwrap_or(&settings.terminal_theme_id);
    let theme = find_theme(theme_id);
    let (bg, fg) = (hex(theme.background), hex(theme.foreground));
    let metrics = Metrics::new(font_size_of(state, sess));
    let (cell_w, cell_h) = (metrics.cell_w, metrics.cell_h);
    let (cols, rows) = (sess.term.cols(), sess.term.rows());
    let sess_id = sess.id;
    let keyboard = state.soft_keyboard && state.active_session == Some(sess_id);
    let keyboard_up = cx.keyboard_inset() > 0.0;
    let touch_ui = cx.touch_controls();
    let p = palette(settings.appearance, cx.system_dark());

    let paint = Paint { theme, metrics };
    let link = sess.view.hover.as_ref().filter(|_| sess.view.link_key).map(|h| &h.span);
    let grid_rows = build_rows(&sess.term, &paint, sess.view.selection, link, &mut sess.view.rows.borrow_mut());
    let cursor = sess.term.cursor();
    let shape = if cursor.program_set { cursor.shape } else { motion::default_shape(settings.cursor_style) };
    let pointer = if link.is_some() {
        Cursor::Pointer
    } else if touch_ui {
        Cursor::Default
    } else {
        Cursor::Text
    };

    let mut term_grid = grid(cols, cell_w, cell_h, grid_rows)
        .key(gestures::grid_key(sess_id))
        .dir(Direction::Ltr)
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .fill(bg)
        .cursor(pointer)
        .focusable(true)
        .no_focus_ring()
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
            input::handle_key_event(s, sess_id, ev, tx)
        })
        .on_paste(move |s: &mut State, pasted: &str, _tx: &mut Tx| {
            s.request_paste(sess_id, pasted);
        })
        .on_press_tx(move |s: &mut State, tx: &mut Tx| gestures::tap(s, sess_id, metrics, tx))
        .on_double_press_tx(move |s: &mut State, tx: &mut Tx| gestures::double_tap(s, sess_id, touch_ui, tx))
        .on_secondary_press_local(move |s: &mut State, at, tx: &mut Tx| gestures::long_press(s, sess_id, metrics, at, tx))
        .on_pointer_move_local(move |s: &mut State, ev, tx: &mut Tx| gestures::hover(s, sess_id, metrics, ev, tx))
        .on_hover_change(move |s: &mut State, inside, tx: &mut Tx| {
            if inside {
                tx.live_only();
            } else {
                gestures::hover_leave(s, sess_id, tx);
            }
        })
        .on_wheel(move |s: &mut State, ev, _tx: &mut Tx| gestures::wheel(s, sess_id, metrics, ev))
        .on_drag(move |s: &mut State, drag, tx: &mut Tx| gestures::drag(s, sess_id, metrics, touch_ui, drag, tx))
        .on_magnify(move |s: &mut State, ev, _tx: &mut Tx| gestures::pinch(s, sess_id, ev))
        .on_drawn_layout_tx(move |s: &mut State, rect, tx| {
            if !apply_layout(s, sess_id, metrics, rect) {
                tx.live_only();
            }
        })
        .on_mount(move |_s: &mut State, tx: &mut Tx| tx.focus_when_shown(gestures::grid_key(sess_id), false));

    if cursor.visible
        && let Some(cursor_el) = cursor_element(sess, shape, metrics, hex(theme.cursor))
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
    for (pl, vis_row) in sess.term.visible_placements() {
        if let Some((_, px)) = sess.pixel_cache.get(&pl.image_id) {
            term_grid = term_grid.child(
                el().key(format!("term-img/{sess_id}/{}-{}", pl.image_id, pl.placement_id))
                    .absolute(pl.col as f32 * cell_w, vis_row as f32 * cell_h)
                    .w(f32::from(pl.cols.max(1)) * cell_w)
                    .h(f32::from(pl.rows.max(1)) * cell_h)
                    .pixels_fit(px, SurfaceFit::Fit)
                    .radius(4.0),
            );
        }
    }
    let grid_w = f32::from(cols) * cell_w;
    for overlay in selection::overlay(sess, metrics, &p, grid_w) {
        term_grid = term_grid.child(overlay);
    }
    if let Some(menu) = &sess.view.link_menu {
        term_grid = term_grid.child(link_card(sess_id, menu, metrics, &p, (grid_w, f32::from(rows) * cell_h)));
    }

    let mut root = el()
        .key(format!("term-root/{sess_id}"))
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .fill(bg)
        .child(
            el().w_full()
                .h_full()
                .min_w(0.0)
                .min_h(0.0)
                .pl(TEXT_PAD_X)
                .pt(TEXT_PAD_Y)
                .child(term_grid),
        );

    if settings.bell_mode == BellMode::Visual {
        root = root.child(
            el().key(format!("term-bell/{sess_id}"))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .fill(fg.alpha(BELL_FLASH_ALPHA))
                .live_opacity(sess.view.bell.smooth(Spring::smooth(0.22, 0.0)))
                .a11y_hidden(),
        );
    }
    if let Some(pill) = reading_pill(sess, &p, touch_ui) {
        root = root.child(pill);
    }
    if sess.view.pinch.is_some() {
        root = root.child(zoom_readout(sess, &p, metrics.size));
    }
    if keyboard {
        root = root.child(keyboard_watch(sess_id, keyboard_up));
    }
    root
}

fn cursor_element(sess: &TerminalSession, shape: CursorShapeKind, m: Metrics, color: hobel::Color) -> Option<El> {
    let cursor = sess.term.cursor();
    let (w, h, dy) = match shape {
        CursorShapeKind::Block => (m.cell_w, m.cell_h, 0.0),
        CursorShapeKind::Underline => (m.cell_w, UNDERLINE_CURSOR, m.cell_h - UNDERLINE_CURSOR),
        CursorShapeKind::Beam => (BEAM_CURSOR, m.cell_h, 0.0),
        CursorShapeKind::Hidden => return None,
    };
    let at = el()
        .key(format!("term-cursor/{}", sess.id))
        .absolute(f32::from(cursor.col) * m.cell_w, f32::from(cursor.row) * m.cell_h + dy)
        .w(w)
        .h(h)
        .live_opacity(sess.view.blink.live())
        .a11y_hidden();
    let inactive = !sess.view.window_focused || sess.status != ConnectionStatus::Connected;
    Some(if shape == CursorShapeKind::Block && inactive {
        at.border(1.0, color)
    } else {
        at.fill(color.alpha(CURSOR_ALPHA))
    })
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

/// What a tap on a link offers: where it leads, Open and Copy.
fn link_card(sess_id: Uuid, menu: &LinkMenu, m: Metrics, p: &Palette, bounds: (f32, f32)) -> El {
    let width = (bounds.0 - 2.0 * popup::GAP).clamp(160.0, LINK_CARD_WIDTH);
    let differs = menu.text.trim() != menu.url;
    let lines = 1 + usize::from(differs);
    let size = (width, popup::BUTTON_HEIGHT + 2.0 * LINK_HEADER_PAD + LINK_LINE_H * lines as f32 + 1.0);
    let (cell_col, cell_row) = menu.cell;
    let x = (f32::from(cell_col) + 0.5) * m.cell_w;
    let top = f32::from(cell_row) * m.cell_h;
    let at = popup::place(x, top, top + m.cell_h, size, bounds);

    let mut header = col().w_full().px(LINK_HEADER_PAD).py(LINK_HEADER_PAD).gap(0.0);
    if differs {
        header = header.child(text(menu.text.clone()).font(ts(13.0, 600.0)).color(p.text).truncate());
    }
    header = header.child(text(menu.url.clone()).font(mono(12.0, 400.0)).color(p.text_muted).truncate());
    let buttons = popup::buttons(
        vec![
            popup::button(format!("term-link-open/{sess_id}"), "Open", p, move |s: &mut State, tx: &mut Tx| s.open_link(sess_id, tx)),
            popup::button(format!("term-link-copy/{sess_id}"), "Copy", p, move |s: &mut State, tx: &mut Tx| s.copy_link(sess_id, tx)),
        ],
        p,
    );
    popup::card(format!("term-link-menu/{sess_id}"), at, width, p)
        .child(header)
        .child(el().w_full().h(1.0).fill(p.border))
        .child(buttons)
}

/// The pill that leads back from reading the scrollback to the live end, saying how much
/// output came while the screen stood still.
fn reading_pill(sess: &TerminalSession, p: &Palette, touch: bool) -> Option<El> {
    if sess.term.display_offset() == 0 {
        return None;
    }
    let id = sess.id;
    let label = match sess.term.new_lines_below() {
        0 => "Back to live".to_owned(),
        1 => "1 new line".to_owned(),
        n => format!("{n} new lines"),
    };
    let pill = row()
        .key(format!("term-pill/{id}"))
        .h(if touch { TOUCH } else { 32.0 })
        .px(16.0)
        .gap(8.0)
        .items_center()
        .radius(TOUCH / 2.0)
        .fill(p.surface_elevated)
        .border(1.0, p.border)
        .press_fill(p.surface_pressed)
        .on_press(move |s: &mut State| gestures::jump_to_live(s, id))
        .label(label.clone())
        .child(icon_el(&icons::ARROW_DOWN, 16.0, p.accent))
        .child(text(label).font(ts(13.0, 600.0)).color(p.text));
    let dock = col()
        .key(format!("term-pill-dock/{id}"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .justify_end()
        .pb(PILL_GAP);
    Some(if touch { dock.items_start().pl(PILL_GAP) } else { dock.items_center() }.child(pill))
}

/// The font size and grid a pinch lands on, centred at the top of the terminal.
fn zoom_readout(sess: &TerminalSession, p: &Palette, size: u8) -> El {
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
                .fill(p.surface_elevated)
                .border(1.0, p.border)
                .child(
                    text(format!("{size} pt  {}×{}", sess.term.cols(), sess.term.rows()))
                        .font(ts(ZOOM_READOUT_FONT, 600.0))
                        .color(p.text),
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
