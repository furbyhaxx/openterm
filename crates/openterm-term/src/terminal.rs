use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{Event as AlacEvent, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::cell::Flags as AlacFlags;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as AlacColor, CursorShape, CursorStyle, NamedColor, Processor};

use crate::demux::{DemuxChunk, EscapeDemuxer};
use crate::graphics::iterm2::{parse_iterm2_file, place_iterm2};
use crate::graphics::kitty::KittyProcessor;
use crate::graphics::sixel::decode_sixel;
use crate::graphics::{ImagePlacement, ImageSizeSpec, ImageStore};

mod lines;
mod links;
mod search;

pub use links::LinkSpan;
pub use search::{RowHit, SearchHit, SearchStatus, MAX_SEARCH_HITS};

/// The smallest screen a program is told about. A phone held sideways with its keyboard up has
/// room for two or three rows.
const MIN_COLS: u16 = 10;
const MIN_ROWS: u16 = 2;

/// Lines the grid may hold above the scrollback limit between two trims, so the lines pushed
/// into history can be counted exactly even where the limit is reached.
const HISTORY_HEADROOM: usize = 4096;

/// Output bytes handed to the parser at once; one byte scrolls at most one line, so the
/// history never outgrows its headroom within a slice.
const FEED_SLICE: usize = 2048;

/// The default cursor style the terminal is created with: a shape no escape sequence can set,
/// so a style the program chose is told apart from none.
const UNSET_CURSOR: CursorStyle = CursorStyle { shape: CursorShape::HollowBlock, blinking: false };

