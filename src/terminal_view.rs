use std::rc::Rc;

use hobel::{
    color::srgb_decode, el, grid, Color, Cx, Direction, El, GridRow, Key, KeyEvent, Span,
    SurfaceFit, TextStyle, Tx,
};
use openterm_core::{find_theme, TerminalTheme};
use openterm_term::terminal::{CellColor, CellStyleFlags, CursorShapeKind};
use openterm_term::{encode_key_bytes, encode_mouse_sgr, encode_paste, ExtraKey};

use crate::state::{State, TerminalSession};
use crate::theme::hex;

fn color_rgb(r: u8, g: u8, b: u8) -> Color {
    Color {
        r: srgb_decode(f32::from(r) / 255.0),
        g: srgb_decode(f32::from(g) / 255.0),
        b: srgb_decode(f32::from(b) / 255.0),
        a: 1.0,
    }
}

pub fn resolve_color(c: CellColor, theme: &TerminalTheme) -> Color {
    match c {
        CellColor::DefaultFg => hex(theme.foreground),
        CellColor::DefaultBg => hex(theme.background),
        CellColor::Rgb(r, g, b) => color_rgb(r, g, b),
        CellColor::Ansi(idx) if idx < 16 => hex(theme.ansi[usize::from(idx)]),
        CellColor::Ansi(idx @ 16..=231) => {
            let n = idx - 16;
            let chan = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            color_rgb(chan(n / 36), chan((n / 6) % 6), chan(n % 6))
        }
        CellColor::Ansi(idx) => {
            let v = 8u8.saturating_add(10u8.saturating_mul(idx - 232));
            color_rgb(v, v, v)
        }
    }
}

