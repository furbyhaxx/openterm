//! Vaults > Hosts: search and quick connect, group chips, the host list.

use hobel::{col, el, row, text, El};
use hobel_icons as icons;
use openterm_core::Host;
use uuid::Uuid;

use super::host_row::{host_row, quick_row};
use super::search::search_field;
use super::section_screen;
use crate::state::hosts_ui::{GroupFilter, HostSection};
use crate::state::import_wizard::WizardSource;
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{button, chip, empty_state, group, icon_button, icon_el, section_label, ts, Tone};

/// The list stops growing here, so three columns of rows stay readable on a large window.
const LIST_MAX_W: f32 = 1180.0;
/// Narrowest column of the wide list.
const COLUMN_MIN_W: f32 = 340.0;

pub fn hosts_screen(s: &State, ui: &Ui) -> El {
    let actions = vec![
        icon_button("vault-add-host", &icons::PLUS, "Add host", ui).on_press(|s: &mut State| s.new_host()),
        icon_button("vault-more", &icons::MORE_VERTICAL, "More", ui).on_press(|s: &mut State| s.open_hosts_menu()),
    ];
    let detail = match s.vault.hosts.len() {
        0 => None,
        1 => Some("1 host".to_owned()),
        n => Some(format!("{n} hosts")),
    };
    section_screen(s, detail, actions, [hosts_body(s, ui)], ui)
}

fn hosts_body(s: &State, ui: &Ui) -> El {
    let list = s.host_list();
    let mut body = col().w_full().max_w(LIST_MAX_W).gap(16.0).child(search_field(s, "hosts-search", ui));
    if !s.vault.groups.is_empty() && !s.vault.hosts.is_empty() {
        body = body.child(group_chips(s, ui));
        if let GroupFilter::Group(gid) = s.hosts_ui.filter {
            body = body.child(group_bar(s, gid, ui));
        }
    }
    if let Some(quick) = &list.quick {
        body = body.child(group([quick_row(quick, ui)], ui));
    }
    let query = s.hosts_ui.query.text.trim();
    if list.host_count() == 0 && list.quick.is_none() {
        body = body.child(if s.vault.hosts.is_empty() {
            empty_hosts(s, ui)
        } else {
            no_hosts_shown(s, query, ui)
        });
    }
    for section in list.sections {
        body = body.child(section_el(s, section, ui));
    }
    row().w_full().justify_center().child(body)
}

fn section_el(s: &State, section: HostSection<'_>, ui: &Ui) -> El {
    let mut c = col().w_full().gap(8.0);
    if let Some(title) = &section.title {
        c = c.child(section_label(format!("{title} · {}", section.hosts.len()), ui));
    }
    c.child(host_list(s, &section.hosts, ui))
}

/// The rows of one section: one grouped surface on a phone, cards in a grid on a wide window.
fn host_list(s: &State, hosts: &[&Host], ui: &Ui) -> El {
    if ui.wide {
        let mut grid = el().w_full().auto_fill_columns(COLUMN_MIN_W).gap(12.0);
        for h in hosts {
            grid = grid.child(
                el().w_full()
                    .radius(14.0)
                    .fill(ui.surface)
                    .clip_soft(0.0)
                    .child(host_row(s, h, ui)),
            );
        }
        grid
    } else {
        group(hosts.iter().map(|h| host_row(s, h, ui)), ui)
    }
}

