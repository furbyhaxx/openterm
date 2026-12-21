pub mod demux;
pub mod graphics;
pub mod input;
pub mod terminal;

#[cfg(test)]
mod tests;

pub use demux::{DemuxChunk, EscapeDemuxer};
pub use graphics::{DecodedImage, ImagePlacement, ImageStore};
pub use input::{
    encode_focus, encode_key_bytes, encode_mouse_sgr, encode_paste, ExtraKey, KeyModState,
};
pub use terminal::{
    CellSnapshot, CellStyleFlags, CursorSnapshot, CursorShapeKind, OpenTerm, SearchMatch,
    TermEvent,
};
