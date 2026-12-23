//! The cursor's blink. It runs on the app's timer and moves a [`Live`] opacity, so a blink
//! never rebuilds the view, and it stops on its own once nothing has typed or arrived for a
//! while, so an idle terminal lets the app sleep.

use hobel::Live;

/// Seconds the cursor stays on, and off.
const PERIOD: f64 = 0.53;
/// Seconds without input or output after which the cursor stays solid.
pub const IDLE_AFTER: f64 = 10.0;

/// The blink of one terminal's cursor.
pub struct CursorBlink {
    live: Live<f32>,
    /// When the blink last restarted, while it runs.
    since: Option<f64>,
    on: bool,
    due: f64,
}

impl Default for CursorBlink {
    fn default() -> Self {
        Self { live: Live::new(1.0), since: None, on: true, due: 0.0 }
    }
}

impl CursorBlink {
    /// The opacity the cursor draws at.
    pub fn live(&self) -> &Live<f32> {
        &self.live
    }

    /// Input or output just happened: the cursor shows solid and the idle clock restarts.
    /// Returns when [`step`](Self::step) is next due.
    pub fn restart(&mut self, now: f64) -> f64 {
        self.since = Some(now);
        self.on = true;
        self.due = now + PERIOD;
        self.live.snap(1.0);
        self.due
    }

    /// Moves the blink to `now`. `blinking` is whether the cursor should blink at all (its
    /// style, a focused window, a connected session). Returns when the next step is due, or
    /// `None` when the cursor is solid and nothing needs waking for.
    pub fn step(&mut self, now: f64, blinking: bool) -> Option<f64> {
        if !blinking {
            self.settle();
            return None;
        }
        let since = *self.since.get_or_insert_with(|| {
            self.due = now + PERIOD;
            now
        });
        if now - since >= IDLE_AFTER {
            self.settle();
            self.since = Some(since);
            return None;
        }
        if now >= self.due {
            self.on = !self.on;
            self.due = now + PERIOD;
            self.live.snap(if self.on { 1.0 } else { 0.0 });
        }
        Some(self.due)
    }

    /// Whether the cursor is blinking and waits for its next step.
    pub fn running(&self, now: f64) -> bool {
        self.since.is_some_and(|since| now - since < IDLE_AFTER)
    }

    fn settle(&mut self) {
        self.since = None;
        self.on = true;
        self.live.snap(1.0);
    }
}
