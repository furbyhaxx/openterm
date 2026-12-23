//! Searching the scrollback and screen: matches with the cells they cover, smart case, wrapped
//! lines joined, a bounded number of matches, and results kept until the text changes.

use super::lines::Logical;
use super::OpenTerm;

/// Matches kept per query; a search with more reports [`SearchStatus::capped`].
pub const MAX_SEARCH_HITS: usize = 2000;

/// Screen rows kept clear above and below a match when it is scrolled into view.
const REVEAL_MARGIN: i32 = 2;

/// One match: the cells from `start` to `end` (inclusive), as `(grid line, column)`. A match in
/// a line the terminal wrapped can end on a later line than it starts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub start: (i32, u16),
    pub end: (i32, u16),
}

impl SearchHit {
    /// The columns `(first, last)` the match covers on grid line `line`, for a row `cols` wide.
    pub fn columns_on(&self, line: i32, cols: u16) -> Option<(u16, u16)> {
        if line < self.start.0 || line > self.end.0 {
            return None;
        }
        let first = if line == self.start.0 { self.start.1 } else { 0 };
        let last = if line == self.end.0 { self.end.1 } else { cols.saturating_sub(1) };
        Some((first, last))
    }
}

/// A match on one screen row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowHit {
    pub first: u16,
    pub last: u16,
    /// Whether it is the match the search stands on.
    pub current: bool,
}

/// How a search stands: how many matches, and which one is current.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchStatus {
    pub total: usize,
    /// Zero-based index of the current match.
    pub current: Option<usize>,
    /// More than [`MAX_SEARCH_HITS`] matches exist; only the oldest were kept.
    pub capped: bool,
}

#[derive(Default)]
pub(super) struct SearchState {
    query: String,
    needle: Vec<char>,
    insensitive: bool,
    hits: Vec<SearchHit>,
    capped: bool,
    /// The text generation `hits` were found in.
    computed: Option<u64>,
    current: Option<usize>,
    /// Where the current match is as `(line serial, column)`, to find it again after the text
    /// changed.
    anchor: Option<(i64, u16)>,
}

fn fold(c: char, insensitive: bool) -> char {
    if !insensitive {
        return c;
    }
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(only), None) => only,
        _ => c,
    }
}

impl SearchState {
    fn find_in(&mut self, line: &Logical) {
        let n = self.needle.len();
        let mut i = 0;
        while i + n <= line.chars.len() && self.hits.len() < MAX_SEARCH_HITS {
            let hit = fold(line.chars[i], self.insensitive) == self.needle[0]
                && line.chars[i + 1..i + n].iter().zip(&self.needle[1..]).all(|(c, want)| fold(*c, self.insensitive) == *want);
            if hit {
                let (from, to) = (line.at[i], line.at[i + n - 1]);
                self.hits.push(SearchHit { start: (from.line, from.col), end: (to.line, to.last_col()) });
                i += n;
            } else {
                i += 1;
            }
        }
        self.capped |= self.hits.len() >= MAX_SEARCH_HITS;
    }
}

impl OpenTerm {
    /// Searches for `query` (case-insensitive unless it has a capital letter) and stands on the
    /// match nearest the bottom of the view, scrolling it into view. The same query again
    /// changes nothing; an empty one clears the search.
    pub fn search_set(&mut self, query: &str) {
        let insensitive = !query.chars().any(char::is_uppercase);
        {
            let mut s = self.search.borrow_mut();
            if s.query == query {
                return;
            }
            s.query = query.to_owned();
            s.needle = query.chars().map(|c| fold(c, insensitive)).collect();
            s.insensitive = insensitive;
            s.hits.clear();
            s.capped = false;
            s.computed = None;
            s.current = None;
            s.anchor = None;
        }
        self.refresh_search();
        let bottom = i32::from(self.rows) - 1 - self.display_offset() as i32;
        let nearest = {
            let s = self.search.borrow();
            let after = s.hits.partition_point(|h| h.start.0 <= bottom);
            if s.hits.is_empty() { None } else { Some(after.saturating_sub(1)) }
        };
        self.stand_on(nearest);
    }

