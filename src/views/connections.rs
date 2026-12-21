use hobel::{col, el, row, text, El};

use crate::state::{ConnectionStatus, MainTab, State, VaultSection};
use crate::theme::Palette;
use crate::views::ui::{mono, single_input, ts, vscroll};

/// Termius 8.1.0 Connections screen: pill command bar, Ways to connect card, active session cards.
pub fn connections_screen(s: &State, p: &Palette) -> El {
    let wrap = col()
        .key("connections-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .justify_center()
                .child(text("Connections").font(ts(18.0, 700.0)).color(p.text)),
        )
        .child(
            row()
                .key("conn-quick-pill")
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(8.0)
                .radius(24.0)
                .fill(p.surface_pressed)
                .items_center()
                .child(
                    col().grow(1.0).min_w(0.0).child(
                        single_input(
                            "conn-quick-input",
                            &s.edits.quick_connect,
                            "Search or \"ssh user@hostname -p port\"",
                            p,
                            false,
                            |st| &mut st.edits.quick_connect,
                        )
                        .on_submit(|st: &mut State, tx| {
                            st.quick_connect_input = st.edits.quick_connect.text.clone();
                            st.edits.quick_connect = hobel::TextEdit::default();
                            st.quick_connect(tx);
                        }),
                    ),
                )
                .child(
                    el().shrink()
                        .on_press_tx(|st: &mut State, tx| {
                            st.quick_connect_input = st.edits.quick_connect.text.clone();
                            st.edits.quick_connect = hobel::TextEdit::default();
                            st.quick_connect(tx);
                        })
                        .child(text("Connect").font(ts(13.0, 600.0)).color(p.accent)),
                ),
        );

    let mut list = vscroll(col().w_full().grow(1.0).min_h(0.0)).gap(12.0);

    if s.sessions.is_empty() && s.sftp_tabs.is_empty() && s.active_forwards.is_empty() {
        list = list.child(
            col()
                .w_full()
                .padding(18.0)
                .radius(18.0)
                .fill(p.surface)
                .border(1.0, p.border_subtle)
                .gap(10.0)
                .child(text("Ways to connect").font(ts(15.0, 700.0)).color(p.text))
                .child(
                    text("Connect via SSH, browse files with SFTP, or discover devices on your local network.")
                        .font(ts(12.5, 400.0))
                        .color(p.text_muted)
                        .wrap(),
                )
                .child(way_card("⇄", "Connect via SFTP", p, |st| st.main_tab = MainTab::Sftp))
                .child(way_card("◉", "Discover local devices", p, |st| {
                    st.main_tab = MainTab::Vault;
                    st.vault_section = VaultSection::Hosts;
                    let pfx = st.edits.lan_prefix.text.clone();
                    st.scan_lan_ssh(pfx);
                }))
                .child(way_card("▤", "Open saved hosts", p, |st| {
                    st.main_tab = MainTab::Vault;
                    st.vault_section = VaultSection::Hosts;
                })),
        );
    }

    if !s.sessions.is_empty() {
        list = list.child(section_label("TERMINAL (SSH)", s.sessions.len(), p));
        for sess in &s.sessions {
            let sid = sess.id;
            let status_color = match sess.status {
                ConnectionStatus::Connected => p.term_accent,
                ConnectionStatus::Connecting => p.warning,
                ConnectionStatus::Error => p.danger,
                ConnectionStatus::Closed => p.text_subtle,
            };
            list = list.child(
                row()
                    .key(format!("conn-ssh/{sid}"))
                    .w_full()
                    .padding(14.0)
                    .radius(16.0)
                    .fill(p.term_addon_bg)
                    .border(1.0, p.term_tab_bg)
                    .justify_between()
                    .items_center()
                    .on_press(move |s: &mut State| s.active_session = Some(sid))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                row()
                                    .gap(8.0)
                                    .items_center()
                                    .child(el().w(8.0).h(8.0).radius(4.0).fill(status_color))
                                    .child(text(sess.title.clone()).font(ts(15.0, 600.0)).color(p.term_accent))
                                    .child(if sess.zellij.active_session.is_some() {
                                        el().px(6.0)
                                            .py(1.5)
                                            .radius(5.0)
                                            .fill(p.term_tab_bg)
                                            .child(
                                                text(format!(
                                                    "Z:{}",
                                                    sess.zellij.active_session.as_deref().unwrap_or("")
                                                ))
                                                .font(mono(10.0, 700.0))
                                                .color(p.term_accent),
                                            )
                                    } else {
                                        el()
                                    }),
                            )
                            .child(
                                text(format!("{} · {}", sess.address, sess.status_text))
                                    .font(mono(11.5, 400.0))
                                    .color(crate::theme::hex(0x94A3B8)),
                            ),
                    )
                    .child(
                        el().key(format!("conn-close/{sid}"))
                            .shrink()
                            .px(10.0)
                            .py(6.0)
                            .radius(8.0)
                            .fill(p.term_key_bg)
                            .label("Close session")
                            .on_press(move |s: &mut State| s.close_session(sid))
                            .child(text("×").font(ts(15.0, 600.0)).color(crate::theme::hex(0xCBD5E1))),
                    ),
            );
        }
    }

    if !s.sftp_tabs.is_empty() {
        list = list.child(section_label("SFTP TABS", s.sftp_tabs.len(), p));
        for (idx, tab) in s.sftp_tabs.iter().enumerate() {
            list = list.child(
                row()
                    .key(format!("conn-sftp/{}", tab.id))
                    .w_full()
                    .padding(14.0)
                    .radius(16.0)
                    .fill(p.surface)
                    .border(1.0, p.border_subtle)
                    .justify_between()
                    .items_center()
                    .on_press(move |s: &mut State| {
                        s.active_sftp_tab = idx;
                        s.main_tab = MainTab::Sftp;
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(tab.title.clone()).font(ts(14.5, 600.0)).color(p.text))
                            .child(text(tab.current_path.clone()).font(mono(11.5, 400.0)).color(p.text_muted)),
                    )
                    .child(text("SFTP →").font(ts(12.0, 600.0)).color(p.badge_sftp)),
            );
        }
    }

    if !s.active_forwards.is_empty() {
        list = list.child(section_label("PORT FORWARDS", s.active_forwards.len(), p));
        for fwd in &s.active_forwards {
            let rid = fwd.rule.id;
            let active = fwd.active;
            list = list.child(
                row()
                    .key(format!("conn-fwd/{rid}"))
                    .w_full()
                    .padding(14.0)
                    .radius(16.0)
                    .fill(p.surface)
                    .border(1.0, p.border_subtle)
                    .justify_between()
                    .items_center()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(fwd.rule.label.clone()).font(ts(14.0, 600.0)).color(p.text))
                            .child(
                                text(format!("{} · {}", fwd.rule.summary(), fwd.status))
                                    .font(mono(11.5, 400.0))
                                    .color(if active { p.success } else { p.text_muted }),
                            ),
                    )
                    .child(
                        el().key(format!("conn-fwd-stop/{rid}"))
                            .shrink()
                            .px(10.0)
                            .py(6.0)
                            .radius(8.0)
                            .fill(p.surface_elevated)
                            .on_press(move |s: &mut State| s.stop_port_forward(rid))
                            .child(text("Stop").font(ts(12.0, 600.0)).color(p.danger)),
                    ),
            );
        }
    }

    wrap.child(list)
}

fn way_card(icon: &'static str, title: &'static str, p: &Palette, on_tap: fn(&mut State)) -> El {
    row()
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(12.0)
        .radius(14.0)
        .fill(p.surface_elevated)
        .items_center()
        .on_press(on_tap)
        .child(
            el().w(34.0)
                .h(34.0)
                .radius(10.0)
                .fill(p.bg)
                .center()
                .child(text(icon).font(ts(14.0, 700.0)).color(p.text)),
        )
        .child(text(title).font(ts(14.0, 600.0)).color(p.text))
}

fn section_label(title: &'static str, count: usize, p: &Palette) -> El {
    row()
        .px(2.0)
        .py(4.0)
        .gap(6.0)
        .child(text(title).font(ts(11.0, 700.0)).color(p.text_subtle))
        .child(text(format!("({count})")).font(ts(11.0, 600.0)).color(p.accent))
}
