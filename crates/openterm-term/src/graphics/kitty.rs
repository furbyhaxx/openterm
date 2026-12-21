use std::collections::HashMap;
use std::io::Read;

use base64::Engine as _;
use flate2::read::ZlibDecoder;

use super::{decode_encoded_image, GraphicsError, ImagePlacement, ImageSizeSpec, ImageStore};

const MAX_CHUNK_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
struct KittyHeader {
    action: char,
    format: u32,
    transmission: char,
    compression: char,
    id: Option<u32>,
    placement_id: u32,
    width: u32,
    height: u32,
    cols: u16,
    rows: u16,
    z_index: i32,
    more: bool,
    quiet: u8,
    cursor_policy: u8,
    delete_action: char,
}

impl KittyHeader {
    fn parse(raw: &str) -> Self {
        let mut h = Self {
            action: 'T',
            format: 32,
            transmission: 'd',
            compression: '\0',
            delete_action: 'a',
            ..Self::default()
        };
        for pair in raw.split(',') {
            let Some((k, v)) = pair.split_once('=') else {
                continue;
            };
            match k {
                "a" => h.action = v.chars().next().unwrap_or('T'),
                "f" => h.format = v.parse().unwrap_or(32),
                "t" => h.transmission = v.chars().next().unwrap_or('d'),
                "o" => h.compression = v.chars().next().unwrap_or('\0'),
                "i" => h.id = v.parse().ok(),
                "p" => h.placement_id = v.parse().unwrap_or(0),
                "s" => h.width = v.parse().unwrap_or(0),
                "v" => h.height = v.parse().unwrap_or(0),
                "c" => h.cols = v.parse().unwrap_or(0),
                "r" => h.rows = v.parse().unwrap_or(0),
                "z" => h.z_index = v.parse().unwrap_or(0),
                "m" => h.more = v == "1",
                "q" => h.quiet = v.parse().unwrap_or(0),
                "C" => h.cursor_policy = v.parse().unwrap_or(0),
                "d" => h.delete_action = v.chars().next().unwrap_or('a'),
                _ => {}
            }
        }
        h
    }
}

#[derive(Default)]
struct ChunkedUpload {
    header: KittyHeader,
    payload: Vec<u8>,
}

/// Stateful Kitty Graphics Protocol (`ESC _ G ... ESC \`) processor.
#[derive(Default)]
pub struct KittyProcessor {
    pending: Option<ChunkedUpload>,
    _meta: HashMap<u32, (u32, u32)>,
}

pub struct KittyOutcome {
    pub response: Option<Vec<u8>>,
    pub advance_rows: u16,
}

impl KittyProcessor {
    pub fn handle(
        &mut self,
        raw: &str,
        store: &mut ImageStore,
        cursor_abs_line: i32,
        cursor_col: usize,
        cell_px: [f32; 2],
    ) -> KittyOutcome {
        let (header_str, b64_payload) = match raw.split_once(';') {
            Some((h, p)) => (h, p),
            None => (raw, ""),
        };
        let header = KittyHeader::parse(header_str);

        if header.action == 'd' {
            self.handle_delete(&header, store, cursor_abs_line);
            return KittyOutcome {
                response: None,
                advance_rows: 0,
            };
        }

        if let Some(mut chunk) = self.pending.take() {
            if chunk.payload.len().saturating_add(b64_payload.len()) <= MAX_CHUNK_BYTES {
                chunk.payload.extend_from_slice(b64_payload.as_bytes());
            }
            if header.more {
                self.pending = Some(chunk);
                return KittyOutcome {
                    response: None,
                    advance_rows: 0,
                };
            }
            return self.finish(chunk.header, &chunk.payload, store, cursor_abs_line, cursor_col, cell_px);
        }

        if header.more {
            self.pending = Some(ChunkedUpload {
                header,
                payload: b64_payload.as_bytes().to_vec(),
            });
            return KittyOutcome {
                response: None,
                advance_rows: 0,
            };
        }

        self.finish(header, b64_payload.as_bytes(), store, cursor_abs_line, cursor_col, cell_px)
    }

    fn handle_delete(&mut self, header: &KittyHeader, store: &mut ImageStore, cursor_abs_line: i32) {
        match header.delete_action {
            'a' | 'A' => store.delete_all(),
            'i' | 'I' => {
                if let Some(id) = header.id {
                    store.delete_image(id);
                }
            }
            'c' | 'C' => store.delete_placements_at_line(cursor_abs_line),
            _ => store.delete_all(),
        }
    }

