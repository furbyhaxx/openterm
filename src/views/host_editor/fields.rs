//! The host editor's first sections: address, sign-in and organising.

use hobel::{col, row, text, El, InputMode};
use hobel_icons as icons;

use super::parts::{foldable, removable_chip, section};
use crate::state::hosts_ui::{FormSection, HostFormErrors, SignIn};
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{button, form_field, pick_field, switch_row, ts, Tone};

pub fn address(s: &State, errors: &HostFormErrors, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let i = &form.inputs;
    let label = i.label.text.trim();
    let same_name = !label.is_empty()
        && s.vault
            .hosts
            .iter()
            .any(|h| Some(h.id) != form.existing && h.label.eq_ignore_ascii_case(label));
    let name_help = if same_name {
        "Another host has this name too. That works, but they are harder to tell apart."
    } else {
        "Shown in lists. Leave empty to use the hostname."
    };
    let user = form_field("he-user", "User", &i.username, ui, |s| &mut s.hosts_ui.host.inputs.username)
        .placeholder("root")
        .help("Empty uses the default login.")
        .input(|t| t.autofill(hobel::Autofill::Username))
        .build();
    let port = form_field("he-port", "Port", &i.port, ui, |s| &mut s.hosts_ui.host.inputs.port)
        .placeholder("22")
        .error(errors.port.as_deref())
        .input(|t| t.input_mode(InputMode::Numeric).autofill(hobel::Autofill::Off))
        .build();
    section(
        "Address",
        vec![
            form_field("he-label", "Name", &i.label, ui, |s| &mut s.hosts_ui.host.inputs.label)
                .placeholder("devsrv01")
                .help(name_help)
                .build(),
            form_field("he-host", "Hostname or IP address", &i.hostname, ui, |s| {
                &mut s.hosts_ui.host.inputs.hostname
            })
            .mono()
            .placeholder("10.0.55.50 or server.example.com")
            .error(errors.hostname.as_deref())
            .input(|t| t.input_mode(InputMode::Url).autofill(hobel::Autofill::Off))
            .build(),
            row()
                .w_full()
                .gap(10.0)
                .items_start()
                .child(col().grow(1.0).min_w(0.0).child(user))
                .child(col().w(112.0).shrink().child(port)),
        ],
        ui,
    )
}

pub fn sign_in(s: &State, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let i = &form.inputs;
    let method = form.values.method;
    let method_name = match method {
        SignIn::Auto => "Automatic",
        SignIn::Password => "Password",
        SignIn::Key => "Key from the keychain",
        SignIn::KeyFile => "Key file",
        SignIn::Login => "Shared login",
    };
    let mut body = vec![
        pick_field("he-signin", "Sign in with", method_name, None, ui).on_press(|s: &mut State| s.pick_sign_in()),
    ];
    match method {
        SignIn::Auto => body.push(note(
            "Tries the keys on this device first, then asks for a password when connecting.",
            ui,
        )),
        SignIn::Password => {
            body.push(
                form_field("he-password", "Password", &i.password, ui, |s| &mut s.hosts_ui.host.inputs.password)
                    .secret(|s| &mut s.hosts_ui.host.inputs.password)
                    .help("Saved in your vault, encrypted. Leave empty to be asked each time.")
                    .input(|t| t.autofill(hobel::Autofill::CurrentPassword))
                    .build(),
            );
            if !i.password.text.is_empty() {
                let password = i.password.text.clone();
                body.push(
                    button("he-copy-password", "Copy password", Tone::Quiet, ui).on_press_tx(
                        move |s: &mut State, tx| s.copy_secret(password.clone(), "Password", tx),
                    ),
                );
            }
        }
        SignIn::Key => {
            let key = form
                .values
                .key_id
                .and_then(|id| s.vault.keys.iter().find(|k| k.id == id))
                .map(|k| k.label.clone());
            body.push(
                pick_field(
                    "he-key",
                    "Key",
                    key.unwrap_or_else(|| "Choose a key".to_owned()),
                    Some(&icons::KEY),
                    ui,
                )
                .on_press(|s: &mut State| s.pick_key()),
            );
            if s.vault.keys.is_empty() {
                body.push(note("There are no keys yet. Add one under Vaults, Keychain.", ui));
            }
        }
        SignIn::KeyFile => body.push(
            form_field("he-keyfile", "Private key file", &i.key_file, ui, |s| {
                &mut s.hosts_ui.host.inputs.key_file
            })
            .mono()
            .placeholder("~/.ssh/id_ed25519")
            .help("The file is read on this computer each time you connect.")
            .build(),
        ),
        SignIn::Login => {
            let login = form
                .values
                .identity_id
                .and_then(|id| s.vault.identities.iter().find(|x| x.id == id))
                .map(|x| x.label.clone());
            body.push(
                pick_field(
                    "he-login",
                    "Shared login",
                    login.unwrap_or_else(|| "Choose a login".to_owned()),
                    Some(&icons::USER),
                    ui,
                )
                .on_press(|s: &mut State| s.pick_login()),
            );
            body.push(note("Its user name and its password or key are used for this host.", ui));
        }
    }
    section("Sign in", body, ui)
}

