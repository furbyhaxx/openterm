use hobel::{col, el, icon, row, text, Cx, El, Tx};
use hobel_kit::glyphs;
use openterm_core::BUILTIN_THEMES;

use crate::state::{KeyboardAddonTab, MainTab, State, TerminalSession};
use crate::theme::{hex, Palette};
use crate::views::key_bar::{extra_key_bar, key_grid_panel, KEY_H};
use crate::views::ui::{border_bottom, border_top, mono, single_input, ts, vscroll};

/// Height of the session strip; its controls are [`KEY_H`] tall.
const STRIP_H: f32 = 48.0;
const ADDON_PANEL_H: f32 = 292.0;

/// Termius 8.1.0 phone terminal: canvas fills top straight to status bar,
/// Zellij bar + session strip + extra-key strip sit at the bottom!
pub fn phone_terminal_screen(s: &State, cx: &Cx<State>, p: &Palette) -> El {
    let Some(sess) = s.active_session_ref() else {
        return el().w_full().h_full().fill(p.term_strip_bg);
    };

    let mut root = col().key("terminal-screen").w_full().h_full().min_h(0.0);

    if sess.status != crate::state::ConnectionStatus::Connected {
        root = root.child(connection_status_strip(sess, p));
    }

    if sess.search_open {
        root = root.child(search_bar(s, sess, p));
    }

    root = root.child(terminal_area(s, sess, cx, p));

    if s.vault.settings.zellij_bar_enabled
        && (sess.zellij.detected || sess.zellij.active_session.is_some())
    {
        root = root.child(crate::views::zellij_ui::zellij_bar(sess, p));
    }

    root = root.child(phone_session_strip(s, sess, p));

    if sess.addon != KeyboardAddonTab::None {
        root = root.child(addon_panel(s, sess, p, false));
    }

    root = root.child(extra_key_bar(s, sess, p));
    root
}

/// Termius 8.1.0 tablet terminal: top session tabs live in shell; right-side 290pt addon sidebar!
pub fn tablet_terminal_screen(s: &State, cx: &Cx<State>, p: &Palette) -> El {
    let Some(sess) = s.active_session_ref() else {
        return el().w_full().h_full().fill(p.term_strip_bg);
    };
    let show_sidebar = sess.addon != KeyboardAddonTab::None;

    let mut left = col().grow(1.0).min_w(0.0).h_full().min_h(0.0);
    if sess.status != crate::state::ConnectionStatus::Connected {
        left = left.child(connection_status_strip(sess, p));
    }
    if sess.search_open {
        left = left.child(search_bar(s, sess, p));
    }
    left = left.child(terminal_area(s, sess, cx, p));
    if s.vault.settings.zellij_bar_enabled
        && (sess.zellij.detected || sess.zellij.active_session.is_some())
    {
        left = left.child(crate::views::zellij_ui::zellij_bar(sess, p));
    }
    if !cx.has_hardware_keyboard() {
        left = left.child(extra_key_bar(s, sess, p));
    }

    let mut container = row().key("terminal-screen").w_full().h_full().min_h(0.0).child(left);
    if show_sidebar {
        container = container.child(
            col()
                .w(292.0)
                .h_full()
                .min_h(0.0)
                .fill(p.term_addon_bg)
                .border_sides([0.0, 0.0, 0.0, 1.0], hex(0x232A40))
                .child(addon_panel(s, sess, p, true)),
        );
    }
    container
}

