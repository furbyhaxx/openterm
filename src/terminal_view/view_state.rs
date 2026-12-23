//! Per-session state of the terminal view: selection, touch gestures, pinch zoom, links, the
//! input method's open composition, scrolling momentum, the cursor blink and the cache of
//! drawn rows.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use hobel::{GridRow, Live};
use openterm_term::LinkSpan;

/// A cell in the text as `(line serial, column)`: the line serial stays with its text while
/// output scrolls it (`OpenTerm::line_serial`).
pub type TextPos = (i64, u16);

/// A text selection between two cells. Positions are line serials, so a selection stays on its
/// text while output scrolls the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: TextPos,
    pub head: TextPos,
}

impl Selection {
    /// The two ends in reading order.
    pub fn ordered(self) -> (TextPos, TextPos) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    /// The selected columns `first..=last` of the line with serial `line`, if any.
    pub fn columns_on(self, line: i64, cols: u16) -> Option<(u16, u16)> {
        let ((r0, c0), (r1, c1)) = self.ordered();
        if line < r0 || line > r1 {
            return None;
        }
        let first = if line == r0 { c0 } else { 0 };
        let last = if line == r1 { c1 } else { cols.saturating_sub(1) };
        Some((first, last))
    }
}

/// What the finger or mouse button held on the terminal is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    /// A finger scrolling; `applied` whole lines have been scrolled so far.
    Scroll { applied: i32 },
    /// A selection handle moves: the head when `head`, else the anchor.
    Handle { head: bool },
    /// A mouse drag selecting text cell by cell.
    Select,
    /// A mouse drag after a double or triple click, selecting by words (or lines when `lines`)
    /// around the `origin` word or line.
    SelectBy { lines: bool, origin: (TextPos, TextPos) },
    /// A mouse drag the program asked to hear.
    Report { cell: (u16, u16) },
}

/// A pinch in progress: the font size it started at and the scale accumulated since.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pinch {
    pub base: f32,
    pub scale: f32,
}

/// The link a tap opened a choice for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkMenu {
    pub url: String,
    /// What the link reads as; differs from `url` for an OSC 8 hyperlink.
    pub text: String,
    /// The screen cell that was tapped, where the choice hangs.
    pub cell: (u16, u16),
}

/// The link under the pointer, underlined while it is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoverLink {
    pub span: LinkSpan,
    /// The screen cell the pointer is over.
    pub cell: (u16, u16),
}

/// What the settings last set in a session's terminal engine, to tell when it must be set again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    pub scrollback: u32,
    pub image_mib: u16,
}

/// A finger's scroll carried on after it lifted: `speed` points a second toward older output
/// (negative toward newer), slowing down until it stops or the scrollback ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fling {
    pub speed: f32,
    /// Travel not yet worth a line, in points.
    pub carry: f32,
    /// The window clock at the last step.
    pub at: f64,
}

/// A selection drag held at the top or bottom edge, scrolling on its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeScroll {
    /// Lines a second toward older output (negative toward newer).
    pub rate: f32,
    pub carry: f32,
    pub at: f64,
    /// The column the pointer is over.
    pub col: u16,
}

/// Recent finger positions of a scroll drag, to read its speed when it lifts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DragTrail {
    pub samples: [(f64, f32); TRAIL],
    pub len: usize,
}

/// Samples a [`DragTrail`] keeps.
pub const TRAIL: usize = 6;

impl DragTrail {
    /// Records the travel `dy` at `clock`.
    pub fn push(&mut self, clock: f64, dy: f32) {
        if self.len == TRAIL {
            self.samples.copy_within(1.., 0);
            self.len -= 1;
        }
        self.samples[self.len] = (clock, dy);
        self.len += 1;
    }