pub fn build_terminal_surface(
    sess: &TerminalSession,
    state: &State,
    cx: &Cx<State>,
) -> El {
    let theme_id = sess
        .theme_id
        .as_deref()
        .unwrap_or(&state.vault.settings.terminal_theme_id);
    let theme = find_theme(theme_id);
    let bg = hex(theme.background);
    let fg = hex(theme.foreground);
    let cursor_color = hex(theme.cursor);
    let font_size = f32::from(
        sess.font_size
            .unwrap_or(state.vault.settings.terminal_font_size)
            .clamp(8, 28),
    );
    let line_h = (font_size * 1.32).round();
    let mut font = TextStyle::new(font_size, 400.0)
        .mono()
        .features("'liga' 0, 'calt' 0");
    font.line_height = line_h;
    let cell_w = (hobel::text::measure("0000000000000000", &[], font, None).0 / 16.0).max(4.0);
    let cell_h = line_h.max(8.0);

    let rows_count = sess.term.rows();
    let cols_count = sess.term.cols();

    let mut grid_rows = Vec::with_capacity(usize::from(rows_count));
    for vis_row in 0..rows_count {
        let cells = sess.term.row_cells(vis_row);
        let mut line = String::with_capacity(usize::from(cols_count));
        let mut spans: Vec<Span> = Vec::new();
        let mut fills: Vec<(u16, u16, Color)> = Vec::new();

        let mut run_fg = fg;
        let mut run_bold = false;
        let mut run_italic = false;
        let mut run_start = 0usize;

        let mut fill_bg = bg;
        let mut fill_start = 0u16;

        for (col_idx, cell) in cells.iter().enumerate() {
            if cell.flags.contains(CellStyleFlags::WIDE_SPACER) {
                continue;
            }
            let (mut cell_fg, mut cell_bg) = (
                resolve_color(cell.fg, theme),
                resolve_color(cell.bg, theme),
            );
            if cell.flags.contains(CellStyleFlags::INVERSE) {
                std::mem::swap(&mut cell_fg, &mut cell_bg);
            }
            if cell.flags.contains(CellStyleFlags::DIM) {
                cell_fg = cell_fg.alpha(0.6);
            }
            if cell.flags.contains(CellStyleFlags::HIDDEN) {
                cell_fg = cell_bg;
            }
            let bold = cell.flags.contains(CellStyleFlags::BOLD);
            let italic = cell.flags.contains(CellStyleFlags::ITALIC);

            if col_idx > 0 && (cell_fg != run_fg || bold != run_bold || italic != run_italic) {
                if run_start < line.len() {
                    let mut sp = Span::new(run_start, line.len()).color(run_fg);
                    if run_bold {
                        sp = sp.weight(700.0);
                    }
                    if run_italic {
                        sp = sp.italic();
                    }
                    spans.push(sp);
                }
                run_start = line.len();
                run_fg = cell_fg;
                run_bold = bold;
                run_italic = italic;
            } else if col_idx == 0 {
                run_fg = cell_fg;
                run_bold = bold;
                run_italic = italic;
            }

            let ch = if cell.ch == '\0' { ' ' } else { cell.ch };
            line.push(ch);

            let col_u16 = col_idx as u16;
            if cell_bg != fill_bg {
                if fill_bg != bg && fill_start < col_u16 {
                    fills.push((fill_start, col_u16, fill_bg));
                }
                fill_start = col_u16;
                fill_bg = cell_bg;
            }
        }
        if run_start < line.len() {
            let mut sp = Span::new(run_start, line.len()).color(run_fg);
            if run_bold {
                sp = sp.weight(700.0);
            }
            if run_italic {
                sp = sp.italic();
            }
            spans.push(sp);
        }
        if fill_bg != bg && fill_start < cols_count {
            fills.push((fill_start, cols_count, fill_bg));
        }
        let mut gr = GridRow::new(line, spans, font);
        for (s, e, c) in fills {
            gr = gr.fill(s, e, c);
        }
        grid_rows.push(Rc::new(gr));
    }

    let cursor = sess.term.cursor();
    let sess_id = sess.id;

    let mut term_grid = grid(cols_count, cell_w, cell_h, grid_rows)
        .key(format!("term-grid/{sess_id}"))
        .dir(Direction::Ltr)
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .clip_soft(0.0)
        .fill(bg)
        .focusable(true)
        .label(format!("Terminal {}", sess.title))
        .on_key(move |s: &mut State, ev: &KeyEvent, _tx: &mut Tx| {
            handle_key_event(s, sess_id, ev)
        })
        .on_paste(move |s: &mut State, text: &str, _tx: &mut Tx| {
            if let Some(target) = s.sessions.iter_mut().find(|x| x.id == sess_id) {
                let bytes = encode_paste(text, target.term.bracketed_paste());
                target.send_bytes(bytes);
            }
        })
        .on_wheel(move |s: &mut State, ev, _tx: &mut Tx| {
            if let Some(target) = s.sessions.iter_mut().find(|x| x.id == sess_id) {
                let lines = (ev.dy / cell_h).round() as i32;
                if lines != 0 {
                    if target.term.mouse_reporting() {
                        let btn = if lines > 0 { 64 } else { 65 };
                        let bytes = encode_mouse_sgr(btn, 0, 0, true);
                        target.send_bytes(bytes);
                    } else {
                        target.term.scroll_display(lines);
                    }
                    return true;
                }
            }
            false
        })
        .drag_threshold(0.0)
        .on_drag(move |s: &mut State, drag, _tx: &mut Tx| {
            if let Some(target) = s.sessions.iter_mut().find(|x| x.id == sess_id) {
                if target.term.mouse_reporting() {
                    let col = (drag.x / cell_w).max(0.0) as u16;
                    let row = (drag.y / cell_h).max(0.0) as u16;
                    match drag.phase {
                        hobel::Phase::Down => {
                            target.send_bytes(encode_mouse_sgr(0, col, row, true));
                        }
                        hobel::Phase::Up => {
                            target.send_bytes(encode_mouse_sgr(0, col, row, false));
                        }
                        hobel::Phase::Move => {}
                    }
                }
            }
        });

    if cursor.visible {
        let (cw, ch, dy) = match cursor.shape {
            CursorShapeKind::Block => (cell_w, cell_h, 0.0),
            CursorShapeKind::Underline => (cell_w, 2.5, cell_h - 2.5),
            CursorShapeKind::Beam => (2.0, cell_h, 0.0),
            CursorShapeKind::Hidden => (0.0, 0.0, 0.0),
        };
        if cw > 0.0 && ch > 0.0 {
            let cursor_el = el()
                .key(format!("term-cursor/{sess_id}"))
                .absolute(f32::from(cursor.col) * cell_w, f32::from(cursor.row) * cell_h + dy)
                .w(cw)
                .h(ch)
                .fill(cursor_color.alpha(0.55));
            term_grid = term_grid.grid_caret(cursor.col, cursor.row).child(cursor_el);
        }
    }

    let mut overlay_container = el()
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
            let x = (pl.col as f32) * cell_w;
            let y = (vis_row as f32) * cell_h;
            let w = f32::from(pl.cols.max(1)) * cell_w;
            let h = f32::from(pl.rows.max(1)) * cell_h;
            overlay_container = overlay_container.child(
                el()
                    .key(format!("term-img/{sess_id}/{}-{}", pl.image_id, pl.placement_id))
                    .absolute(x, y)
                    .w(w)
                    .h(h)
                    .pixels_fit(px, SurfaceFit::Fit)
                    .radius(4.0),
            );
        }
    }

    let _ = cx;
    overlay_container.on_drawn_layout_tx(move |s: &mut State, [_, _, w, h], tx| {
        let cols = (w / cell_w).floor().max(20.0) as u16;
        let rows = (h / cell_h).floor().max(6.0) as u16;
        if let Some(target) = s.sessions.iter_mut().find(|x| x.id == sess_id) {
            target.term.set_cell_px(cell_w, cell_h);
            if target.term.cols() != cols || target.term.rows() != rows {
                target.send_resize(cols, rows);
                return;
            }
        }
        tx.live_only();
    })
}