/// The terminal canvas with the floating joystick on top. The area reports its size so the
/// joystick can stay inside it.
fn terminal_area(s: &State, sess: &TerminalSession, cx: &Cx<State>, p: &Palette) -> El {
    let sid = sess.id;
    let mut area = col()
        .key(format!("term-area/{sid}"))
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .child(crate::terminal_view::build_terminal_surface(sess, s, cx))
        .on_drawn_layout_tx(move |st: &mut State, [_, _, w, h], tx: &mut Tx| {
            if let Some(t) = st.sessions.iter_mut().find(|t| t.id == sid)
                && ((t.stick.area[0] - w).abs() > 0.5 || (t.stick.area[1] - h).abs() > 0.5)
            {
                t.stick.area = [w, h];
                return;
            }
            tx.live_only();
        });
    if let Some(stick) = crate::views::joystick::overlay(s, sess, p) {
        area = area.child(stick);
    }
    area
}

fn connection_status_strip(sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
    let is_err = matches!(
        sess.status,
        crate::state::ConnectionStatus::Error | crate::state::ConnectionStatus::Closed
    );
    let tint = if is_err { p.danger } else { p.warning };
    let mut bar = border_bottom(
        row()
            .key("term-conn-status")
            .w_full()
            .px(12.0)
            .py(7.0)
            .gap(8.0)
            .fill(p.term_addon_bg)
            .items_center()
            .justify_between(),
        1.0,
        tint,
    )
    .child(
        text(sess.status_text.clone())
            .font(ts(13.0, 600.0))
            .color(tint)
            .grow(1.0),
    );
    if is_err {
        bar = bar.child(
            el().key("term-reconnect-btn")
                .shrink()
                .h(KEY_H)
                .px(16.0)
                .radius(10.0)
                .center()
                .fill(p.term_accent)
                .on_press_tx(move |st: &mut State, tx| st.reconnect_session(sid, tx))
                .child(text("Reconnect").font(ts(13.5, 700.0)).color(hex(0x052E16))),
        );
    }
    bar
}

fn search_bar(s: &State, sess: &TerminalSession, p: &Palette) -> El {
    let hits = sess.term.search(&s.edits.term_search.text).len();
    let sid = sess.id;
    border_bottom(
        row()
            .key("term-search-bar")
            .w_full()
            .px(10.0)
            .py(6.0)
            .gap(8.0)
            .fill(p.term_addon_bg)
            .items_center(),
        1.0,
        hex(0x232A40),
    )
    .child(
        col().grow(1.0).min_w(0.0).child(single_input(
            "term-search-input",
            &s.edits.term_search,
            "Search scrollback...",
            p,
            false,
            |st| &mut st.edits.term_search,
        )),
    )
    .child(text(format!("{hits} hits")).font(ts(12.0, 500.0)).color(hex(0x94A3B8)))
    .child(
        el().key("term-search-close")
            .shrink()
            .w(KEY_H)
            .h(KEY_H)
            .radius(10.0)
            .center()
            .fill(p.term_key_bg)
            .label("Close search")
            .on_press(move |st: &mut State| {
                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                    t.search_open = false;
                }
            })
            .child(icon(&glyphs::CLOSE, 16.0).color(hex(0xE2E8F0))),
    )
}

/// A square touch target of the session strip.
fn strip_button(key: &'static str, label: &'static str, active: bool, p: &Palette, face: El) -> El {
    el().key(key)
        .shrink()
        .w(KEY_H)
        .h(KEY_H)
        .radius(10.0)
        .center()
        .fill(if active { p.term_tab_bg } else { p.term_strip_bg })
        .label(label)
        .press_fill(p.surface_pressed)
        .child(face)
}

