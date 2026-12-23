//! Links in the terminal's text: OSC 8 hyperlinks the program marked, and plain URLs written
//! in the output, including ones the terminal wrapped over several rows.

use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::{Flags, Hyperlink};

use super::OpenTerm;
use crate::urls::{find_urls, openable_scheme, MAX_URL_CHARS};

/// A link in the text, with the cells it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpan {
    /// Where the link leads.
    pub url: String,
    /// The text the link is drawn as; for a plain URL the URL itself.
    pub text: String,
    /// Whether the program marked it with OSC 8 (its text can differ from its target).
    pub hyperlink: bool,
    /// First cell, as `(grid line, column)`.
    pub start: (i32, u16),
    /// Last cell, inclusive.
    pub end: (i32, u16),
}

impl LinkSpan {
    /// The columns `(first, last)` the link covers on grid line `line`, for rows `cols` wide.
    pub fn columns_on(&self, line: i32, cols: u16) -> Option<(u16, u16)> {
        if line < self.start.0 || line > self.end.0 {
            return None;
        }
        let first = if line == self.start.0 { self.start.1 } else { 0 };
        let last = if line == self.end.0 { self.end.1 } else { cols.saturating_sub(1) };
        Some((first, last))
    }

    /// Whether the text shown is not the target, so the target must be shown before opening.
    pub fn text_differs(&self) -> bool {
        self.text.trim() != self.url
    }
}

impl OpenTerm {
    /// The link under the cell at `col` on grid line `line`, if any. An OSC 8 hyperlink wins
    /// over a URL written in its text; only links that open `http`, `https`, `ssh`, `sftp`,
    /// `ftp`, `file` or `mailto` targets count.
    pub fn link_at(&self, line: i32, col: u16) -> Option<LinkSpan> {
        let (first, end) = self.line_bounds();
        if line < first || line >= end || col >= self.cols {
            return None;
        }
        let mut col = col;
        if col > 0 && self.cell_flags(line, col).contains(Flags::WIDE_CHAR_SPACER) {
            col -= 1;
        }
        match self.cell_link(line, col) {
            Some(link) => self.hyperlink_span(line, col, &link),
            None => self.plain_link_at(line, col),
        }
    }

    fn cell_flags(&self, line: i32, col: u16) -> Flags {
        self.term.grid()[Point::new(Line(line), Column(usize::from(col)))].flags
    }

    fn cell_link(&self, line: i32, col: u16) -> Option<Hyperlink> {
        self.term.grid()[Point::new(Line(line), Column(usize::from(col)))].hyperlink()
    }

    fn hyperlink_span(&self, line: i32, col: u16, link: &Hyperlink) -> Option<LinkSpan> {
        let url = link.uri().to_owned();
        openable_scheme(&url)?;
        let (first, end) = self.line_bounds();
        let (mut start, mut last) = ((line, col), (line, col));
        for _ in 0..MAX_URL_CHARS {
            let before = match start {
                (l, c) if c > 0 => (l, c - 1),
                (l, _) if l > first && self.row_wraps(l - 1) => (l - 1, self.cols - 1),
                _ => break,
            };
            if self.cell_link(before.0, before.1).as_ref() != Some(link) {
                break;
            }
            start = before;
        }
        for _ in 0..MAX_URL_CHARS {
            let after = match last {
                (l, c) if c + 1 < self.cols => (l, c + 1),
                (l, _) if l + 1 < end && self.row_wraps(l) => (l + 1, 0),
                _ => break,
            };
            if self.cell_link(after.0, after.1).as_ref() != Some(link) {
                break;
            }
            last = after;
        }
        Some(LinkSpan { text: self.text_between(start, last), url, hyperlink: true, start, end: last })
    }

    /// The characters of the cells from `start` to `last` inclusive, wrapped rows joined.
    fn text_between(&self, start: (i32, u16), last: (i32, u16)) -> String {
        let grid = self.term.grid();
        let mut text = String::new();
        for line in start.0..=last.0 {
            let from = if line == start.0 { start.1 } else { 0 };
            let to = if line == last.0 { last.1 } else { self.cols - 1 };
            for col in from..=to {
                let cell = &grid[Point::new(Line(line), Column(usize::from(col)))];
                if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                text.push(if cell.c == '\0' { ' ' } else { cell.c });
                text.extend(cell.zerowidth().into_iter().flatten());
            }
            if line != last.0 && !self.row_wraps(line) {
                text.push(' ');
            }
        }
        text
    }

    fn plain_link_at(&self, line: i32, col: u16) -> Option<LinkSpan> {
        let logical = self.logical_line_at(line);
        let at = logical.at.iter().position(|p| p.line == line && p.col <= col && col <= p.last_col())?;
        let (from, to) = find_urls(&logical.chars).into_iter().find(|(s, e)| (*s..*e).contains(&at))?;
        let url: String = logical.chars[from..to].iter().collect();
        openable_scheme(&url)?;
        let (first, last) = (logical.at[from], logical.at[to - 1]);
        Some(LinkSpan { text: url.clone(), url, hyperlink: false, start: (first.line, first.col), end: (last.line, last.last_col()) })
    }
}
