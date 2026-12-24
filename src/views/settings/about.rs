//! About: the version, where updates stand, and where to find the source and the licence.

use hobel::{col, row, text, Color, El, Tx};
use hobel_icons as icons;
use hobel_kit::{Markdown, MarkdownStyle, Progress};

use crate::state::State;
use crate::theme::Ui;
use crate::updater::{UpdateStatus, CURRENT_VERSION, DEFAULT_GITHUB_REPO};
use crate::views::settings::block;
use crate::views::ui::{
    button, callout, card, group, icon_el, list_row, ListRow, section_label, spinner, switch_row, ts, BadgeTone, Tone,
};

/// Release notes end at the last whole line within this many characters; the link below has the rest.
const NOTES_CHARS: usize = 480;

pub fn body(s: &State, ui: &Ui) -> Vec<El> {
    let notes_url = s
        .updater
        .staged
        .as_ref()
        .map_or_else(|| format!("https://github.com/{DEFAULT_GITHUB_REPO}/releases"), |u| u.release.html_url.clone());
    let repo_url = format!("https://github.com/{DEFAULT_GITHUB_REPO}");
    let link = |glyph, row: ListRow<'_>, url: String| {
        row.icon(glyph)
            .trailing(icon_el(&icons::EXTERNAL_LINK, 18.0, ui.text_subtle))
            .build()
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                if let Err(e) = tx.open_url(&url) {
                    s.notify_error(format!("The link could not be opened: {e}"));
                }
            })
    };
    let auto = if cfg!(target_os = "android") {
        "Looks for a new version at startup and downloads it. You choose when to install."
    } else {
        "Looks for a new version at startup and installs it when you close OpenTerm."
    };
    vec![
        col()
            .key("about-updates")
            .w_full()
            .gap(8.0)
            .child(section_label("Updates", ui))
            .child(update_card(s, ui)),
        group(
            vec![switch_row(
                "set-auto-update",
                "Update automatically",
                Some(auto),
                s.vault.settings.auto_update_enabled,
                ui,
                |s: &mut State, _| {
                    let on = !s.vault.settings.auto_update_enabled;
                    s.set_auto_update(on);
                },
            )],
            ui,
        ),
        block(
            "OpenTerm",
            vec![
                list_row("about-version", "Version", ui).icon(&icons::INFO).value(CURRENT_VERSION).build_static(),
                link(
                    &icons::BOOK_OPEN,
                    list_row("about-notes", "Release notes", ui).detail("What changed in each version"),
                    notes_url,
                ),
                link(
                    &icons::CODE,
                    list_row("about-repo", "Source code", ui).mono_detail(format!("github.com/{DEFAULT_GITHUB_REPO}")),
                    repo_url,
                ),
                list_row("about-licence", "Licence", ui)
                    .icon(&icons::FILE_TEXT)
                    .detail("MIT licence")
                    .build_static(),
            ],
            ui,
        ),
    ]
}

/// The start of the release notes in whole lines: no Markdown mark is cut in two and no heading stands
/// without its text.
pub(super) fn notes_opening(notes: &str) -> &str {
    let (mut chars, mut read, mut end) = (0, 0, 0);
    for line in notes.split_inclusive('\n') {
        chars += line.chars().count();
        if end > 0 && chars > NOTES_CHARS {
            break;
        }
        read += line.len();
        if !line.trim().is_empty() && !line.starts_with('#') {
            end = read;
        }
    }
    notes[..end].trim()
}

