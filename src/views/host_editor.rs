//! The host editor: a full-screen page on phones, the content pane on wide windows.

mod fields;
mod more;
pub(crate) mod parts;

use chrono::{DateTime, Utc};
use hobel::El;

use crate::state::hosts_ui::HostFormErrors;
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{button, fact, group, page, page_header, Tone};

pub fn host_editor_page(s: &State, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let errors = if form.tried_save { form.errors() } else { HostFormErrors::default() };
    let existing = form
        .existing
        .and_then(|id| s.vault.hosts.iter().find(|h| h.id == id));
    let (title, detail) = match existing {
        Some(h) => ("Edit host", Some(h.label.clone())),
        None => ("New host", None),
    };
    let header = page_header(
        title,
        detail,
        vec![button("he-save", "Save", Tone::Primary, ui).on_press_tx(|s: &mut State, tx| s.save_host(false, tx))],
        ui,
    );
    let mut body = vec![
        fields::address(s, &errors, ui),
        fields::sign_in(s, ui),
        fields::organise(s, ui),
        more::connection(s, &errors, ui),
        more::terminal(s, ui),
        more::files(s, ui),
        more::environment(s, &errors, ui),
        more::notes(s, ui),
    ];
    if let Some(h) = existing {
        let last = h.last_connected_at.map_or_else(|| "Never".to_owned(), ago);
        body.push(group([fact("Last connected", last, false, ui)], ui));
    }
    body.push(
        button("he-save-connect", "Save and connect", Tone::Neutral, ui)
            .w_full()
            .on_press_tx(|s: &mut State, tx| s.save_host(true, tx)),
    );
    if existing.is_some() {
        body.push(
            button("he-delete", "Delete host", Tone::Danger, ui)
                .w_full()
                .on_press(|s: &mut State| s.delete_edited_host()),
        );
    }
    page("host-editor", header, body, ui)
}

/// "3 hours ago", for when something last happened.
pub(crate) fn ago(at: DateTime<Utc>) -> String {
    let secs = (Utc::now() - at).num_seconds().max(0);
    let unit = |n: i64, what: &str| if n == 1 { format!("1 {what} ago") } else { format!("{n} {what}s ago") };
    match secs {
        0..=59 => "Just now".to_owned(),
        60..=3599 => unit(secs / 60, "minute"),
        3600..=86_399 => unit(secs / 3600, "hour"),
        _ => unit(secs / 86_400, "day"),
    }
}
