//! The page that lists every upload and download with its progress, reason and way to retry.

use std::fmt::Write as _;

use hobel::{col, el, row, text, El};
use hobel_icons as icons;
use openterm_ssh::{TransferDirection, TransferStatus};

use super::rows::progress_block;
use crate::state::sftp_format::size_label;
use crate::state::sftp_state::TransferProgress;
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{
    badge, button, empty_state, group, icon_button, icon_tile, list_row, mono, page, page_header, section_label,
    ts, BadgeTone, Tone,
};

pub fn transfers_page(s: &State, ui: &Ui) -> El {
    let active: Vec<&TransferProgress> = s.transfers.iter().filter(|t| t.is_active()).collect();
    let finished: Vec<&TransferProgress> = s.transfers.iter().filter(|t| !t.is_active()).collect();
    let detail = match active.len() {
        0 => None,
        n => Some(format!("{n} running or waiting")),
    };
    let mut body = Vec::new();
    if s.transfers.is_empty() {
        body.push(empty_state(
            "transfers-empty",
            &icons::ARROW_UP_DOWN,
            "No transfers yet",
            "Uploads and downloads show up here with their progress, and can be tried again if they fail.",
            Vec::new(),
            ui,
        ));
    }
    if !active.is_empty() {
        let cancel_all = (active.len() > 1).then(|| {
            button("transfers-cancel-all", "Cancel all", Tone::Quiet, ui)
                .on_press(|s: &mut State| s.transfers_cancel_all())
        });
        body.push(section_with("In progress", &active, cancel_all, ui));
    }
    if !finished.is_empty() {
        let clear = button("transfers-clear", "Clear finished", Tone::Quiet, ui)
            .on_press(|s: &mut State| s.transfers_clear_finished());
        body.push(section_with("Finished", &finished, Some(clear), ui));
    }
    page("transfers", page_header("Transfers", detail, Vec::new(), ui), body, ui)
}

fn section_with(title: &str, items: &[&TransferProgress], action: Option<El>, ui: &Ui) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(el().grow(1.0).min_w(0.0).child(section_label(title, ui)))
                .children(action),
        )
        .child(group(items.iter().map(|t| transfer_row(t, ui)), ui))
}

fn status_badge(t: &TransferProgress, ui: &Ui) -> El {
    match &t.status {
        TransferStatus::Queued => badge(Some(&icons::LOADER_2), "Waiting", BadgeTone::Neutral, ui),
        TransferStatus::Running => badge(None, "Running", BadgeTone::Accent, ui),
        TransferStatus::Done => badge(Some(&icons::CHECK_CIRCLE_2), "Done", BadgeTone::Success, ui),
        TransferStatus::Failed(_) => badge(Some(&icons::ALERT_CIRCLE), "Failed", BadgeTone::Danger, ui),
        TransferStatus::Cancelled => badge(Some(&icons::X), "Cancelled", BadgeTone::Neutral, ui),
    }
}

fn transfer_row(t: &TransferProgress, ui: &Ui) -> El {
    let id = t.id;
    let upload = t.direction == TransferDirection::Upload;
    let glyph = match (t.is_dir, upload) {
        (true, _) => &icons::FOLDER,
        (false, true) => &icons::UPLOAD,
        (false, false) => &icons::DOWNLOAD,
    };
    let place = format!("{} · {}", t.host_label, t.remote_dir);
    let mut detail = col().w_full().gap(6.0).child(
        text(place).font(mono(12.0, 400.0)).color(ui.text_muted).truncate(),
    );
    detail = match &t.status {
        TransferStatus::Queued | TransferStatus::Running => detail.child(progress_block(t, ui)),
        TransferStatus::Failed(why) => detail.child(
            text(format!("{}{}", capital(why), if why.ends_with('.') { "" } else { "." }))
                .font(ts(13.0, 400.0))
                .color(ui.danger)
                .wrap(),
        ),
        TransferStatus::Done => {
            let mut line = size_label(t.update.bytes_done);
            if t.skipped > 0 {
                let _ = write!(line, " · {} skipped because the name was taken", t.skipped);
            }
            detail.child(text(line).font(ts(13.0, 400.0)).color(ui.text_muted).truncate())
        }
        TransferStatus::Cancelled => {
            let note = if t.leftovers > 0 {
                format!("Stopped. {} temporary files stay on the server.", t.leftovers)
            } else {
                "Stopped.".to_owned()
            };
            detail.child(text(note).font(ts(13.0, 400.0)).color(ui.text_muted).wrap())
        }
    };
    let mut line = list_row(format!("transfer/{id}"), t.name.clone(), ui)
        .leading(icon_tile(glyph, if matches!(t.status, TransferStatus::Failed(_)) { ui.danger } else { ui.accent }, ui))
        .badge(status_badge(t, ui))
        .detail_el(detail);
    if t.is_active() {
        line = line.trailing(
            icon_button(format!("transfer-cancel/{id}"), &icons::X, format!("Cancel {}", t.name), ui)
                .on_press(move |s: &mut State| s.transfer_cancel(id)),
        );
    } else if matches!(t.status, TransferStatus::Failed(_) | TransferStatus::Cancelled) {
        line = line.trailing(
            icon_button(format!("transfer-retry/{id}"), &icons::REPEAT, format!("Try {} again", t.name), ui)
                .on_press(move |s: &mut State| s.transfer_retry(id)),
        );
    }
    line.build_static()
}

fn capital(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
