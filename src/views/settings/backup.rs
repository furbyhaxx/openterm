//! Backup: an encrypted copy of the vault in a file the user keeps, and the way back in.

use hobel::{col, text, El};
use hobel_icons as icons;
use openterm_core::MergeReport;

use crate::state::import_wizard::WizardSource;
use crate::state::pages::SettingsPage;
use crate::state::settings_ui::{passphrase_strength, BackupImportUi, Strength, MIN_PASSPHRASE};
use crate::state::State;
use crate::theme::Ui;
use crate::views::settings::{block, block_with_note, note_line, title_of};
use crate::views::ui::{
    button, callout, card, empty_state, enabled, fact, form_field, group, list_row, page as page_frame, page_header,
    section_label, switch_row, ts, BadgeTone, Tone,
};

pub fn body(_s: &State, ui: &Ui) -> Vec<El> {
    vec![
        block_with_note(
            "Backup file",
            vec![
                list_row("backup-export", "Export backup", ui)
                    .icon(&icons::UPLOAD)
                    .detail("Save an encrypted copy to a file")
                    .chevron()
                    .build()
                    .on_press(State::open_backup_export),
                list_row("backup-import", "Import backup", ui)
                    .icon(&icons::DOWNLOAD)
                    .detail("Merge a backup file into this vault")
                    .chevron()
                    .build()
                    .on_press(State::open_backup_import),
            ],
            "A backup holds your hosts, keys, saved passwords and snippets, encrypted with a passphrase you choose.",
            ui,
        ),
        block(
            "From another machine",
            vec![list_row("sync-import-server", "Import from a server or computer", ui)
                .icon(&icons::SERVER)
                .detail("SSH config, keys and known hosts")
                .chevron()
                .build()
                .on_press(|s: &mut State| s.open_import_wizard(WizardSource::Server))],
            ui,
        ),
    ]
}

pub fn page(s: &State, which: SettingsPage, ui: &Ui) -> El {
    let (key, content) = match which {
        SettingsPage::ExportBackup => ("export-backup", export_form(s, ui)),
        _ => ("import-backup", import_flow(s, ui)),
    };
    page_frame(key, page_header(title_of(which), None, Vec::new(), ui), content, ui)
}

fn strength_hint(passphrase: &str) -> String {
    match passphrase_strength(passphrase) {
        Strength::Empty => format!("Use at least {MIN_PASSPHRASE} characters. Without it the backup cannot be opened."),
        Strength::TooShort => format!("Too short: use at least {MIN_PASSPHRASE} characters."),
        Strength::Fair => "Fine. Twelve or more characters are much harder to guess.".to_owned(),
        Strength::Strong => "Strong.".to_owned(),
    }
}

fn export_form(s: &State, ui: &Ui) -> Vec<El> {
    let b = &s.settings_ui.backup;
    let mut fields = card(ui)
        .gap(16.0)
        .child(
            form_field("backup-pass", "Passphrase", &b.passphrase, ui, |s| &mut s.settings_ui.backup.passphrase)
                .secret(|s| &mut s.settings_ui.backup.passphrase)
                .help(strength_hint(&b.passphrase.text))
                .build(),
        )
        .child(
            form_field("backup-confirm", "Repeat the passphrase", &b.confirm, ui, |s| {
                &mut s.settings_ui.backup.confirm
            })
            .secret(|s| &mut s.settings_ui.backup.confirm)
            .error(b.error.clone().filter(|e| e.contains("different")))
            .build(),
        );
    if let Some(e) = b.error.as_ref().filter(|e| !e.contains("different") && !e.starts_with("Use at least")) {
        fields = fields.child(callout(&icons::ALERT_CIRCLE, e.clone(), BadgeTone::Danger, ui));
    }
    if let Some(e) = b.error.as_ref().filter(|e| e.starts_with("Use at least")) {
        fields = fields.child(text(e.clone()).font(ts(12.5, 400.0)).color(ui.danger).wrap());
    }
    let go = enabled(
        button("backup-save", if b.busy { "Saving…" } else { "Choose where to save" }, Tone::Primary, ui)
            .w_full()
            .on_press_tx(|s: &mut State, tx| s.backup_export_start(tx)),
        !b.busy,
    );
    vec![
        callout(
            &icons::SHIELD_CHECK,
            "The backup is encrypted with this passphrase. Keep it safe: nobody can reset it, and without it the file cannot be opened.",
            BadgeTone::Accent,
            ui,
        ),
        fields,
        go,
    ]
}

