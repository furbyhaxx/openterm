use super::{GraphicsError, MAX_IMAGE_DIM};

/// Decodes a Sixel DCS body (`ESC P <params> q <data> ESC \`) into `(width, height, rgba8)`.
pub fn decode_sixel(dcs_body: &[u8]) -> Result<(u32, u32, Vec<u8>), GraphicsError> {
    let mut full = Vec::with_capacity(dcs_body.len() + 4);
    if !dcs_body.starts_with(b"\x1bP") {
        full.extend_from_slice(b"\x1bP");
    }
    full.extend_from_slice(dcs_body);
    if !full.ends_with(b"\x1b\\") {
        full.extend_from_slice(b"\x1b\\");
    }
    let img = icy_sixel::SixelImage::decode(&full)
        .map_err(|e| GraphicsError::Decode(e.to_string()))?;
    let w = img.width as u32;
    let h = img.height as u32;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return Err(GraphicsError::TooLarge(w, h));
    }
    Ok((w, h, img.pixels))
}