fn phone_session_strip(s: &State, active: &TerminalSession, p: &Palette) -> El {
    let active_id = active.id;
    let host_id = active.host_id;
    let addon_open = active.addon != KeyboardAddonTab::None;
    let muted = hex(0xCBD5E1);

    let mut strip = border_top(
        row()
            .key("session-tab-bar")
            .w_full()
            .h(STRIP_H)
            .px(4.0)
            .gap(4.0)
            .items_center()
            .fill(p.term_strip_bg),
        1.0,
        hex(0x232A40),
    )
    .child(
        strip_button(
            "term-back",
            "Back to Vault",
            false,
            p,
            icon(&glyphs::CHEVRON_LEFT, 26.0).color(muted),
        )
        .on_press(|st: &mut State| st.active_session = None),
    );

    let mut tabs = row().grow(1.0).min_w(0.0).gap(4.0).scroll_x().items_center();
    for sess in &s.sessions {
        let sid = sess.id;
        let is_cur = sid == active_id;
        tabs = tabs.child(
            row()
                .key(format!("stab/{sid}"))
                .h(KEY_H)
                .pl(12.0)
                .radius(10.0)
                .fill(if is_cur { p.term_tab_bg } else { p.term_addon_bg })
                .items_center()
                .label(sess.title.clone())
                .on_press(move |st: &mut State| st.active_session = Some(sid))
                .child(
                    text(sess.title.clone())
                        .font(ts(14.0, if is_cur { 600.0 } else { 500.0 }))
                        .color(if is_cur { p.term_accent } else { hex(0x94A3B8) })
                        .max_w(150.0)
                        .truncate(),
                )
                .child(
                    el().key(format!("stab-close/{sid}"))
                        .w(KEY_H)
                        .h(KEY_H)
                        .center()
                        .label("Close session")
                        .on_press(move |st: &mut State| st.close_session(sid))
                        .child(icon(&glyphs::CLOSE, 14.0).color(hex(0x94A3B8))),
                ),
        );
    }
    strip = strip.child(tabs);

    if let Some(hid) = host_id {
        strip = strip.child(
            strip_button(
                "term-jump-sftp",
                "Open SFTP",
                false,
                p,
                text("SFTP").font(mono(11.0, 700.0)).color(muted),
            )
            .on_press(move |st: &mut State| st.open_sftp_for_host(hid)),
        );
    }

    strip
        .child(
            strip_button(
                "term-new-session",
                "New session",
                false,
                p,
                icon(&glyphs::PLUS, 22.0).color(muted),
            )
            .on_press(|st: &mut State| {
                st.active_session = None;
                st.main_tab = MainTab::Connections;
            }),
        )
        .child(
            strip_button(
                "term-addon-toggle",
                "Keyboard tools",
                addon_open,
                p,
                text("⊞")
                    .font(ts(20.0, 600.0))
                    .color(if addon_open { p.term_accent } else { muted }),
            )
            .on_press(move |st: &mut State| {
                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == active_id) {
                    t.addon = if t.addon == KeyboardAddonTab::None {
                        KeyboardAddonTab::Keys
                    } else {
                        KeyboardAddonTab::None
                    };
                }
            }),
        )
}

