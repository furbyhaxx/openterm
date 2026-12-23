//! Small pieces of the editors: a foldable section, theme previews and bare inputs.

use hobel::{col, el, row, text, El, TextEdit};
use hobel_icons as icons;
use hobel_kit::TextInput;
use openterm_core::{TerminalTheme, BUILTIN_THEMES};

use crate::state::hosts_ui::FormSection;
use crate::state::State;
use crate::theme::{hex, Ui};
use crate::views::ui::{icon_el, mono, pressable, pressable_on, section_label, ts, CONTROL_H, GUTTER, TOUCH};

/// A group of fields that stays open: a small heading over one surface.
pub fn section(title: &str, body: Vec<El>, ui: &Ui) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(section_label(title, ui))
        .child(crate::views::ui::card(ui).gap(14.0).children(body))
}

/// A group of fields that folds away. Closed, it shows `summary`: the values inside in one line.
/// `rows` are full-width rows such as switches, which bring their own padding.
pub fn foldable(
    which: FormSection,
    title: &str,
    summary: String,
    open: bool,
    body: Vec<El>,
    rows: Vec<El>,
    ui: &Ui,
) -> El {
    let mut copy = col().grow(1.0).min_w(0.0).gap(2.0).child(
        text(title.to_owned())
            .font(ts(15.0, 600.0))
            .color(ui.text)
            .truncate(),
    );
    if !open {
        copy = copy.child(text(summary.clone()).font(ts(13.0, 400.0)).color(ui.text_muted).truncate());
    }
    let header = pressable(
        row()
            .key(format!("he-sec/{}", which.key()))
            .w_full()
            .min_h(60.0)
            .px(GUTTER)
            .py(8.0)
            .gap(12.0)
            .items_center()
            .role("button")
            .expanded(open)
            .label(if open { title.to_owned() } else { format!("{title}, {summary}") }),
        ui,
    )
    .on_press(move |s: &mut State| s.toggle_form_section(which))
    .child(copy)
    .child(icon_el(
        if open { &icons::CHEVRON_UP } else { &icons::CHEVRON_DOWN },
        18.0,
        ui.text_subtle,
    ));
    let mut c = col().w_full().radius(14.0).fill(ui.surface).clip_soft(0.0).child(header);
    if open {
        let bottom = if rows.is_empty() { GUTTER } else { 6.0 };
        c = c
            .child(
                col()
                    .w_full()
                    .px(GUTTER)
                    .pt(4.0)
                    .pb(bottom)
                    .gap(14.0)
                    .children(body),
            )
            .children(rows);
    }
    c
}

/// A one-line input without its own caption, for rows of fields.
pub fn bare_input(
    key: String,
    label: &str,
    placeholder: &str,
    edit: &TextEdit,
    is_mono: bool,
    ui: &Ui,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    TextInput::new(edit)
        .label(label)
        .placeholder(placeholder)
        .width(None)
        .height(CONTROL_H)
        .text_style(if is_mono { mono(14.0, 400.0) } else { ts(15.0, 400.0) })
        .on_edit(access)
        .build(&ui.k)
        .key(key)
        .w_full()
}

/// A removable word such as a tag.
pub fn removable_chip(key: String, label: &str, remove_label: String, ui: &Ui) -> El {
    pressable_on(
            ui.surface_elevated,
        row()
            .key(key)
            .shrink()
            .min_h(TOUCH)
            .pl(14.0)
            .pr(10.0)
            .gap(8.0)
            .radius(22.0)
            .items_center()
            .label(remove_label.clone())
            .help(remove_label),
        ui,
    )
    .child(text(label.to_owned()).font(ts(13.5, 600.0)).color(ui.text))
    .child(icon_el(&icons::X, 14.0, ui.text_muted))
}

/// A row of terminal themes, each with a small preview, and "App default" in front.
pub fn theme_cards(
    key_prefix: &str,
    selected: Option<&str>,
    set: fn(&mut State, Option<String>),
    ui: &Ui,
) -> El {
    let mut cards = row().key(format!("{key_prefix}-cards")).w_full().gap(10.0).scroll_x();
    let none = el()
        .w_full()
        .h(46.0)
        .radius(8.0)
        .fill(ui.surface_elevated)
        .center()
        .child(icon_el(&icons::SETTINGS, 20.0, ui.text_muted));
    cards = cards.child(
        theme_card(format!("{key_prefix}/default"), "App default", selected.is_none(), none, ui)
            .on_press(move |s: &mut State| set(s, None)),
    );
    for theme in BUILTIN_THEMES {
        let id = theme.id;
        cards = cards.child(
            theme_card(format!("{key_prefix}/{id}"), theme.name, selected == Some(id), preview(theme), ui)
                .on_press(move |s: &mut State| set(s, Some(id.to_owned()))),
        );
    }
    cards
}

fn theme_card(key: String, name: &str, selected: bool, preview: El, ui: &Ui) -> El {
    let border = if selected { ui.accent } else { ui.border_subtle };
    pressable_on(
            ui.surface_elevated,
        col()
            .key(key)
            .w(116.0)
            .shrink()
            .padding(8.0)
            .gap(6.0)
            .radius(12.0)
            .border(if selected { 2.0 } else { 1.0 }, border)
            .role("radio")
            .checked(selected)
            .label(name.to_owned()),
        ui,
    )
    .child(preview)
    .child(
        text(name.to_owned())
            .font(ts(12.0, if selected { 700.0 } else { 500.0 }))
            .color(ui.text)
            .truncate(),
    )
}

/// A few terminal lines in the colours of `theme`.
fn preview(theme: &TerminalTheme) -> El {
    let mut dots = row().gap(4.0).items_center();
    for i in [1, 2, 3, 4, 5, 6] {
        dots = dots.child(el().size(8.0, 8.0).radius(4.0).fill(hex(theme.ansi[i])));
    }
    col()
        .w_full()
        .h(46.0)
        .px(8.0)
        .py(6.0)
        .gap(5.0)
        .radius(8.0)
        .fill(hex(theme.background))
        .child(text("~ $ ls").font(mono(10.0, 500.0)).color(hex(theme.foreground)))
        .child(dots)
}
