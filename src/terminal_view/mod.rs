//! The terminal canvas: grid rendering, keyboard and input method, touch gestures, selection,
//! pinch zoom and the bundled mono font.

mod blink;
mod box_drawing;
mod fonts;
mod gestures;
pub mod input;
mod metrics;
mod motion;
mod popup;
mod rows;
mod selection;
mod surface;
mod view_state;

pub use fonts::register_fonts;
pub use gestures::grid_key;
pub use input::{on_ime, on_key_capture};
pub use metrics::{MAX_FONT_SIZE, MIN_FONT_SIZE};
pub use motion::{note_activity, on_focus, on_modifiers, poll};
pub use rows::resolve_color;
pub use surface::build_terminal_surface;
pub use view_state::{LinkMenu, PtySize, TerminalViewState};

#[cfg(test)]
mod terminal_view_tests;
