use hobel::{col, el, row, text, El};
use openterm_core::KeyKind;

use crate::state::State;
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts};

pub fn keychain_screen(s: &State, ui: &crate::theme::Ui) -> El {
    super::vault::section_screen(s, None, Vec::new(), [keychain_body(s, ui)], ui)
}

fn keychain_body(s: &State, p: &Palette) -> El {
    let mut wrap = col().w_full().gap(10.0);

    wrap = wrap.child(
        col()
            .w_full()
            .padding(14.0)
            .radius(14.0)
            .fill(p.surface)
            .border(1.0, p.border_subtle)
            .gap(8.0)
            .child(text("Generate SSH Key").font(ts(14.0, 600.0)).color(p.text))
            .child(
                el().w_full()
                    .px(10.0)
                    .py(7.0)
                    .radius(8.0)
                    .fill(p.bg)
                    .border(1.0, p.border)
                    .child(single_input(
                        "key-label-input",
                        &s.edits.key_label,
                        "Key label (e.g. Pixel 10)",
                        p,
                        false,
                        |st| &mut st.edits.key_label,
                    )),
            )
            .child(
                row()
                    .gap(6.0)
                    .scroll_x()
                    .child(gen_btn("Ed25519", KeyKind::Ed25519, p))
                    .child(gen_btn("ECDSA P-256", KeyKind::EcdsaP256, p))
                    .child(gen_btn("ECDSA P-384", KeyKind::EcdsaP384, p))
                    .child(
                        el().key("key-import-file")
                            .px(12.0)
                            .py(8.0)
                            .radius(8.0)
                            .fill(p.surface_elevated)
                            .border(1.0, p.border)
                            .label("Import key file")
                            .on_press_tx(|st: &mut State, tx| {
                                let _ = st;
                                tx.pick_file(
                                    hobel::FileDialogOptions::default(),
                                    |state: &mut State, res, _| {
                                        if let Ok(Some(handle)) = res {
                                            let name = if handle.name().is_empty() {
                                                "Imported Key".to_owned()
                                            } else {
                                                handle.name().to_owned()
                                            };
                                            let raw = handle
                                                .read_bytes()
                                                .ok()
                                                .and_then(|b| String::from_utf8(b).ok());
                                            if let Some(pem) = raw {
                                                let label = if state.edits.key_label.text.trim().is_empty() {
                                                    name
                                                } else {
                                                    state.edits.key_label.text.trim().to_owned()
                                                };
                                                match openterm_ssh::import_key_pem(label, &pem, None) {
                                                    Ok(rec) => {
                                                        state.vault.keys.push(rec);
                                                        state.edits.key_label = hobel::TextEdit::default();
                                                        state.persist_vault();
                                                        state.toast = Some("SSH key imported.".into());
                                                    }
                                                    Err(e) => {
                                                        state.toast = Some(format!("Import failed: {e}"));
                                                    }
                                                }
                                            } else {
                                                state.toast = Some("Could not read key file.".into());
                                            }
                                        }
                                    },
                                );
                            })
                            .child(text("Import Key").font(ts(12.0, 600.0)).color(p.text)),
                    ),
            ),
    );
    wrap = wrap.child(
        text(format!("SSH KEYS ({})", s.vault.keys.len()))
            .font(ts(11.0, 700.0))
            .color(p.text_subtle),
    );
    for k in &s.vault.keys {
        let kid = k.id;
        let pub_key = k.public_key_openssh.clone();
        wrap = wrap.child(
            row()
                .key(format!("key-row/{}", k.id))
                .w_full()
                .padding(12.0)
                .radius(12.0)
                .fill(p.surface)
                .border(1.0, p.border_subtle)
                .gap(8.0)
                .items_center()
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(format!("{} · {}", k.label, k.kind.label()))
                                .font(ts(14.0, 600.0))
                                .color(p.text)
                                .wrap(),
                        )
                        .child(
                            text(k.fingerprint_sha256.clone())
                                .font(mono(9.0, 400.0))
                                .color(p.text_muted)
                                .wrap(),
                        ),
                )
                .child(
                    row()
                        .shrink()
                        .gap(6.0)
                        .child(
                            el().px(9.0)
                                .py(6.0)
                                .radius(7.0)
                                .fill(p.surface_elevated)
                                .on_press_tx(move |st: &mut State, tx| {
                                    tx.copy(&pub_key);
                                    st.toast = Some("Public key copied.".into());
                                })
                                .child(text("Copy pub").font(ts(11.5, 600.0)).color(p.accent)),
                        )
                        .child(
                            el().px(8.0)
                                .py(6.0)
                                .radius(7.0)
                                .fill(p.surface_elevated)
                                .on_press(move |st: &mut State| st.delete_key(kid))
                                .child(text("×").font(ts(13.0, 700.0)).color(p.danger)),
                        ),
                ),
        );
    }

    wrap = wrap.child(
        text(format!("KNOWN HOSTS ({})", s.vault.known_hosts.len()))
            .font(ts(11.0, 700.0))
            .color(p.text_subtle),
    );
    for kh in s.vault.known_hosts.iter().take(20) {
        let kh_id = kh.id;
        wrap = wrap.child(
            row()
                .w_full()
                .padding(10.0)
                .radius(10.0)
                .fill(p.surface)
                .border(1.0, p.border_subtle)
                .justify_between()
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(format!("{} ({})", kh.host_pattern, kh.algorithm))
                                .font(mono(12.5, 600.0))
                                .color(p.text),
                        )
                        .child(
                            text(kh.fingerprint_sha256.clone())
                                .font(mono(10.5, 400.0))
                                .color(p.text_muted)
                                .wrap(),
                        ),
                )
                .child(
                    el().shrink()
                        .px(8.0)
                        .py(6.0)
                        .radius(7.0)
                        .fill(p.surface_elevated)
                        .on_press(move |st: &mut State| st.delete_known_host(kh_id))
                        .child(text("×").font(ts(13.0, 700.0)).color(p.danger)),
                ),
        );
    }

    wrap
}

fn gen_btn(lbl: &'static str, kind: KeyKind, p: &Palette) -> El {
    el().px(12.0)
        .py(8.0)
        .radius(8.0)
        .fill(p.accent)
        .on_press(move |st: &mut State| {
            st.key_draft.label = st.edits.key_label.text.clone();
            st.edits.key_label = hobel::TextEdit::default();
            st.generate_ssh_key(kind);
        })
        .child(text(lbl).font(ts(12.0, 700.0)).color(p.accent_text))
}

/// The pages this feature owns.
pub fn page(_s: &State, _page: crate::state::pages::Page, _ui: &crate::theme::Ui) -> El {
    el()
}
