use base64::Engine as _;

use super::{decode_encoded_image, kitty::calc_cell_span, GraphicsError, ImagePlacement, ImageSizeSpec, ImageStore};

#[derive(Clone, Debug)]
pub struct Iterm2Image {
    pub inline: bool,
    pub width_spec: ImageSizeSpec,
    pub height_spec: ImageSizeSpec,
    pub preserve_aspect: bool,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn parse_dim_spec(raw: &str) -> ImageSizeSpec {
    let v = raw.trim();
    if v.is_empty() || v.eq_ignore_ascii_case("auto") {
        return ImageSizeSpec::Auto;
    }
    if let Some(px) = v.strip_suffix("px").and_then(|s| s.parse::<u32>().ok()) {
        return ImageSizeSpec::Pixels(px);
    }
    if let Some(pct) = v.strip_suffix('%').and_then(|s| s.parse::<u16>().ok()) {
        return ImageSizeSpec::Percent(pct);
    }
    if let Ok(cells) = v.parse::<u16>() {
        return ImageSizeSpec::Cells(cells);
    }
    ImageSizeSpec::Auto
}

/// Parses an iTerm2 OSC 1337 `File=<args>:<base64>` payload.
pub fn parse_iterm2_file(osc_body: &str) -> Result<Option<Iterm2Image>, GraphicsError> {
    let Some(after_prefix) = osc_body.strip_prefix("File=") else {
        return Ok(None);
    };
    let Some((args_str, b64_str)) = after_prefix.split_once(':') else {
        return Err(GraphicsError::Protocol("missing ':' in OSC 1337 File".into()));
    };
    let mut inline = false;
    let mut preserve_aspect = true;
    let mut width_spec = ImageSizeSpec::Auto;
    let mut height_spec = ImageSizeSpec::Auto;

    for pair in args_str.split(';') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        match k.trim() {
            "inline" => inline = v.trim() == "1",
            "preserveAspectRatio" => preserve_aspect = v.trim() != "0",
            "width" => width_spec = parse_dim_spec(v),
            "height" => height_spec = parse_dim_spec(v),
            _ => {}
        }
    }
    if !inline {
        return Ok(None);
    }
    let clean: Vec<u8> = b64_str.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(&clean)?;
    let (width, height, rgba) = decode_encoded_image(&bytes)?;
    Ok(Some(Iterm2Image {
        inline,
        width_spec,
        height_spec,
        preserve_aspect,
        width,
        height,
        rgba,
    }))
}

pub fn place_iterm2(
    parsed: Iterm2Image,
    store: &mut ImageStore,
    cursor_abs_line: i32,
    cursor_col: usize,
    cell_px: [f32; 2],
    viewport_cols: u16,
    viewport_rows: u16,
) -> Result<(u32, u16), GraphicsError> {
    let req_cols = match parsed.width_spec {
        ImageSizeSpec::Cells(c) => c,
        ImageSizeSpec::Pixels(px) => (px as f32 / cell_px[0].max(1.0)).ceil().max(1.0) as u16,
        ImageSizeSpec::Percent(p) => ((f32::from(viewport_cols) * f32::from(p)) / 100.0).ceil().max(1.0) as u16,
        ImageSizeSpec::Auto => 0,
    };
    let req_rows = match parsed.height_spec {
        ImageSizeSpec::Cells(r) => r,
        ImageSizeSpec::Pixels(px) => (px as f32 / cell_px[1].max(1.0)).ceil().max(1.0) as u16,
        ImageSizeSpec::Percent(p) => ((f32::from(viewport_rows) * f32::from(p)) / 100.0).ceil().max(1.0) as u16,
        ImageSizeSpec::Auto => 0,
    };
    let (cols, rows) = calc_cell_span(parsed.width, parsed.height, req_cols, req_rows, cell_px);
    let id = store.insert(None, parsed.width, parsed.height, parsed.rgba)?;
    store.place(ImagePlacement {
        placement_id: 0,
        image_id: id,
        abs_line: cursor_abs_line,
        col: cursor_col,
        cols,
        rows,
        width_spec: parsed.width_spec,
        height_spec: parsed.height_spec,
        preserve_aspect: parsed.preserve_aspect,
        z_index: 1,
    });
    Ok((id, rows))
}
