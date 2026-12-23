//! Settings. A phone gets one scrolling page with every section under a heading. A wide window
//! gets the list of sections on the left and the chosen section on the right. Pages that open from
//! a section (terminal themes, the key bar, backups) are in the submodules.

mod about;
mod appearance;
mod backup;
mod security;
mod terminal;
mod themes;

use chrono::{DateTime, Utc};
use hobel::{col, row, text, El, Icon, Tx};
use hobel_icons as icons;

use crate::state::pages::{Page, SettingsPage};
use crate::state::State;
use crate::theme::Ui;
use crate::updater::{UpdateStatus, CURRENT_VERSION};
use crate::views::ui::{
    choice_row, group, icon_tile, list_row, page_header, screen_header, section_label, ts, vscroll, GUTTER, PAGE_MAX_W,
};

/// Width of the section list on wide windows.
const LIST_W: f32 = 280.0;

/// The sections in the order of the list.
const SECTIONS: [(SettingsPage, &str, &Icon); 7] = [
    (SettingsPage::Appearance, "Appearance", &icons::PALETTE),
    (SettingsPage::Terminal, "Terminal", &icons::TERMINAL),
    (SettingsPage::Keyboard, "Keyboard", &icons::KEYBOARD),
    (SettingsPage::Security, "Security", &icons::SHIELD_CHECK),
    (SettingsPage::Sync, "Sync", &icons::CLOUD),
    (SettingsPage::Backup, "Backup", &icons::ARCHIVE),
    (SettingsPage::About, "About", &icons::INFO),
];

pub(crate) fn title_of(page: SettingsPage) -> &'static str {
    match page {
        SettingsPage::TerminalThemes => "Terminal theme",
        SettingsPage::KeyBar => "Extra keys",
        SettingsPage::ExportBackup => "Export backup",
        SettingsPage::ImportBackup => "Import backup",
        _ => SECTIONS
            .iter()
            .find(|(p, ..)| *p == page)
            .map_or("Settings", |(_, title, _)| title),
    }
}

pub fn settings_screen(s: &State, ui: &Ui) -> El {
    if ui.wide {
        wide(s, s.settings_ui.section, ui)
    } else {
        phone(s, ui)
    }
}

