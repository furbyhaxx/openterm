//! Small parts the Keychain, Snippets, Forwards and Logs screens share.

use hobel::{col, row, text, El, ScrollSpec, TextEdit};
use hobel_icons as icons;
use hobel_kit::TextInput;

use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{icon_button, mono, ts, CONTROL_H, GUTTER};

/// A one-line field with a magnifier and a clear button.
pub fn search_input(
    placeholder: &str,
    edit: &TextEdit,
    ui: &Ui,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> TextInput {
    let _ = ui;
    TextInput::new(edit)
        .label(placeholder)
        .placeholder(placeholder)
        .width(None)
        .height(CONTROL_H)
        .leading_icon(&icons::SEARCH)
        .clear_button()
        .on_edit(access)
}

pub fn search_field(
    key: &str,
    placeholder: &str,
    edit: &TextEdit,
    ui: &Ui,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    search_input(placeholder, edit, ui, access)
        .build(&ui.k)
        .key(key.to_owned())
        .w_full()
}

/// The three dots at the end of a row.
pub fn more_button(key: impl Into<String>, label: impl Into<String>, ui: &Ui) -> El {
    icon_button(key, &icons::MORE_HORIZONTAL, label, ui)
}

/// A labelled fact on a detail page with buttons at its end.
pub fn fact_row(label: &str, value: &str, is_mono: bool, trailing: Vec<El>, ui: &Ui) -> El {
    let style = if is_mono { mono(13.0, 400.0) } else { ts(14.5, 400.0) };
    row()
        .w_full()
        .pl(GUTTER)
        .pr(8.0)
        .py(8.0)
        .gap(6.0)
        .items_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text(label.to_owned()).font(ts(12.5, 600.0)).color(ui.text_muted))
                .child(text(value.to_owned()).font(style).color(ui.text).wrap_anywhere()),
        )
        .children(trailing)
}

/// A labelled multi-line field in a monospace face, for scripts and keys.
pub fn mono_area(
    key: &str,
    label: &str,
    placeholder: &str,
    edit: &TextEdit,
    rows: usize,
    ui: &Ui,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    const LINE: f32 = 20.0;
    let editor = hobel::text_input(edit, mono(13.5, 400.0))
        .key(key.to_owned())
        .w_full()
        .min_h(rows as f32 * LINE)
        .wrap_anywhere()
        .color(ui.text)
        .label(label.to_owned())
        .placeholder(placeholder.to_owned(), ui.text_subtle)
        .on_edit(access);
    col()
        .key(format!("{key}-field"))
        .w_full()
        .gap(6.0)
        .child(text(label.to_owned()).font(ts(13.0, 600.0)).color(ui.text_muted).a11y_hidden())
        .child(
            col()
                .w_full()
                .max_h(rows as f32 * LINE * 2.0 + 24.0)
                .px(12.0)
                .py(10.0)
                .radius(10.0)
                .fill(ui.surface_elevated)
                .border(if edit.focused { 2.0 } else { 1.0 }, if edit.focused { ui.accent } else { ui.border })
                .scroll(ScrollSpec::default())
                .child(editor),
        )
}