    fn finish(
        &mut self,
        header: KittyHeader,
        b64_bytes: &[u8],
        store: &mut ImageStore,
        cursor_abs_line: i32,
        cursor_col: usize,
        cell_px: [f32; 2],
    ) -> KittyOutcome {
        if header.action == 'p' {
            let Some(id) = header.id else {
                return KittyOutcome {
                    response: response_msg(header.quiet, None, Some("EINVAL:missing image id")),
                    advance_rows: 0,
                };
            };
            let Some(img) = store.get(id) else {
                return KittyOutcome {
                    response: response_msg(header.quiet, Some(id), Some("ENOENT:image not found")),
                    advance_rows: 0,
                };
            };
            let (cols, rows) = calc_cell_span(img.width, img.height, header.cols, header.rows, cell_px);
            store.place(ImagePlacement {
                placement_id: header.placement_id,
                image_id: id,
                abs_line: cursor_abs_line,
                col: cursor_col,
                cols,
                rows,
                width_spec: if header.cols > 0 { ImageSizeSpec::Cells(header.cols) } else { ImageSizeSpec::Auto },
                height_spec: if header.rows > 0 { ImageSizeSpec::Cells(header.rows) } else { ImageSizeSpec::Auto },
                preserve_aspect: true,
                z_index: header.z_index,
            });
            return KittyOutcome {
                response: response_msg(header.quiet, Some(id), None),
                advance_rows: if header.cursor_policy == 1 { 0 } else { rows },
            };
        }

        if header.transmission != 'd' {
            return KittyOutcome {
                response: response_msg(
                    header.quiet,
                    header.id,
                    Some("ENOSYS:only direct transmission supported"),
                ),
                advance_rows: 0,
            };
        }

        let decoded = decode_kitty_payload(&header, b64_bytes);
        let (width, height, rgba) = match decoded {
            Ok(v) => v,
            Err(err) => {
                return KittyOutcome {
                    response: response_msg(header.quiet, header.id, Some(&format!("EINVAL:{err}"))),
                    advance_rows: 0,
                };
            }
        };

        if header.action == 'q' {
            return KittyOutcome {
                response: response_msg(header.quiet, header.id.or(Some(1)), None),
                advance_rows: 0,
            };
        }

        let id = match store.insert(header.id, width, height, rgba) {
            Ok(id) => id,
            Err(err) => {
                return KittyOutcome {
                    response: response_msg(header.quiet, header.id, Some(&format!("EINVAL:{err}"))),
                    advance_rows: 0,
                };
            }
        };

        let mut advance_rows = 0;
        if header.action == 'T' {
            let (cols, rows) = calc_cell_span(width, height, header.cols, header.rows, cell_px);
            store.place(ImagePlacement {
                placement_id: header.placement_id,
                image_id: id,
                abs_line: cursor_abs_line,
                col: cursor_col,
                cols,
                rows,
                width_spec: if header.cols > 0 { ImageSizeSpec::Cells(header.cols) } else { ImageSizeSpec::Auto },
                height_spec: if header.rows > 0 { ImageSizeSpec::Cells(header.rows) } else { ImageSizeSpec::Auto },
                preserve_aspect: true,
                z_index: header.z_index,
            });
            if header.cursor_policy != 1 {
                advance_rows = rows;
            }
        }

        KittyOutcome {
            response: response_msg(header.quiet, Some(id), None),
            advance_rows,
        }
    }
}

fn decode_kitty_payload(header: &KittyHeader, b64_bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), GraphicsError> {
    let clean: Vec<u8> = b64_bytes.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut raw = base64::engine::general_purpose::STANDARD.decode(&clean)?;

    if header.compression == 'z' {
        let mut decoder = ZlibDecoder::new(raw.as_slice());
        let mut inflated = Vec::new();
        decoder
            .read_to_end(&mut inflated)
            .map_err(|e| GraphicsError::Decode(e.to_string()))?;
        raw = inflated;
    }

    match header.format {
        100 => decode_encoded_image(&raw),
        32 => {
            if header.width == 0 || header.height == 0 {
                return Err(GraphicsError::Protocol("missing s/v dimensions for RGBA".into()));
            }
            Ok((header.width, header.height, raw))
        }
        24 => {
            if header.width == 0 || header.height == 0 {
                return Err(GraphicsError::Protocol("missing s/v dimensions for RGB".into()));
            }
            let expected_rgb = (header.width as usize)
                .checked_mul(header.height as usize)
                .and_then(|n| n.checked_mul(3))
                .ok_or(GraphicsError::TooLarge(header.width, header.height))?;
            if raw.len() != expected_rgb {
                return Err(GraphicsError::Decode("RGB payload size mismatch".into()));
            }
            let mut rgba = Vec::with_capacity((header.width as usize) * (header.height as usize) * 4);
            for chunk in raw.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            Ok((header.width, header.height, rgba))
        }
        other => Err(GraphicsError::Protocol(format!("unsupported format f={other}"))),
    }
}

pub fn calc_cell_span(width: u32, height: u32, req_cols: u16, req_rows: u16, cell_px: [f32; 2]) -> (u16, u16) {
    let cw = cell_px[0].max(1.0);
    let ch = cell_px[1].max(1.0);
    match (req_cols, req_rows) {
        (c, r) if c > 0 && r > 0 => (c, r),
        (c, 0) if c > 0 => {
            let px_w = f32::from(c) * cw;
            let px_h = px_w * (height as f32 / width.max(1) as f32);
            (c, (px_h / ch).ceil().max(1.0) as u16)
        }
        (0, r) if r > 0 => {
            let px_h = f32::from(r) * ch;
            let px_w = px_h * (width as f32 / height.max(1) as f32);
            ((px_w / cw).ceil().max(1.0) as u16, r)
        }
        _ => (
            (width as f32 / cw).ceil().max(1.0) as u16,
            (height as f32 / ch).ceil().max(1.0) as u16,
        ),
    }
}

fn response_msg(quiet: u8, id: Option<u32>, err: Option<&str>) -> Option<Vec<u8>> {
    if quiet >= 2 {
        return None;
    }
    if err.is_none() && quiet >= 1 {
        return None;
    }
    let id_part = id.map(|v| format!("i={v};")).unwrap_or_default();
    let status = err.unwrap_or("OK");
    Some(format!("\x1b_G{id_part}{status}\x1b\\").into_bytes())
}
