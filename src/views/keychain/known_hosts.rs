use hobel::{row, text, El};
use hobel_icons as icons;
use openterm_core::KnownHostEntry;

use crate::state::State;
use crate::theme::Ui;
use crate::views::library_parts::search_field;
use crate::views::ui::{
    callout, empty_state, group, icon_button, list_row, mono, page, page_header, ts, BadgeTone,
};

/// Lists longer than this get a search field.
const SEARCH_FROM: usize = 5;

pub fn known_hosts_page(s: &State, ui: &Ui) -> El {
    let all = &s.vault.known_hosts;
    let detail = match all.len() {
        0 => None,
        1 => Some("1 trusted server".to_owned()),
        n => Some(format!("{n} trusted servers")),
    };
    let header = page_header("Known hosts", detail, Vec::new(), ui);
    if all.is_empty() {
        return page(
            "known-hosts",
            header,
            [empty_state(
                "known-hosts-empty",
                &icons::SHIELD_CHECK,
                "No known hosts yet",
                "When you trust a server the first time you connect, its fingerprint is kept here.",
                Vec::new(),
                ui,
            )],
            ui,
        );
    }
    let query = s.library.keys.known_search.text.trim().to_lowercase();
    let shown: Vec<&KnownHostEntry> = all
        .iter()
        .filter(|k| {
            query.is_empty()
                || k.host_pattern.to_lowercase().contains(&query)
                || k.algorithm.to_lowercase().contains(&query)
                || k.fingerprint_sha256.to_lowercase().contains(&query)
        })
        .collect();
    let mut body = vec![callout(
        &icons::INFO,
        "OpenTerm remembers each server's fingerprint and warns you if it ever changes. If you remove one, OpenTerm asks you to check that server again the next time you connect.",
        BadgeTone::Neutral,
        ui,
    )];
    if all.len() > SEARCH_FROM {
        body.push(search_field(
            "known-search",
            "Search known hosts",
            &s.library.keys.known_search,
            ui,
            |s| &mut s.library.keys.known_search,
        ));
    }
    if shown.is_empty() {
        body.push(
            text("No known host matches your search.")
                .font(ts(14.0, 400.0))
                .color(ui.text_muted)
                .px(4.0),
        );
    } else {
        body.push(group(shown.into_iter().map(|k| known_row(k, ui)), ui));
    }
    page("known-hosts", header, body, ui)
}

fn known_row(k: &KnownHostEntry, ui: &Ui) -> El {
    let id = k.id;
    let detail = row()
        .gap(8.0)
        .items_center()
        .child(text(k.algorithm.clone()).font(ts(12.5, 400.0)).color(ui.text_muted))
        .child(
            text(k.fingerprint_sha256.clone())
                .font(mono(12.0, 400.0))
                .color(ui.text_subtle)
                .truncate(),
        );
    list_row(format!("known-row/{id}"), k.host_pattern.clone(), ui)
        .icon(&icons::SHIELD_CHECK)
        .detail_el(detail)
        .trailing(
            icon_button(
                format!("known-remove/{id}"),
                &icons::TRASH_2,
                format!("Remove {}", k.host_pattern),
                ui,
            )
            .on_press(move |s: &mut State| s.remove_known_host(id)),
        )
        .build_static()
}
