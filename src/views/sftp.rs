//! The Files tab: hosts as tabs, the path as a breadcrumb, a toolbar, the folder's rows, and the
//! bar for what is selected or waiting to be pasted.

mod preview;
mod rows;
mod transfers;

#[cfg(test)]
mod tests;

use hobel::{col, el, row, text, El};
use hobel_icons as icons;
use openterm_ssh::sftp::{base_name, PendingRow, SftpErrorKind};
use openterm_ssh::TransferDirection;

use crate::state::pages::Page;
use crate::state::sftp_format::items_label;
use crate::state::sftp_state::{Load, LoadFailure, SftpTab};
use crate::state::{MainTab, State};
use crate::theme::Ui;
use crate::views::ui::{
    border_top, button, empty_state, group, icon_button, icon_button_colored, icon_el, icon_text_button, list_row,
    pressable, pressable_on, screen_header, section_label, single_input, spinner, ts, vscroll, Tone, GUTTER, PAGE_MAX_W, TOUCH,
};

pub use preview::preview_page;
pub use transfers::transfers_page;

/// The pages this feature owns.
pub fn page(s: &State, page: Page, ui: &Ui) -> El {
    match page {
        Page::FilePreview => preview_page(s, ui),
        _ => transfers_page(s, ui),
    }
}

pub fn sftp_screen(s: &State, ui: &Ui) -> El {
    let actions = vec![
        icon_button("files-hosts", &icons::PLUS, "Browse another host", ui)
            .on_press(|s: &mut State| s.sftp_host_picker()),
        transfers_button(s, ui),
    ];
    let body = match s.active_sftp() {
        Some(tab) => browser(s, ui, tab),
        None => host_chooser(s, ui),
    };
    col()
        .key("screen-files")
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(ui.bg)
        .child(screen_header("Files", None, actions, ui))
        .child(body)
}

/// Opens the transfers page; a number says how many are running.
fn transfers_button(s: &State, ui: &Ui) -> El {
    let running = s.transfers.iter().filter(|t| t.is_active()).count();
    let label = if running == 0 { "Transfers".to_owned() } else { format!("Transfers, {running} running") };
    let mut b = icon_button("files-transfers", &icons::ARROW_UP_DOWN, label, ui)
        .on_press(|s: &mut State| s.open_page(Page::Transfers));
    if running > 0 {
        b = b.child(
            el().absolute(24.0, 4.0)
                .min_w(17.0)
                .h(17.0)
                .px(4.0)
                .radius(9.0)
                .fill(ui.accent_fill)
                .center()
                .a11y_hidden()
                .child(text(running.to_string()).font(ts(10.5, 700.0)).color(ui.accent_text)),
        );
    }
    b
}

/// What the tab shows before any host is open.
fn host_chooser(s: &State, ui: &Ui) -> El {
    let mut body = col().w_full().px(GUTTER).pt(4.0).pb(32.0).gap(16.0);
    if s.vault.hosts.is_empty() {
        body = body.child(empty_state(
            "files-no-hosts",
            &icons::FOLDER,
            "No hosts yet",
            "Add a host in Vaults, then browse and move its files here.",
            vec![button("files-to-vaults", "Go to Vaults", Tone::Primary, ui)
                .on_press(|s: &mut State| s.go_to_tab(MainTab::Vault))],
            ui,
        ));
    } else {
        body = body.child(section_label("Browse files on", ui)).child(group(
            s.vault.hosts.iter().map(|h| {
                let id = h.id;
                list_row(format!("files-host/{id}"), h.label.clone(), ui)
                    .icon(&icons::SERVER)
                    .mono_detail(s.host_address(h))
                    .chevron()
                    .build()
                    .on_press(move |s: &mut State| s.open_files_at(id, None))
            }),
            ui,
        ));
    }
    vscroll(col().key("files-hosts-scroll").w_full().grow(1.0).min_h(0.0))
        .child(row().w_full().justify_center().child(body))
}

