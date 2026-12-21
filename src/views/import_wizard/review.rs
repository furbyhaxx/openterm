//! Steps 3 and 4: the review of what will be added, and the result.

use hobel::{col, el, icon, row, text, El};
use hobel_kit::glyphs;
use openterm_core::MergeReport;

use crate::state::import_wizard::{ImportWizard, LoginAuth, WizardSource};
use crate::state::State;
use crate::theme::{hexa, Palette};
use crate::views::ui::ts;

use super::widgets::{button, card, check_row, enable, section, Tone};

const MAX_HOST_NAMES: usize = 4;

pub(super) fn review_step(s: &State, w: &ImportWizard, p: &Palette) -> (El, Option<El>) {
    let Some(review) = &w.review else {
        return (col(), None);
    };
    let sum = &review.summary;
    let choice = &review.choice;
    let mut body = col().w_full().gap(12.0);

    let mut items = card(p).gap(2.0);
    let mut any_row = false;
    if !sum.hosts.is_empty() {
        any_row = true;
        let mut detail = host_names(&sum.hosts);
        if sum.hosts_existing > 0 {
            detail.push_str(&format!(" · {} already in your vault, skipped", sum.hosts_existing));
        }
        items = items.child(check_row(
            "iw-rv-hosts",
            choice.hosts,
            &counted(sum.hosts.len(), "new host", "new hosts"),
            Some(detail),
            p,
            |s| s.wizard_review_edit(|r| r.choice.hosts = !r.choice.hosts),
        ));
    }
    if sum.forwards > 0 {
        any_row = true;
        items = items.child(check_row(
            "iw-rv-forwards",
            choice.forwards,
            &counted(sum.forwards, "port forward", "port forwards"),
            None,
            p,
            |s| s.wizard_review_edit(|r| r.choice.forwards = !r.choice.forwards),
        ));
    }
    if sum.known_hosts > 0 {
        any_row = true;
        let mut detail = String::new();
        if sum.known_hosts_existing > 0 {
            detail.push_str(&format!("{} already trusted, skipped", sum.known_hosts_existing));
        }
        items = items.child(check_row(
            "iw-rv-known",
            choice.known_hosts,
            &counted(sum.known_hosts, "trusted host key", "trusted host keys"),
            Some(detail).filter(|d| !d.is_empty()),
            p,
            |s| s.wizard_review_edit(|r| r.choice.known_hosts = !r.choice.known_hosts),
        ));
    }
    if !sum.keys.is_empty() {
        any_row = true;
        let mut detail = sum.keys.join(", ");
        if sum.keys_existing > 0 {
            detail.push_str(&format!(" · {} already in your keychain", sum.keys_existing));
        }
        items = items.child(check_row(
            "iw-rv-keys",
            choice.keys,
            &counted(sum.keys.len(), "private key", "private keys"),
            Some(detail),
            p,
            |s| s.wizard_review_edit(|r| r.choice.keys = !r.choice.keys),
        ));
    }
    for (i, (label, report)) in sum.vault_merges.iter().enumerate() {
        any_row = true;
        items = items.child(check_row(
            format!("iw-rv-vault/{i}"),
            choice.vaults.get(i).copied().unwrap_or(false),
            &format!("Vault {label}"),
            Some(merge_detail(report)),
            p,
            move |s| s.wizard_review_edit(|r| {
                if let Some(v) = r.choice.vaults.get_mut(i) {
                    *v = !*v;
                }
            }),
        ));
    }
    if !sum.vault_merges.is_empty() {
        items = items.child(check_row(
            "iw-rv-secrets",
            choice.include_secrets,
            "Include saved keys and passwords",
            Some("From the vault bundle".into()),
            p,
            |s| s.wizard_review_edit(|r| r.choice.include_secrets = !r.choice.include_secrets),
        ));
    }
    if any_row {
        body = body.child(section("WILL BE ADDED", p)).child(items);
    } else {
        body = body.child(
            card(p)
                .child(text("Nothing new to add").font(ts(15.0, 700.0)).color(p.text))
                .child(
                    text(format!(
                        "Everything you picked is already in your vault ({} hosts, {} keys).",
                        sum.hosts_existing, sum.keys_existing
                    ))
                    .font(ts(13.5, 400.0))
                    .color(p.text_muted)
                    .wrap(),
                ),
        );
    }

    if let Some(login) = &w.login {
        let sync_path = review
            .sync_path
            .clone()
            .unwrap_or_else(|| s.vault.sync.remote_path.clone());
        body = body.child(section("THIS SERVER", p)).child(
            card(p)
                .gap(2.0)
                .child(check_row(
                    "iw-rv-save-host",
                    review.save_server,
                    &format!("Save {}@{} as a host", login.user, login.host),
                    Some(match login.auth {
                        LoginAuth::Key { .. } => "Open a terminal or SFTP there; keeps the key you signed in with".to_owned(),
                        _ => "So you can open a terminal or SFTP there".to_owned(),
                    }),
                    p,
                    |s| s.wizard_review_edit(|r| {
                        r.save_server = !r.save_server;
                        if !r.save_server {
                            r.use_as_sync = false;
                        }
                    }),
                ))
                .child(check_row(
                    "iw-rv-sync",
                    review.use_as_sync && review.save_server,
                    "Use it to sync your vault",
                    Some(format!("Encrypted bundle at ~/{sync_path}")),
                    p,
                    |s| s.wizard_review_edit(|r| {
                        r.use_as_sync = !r.use_as_sync;
                        if r.use_as_sync {
                            r.save_server = true;
                        }
                    }),
                )),
        );
    }

    let extra = usize::from(review.save_server) + usize::from(review.use_as_sync);
    let label = match review.selected_total {
        0 if extra == 0 => "Nothing selected".to_owned(),
        0 => "Continue".to_owned(),
        1 => "Import 1 item".to_owned(),
        n => format!("Import {n} items"),
    };
    let ready = review.selected_total > 0 || extra > 0;
    let go = button("iw-import", &label, Tone::Primary, p).grow(1.0);
    let footer = row()
        .w_full()
        .gap(10.0)
        .child(button("iw-back-3", "Back", Tone::Secondary, p).on_press(|s: &mut State| s.wizard_back()))
        .child(enable(go, ready, |s| s.wizard_commit()));
    (body, Some(footer))
}

