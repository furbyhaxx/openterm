use hobel::{col, el, row, text, El};
use openterm_core::merge_vaults;

use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts};

pub fn sync_section(s: &State, p: &Palette) -> El {
    let mut wrap = col()
        .key("sync-section")
        .w_full()
        .padding(16.0)
        .radius(16.0)
        .fill(p.surface)
        .border(1.0, p.border_subtle)
        .gap(10.0)
        .child(text("SSH Sync & Portability").font(ts(15.0, 700.0)).color(p.text))
        .child(
            text("No cloud account required. Sync an encrypted OTV1 vault over SFTP to any host you own.")
                .font(ts(12.0, 400.0))
                .color(p.text_muted)
                .wrap(),
        );

    if !s.vault.hosts.is_empty() {
        let mut host_chips = row().w_full().gap(6.0).scroll_x();
        for h in &s.vault.hosts {
            let hid = h.id;
            let active = s.vault.sync.remote_host_id == Some(hid);
            host_chips = host_chips.child(
                row()
                    .key(format!("sync-host/{hid}"))
                    .shrink()
                    .px(10.0)
                    .py(6.0)
                    .radius(8.0)
                    .fill(if active { p.accent } else { p.bg })
                    .border(1.0, if active { p.accent } else { p.border_subtle })
                    .on_press(move |st: &mut State| {
                        st.vault.sync.remote_host_id = Some(hid);
                        st.persist_vault();
                    })
                    .child(
                        text(h.label.clone())
                            .font(ts(12.0, 600.0))
                            .color(if active { p.accent_text } else { p.text_muted }),
                    ),
            );
        }
        wrap = wrap.child(host_chips);
    }

    wrap = wrap
        .child(
            el().w_full()
                .px(10.0)
                .py(8.0)
                .radius(10.0)
                .fill(p.bg)
                .border(1.0, p.border)
                .child(single_input(
                    "sync-remote-path",
                    &s.edits.sync_path,
                    ".config/openterm/vault.openterm.enc",
                    p,
                    false,
                    |st| &mut st.edits.sync_path,
                )),
        )
        .child(
            el().w_full()
                .px(10.0)
                .py(8.0)
                .radius(10.0)
                .fill(p.bg)
                .border(1.0, p.border)
                .child(single_input(
                    "sync-passphrase",
                    &s.edits.sync_pass,
                    "Vault encryption passphrase",
                    p,
                    true,
                    |st| &mut st.edits.sync_pass,
                )),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    el().key("sync-now-btn")
                        .px(14.0)
                        .py(9.0)
                        .radius(10.0)
                        .fill(p.accent)
                        .on_press(|st: &mut State| {
                            st.vault.sync.remote_path = st.edits.sync_path.text.clone();
                            st.sync_draft.passphrase = st.edits.sync_pass.text.clone();
                            st.run_ssh_sync();
                        })
                        .child(
                            text(if s.sync_draft.busy { "Syncing..." } else { "Sync over SSH" })
                                .font(ts(12.5, 700.0))
                                .color(p.accent_text),
                        ),
                )
                .child(
                    el().key("sync-import-cfg")
                        .px(12.0)
                        .py(9.0)
                        .radius(10.0)
                        .fill(p.surface_elevated)
                        .border(1.0, p.border_subtle)
                        .on_press(|st: &mut State| st.import_local_ssh_config_manual())
                        .child(text("Import ~/.ssh/config").font(ts(12.0, 600.0)).color(p.text)),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    el().key("vault-export-local")
                        .px(12.0)
                        .py(8.0)
                        .radius(10.0)
                        .fill(p.surface_elevated)
                        .border(1.0, p.border_subtle)
                        .on_press(|st: &mut State| {
                            let pw = st.edits.sync_pass.text.clone();
                            if pw.is_empty() {
                                st.sync_draft.status = "Enter passphrase to export encrypted bundle.".into();
                                return;
                            }
                            let snapshot = st.vault.clone();
                            let Some(handle) = st.handle.clone() else { return };
                            st.sync_draft.status = "Exporting...".into();
                            hobel::task::spawn("vault-export", move || {
                                let msg = match crate::platform::export_encrypted_vault(&snapshot, &pw) {
                                    Ok(path) => format!("Exported {path}"),
                                    Err(e) => format!("Export failed: {e}"),
                                };
                                handle.update_if(move |s, _| {
                                    s.sync_draft.status = msg;
                                    true
                                });
                            })
                            .ok();
                        })
                        .child(text("Export Encrypted").font(ts(12.0, 600.0)).color(p.text)),
                )
                .child(
                    el().key("vault-import-local")
                        .px(12.0)
                        .py(8.0)
                        .radius(10.0)
                        .fill(p.surface_elevated)
                        .border(1.0, p.border_subtle)
                        .on_press(|st: &mut State| {
                            let pw = st.edits.sync_pass.text.clone();
                            if pw.is_empty() {
                                st.sync_draft.status = "Enter passphrase to import bundle.".into();
                                return;
                            }
                            let Some(handle) = st.handle.clone() else { return };
                            st.sync_draft.status = "Importing...".into();
                            hobel::task::spawn("vault-import", move || {
                                let res = crate::platform::import_encrypted_vault(&pw);
                                handle.update_if(move |s, _| {
                                    match res {
                                        Ok(remote) => {
                                            let (merged, report) = merge_vaults(&s.vault, &remote, true);
                                            s.vault = merged;
                                            s.persist_vault();
                                            s.sync_draft.status = format!(
                                                "Merged export (+{} hosts, {} updated)",
                                                report.hosts_added, report.hosts_updated
                                            );
                                        }
                                        Err(e) => s.sync_draft.status = format!("Import failed: {e}"),
                                    }
                                    true
                                });
                            })
                            .ok();
                        })
                        .child(text("Import Encrypted").font(ts(12.0, 600.0)).color(p.text)),
                ),
        );

    if !s.sync_draft.status.is_empty() {
        wrap = wrap.child(
            text(s.sync_draft.status.clone())
                .font(mono(12.0, 500.0))
                .color(p.accent)
                .wrap(),
        );
    }
    wrap
}
