use hobel::El;
use hobel_icons as icons;

use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{
    button, callout, card, form_field, icon_text_button, page, page_header, pick_field, BadgeTone, Tone,
};

pub fn login_editor_page(s: &State, ui: &Ui) -> El {
    let ed = &s.library.keys.login;
    let existing = ed.existing;
    let save = button("login-save", "Save", Tone::Primary, ui).on_press(|s: &mut State| s.save_login());
    let header = page_header(if existing.is_some() { "Edit login" } else { "New login" }, None, vec![save], ui);

    let key_label = ed
        .key_id
        .and_then(|id| s.vault.keys.iter().find(|k| k.id == id))
        .map_or_else(|| "No key".to_owned(), |k| k.label.clone());

    let mut body = Vec::new();
    if let Some(error) = &ed.error {
        body.push(callout(&icons::ALERT_CIRCLE, error.clone(), BadgeTone::Danger, ui));
    }
    body.push(
        card(ui)
            .child(
                form_field("login-label", "Name", &ed.label, ui, |s| &mut s.library.keys.login.label)
                    .placeholder("For example Work server")
                    .build(),
            )
            .child(
                form_field("login-user", "User name", &ed.username, ui, |s| &mut s.library.keys.login.username)
                    .mono()
                    .build(),
            )
            .child(
                form_field("login-pass", "Password", &ed.password, ui, |s| &mut s.library.keys.login.password)
                    .secret(|s| &mut s.library.keys.login.password)
                    .help("Leave it empty when a key signs you in.")
                    .build(),
            )
            .child(
                pick_field("login-key", "Key", key_label, Some(&icons::KEY), ui)
                    .on_press(|s: &mut State| s.pick_login_key()),
            ),
    );
    body.push(callout(
        &icons::INFO,
        "Choose this login in a host's settings. Hosts that share a login all sign in the same way.",
        BadgeTone::Neutral,
        ui,
    ));
    if let Some(id) = existing {
        body.push(
            icon_text_button("login-delete", &icons::TRASH_2, "Delete login", Tone::Danger, ui)
                .on_press(move |s: &mut State| s.delete_login(id)),
        );
    }
    page("login-editor", header, body, ui)
}
