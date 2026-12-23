pub mod demux;
pub mod graphics;
pub mod input;
pub mod terminal;
pub mod urls;

#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod reading_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod tests;

pub use demux::{DemuxChunk, EscapeDemuxer};
pub use graphics::{DecodedImage, ImagePlacement, ImageStore};
pub use input::{
    encode_focus, encode_key_bytes, encode_mouse_sgr, encode_paste, ExtraKey, KeyModState,
};
pub use terminal::{
    CellSnapshot, CellStyleFlags, CursorSnapshot, CursorShapeKind, LinkSpan, OpenTerm, RowHit,
    SearchHit, SearchStatus, TermEvent, MAX_SEARCH_HITS,
};
pub use urls::openable_scheme;