fn browser(s: &State, ui: &Ui, tab: &SftpTab) -> El {
    let mut top = col().w_full().gap(2.0).pb(8.0).child(tabs_strip(s, ui));
    top = top.child(if tab.selecting { selection_header(tab, ui) } else { path_row(s, ui, tab) });
    if !tab.selecting {
        top = top.child(toolbar(s, ui, tab));
    }
    if tab.filter_open {
        top = top.child(filter_field(s, ui));
    }
    if let Some(busy) = &tab.busy {
        top = top.child(busy_bar(busy, ui));
    }
    let host_id = tab.host_id;
    let mut view = col()
        .key("files-browser")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(top)
        .child(list_area(s, ui, tab))
        .on_drop_files(move |s: &mut State, paths, _| s.sftp_upload_paths(host_id, paths));
    if tab.selecting {
        view = view.child(selection_bar(tab, ui));
    } else if let Some(clip) = s.files.clipboard.as_ref().filter(|c| c.host_id == tab.host_id) {
        view = view.child(paste_bar(tab, clip.paths.len(), clip.cut, ui));
    }
    view
}

fn tabs_strip(s: &State, ui: &Ui) -> El {
    let mut strip = row().key("files-tabs").gap(8.0).items_center().px(GUTTER).py(2.0);
    for (i, tab) in s.sftp_tabs.iter().enumerate() {
        let active = i == s.active_sftp_tab;
        let id = tab.id;
        let pill = pressable_on(
            if active { ui.accent_soft } else { ui.surface },
            row()
                .key(format!("files-tab/{id}"))
                .shrink()
                .min_h(TOUCH)
                .pl(14.0)
                .pr(4.0)
                .gap(2.0)
                .radius(22.0)
                .items_center()
                .label(tab.title.clone())
                .role("tab")
                .checked(active),
            ui,
        )
        .child(
            text(tab.title.clone())
                .font(ts(14.0, if active { 700.0 } else { 500.0 }))
                .color(if active { ui.text } else { ui.text_muted })
                .nowrap(),
        )
        .child(
            icon_button(format!("files-tab-close/{id}"), &icons::X, format!("Close files of {}", tab.title), ui)
                .on_press(move |s: &mut State| s.close_sftp_tab(id)),
        )
        .on_press(move |s: &mut State| s.sftp_activate(i));
        strip = strip.child(pill);
    }
    el().w_full().child(strip.scroll_x())
}

/// The path as tappable parts: the last `keep` folders, with an ellipsis for the rest.
pub fn crumbs(path: &str, keep: usize) -> Vec<(String, String)> {
    if !path.starts_with('/') {
        return vec![(path.to_owned(), path.to_owned())];
    }
    let mut all = vec![("/".to_owned(), "/".to_owned())];
    let mut so_far = String::new();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        so_far.push('/');
        so_far.push_str(part);
        all.push((part.to_owned(), so_far.clone()));
    }
    if all.len() <= keep + 1 {
        return all;
    }
    let hidden = all.len() - keep;
    let jump = all[hidden - 1].1.clone();
    let mut out = vec![("…".to_owned(), jump)];
    out.extend(all.split_off(hidden));
    out
}

fn path_row(s: &State, ui: &Ui, tab: &SftpTab) -> El {
    let id = tab.id;
    let keep = if ui.wide { 6 } else { 2 };
    let parts = crumbs(&tab.current_path, keep);
    let last = parts.len().saturating_sub(1);
    let mut trail = row().key("files-crumbs").shrink().gap(0.0).items_center();
    for (n, (label, path)) in parts.into_iter().enumerate() {
        if n > 0 {
            trail = trail.child(icon_el(&icons::CHEVRON_RIGHT, 14.0, ui.text_subtle));
        }
        let current = n == last;
        let ink = if current { ui.text } else { ui.text_muted };
        let body = if label == "/" {
            row().child(icon_el(&icons::HARD_DRIVE, 18.0, ink))
        } else {
            row().child(
                text(label.clone())
                    .font(ts(15.0, if current { 700.0 } else { 500.0 }))
                    .color(ink)
                    .truncate()
                    .shrink(),
            )
        };
        trail = trail.child(
            pressable(
                body.key(format!("crumb/{n}"))
                    .min_h(TOUCH)
                    .min_w(TOUCH.min(36.0))
                    .px(8.0)
                    .radius(10.0)
                    .items_center()
                    .justify_center()
                    .label(if label == "/" { "Go to the root folder".to_owned() } else { format!("Go to {label}") }),
                ui,
            )
            .on_press(move |s: &mut State| s.sftp_open_dir(id, path.clone())),
        );
    }
    let _ = s;
    row()
        .key("files-path")
        .w_full()
        .pl(8.0)
        .pr(8.0)
        .gap(2.0)
        .items_center()
        .child(
            icon_button("files-up-folder", &icons::ARROW_UP, "Parent folder", ui)
                .on_press(move |s: &mut State| s.sftp_up(id)),
        )
        .child(el().grow(1.0).min_w(0.0).child(trail.scroll_x()))
        .child(
            icon_button("files-places", &icons::BOOKMARK, "Starred and recent folders", ui)
                .on_press(move |s: &mut State| s.sftp_places_picker(id)),
        )
        .child(
            icon_button("files-edit-path", &icons::PENCIL, "Type a path", ui)
                .on_press(move |s: &mut State| s.sftp_ask_path(id)),
        )
}

