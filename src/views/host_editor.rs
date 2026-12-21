use hobel::{col, el, row, text, El, TextEdit};
use openterm_core::ZellijPolicy;

use crate::state::{HostEditorDraft, State};
use crate::theme::{hexa, Palette};
use crate::views::ui::{single_input, ts, vscroll};

pub fn host_editor_modal(s: &State, draft: &HostEditorDraft, p: &Palette) -> El {
    let title = if draft.existing_id.is_some() {
        "Edit Host"
    } else {
        "New Host"
    };
    let existing_id = draft.existing_id;

    let mut form = col()
        .w_full()
        .gap(10.0)
        .child(field_row("Alias / Label", &s.edits.he_label, "devsrv01", p, false, |st| &mut st.edits.he_label))
        .child(field_row("Hostname / IP", &s.edits.he_host, "10.0.55.50", p, false, |st| &mut st.edits.he_host))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    col().grow(1.0).child(field_row(
                        "Username",
                        &s.edits.he_user,
                        "furbyhaxx",
                        p,
                        false,
                        |st| &mut st.edits.he_user,
                    )),
                )
                .child(
                    col().w(96.0).child(field_row(
                        "Port",
                        &s.edits.he_port,
                        "22",
                        p,
                        false,
                        |st| &mut st.edits.he_port,
                    )),
                ),
        )
        .child(field_row("Password (optional)", &s.edits.he_pass, "Use key if empty", p, true, |st| &mut st.edits.he_pass))
        .child(field_row("Identity File Path", &s.edits.he_key_path, "~/.ssh/id_ed25519", p, false, |st| &mut st.edits.he_key_path))
        .child(if !s.vault.keys.is_empty() {
            let mut krow = row().w_full().gap(6.0).scroll_x().items_center().child(
                text("Key:").font(ts(12.0, 600.0)).color(p.text_muted),
            );
            let none_active = draft.key_id.is_none();
            krow = krow.child(
                el().px(9.0)
                    .py(5.0)
                    .radius(7.0)
                    .fill(if none_active { p.accent } else { p.surface_elevated })
                    .on_press(|st: &mut State| {
                        if let Some(d) = &mut st.host_editor {
                            d.key_id = None;
                        }
                    })
                    .child(
                        text("Auto")
                            .font(ts(11.5, 600.0))
                            .color(if none_active { p.accent_text } else { p.text_muted }),
                    ),
            );
            for k in &s.vault.keys {
                let kid = k.id;
                let active = draft.key_id == Some(kid);
                krow = krow.child(
                    el().px(9.0)
                        .py(5.0)
                        .radius(7.0)
                        .fill(if active { p.accent } else { p.surface_elevated })
                        .on_press(move |st: &mut State| {
                            if let Some(d) = &mut st.host_editor {
                                d.key_id = Some(kid);
                            }
                        })
                        .child(
                            text(k.label.clone())
                                .font(ts(11.5, 600.0))
                                .color(if active { p.accent_text } else { p.text_muted }),
                        ),
                );
            }
            krow
        } else {
            el()
        })
        .child(field_row("ProxyJump / Host Chain", &s.edits.he_proxy_jump, "bastion.example.com", p, false, |st| &mut st.edits.he_proxy_jump))
        .child(field_row("Startup Command", &s.edits.he_startup, "neofetch", p, false, |st| &mut st.edits.he_startup))
        .child(field_row("Default SFTP Path", &s.edits.he_sftp_path, "/home/user", p, false, |st| &mut st.edits.he_sftp_path))
        .child(field_row("Tags (comma separated)", &s.edits.he_tags, "prod, rust, zellij", p, false, |st| &mut st.edits.he_tags));

    let zellij_row = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(text("Zellij:").font(ts(12.0, 600.0)).color(p.text_muted));
    let policies = [
        ("Off", ZellijPolicy::Off, matches!(draft.zellij_mode, ZellijPolicy::Off)),
        ("Detect", ZellijPolicy::Detect, matches!(draft.zellij_mode, ZellijPolicy::Detect)),
        (
            "Auto",
            ZellijPolicy::AutoAttach {
                session: draft.zellij_session.clone(),
            },
            matches!(draft.zellij_mode, ZellijPolicy::AutoAttach { .. }),
        ),
        ("Picker", ZellijPolicy::PromptPicker, matches!(draft.zellij_mode, ZellijPolicy::PromptPicker)),
    ];
    let zellij_row = policies.into_iter().fold(zellij_row, |r, (lbl, pol, active)| {
        r.child(
            el()
                .key(format!("he-zj/{lbl}"))
                .px(10.0)
                .py(6.0)
                .radius(8.0)
                .fill(if active { p.accent } else { p.surface_elevated })
                .on_press(move |st: &mut State| {
                    if let Some(d) = &mut st.host_editor {
                        d.zellij_mode = pol.clone();
                    }
                })
                .child(
                    text(lbl)
                        .font(ts(12.0, 600.0))
                        .color(if active { p.accent_text } else { p.text_muted }),
                ),
        )
    });
    form = form.child(zellij_row);

    if matches!(draft.zellij_mode, ZellijPolicy::AutoAttach { .. }) {
        form = form.child(field_row(
            "Zellij Session Name",
            &s.edits.he_zellij_session,
            "main",
            p,
            false,
            |st| &mut st.edits.he_zellij_session,
        ));
    }

    let toggles = row()
        .w_full()
        .gap(8.0)
        .child(
            el()
                .key("he-pin")
                .px(12.0)
                .py(7.0)
                .radius(8.0)
                .fill(if draft.pinned { p.accent_soft } else { p.surface_elevated })
                .on_press(|st: &mut State| {
                    if let Some(d) = &mut st.host_editor {
                        d.pinned = !d.pinned;
                    }
                })
                .child(
                    text(if draft.pinned { "★ Pinned" } else { "☆ Pin host" })
                        .font(ts(12.0, 600.0))
                        .color(if draft.pinned { p.accent } else { p.text_muted }),
                ),
        )
        .child(
            el()
                .key("he-agent")
                .px(12.0)
                .py(7.0)
                .radius(8.0)
                .fill(if draft.forward_agent { p.accent_soft } else { p.surface_elevated })
                .on_press(|st: &mut State| {
                    if let Some(d) = &mut st.host_editor {
                        d.forward_agent = !d.forward_agent;
                    }
                })
                .child(
                    text(if draft.forward_agent { "Agent Fwd: ON" } else { "Agent Fwd: OFF" })
                        .font(ts(12.0, 600.0))
                        .color(if draft.forward_agent { p.accent } else { p.text_muted }),
                ),
        );
    form = form.child(toggles);

    let mut actions = row().w_full().gap(8.0).justify_between();
    if let Some(id) = existing_id {
        actions = actions.child(
            el()
                .key("he-delete")
                .px(14.0)
                .py(10.0)
                .radius(10.0)
                .fill(p.surface_elevated)
                .on_press(move |st: &mut State| {
                    st.delete_host(id);
                    st.host_editor = None;
                })
                .child(text("Delete").font(ts(13.0, 600.0)).color(p.danger)),
        );
    } else {
        actions = actions.child(el());
    }
    actions = actions.child(
        row()
            .gap(8.0)
            .child(
                el()
                    .key("he-cancel")
                    .px(14.0)
                    .py(10.0)
                    .radius(10.0)
                    .fill(p.surface_elevated)
                    .on_press(|st: &mut State| st.host_editor = None)
                    .child(text("Cancel").font(ts(13.0, 600.0)).color(p.text_muted)),
            )
            .child(
                el()
                    .key("he-save")
                    .px(18.0)
                    .py(10.0)
                    .radius(10.0)
                    .fill(p.accent)
                    .on_press(|st: &mut State| {
                        if let Some(d) = &mut st.host_editor {
                            d.label = st.edits.he_label.text.clone();
                            d.hostname = st.edits.he_host.text.clone();
                            d.port = st.edits.he_port.text.clone();
                            d.username = st.edits.he_user.text.clone();
                            d.password = st.edits.he_pass.text.clone();
                            d.identity_file_path = st.edits.he_key_path.text.clone();
                            d.proxy_jump = st.edits.he_proxy_jump.text.clone();
                            d.startup_command = st.edits.he_startup.text.clone();
                            d.default_sftp_path = st.edits.he_sftp_path.text.clone();
                            d.tags = st.edits.he_tags.text.clone();
                            d.zellij_session = st.edits.he_zellij_session.text.clone();
                        }
                        st.save_host_draft();
                    })
                    .child(text("Save").font(ts(13.0, 700.0)).color(p.accent_text)),
            ),
    );

    el()
        .key("host-editor-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(hexa(0x000000, 165))
        .center()
        .padding(16.0)
        .child(
            col()
                .key("host-editor-sheet")
                .w_full()
                .max_w(520.0)
                .h_full()
                .max_h(720.0)
                .radius(18.0)
                .fill(p.surface)
                .border(1.0, p.border)
                .padding(18.0)
                .gap(12.0)
                .child(text(title).font(ts(18.0, 700.0)).color(p.text))
                .child(vscroll(col().w_full().grow(1.0).min_h(0.0)).child(form))
                .child(actions),
        )
}

fn field_row(
    label: &'static str,
    edit: &TextEdit,
    placeholder: &'static str,
    p: &Palette,
    secure: bool,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(text(label).font(ts(11.5, 600.0)).color(p.text_muted))
        .child(
            el()
                .w_full()
                .px(10.0)
                .py(8.0)
                .radius(9.0)
                .fill(p.bg)
                .border(1.0, p.border)
                .child(single_input(
                    format!("he-field/{label}"),
                    edit,
                    placeholder,
                    p,
                    secure,
                    access,
                )),
        )
}