/// The list of sections; each opens as a page of its own.
fn phone(s: &State, ui: &Ui) -> El {
    let rows = SECTIONS.iter().map(|(section, title, glyph)| {
        let section = *section;
        list_row(format!("settings-section/{title}"), *title, ui)
            .leading(icon_tile(glyph, ui.accent, ui))
            .detail(summary(s, section))
            .chevron()
            .build()
            .on_press(move |s: &mut State| s.open_page(Page::Settings(section)))
    });
    col()
        .key("settings-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(screen_header("Settings", None, Vec::new(), ui))
        .child(vscroll(col().key("settings-scroll").w_full().grow(1.0).min_h(0.0)).child(
            col().w_full().px(GUTTER).pt(8.0).pb(32.0).child(group(rows, ui)),
        ))
}

/// The list of sections on the left and `section` on the right.
fn wide(s: &State, section: SettingsPage, ui: &Ui) -> El {
    let mut list = col().key("settings-sections").w(LIST_W).shrink().h_full().px(8.0).py(8.0).gap(2.0);
    for (page, title, glyph) in SECTIONS {
        list = list.child(
            list_row(format!("settings-section/{title}"), title, ui)
                .icon(glyph)
                .detail(summary(s, page))
                .selected(page == section)
                .build()
                .radius(12.0)
                .on_press(move |s: &mut State| s.show_settings_section(page)),
        );
    }
    let detail = vscroll(col().key(format!("settings-scroll/{section:?}")).grow(1.0).min_w(0.0).h_full()).child(
        row().w_full().justify_center().child(
            col()
                .w_full()
                .max_w(PAGE_MAX_W)
                .px(GUTTER)
                .pt(8.0)
                .pb(32.0)
                .gap(16.0)
                .children(section_body(s, section, ui)),
        ),
    );
    col()
        .key("settings-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(screen_header("Settings", None, Vec::new(), ui))
        .child(row().w_full().grow(1.0).min_h(0.0).child(list).child(detail))
}

/// The pages this feature owns: a section opened from the list, and the pages under a section.
/// On a wide window a section opens beside the list instead.
pub fn page(s: &State, page: Page, ui: &Ui) -> El {
    let Page::Settings(which) = page else {
        return col();
    };
    match which {
        SettingsPage::TerminalThemes => themes::page(s, ui),
        SettingsPage::KeyBar => crate::views::keyboard_settings::editor::page(s, ui),
        SettingsPage::ExportBackup | SettingsPage::ImportBackup => backup::page(s, which, ui),
        section if ui.wide => wide(s, section, ui),
        section => crate::views::ui::page(
            format!("settings-{section:?}"),
            page_header(title_of(section), None, Vec::new(), ui),
            section_body(s, section, ui),
            ui,
        ),
    }
}

/// What a section shows, as a column of labelled groups.
fn section_body(s: &State, section: SettingsPage, ui: &Ui) -> Vec<El> {
    match section {
        SettingsPage::Appearance => appearance::body(s, ui),
        SettingsPage::Terminal => terminal::body(s, ui),
        SettingsPage::Keyboard => crate::views::keyboard_settings::section(s, ui),
        SettingsPage::Security => security::body(s, ui),
        SettingsPage::Sync => crate::views::sync::section(s, ui),
        SettingsPage::Backup => backup::body(s, ui),
        SettingsPage::About => about::body(s, ui),
        SettingsPage::TerminalThemes | SettingsPage::KeyBar | SettingsPage::ExportBackup | SettingsPage::ImportBackup => {
            Vec::new()
        }
    }
}

/// One line under the section's name in the wide list.
fn summary(s: &State, section: SettingsPage) -> String {
    let set = &s.vault.settings;
    match section {
        SettingsPage::Appearance => appearance::mode_name(set.appearance).to_owned(),
        SettingsPage::Terminal => format!(
            "{}, {} pt",
            openterm_core::find_theme(&set.terminal_theme_id).name,
            set.terminal_font_size
        ),
        SettingsPage::Keyboard => format!("{} keys on the bar", set.keyboard.keys.len()),
        SettingsPage::Security => {
            if set.biometric_lock && crate::state::lifecycle::lock_supported() {
                "App lock on".to_owned()
            } else {
                "Vault encrypted".to_owned()
            }
        }
        SettingsPage::Sync => match s.vault.sync.last_synced_at {
            Some(at) if s.vault.sync.enabled => format!("Synced {}", ago(at)),
            None if s.vault.sync.enabled => "Not synced yet".to_owned(),
            _ => "Off".to_owned(),
        },
        SettingsPage::Backup => "Export and import".to_owned(),
        SettingsPage::About => match s.updater.status {
            UpdateStatus::Ready { .. } => format!("Version {CURRENT_VERSION}, update ready"),
            _ => format!("Version {CURRENT_VERSION}"),
        },
        _ => String::new(),
    }
}

/// How long ago, in a few words.
pub(crate) fn ago(at: DateTime<Utc>) -> String {
    let secs = (Utc::now() - at).num_seconds().max(0);
    let (n, unit) = match secs {
        0..=59 => return "just now".to_owned(),
        60..=3599 => (secs / 60, "minute"),
        3600..=86_399 => (secs / 3600, "hour"),
        _ => (secs / 86_400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// A labelled group of rows.
pub(crate) fn block(title: &str, rows: Vec<El>, ui: &Ui) -> El {
    col().w_full().gap(8.0).child(section_label(title, ui)).child(group(rows, ui))
}

/// A labelled group of rows with a line of explanation under it.
pub(crate) fn block_with_note(title: &str, rows: Vec<El>, note: &str, ui: &Ui) -> El {
    block(title, rows, ui).child(note_line(note, ui))
}

/// A quiet line of explanation.
pub(crate) fn note_line(note: &str, ui: &Ui) -> El {
    text(note.to_owned()).font(ts(12.5, 400.0)).color(ui.text_subtle).wrap().px(4.0)
}

/// A setting with a few short values side by side. `key` names the row; its segments are
/// `segment0`, `segment1` and so on inside it.
pub(crate) fn choice(
    key: &str,
    title: &str,
    detail: Option<&str>,
    labels: &[&str],
    selected: usize,
    ui: &Ui,
    pick: impl Fn(&mut State, usize, &mut Tx) + Clone + 'static,
) -> El {
    col().key(key.to_owned()).w_full().child(choice_row(title, detail, labels, selected, ui, pick))
}

/// The index of the value in `values` closest to `current`.
pub(crate) fn nearest(values: &[u32], current: u32) -> usize {
    values
        .iter()
        .enumerate()
        .min_by_key(|(_, v)| v.abs_diff(current))
        .map_or(0, |(i, _)| i)
}

#[cfg(test)]
#[path = "settings_tests.rs"]
pub(crate) mod tests;
