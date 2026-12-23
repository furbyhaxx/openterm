//! The Logs section: what closed terminals showed, by day, and the page that reads one.

mod detail;

use chrono::{Datelike, Local, NaiveDate};
use hobel::{col, text, El};
use hobel_icons as icons;
use openterm_core::SessionLog;

use super::library_parts::{more_button, search_field};
use super::ui::{
    button, callout, chip, empty_state, group, icon_button_colored, list_row, section_label, ts, BadgeTone, Tone,
};
use crate::state::library_ui::LOG_SEARCH_FROM;
use crate::state::pages::{Page, SettingsPage};
use crate::state::State;
use crate::theme::Ui;

pub fn logs_screen(s: &State, ui: &Ui) -> El {
    let detail = match s.vault.session_logs.len() {
        0 => None,
        1 => Some("1 log".to_owned()),
        n => Some(format!("{n} logs")),
    };
    super::vault::section_screen(s, detail, Vec::new(), logs_body(s, ui), ui)
}

/// "5 min", "1 h 20 min", "42 s".
pub fn duration_text(secs: i64) -> String {
    match secs {
        s if s < 60 => format!("{} s", s.max(0)),
        s if s < 3600 => format!("{} min", s / 60),
        s => match (s / 3600, (s % 3600) / 60) {
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m} min"),
        },
    }
}

pub fn log_duration(log: &SessionLog) -> Option<String> {
    log.ended_at.map(|end| duration_text((end - log.started_at).num_seconds()))
}

fn day_label(day: NaiveDate) -> String {
    let today = Local::now().date_naive();
    if day == today {
        "Today".into()
    } else if today.pred_opt() == Some(day) {
        "Yesterday".into()
    } else if day.year() == today.year() {
        day.format("%A %-d %B").to_string()
    } else {
        day.format("%-d %B %Y").to_string()
    }
}

fn logs_body(s: &State, ui: &Ui) -> Vec<El> {
    let logs = &s.vault.session_logs;
    let keeping = s.vault.settings.save_session_logs;
    if logs.is_empty() {
        return vec![if keeping {
            empty_state(
                "logs-empty",
                &icons::HISTORY,
                "No session logs yet",
                "When you close a terminal, what it showed is kept here so you can read it later.",
                Vec::new(),
                ui,
            )
        } else {
            logs_off(ui)
        }];
    }
    let mut body = Vec::new();
    if !keeping {
        body.push(callout(
            &icons::ALERT_TRIANGLE,
            "Session logs are off, so new terminals are not logged. The logs below are kept.",
            BadgeTone::Warning,
            ui,
        ));
        body.push(open_settings_button(ui));
    }
    let only_marked = s.library.logs.bookmarked_only;
    body.push(
        hobel::row()
            .key("log-filters")
            .w_full()
            .gap(8.0)
            .child(chip("log-filter-all", None, "All", !only_marked, ui).on_press(|s: &mut State| {
                s.library.logs.bookmarked_only = false;
            }))
            .child(
                chip("log-filter-marked", Some(&icons::BOOKMARK), "Bookmarked", only_marked, ui)
                    .on_press(|s: &mut State| s.library.logs.bookmarked_only = true),
            ),
    );
    if logs.len() > LOG_SEARCH_FROM {
        body.push(search_field(
            "log-search-list",
            "Search host or note",
            &s.library.logs.search,
            ui,
            |s| &mut s.library.logs.search,
        ));
    }
    let query = s.library.logs.search.text.trim().to_lowercase();
    let shown: Vec<&SessionLog> = logs
        .iter()
        .filter(|l| !only_marked || l.bookmarked)
        .filter(|l| {
            query.is_empty()
                || l.host_label.to_lowercase().contains(&query)
                || l.comment.to_lowercase().contains(&query)
        })
        .collect();
    if shown.is_empty() {
        body.push(
            text(if only_marked && query.is_empty() {
                "No log is bookmarked yet."
            } else {
                "No log matches your search."
            })
            .font(ts(14.0, 400.0))
            .color(ui.text_muted)
            .px(4.0),
        );
        return body;
    }
    let mut day = None;
    let mut rows: Vec<El> = Vec::new();
    let flush = |body: &mut Vec<El>, day: Option<NaiveDate>, rows: &mut Vec<El>| {
        if let Some(day) = day {
            body.push(section_label(day_label(day), ui));
            body.push(group(std::mem::take(rows), ui));
        }
    };
    for log in shown {
        let this_day = log.started_at.with_timezone(&Local).date_naive();
        if day != Some(this_day) {
            flush(&mut body, day, &mut rows);
            day = Some(this_day);
        }
        rows.push(log_row(log, ui));
    }
    flush(&mut body, day, &mut rows);
    body
}

fn logs_off(ui: &Ui) -> El {
    empty_state(
        "logs-off",
        &icons::HISTORY,
        "Session logs are off",
        "OpenTerm does not keep what your terminals show. Turn on “Keep session logs” in Settings to read it later.",
        vec![
            button("logs-turn-on", "Turn on session logs", Tone::Primary, ui).on_press(|s: &mut State| {
                s.vault.settings.save_session_logs = true;
                s.persist_vault();
                s.notify_success("Session logs are on.");
            }),
            button("logs-open-settings", "Open settings", Tone::Neutral, ui)
                .on_press(|s: &mut State| s.open_page(Page::Settings(SettingsPage::Security))),
        ],
        ui,
    )
}

fn open_settings_button(ui: &Ui) -> El {
    button("logs-open-settings", "Open settings", Tone::Quiet, ui)
        .on_press(|s: &mut State| s.open_page(Page::Settings(SettingsPage::Security)))
}

fn log_row(log: &SessionLog, ui: &Ui) -> El {
    let id = log.id;
    let local = log.started_at.with_timezone(&Local);
    let mut when = local.format("%H:%M").to_string();
    if let Some(len) = log_duration(log) {
        when = format!("{when} · {len}");
    }
    let mut detail = col()
        .w_full()
        .gap(3.0)
        .child(text(when).font(ts(13.0, 400.0)).color(ui.text_muted).truncate());
    if !log.comment.is_empty() {
        detail = detail.child(text(log.comment.clone()).font(ts(13.0, 500.0)).color(ui.accent).truncate());
    }
    let marked = log.bookmarked;
    list_row(format!("log/{id}"), log.host_label.clone(), ui)
        .icon(&icons::FILE_TEXT)
        .detail_el(detail)
        .trailing(
            icon_button_colored(
                format!("log-bookmark/{id}"),
                if marked { &icons::BOOKMARK_CHECK } else { &icons::BOOKMARK },
                if marked { "Remove bookmark" } else { "Bookmark" },
                if marked { ui.warning } else { ui.text_muted },
                ui,
            )
            .on_press(move |s: &mut State| s.toggle_log_bookmark(id)),
        )
        .trailing(
            more_button(format!("log-more/{id}"), format!("More for the log of {}", log.host_label), ui)
                .on_press(move |s: &mut State| s.log_actions(id)),
        )
        .build()
        .on_press(move |s: &mut State| s.open_log(id))
        .on_secondary_press(move |s: &mut State, _, _| s.log_actions(id))
}

/// The pages of this feature.
pub fn page(s: &State, page: Page, ui: &Ui) -> El {
    detail::log_detail_page(s, page, ui)
}
