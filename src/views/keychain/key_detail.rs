use hobel::{col, row, text, El};
use hobel_icons as icons;
use openterm_core::SshKeyRecord;
use uuid::Uuid;

use crate::state::library_ui::{key_text_is_protected, Deploy};
use crate::state::State;
use crate::theme::Ui;
use crate::views::library_parts::fact_row;
use crate::views::ui::{
    button, callout, card, enabled, form_field, group, icon_button, icon_text_button, list_row, page,
    editor_header, page_header, section_label, spinner, ts, BadgeTone, Tone,
};

pub fn key_detail_page(s: &State, id: Uuid, ui: &Ui) -> El {
    let Some(key) = s.vault.keys.iter().find(|k| k.id == id) else {
        return page(
            "key-gone",
            page_header("Key", None, Vec::new(), ui),
            [callout(&icons::ALERT_TRIANGLE, "This key does not exist any more.", BadgeTone::Warning, ui)],
            ui,
        );
    };
    let detail = &s.library.keys.detail;
    let kind = Some(key.kind.label().to_owned());
    let header = if detail.renamed().is_some() {
        let save = button("key-rename-save", "Save", Tone::Primary, ui).on_press(|s: &mut State| s.rename_key());
        editor_header(key.label.clone(), kind, save, ui)
    } else {
        page_header(key.label.clone(), kind, Vec::new(), ui)
    };

    let mut body = vec![
        card(ui).child(
            form_field("key-label", "Name", &detail.label, ui, |s| &mut s.library.keys.detail.label)
                .input(|i| i.on_submit(|s: &mut State, _| s.rename_key()))
                .build(),
        ),
        facts(key, ui),
    ];
    body.extend(used_by(s, key, ui));
    body.push(actions_block(s, key, ui));
    page("key-detail", header, body, ui)
}

fn facts(key: &SshKeyRecord, ui: &Ui) -> El {
    let fingerprint = key.fingerprint_sha256.clone();
    let public = key.public_key_openssh.clone();
    let share = public.clone();
    let copy_public = public.clone();
    let private = match &key.private_key_pem {
        None => "Not stored. You can install this key on servers, but it cannot sign you in.",
        Some(pem) if key.passphrase.is_some() || key_text_is_protected(pem) => {
            "In this vault, protected by a passphrase"
        }
        Some(_) => "In this vault, without a passphrase",
    };
    group(
        [
            fact_row(
                "Fingerprint",
                &key.fingerprint_sha256,
                true,
                vec![icon_button("key-copy-fp", &icons::COPY, "Copy fingerprint", ui).on_press_tx(
                    move |s: &mut State, tx| s.copy_text(fingerprint.clone(), "Fingerprint copied.", tx),
                )],
                ui,
            ),
            fact_row(
                "Public key",
                &public,
                true,
                vec![
                    icon_button("key-copy-pub", &icons::COPY, "Copy public key", ui).on_press_tx(
                        move |s: &mut State, tx| s.copy_text(copy_public.clone(), "Public key copied.", tx),
                    ),
                    icon_button("key-share-pub", &icons::SHARE, "Share public key", ui)
                        .on_press_tx(move |_: &mut State, tx| tx.share_text(share.clone())),
                ],
                ui,
            ),
            fact_row("Private key", private, false, Vec::new(), ui),
        ],
        ui,
    )
}

fn used_by(s: &State, key: &SshKeyRecord, ui: &Ui) -> Vec<El> {
    let users = s.key_users(key.id);
    let mut rows = Vec::new();
    for (id, label) in &users.hosts {
        let address = s
            .vault
            .hosts
            .iter()
            .find(|h| h.id == *id)
            .map(|h| h.display_address())
            .unwrap_or_default();
        rows.push(
            list_row(format!("key-host/{id}"), label.clone(), ui)
                .icon(&icons::SERVER)
                .mono_detail(address)
                .build_static(),
        );
    }
    for (id, label) in &users.logins {
        rows.push(
            list_row(format!("key-login/{id}"), label.clone(), ui)
                .icon(&icons::USER)
                .detail("Login")
                .build_static(),
        );
    }
    let list = if rows.is_empty() {
        callout(
            &icons::INFO,
            "No host or login uses this key yet. Install it on a server, then choose it in the host's settings.",
            BadgeTone::Neutral,
            ui,
        )
    } else {
        group(rows, ui)
    };
    vec![section_label("Used by", ui), list]
}

fn actions_block(s: &State, key: &SshKeyRecord, ui: &Ui) -> El {
    let id = key.id;
    let deploy = &s.library.keys.detail.deploy;
    let running = matches!(deploy, Deploy::Running { .. });
    let mut c = col().w_full().gap(10.0).child(enabled(
        icon_text_button("key-install", &icons::UPLOAD, "Install on a server…", Tone::Primary, ui)
            .on_press(move |s: &mut State| s.ask_install_key(id)),
        !running,
    ));
    if let Some(status) = deploy_status(s, id, deploy, ui) {
        c = c.child(status);
    }
    if key.private_key_pem.is_some() {
        c = c.child(
            icon_text_button("key-export", &icons::DOWNLOAD, "Export private key…", Tone::Neutral, ui)
                .on_press(move |s: &mut State| s.ask_export_private_key(id)),
        );
    }
    c.child(
        icon_text_button("key-delete", &icons::TRASH_2, "Delete key", Tone::Danger, ui)
            .on_press(move |s: &mut State| s.ask_delete_key(id)),
    )
}

fn deploy_status(s: &State, key_id: Uuid, deploy: &Deploy, ui: &Ui) -> Option<El> {
    let use_button = |host_id: Uuid, host: &str| {
        let already = s.vault.hosts.iter().any(|h| h.id == host_id && h.key_id == Some(key_id));
        (!already).then(|| {
            button("key-use-for-host", format!("Sign in to {host} with this key"), Tone::Neutral, ui)
                .on_press(move |s: &mut State| s.use_key_for_host(key_id, host_id))
        })
    };
    Some(match deploy {
        Deploy::Idle => return None,
        Deploy::Running { host } => row()
            .key("key-deploy-running")
            .w_full()
            .gap(12.0)
            .padding(14.0)
            .radius(12.0)
            .items_center()
            .fill(ui.surface)
            .child(spinner(20.0, ui))
            .child(text(format!("Installing on {host}…")).font(ts(14.0, 500.0)).color(ui.text)),
        Deploy::Added { host_id, host } => deploy_result(
            callout(
                &icons::CHECK_CIRCLE_2,
                format!("Installed on {host}. Its authorized keys now include this key."),
                BadgeTone::Success,
                ui,
            ),
            use_button(*host_id, host),
        ),
        Deploy::AlreadyThere { host_id, host } => deploy_result(
            callout(
                &icons::INFO,
                format!("{host} already trusts this key. Nothing was changed."),
                BadgeTone::Accent,
                ui,
            ),
            use_button(*host_id, host),
        ),
        Deploy::Failed { host, reason } => callout(
            &icons::ALERT_CIRCLE,
            format!("The key could not be installed on {host}: {reason}. Check that you can still sign in to it."),
            BadgeTone::Danger,
            ui,
        ),
    })
}

fn deploy_result(note: El, use_button: Option<El>) -> El {
    col().key("key-deploy-result").w_full().gap(10.0).child(note).children(use_button)
}
