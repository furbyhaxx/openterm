//! Terminal rows as Hobel grid rows: one character per column in a shaped line, with wide,
//! non-ASCII and combining characters pinned to their own cells so columns never drift, and
//! box drawing, block and powerline glyphs drawn as vectors.

use std::rc::Rc;

use hobel::{color::srgb_decode, Color, GridRow, Shape, Span, TextStyle};
use openterm_core::TerminalTheme;
use openterm_term::terminal::{CellColor, CellSnapshot, CellStyleFlags};
use openterm_term::LinkSpan;

use super::box_drawing;
use super::metrics::Metrics;
use super::view_state::{RowCache, Selection};
use crate::theme::hex;

const BOLD_WEIGHT: f32 = 700.0;
const DIM_MIX: f32 = 0.5;
const WIDE_COLS: u16 = 2;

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

/// What every row of one terminal is drawn with.
pub struct Paint<'a> {
    pub theme: &'a TerminalTheme,
    pub metrics: Metrics,
}

impl Paint<'_> {
    fn fg(&self) -> Color {
        hex(self.theme.foreground)
    }

    fn bg(&self) -> Color {
        hex(self.theme.background)
    }

    /// Identifies everything but the cells and the selection that shapes a row.
    pub fn style_key(&self) -> u64 {
        let m = &self.metrics;
        let mut h = u64::from(m.size) << 8 | u64::from(self.theme.background) << 16;
        h ^= u64::from(self.theme.foreground) << 40 ^ hobel::text::font_epoch().rotate_left(7);
        h ^ self.theme.id.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(b)))
    }
}

/// What a stretch of a row is marked as; a later kind wins over an earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkKind {
    /// The link under the pointer: underlined.
    Link,
    /// A search match.
    Hit,
    /// The match the search stands on.
    Current,
}

/// Columns `first..=last` of a row marked as `kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub first: u16,
    pub last: u16,
    pub kind: MarkKind,
}

/// Share of the search colour a match is tinted with, over its own background.
const HIT_MIX: f32 = 0.4;
/// Contrast a marked cell's text keeps with its background.
const MIN_CONTRAST: f32 = 4.5;

/// Whether columns `first..=last` cover the cell at `col`; a wide character and its spacer
/// are covered together.
fn covers(first: u16, last: u16, col: u16, wide: bool, spacer: bool) -> bool {
    let hit = |c: u16| (first..=last).contains(&c);
    hit(col) || (wide && hit(col + 1)) || (spacer && col > 0 && hit(col - 1))
}

fn contrast(a: Color, b: Color) -> f32 {
    let (hi, lo) = if a.luminance() > b.luminance() { (a, b) } else { (b, a) };
    (hi.luminance() + 0.05) / (lo.luminance() + 0.05)
}

