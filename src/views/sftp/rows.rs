//! The rows of a folder: icon, name, size and date, as a phone list or a table, and the stand-ins
//! of uploads that are on their way.

use std::borrow::Cow;
use std::rc::Rc;

use hobel::{col, el, row, text, Color, El, GrowthSpec, Icon};
use hobel_icons as icons;
use hobel_kit::Progress;
use openterm_ssh::sftp::{Row, SortKey};
use openterm_ssh::{SftpEntry, TransferDirection, TransferStatus};
use uuid::Uuid;

use crate::state::sftp_format::{date_label, eta_label, mode_string, rate_label, size_label};
use crate::state::sftp_state::{SftpTab, TransferProgress};
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{
    badge, icon_button, icon_el, icon_tile, list_row, mono, chosen, pressable, ts, BadgeTone, GUTTER, TOUCH,
};

const PHONE_ROW_H: f32 = 61.0;
const TABLE_ROW_H: f32 = 49.0;
const SIZE_W: f32 = 84.0;
const DATE_W: f32 = 150.0;
const MODE_W: f32 = 104.0;

/// The frame's look, copied for rows that are built later.
fn owned(ui: &Ui) -> Ui {
    Ui { p: ui.p, k: ui.k.clone(), wide: ui.wide, touch: ui.touch, tight: ui.tight }
}

fn row_key(r: &Row) -> String {
    match r.pending {
        Some(id) => format!("pending/{id}"),
        None => format!("file/{}", r.entry.path),
    }
}

/// The icon of a name and the colour it takes.
fn kind_icon(entry: &SftpEntry, ui: &Ui) -> (&'static Icon, Color) {
    if entry.link_broken {
        return (&icons::ALERT_TRIANGLE, ui.warning);
    }
    if entry.is_dir {
        return (&icons::FOLDER, ui.accent);
    }
    let ext = entry.name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    let glyph = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" => &icons::IMAGE,
        "zip" | "gz" | "tgz" | "xz" | "zst" | "bz2" | "7z" | "tar" | "rar" => &icons::ARCHIVE,
        "rs" | "py" | "js" | "ts" | "sh" | "c" | "h" | "go" | "java" | "json" | "toml" | "yaml" | "yml" | "html"
        | "css" => &icons::FILE_CODE,
        "txt" | "md" | "log" | "conf" | "cfg" | "ini" | "csv" => &icons::FILE_TEXT,
        "db" | "sqlite" | "sql" => &icons::DATABASE,
        "mp3" | "flac" | "ogg" | "wav" | "m4a" => &icons::MUSIC,
        _ => &icons::FILE,
    };
    (glyph, ui.text_muted)
}

fn detail_of(entry: &SftpEntry) -> String {
    let date = date_label(entry.modified);
    if entry.is_dir {
        date
    } else if date.is_empty() {
        size_label(entry.size)
    } else {
        format!("{} · {date}", size_label(entry.size))
    }
}

/// Words under an upload's progress bar.
pub fn progress_caption(t: &TransferProgress) -> String {
    let verb = if t.direction == TransferDirection::Upload { "Uploading" } else { "Downloading" };
    match &t.status {
        TransferStatus::Queued => "Waiting for its turn".to_owned(),
        _ if t.update.scanning => format!("{verb} · measuring the folder"),
        _ => {
            let mut parts = vec![if t.update.total_bytes > 0 {
                format!("{} of {}", size_label(t.update.bytes_done), size_label(t.update.total_bytes))
            } else {
                size_label(t.update.bytes_done)
            }];
            if t.update.rate_bps > 0 {
                parts.push(rate_label(t.update.rate_bps));
            }
            if let Some(eta) = t.update.eta_secs {
                parts.push(eta_label(eta));
            }
            parts.join(" · ")
        }
    }
}

/// A progress bar with the words under it.
pub fn progress_block(t: &TransferProgress, ui: &Ui) -> El {
    let value = match t.status {
        TransferStatus::Queued => Some(0.0),
        _ if t.update.scanning => None,
        _ => t.fraction(),
    };
    col()
        .w_full()
        .gap(6.0)
        .child(Progress::new(value).build(&ui.k))
        .child(
            text(progress_caption(t))
                .font(ts(12.5, 400.0))
                .color(ui.text_muted)
                .truncate(),
        )
}

