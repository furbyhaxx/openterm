use hobel::{col, el, row, text, El};
use openterm_core::Host;

use crate::state::import_wizard::WizardSource;
use crate::state::{HostEditorDraft, State, VaultSection};
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts, vscroll};

pub fn vault_screen(s: &State, p: &Palette) -> El {
    let header = row()
        .key("vault-header")
        .w_full()
        .px(16.0)
        .py(14.0)
        .justify_between()
        .items_center()
        .child(
            col()
                .gap(2.0)
                .child(text("Vault").font(ts(24.0, 700.0)).color(p.text))
                .child(
                    text(format!(
                        "{} hosts · {} keys · {} snippets",
                        s.vault.hosts.len(),
                        s.vault.keys.len(),
                        s.vault.snippets.len()
                    ))
                    .font(ts(12.0, 400.0))
                    .color(p.text_muted),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .items_center()
                .child(
                    el()
                        .key("vault-import")
                        .min_h(44.0)
                        .px(14.0)
                        .radius(10.0)
                        .fill(p.surface_elevated)
                        .border(1.0, p.border)
                        .center()
                        .label("Import hosts and keys")
                        .on_press(|s: &mut State| s.open_import_wizard(WizardSource::Server))
                        .child(text("Import").font(ts(14.0, 600.0)).color(p.text)),
                )
                .child(
                    el()
                        .key("vault-add-host")
                        .min_h(44.0)
                        .px(14.0)
                        .radius(10.0)
                        .fill(p.accent)
                        .center()
                        .label("Add Host")
                        .on_press(new_host_editor)
                        .child(text("+ Host").font(ts(14.0, 700.0)).color(p.accent_text)),
                ),
        );

    let sections = row().key("vault-sections").w_full().px(16.0).py(4.0).gap(6.0).scroll_x();
    let sections = [
        (VaultSection::Hosts, "Hosts"),
        (VaultSection::Keychain, "Keychain"),
        (VaultSection::Snippets, "Snippets"),
        (VaultSection::PortForwards, "Forwards"),
        (VaultSection::Logs, "Logs"),
    ]
    .into_iter()
    .fold(sections, |r, (sec, lbl)| {
        let active = s.vault_section == sec;
        r.child(
            el()
                .key(format!("vsec/{lbl}"))
                .min_h(44.0)
                .px(16.0)
                .radius(22.0)
                .center()
                .fill(if active { p.accent } else { p.surface })
                .border(1.0, if active { p.accent } else { p.border_subtle })
                .label(lbl)
                .on_press(move |s: &mut State| s.vault_section = sec)
                .child(
                    text(lbl)
                        .font(ts(13.0, 600.0))
                        .color(if active { p.accent_text } else { p.text_muted }),
                ),
        )
    });

    let body = match s.vault_section {
        VaultSection::Hosts => hosts_section(s, p),
        VaultSection::Keychain => super::keychain::keychain_screen(s, p),
        VaultSection::Snippets => super::snippets::snippets_screen(s, p),
        VaultSection::PortForwards => super::forwarding::forwarding_screen(s, p),
        VaultSection::Logs => super::logs::logs_screen(s, p),
    };

    col()
        .key("vault-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(header)
        .child(sections)
        .child(el().h(8.0))
        .child(
            vscroll(col().w_full().grow(1.0).min_h(0.0))
                .px(16.0)
                .py(4.0)
                .gap(10.0)
                .child(body)
                .child(el().h(80.0)),
        )
}

fn hosts_section(s: &State, p: &Palette) -> El {
    let mut wrap = col().w_full().gap(10.0);

    wrap = wrap.child(
        row()
            .key("quick-connect-bar")
            .w_full()
            .px(12.0)
            .py(4.0)
            .gap(8.0)
            .radius(12.0)
            .fill(p.surface)
            .border(1.0, p.border)
            .items_center()
            .child(text(">_").font(mono(13.0, 700.0)).color(p.accent))
            .child(
                col().grow(1.0).min_w(0.0).child(
                    single_input(
                        "quick-connect-input",
                        &s.edits.quick_connect,
                        "ssh user@host -p 22",
                        p,
                        false,
                        |s| &mut s.edits.quick_connect,
                    )
                    .py(14.0)
                    .on_submit(|s: &mut State, tx| {
                        s.quick_connect_input = s.edits.quick_connect.text.clone();
                        s.edits.quick_connect = hobel::TextEdit::default();
                        s.quick_connect(tx);
                    }),
                ),
            )
            .child(
                el()
                    .key("quick-connect-go")
                    .min_h(44.0)
                    .px(14.0)
                    .radius(10.0)
                    .center()
                    .fill(p.accent)
                    .label("Connect")
                    .on_press_tx(|s: &mut State, tx| {
                        s.quick_connect_input = s.edits.quick_connect.text.clone();
                        s.edits.quick_connect = hobel::TextEdit::default();
                        s.quick_connect(tx);
                    })
                    .child(text("Go").font(ts(14.0, 700.0)).color(p.accent_text)),
            ),
    );

    if !s.vault.groups.is_empty() {
        let mut filter_row = row().w_full().gap(6.0).scroll_x();
        let all_active = s.selected_group_id.is_none();
        filter_row = filter_row.child(
            el()
                .key("grp/all")
                .min_h(44.0)
                .px(14.0)
                .radius(22.0)
                .center()
                .fill(if all_active { p.surface_elevated } else { p.bg })
                .border(1.0, if all_active { p.accent } else { p.border_subtle })
                .label("All groups")
                .on_press(|s: &mut State| s.selected_group_id = None)
                .child(
                    text("All")
                        .font(ts(13.0, 600.0))
                        .color(if all_active { p.accent } else { p.text_muted }),
                ),
        );
        for g in &s.vault.groups {
            let gid = g.id;
            let active = s.selected_group_id == Some(gid);
            filter_row = filter_row.child(
                el()
                    .key(format!("grp/{gid}"))
                    .min_h(44.0)
                    .px(14.0)
                    .radius(22.0)
                    .center()
                    .fill(if active { p.surface_elevated } else { p.bg })
                    .border(1.0, if active { p.accent } else { p.border_subtle })
                    .label(g.name.clone())
                    .on_press(move |s: &mut State| s.selected_group_id = Some(gid))
                    .child(
                        text(g.name.clone())
                            .font(ts(13.0, 600.0))
                            .color(if active { p.accent } else { p.text_muted }),
                    ),
            );
        }
        wrap = wrap.child(filter_row);
    }

    let hosts = s.filtered_hosts();
    if s.vault.hosts.is_empty() {
        wrap = wrap.child(empty_vault_card(s, p));
    } else if hosts.is_empty() {
        wrap = wrap.child(
            col()
                .key("hosts-no-match")
                .w_full()
                .padding(20.0)
                .radius(14.0)
                .fill(p.surface)
                .border(1.0, p.border_subtle)
                .center()
                .child(
                    text("No hosts match the current filter.")
                        .font(ts(14.0, 500.0))
                        .color(p.text_muted),
                ),
        );
    } else {
        for h in hosts {
            wrap = wrap.child(host_card(h, p));
        }
    }

    wrap = wrap.child(
        col()
            .key("lan-discover-card")
            .w_full()
            .padding(14.0)
            .radius(14.0)
            .fill(p.surface)
            .border(1.0, p.border_subtle)
            .gap(8.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        text("Local Network Discovery (port 22)")
                            .font(ts(13.0, 600.0))
                            .color(p.text),
                    )
                    .child(
                        el()
                            .key("lan-scan-btn")
                            .min_h(44.0)
                            .px(14.0)
                            .radius(10.0)
                            .center()
                            .fill(p.surface_elevated)
                            .label("Scan LAN")
                            .on_press(|s: &mut State| {
                                let pfx = s.edits.lan_prefix.text.clone();
                                s.lan_prefix = pfx.clone();
                                s.scan_lan_ssh(pfx);
                            })
                            .child(
                                text(if s.lan_scanning { "Scanning..." } else { "Scan" })
                                    .font(ts(13.5, 600.0))
                                    .color(p.accent),
                            ),
                    ),
            )
            .child(single_input(
                "lan-prefix-input",
                &s.edits.lan_prefix,
                "10.0.55",
                p,
                false,
                |s| &mut s.edits.lan_prefix,
            )
            .py(14.0))
            .child(if s.lan_results.is_empty() {
                text("Tap Scan to find reachable SSH hosts on your subnet.")
                    .font(ts(11.5, 400.0))
                    .color(p.text_subtle)
            } else {
                text(format!("Found: {}", s.lan_results.join(", ")))
                    .font(mono(12.0, 500.0))
                    .color(p.success)
            }),
    );

    wrap
}

fn host_card(h: &Host, p: &Palette) -> El {
    let hid = h.id;
    let edit_draft = HostEditorDraft {
        existing_id: Some(h.id),
        label: h.label.clone(),
        hostname: h.hostname.clone(),
        port: h.port.to_string(),
        username: h.username.clone(),
        password: h.password.clone().unwrap_or_default(),
        identity_file_path: h.identity_file_path.clone().unwrap_or_default(),
        proxy_jump: h.proxy_jump_spec.clone().unwrap_or_default(),
        startup_command: h.startup_command.clone().unwrap_or_default(),
        default_sftp_path: h.default_sftp_path.clone().unwrap_or_default(),
        tags: h.tags.join(", "),
        os_icon: h.os_icon,
        zellij_mode: h.zellij.clone(),
        zellij_session: match &h.zellij {
            openterm_core::ZellijPolicy::AutoAttach { session } => session.clone(),
            _ => "main".into(),
        },
        forward_agent: h.forward_agent,
        pinned: h.pinned,
        group_id: h.group_id,
        key_id: h.key_id,
        identity_id: h.identity_id,
        theme_id: h.theme_id.clone(),
    };

    let mut meta = row().gap(6.0).items_center();
    meta = meta.child(
        text(h.display_address())
            .font(mono(12.0, 400.0))
            .color(p.text_muted),
    );
    if !matches!(h.zellij, openterm_core::ZellijPolicy::Off) {
        meta = meta.child(
            el().px(6.0)
                .py(1.5)
                .radius(5.0)
                .fill(p.accent_soft)
                .child(text("Z").font(ts(10.0, 700.0)).color(p.badge_zellij)),
        );
    }

    row()
        .key(format!("host-card/{hid}"))
        .w_full()
        .padding(12.0)
        .gap(12.0)
        .radius(14.0)
        .fill(p.surface)
        .border(1.0, p.border_subtle)
        .items_center()
        .label(format!("Connect {}", h.label))
        .on_press_tx(move |s: &mut State, tx| s.connect_host(hid, tx))
        .child(
            el().w(42.0)
                .h(42.0)
                .radius(11.0)
                .fill(p.surface_elevated)
                .border(1.0, p.border)
                .center()
                .child(
                    text(h.os_icon.short_label())
                        .font(mono(10.5, 700.0))
                        .color(p.accent),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .gap(6.0)
                        .items_center()
                        .child(text(h.label.clone()).font(ts(15.0, 600.0)).color(p.text))
                        .child(if h.pinned {
                            text("★").font(ts(11.0, 700.0)).color(p.warning)
                        } else {
                            text("")
                        }),
                )
                .child(meta),
        )
        .child(
            row()
                .gap(6.0)
                .child(
                    el()
                        .key(format!("host-sftp/{hid}"))
                        .w(44.0)
                        .h(44.0)
                        .center()
                        .radius(10.0)
                        .fill(p.surface_elevated)
                        .label(format!("SFTP {}", h.label))
                        .on_press(move |s: &mut State| s.open_sftp_for_host(hid))
                        .child(text("⇄").font(ts(13.0, 600.0)).color(p.badge_sftp)),
                )
                .child(
                    el()
                        .key(format!("host-edit/{hid}"))
                        .w(44.0)
                        .h(44.0)
                        .center()
                        .radius(10.0)
                        .fill(p.surface_elevated)
                        .label(format!("Edit {}", h.label))
                        .on_press(move |s: &mut State| {
                            s.edits.he_label = hobel::TextEdit::new(&edit_draft.label);
                            s.edits.he_host = hobel::TextEdit::new(&edit_draft.hostname);
                            s.edits.he_port = hobel::TextEdit::new(&edit_draft.port);
                            s.edits.he_user = hobel::TextEdit::new(&edit_draft.username);
                            s.edits.he_pass = hobel::TextEdit::new(&edit_draft.password);
                            s.edits.he_key_path = hobel::TextEdit::new(&edit_draft.identity_file_path);
                            s.edits.he_proxy_jump = hobel::TextEdit::new(&edit_draft.proxy_jump);
                            s.edits.he_startup = hobel::TextEdit::new(&edit_draft.startup_command);
                            s.edits.he_sftp_path = hobel::TextEdit::new(&edit_draft.default_sftp_path);
                            s.edits.he_tags = hobel::TextEdit::new(&edit_draft.tags);
                            s.edits.he_zellij_session = hobel::TextEdit::new(&edit_draft.zellij_session);
                            s.host_editor = Some(edit_draft.clone());
                        })
                        .child(text("✎").font(ts(13.0, 600.0)).color(p.text_muted)),
                ),
        )
}

fn new_host_editor(s: &mut State) {
    s.edits.he_label = hobel::TextEdit::default();
    s.edits.he_host = hobel::TextEdit::default();
    s.edits.he_port = hobel::TextEdit::new("22");
    s.edits.he_user = hobel::TextEdit::new("root");
    s.edits.he_pass = hobel::TextEdit::default();
    s.edits.he_key_path = hobel::TextEdit::default();
    s.edits.he_proxy_jump = hobel::TextEdit::default();
    s.edits.he_startup = hobel::TextEdit::default();
    s.edits.he_sftp_path = hobel::TextEdit::default();
    s.edits.he_tags = hobel::TextEdit::default();
    s.edits.he_zellij_session = hobel::TextEdit::new("main");
    s.host_editor = Some(HostEditorDraft::default());
}

/// First-launch state: a vault with no hosts. Leads to the import wizard first, because a new
/// install usually has an existing server to bring hosts, keys and vaults from.
fn empty_vault_card(s: &State, p: &Palette) -> El {
    let mut card = col()
        .key("hosts-empty")
        .w_full()
        .padding(20.0)
        .radius(16.0)
        .fill(p.surface)
        .border(1.0, p.border_subtle)
        .gap(12.0)
        .child(text("No hosts yet").font(ts(18.0, 700.0)).color(p.text))
        .child(
            text("Bring your hosts, keys and vaults over from a server you already use, or add a host by hand.")
                .font(ts(14.0, 400.0))
                .color(p.text_muted)
                .wrap(),
        )
        .child(
            cta("empty-import-server", "Import from a server", true, p)
                .on_press(|s: &mut State| s.open_import_wizard(WizardSource::Server)),
        );
    if s.import_wizard.local_source {
        card = card.child(
            cta("empty-import-device", "Import from this computer", false, p)
                .on_press(|s: &mut State| s.open_import_wizard(WizardSource::ThisDevice)),
        );
    }
    card.child(cta("empty-add-host", "Add a host by hand", false, p).on_press(new_host_editor))
}

fn cta(key: &'static str, label: &'static str, primary: bool, p: &Palette) -> El {
    el().key(key)
        .w_full()
        .h(48.0)
        .radius(12.0)
        .fill(if primary { p.accent } else { p.surface_elevated })
        .border(1.0, if primary { p.accent } else { p.border })
        .center()
        .label(label)
        .child(
            text(label)
                .font(ts(15.0, 700.0))
                .color(if primary { p.accent_text } else { p.text }),
        )
}

/// The pages this feature owns.
pub fn page(_s: &State, _page: crate::state::pages::Page, _ui: &crate::theme::Ui) -> El {
    el()
}