/// The opening of the notes. Links are plain words: too small for a finger, and the row below opens the page.
fn release_notes(notes: &str, ui: &Ui) -> Option<El> {
    let opening = notes_opening(notes);
    if opening.is_empty() {
        return None;
    }
    let more = if opening.len() < notes.trim().len() { "\n\n…" } else { "" };
    let title = ts(13.0, 600.0);
    let style = (1..=3)
        .fold(MarkdownStyle::from_kit(&ui.k), |style, level| {
            style.heading_font(level, title).heading_margin(level, 8.0, 4.0)
        })
        .body_font(ts(13.0, 400.0))
        .text(ui.text_muted)
        .strong_color(ui.text)
        .heading_color(ui.text)
        .link(ui.text_muted)
        .link_underline(Color::TRANSPARENT)
        .paragraph_margin(0.0, 8.0)
        .list(20.0, 4.0);
    Some(Markdown::new(format!("{opening}{more}")).style(style).build(&ui.k))
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

fn headline(lead: El, title: String, detail: Option<String>, ui: &Ui) -> El {
    let mut copy = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(text(title).font(ts(15.0, 600.0)).color(ui.text).wrap());
    if let Some(d) = detail {
        copy = copy.child(text(d).font(ts(13.0, 400.0)).color(ui.text_muted).wrap());
    }
    row().w_full().gap(12.0).items_start().child(lead).child(copy)
}

fn check_button(label: &'static str, tone: Tone, ui: &Ui) -> El {
    button("about-check", label, tone, ui)
        .w_full()
        .on_press_tx(|s: &mut State, tx| s.check_for_updates(true, tx))
}

fn update_card(s: &State, ui: &Ui) -> El {
    let u = &s.updater;
    let mut c = card(ui).key("about-update-card");
    match &u.status {
        UpdateStatus::Idle => {
            c = c
                .child(headline(
                    icon_el(&icons::REFRESH_CW, 22.0, ui.text_muted),
                    format!("OpenTerm {CURRENT_VERSION}"),
                    Some("Check whether a newer version is available.".into()),
                    ui,
                ))
                .child(check_button("Check for updates", Tone::Primary, ui));
        }
        UpdateStatus::Checking => {
            c = c.child(headline(spinner(22.0, ui), "Checking for updates…".into(), None, ui));
        }
        UpdateStatus::UpToDate => {
            c = c
                .child(headline(
                    icon_el(&icons::CHECK_CIRCLE_2, 22.0, ui.success),
                    "OpenTerm is up to date".into(),
                    Some(format!("Version {CURRENT_VERSION} is the newest.")),
                    ui,
                ))
                .child(check_button("Check again", Tone::Neutral, ui));
        }
        UpdateStatus::Downloading { version } => {
            let (got, total) = u.progress.unwrap_or((0, 0));
            let (frac, detail) = if total > 0 {
                (Some(got as f32 / total as f32), format!("{} of {}", megabytes(got), megabytes(total)))
            } else {
                (None, megabytes(got))
            };
            c = c
                .child(headline(spinner(22.0, ui), format!("Downloading version {version}"), Some(detail), ui))
                .child(Progress::new(frac).label("Download").build(&ui.k).key("about-progress"));
        }
        UpdateStatus::Ready { version } => {
            let android = cfg!(target_os = "android");
            let detail = if android {
                "Android opens its installer when you tap Install."
            } else {
                "Install now, or it installs when you close OpenTerm."
            };
            c = c.child(headline(
                icon_el(&icons::DOWNLOAD, 22.0, ui.accent),
                format!("Version {version} is ready"),
                Some(detail.into()),
                ui,
            ));
            if let Some(staged) = &u.staged {
                if let Some(notes) = release_notes(&staged.release.notes, ui) {
                    c = c.child(notes);
                }
                if staged.permission_needed {
                    c = c.child(callout(
                        &icons::ALERT_TRIANGLE,
                        "Android needs your OK first. Allow installs from OpenTerm in its settings, then tap Install again.",
                        BadgeTone::Warning,
                        ui,
                    ));
                }
            }
            c = c
                .child(
                    button("about-install", if android { "Install" } else { "Install now" }, Tone::Primary, ui)
                        .w_full()
                        .on_press(State::install_staged_update),
                )
                .child(
                    button("about-skip", "Skip this version", Tone::Quiet, ui)
                        .w_full()
                        .on_press(State::skip_staged_update),
                );
        }
        UpdateStatus::NoCompatibleBuild { version } => {
            c = c
                .child(callout(
                    &icons::ALERT_TRIANGLE,
                    format!("Version {version} has no build for this device yet."),
                    BadgeTone::Warning,
                    ui,
                ))
                .child(check_button("Check again", Tone::Neutral, ui));
        }
        UpdateStatus::Installed { version } => {
            c = c.child(headline(
                icon_el(&icons::CHECK_CIRCLE_2, 22.0, ui.success),
                format!("Version {version} is installed"),
                Some("Restart OpenTerm to use it.".into()),
                ui,
            ));
        }
        UpdateStatus::Failed(why) => {
            c = c
                .child(callout(&icons::ALERT_CIRCLE, why.clone(), BadgeTone::Danger, ui))
                .child(check_button("Try again", Tone::Neutral, ui));
        }
    }
    c
}
