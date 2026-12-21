use hobel::{color::srgb_decode, text_input, Color, El, ScrollSpec, TextEdit, TextStyle};

use crate::state::State;
use crate::theme::Palette;

pub fn rgb(hex: u32) -> Color {
    let r = srgb_decode(((hex >> 16) & 0xFF) as f32 / 255.0);
    let g = srgb_decode(((hex >> 8) & 0xFF) as f32 / 255.0);
    let b = srgb_decode((hex & 0xFF) as f32 / 255.0);
    Color { r, g, b, a: 1.0 }
}

pub fn rgba(hex: u32, alpha_u8: u8) -> Color {
    rgb(hex).alpha(f32::from(alpha_u8) / 255.0)
}

pub const fn ts(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub fn mono(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).mono()
}

pub fn border_top(el: El, w: f32, c: Color) -> El {
    el.border_sides([w, 0.0, 0.0, 0.0], c)
}

pub fn border_bottom(el: El, w: f32, c: Color) -> El {
    el.border_sides([0.0, 0.0, w, 0.0], c)
}

pub fn pad_edges(el: El, t: f32, r: f32, b: f32, l: f32) -> El {
    el.pt(t).pr(r).pb(b).pl(l)
}

pub fn vscroll(el: El) -> El {
    el.scroll(ScrollSpec::default())
}

pub fn single_input(
    key: impl Into<String>,
    edit: &TextEdit,
    placeholder: impl Into<String>,
    p: &Palette,
    secure: bool,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    let ph = placeholder.into();
    let mut e = text_input(edit, ts(13.5, 400.0))
        .key(key)
        .w_full()
        .color(p.text)
        .label(ph.clone())
        .placeholder(ph, p.text_subtle)
        .single_line()
        .on_edit(access);
    if secure {
        e = e.secure();
    }
    e
}
