use hobel::{col, el, row, text, Cx, El};

use crate::state::{MainTab, State, VaultSection};
use crate::theme::{hex, palette, Palette};
use crate::views::ui::{border_top, pad_edges, ts};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = palette(s.vault.settings.appearance, cx.system_dark());
    let [safe_top, safe_right, safe_bottom, safe_left] = cx.safe_area();
    let bottom_inset = safe_bottom.max(cx.keyboard_inset());
    let is_tablet = cx.layout_size("root-shell").is_some_and(|sz| sz[0] >= 720.0);

    // Phone full-screen terminal: canvas starts immediately below status bar (Termius 8.1.0).
    if !is_tablet && s.active_session.is_some() {
        let mut screen = pad_edges(
            col().key("root-shell").w_full().h_full().fill(p.term_strip_bg),
            safe_top,
            safe_right,
            bottom_inset,
            safe_left,
        )
        .child(super::terminal_screen::phone_terminal_screen(s, cx, &p));
        if let Some(modal) = modal_above_keyboard(s, &p, cx) {
            screen = screen.child(modal);
        }
        return screen;
    }

    // Tablet shell: dark top session tabs + left feature rail (Termius 8.1.0).
    if is_tablet {
        let mut shell = pad_edges(
            col().key("root-shell").w_full().h_full().fill(p.term_strip_bg),
            safe_top,
            safe_right,
            bottom_inset,
            safe_left,
        )
        .child(tablet_top_tabs(s, &p));

        if let Some((rel, _)) = s.updater.ready_release() {
            shell = shell.child(super::modals::update_banner(&rel.version, &p));
        }

        if s.active_session.is_some() {
            shell = shell.child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(super::terminal_screen::tablet_terminal_screen(s, cx, &p)),
            );
        } else {
            let content = if s.import_wizard.open {
                super::import_wizard::import_wizard_screen(s, &p)
            } else {
                match s.main_tab {
                    MainTab::Settings => super::settings::settings_screen(s, &p),
                    MainTab::Sftp => super::sftp::sftp_screen(s, &p),
                    MainTab::Connections => super::connections::connections_screen(s, &p),
                    MainTab::Vault => super::vault::vault_screen(s, &p),
                }
            };
            shell = shell.child(
                row()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .fill(p.bg)
                    .radius(14.0)
                    .clip_soft(0.0)
                    .child(tablet_feature_rail(s, &p))
                    .child(col().grow(1.0).min_w(0.0).h_full().min_h(0.0).child(content)),
            );
        }

        if let Some(toast) = &s.toast {
            shell = shell.child(toast_bar(toast, &p));
        }
        if let Some(modal) = modal_above_keyboard(s, &p, cx) {
            shell = shell.child(modal);
        }
        return shell;
    }

    // Phone shell: 3 bottom tabs (Vaults | Connections | Settings) like Termius 8.1.0.
    let body = if s.import_wizard.open {
        super::import_wizard::import_wizard_screen(s, &p)
    } else {
        match s.main_tab {
            MainTab::Vault => super::vault::vault_screen(s, &p),
            MainTab::Connections => super::connections::connections_screen(s, &p),
            MainTab::Sftp => super::sftp::sftp_screen(s, &p),
            MainTab::Settings => super::settings::settings_screen(s, &p),
        }
    };

    let mut shell = pad_edges(
        col().key("root-shell").w_full().h_full().fill(p.bg),
        safe_top,
        safe_right,
        bottom_inset,
        safe_left,
    );

    if let Some((rel, _)) = s.updater.ready_release() {
        shell = shell.child(super::modals::update_banner(&rel.version, &p));
    }

    shell = shell.child(col().w_full().grow(1.0).min_h(0.0).child(body));

    if let Some(toast) = &s.toast {
        shell = shell.child(toast_bar(toast, &p));
    }

    if !s.import_wizard.open {
        shell = shell.child(phone_bottom_nav(s, &p));
    }

    if let Some(modal) = modal_above_keyboard(s, &p, cx) {
        shell = shell.child(modal);
    }

    shell
}

