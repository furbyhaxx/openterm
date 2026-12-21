pub mod iterm2;
pub mod kitty;
pub mod sixel;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use thiserror::Error;

pub const DEFAULT_MAX_IMAGES: usize = 64;
pub const DEFAULT_MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_IMAGE_DIM: u32 = 4096;

#[derive(Debug, Error)]
pub enum GraphicsError {
    #[error("invalid base64 payload: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("image decode error: {0}")]
    Decode(String),
    #[error("image dimensions exceed limit: {0}x{1}")]
    TooLarge(u32, u32),
    #[error("malformed protocol payload: {0}")]
    Protocol(String),
}

#[derive(Clone, Debug)]
pub struct DecodedImage {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8 pixel buffer (`width * height * 4`).
    pub rgba: Arc<[u8]>,
    pub generation: u64,
}

impl DecodedImage {
    pub fn byte_len(&self) -> usize {
        self.rgba.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSizeSpec {
    Auto,
    Cells(u16),
    Pixels(u32),
    Percent(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImagePlacement {
    pub placement_id: u32,
    pub image_id: u32,
    /// Absolute terminal line (matches scrollback-independent line index: 0 = top of visible when no scrollback).
    pub abs_line: i32,
    pub col: usize,
    pub cols: u16,
    pub rows: u16,
    pub width_spec: ImageSizeSpec,
    pub height_spec: ImageSizeSpec,
    pub preserve_aspect: bool,
    /// Negative values render below text, >= 0 render above text.
    pub z_index: i32,
}

/// Bounded in-memory image store keyed by image ID with LRU/FIFO eviction.
pub struct ImageStore {
    max_entries: usize,
    max_bytes: usize,
    total_bytes: usize,
    next_id: u32,
    next_generation: u64,
    next_placement_id: u32,
    images: HashMap<u32, DecodedImage>,
    order: VecDeque<u32>,
    placements: Vec<ImagePlacement>,
}

impl Default for ImageStore {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_IMAGES, DEFAULT_MAX_BYTES)
    }
}

impl ImageStore {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(1024 * 1024),
            total_bytes: 0,
            next_id: 1,
            next_generation: 1,
            next_placement_id: 1,
            images: HashMap::new(),
            order: VecDeque::new(),
            placements: Vec::new(),
        }
    }

    pub fn set_max_bytes(&mut self, max_bytes: usize) {
        self.max_bytes = max_bytes.max(1024 * 1024);
        self.evict();
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    pub fn insert(&mut self, preferred_id: Option<u32>, width: u32, height: u32, rgba: Vec<u8>) -> Result<u32, GraphicsError> {
        if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
            return Err(GraphicsError::TooLarge(width, height));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or(GraphicsError::TooLarge(width, height))?;
        if rgba.len() != expected {
            return Err(GraphicsError::Decode(format!(
                "RGBA buffer mismatch: got {}, expected {expected}",
                rgba.len()
            )));
        }

        let id = preferred_id.filter(|&v| v > 0).unwrap_or_else(|| self.alloc_id());
        if let Some(old) = self.images.remove(&id) {
            self.total_bytes = self.total_bytes.saturating_sub(old.byte_len());
            self.order.retain(|&x| x != id);
        }
        let generation = self.next_generation;
        self.next_generation += 1;
        self.total_bytes += expected;
        self.images.insert(
            id,
            DecodedImage {
                id,
                width,
                height,
                rgba: Arc::from(rgba),
                generation,
            },
        );
        self.order.push_back(id);
        self.evict();
        Ok(id)
    }

    pub fn place(&mut self, mut placement: ImagePlacement) {
        if placement.placement_id == 0 {
            placement.placement_id = self.next_placement_id;
            self.next_placement_id = self.next_placement_id.wrapping_add(1).max(1);
        }
        self.placements.retain(|p| p.placement_id != placement.placement_id);
        self.placements.push(placement);
        if self.placements.len() > self.max_entries * 4 {
            let overflow = self.placements.len() - self.max_entries * 4;
            self.placements.drain(..overflow);
        }
    }

    pub fn delete_all(&mut self) {
        self.images.clear();
        self.order.clear();
        self.placements.clear();
        self.total_bytes = 0;
    }

    pub fn delete_image(&mut self, id: u32) {
        if let Some(old) = self.images.remove(&id) {
            self.total_bytes = self.total_bytes.saturating_sub(old.byte_len());
        }
        self.order.retain(|&x| x != id);
        self.placements.retain(|p| p.image_id != id);
    }

    pub fn delete_placements_at_line(&mut self, abs_line: i32) {
        self.placements.retain(|p| p.abs_line != abs_line);
    }

    pub fn delete_visible_placements(&mut self, top_abs_line: i32, bottom_abs_line: i32) {
        self.placements
            .retain(|p| p.abs_line + i32::from(p.rows.max(1)) <= top_abs_line || p.abs_line > bottom_abs_line);
    }

    /// Shifts all stored placements vertically when terminal lines scroll into history.
    pub fn shift_all_lines(&mut self, delta: i32) {
        if delta == 0 {
            return;
        }
        for p in &mut self.placements {
            p.abs_line += delta;
        }
    }
    pub fn get(&self, id: u32) -> Option<&DecodedImage> {
        self.images.get(&id)
    }

    pub fn placements(&self) -> &[ImagePlacement] {
        &self.placements
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    pub fn len(&self) -> usize {
        self.images.len()
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    fn evict(&mut self) {
        while self.images.len() > self.max_entries || self.total_bytes > self.max_bytes {
            let Some(oldest_id) = self.order.pop_front() else {
                break;
            };
            if let Some(old) = self.images.remove(&oldest_id) {
                self.total_bytes = self.total_bytes.saturating_sub(old.byte_len());
            }
            self.placements.retain(|p| p.image_id != oldest_id);
        }
    }
}

pub fn decode_encoded_image(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), GraphicsError> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| GraphicsError::Decode(e.to_string()))?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return Err(GraphicsError::TooLarge(w, h));
    }
    let rgba = img.to_rgba8();
    Ok((w, h, rgba.into_raw()))
}