fn pending_row(s: &State, ui: &Ui, id: Uuid, entry: &SftpEntry) -> El {
    let Some(t) = s.transfers.iter().find(|t| t.id == id) else {
        return el();
    };
    let detail = col()
        .w_full()
        .child(progress_block(t, ui));
    list_row(format!("pending/{id}"), entry.name.clone(), ui)
        .leading(icon_tile(if entry.is_dir { &icons::FOLDER } else { &icons::UPLOAD }, ui.accent, ui))
        .detail_el(detail)
        .trailing(
            icon_button(format!("cancel-upload/{id}"), &icons::X, format!("Cancel uploading {}", entry.name), ui)
                .on_press(move |s: &mut State| s.transfer_cancel(id)),
        )
        .build_static()
}

fn name_badges(entry: &SftpEntry, ui: &Ui) -> Option<El> {
    if entry.link_broken {
        Some(badge(None, "Broken link", BadgeTone::Warning, ui))
    } else if entry.is_symlink {
        Some(badge(Some(&icons::LINK), "Link", BadgeTone::Neutral, ui))
    } else {
        None
    }
}

fn phone_row(s: &State, ui: &Ui, tab: &SftpTab, r: &Row) -> El {
    let entry = &r.entry;
    if let Some(id) = r.pending {
        return pending_row(s, ui, id, entry);
    }
    let tab_id = tab.id;
    let selected = tab.selected.contains(&entry.path);
    let (glyph, color) = kind_icon(entry, ui);
    let leading = if tab.selecting {
        if selected {
            icon_tile(&icons::CHECK_SQUARE, ui.accent, ui)
        } else {
            icon_tile(&icons::SQUARE, ui.text_subtle, ui)
        }
    } else {
        icon_tile(glyph, color, ui)
    };
    let mut line = list_row(format!("file/{}", entry.path), entry.name.clone(), ui)
        .leading(leading)
        .detail(detail_of(entry))
        .selected(selected);
    if let Some(b) = name_badges(entry, ui) {
        line = line.badge(b);
    }
    let (tap, hold, more) = (entry.path.clone(), entry.path.clone(), entry.path.clone());
    if !tab.selecting {
        line = line.trailing(
            icon_button(format!("file-more/{}", entry.path), &icons::MORE_VERTICAL, format!("Actions for {}", entry.name), ui)
                .on_press(move |s: &mut State| s.sftp_entry_actions(tab_id, more.clone())),
        );
    }
    line.build()
        .on_press(move |s: &mut State| s.sftp_tap(tab_id, &tap))
        .on_secondary_press(move |s: &mut State, _, _| s.sftp_long_press(tab_id, &hold))
}

fn cell(label: String, w: f32, style: hobel::TextStyle, ui: &Ui) -> El {
    row().w(w).shrink().justify_end().child(text(label).font(style).color(ui.text_muted).nowrap())
}

fn table_row(s: &State, ui: &Ui, tab: &SftpTab, r: &Row) -> El {
    let entry = &r.entry;
    if let Some(id) = r.pending {
        return pending_row(s, ui, id, entry);
    }
    let tab_id = tab.id;
    let selected = tab.selected.contains(&entry.path);
    let (glyph, color) = kind_icon(entry, ui);
    let lead = if tab.selecting {
        icon_el(if selected { &icons::CHECK_SQUARE } else { &icons::SQUARE }, 20.0, if selected { ui.accent } else { ui.text_subtle })
    } else {
        icon_el(glyph, 20.0, color)
    };
    let mut name = row().grow(1.0).min_w(0.0).gap(8.0).items_center().child(lead).child(
        text(entry.name.clone())
            .font(ts(14.5, 500.0))
            .color(ui.text)
            .truncate()
            .shrink(),
    );
    if let Some(b) = name_badges(entry, ui) {
        name = name.child(b);
    }
    let size = if entry.is_dir { String::new() } else { size_label(entry.size) };
    let perms = mode_string(entry.permissions, entry.is_dir, entry.is_symlink);
    let (tap, hold, more) = (entry.path.clone(), entry.path.clone(), entry.path.clone());
    let mut line = row()
        .key(format!("file/{}", entry.path))
        .w_full()
        .min_h(TABLE_ROW_H - 1.0)
        .pl(GUTTER)
        .pr(4.0)
        .gap(12.0)
        .items_center()
        .label(entry.name.clone())
        .child(name)
        .child(cell(size, SIZE_W, ts(13.0, 400.0), ui))
        .child(cell(date_label(entry.modified), DATE_W, ts(13.0, 400.0), ui))
        .child(cell(perms, MODE_W, mono(12.0, 400.0), ui));
    line = pressable(line, ui);
    if selected {
        line = chosen(line, ui);
    }
    if !tab.selecting {
        line = line.child(
            icon_button(format!("file-more/{}", entry.path), &icons::MORE_VERTICAL, format!("Actions for {}", entry.name), ui)
                .on_press(move |s: &mut State| s.sftp_entry_actions(tab_id, more.clone())),
        );
    } else {
        line = line.child(el().size(TOUCH, 1.0).shrink());
    }
    line.on_press(move |s: &mut State| s.sftp_tap(tab_id, &tap))
        .on_secondary_press(move |s: &mut State, _, _| s.sftp_long_press(tab_id, &hold))
}