/// The open modal, its card centred in the part of the screen the soft keyboard leaves free.
fn modal_above_keyboard(s: &State, p: &Palette, cx: &Cx<State>) -> Option<El> {
    super::modals::active_modal(s, p).map(|m| m.pb(16.0 + cx.keyboard_inset()))
}

fn toast_bar(toast: &str, p: &Palette) -> El {
    border_top(
        row()
            .key("toast-bar")
            .w_full()
            .px(14.0)
            .py(10.0)
            .fill(p.surface_elevated)
            .justify_between()
            .items_center(),
        1.0,
        p.border,
    )
    .child(text(toast.to_owned()).font(ts(13.0, 500.0)).color(p.text).wrap())
    .child(
        el().key("toast-dismiss")
            .shrink()
            .px(10.0)
            .py(6.0)
            .radius(6.0)
            .fill(p.surface_pressed)
            .label("Dismiss")
            .on_press(|s: &mut State| s.toast = None)
            .child(text("OK").font(ts(12.0, 600.0)).color(p.accent)),
    )
}

fn phone_bottom_nav(s: &State, p: &Palette) -> El {
    let mut bar = border_top(
        row()
            .key("bottom-nav-bar")
            .w_full()
            .h(68.0)
            .fill(p.nav_bg)
            .items_center(),
        1.0,
        p.border_subtle,
    );

    let items = [
        (MainTab::Vault, "Vaults", "◉"),
        (MainTab::Connections, "Connections", ">_"),
        (MainTab::Settings, "Settings", "⚙"),
    ];

    for (tab, label, icon) in items {
        let active = s.main_tab == tab || (tab == MainTab::Connections && s.main_tab == MainTab::Sftp);
        let caption = if tab == MainTab::Connections && !s.sessions.is_empty() {
            format!("Connections ({})", s.sessions.len())
        } else {
            label.to_owned()
        };
        bar = bar.child(
            col()
                .key(format!("bottom-tab/{label}"))
                .grow(1.0)
                .h_full()
                .center()
                .gap(4.0)
                .label(label)
                .on_press(move |s: &mut State| s.main_tab = tab)
                .child(
                    el().px(18.0)
                        .py(4.0)
                        .radius(14.0)
                        .fill(if active { p.nav_pill } else { p.nav_bg })
                        .child(
                            text(icon)
                                .font(ts(14.0, 700.0))
                                .color(if active { p.text } else { p.text_muted }),
                        ),
                )
                .child(
                    text(caption)
                        .font(ts(11.0, if active { 700.0 } else { 500.0 }))
                        .color(if active { p.text } else { p.text_muted }),
                ),
        );
    }
    bar
}