fn addon_panel(s: &State, sess: &TerminalSession, p: &Palette, is_sidebar: bool) -> El {
    let sid = sess.id;
    let tab_bar = row()
        .w_full()
        .h(STRIP_H)
        .px(4.0)
        .gap(4.0)
        .items_center()
        .fill(p.term_strip_bg);
    let tab_bar = [
        (KeyboardAddonTab::Keys, "⊞", "Keys"),
        (KeyboardAddonTab::Snippets, "{}", "Snippets"),
        (KeyboardAddonTab::History, "◷", "History"),
        (KeyboardAddonTab::Theme, "◑", "Themes"),
        (KeyboardAddonTab::Zellij, "Z", "Zellij"),
    ]
    .into_iter()
    .fold(tab_bar, |r, (tab, icon, label)| {
        let active = sess.addon == tab;
        r.child(
            el().key(format!("addon-tab/{label}"))
                .grow(1.0)
                .h(KEY_H)
                .radius(10.0)
                .center()
                .fill(if active { p.term_tab_bg } else { p.term_strip_bg })
                .label(label)
                .press_fill(p.surface_pressed)
                .on_press(move |st: &mut State| {
                    if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                        t.addon = tab;
                    }
                })
                .child(
                    text(icon)
                        .font(ts(16.0, 700.0))
                        .color(if active { p.term_accent } else { hex(0x94A3B8) }),
                ),
        )
    });

    let body = match sess.addon {
        KeyboardAddonTab::Keys => key_grid_panel(s, sess, p),
        KeyboardAddonTab::Snippets => {
            let mut list = vscroll(col().w_full().gap(6.0));
            for snip in &s.vault.snippets {
                let snip_id = snip.id;
                list = list.child(
                    row()
                        .key(format!("addon-snip/{snip_id}"))
                        .w_full()
                        .min_h(KEY_H + 4.0)
                        .px(14.0)
                        .py(10.0)
                        .radius(10.0)
                        .items_center()
                        .fill(p.term_key_bg)
                        .press_fill(p.surface_pressed)
                        .on_press(move |st: &mut State| st.run_snippet_on_active(snip_id))
                        .child(text(snip.label.clone()).font(ts(14.0, 600.0)).color(hex(0xE2E8F0))),
                );
            }
            list
        }
        KeyboardAddonTab::History => {
            let mut list = vscroll(col().w_full().gap(6.0));
            for cmd in s.vault.shell_history.iter().take(20) {
                let c = cmd.clone();
                list = list.child(
                    row()
                        .w_full()
                        .min_h(KEY_H)
                        .px(12.0)
                        .py(10.0)
                        .radius(10.0)
                        .items_center()
                        .fill(p.term_key_bg)
                        .press_fill(p.surface_pressed)
                        .label(cmd.clone())
                        .on_press(move |st: &mut State| st.send_command_to_active(&c))
                        .child(text(cmd.clone()).font(mono(13.0, 400.0)).color(hex(0xE2E8F0)).truncate()),
                );
            }
            list
        }
        KeyboardAddonTab::Theme => {
            let mut list = vscroll(col().w_full().gap(6.0));
            for t in BUILTIN_THEMES {
                let tid = t.id;
                let selected = sess
                    .theme_id
                    .as_deref()
                    .unwrap_or(&s.vault.settings.terminal_theme_id)
                    == tid;
                list = list.child(
                    row()
                        .key(format!("addon-theme/{tid}"))
                        .w_full()
                        .min_h(KEY_H + 4.0)
                        .px(12.0)
                        .py(10.0)
                        .radius(10.0)
                        .items_center()
                        .fill(hex(t.background))
                        .border(if selected { 2.0 } else { 1.0 }, if selected { p.term_accent } else { hex(0x323A52) })
                        .justify_between()
                        .on_press(move |st: &mut State| {
                            if let Some(target) = st.sessions.iter_mut().find(|x| x.id == sid) {
                                target.theme_id = Some(tid.to_owned());
                            }
                        })
                        .child(text(t.name).font(ts(13.5, 600.0)).color(hex(t.foreground)))
                        .child(
                            row()
                                .gap(4.0)
                                .child(el().w(10.0).h(10.0).radius(5.0).fill(hex(t.ansi[1])))
                                .child(el().w(10.0).h(10.0).radius(5.0).fill(hex(t.ansi[2])))
                                .child(el().w(10.0).h(10.0).radius(5.0).fill(hex(t.ansi[4]))),
                        ),
                );
            }
            list
        }
        KeyboardAddonTab::Zellij => crate::views::zellij_ui::zellij_panel(sess, p),
        KeyboardAddonTab::None => el(),
    };

    let mut panel = col()
        .key("keyboard-addon-panel")
        .w_full()
        .fill(p.term_addon_bg);
    if is_sidebar {
        panel = panel
            .h_full()
            .min_h(0.0)
            .child(tab_bar)
            .child(vscroll(col().w_full().grow(1.0).min_h(0.0)).padding(8.0).child(body));
    } else {
        panel = panel
            .h(ADDON_PANEL_H)
            .child(vscroll(col().w_full().grow(1.0).min_h(0.0)).padding(8.0).child(body))
            .child(tab_bar);
    }
    panel
}