pub(super) fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn host_names(hosts: &[String]) -> String {
    let shown: Vec<&str> = hosts.iter().take(MAX_HOST_NAMES).map(String::as_str).collect();
    let more = hosts.len().saturating_sub(MAX_HOST_NAMES);
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

pub(super) fn merge_detail(r: &MergeReport) -> String {
    let parts = [
        (r.hosts_added, "host added", "hosts added"),
        (r.hosts_updated, "host updated", "hosts updated"),
        (r.groups_merged, "group", "groups"),
        (r.keys_merged, "key", "keys"),
        (r.identities_merged, "login", "logins"),
        (r.snippets_merged, "snippet", "snippets"),
        (r.forwards_merged, "forward", "forwards"),
    ];
    let text: Vec<String> = parts
        .iter()
        .filter(|(n, _, _)| *n > 0)
        .map(|(n, one, many)| counted(*n, one, many))
        .collect();
    if text.is_empty() {
        "Nothing new in this bundle".into()
    } else {
        text.join(" · ")
    }
}


pub(super) fn done_step(w: &ImportWizard, p: &Palette) -> (El, Option<El>) {
    let mut lines = col().w_full().gap(6.0);
    if let Some(sum) = &w.done {
        let counts = [
            (sum.hosts.len(), "host added", "hosts added"),
            (sum.forwards, "port forward added", "port forwards added"),
            (sum.known_hosts, "trusted host key added", "trusted host keys added"),
            (sum.keys.len(), "key added to the keychain", "keys added to the keychain"),
        ];
        let mut bullets: Vec<String> = counts
            .iter()
            .filter(|(n, _, _)| *n > 0)
            .map(|(n, one, many)| counted(*n, one, many))
            .collect();
        bullets.extend(
            sum.vault_merges
                .iter()
                .map(|(label, r)| format!("Vault {label}: {}", merge_detail(r))),
        );
        for b in bullets {
            lines = lines.child(text(format!("• {b}")).font(ts(14.5, 500.0)).color(p.text).wrap());
        }
        if sum.total() == 0 && w.done_notes.is_empty() {
            lines = lines.child(
                text("Nothing new was added; everything was already in your vault.")
                    .font(ts(14.5, 500.0))
                    .color(p.text_muted)
                    .wrap(),
            );
        }
    }
    for n in &w.done_notes {
        lines = lines.child(text(format!("• {n}")).font(ts(14.5, 500.0)).color(p.text).wrap());
    }

    let body = card(p)
        .key("iw-done")
        .gap(14.0)
        .child(
            row()
                .gap(12.0)
                .items_center()
                .child(
                    el().size(44.0, 44.0)
                        .radius(22.0)
                        .fill(hexa(0x25B478, 40))
                        .center()
                        .child(icon(&glyphs::CHECK, 22.0).color(p.success)),
                )
                .child(text("Everything you picked is in").font(ts(17.0, 700.0)).color(p.text).wrap()),
        )
        .child(lines);
    let footer = row()
        .w_full()
        .gap(10.0)
        .child(
            button("iw-more", "Import more", Tone::Secondary, p)
                .on_press(|s: &mut State| s.open_import_wizard(WizardSource::Server)),
        )
        .child(
            button("iw-finish", "Open vault", Tone::Primary, p)
                .grow(1.0)
                .on_press(|s: &mut State| s.wizard_finish()),
        );
    (body, Some(footer))
}
