//! Building blocks shared by the import wizard steps.

use hobel::{col, el, icon, row, text, El};
use hobel_kit::glyphs;

use crate::state::State;
use crate::theme::{hexa, Palette};
use crate::views::ui::ts;

/// Height of every button and input box in the wizard, comfortably above the 44 pt minimum.
pub(super) const TOUCH: f32 = 48.0;

#[derive(Clone, Copy)]
pub(super) enum Tone {
    Primary,
    Secondary,
}

pub(super) fn button(key: &str, label: &str, tone: Tone, p: &Palette) -> El {
    let (fill, ink, border) = match tone {
        Tone::Primary => (p.accent, p.accent_text, p.accent),
        Tone::Secondary => (p.surface_elevated, p.text, p.border),
    };
    el().key(key.to_owned())
        .h(TOUCH)
        .px(18.0)
        .radius(12.0)
        .fill(fill)
        .border(1.0, border)
        .center()
        .label(label.to_owned())
        .child(text(label.to_owned()).font(ts(15.0, 700.0)).color(ink))
}

/// Gives a button its action, or greys it out and disables it.
pub(super) fn enable(button: El, enabled: bool, f: fn(&mut State)) -> El {
    if enabled {
        button.on_press(f)
    } else {
        button.opacity(0.4).disabled(true)
    }
}

pub(super) fn chip(key: &str, label: &str, active: bool, p: &Palette, f: fn(&mut State)) -> El {
    el().key(key.to_owned())
        .min_h(44.0)
        .px(16.0)
        .radius(22.0)
        .fill(if active { p.accent } else { p.surface_elevated })
        .border(1.0, if active { p.accent } else { p.border })
        .center()
        .label(label.to_owned())
        .on_press(f)
        .child(
            text(label.to_owned())
                .font(ts(14.0, 600.0))
                .color(if active { p.accent_text } else { p.text }),
        )
}

pub(super) fn card(p: &Palette) -> El {
    col()
        .w_full()
        .padding(16.0)
        .radius(16.0)
        .fill(p.surface)
        .border(1.0, p.border_subtle)
        .gap(12.0)
}

pub(super) fn section(title: &str, p: &Palette) -> El {
    text(title.to_owned()).font(ts(12.5, 700.0)).color(p.text_subtle)
}

/// A caption above an input box; the input's own padding makes the box a full touch target.
pub(super) fn field(label: &str, input: El, p: &Palette) -> El {
    col()
        .w_full()
        .gap(6.0)
        .child(text(label.to_owned()).font(ts(13.0, 600.0)).color(p.text_muted))
        .child(
            row()
                .w_full()
                .px(12.0)
                .items_center()
                .radius(10.0)
                .fill(p.bg)
                .border(1.0, p.border)
                .child(input.py(14.0)),
        )
}

/// A tappable row with a check box, a title, and an optional detail line.
pub(crate) fn check_row(
    key: impl Into<String>,
    on: bool,
    title: &str,
    detail: Option<String>,
    p: &Palette,
    toggle: impl Fn(&mut State) + 'static,
) -> El {
    let mark = el()
        .size(24.0, 24.0)
        .radius(7.0)
        .fill(if on { p.accent } else { hexa(0x000000, 0) })
        .border(1.5, if on { p.accent } else { p.text_subtle })
        .center()
        .a11y_hidden()
        .child(if on {
            icon(&glyphs::CHECK, 14.0).color(p.accent_text)
        } else {
            el()
        });
    let mut info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title.to_owned()).font(ts(15.0, 600.0)).color(p.text).wrap());
    if let Some(d) = detail {
        info = info.child(text(d).font(ts(13.0, 400.0)).color(p.text_muted).wrap());
    }
    row()
        .key(key)
        .w_full()
        .min_h(TOUCH)
        .py(8.0)
        .gap(12.0)
        .items_center()
        .role("checkbox")
        .checked(on)
        .label(title.to_owned())
        .on_press(toggle)
        .child(mark)
        .child(info)
}

pub(super) fn error_banner(msg: &str, p: &Palette) -> El {
    row()
        .key("iw-error")
        .w_full()
        .padding(12.0)
        .gap(10.0)
        .radius(12.0)
        .fill(hexa(0xF87171, 28))
        .border(1.0, p.danger)
        .items_start()
        .child(icon(&glyphs::CIRCLE_X, 20.0).color(p.danger))
        .child(
            text(msg.to_owned())
                .font(ts(14.0, 500.0))
                .color(p.text)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

pub(super) fn inline_error(msg: &str, p: &Palette) -> El {
    text(msg.to_owned())
        .font(ts(13.0, 500.0))
        .color(p.danger)
        .wrap()
}
