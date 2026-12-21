//! Terminal font size, cell size and the grid size a pixel area holds.

use std::cell::Cell;

use hobel::TextStyle;

use crate::state::{State, TerminalSession};

pub const MIN_FONT_SIZE: u8 = 8;
pub const MAX_FONT_SIZE: u8 = 28;
const LINE_HEIGHT: f32 = 1.32;
const MIN_COLS: u16 = 20;
const MIN_ROWS: u16 = 6;
const MEASURE_SAMPLE: &str = "0000000000000000";

/// Font and cell geometry of one terminal at one font size.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub size: u8,
    pub font: TextStyle,
    pub cell_w: f32,
    pub cell_h: f32,
}

const SIZES: usize = (MAX_FONT_SIZE - MIN_FONT_SIZE + 1) as usize;

thread_local! {
    /// Measured cell width per font size (`0.0`: not measured yet) for one font epoch.
    static CELL_WIDTHS: Cell<(u64, [f32; SIZES])> = const { Cell::new((0, [0.0; SIZES])) };
}

fn cell_width(size: u8, font: TextStyle) -> f32 {
    let epoch = hobel::text::font_epoch();
    let slot = usize::from(size - MIN_FONT_SIZE);
    let (cached_epoch, mut widths) = CELL_WIDTHS.get();
    if cached_epoch != epoch {
        widths = [0.0; SIZES];
    }
    if widths[slot] == 0.0 {
        widths[slot] = (hobel::text::measure(MEASURE_SAMPLE, &[], font, None).0 / MEASURE_SAMPLE.len() as f32).max(4.0);
    }
    CELL_WIDTHS.set((epoch, widths));
    widths[slot]
}

impl Metrics {
    pub fn new(size: u8) -> Self {
        let size = size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        let line_h = (f32::from(size) * LINE_HEIGHT).round();
        let mut font = TextStyle::new(f32::from(size), 400.0).mono().features("'liga' 0, 'calt' 0");
        font.line_height = line_h;
        Self { size, font, cell_w: cell_width(size, font), cell_h: line_h.max(8.0) }
    }

    /// Columns and rows that fit `w` by `h` points.
    pub fn grid_size(&self, w: f32, h: f32) -> (u16, u16) {
        let cols = (w / self.cell_w).floor().max(f32::from(MIN_COLS)) as u16;
        let rows = (h / self.cell_h).floor().max(f32::from(MIN_ROWS)) as u16;
        (cols, rows)
    }

    /// The column and row under a point in the grid's own points, clamped into the grid.
    pub fn cell_at(&self, x: f32, y: f32, cols: u16, rows: u16) -> (u16, u16) {
        let col = ((x / self.cell_w).floor().max(0.0) as u16).min(cols.saturating_sub(1));
        let row = ((y / self.cell_h).floor().max(0.0) as u16).min(rows.saturating_sub(1));
        (col, row)
    }
}

/// The font size `sess` draws at: its own override, else the vault default.
pub fn font_size_of(state: &State, sess: &TerminalSession) -> u8 {
    sess.font_size.unwrap_or(state.vault.settings.terminal_font_size).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE)
}