    /// Ends the search and its highlights.
    pub fn search_clear(&mut self) {
        self.search_set("");
    }

    /// The text being searched for.
    pub fn search_query(&self) -> String {
        self.search.borrow().query.clone()
    }

    /// Moves to the next match toward newer output, wrapping to the oldest, and scrolls it
    /// into view.
    pub fn search_next(&mut self) {
        self.step_search(1);
    }

    /// Moves to the previous match toward older output, wrapping to the newest, and scrolls it
    /// into view.
    pub fn search_prev(&mut self) {
        self.step_search(-1);
    }

    fn step_search(&mut self, by: isize) {
        self.refresh_search();
        let target = {
            let s = self.search.borrow();
            let total = s.hits.len() as isize;
            (total > 0).then(|| s.current.map_or(if by > 0 { 0 } else { total - 1 }, |c| (c as isize + by).rem_euclid(total)) as usize)
        };
        self.stand_on(target);
    }

    fn stand_on(&mut self, index: Option<usize>) {
        let hit = {
            let mut s = self.search.borrow_mut();
            s.current = index;
            let hit = index.and_then(|i| s.hits.get(i).copied());
            s.anchor = hit.map(|h| (self.line_serial(h.start.0), h.start.1));
            hit
        };
        if let Some(hit) = hit {
            self.reveal_line(hit.start.0);
        }
    }

    /// How many matches there are and which one is current.
    pub fn search_status(&self) -> SearchStatus {
        self.refresh_search();
        let s = self.search.borrow();
        SearchStatus { total: s.hits.len(), current: s.current, capped: s.capped }
    }

    /// The matches on screen row `vis_row`, oldest column first.
    pub fn search_hits_on(&self, vis_row: u16) -> Vec<RowHit> {
        self.refresh_search();
        let s = self.search.borrow();
        if s.hits.is_empty() {
            return Vec::new();
        }
        let line = self.viewport_abs_line(vis_row);
        let from = s.hits.partition_point(|h| h.end.0 < line);
        s.hits[from..]
            .iter()
            .enumerate()
            .take_while(|(_, h)| h.start.0 <= line)
            .filter_map(|(i, h)| {
                let (first, last) = h.columns_on(line, self.cols)?;
                Some(RowHit { first, last, current: s.current == Some(from + i) })
            })
            .collect()
    }

    /// Scrolls so grid line `line` is on screen, in the middle unless it already sits clear of
    /// the top and bottom edges.
    pub fn reveal_line(&mut self, line: i32) {
        let rows = i32::from(self.rows);
        let offset = self.display_offset() as i32;
        let visible = line + offset;
        if (REVEAL_MARGIN..rows - REVEAL_MARGIN).contains(&visible) {
            return;
        }
        let want = (rows / 2 - line).clamp(0, self.history_size() as i32);
        self.scroll_display(want - offset);
    }

    /// Finds the matches again when the text changed since they were found.
    fn refresh_search(&self) {
        let mut s = self.search.borrow_mut();
        if s.needle.is_empty() {
            s.hits.clear();
            s.current = None;
            return;
        }
        if s.computed == Some(self.content_gen) {
            return;
        }
        s.hits.clear();
        s.capped = false;
        let (mut line, end) = self.line_bounds();
        let mut logical = Logical::default();
        while line < end && !s.capped {
            logical.chars.clear();
            logical.at.clear();
            while self.push_row(&mut logical, line) && line + 1 < end {
                line += 1;
            }
            line += 1;
            s.find_in(&logical);
        }
        s.computed = Some(self.content_gen);
        s.current = match s.anchor {
            Some((serial, col)) if !s.hits.is_empty() => {
                let at = s.hits.partition_point(|h| (self.line_serial(h.start.0), h.start.1) < (serial, col));
                Some(at.min(s.hits.len() - 1))
            }
            _ => None,
        };
    }
}
