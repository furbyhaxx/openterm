//! The group editor: a name, where it sits, and the defaults its hosts follow.

use hobel::{text, El};
use hobel_icons as icons;

use crate::state::hosts_ui::ZellijMode;
use crate::state::State;
use crate::theme::Ui;
use crate::views::host_editor::parts::{section, theme_cards};
use crate::views::ui::{button, form_field, page, page_header, pick_field, ts, Tone};

pub fn group_editor_page(s: &State, ui: &Ui) -> El {
    let form = &s.hosts_ui.group;
    let siblings: Vec<_> = s.vault.groups.iter().collect();
    let errors = if form.tried_save { form.errors(&siblings) } else { Default::default() };
    let hosts = form.existing.map_or(0, |g| s.group_count(g));
    let title = if form.existing.is_some() { "Edit group" } else { "New group" };
    let detail = form.existing.map(|_| match hosts {
        1 => "1 host".to_owned(),
        n => format!("{n} hosts"),
    });
    let header = page_header(
        title,
        detail,
        vec![button("group-save", "Save", Tone::Primary, ui).on_press(|s: &mut State| s.save_group())],
        ui,
    );

    let parent = form.parent.map(|p| s.group_path(p));
    let login = form
        .identity_id
        .and_then(|id| s.vault.identities.iter().find(|i| i.id == id))
        .map(|i| i.label.clone());
    let zellij = match form.zellij {
        ZellijMode::Default => "Detect",
        ZellijMode::Off => "Off",
        ZellijMode::Attach => "Attach to a session",
        ZellijMode::Picker => "Ask each time",
    };
    let mut defaults = vec![
        text("A host in this group uses these unless it sets its own.")
            .font(ts(13.0, 400.0))
            .color(ui.text_muted)
            .wrap(),
        pick_field(
            "group-login",
            "Default login",
            login.unwrap_or_else(|| "None".to_owned()),
            Some(&icons::USER),
            ui,
        )
        .on_press(|s: &mut State| s.pick_group_login()),
        text("Terminal theme").font(ts(13.0, 600.0)).color(ui.text_muted),
        theme_cards(
            "group-theme",
            form.theme_id.as_deref(),
            |s, id| s.hosts_ui.group.theme_id = id,
            ui,
        ),
        pick_field("group-zellij", "Zellij", zellij, Some(&icons::LAYOUT_GRID), ui)
            .on_press(|s: &mut State| s.pick_group_zellij()),
    ];
    if form.zellij == ZellijMode::Attach {
        defaults.push(
            form_field("group-zellij-session", "Session name", &form.zellij_session, ui, |s| {
                &mut s.hosts_ui.group.zellij_session
            })
            .placeholder("main")
            .build(),
        );
    }

    let mut body = vec![
        section(
            "Group",
            vec![
                form_field("group-name", "Name", &form.name, ui, |s| &mut s.hosts_ui.group.name)
                    .placeholder("Homelab")
                    .error(errors.name.as_deref())
                    .build(),
                pick_field(
                    "group-parent",
                    "Inside",
                    parent.unwrap_or_else(|| "Top level".to_owned()),
                    Some(&icons::FOLDER),
                    ui,
                )
                .on_press(|s: &mut State| s.pick_parent_group()),
            ],
            ui,
        ),
        section("Defaults", defaults, ui),
    ];
    if form.existing.is_some() {
        body.push(
            button("group-delete", "Delete group", Tone::Danger, ui)
                .w_full()
                .on_press(|s: &mut State| s.delete_edited_group()),
        );
        body.push(
            text("Its hosts stay and become ungrouped.")
                .font(ts(13.0, 400.0))
                .color(ui.text_subtle)
                .wrap(),
        );
    }
    page("group-editor", header, body, ui)
}
