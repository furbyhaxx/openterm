use hobel::{col, el, row, text, El};
use openterm_core::merge_vaults;

use crate::state::import_wizard::WizardSource;
use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts};

/// Height of the buttons and input boxes in this section.
const TOUCH: f32 = 48.0;

pub fn sync_section(s: &State, p: &Palette) -> El {
    let mut wrap = col()
        .key("sync-section")
        .w_full()
        .padding(16.0)
        .radius(16.0)
        .fill(p.surface)
        .border(1.0, p.border_subtle)
        .gap(12.0)
        .child(text("SSH Sync & Portability").font(ts(15.0, 700.0)).color(p.text))
        .child(
            text("No cloud account required. Sync an encrypted OTV1 vault over SFTP to any host you own, or bring hosts, keys and vaults over from a server.")
                .font(ts(13.0, 400.0))
                .color(p.text_muted)
                .wrap(),
        );

    if !s.vault.hosts.is_empty() {
        let mut host_chips = row().w_full().gap(8.0).scroll_x();
        for h in &s.vault.hosts {
            let hid = h.id;
            let active = s.vault.sync.remote_host_id == Some(hid);
            host_chips = host_chips.child(
                row()
                    .key(format!("sync-host/{hid}"))
                    .shrink()
                    .min_h(44.0)
                    .px(14.0)
                    .radius(22.0)
                    .items_center()
                    .fill(if active { p.accent } else { p.bg })
                    .border(1.0, if active { p.accent } else { p.border_subtle })
                    .label(format!("Sync host {}", h.label))
                    .on_press(move |st: &mut State| {
                        st.vault.sync.remote_host_id = Some(hid);
                        st.persist_vault();
                    })
                    .child(
                        text(h.label.clone())
                            .font(ts(13.5, 600.0))
                            .color(if active { p.accent_text } else { p.text_muted }),
                    ),
            );
        }
        wrap = wrap
            .child(text("Sync host").font(ts(12.0, 700.0)).color(p.text_subtle))
            .child(host_chips);
    }

    wrap = wrap
        .child(input_box(single_input(
            "sync-remote-path",
            &s.edits.sync_path,
            ".config/openterm/vault.openterm.enc",
            p,
            false,
            |st| &mut st.edits.sync_path,
        ), p))
        .child(input_box(single_input(
            "sync-passphrase",
            &s.edits.sync_pass,
            "Vault encryption passphrase",
            p,
            true,
            |st| &mut st.edits.sync_pass,
        ), p))
        .child(
            action("sync-now-btn", if s.sync_draft.busy { "Syncing..." } else { "Sync over SSH" }, true, p)
                .w_full()
                .on_press(|st: &mut State| {
                    st.vault.sync.remote_path = st.edits.sync_path.text.clone();
                    st.sync_draft.passphrase = st.edits.sync_pass.text.clone();
                    st.run_ssh_sync();
                }),
        )
        .child(
            action("sync-import-server", "Import hosts and keys from a server", false, p)
                .w_full()
                .on_press(|st: &mut State| st.open_import_wizard(WizardSource::Server)),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    action("vault-export-local", "Export Encrypted", false, p)
                        .grow(1.0)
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
                        }),
                )
                .child(
                    action("vault-import-local", "Import Encrypted", false, p)
                        .grow(1.0)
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
                        }),
                ),
        );

    if !s.sync_draft.status.is_empty() {
        wrap = wrap.child(
            text(s.sync_draft.status.clone())
                .font(mono(12.5, 500.0))
                .color(p.accent)
                .wrap(),
        );
    }
    wrap
}

/// An input in a box tall enough to touch; the input's own padding is what is tappable.
fn input_box(input: El, p: &Palette) -> El {
    row()
        .w_full()
        .px(12.0)
        .items_center()
        .radius(10.0)
        .fill(p.bg)
        .border(1.0, p.border)
        .child(input.py(14.0))
}

fn action(key: &'static str, label: &str, primary: bool, p: &Palette) -> El {
    el().key(key)
        .h(TOUCH)
        .px(14.0)
        .radius(12.0)
        .fill(if primary { p.accent } else { p.surface_elevated })
        .border(1.0, if primary { p.accent } else { p.border })
        .center()
        .label(label.to_owned())
        .child(
            text(label.to_owned())
                .font(ts(14.0, 700.0))
                .color(if primary { p.accent_text } else { p.text }),
        )
}
