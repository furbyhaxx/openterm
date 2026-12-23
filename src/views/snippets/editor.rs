use hobel::{col, row, text, El};
use hobel_icons as icons;
use openterm_core::extract_variables;

use crate::state::State;
use crate::theme::Ui;
use crate::views::library_parts::mono_area;
use crate::views::ui::{
    badge, button, callout, card, form_field, icon_text_button, page, page_header, pick_field, ts, BadgeTone,
    Tone,
};

pub fn snippet_editor_page(s: &State, ui: &Ui) -> El {
    let ed = &s.library.snippets.editor;
    let existing = ed.existing;
    let save = button("snippet-save", "Save", Tone::Primary, ui).on_press(|s: &mut State| s.save_snippet());
    let header = page_header(if existing.is_some() { "Edit snippet" } else { "New snippet" }, None, vec![save], ui);

    let mut body = Vec::new();
    if let Some(error) = &ed.error {
        body.push(callout(&icons::ALERT_CIRCLE, error.clone(), BadgeTone::Danger, ui));
    }
    body.push(
        card(ui)
            .child(
                form_field("snippet-label", "Name", &ed.label, ui, |s| &mut s.library.snippets.editor.label)
                    .placeholder("For example Restart nginx")
                    .build(),
            )
            .child(mono_area(
                "snippet-script",
                "Script",
                "sudo systemctl restart {{service}}",
                &ed.script,
                8,
                ui,
                |s| &mut s.library.snippets.editor.script,
            ))
            .child(variables(&ed.script.text, ui)),
    );
    body.push(
        card(ui)
            .child(
                pick_field(
                    "snippet-folder",
                    "Folder",
                    ed.folder.clone().unwrap_or_else(|| "No folder".to_owned()),
                    Some(&icons::FOLDER),
                    ui,
                )
                .on_press(|s: &mut State| s.pick_snippet_folder()),
            )
            .child(
                form_field("snippet-tags", "Tags", &ed.tags, ui, |s| &mut s.library.snippets.editor.tags)
                    .help("Separate tags with commas.")
                    .build(),
            ),
    );
    if let Some(id) = existing {
        body.push(
            icon_text_button("snippet-delete", &icons::TRASH_2, "Delete snippet", Tone::Danger, ui)
                .on_press(move |s: &mut State| s.delete_snippet(id)),
        );
    }
    page("snippet-editor", header, body, ui)
}

/// The `{{variables}}` found in the script, live.
fn variables(script: &str, ui: &Ui) -> El {
    let vars = extract_variables(script);
    if vars.is_empty() {
        return text("Put a word in double braces, such as {{host}}, to be asked for it each time you run the snippet.")
            .key("snippet-vars-none")
            .font(ts(13.0, 400.0))
            .color(ui.text_muted)
            .wrap();
    }
    col()
        .key("snippet-vars")
        .w_full()
        .gap(8.0)
        .child(
            text(if vars.len() == 1 {
                "You are asked for 1 value when you run it:".to_owned()
            } else {
                format!("You are asked for {} values when you run it:", vars.len())
            })
            .font(ts(13.0, 400.0))
            .color(ui.text_muted)
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .flex_wrap()
                .children(vars.into_iter().map(|v| badge(None, format!("{{{{{v}}}}}"), BadgeTone::Accent, ui))),
        )
}
