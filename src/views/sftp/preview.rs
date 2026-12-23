//! The page of one remote file: text to read and edit, a picture, or a note that it is
//! something to download.

use hobel::{col, el, El};
use hobel_icons as icons;

use crate::state::sftp_format::{octal, size_label};
use crate::state::sftp_state::{Preview, PreviewBody};
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{
    button, callout, empty_state, enabled, icon_button, mono, page, page_header, spinner, BadgeTone, Tone,
};

pub fn preview_page(s: &State, ui: &Ui) -> El {
    let Some(p) = s.files.preview.as_ref() else {
        return page("preview", page_header("File", None, Vec::new(), ui), Vec::new(), ui);
    };
    let mut actions = Vec::new();
    if matches!(p.body, PreviewBody::Text { editable: true, .. }) {
        let dirty = s.preview_dirty();
        let label = if p.saving { "Saving" } else { "Save" };
        actions.push(enabled(
            button("preview-save", label, Tone::Primary, ui).on_press(|s: &mut State| s.preview_save(false)),
            dirty && !p.saving,
        ));
    }
    actions.push(
        icon_button("preview-more", &icons::MORE_HORIZONTAL, "More actions for this file", ui)
            .on_press(|s: &mut State| s.preview_actions()),
    );
    let detail = p
        .stamp
        .as_ref()
        .map(|stamp| format!("{} · permissions {}", size_label(stamp.size), octal(p.mode)));
    page("preview", page_header(p.name.clone(), detail, actions, ui), [body(s, p, ui)], ui)
}

fn body(s: &State, p: &Preview, ui: &Ui) -> El {
    match &p.body {
        PreviewBody::Loading => col()
            .key("preview-loading")
            .w_full()
            .py(48.0)
            .center()
            .gap(12.0)
            .child(spinner(28.0, ui))
            .child(hobel::text("Opening the file…").font(crate::views::ui::ts(14.0, 400.0)).color(ui.text_muted)),
        PreviewBody::Failed(words) => empty_state(
            "preview-failed",
            &icons::ALERT_CIRCLE,
            "Couldn't open this file",
            format!("{}.", capitalise(words)),
            vec![button("preview-retry", "Try again", Tone::Primary, ui).on_press(|s: &mut State| s.preview_reload())],
            ui,
        ),
        PreviewBody::Binary(kind) => {
            let (host_id, path) = (p.host_id, p.path.clone());
            empty_state(
                "preview-binary",
                &icons::FILE,
                format!("{kind} can't be shown here"),
                "Download it to open it with another app on this device.",
                vec![button("preview-download", "Download", Tone::Primary, ui)
                    .on_press_tx(move |s: &mut State, tx| s.sftp_download_file_to_dialog(host_id, &path, tx))],
                ui,
            )
        }
        PreviewBody::Image(image) => {
            if let Some(error) = image.error() {
                return empty_state(
                    "preview-image-failed",
                    &icons::IMAGE,
                    "Can't show this picture",
                    format!("{error}."),
                    Vec::new(),
                    ui,
                );
            }
            if !image.is_ready() {
                return col().key("preview-loading").w_full().py(48.0).center().child(spinner(28.0, ui));
            }
            el().key("preview-image").w_full().radius(12.0).clip_soft(0.0).pixels(image.pixels())
        }
        PreviewBody::Text { editable, truncated, original } => {
            let mut out = col().key("preview-text").w_full().gap(12.0);
            if *truncated {
                out = out.child(callout(
                    &icons::INFO,
                    "Only the beginning of this large file is shown, so it can't be edited here. Download it to see all of it.",
                    BadgeTone::Warning,
                    ui,
                ));
            }
            let content = if *editable {
                hobel::text_input(&s.edits.sftp_editor, mono(13.5, 400.0))
                    .key("preview-editor")
                    .w_full()
                    .min_h(320.0)
                    .color(ui.text)
                    .label("File contents")
                    .placeholder("This file is empty.", ui.text_subtle)
                    .enter_inserts_newline()
                    .on_edit(|s: &mut State| &mut s.edits.sftp_editor)
            } else {
                hobel::text(original.clone())
                    .font(mono(13.5, 400.0))
                    .color(ui.text)
                    .wrap_anywhere()
                    .w_full()
            };
            out.child(col().w_full().padding(12.0).radius(12.0).fill(ui.surface).child(content))
        }
    }
}

fn capitalise(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