fn import_flow(s: &State, ui: &Ui) -> Vec<El> {
    let b = &s.settings_ui.backup;
    let import = &b.import;
    if let Some(preview) = &import.preview {
        return preview_view(s, preview, ui);
    }
    let Some(file) = &import.file else {
        return vec![
            empty_state(
                "backup-pick",
                &icons::ARCHIVE,
                "Choose a backup",
                "Pick a file made with Export backup. You will be asked for its passphrase.",
                vec![enabled(
                    button("backup-choose", if b.busy { "Reading…" } else { "Choose backup file" }, Tone::Primary, ui)
                        .on_press_tx(|s: &mut State, tx| s.backup_import_choose(tx)),
                    !b.busy,
                )],
                ui,
            ),
        ]
        .into_iter()
        .chain(import.error.as_ref().map(|e| callout(&icons::ALERT_CIRCLE, e.clone(), BadgeTone::Danger, ui)))
        .collect();
    };
    let field = form_field("backup-import-pass", "Passphrase of this backup", &import.passphrase, ui, |s| {
        &mut s.settings_ui.backup.import.passphrase
    })
    .secret(|s| &mut s.settings_ui.backup.import.passphrase)
    .input(|i| i.on_submit(|s: &mut State, _| s.backup_import_open()))
    .error(import.error.clone())
    .build();
    vec![
        group(vec![fact("File", file.name.clone(), true, ui)], ui),
        card(ui).child(field),
        enabled(
            button("backup-open", if b.busy { "Opening…" } else { "Open backup" }, Tone::Primary, ui)
                .w_full()
                .on_press(State::backup_import_open),
            !b.busy,
        ),
        button("backup-choose", "Choose another file", Tone::Quiet, ui)
            .w_full()
            .on_press_tx(|s: &mut State, tx| s.backup_import_choose(tx)),
    ]
}

/// What the report counts, as rows of "3 hosts added".
fn counts(r: &MergeReport) -> Vec<(&'static hobel::Icon, String)> {
    let n = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut rows = Vec::new();
    if r.hosts_added > 0 {
        rows.push((&icons::SERVER, n(r.hosts_added, "host added", "hosts added")));
    }
    if r.hosts_updated > 0 {
        rows.push((&icons::REFRESH_CW, n(r.hosts_updated, "host updated", "hosts updated")));
    }
    if r.groups_merged > 0 {
        rows.push((&icons::FOLDER_OPEN, n(r.groups_merged, "group merged", "groups merged")));
    }
    if r.keys_merged > 0 {
        rows.push((&icons::KEY, n(r.keys_merged, "key merged", "keys merged")));
    }
    if r.identities_merged > 0 {
        rows.push((&icons::KEY, n(r.identities_merged, "login merged", "logins merged")));
    }
    if r.snippets_merged > 0 {
        rows.push((&icons::CODE, n(r.snippets_merged, "snippet merged", "snippets merged")));
    }
    if r.forwards_merged > 0 {
        rows.push((&icons::ARROW_UP_DOWN, n(r.forwards_merged, "port forward merged", "port forwards merged")));
    }
    if r.known_hosts_added > 0 {
        rows.push((&icons::SHIELD_CHECK, n(r.known_hosts_added, "server key will be trusted", "server keys will be trusted")));
    }
    rows
}

fn preview_view(s: &State, preview: &crate::state::settings_ui::BackupPreview, ui: &Ui) -> Vec<El> {
    let _ = s;
    let report = preview.summary.vault_merges.first().map(|(_, r)| r.clone()).unwrap_or_default();
    let rows = counts(&report);
    let nothing = rows.is_empty();
    let list: Vec<El> = if nothing {
        vec![list_row("backup-nothing", "Nothing new in this backup", ui)
            .icon(&icons::CHECK_CIRCLE_2)
            .detail("Everything in it is already in your vault.")
            .build_static()]
    } else {
        rows.into_iter()
            .enumerate()
            .map(|(i, (glyph, label))| list_row(format!("backup-change/{i}"), label, ui).icon(glyph).build_static())
            .collect()
    };
    let go = enabled(
        button("backup-merge", "Merge into this vault", Tone::Primary, ui)
            .w_full()
            .on_press(State::backup_merge),
        !nothing,
    );
    vec![
        col()
            .key("backup-preview")
            .w_full()
            .gap(8.0)
            .child(section_label(if nothing { "Result" } else { "This vault will change" }, ui))
            .child(group(list, ui)),
        group(
            vec![switch_row(
                "backup-secrets",
                "Include saved keys and passwords",
                Some("Off leaves private keys and passwords in the backup out of the merge."),
                preview.include_secrets,
                ui,
                |s: &mut State, _| {
                    let on = s.settings_ui.backup.import.preview.as_ref().is_some_and(|p| !p.include_secrets);
                    s.backup_set_secrets(on);
                },
            )],
            ui,
        ),
        note_line(
            "Where an item exists in both, the copy that was changed last is kept. Nothing in this vault is deleted by the merge unless the backup deleted it more recently.",
            ui,
        ),
        go,
        button("backup-cancel", "Cancel", Tone::Quiet, ui)
            .w_full()
            .on_press(|s: &mut State| s.settings_ui.backup.import = BackupImportUi::default()),
    ]
}
