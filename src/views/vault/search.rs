//! The one field that searches hosts and connects to an address.

use hobel::El;

use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::SearchField;

/// Search and quick connect. Enter runs the first row under it.
pub fn search_field(s: &State, key: &str, ui: &Ui) -> El {
    SearchField::new(key, "Search hosts or type user@host", &s.hosts_ui.query, |s| &mut s.hosts_ui.query)
        .submit(State::run_first_row)
        .build(ui)
}