fn toolbar(s: &State, ui: &Ui, tab: &SftpTab) -> El {
    let (id, host_id) = (tab.id, tab.host_id);
    let hidden_shown = tab.view.show_hidden;
    let filtering = tab.filter_open || !s.edits.sftp_filter.text.is_empty();
    // An empty folder offers the upload in its middle.
    let upload_tone = if tab.entries.is_empty() { Tone::Neutral } else { Tone::Primary };
    row()
        .key("files-toolbar")
        .w_full()
        .px(GUTTER)
        .pr(8.0)
        .gap(2.0)
        .items_center()
        .child(
            icon_text_button("files-upload", &icons::UPLOAD, "Upload", upload_tone, ui)
                .on_press_tx(move |s: &mut State, tx| s.pick_and_upload(host_id, None, tx)),
        )
        .child(el().grow(1.0))
        .child(
            icon_button_colored(
                "files-filter",
                &icons::SEARCH,
                "Filter names",
                if filtering { ui.accent } else { ui.text_muted },
                ui,
            )
            .on_press(move |s: &mut State| s.sftp_toggle_filter(id)),
        )
        .child(
            icon_button("files-sort", &icons::ARROW_UP_DOWN, "Sort", ui)
                .on_press(move |s: &mut State| s.sftp_sort_picker(id)),
        )
        .child(
            icon_button_colored(
                "files-hidden",
                if hidden_shown { &icons::EYE } else { &icons::EYE_OFF },
                if hidden_shown { "Hide hidden files" } else { "Show hidden files" },
                if hidden_shown { ui.accent } else { ui.text_muted },
                ui,
            )
            .on_press(move |s: &mut State| s.sftp_toggle_hidden(id)),
        )
        .child(
            icon_button("files-refresh", &icons::REFRESH_CW, "Refresh", ui)
                .on_press(move |s: &mut State| s.sftp_reload(id)),
        )
        .child(
            icon_button("files-more", &icons::MORE_VERTICAL, "More actions for this folder", ui)
                .on_press(move |s: &mut State| s.sftp_folder_actions(id)),
        )
}

fn filter_field(s: &State, ui: &Ui) -> El {
    row()
        .key("files-filter-field")
        .w_full()
        .mx(GUTTER)
        .min_h(TOUCH)
        .px(12.0)
        .gap(8.0)
        .radius(12.0)
        .items_center()
        .fill(ui.surface)
        .child(icon_el(&icons::SEARCH, 18.0, ui.text_muted))
        .child(
            single_input(
                "files-filter-input",
                &s.edits.sftp_filter,
                "Filter this folder",
                ui,
                false,
                |s: &mut State| &mut s.edits.sftp_filter,
            )
            .autofocus(),
        )
}

fn busy_bar(text_: &str, ui: &Ui) -> El {
    row()
        .key("files-busy")
        .w_full()
        .px(GUTTER)
        .py(6.0)
        .gap(10.0)
        .items_center()
        .child(spinner(18.0, ui))
        .child(text(format!("{text_}…")).font(ts(13.5, 500.0)).color(ui.text_muted).truncate())
}