fn note(body: &str, ui: &Ui) -> El {
    text(body.to_owned()).font(ts(13.0, 400.0)).color(ui.text_muted).wrap()
}

pub fn organise(s: &State, ui: &Ui) -> El {
    let form = &s.hosts_ui.host;
    let v = &form.values;
    let group = v
        .group_id
        .filter(|g| s.vault.groups.iter().any(|x| x.id == *g))
        .map(|g| s.group_path(g));
    let n = v.tags.len();
    let mut summary = vec![group.clone().unwrap_or_else(|| "No group".to_owned())];
    if n > 0 {
        summary.push(if n == 1 { "1 tag".to_owned() } else { format!("{n} tags") });
    }
    if v.pinned {
        summary.push("Pinned".to_owned());
    }
    let mut tags = col().w_full().gap(10.0).child(
        form_field("he-tag", "Tags", &form.inputs.tag, ui, |s| &mut s.hosts_ui.host.inputs.tag)
            .placeholder("Add a tag")
            .help("Press Enter to add. Separate several with commas.")
            .input(|t| {
                t.on_submit(|s: &mut State, _| s.hosts_ui.host.commit_tags()).trailing(
                    crate::views::ui::icon_button("he-tag-add", &icons::PLUS, "Add tag", ui)
                        .on_press(|s: &mut State| s.hosts_ui.host.commit_tags()),
                )
            })
            .build(),
    );
    if n > 0 {
        let mut chips = row().key("he-tags").w_full().gap(8.0).flex_wrap();
        for (at, tag) in v.tags.iter().enumerate() {
            chips = chips.child(
                removable_chip(format!("he-tag/{at}"), tag, format!("Remove tag {tag}"), ui)
                    .on_press(move |s: &mut State| s.remove_tag(at)),
            );
        }
        tags = tags.child(chips);
    }
    foldable(
        FormSection::Organise,
        "Organise",
        summary.join(" · "),
        form.is_open(FormSection::Organise),
        vec![
            pick_field(
                "he-group",
                "Group",
                group.unwrap_or_else(|| "No group".to_owned()),
                Some(&icons::FOLDER),
                ui,
            )
            .on_press(|s: &mut State| s.pick_host_group()),
            tags,
            pick_field(
                "he-os",
                "System",
                crate::state::host_actions::os_name(v.os),
                Some(crate::views::vault::host_row::os_glyph(v.os)),
                ui,
            )
            .on_press(|s: &mut State| s.pick_os()),
        ],
        vec![
            switch_row(
                "he-pin",
                "Pin to top",
                Some("Pinned hosts come first in the list."),
                v.pinned,
                ui,
                |s: &mut State, _| s.hosts_ui.host.values.pinned = !s.hosts_ui.host.values.pinned,
            ),
        ],
        ui,
    )
}
