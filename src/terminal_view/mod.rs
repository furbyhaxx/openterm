//! The terminal canvas: grid rendering, keyboard and input method, touch gestures, selection,
//! pinch zoom and the bundled mono font.

mod box_drawing;
mod fonts;
mod gestures;
mod input;
mod metrics;
mod rows;
mod selection;
mod surface;
mod view_state;

pub use fonts::register_fonts;
pub use input::{on_ime, on_key_capture};
pub use metrics::{MAX_FONT_SIZE, MIN_FONT_SIZE};
pub use rows::resolve_color;
pub use surface::build_terminal_surface;
pub use view_state::TerminalViewState;

#[cfg(test)]
mod terminal_view_tests;
