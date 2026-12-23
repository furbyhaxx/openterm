//! Terminal rows read as logical lines: the rows the terminal wrapped are joined into one run of
//! characters, each remembering the cell it came from.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags;

use super::OpenTerm;

/// Rows read upward or downward from a cell when joining wrapped rows, so a flood of wrapped
/// output cannot make one lookup unbounded.
const MAX_JOINED_ROWS: usize = 64;

/// The cell a character of a logical line sits in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placed {
    pub line: i32,
    pub col: u16,
    /// Columns the character covers: 2 for a wide one.
    pub width: u8,
}

impl Placed {
    /// The last column the character covers.
    pub fn last_col(self) -> u16 {
        self.col + u16::from(self.width) - 1
    }
}

/// A run of characters with the cell of each.
#[derive(Default)]
pub(super) struct Logical {
    pub chars: Vec<char>,
    pub at: Vec<Placed>,
}

impl OpenTerm {
    /// The lines the terminal holds: from the oldest scrollback line up to, not including,
    /// the line below the screen.
    pub(super) fn line_bounds(&self) -> (i32, i32) {
        let grid = self.term.grid();
        (-(grid.history_size() as i32), grid.screen_lines() as i32)
    }

    /// Whether the row `line` runs on into the next row.
    pub(super) fn row_wraps(&self, line: i32) -> bool {
        let grid = self.term.grid();
        let (first, end) = self.line_bounds();
        if line < first || line >= end || grid.columns() == 0 {
            return false;
        }
        grid[Point::new(Line(line), Column(grid.columns() - 1))].flags.contains(Flags::WRAPLINE)
    }

    /// Appends the characters of row `line` to `out`; a row that does not wrap loses its
    /// trailing blanks. Returns whether the row runs on into the next.
    pub(super) fn push_row(&self, out: &mut Logical, line: i32) -> bool {
        let grid = self.term.grid();
        let wraps = self.row_wraps(line);
        let from = out.chars.len();
        for col in 0..grid.columns() {
            let cell = &grid[Point::new(Line(line), Column(col))];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let placed = Placed {
                line,
                col: col as u16,
                width: if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 },
            };
            out.chars.push(if cell.c == '\0' { ' ' } else { cell.c });
            out.at.push(placed);
            for mark in cell.zerowidth().into_iter().flatten() {
                out.chars.push(*mark);
                out.at.push(placed);
            }
        }
        if !wraps {
            while out.chars.len() > from && out.chars.last() == Some(&' ') {
                out.chars.pop();
                out.at.pop();
            }
        }
        wraps
    }

    /// The first row of the logical line that holds grid line `line`.
    fn logical_start(&self, line: i32) -> i32 {
        let (first, end) = self.line_bounds();
        let mut start = line.clamp(first, end - 1);
        for _ in 0..MAX_JOINED_ROWS {
            if start > first && self.row_wraps(start - 1) {
                start -= 1;
            } else {
                break;
            }
        }
        start
    }

    /// The logical line that holds row `line`: its row and the rows around it that the
    /// terminal wrapped into one line.
    pub(super) fn logical_line_at(&self, line: i32) -> Logical {
        let (_, end) = self.line_bounds();
        let mut out = Logical::default();
        for row in (self.logical_start(line)..end).take(MAX_JOINED_ROWS * 2) {
            if !self.push_row(&mut out, row) {
                break;
            }
        }
        out
    }

    /// The first and last cell of the logical line that holds grid line `line`: from column 0 of
    /// its first row to the last column of its last row.
    pub fn logical_line_span(&self, line: i32) -> ((i32, u16), (i32, u16)) {
        let (_, end) = self.line_bounds();
        let start = self.logical_start(line);
        let mut last = start;
        while self.row_wraps(last) && last + 1 < end && last - start < (MAX_JOINED_ROWS * 2) as i32 {
            last += 1;
        }
        ((start, 0), (last, self.cols - 1))
    }

    /// The first and last cell of everything the terminal holds, scrollback included.
    pub fn text_extent(&self) -> ((i32, u16), (i32, u16)) {
        let (first, end) = self.line_bounds();
        ((first, 0), (end - 1, self.cols - 1))
    }
}