pub(super) fn pending_for(s: &State, tab: &SftpTab) -> Vec<PendingRow> {
    s.transfers
        .iter()
        .filter(|t| {
            t.direction == TransferDirection::Upload
                && t.is_active()
                && t.host_id == tab.host_id
                && t.remote_dir == tab.current_path
        })
        .map(|t| PendingRow { name: t.name.clone(), is_dir: t.is_dir, size: t.update.total_bytes, transfer: t.id })
        .collect()
}

fn list_area(s: &State, ui: &Ui, tab: &SftpTab) -> El {
    let slot = col().key("files-list").w_full().grow(1.0).min_h(0.0);
    match &tab.load {
        Load::Loading if tab.entries.is_empty() => {
            return slot.center().gap(12.0).child(spinner(28.0, ui)).child(
                text(format!("Opening {}…", base_name(&tab.current_path)))
                    .font(ts(14.0, 400.0))
                    .color(ui.text_muted),
            );
        }
        Load::Failed(failure) => return slot.child(vscroll_of(failure_state(tab, failure, ui))),
        _ => {}
    }
    let filter = s.edits.sftp_filter.text.clone();
    let (rows, version) = tab.rows(&pending_for(s, tab), &filter);
    if rows.is_empty() {
        return slot.child(vscroll_of(empty_folder(tab, &filter, ui)));
    }
    let list = rows::file_rows(ui, tab, rows, version);
    let mut inner = col().key("files-scroll-body").w_full().pb(24.0);
    if ui.wide {
        inner = inner.child(rows::columns(tab, ui));
    } else {
        inner = inner.px(GUTTER).pt(2.0);
    }
    slot.child(vscroll(col().key("files-scroll").w_full().grow(1.0).min_h(0.0)).child(inner.child(list)))
}

fn vscroll_of(body: El) -> El {
    vscroll(col().w_full().grow(1.0).min_h(0.0)).child(body)
}

fn empty_folder(tab: &SftpTab, filter: &str, ui: &Ui) -> El {
    let (id, host_id) = (tab.id, tab.host_id);
    if !filter.trim().is_empty() {
        return empty_state(
            "files-no-match",
            &icons::SEARCH,
            "No names match",
            format!("Nothing in this folder contains \"{}\".", filter.trim()),
            vec![button("files-clear-filter", "Clear the filter", Tone::Neutral, ui)
                .on_press(move |s: &mut State| s.sftp_toggle_filter(id))],
            ui,
        );
    }
    empty_state(
        "files-empty",
        &icons::FOLDER_OPEN,
        "This folder is empty",
        "Upload files here, or make a folder to put them in.",
        vec![
            button("files-empty-upload", "Upload files", Tone::Primary, ui)
                .on_press_tx(move |s: &mut State, tx| s.pick_and_upload(host_id, None, tx)),
            button("files-empty-new", "New folder", Tone::Neutral, ui)
                .on_press(move |s: &mut State| s.sftp_ask_new_folder(id)),
        ],
        ui,
    )
}

fn failure_state(tab: &SftpTab, failure: &LoadFailure, ui: &Ui) -> El {
    let id = tab.id;
    let path = tab.current_path.clone();
    let retry = |label: &str, tone| {
        button("files-retry", label.to_owned(), tone, ui).on_press(move |s: &mut State| s.sftp_reload(id))
    };
    let up = || {
        button("files-go-up", "Go to the parent folder", Tone::Neutral, ui)
            .on_press(move |s: &mut State| s.sftp_up(id))
    };
    match failure.kind {
        SftpErrorKind::PermissionDenied => empty_state(
            "files-denied",
            &icons::LOCK,
            "You can't open this folder",
            format!("This account isn't allowed to read {path}."),
            vec![up(), retry("Try again", Tone::Neutral)],
            ui,
        ),
        SftpErrorKind::ConnectionLost => empty_state(
            "files-lost",
            &icons::WIFI_OFF,
            "Connection lost",
            "OpenTerm couldn't reach the server. Check the network, then try again.",
            vec![retry("Try again", Tone::Primary)],
            ui,
        ),
        SftpErrorKind::NotFound => empty_state(
            "files-gone",
            &icons::FOLDER,
            "This folder doesn't exist",
            format!("{path} is gone, or was never there."),
            vec![up()],
            ui,
        ),
        _ => {
            let mut words = failure.words.clone();
            if let Some(first) = words.get(..1) {
                words.replace_range(..1, &first.to_uppercase());
            }
            empty_state(
                "files-failed",
                &icons::ALERT_CIRCLE,
                "Couldn't open this folder",
                format!("{words}."),
                vec![retry("Try again", Tone::Primary), up()],
                ui,
            )
        }
    }
}