fn sort_header_cell(label: &'static str, key: SortKey, tab: &SftpTab, w: Option<f32>, ui: &Ui) -> El {
    let active = tab.view.sort == key;
    let tab_id = tab.id;
    let mut c = pressable(
        row()
            .key(format!("sort/{label}"))
            .min_h(36.0)
            .px(6.0)
            .gap(4.0)
            .radius(8.0)
            .items_center()
            .label(format!("Sort by {label}")),
        ui,
    );
    c = match w {
        Some(w) => c.w(w).shrink().justify_end(),
        None => c.grow(1.0).min_w(0.0),
    };
    c = c.child(
        text(label)
            .font(ts(12.5, 600.0))
            .color(if active { ui.text } else { ui.text_muted })
            .nowrap(),
    );
    if active {
        c = c.child(icon_el(
            if tab.view.descending { &icons::SORT_DESC } else { &icons::SORT_ASC },
            14.0,
            ui.accent,
        ));
    }
    c.on_press(move |s: &mut State| s.sftp_sort_by(tab_id, key))
}

/// The column titles of the table on wide windows.
fn table_header(tab: &SftpTab, ui: &Ui) -> El {
    row()
        .key("files-columns")
        .w_full()
        .pl(GUTTER - 6.0)
        .pr(4.0 + TOUCH + 12.0 - 6.0)
        .gap(0.0)
        .items_center()
        .child(sort_header_cell("Name", SortKey::Name, tab, None, ui))
        .child(sort_header_cell("Size", SortKey::Size, tab, Some(SIZE_W + 12.0), ui))
        .child(sort_header_cell("Modified", SortKey::Modified, tab, Some(DATE_W + 12.0), ui))
        .child(
            row().w(MODE_W + 12.0).shrink().justify_end().px(6.0).child(
                text("Permissions").font(ts(12.5, 600.0)).color(ui.text_muted).nowrap(),
            ),
        )
}

/// The virtual list of rows, in a card on phones and a table on wide windows.
pub fn file_rows(ui: &Ui, tab: &SftpTab, rows: Rc<Vec<Row>>, version: u64) -> El {
    let surface = ui.surface;
    let ui = owned(ui);
    let tab_id = tab.id;
    let wide = ui.wide;
    let hairline = ui.border_subtle;
    let inset = if wide { GUTTER } else { GUTTER + 52.0 };
    let count = rows.len();
    let keys = Rc::clone(&rows);
    let list = col()
        .key("files-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            if wide { TABLE_ROW_H } else { PHONE_ROW_H },
            move |_: &State, i| Cow::Owned(row_key(&keys[i])),
            move |s: &State, i| {
                let Some(tab) = s.sftp_tab(tab_id) else {
                    return el();
                };
                let r = &rows[i];
                let divider = if i + 1 < rows.len() || ui.wide { hairline } else { hairline.alpha(0.0) };
                let line = if ui.wide { table_row(s, &ui, tab, r) } else { phone_row(s, &ui, tab, r) };
                col()
                    .w_full()
                    .child(line)
                    .child(row().w_full().pl(inset).child(el().w_full().h(1.0).fill(divider)).a11y_hidden())
            },
        )
        .virtual_rows_version((tab.id, version));
    if wide {
        list
    } else {
        col().w_full().radius(14.0).fill(surface).clip_soft(0.0).child(list)
    }
}

/// The header above the list on wide windows.
pub fn columns(tab: &SftpTab, ui: &Ui) -> El {
    table_header(tab, ui)
}