#[derive(Clone, Copy, Debug)]
struct TermSize {
    cols: usize,
    rows: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermEvent {
    Title(String),
    Bell,
    ClipboardWrite(String),
    ClipboardQuery,
    CwdChanged(String),
    ShellMark(String),
    PtyWrite(Vec<u8>),
    Exit,
}

#[derive(Clone, Default)]
struct Proxy {
    events: Arc<Mutex<Vec<TermEvent>>>,
}

impl EventListener for Proxy {
    fn send_event(&self, event: AlacEvent) {
        let mut q = self.events.lock().unwrap_or_else(|e| e.into_inner());
        match event {
            AlacEvent::Title(t) => q.push(TermEvent::Title(t)),
            AlacEvent::Bell => q.push(TermEvent::Bell),
            AlacEvent::PtyWrite(s) => q.push(TermEvent::PtyWrite(s.into_bytes())),
            AlacEvent::Exit => q.push(TermEvent::Exit),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellStyleFlags(pub u16);

impl CellStyleFlags {
    pub const BOLD: u16 = 1 << 0;
    pub const ITALIC: u16 = 1 << 1;
    pub const UNDERLINE: u16 = 1 << 2;
    pub const STRIKE: u16 = 1 << 3;
    pub const DIM: u16 = 1 << 4;
    pub const INVERSE: u16 = 1 << 5;
    pub const WIDE: u16 = 1 << 6;
    pub const WIDE_SPACER: u16 = 1 << 7;
    pub const HIDDEN: u16 = 1 << 8;

    pub fn contains(self, flag: u16) -> bool {
        (self.0 & flag) != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellColor {
    DefaultFg,
    DefaultBg,
    Ansi(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellSnapshot {
    pub ch: char,
    pub fg: CellColor,
    pub bg: CellColor,
    pub flags: CellStyleFlags,
    /// Combining marks and other zero-width characters attached to `ch`.
    pub zerowidth: Option<Box<[char]>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShapeKind {
    #[default]
    Block,
    Underline,
    Beam,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorSnapshot {
    pub col: u16,
    pub row: u16,
    pub shape: CursorShapeKind,
    pub visible: bool,
    /// Whether the cursor blinks. Only meaningful when `program_set`.
    pub blinking: bool,
    /// Whether the program chose this shape and blinking with DECSCUSR. When it did not, the
    /// user's default cursor applies and `shape` and `blinking` are placeholders.
    pub program_set: bool,
}

pub struct OpenTerm {
    term: Term<Proxy>,
    processor: Processor,
    demux: EscapeDemuxer,
    kitty: KittyProcessor,
    pub images: ImageStore,
    events: Arc<Mutex<Vec<TermEvent>>>,
    cols: u16,
    rows: u16,
    cell_px: [f32; 2],
    pub title: String,
    pub cwd: Option<String>,
    pub scrollback_limit: usize,
    pub image_protocols_enabled: bool,
    generation: u64,
    /// Changes when the text changes (output, resize), not when the view scrolls.
    content_gen: u64,
    /// Lines pushed into the scrollback since the terminal was created.
    lines_scrolled: u64,
    /// `lines_scrolled` at the moment the view left the bottom, while it is scrolled up.
    reading_since: Option<u64>,
    search: RefCell<search::SearchState>,
    out_responses: Vec<Vec<u8>>,
}

impl OpenTerm {
    pub fn new(cols: u16, rows: u16, scrollback_limit: usize) -> Self {
        let cols = cols.max(MIN_COLS);
        let rows = rows.max(MIN_ROWS);
        let events = Arc::new(Mutex::new(Vec::new()));
        let proxy = Proxy {
            events: Arc::clone(&events),
        };
        let config = Config {
            scrolling_history: scrollback_limit + HISTORY_HEADROOM,
            default_cursor_style: UNSET_CURSOR,
            ..Config::default()
        };
        let term = Term::new(
            config,
            &TermSize {
                cols: cols as usize,
                rows: rows as usize,
            },
            proxy,
        );
        Self {
            term,
            processor: Processor::new(),
            demux: EscapeDemuxer::new(),
            kitty: KittyProcessor::default(),
            images: ImageStore::default(),
            events,
            cols,
            rows,
            cell_px: [8.0, 17.0],
            title: String::new(),
            cwd: None,
            scrollback_limit,
            image_protocols_enabled: true,
            generation: 1,
            content_gen: 1,
            lines_scrolled: 0,
            reading_since: None,
            search: RefCell::new(search::SearchState::default()),
            out_responses: Vec::new(),
        }
    }

    pub fn set_cell_px(&mut self, w: f32, h: f32) {
        self.cell_px = [w.max(1.0), h.max(1.0)];
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Changes whenever the text does (output, resize, clearing), and not when the view only
    /// scrolls.
    pub fn content_generation(&self) -> u64 {
        self.content_gen
    }

    /// Lines pushed into the scrollback since the terminal was created.
    pub fn lines_scrolled(&self) -> u64 {
        self.lines_scrolled
    }

    /// A number that stays with the text of grid line `line` as output scrolls it up, unlike the
    /// line index itself. Meaningless across a resize or a history clear.
    pub fn line_serial(&self, line: i32) -> i64 {
        i64::from(line) + self.lines_scrolled as i64
    }

    /// The grid line a [`line_serial`](Self::line_serial) is at now.
    pub fn line_from_serial(&self, serial: i64) -> i32 {
        (serial - self.lines_scrolled as i64).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }

    /// How many lines of output arrived below the view since it was scrolled up: zero at the
    /// bottom, never more than the lines below the view.
    pub fn new_lines_below(&self) -> usize {
        match self.reading_since {
            Some(since) if self.display_offset() > 0 => {
                usize::try_from(self.lines_scrolled - since).unwrap_or(usize::MAX).min(self.display_offset())
            }
            _ => 0,
        }
    }

    pub fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    pub fn history_size(&self) -> usize {
        self.term.grid().history_size()
    }

    pub fn modes(&self) -> TermMode {
        *self.term.mode()
    }

    /// Whether the program runs on the alternate screen (full-screen TUIs: less, vim, htop).
    pub fn alt_screen(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    /// Whether wheel scrolling on the alternate screen should become arrow keys (DECSET 1007).
    pub fn alternate_scroll(&self) -> bool {
        self.term.mode().contains(TermMode::ALTERNATE_SCROLL)
    }

    pub fn app_cursor(&self) -> bool {
        self.term.mode().contains(TermMode::APP_CURSOR)
    }

    pub fn bracketed_paste(&self) -> bool {
        self.term.mode().contains(TermMode::BRACKETED_PASTE)
    }

    pub fn mouse_reporting(&self) -> bool {
        self.term.mode().intersects(
            TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION,
        )
    }

    /// Whether the program asked for motion while a button is held (DECSET 1002 or 1003).
    pub fn mouse_drag_reporting(&self) -> bool {
        self.term.mode().intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
    }

    pub fn focus_reporting(&self) -> bool {
        self.term.mode().contains(TermMode::FOCUS_IN_OUT)
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(MIN_COLS);
        let rows = rows.max(MIN_ROWS);
        if cols == self.cols && rows == self.rows {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        self.term.resize(TermSize {
            cols: cols as usize,
            rows: rows as usize,
        });
        self.generation = self.generation.wrapping_add(1);
        self.content_gen = self.content_gen.wrapping_add(1);
    }

    pub fn scroll_display(&mut self, delta_lines: i32) {
        if delta_lines != 0 {
            self.term.scroll_display(Scroll::Delta(delta_lines));
            self.generation = self.generation.wrapping_add(1);
            self.note_reading_position();
        }
    }

    pub fn scroll_to_bottom(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
        self.generation = self.generation.wrapping_add(1);
        self.reading_since = None;
    }

    /// Remembers where the view left the bottom, or forgets it back at the bottom.
    fn note_reading_position(&mut self) {
        if self.display_offset() == 0 {
            self.reading_since = None;
        } else if self.reading_since.is_none() {
            self.reading_since = Some(self.lines_scrolled);
        }
    }

    pub fn clear_screen(&mut self) {
        self.feed(b"\x1b[2J\x1b[H");
        self.images.delete_all();
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let chunks = self.demux.feed(bytes);
        for chunk in chunks {
            match chunk {
                DemuxChunk::Ansi(raw) => {
                    self.advance_with_scroll(&raw);
                }
                DemuxChunk::KittyApc(payload) => {
                    if self.image_protocols_enabled {
                        let (abs_line, col) = self.cursor_abs_pos();
                        let outcome = self.kitty.handle(
                            &payload,
                            &mut self.images,
                            abs_line,
                            col,
                            self.cell_px,
                        );
                        if let Some(resp) = outcome.response {
                            self.out_responses.push(resp);
                        }
                        if outcome.advance_rows > 0 {
                            let nl = "\r\n".repeat(usize::from(outcome.advance_rows));
                            self.advance_with_scroll(nl.as_bytes());
                        }
                    }
                }
                DemuxChunk::SixelDcs(body) => {
                    if self.image_protocols_enabled
                        && let Ok((w, h, rgba)) = decode_sixel(&body) {
                            let (abs_line, col) = self.cursor_abs_pos();
                            let (cols, rows) = crate::graphics::kitty::calc_cell_span(
                                w,
                                h,
                                0,
                                0,
                                self.cell_px,
                            );
                            if let Ok(id) = self.images.insert(None, w, h, rgba) {
                                self.images.place(ImagePlacement {
                                    placement_id: 0,
                                    image_id: id,
                                    abs_line,
                                    col,
                                    cols,
                                    rows,
                                    width_spec: crate::graphics::ImageSizeSpec::Auto,
                                    height_spec: ImageSizeSpec::Auto,
                                    preserve_aspect: true,
                                    z_index: 1,
                                });
                                let nl = "\r\n".repeat(usize::from(rows));
                                self.advance_with_scroll(nl.as_bytes());
                            }
                        }
                }
                DemuxChunk::Osc1337(body) => {
                    if self.image_protocols_enabled
                        && let Ok(Some(parsed)) = parse_iterm2_file(&body) {
                            let (abs_line, col) = self.cursor_abs_pos();
                            if let Ok((_, rows)) = place_iterm2(
                                parsed,
                                &mut self.images,
                                abs_line,
                                col,
                                self.cell_px,
                                self.cols,
                                self.rows,
                            ) {
                                let nl = "\r\n".repeat(usize::from(rows));
                                self.advance_with_scroll(nl.as_bytes());
                            }
                        }
                }
                DemuxChunk::Osc52(body) => {
                    if let Some((_, data)) = body.split_once(';') {
                        let mut q = self.events.lock().unwrap_or_else(|e| e.into_inner());
                        if data.trim() == "?" {
                            q.push(TermEvent::ClipboardQuery);
                        } else {
                            q.push(TermEvent::ClipboardWrite(data.trim().to_owned()));
                        }
                    }
                }
                DemuxChunk::Osc7(uri) => {
                    self.cwd = Some(uri.clone());
                    self.events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(TermEvent::CwdChanged(uri));
                }
                DemuxChunk::Osc133(mark) => {
                    self.events
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(TermEvent::ShellMark(mark));
                }
            }
        }
        self.generation = self.generation.wrapping_add(1);
        self.content_gen = self.content_gen.wrapping_add(1);
    }

    /// Output was dropped before it reached the terminal because the app could not keep up:
    /// forgets any escape sequence that was cut in half and says so in the text.
    pub fn mark_output_lost(&mut self, bytes: usize) {
        self.demux = EscapeDemuxer::new();
        self.processor = Processor::new();
        self.kitty = KittyProcessor::default();
        let note = format!("\x1b[0m\r\n\x1b[2m[{} KiB of output skipped]\x1b[0m\r\n", bytes.div_ceil(1024));
        self.feed(note.as_bytes());
    }

    fn advance_with_scroll(&mut self, bytes: &[u8]) {
        for slice in bytes.chunks(FEED_SLICE) {
            let was_alt = self.term.mode().contains(TermMode::ALT_SCREEN);
            let before = self.term.grid().history_size();
            self.processor.advance(&mut self.term, slice);
            if was_alt || self.term.mode().contains(TermMode::ALT_SCREEN) {
                continue;
            }
            let after = self.term.grid().history_size();
            if after > before {
                self.lines_scrolled += (after - before) as u64;
                self.images.shift_all_lines(-((after - before) as i32));
            } else if after < before {
                self.reading_since = None;
            }
            if after > self.scrollback_limit {
                self.trim_history();
            }
        }
        if self.display_offset() == 0 {
            self.reading_since = None;
        }
    }

    fn trim_history(&mut self) {
        let limit = self.scrollback_limit;
        let grid = self.term.grid_mut();
        grid.update_history(limit);
        grid.update_history(limit + HISTORY_HEADROOM);
    }

    /// Changes how many lines of output stay, dropping the oldest ones above `limit` at once.
    pub fn set_scrollback_limit(&mut self, limit: usize) {
        if limit != self.scrollback_limit {
            self.scrollback_limit = limit;
            self.trim_history();
        }
    }

    pub fn drain_events(&mut self) -> Vec<TermEvent> {
        let mut q = self.events.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = std::mem::take(&mut *q);
        drop(q);
        for resp in self.out_responses.drain(..) {
            out.push(TermEvent::PtyWrite(resp));
        }
        for ev in &out {
            if let TermEvent::Title(t) = ev {
                self.title = t.clone();
            }
        }
        out
    }

    pub fn cursor_abs_pos(&self) -> (i32, usize) {
        let pt = self.term.grid().cursor.point;
        (pt.line.0, pt.column.0)
    }

    pub fn cursor(&self) -> CursorSnapshot {
        let cursor = self.term.renderable_content().cursor;
        let display_offset = self.term.grid().display_offset() as i32;
        let vis_row = cursor.point.line.0 + display_offset;
        let style = self.term.cursor_style();
        let shape = match style.shape {
            CursorShape::Block | CursorShape::HollowBlock => CursorShapeKind::Block,
            CursorShape::Underline => CursorShapeKind::Underline,
            CursorShape::Beam => CursorShapeKind::Beam,
            CursorShape::Hidden => CursorShapeKind::Hidden,
        };
        let visible = self.term.mode().contains(TermMode::SHOW_CURSOR)
            && vis_row >= 0
            && vis_row < self.rows as i32
            && shape != CursorShapeKind::Hidden;
        let program_set = style != UNSET_CURSOR;
        CursorSnapshot {
            col: cursor.point.column.0 as u16,
            row: vis_row.max(0) as u16,
            shape,
            visible,
            blinking: program_set && style.blinking,
            program_set,
        }
    }

    /// Returns the absolute line index corresponding to viewport row `vis_row`.
    pub fn viewport_abs_line(&self, vis_row: u16) -> i32 {
        i32::from(vis_row) - self.term.grid().display_offset() as i32
    }

    /// Returns visible image placements intersecting the current viewport `(placement, vis_row)`.
    pub fn visible_placements(&self) -> Vec<(&ImagePlacement, i32)> {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return Vec::new();
        }
        let top = self.viewport_abs_line(0);
        let bottom = top + i32::from(self.rows);
        self.images
            .placements()
            .iter()
            .filter_map(|p| {
                let end = p.abs_line + i32::from(p.rows.max(1));
                if end > top && p.abs_line < bottom {
                    Some((p, p.abs_line - top))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Reads one visible row as cell snapshots and computes a stable digest.
    pub fn row_cells(&self, vis_row: u16) -> Vec<CellSnapshot> {
        let abs_line = Line(self.viewport_abs_line(vis_row));
        let grid = self.term.grid();
        let mut cells = Vec::with_capacity(usize::from(self.cols));
        if abs_line.0 < -(grid.history_size() as i32) || abs_line.0 >= grid.screen_lines() as i32 {
            return cells;
        }
        for col in 0..usize::from(self.cols) {
            let cell = &grid[Point::new(abs_line, Column(col))];
            let flags = convert_flags(cell.flags);
            cells.push(CellSnapshot {
                ch: cell.c,
                fg: convert_color(cell.fg),
                bg: convert_color(cell.bg),
                flags,
                zerowidth: cell.zerowidth().map(|z| z.into()),
            });
        }
        cells
    }

    pub fn row_digest(&self, vis_row: u16) -> u64 {
        let mut hasher = DefaultHasher::new();
        let abs_line = Line(self.viewport_abs_line(vis_row));
        let grid = self.term.grid();
        if abs_line.0 >= -(grid.history_size() as i32) && abs_line.0 < grid.screen_lines() as i32 {
            for col in 0..usize::from(self.cols) {
                let cell = &grid[Point::new(abs_line, Column(col))];
                cell.c.hash(&mut hasher);
                cell.zerowidth().hash(&mut hasher);
                cell.flags.bits().hash(&mut hasher);
                color_key(cell.fg).hash(&mut hasher);
                color_key(cell.bg).hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    pub fn line_text(&self, abs_line: i32) -> String {
        let grid = self.term.grid();
        if abs_line < -(grid.history_size() as i32) || abs_line >= grid.screen_lines() as i32 {
            return String::new();
        }
        let line = Line(abs_line);
        let mut s = String::with_capacity(usize::from(self.cols));
        for col in 0..usize::from(self.cols) {
            let cell = &grid[Point::new(line, Column(col))];
            if !cell.flags.contains(AlacFlags::WIDE_CHAR_SPACER) {
                s.push(cell.c);
            }
        }
        s.trim_end().to_owned()
    }

    pub fn dump_text(&self) -> String {
        let mut out = Vec::with_capacity(usize::from(self.rows));
        for r in 0..self.rows {
            out.push(self.line_text(self.viewport_abs_line(r)));
        }
        while out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
        }
        out.join("\n")
    }

    /// All the text the terminal holds, scrollback included, one line per row (wrapped rows
    /// joined) and without trailing blank lines.
    pub fn all_text(&self) -> String {
        let (first, last) = self.text_extent();
        self.selection_text(first, last)
    }

    /// The shell's working directory as it last reported it (OSC 7), as a plain path.
    pub fn cwd_path(&self) -> Option<String> {
        let rest = self.cwd.as_deref()?.strip_prefix("file://")?;
        let path = &rest[rest.find('/')?..];
        let mut bytes = Vec::with_capacity(path.len());
        let raw = path.as_bytes();
        let mut i = 0;
        while i < raw.len() {
            let escaped = (raw[i] == b'%')
                .then(|| raw.get(i + 1..i + 3))
                .flatten()
                .and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
            match escaped {
                Some(b) => {
                    bytes.push(b);
                    i += 3;
                }
                None => {
                    bytes.push(raw[i]);
                    i += 1;
                }
            }
        }
        String::from_utf8(bytes).ok().filter(|p| !p.is_empty())
    }

    /// Text of the cells from `start` to `end` (inclusive, `(absolute line, column)` pairs in
    /// either order), one line per row and without trailing blanks. Rows the terminal wrapped
    /// join without a line break; wide characters count once.
    pub fn selection_text(&self, start: (i32, u16), end: (i32, u16)) -> String {
        let (a, b) = if start <= end { (start, end) } else { (end, start) };
        let grid = self.term.grid();
        let history = grid.history_size() as i32;
        let lines = grid.screen_lines() as i32;
        let last_col = usize::from(self.cols.saturating_sub(1));
        let mut out = String::new();
        for line in a.0.max(-history)..=b.0.min(lines - 1) {
            let from = if line == a.0 { usize::from(a.1).min(last_col) } else { 0 };
            let to = if line == b.0 { usize::from(b.1).min(last_col) } else { last_col };
            let mut text = String::new();
            let mut wrapped = false;
            for col in from..=to {
                let cell = &grid[Point::new(Line(line), Column(col))];
                wrapped = cell.flags.contains(AlacFlags::WRAPLINE);
                if cell.flags.contains(AlacFlags::WIDE_CHAR_SPACER) {
                    continue;
                }
                text.push(if cell.c == '\0' { ' ' } else { cell.c });
                if let Some(z) = cell.zerowidth() {
                    text.extend(z.iter());
                }
            }
            let joins_next = wrapped && to == last_col;
            out.push_str(if joins_next { &text } else { text.trim_end() });
            if line < b.0 && !joins_next {
                out.push('\n');
            }
        }
        out
    }

    /// The columns `(first, last)` of the word at `(abs_line, col)`: the run of non-blank cells
    /// around it, or just `col` itself on a blank.
    pub fn word_bounds(&self, abs_line: i32, col: u16) -> (u16, u16) {
        let grid = self.term.grid();
        if abs_line < -(grid.history_size() as i32) || abs_line >= grid.screen_lines() as i32 || self.cols == 0 {
            return (col, col);
        }
        let blank = |c: u16| {
            let cell = &grid[Point::new(Line(abs_line), Column(usize::from(c)))];
            !cell.flags.contains(AlacFlags::WIDE_CHAR_SPACER) && (cell.c == '\0' || cell.c.is_whitespace())
        };
        let col = col.min(self.cols - 1);
        if blank(col) {
            return (col, col);
        }
        let (mut first, mut last) = (col, col);
        while first > 0 && !blank(first - 1) {
            first -= 1;
        }
        while last + 1 < self.cols && !blank(last + 1) {
            last += 1;
        }
        (first, last)
    }
}

fn convert_flags(f: AlacFlags) -> CellStyleFlags {
    let mut bits = 0u16;
    if f.contains(AlacFlags::BOLD) {
        bits |= CellStyleFlags::BOLD;
    }
    if f.contains(AlacFlags::ITALIC) {
        bits |= CellStyleFlags::ITALIC;
    }
    if f.contains(AlacFlags::UNDERLINE)
        || f.contains(AlacFlags::DOUBLE_UNDERLINE)
        || f.contains(AlacFlags::UNDERCURL)
    {
        bits |= CellStyleFlags::UNDERLINE;
    }
    if f.contains(AlacFlags::STRIKEOUT) {
        bits |= CellStyleFlags::STRIKE;
    }
    if f.contains(AlacFlags::DIM) {
        bits |= CellStyleFlags::DIM;
    }
    if f.contains(AlacFlags::INVERSE) {
        bits |= CellStyleFlags::INVERSE;
    }
    if f.contains(AlacFlags::WIDE_CHAR) {
        bits |= CellStyleFlags::WIDE;
    }
    if f.contains(AlacFlags::WIDE_CHAR_SPACER) {
        bits |= CellStyleFlags::WIDE_SPACER;
    }
    if f.contains(AlacFlags::HIDDEN) {
        bits |= CellStyleFlags::HIDDEN;
    }
    CellStyleFlags(bits)
}

fn convert_color(c: AlacColor) -> CellColor {
    match c {
        AlacColor::Named(NamedColor::Foreground) | AlacColor::Named(NamedColor::BrightForeground) => {
            CellColor::DefaultFg
        }
        AlacColor::Named(NamedColor::Background) => CellColor::DefaultBg,
        AlacColor::Named(n) => CellColor::Ansi(n as u8),
        AlacColor::Indexed(idx) => CellColor::Ansi(idx),
        AlacColor::Spec(rgb) => CellColor::Rgb(rgb.r, rgb.g, rgb.b),
    }
}

fn color_key(c: AlacColor) -> u32 {
    match c {
        AlacColor::Named(n) => 0x0100_0000 | (n as u32),
        AlacColor::Indexed(i) => 0x0200_0000 | u32::from(i),
        AlacColor::Spec(rgb) => {
            0x0300_0000 | (u32::from(rgb.r) << 16) | (u32::from(rgb.g) << 8) | u32::from(rgb.b)
        }
    }
}
