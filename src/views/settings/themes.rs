//! Terminal colours: the picker page and the previews that show a theme as the terminal paints it.

use hobel::{col, el, icon, row, text, El};
use hobel_icons as icons;
use openterm_core::{find_theme, TerminalTheme, BUILTIN_THEMES};

use crate::state::State;
use crate::theme::{hex, Ui};
use crate::views::ui::{badge, mono, page as page_frame, page_header, pressable_on, ts, BadgeTone};

/// A line of a shell prompt in the theme's colours, in the terminal's font.
pub fn sample_line(t: &TerminalTheme, size: f32) -> El {
    let part = |s: &str, c: u32| text(s.to_owned()).font(mono(size, 500.0)).color(hex(c));
    row()
        .w_full()
        .items_center()
        .clip_soft(0.0)
        .child(part("user@host", t.ansi[2]))
        .child(part(":", t.foreground))
        .child(part("~", t.ansi[4]))
        .child(part("$ ls -la", t.foreground))
        .child(el().w(size * 0.6).h(size * 1.2).ml(2.0).fill(hex(t.cursor)).shrink())
}

/// The 16 palette colours as two rows of squares.
fn swatches(t: &TerminalTheme) -> El {
    let mut c = col().gap(4.0);
    for half in t.ansi.chunks(8) {
        let mut r = row().gap(4.0);
        for &colour in half {
            r = r.child(
                el().size(20.0, 20.0)
                    .radius(5.0)
                    .fill(hex(colour))
                    .border(1.0, hex(t.foreground).alpha(0.18))
                    .shrink(),
            );
        }
        c = c.child(r);
    }
    c
}

/// The prompt line on the theme's background, the way the font size setting shows it.
pub fn sample_block(t: &TerminalTheme, size: f32) -> El {
    col()
        .w_full()
        .px(14.0)
        .py(12.0)
        .radius(10.0)
        .fill(hex(t.background))
        .clip_soft(0.0)
        .a11y_hidden()
        .child(sample_line(t, size))
}

/// The full preview: prompt line and all 16 colours.
fn preview(t: &TerminalTheme) -> El {
    col()
        .w_full()
        .padding(12.0)
        .gap(10.0)
        .radius(10.0)
        .fill(hex(t.background))
        .clip_soft(0.0)
        .a11y_hidden()
        .child(sample_line(t, 13.0))
        .child(swatches(t))
}

/// A few colours of the theme in a small square, for rows that name it.
pub fn dots(t: &TerminalTheme) -> El {
    el().size(40.0, 40.0)
        .shrink()
        .radius(11.0)
        .fill(hex(t.background))
        .padding(8.0)
        .a11y_hidden()
        .child(
            col()
                .gap(4.0)
                .child(el().w(24.0).h(5.0).radius(2.5).fill(hex(t.ansi[2])))
                .child(el().w(16.0).h(5.0).radius(2.5).fill(hex(t.foreground)))
                .child(el().w(20.0).h(5.0).radius(2.5).fill(hex(t.ansi[4]))),
        )
}

fn theme_card(t: &'static TerminalTheme, selected: bool, ui: &Ui) -> El {
    let tone = if t.is_light { BadgeTone::Warning } else { BadgeTone::Neutral };
    let mut head = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .a11y_hidden()
        .child(text(t.name).font(ts(15.0, 600.0)).color(ui.text).truncate().shrink())
        .child(badge(None, if t.is_light { "Light" } else { "Dark" }, tone, ui))
        .child(el().grow(1.0));
    if selected {
        head = head.child(icon(&icons::CHECK, 20.0).color(ui.accent));
    }
    let id = t.id;
    let mut card = pressable_on(
            ui.surface,
        col()
            .key(format!("theme/{id}"))
            .w_full()
            .padding(12.0)
            .gap(10.0)
            .radius(14.0)
            .role("radio")
            .checked(selected)
            .label(t.name),
        ui,
    )
    .on_press(move |s: &mut State| s.edit_settings(|a| a.terminal_theme_id = id.to_owned()))
    .child(head)
    .child(preview(t));
    if selected {
        card = card.border(2.0, ui.accent);
    }
    card
}

pub fn page(s: &State, ui: &Ui) -> El {
    let current = find_theme(&s.vault.settings.terminal_theme_id);
    let cards = BUILTIN_THEMES.iter().map(|t| theme_card(t, t.id == current.id, ui));
    page_frame(
        "terminal-themes",
        page_header("Terminal theme", Some(current.name.to_owned()), Vec::new(), ui),
        cards,
        ui,
    )
}