fn tablet_top_tabs(s: &State, p: &Palette) -> El {
    let vault_active = s.active_session.is_none();
    let mut bar = row()
        .key("tablet-top-tabs")
        .w_full()
        .h(52.0)
        .px(10.0)
        .gap(6.0)
        .items_center()
        .fill(p.term_strip_bg)
        .child(
            row()
                .key("ttab-vault")
                .shrink()
                .h(44.0)
                .px(14.0)
                .gap(6.0)
                .radius(10.0)
                .fill(if vault_active { p.term_key_bg } else { p.term_strip_bg })
                .items_center()
                .on_press(|st: &mut State| st.active_session = None)
                .child(text("◉ Vault").font(ts(13.5, 600.0)).color(hex(0xE2E8F0))),
        );

    let mut sessions_row = row().grow(1.0).min_w(0.0).gap(6.0).scroll_x().items_center();
    for sess in &s.sessions {
        let sid = sess.id;
        let active = s.active_session == Some(sid);
        sessions_row = sessions_row.child(
            row()
                .key(format!("ttab/{sid}"))
                .shrink()
                .h(44.0)
                .pl(14.0)
                .radius(10.0)
                .fill(if active { p.term_tab_bg } else { p.term_addon_bg })
                .items_center()
                .label(sess.title.clone())
                .on_press(move |st: &mut State| st.active_session = Some(sid))
                .child(
                    text(sess.title.clone())
                        .font(ts(13.5, if active { 600.0 } else { 500.0 }))
                        .color(if active { p.term_accent } else { hex(0x94A3B8) }),
                )
                .child(
                    el().key(format!("ttab-close/{sid}"))
                        .w(44.0)
                        .h(44.0)
                        .center()
                        .label("Close session")
                        .on_press(move |st: &mut State| st.close_session(sid))
                        .child(text("×").font(ts(16.0, 600.0)).color(hex(0x94A3B8))),
                ),
        );
    }
    bar = bar.child(sessions_row);

    let mut right = row().shrink().gap(4.0).items_center();
    if let Some(sid) = s.active_session {
        let addon_open = s
            .active_session_ref()
            .is_some_and(|t| t.addon != crate::state::KeyboardAddonTab::None);
        right = right.child(
            el().key("ttab-sidebar-toggle")
                .shrink()
                .w(44.0)
                .h(44.0)
                .radius(10.0)
                .center()
                .fill(if addon_open { p.term_tab_bg } else { p.term_strip_bg })
                .label("Toggle tools sidebar")
                .on_press(move |st: &mut State| {
                    if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                        t.addon = if t.addon == crate::state::KeyboardAddonTab::None {
                            crate::state::KeyboardAddonTab::Keys
                        } else {
                            crate::state::KeyboardAddonTab::None
                        };
                    }
                })
                .child(
                    text("⊞")
                        .font(ts(18.0, 600.0))
                        .color(if addon_open { p.term_accent } else { hex(0xCBD5E1) }),
                ),
        );
    }
    bar.child(right.child(
        el().key("ttab-new")
            .shrink()
            .w(44.0)
            .h(44.0)
            .radius(10.0)
            .center()
            .label("New session")
            .on_press(|st: &mut State| {
                st.active_session = None;
                st.main_tab = MainTab::Connections;
            })
            .child(text("+").font(ts(20.0, 500.0)).color(hex(0xCBD5E1))),
    ))
}

fn tablet_feature_rail(s: &State, p: &Palette) -> El {
    let items: [(Option<VaultSection>, MainTab, &'static str, &'static str); 7] = [
        (Some(VaultSection::Hosts), MainTab::Vault, "Hosts", "▤"),
        (Some(VaultSection::Keychain), MainTab::Vault, "Keychain", "⚿"),
        (Some(VaultSection::PortForwards), MainTab::Vault, "Forward", "⇄"),
        (Some(VaultSection::Snippets), MainTab::Vault, "Snippets", "{}"),
        (Some(VaultSection::Logs), MainTab::Vault, "Logs", "◷"),
        (None, MainTab::Sftp, "SFTP", "▣"),
        (None, MainTab::Settings, "Settings", "⚙"),
    ];

    let mut rail = col()
        .key("tablet-rail")
        .w(80.0)
        .h_full()
        .py(12.0)
        .gap(8.0)
        .items_center()
        .fill(p.nav_bg);

    for (sec, tab, label, icon) in items {
        let active = match sec {
            Some(vs) => s.main_tab == MainTab::Vault && s.vault_section == vs,
            None => s.main_tab == tab,
        };
        rail = rail.child(
            col()
                .key(format!("rail/{label}"))
                .w(68.0)
                .py(6.0)
                .center()
                .gap(3.0)
                .label(label)
                .on_press(move |st: &mut State| {
                    st.main_tab = tab;
                    if let Some(vs) = sec {
                        st.vault_section = vs;
                    }
                })
                .child(
                    el().px(14.0)
                        .py(5.0)
                        .radius(12.0)
                        .fill(if active { p.nav_pill } else { p.nav_bg })
                        .child(
                            text(icon)
                                .font(ts(14.0, 700.0))
                                .color(if active { p.text } else { p.text_muted }),
                        ),
                )
                .child(
                    text(label)
                        .font(ts(10.0, if active { 700.0 } else { 500.0 }))
                        .color(if active { p.text } else { p.text_muted }),
                ),
        );
    }
    rail
}
