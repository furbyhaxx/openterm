//! The strip above the screen that says a new version is ready.

use hobel::{col, row, text, El};
use hobel_icons as icons;

use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{button, icon_el, ts, Tone};

/// The banner for the staged update, or nothing when there is none worth showing.
pub fn update_banner(s: &State, ui: &Ui) -> Option<El> {
    let (release, _) = s.updater.ready_release()?;
    if s.on_about_page(ui.wide) {
        return None;
    }
    let blocked = s.updater.staged.as_ref().is_some_and(|u| u.permission_needed);
    let (title, detail) = if blocked {
        (
            "Allow installs, then tap Update".to_owned(),
            "Android needs your OK in OpenTerm's settings.".to_owned(),
        )
    } else {
        ("Update ready".to_owned(), format!("OpenTerm {}", release.version))
    };
    Some(
        row()
            .key("update-banner")
            .w_full()
            .pl(16.0)
            .pr(8.0)
            .py(6.0)
            .gap(12.0)
            .items_center()
            .fill(ui.surface_elevated)
            .child(icon_el(&icons::DOWNLOAD, 22.0, ui.accent))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(text(title).font(ts(14.0, 600.0)).color(ui.text).truncate())
                    .child(text(detail).font(ts(12.5, 400.0)).color(ui.text_muted).truncate()),
            )
            .child(button("banner-skip", "Skip", Tone::Quiet, ui).on_press(State::skip_staged_update))
            .child(button("banner-update", "Update", Tone::Primary, ui).on_press(State::install_staged_update)),
    )
}