fn selection_header(tab: &SftpTab, ui: &Ui) -> El {
    let id = tab.id;
    row()
        .key("files-selection-header")
        .w_full()
        .pl(8.0)
        .pr(GUTTER)
        .gap(6.0)
        .items_center()
        .child(
            icon_button("files-select-close", &icons::X, "Stop selecting", ui)
                .on_press(move |s: &mut State| s.sftp_clear_selection(id)),
        )
        .child(
            text(format!("{} selected", tab.selected.len()))
                .font(ts(17.0, 700.0))
                .color(ui.text)
                .grow(1.0),
        )
        .child(
            button("files-select-all", "Select all", Tone::Quiet, ui)
                .on_press(move |s: &mut State| s.sftp_select_all(id)),
        )
}

fn bar_action(key: &'static str, glyph: &'static hobel::Icon, label: &'static str, danger: bool, ui: &Ui) -> El {
    let ink = if danger { ui.danger } else { ui.text };
    pressable(
        col().key(key).grow(1.0).min_h(60.0).gap(3.0).center().radius(12.0).label(label),
        ui,
    )
    .child(icon_el(glyph, 21.0, ink))
    .child(text(label).font(ts(11.5, 600.0)).color(ink).a11y_hidden())
}

fn selection_bar(tab: &SftpTab, ui: &Ui) -> El {
    let id = tab.id;
    let paths = |tab_id: uuid::Uuid, s: &State| -> Vec<String> {
        s.sftp_tab(tab_id).map(|t| t.selected.iter().cloned().collect()).unwrap_or_default()
    };
    let actions = row()
        .key("files-selection-bar")
        .w_full()
        .max_w(PAGE_MAX_W)
        .px(8.0)
        .py(4.0)
        .child(
            bar_action("files-bar-download", &icons::DOWNLOAD, "Download", false, ui)
                .on_press_tx(move |s: &mut State, tx| s.sftp_download_paths(id, paths(id, s), tx)),
        )
        .child(
            bar_action("files-bar-move", &icons::SCISSORS, "Move", false, ui)
                .on_press(move |s: &mut State| s.sftp_cut(id, paths(id, s))),
        )
        .child(
            bar_action("files-bar-copy", &icons::COPY, "Copy", false, ui)
                .on_press(move |s: &mut State| s.sftp_copy(id, paths(id, s))),
        )
        .child(
            bar_action("files-bar-delete", &icons::TRASH_2, "Delete", true, ui)
                .on_press(move |s: &mut State| s.sftp_ask_delete(id, paths(id, s))),
        );
    border_top(row().w_full().justify_center().fill(ui.surface), 1.0, ui.border_subtle).child(actions)
}

fn paste_bar(tab: &SftpTab, count: usize, cut: bool, ui: &Ui) -> El {
    let id = tab.id;
    border_top(
        row()
            .key("files-paste-bar")
            .w_full()
            .px(GUTTER)
            .py(8.0)
            .gap(8.0)
            .items_center()
            .fill(ui.surface),
        1.0,
        ui.border_subtle,
    )
    .child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(
                text(format!("{} {}", if cut { "Moving" } else { "Copying" }, items_label(count)))
                    .font(ts(15.0, 600.0))
                    .color(ui.text),
            )
            .child(
                text("Open the target folder.")
                    .font(ts(13.0, 400.0))
                    .color(ui.text_muted)
                    .truncate(),
            ),
    )
    .child(
        button("files-paste", if cut { "Move here" } else { "Paste here" }, Tone::Primary, ui)
            .on_press(move |s: &mut State| s.sftp_paste(id)),
    )
    .child(
        icon_button("files-paste-cancel", &icons::X, "Cancel", ui)
            .on_press(|s: &mut State| s.files.clipboard = None),
    )
}
