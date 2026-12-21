//! Per-session state of the terminal view: selection, touch gestures, pinch zoom, the input
//! method's open composition and the cache of drawn rows.

use std::cell::RefCell;
use std::rc::Rc;

use hobel::GridRow;

/// A text selection between two cells. Rows count from the oldest scrollback line (`0`), so a
/// selection stays on its text while output scrolls the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: (i32, u16),
    pub head: (i32, u16),
}

impl Selection {
    /// The two ends in reading order.
    pub fn ordered(self) -> ((i32, u16), (i32, u16)) {
        if (self.anchor.0, self.anchor.1) <= (self.head.0, self.head.1) {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    /// The selected columns `first..=last` of `row`, if any.
    pub fn columns_on(self, row: i32, cols: u16) -> Option<(u16, u16)> {
        let ((r0, c0), (r1, c1)) = self.ordered();
        if row < r0 || row > r1 {
            return None;
        }
        let first = if row == r0 { c0 } else { 0 };
        let last = if row == r1 { c1 } else { cols.saturating_sub(1) };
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
    /// A mouse drag selecting text.
    Select,
    /// A mouse drag the program asked to hear.
    Report { cell: (u16, u16) },
}

/// A pinch in progress: the font size it started at and the scale accumulated since.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pinch {
    pub base: f32,
    pub scale: f32,
}

/// Drawn rows of the last view with the key that made each, so rows that did not change keep
/// their shaped layout.
#[derive(Default)]
pub struct RowCache {
    pub style: u64,
    pub rows: Vec<Option<(u64, Rc<GridRow>)>>,
}

#[derive(Default)]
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
}
