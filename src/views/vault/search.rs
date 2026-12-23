//! The one field that searches hosts and connects to an address.

use hobel::{row, text_input, El, TextEdit};
use hobel_icons as icons;

use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{icon_button, icon_el, ts, CONTROL_H};

/// Search and quick connect. Enter runs the first row under it.
///
/// Built from the bare editor, with room to tap above and below it, because the kit's text input
/// draws its editor and clear button smaller than a finger.
pub fn search_field(s: &State, key: &str, ui: &Ui) -> El {
    let edit = &s.hosts_ui.query;
    let mut field = row()
        .key(format!("{key}-field"))
        .w_full()
        .h(CONTROL_H)
        .pl(14.0)
        .pr(4.0)
        .gap(10.0)
        .items_center()
        .radius(12.0)
        .fill(ui.surface)
        .border(1.0, ui.border_subtle)
        .child(icon_el(&icons::SEARCH, 18.0, ui.text_subtle))
        .child(
            text_input(edit, ts(15.0, 400.0))
                .key(key)
                .grow(1.0)
                .min_w(0.0)
                .color(ui.text)
                .label("Search hosts or connect")
                .placeholder("Search hosts or type user@host", ui.text_subtle)
                .single_line()
                .hit_outset_sides(0.0, 14.0, 0.0, 14.0)
                .on_edit(|s: &mut State| &mut s.hosts_ui.query)
                .on_submit(|s: &mut State, tx| s.run_first_row(tx)),
        );
    if !edit.text.is_empty() {
        field = field.child(
            icon_button(format!("{key}-clear"), &icons::X, "Clear search", ui)
                .on_press(|s: &mut State| s.hosts_ui.query = TextEdit::default()),
        );
    }
    field
}
