//! The small cards that float over the terminal: selection actions, a tapped link's choice and
//! the paste confirmation. One card style and one placement rule for all of them.

use hobel::{col, el, row, text, El, Tx};

use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::ts;

/// Height of a row of buttons.
pub const BUTTON_HEIGHT: f32 = 48.0;
/// Gap kept between a card and the edge of the terminal or the text it points at.
pub const GAP: f32 = 8.0;
const BUTTON_FONT: f32 = 14.0;
const RADIUS: f32 = 12.0;

/// Where a card of `size` goes: centred on `x`, above `top` when it fits there and else below
/// `bottom`, kept inside `bounds`.
pub fn place(x: f32, top: f32, bottom: f32, size: (f32, f32), bounds: (f32, f32)) -> (f32, f32) {
    let above = top - size.1 - GAP;
    let y = if above >= 0.0 { above } else { bottom + GAP };
    let x = (x - size.0 / 2.0).clamp(GAP, (bounds.0 - size.0 - GAP).max(GAP));
    (x, y.clamp(0.0, (bounds.1 - size.1).max(0.0)))
}

/// An empty card at `at`, `width` wide, that stacks its children.
pub fn card(key: String, at: (f32, f32), width: f32, p: &Palette) -> El {
    col()
        .key(key)
        .absolute(at.0, at.1)
        .w(width)
        .radius(RADIUS)
        .clip_soft(0.0)
        .fill(p.surface_elevated)
        .border(1.0, p.border)
}

/// A row of equally wide buttons with hairlines between them.
pub fn buttons(items: Vec<El>, p: &Palette) -> El {
    let mut out = row().w_full().h(BUTTON_HEIGHT);
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out = out.child(el().w(1.0).h_full().fill(p.border));
        }
        out = out.child(item);
    }
    out
}

/// One button of a card.
pub fn button(key: String, label: &'static str, p: &Palette, on_press: impl Fn(&mut State, &mut Tx) + 'static) -> El {
    row()
        .key(key)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .items_center()
        .justify_center()
        .press_fill(p.surface_pressed)
        .on_press_tx(on_press)
        .label(label)
        .child(text(label).font(ts(BUTTON_FONT, 600.0)).color(p.text))
}