fn handle_key_event(s: &mut State, sess_id: uuid::Uuid, ev: &KeyEvent) -> bool {
    let Some(target) = s.sessions.iter_mut().find(|x| x.id == sess_id) else {
        return false;
    };
    let mut mods = target.mods;
    mods.ctrl |= ev.mods.ctrl;
    mods.alt |= ev.mods.alt;
    mods.shift |= ev.mods.shift;
    let app_cursor = target.term.app_cursor();

    let extra = match &ev.key {
        Key::Escape => Some(ExtraKey::Esc),
        Key::Tab => Some(ExtraKey::Tab),
        Key::Up => Some(ExtraKey::Up),
        Key::Down => Some(ExtraKey::Down),
        Key::Left => Some(ExtraKey::Left),
        Key::Right => Some(ExtraKey::Right),
        Key::Home => Some(ExtraKey::Home),
        Key::End => Some(ExtraKey::End),
        Key::PageUp => Some(ExtraKey::PageUp),
        Key::PageDown => Some(ExtraKey::PageDown),
        Key::Delete => Some(ExtraKey::Delete),
        Key::Backspace => {
            target.send_bytes(vec![0x7f]);
            target.mods.consume_oneshot();
            return true;
        }
        Key::Enter => {
            target.send_bytes(vec![b'\r']);
            target.mods.consume_oneshot();
            return true;
        }
        Key::Text(ch) => {
            let mut it = ch.chars();
            let first = it.next();
            if it.next().is_none() {
                first.map(ExtraKey::Char)
            } else {
                target.send_bytes(ch.as_bytes().to_vec());
                target.mods.consume_oneshot();
                return true;
            }
        }
        Key::Function(n) => Some(ExtraKey::F(*n)),
        _ => None,
    };

    if let Some(k) = extra {
        let bytes = encode_key_bytes(k, mods, app_cursor);
        if !bytes.is_empty() {
            target.send_bytes(bytes);
            target.mods.consume_oneshot();
            return true;
        }
    }
    false
}
