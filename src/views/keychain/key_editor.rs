use hobel::El;
use hobel_icons as icons;

use crate::state::library_ui::{key_kind_note, KeyMode};
use crate::state::State;
use crate::theme::Ui;
use crate::views::library_parts::mono_area;
use crate::views::ui::{
    button, callout, card, choice_row, enabled, form_field, group, icon_text_button, page, page_header,
    pick_field, ts, BadgeTone, Tone,
};
use hobel::text;

pub fn key_editor_page(s: &State, ui: &Ui) -> El {
    let ed = &s.library.keys.editor;
    let generate = ed.mode == KeyMode::Generate;
    let label = if ed.busy {
        "Working…"
    } else if generate {
        "Generate"
    } else {
        "Import"
    };
    let save = enabled(button("key-save", label, Tone::Primary, ui), !ed.busy)
        .on_press(|s: &mut State| s.save_key_editor());
    let header = page_header(if generate { "New key" } else { "Import key" }, None, vec![save], ui);

    let mut body = Vec::new();
    if let Some(error) = &ed.error {
        body.push(callout(&icons::ALERT_CIRCLE, error.clone(), BadgeTone::Danger, ui));
    }
    body.push(group(
        [choice_row(
            "Source",
            None,
            &["Generate", "Import"],
            usize::from(!generate),
            ui,
            |s, i, _| {
                let editor = &mut s.library.keys.editor;
                editor.mode = if i == 0 { KeyMode::Generate } else { KeyMode::Import };
                editor.error = None;
            },
        )],
        ui,
    ));

    let mut fields = card(ui).child(
        form_field("key-label", "Name", &ed.label, ui, |s| &mut s.library.keys.editor.label)
            .placeholder(if generate { "For example Pixel 10" } else { "Name this key" })
            .build(),
    );
    if generate {
        fields = fields
            .child(
                pick_field("key-kind", "Type", ed.kind.label(), Some(&icons::KEY), ui)
                    .on_press(|s: &mut State| s.pick_key_kind()),
            )
            .child(
                text(key_kind_note(ed.kind))
                    .font(ts(13.0, 400.0))
                    .color(ui.text_muted)
                    .wrap(),
            );
        body.push(fields);
        body.push(callout(
            &icons::INFO,
            "The private key stays in your encrypted vault. Install the public key on a server to sign in with it.",
            BadgeTone::Accent,
            ui,
        ));
    } else {
        fields = fields
            .child(mono_area(
                "key-pem",
                "Private key",
                "-----BEGIN OPENSSH PRIVATE KEY-----",
                &ed.pem,
                6,
                ui,
                |s| &mut s.library.keys.editor.pem,
            ))
            .child(
                hobel::row()
                    .w_full()
                    .gap(10.0)
                    .child(
                        icon_text_button("key-file", &icons::FILE_PLUS, "Choose file", Tone::Neutral, ui)
                            .grow(1.0)
                            .on_press_tx(|s: &mut State, tx| s.pick_key_file(tx)),
                    )
                    .child(
                        icon_text_button("key-paste", &icons::CLIPBOARD, "Paste", Tone::Neutral, ui)
                            .grow(1.0)
                            .on_press_tx(|s: &mut State, tx| s.read_key_from_clipboard(tx)),
                    ),
            );
        if ed.asks_passphrase() {
            fields = fields.child(
                form_field("key-pass", "Passphrase", &ed.passphrase, ui, |s| &mut s.library.keys.editor.passphrase)
                    .secret(|s| &mut s.library.keys.editor.passphrase)
                    .help("This key is protected. OpenTerm keeps the passphrase in your encrypted vault so it can sign in for you.")
                    .error(ed.passphrase_error.clone())
                    .build(),
            );
        }
        body.push(fields);
    }
    page("key-editor", header, body, ui)
}
