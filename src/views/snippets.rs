//! The Snippets section: saved commands, the page that edits one and the question a snippet
//! with `{{variables}}` asks.

mod editor;
mod prompt;

use hobel::{text, El};
use hobel_icons as icons;
use openterm_core::{extract_variables, Snippet};

use super::library_parts::{more_button, search_field};
use super::ui::{badge, button, empty_state, group, icon_button, list_row, section_label, ts, BadgeTone, Tone};
use crate::state::library_ui::{first_line, SNIPPET_SEARCH_FROM};
use crate::state::pages::Page;
use crate::state::State;
use crate::theme::Ui;

pub use prompt::snippet_prompt_modal;

pub fn snippets_screen(s: &State, ui: &Ui) -> El {
    let add = icon_button("snippet-add", &icons::PLUS, "New snippet", ui)
        .on_press(|s: &mut State| s.open_snippet_editor(None));
    let detail = match s.vault.snippets.len() {
        0 => None,
        1 => Some("1 snippet".to_owned()),
        n => Some(format!("{n} snippets")),
    };
    super::vault::section_screen(s, detail, vec![add], snippets_body(s, ui), ui)
}

fn snippets_body(s: &State, ui: &Ui) -> Vec<El> {
    let all = &s.vault.snippets;
    if all.is_empty() {
        return vec![empty_state(
            "snippets-empty",
            &icons::CODE,
            "No snippets yet",
            "Save the commands you type often. Run them in any open terminal with one tap.",
            vec![button("snippet-empty-new", "New snippet", Tone::Primary, ui)
                .on_press(|s: &mut State| s.open_snippet_editor(None))],
            ui,
        )];
    }
    let mut body = Vec::new();
    if all.len() > SNIPPET_SEARCH_FROM {
        body.push(search_field(
            "snippet-search",
            "Search snippets",
            &s.library.snippets.search,
            ui,
            |s| &mut s.library.snippets.search,
        ));
    }
    let query = s.library.snippets.search.text.trim().to_lowercase();
    let shown: Vec<&Snippet> = all.iter().filter(|sn| matches(sn, &query)).collect();
    if shown.is_empty() {
        body.push(
            text("No snippet matches your search.")
                .font(ts(14.0, 400.0))
                .color(ui.text_muted)
                .px(4.0),
        );
        return body;
    }
    let folders = s.snippet_folders();
    for folder in &folders {
        let in_folder: Vec<&Snippet> = shown.iter().copied().filter(|sn| sn.folder.as_ref() == Some(folder)).collect();
        if !in_folder.is_empty() {
            body.push(section_label(folder.clone(), ui));
            body.push(group(in_folder.into_iter().map(|sn| snippet_row(sn, ui)), ui));
        }
    }
    let loose: Vec<&Snippet> = shown.iter().copied().filter(|sn| sn.folder.is_none()).collect();
    if !loose.is_empty() {
        if !folders.is_empty() {
            body.push(section_label("No folder", ui));
        }
        body.push(group(loose.into_iter().map(|sn| snippet_row(sn, ui)), ui));
    }
    body
}

fn matches(sn: &Snippet, query: &str) -> bool {
    query.is_empty()
        || sn.label.to_lowercase().contains(query)
        || sn.script.to_lowercase().contains(query)
        || sn.folder.as_deref().is_some_and(|f| f.to_lowercase().contains(query))
        || sn.tags.iter().any(|t| t.to_lowercase().contains(query))
}

fn snippet_row(sn: &Snippet, ui: &Ui) -> El {
    let id = sn.id;
    let vars = extract_variables(&sn.script).len();
    let mut r = list_row(format!("snip/{id}"), sn.label.clone(), ui).mono_detail(first_line(&sn.script));
    if vars > 0 {
        r = r.badge(badge(
            None,
            if vars == 1 { "1 variable".to_owned() } else { format!("{vars} variables") },
            BadgeTone::Accent,
            ui,
        ));
    }
    r.trailing(
        more_button(format!("snip-more/{id}"), format!("More for {}", sn.label), ui)
            .on_press(move |s: &mut State| s.snippet_actions(id)),
    )
    .build()
    .on_press(move |s: &mut State| s.snippet_actions(id))
    .on_secondary_press(move |s: &mut State, _, _| s.snippet_actions(id))
}

/// The pages of this feature.
pub fn page(s: &State, _page: Page, ui: &Ui) -> El {
    editor::snippet_editor_page(s, ui)
}