/// `fg` when it reads on `bg`, else black or white, whichever reads better.
fn readable(fg: Color, bg: Color) -> Color {
    if contrast(fg, bg) >= MIN_CONTRAST {
        fg
    } else if contrast(Color::BLACK, bg) >= contrast(Color::WHITE, bg) {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

/// A run of cells sharing text colour and weight, as a span of the row's line.
struct Ink {
    start: usize,
    fg: Color,
    bold: bool,
    italic: bool,
}

impl Ink {
    fn close(&self, spans: &mut Vec<Span>, end: usize) {
        if self.start < end {
            let mut span = Span::new(self.start, end).color(self.fg);
            if self.bold {
                span = span.weight(BOLD_WEIGHT);
            }
            if self.italic {
                span = span.italic();
            }
            spans.push(span);
        }
    }
}

fn cell_text(cell: &CellSnapshot, ch: char) -> String {
    let mut text = String::with_capacity(4);
    text.push(ch);
    if let Some(marks) = &cell.zerowidth {
        text.extend(marks.iter());
    }
    text
}

fn glyph_style(base: TextStyle, bold: bool, italic: bool) -> TextStyle {
    let mut style = base;
    if bold {
        style.weight = BOLD_WEIGHT;
    }
    if italic {
        style = style.italic();
    }
    style
}

/// Builds one row from its cells; `selected` is the selected column range, inclusive, and
/// `marks` the search matches and the link to show on it.
pub fn build_row(p: &Paint<'_>, cells: &[CellSnapshot], selected: Option<(u16, u16)>, marks: &[Mark]) -> GridRow {
    let cols = cells.len();
    let (default_fg, default_bg) = (p.fg(), p.bg());
    let selection_bg = hex(p.theme.selection);
    let search_bg = hex(p.theme.ansi[3]);
    let (cw, ch) = (p.metrics.cell_w, p.metrics.cell_h);
    let rule = (ch / 16.0).round().max(1.0);

    let mut line = String::with_capacity(cols);
    let mut spans = Vec::new();
    let mut fills = Vec::new();
    let mut pinned = Vec::new();
    let mut shape = Shape::new();
    let mut ink = Ink { start: 0, fg: default_fg, bold: false, italic: false };
    let mut paper = (0u16, default_bg);

    for (idx, cell) in cells.iter().enumerate() {
        let col = idx as u16;
        let spacer = cell.flags.contains(CellStyleFlags::WIDE_SPACER);
        let wide = cell.flags.contains(CellStyleFlags::WIDE) && idx + 1 < cols;
        let (mut fg, mut bg) = (resolve_color(cell.fg, p.theme), resolve_color(cell.bg, p.theme));
        if cell.flags.contains(CellStyleFlags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if cell.flags.contains(CellStyleFlags::DIM) {
            fg = fg.mix(bg, DIM_MIX);
        }
        let in_selection = selected.is_some_and(|(first, last)| covers(first, last, col, wide, spacer));
        if in_selection {
            bg = selection_bg;
        }
        let mark = marks
            .iter()
            .filter(|m| covers(m.first, m.last, col, wide, spacer))
            .map(|m| m.kind)
            .max();
        match mark {
            Some(MarkKind::Hit) => (fg, bg) = (readable(fg, bg.mix(search_bg, HIT_MIX)), bg.mix(search_bg, HIT_MIX)),
            Some(MarkKind::Current) => (fg, bg) = (readable(fg, search_bg), search_bg),
            _ => {}
        }
        if cell.flags.contains(CellStyleFlags::HIDDEN) {
            fg = bg;
        }
        if bg != paper.1 {
            if paper.1 != default_bg {
                fills.push((paper.0, col, paper.1));
            }
            paper = (col, bg);
        }
        if spacer {
            line.push(' ');
            continue;
        }

        let bold = cell.flags.contains(CellStyleFlags::BOLD);
        let italic = cell.flags.contains(CellStyleFlags::ITALIC);
        if (fg, bold, italic) != (ink.fg, ink.bold, ink.italic) {
            ink.close(&mut spans, line.len());
            ink = Ink { start: line.len(), fg, bold, italic };
        }

        let c = if cell.ch == '\0' { ' ' } else { cell.ch };
        let width = if wide { WIDE_COLS } else { 1 };
        let (x0, x1) = (f32::from(col) * cw, f32::from(col + width) * cw);
        if box_drawing::is_vector_glyph(c) {
            shape = box_drawing::paint(shape, c, x0, f32::from(col + 1) * cw, ch, fg);
            line.push(' ');
        } else if wide || !c.is_ascii() || cell.zerowidth.is_some() {
            pinned.push((col, width, cell_text(cell, c), glyph_style(p.metrics.font, bold, italic), fg));
            line.push(' ');
        } else {
            line.push(c);
        }
        if cell.flags.contains(CellStyleFlags::UNDERLINE) || mark == Some(MarkKind::Link) {
            shape = shape.rect([x0, (ch - 1.0 - rule).max(0.0), x1 - x0, rule], fg);
        }
        if cell.flags.contains(CellStyleFlags::STRIKE) {
            shape = shape.rect([x0, (ch * 0.52).round(), x1 - x0, rule], fg);
        }
    }
    ink.close(&mut spans, line.len());
    if paper.1 != default_bg {
        fills.push((paper.0, cols as u16, paper.1));
    }

    let mut row = GridRow::new(line, spans, p.metrics.font);
    for (start, end, color) in fills {
        row = row.fill(start, end, color);
    }
    for (col, width, text, style, color) in pinned {
        row = row.cell(col, width, text, style, color);
    }
    row.shape(shape)
}

/// Reads and builds the rows of the screen, reusing a cached row whose cells, selection, marks
/// and style did not change. `link` is the link to underline (the one under the pointer).
pub fn build_rows(
    term: &openterm_term::OpenTerm,
    p: &Paint<'_>,
    selection: Option<Selection>,
    link: Option<&LinkSpan>,
    cache: &mut RowCache,
) -> Vec<Rc<GridRow>> {
    let rows = term.rows();
    let style = p.style_key();
    if cache.style != style || cache.rows.len() != usize::from(rows) {
        cache.style = style;
        cache.rows.clear();
        cache.rows.resize(usize::from(rows), None);
    }
    let cols = term.cols();
    let mut out = Vec::with_capacity(usize::from(rows));
    for vis in 0..rows {
        let line = term.viewport_abs_line(vis);
        let selected = selection.and_then(|s| s.columns_on(term.line_serial(line), cols));
        let mut marks: Vec<Mark> = term
            .search_hits_on(vis)
            .into_iter()
            .map(|h| Mark { first: h.first, last: h.last, kind: if h.current { MarkKind::Current } else { MarkKind::Hit } })
            .collect();
        if let Some((first, last)) = link.and_then(|l| l.columns_on(line, cols)) {
            marks.push(Mark { first, last, kind: MarkKind::Link });
        }
        let key = term.row_digest(vis)
            ^ selected.map_or(0, |(a, b)| (u64::from(a) << 20 | u64::from(b) << 4) | 1 << 62)
            ^ marks_key(&marks);
        let slot = &mut cache.rows[usize::from(vis)];
        match slot {
            Some((k, row)) if *k == key => out.push(Rc::clone(row)),
            _ => {
                let row = Rc::new(build_row(p, &term.row_cells(vis), selected, &marks));
                *slot = Some((key, Rc::clone(&row)));
                out.push(row);
            }
        }
    }
    out
}

fn marks_key(marks: &[Mark]) -> u64 {
    marks.iter().fold(0u64, |h, m| {
        h.rotate_left(13) ^ (u64::from(m.first) << 24 | u64::from(m.last) << 8 | m.kind as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    })
}
