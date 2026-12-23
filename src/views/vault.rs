use hobel::{col, row, El, Icon};
use hobel_icons as icons;

use crate::state::pages::Page;
use crate::state::{State, VaultSection};
use crate::theme::Ui;
use crate::views::ui::{chip, screen_header, vscroll, GUTTER};

pub(crate) mod discovery;
pub(crate) mod group_editor;
pub(crate) mod host_row;
mod hosts;
pub(crate) mod search;

#[cfg(test)]
mod hosts_tests;
#[cfg(test)]
mod pages_tests;

const SECTIONS: [(VaultSection, &str, &Icon); 5] = [
    (VaultSection::Hosts, "Hosts", &icons::SERVER),
    (VaultSection::Keychain, "Keychain", &icons::KEY),
    (VaultSection::Snippets, "Snippets", &icons::CODE),
    (VaultSection::PortForwards, "Forwards", &icons::ARROW_UP_DOWN),
    (VaultSection::Logs, "Logs", &icons::HISTORY),
];

pub fn vault_screen(s: &State, ui: &Ui) -> El {
    match s.vault_section {
        VaultSection::Hosts => hosts::hosts_screen(s, ui),
        VaultSection::Keychain => super::keychain::keychain_screen(s, ui),
        VaultSection::Snippets => super::snippets::snippets_screen(s, ui),
        VaultSection::PortForwards => super::forwarding::forwarding_screen(s, ui),
        VaultSection::Logs => super::logs::logs_screen(s, ui),
    }
}

/// The frame every section of the Vaults tab uses: the header with the section's actions, the
/// section chips on phones (wide windows have the rail), then the scrolling body.
pub fn section_screen(
    s: &State,
    detail: Option<String>,
    actions: Vec<El>,
    body: impl IntoIterator<Item = El>,
    ui: &Ui,
) -> El {
    let name = SECTIONS
        .iter()
        .find(|(v, ..)| *v == s.vault_section)
        .map_or("Hosts", |(_, name, _)| name);
    let chips = (!ui.wide).then(|| {
        let chips = row().key("vault-sections").w_full().shrink().px(GUTTER).py(4.0).gap(8.0).scroll_x();
        SECTIONS.iter().fold(chips, |r, &(section, name, glyph)| {
            r.child(
                chip(format!("vsec/{name}"), Some(glyph), name, s.vault_section == section, ui)
                    .on_press_tx(move |s: &mut State, tx| {
                        s.vault_section = section;
                        tx.scroll_into_view_in("vault-sections", format!("vsec/{name}"));
                    }),
            )
        })
    });
    col()
        .key("vault-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(screen_header(if ui.wide { name } else { "Vaults" }, detail, actions, ui))
        .children(chips)
        .child(
            vscroll(col().key(format!("section-scroll/{name}")).w_full().grow(1.0).min_h(0.0)).child(
                col()
                    .w_full()
                    .px(GUTTER)
                    .pt(8.0)
                    .pb(32.0)
                    .gap(16.0)
                    .children(body),
            ),
        )
}

/// The pages the hosts feature owns.
pub fn page(s: &State, page: Page, ui: &Ui) -> El {
    match page {
        Page::HostEditor => super::host_editor::host_editor_page(s, ui),
        Page::GroupEditor => group_editor::group_editor_page(s, ui),
        _ => discovery::discovery_page(s, ui),
    }
}