/// The filter chips: everything, each group with its number of hosts, and the ungrouped ones.
fn group_chips(s: &State, ui: &Ui) -> El {
    let filter = s.hosts_ui.filter;
    let mut chips = row().key("group-chips").shrink().gap(8.0).items_center().scroll_x();
    chips = chips.child(
        chip("grp/all", None, format!("All {}", s.vault.hosts.len()), filter == GroupFilter::All, ui)
            .on_press(|s: &mut State| s.filter_group(GroupFilter::All)),
    );
    let mut groups: Vec<_> = s.vault.groups.iter().map(|g| (s.group_path(g.id), g.id)).collect();
    groups.sort_by_key(|(path, _)| path.to_lowercase());
    for (path, gid) in groups {
        let active = filter == GroupFilter::Group(gid);
        chips = chips.child(
            chip(
                format!("grp/{gid}"),
                None,
                format!("{path} {}", s.group_count(gid)),
                active,
                ui,
            )
            .on_press(move |s: &mut State| s.filter_group(GroupFilter::Group(gid)))
            .on_secondary_press(move |s: &mut State, _, _| s.open_group_menu(gid)),
        );
    }
    let ungrouped = s.vault.hosts.iter().filter(|h| s.host_group(h).is_none()).count();
    if ungrouped > 0 {
        chips = chips.child(
            chip(
                "grp/none",
                None,
                format!("Ungrouped {ungrouped}"),
                filter == GroupFilter::Ungrouped,
                ui,
            )
            .on_press(|s: &mut State| s.filter_group(GroupFilter::Ungrouped)),
        );
    }
    chips.w_full()
}

/// The picked group: its path, how many hosts it holds, and its options.
fn group_bar(s: &State, gid: Uuid, ui: &Ui) -> El {
    let path = s.group_path(gid);
    let count = s.group_count(gid);
    row()
        .key("group-bar")
        .w_full()
        .gap(10.0)
        .items_center()
        .child(icon_el(&icons::FOLDER, 18.0, ui.text_muted))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(path.clone()).font(ts(15.0, 600.0)).color(ui.text).truncate())
                .child(
                    text(if count == 1 { "1 host".to_owned() } else { format!("{count} hosts") })
                        .font(ts(12.5, 400.0))
                        .color(ui.text_muted),
                ),
        )
        .child(
            icon_button(format!("grp-more/{gid}"), &icons::MORE_HORIZONTAL, format!("Options for {path}"), ui)
                .on_press(move |s: &mut State| s.open_group_menu(gid)),
        )
}

/// First launch: no hosts yet. Leads to the import wizard first, because a new install usually
/// has an existing server to bring hosts, keys and vaults from.
fn empty_hosts(s: &State, ui: &Ui) -> El {
    let mut actions = vec![
        button("empty-import-server", "Import from a server", Tone::Primary, ui)
            .on_press(|s: &mut State| s.open_import_wizard(WizardSource::Server)),
    ];
    if s.import_wizard.local_source {
        actions.push(
            button("empty-import-device", "Import from this computer", Tone::Neutral, ui)
                .on_press(|s: &mut State| s.open_import_wizard(WizardSource::ThisDevice)),
        );
    }
    actions.push(button("empty-add-host", "Add a host", Tone::Neutral, ui).on_press(|s: &mut State| s.new_host()));
    actions.push(
        button("empty-find-hosts", "Find hosts on the network", Tone::Neutral, ui)
            .on_press(|s: &mut State| s.open_discovery()),
    );
    empty_state(
        "hosts-empty",
        &icons::SERVER,
        "No hosts yet",
        "Bring your hosts, keys and vaults over from a server you already use, or add a host by hand. You can also type user@host above to connect right away.",
        actions,
        ui,
    )
}

/// A search or a group with nothing to show.
fn no_hosts_shown(s: &State, query: &str, ui: &Ui) -> El {
    if !query.is_empty() {
        return empty_state(
            "hosts-no-match",
            &icons::SEARCH,
            format!("No hosts match “{query}”"),
            "Search looks at names, addresses, users, tags and groups. Type user@host to connect to a server that is not saved.",
            Vec::new(),
            ui,
        );
    }
    let place = match s.hosts_ui.filter {
        GroupFilter::Group(g) => s.group_path(g),
        _ => "this view".to_owned(),
    };
    empty_state(
        "hosts-no-match",
        &icons::FOLDER_OPEN,
        format!("No hosts in {place}"),
        "Add a host here, or move one in from its menu.",
        vec![button("empty-add-host", "Add a host", Tone::Primary, ui).on_press(|s: &mut State| s.new_host())],
        ui,
    )
}