    /// Points a second the finger moved over the last moments before `clock`; zero when it had
    /// stopped.
    pub fn speed(&self, clock: f64) -> f32 {
        const WINDOW: f64 = 0.12;
        const STOPPED: f64 = 0.08;
        let recent = &self.samples[..self.len];
        let Some(&(last_at, last_dy)) = recent.last() else { return 0.0 };
        if clock - last_at > STOPPED {
            return 0.0;
        }
        let first = recent.iter().find(|(at, _)| last_at - at <= WINDOW).copied().unwrap_or((last_at, last_dy));
        let span = last_at - first.0;
        if span < 0.01 { 0.0 } else { ((last_dy - first.1) as f64 / span) as f32 }
    }
}

/// Drawn rows of the last view with the key that made each, so rows that did not change keep
/// their shaped layout.
#[derive(Default)]
pub struct RowCache {
    pub style: u64,
    pub rows: Vec<Option<(u64, Rc<GridRow>)>>,
}

pub struct TerminalViewState {
    /// Latin text of the open composition already typed into the shell.
    pub ime_sent: String,
    /// Composition the shell has not seen (not Latin), drawn at the cursor.
    pub preedit: String,
    pub selection: Option<Selection>,
    pub gesture: Option<Gesture>,
    pub pinch: Option<Pinch>,
    /// Wheel travel not yet worth a line.
    pub wheel_lines: f32,
    /// The grid's last laid-out size in points.
    pub size: (f32, f32),
    pub rows: RefCell<RowCache>,
    pub pty_size: PtySize,
    /// Whether a real keyboard was attached when the grid was last built.
    pub hardware_keyboard: Cell<bool>,
    /// The choice a tap on a link opened.
    pub link_menu: Option<LinkMenu>,
    /// The link under the mouse pointer.
    pub hover: Option<HoverLink>,
    /// Whether Ctrl (Cmd on macOS) is held, which makes a link under the pointer clickable.
    pub link_key: bool,
    /// The engine settings last pushed into this session's terminal.
    pub applied: Option<Applied>,
    /// Keys typed or pasted while the session was not connected; each is dropped, never queued.
    pub dropped_input: Cell<u32>,
    pub drag_trail: DragTrail,
    pub fling: Option<Fling>,
    pub edge_scroll: Option<EdgeScroll>,
    /// Whether the clipboard holds text, as of the last time a selection popup opened.
    pub clipboard_text: bool,
    /// The window has keyboard focus; a cursor blinks only then.
    pub window_focused: bool,
    pub blink: super::blink::CursorBlink,
    /// A visual bell's flash, `1.0` at its strongest.
    pub bell: Live<f32>,
    /// The window clock when a bell last rang, to ring at most a few times a second.
    pub last_bell: f64,
}

/// Whether the program behind the terminal knows the size of its screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PtySize {
    Told,
    Changed,
    /// It is told at this time of the window clock, unless the size changes again.
    Due(f64),
}

impl Default for TerminalViewState {
    fn default() -> Self {
        Self {
            ime_sent: String::new(),
            preedit: String::new(),
            selection: None,
            gesture: None,
            pinch: None,
            wheel_lines: 0.0,
            size: (0.0, 0.0),
            rows: RefCell::default(),
            pty_size: PtySize::Told,
            hardware_keyboard: Cell::new(false),
            link_menu: None,
            hover: None,
            link_key: false,
            applied: None,
            dropped_input: Cell::new(0),
            drag_trail: DragTrail::default(),
            fling: None,
            edge_scroll: None,
            clipboard_text: false,
            window_focused: true,
            blink: super::blink::CursorBlink::default(),
            bell: Live::new(0.0),
            last_bell: f64::NEG_INFINITY,
        }
    }
}

impl TerminalViewState {
    /// How many inputs were dropped because the session was not connected. The session strip
    /// flashes when it changes.
    pub fn dropped_input(&self) -> u32 {
        self.dropped_input.get()
    }

    /// Counts one dropped input.
    pub fn note_dropped_input(&self) {
        self.dropped_input.set(self.dropped_input.get().wrapping_add(1));
    }
}
