use hobel::{col, el, row, text, Cx, El};
use openterm_core::BUILTIN_THEMES;
use openterm_term::{encode_key_bytes, ExtraKey};
use openterm_zellij::ZellijAction;

use crate::state::{KeyboardAddonTab, MainTab, State, TerminalSession};
use crate::theme::{hex, Palette};
use crate::views::ui::{border_bottom, border_top, mono, single_input, ts, vscroll};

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

    root = root.child(
        col()
            .grow(1.0)
            .min_h(0.0)
            .child(crate::terminal_view::build_terminal_surface(sess, s, cx)),
    );

    if s.vault.settings.zellij_bar_enabled
        && (sess.zellij.detected || sess.zellij.active_session.is_some())
    {
        root = root.child(zellij_bar(sess, p));
    }

    root = root.child(phone_session_strip(s, sess, p));

    if sess.addon != KeyboardAddonTab::None {
        root = root.child(addon_panel(s, sess, p, false));
    }

    root = root.child(extra_key_strip(sess, p));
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
    left = left.child(
        col()
            .grow(1.0)
            .min_h(0.0)
            .child(crate::terminal_view::build_terminal_surface(sess, s, cx)),
    );
    if s.vault.settings.zellij_bar_enabled
        && (sess.zellij.detected || sess.zellij.active_session.is_some())
    {
        left = left.child(zellij_bar(sess, p));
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
            .font(ts(11.5, 600.0))
            .color(tint)
            .grow(1.0),
    );
    if is_err {
        bar = bar.child(
            el().key("term-reconnect-btn")
                .shrink()
                .px(10.0)
                .py(5.0)
                .radius(6.0)
                .fill(p.term_accent)
                .on_press_tx(move |st: &mut State, tx| st.reconnect_session(sid, tx))
                .child(text("Reconnect").font(ts(11.5, 700.0)).color(hex(0x052E16))),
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
    .child(text(format!("{hits} hits")).font(ts(11.5, 500.0)).color(hex(0x94A3B8)))
    .child(
        el().key("term-search-close")
            .shrink()
            .px(8.0)
            .py(5.0)
            .radius(6.0)
            .fill(p.term_key_bg)
            .on_press(move |st: &mut State| {
                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                    t.search_open = false;
                }
            })
            .child(text("×").font(ts(14.0, 600.0)).color(hex(0xE2E8F0))),
    )
}

fn phone_session_strip(s: &State, active: &TerminalSession, p: &Palette) -> El {
    let active_id = active.id;
    let host_id = active.host_id;
    let addon_open = active.addon != KeyboardAddonTab::None;

    let mut strip = border_top(
        row()
            .key("session-tab-bar")
            .w_full()
            .h(44.0)
            .px(6.0)
            .gap(6.0)
            .items_center()
            .fill(p.term_strip_bg),
        1.0,
        hex(0x232A40),
    )
    .child(
        el().key("term-back")
            .shrink()
            .px(10.0)
            .py(7.0)
            .radius(8.0)
            .label("Back to Vault")
            .on_press(|st: &mut State| st.active_session = None)
            .child(text("‹").font(ts(18.0, 600.0)).color(hex(0xCBD5E1))),
    );

    let mut tabs = row().grow(1.0).min_w(0.0).gap(5.0).scroll_x().items_center();
    for sess in &s.sessions {
        let sid = sess.id;
        let is_cur = sid == active_id;
        tabs = tabs.child(
            row()
                .key(format!("stab/{sid}"))
                .shrink()
                .px(10.0)
                .py(6.0)
                .gap(8.0)
                .radius(8.0)
                .fill(if is_cur { p.term_tab_bg } else { p.term_addon_bg })
                .items_center()
                .on_press(move |st: &mut State| st.active_session = Some(sid))
                .child(
                    text(sess.title.clone())
                        .font(ts(12.5, if is_cur { 600.0 } else { 500.0 }))
                        .color(if is_cur { p.term_accent } else { hex(0x94A3B8) }),
                )
                .child(
                    el().px(3.0)
                        .on_press(move |st: &mut State| st.close_session(sid))
                        .child(text("×").font(ts(13.0, 600.0)).color(hex(0x94A3B8))),
                ),
        );
    }
    strip = strip.child(tabs);

    if let Some(hid) = host_id {
        strip = strip.child(
            el().key("term-jump-sftp")
                .shrink()
                .px(7.0)
                .py(6.0)
                .radius(7.0)
                .label("Open SFTP")
                .on_press(move |st: &mut State| st.open_sftp_for_host(hid))
                .child(text("⇄").font(ts(13.0, 600.0)).color(hex(0x94A3B8))),
        );
    }

    strip
        .child(
            el().key("term-new-session")
                .shrink()
                .px(8.0)
                .py(6.0)
                .radius(7.0)
                .label("New session")
                .on_press(|st: &mut State| {
                    st.active_session = None;
                    st.main_tab = MainTab::Connections;
                })
                .child(text("+").font(ts(16.0, 500.0)).color(hex(0xCBD5E1))),
        )
        .child(
            el().key("term-addon-toggle")
                .shrink()
                .px(8.0)
                .py(6.0)
                .radius(7.0)
                .fill(if addon_open { p.term_tab_bg } else { p.term_strip_bg })
                .label("Keyboard tools")
                .on_press(move |st: &mut State| {
                    if let Some(t) = st.sessions.iter_mut().find(|x| x.id == active_id) {
                        t.addon = if t.addon == KeyboardAddonTab::None {
                            KeyboardAddonTab::Keys
                        } else {
                            KeyboardAddonTab::None
                        };
                    }
                })
                .child(
                    text("⊞")
                        .font(ts(15.0, 600.0))
                        .color(if addon_open { p.term_accent } else { hex(0xCBD5E1) }),
                ),
        )
}

fn zellij_bar(sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
    let session_name = sess
        .zellij
        .active_session
        .clone()
        .unwrap_or_else(|| "zellij".into());

    let mut bar = border_top(
        row()
            .key("zellij-bar")
            .w_full()
            .h(34.0)
            .px(6.0)
            .gap(4.0)
            .items_center()
            .fill(p.term_addon_bg),
        1.0,
        hex(0x232A40),
    )
    .child(
        el().key("zj-session-chip")
            .shrink()
            .px(7.0)
            .py(3.5)
            .radius(6.0)
            .fill(p.term_tab_bg)
            .label("Zellij sessions")
            .on_press(|st: &mut State| st.zellij_picker_open = true)
            .child(text(format!("Z:{session_name}")).font(mono(10.0, 700.0)).color(p.term_accent)),
    )
    .child(
        el().key("zj-mode-pill")
            .shrink()
            .px(6.0)
            .py(3.0)
            .radius(5.0)
            .fill(p.term_key_bg)
            .child(text(sess.zellij.mode.label()).font(mono(9.0, 700.0)).color(p.warning)),
    );

    let mut tabs = row().grow(1.0).min_w(0.0).gap(3.0).scroll_x().items_center();
    for tab in &sess.zellij.tabs {
        let tid = tab.tab_id;
        let sname = session_name.clone();
        let active = tab.active;
        tabs = tabs.child(
            row()
                .key(format!("zj-tab/{tid}"))
                .shrink()
                .px(7.0)
                .py(3.0)
                .radius(5.0)
                .fill(if active { p.term_accent } else { p.term_strip_bg })
                .on_press(move |st: &mut State| {
                    if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                        for jt in &mut t.zellij.tabs {
                            jt.active = jt.tab_id == tid;
                        }
                        t.exec_zellij(ZellijAction::GoToTabById(tid).to_command(&sname));
                    }
                })
                .child(
                    text(tab.name.clone())
                        .font(ts(10.0, if active { 700.0 } else { 500.0 }))
                        .color(if active { hex(0x052E16) } else { hex(0x94A3B8) }),
                ),
        );
    }
    bar = bar.child(tabs);

    let act_btn = |key: &'static str, lbl: &'static str, action: ZellijAction| {
        let sname = session_name.clone();
        el().key(key)
            .shrink()
            .px(6.0)
            .py(3.5)
            .radius(5.0)
            .fill(p.term_key_bg)
            .on_press(move |st: &mut State| {
                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                    t.exec_zellij(action.to_command(&sname));
                }
            })
            .child(text(lbl).font(mono(10.0, 700.0)).color(hex(0xE2E8F0)))
    };

    bar.child(act_btn("zj-new-tab", "+T", ZellijAction::NewTab { name: None }))
        .child(act_btn("zj-split-r", "┃", ZellijAction::NewPaneRight))
        .child(act_btn("zj-split-d", "━", ZellijAction::NewPaneDown))
        .child(act_btn("zj-float", "◱", ZellijAction::ToggleFloatingPanes))
        .child(act_btn("zj-zoom", "⤢", ZellijAction::ToggleFullscreen))
}

fn extra_key_strip(sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
    let ctrl_on = sess.mods.ctrl_active();
    let alt_on = sess.mods.alt_active();

    let k = |label: &'static str, key: ExtraKey, active: bool| {
        el().key(format!("ek/{label}"))
            .shrink()
            .px(9.0)
            .py(7.0)
            .radius(6.0)
            .fill(if active { p.term_accent } else { p.term_key_bg })
            .on_press_tx(move |st: &mut State, tx| {
                tx.haptic(hobel::Haptic::Selection);
                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                    match key {
                        ExtraKey::Ctrl => t.mods.ctrl = !t.mods.ctrl,
                        ExtraKey::Alt => t.mods.alt = !t.mods.alt,
                        other => {
                            let bytes = encode_key_bytes(other, t.mods, t.term.app_cursor());
                            t.send_bytes(bytes);
                            t.mods.consume_oneshot();
                        }
                    }
                }
            })
            .child(
                text(label)
                    .font(mono(11.0, 600.0))
                    .color(if active { hex(0x052E16) } else { hex(0xE2E8F0) }),
            )
    };

    row()
        .key("extra-key-bar")
        .w_full()
        .h(42.0)
        .px(6.0)
        .gap(5.0)
        .items_center()
        .fill(p.term_strip_bg)
        .scroll_x()
        .child(k("shift+tab", ExtraKey::ShiftTab, false))
        .child(k("esc", ExtraKey::Esc, false))
        .child(k("ctrl", ExtraKey::Ctrl, ctrl_on))
        .child(k("alt", ExtraKey::Alt, alt_on))
        .child(k("◄", ExtraKey::Left, false))
        .child(k("▲", ExtraKey::Up, false))
        .child(k("▼", ExtraKey::Down, false))
        .child(k("►", ExtraKey::Right, false))
        .child(k("tab", ExtraKey::Tab, false))
        .child(k("^C", ExtraKey::CtrlC, false))
        .child(k("^D", ExtraKey::CtrlD, false))
        .child(k("^Z", ExtraKey::CtrlZ, false))
        .child(k("^L", ExtraKey::CtrlL, false))
        .child(
            el().key("ek/copy")
                .shrink()
                .px(9.0)
                .py(7.0)
                .radius(6.0)
                .fill(p.term_key_bg)
                .on_press_tx(move |st: &mut State, tx| {
                    if let Some(t) = st.sessions.iter().find(|x| x.id == sid) {
                        let text = t.term.dump_text();
                        tx.copy(&text);
                        st.toast = Some("Screen text copied.".into());
                    }
                })
                .child(text("copy").font(mono(10.5, 600.0)).color(hex(0xE2E8F0))),
        )
        .child(
            el().key("ek/paste")
                .shrink()
                .px(9.0)
                .py(7.0)
                .radius(6.0)
                .fill(p.term_key_bg)
                .on_press_tx(move |st: &mut State, tx| {
                    let _ = st;
                    tx.read_clipboard(move |state: &mut State, clip, _| {
                        let txt = clip.text();
                        if !txt.is_empty() {
                            if let Some(t) = state.sessions.iter().find(|x| x.id == sid) {
                                let bytes = openterm_term::encode_paste(txt, t.term.bracketed_paste());
                                t.send_bytes(bytes);
                            }
                        }
                    });
                })
                .child(text("paste").font(mono(10.5, 600.0)).color(hex(0xE2E8F0))),
        )
        .child(k("|", ExtraKey::Char('|'), false))
        .child(k("/", ExtraKey::Char('/'), false))
        .child(k("~", ExtraKey::Char('~'), false))
}

fn addon_panel(s: &State, sess: &TerminalSession, p: &Palette, is_sidebar: bool) -> El {
    let sid = sess.id;
    let tab_bar = row()
        .w_full()
        .h(42.0)
        .px(6.0)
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
                .h(32.0)
                .radius(7.0)
                .center()
                .fill(if active { p.term_tab_bg } else { p.term_strip_bg })
                .label(label)
                .on_press(move |st: &mut State| {
                    if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                        t.addon = tab;
                    }
                })
                .child(
                    text(icon)
                        .font(ts(13.5, 700.0))
                        .color(if active { p.term_accent } else { hex(0x94A3B8) }),
                ),
        )
    });

    let body = match sess.addon {
        KeyboardAddonTab::Keys => key_grid_panel(sess, p),
        KeyboardAddonTab::Snippets => {
            let mut list = vscroll(col().w_full().gap(6.0));
            for snip in &s.vault.snippets {
                let snip_id = snip.id;
                list = list.child(
                    el().key(format!("addon-snip/{snip_id}"))
                        .w_full()
                        .px(12.0)
                        .py(9.0)
                        .radius(8.0)
                        .fill(p.term_key_bg)
                        .on_press(move |st: &mut State| st.run_snippet_on_active(snip_id))
                        .child(text(snip.label.clone()).font(ts(12.0, 600.0)).color(hex(0xE2E8F0))),
                );
            }
            list
        }
        KeyboardAddonTab::History => {
            let mut list = vscroll(col().w_full().gap(5.0));
            for cmd in s.vault.shell_history.iter().take(20) {
                let c = cmd.clone();
                list = list.child(
                    el().w_full()
                        .px(10.0)
                        .py(7.0)
                        .radius(7.0)
                        .fill(p.term_key_bg)
                        .on_press(move |st: &mut State| st.send_command_to_active(&c))
                        .child(text(cmd.clone()).font(mono(11.5, 400.0)).color(hex(0xE2E8F0))),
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
                        .px(10.0)
                        .py(8.0)
                        .radius(8.0)
                        .fill(hex(t.background))
                        .border(if selected { 2.0 } else { 1.0 }, if selected { p.term_accent } else { hex(0x323A52) })
                        .justify_between()
                        .on_press(move |st: &mut State| {
                            if let Some(target) = st.sessions.iter_mut().find(|x| x.id == sid) {
                                target.theme_id = Some(tid.to_owned());
                            }
                        })
                        .child(text(t.name).font(ts(11.5, 600.0)).color(hex(t.foreground)))
                        .child(
                            row()
                                .gap(3.0)
                                .child(el().w(8.0).h(8.0).radius(4.0).fill(hex(t.ansi[1])))
                                .child(el().w(8.0).h(8.0).radius(4.0).fill(hex(t.ansi[2])))
                                .child(el().w(8.0).h(8.0).radius(4.0).fill(hex(t.ansi[4]))),
                        ),
                );
            }
            list
        }
        KeyboardAddonTab::Zellij => {
            let sname = sess.zellij.active_session.clone().unwrap_or_else(|| "main".into());
            let mut list = col().w_full().gap(6.0);
            for (lbl, act) in [
                ("Session Picker", None),
                ("New Tab", Some(ZellijAction::NewTab { name: None })),
                ("Split Right", Some(ZellijAction::NewPaneRight)),
                ("Split Down", Some(ZellijAction::NewPaneDown)),
                ("Toggle Floating", Some(ZellijAction::ToggleFloatingPanes)),
                ("Toggle Fullscreen", Some(ZellijAction::ToggleFullscreen)),
                ("Sync Input", Some(ZellijAction::ToggleSyncTab)),
                ("Detach Session", Some(ZellijAction::Detach)),
            ] {
                let sn = sname.clone();
                list = list.child(
                    el().w_full()
                        .px(12.0)
                        .py(9.0)
                        .radius(8.0)
                        .fill(p.term_key_bg)
                        .on_press(move |st: &mut State| {
                            if let Some(a) = &act {
                                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                                    t.exec_zellij(a.to_command(&sn));
                                }
                            } else {
                                st.zellij_picker_open = true;
                            }
                        })
                        .child(text(lbl).font(ts(12.0, 600.0)).color(p.term_accent)),
                );
            }
            list
        }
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
            .h(250.0)
            .child(vscroll(col().w_full().grow(1.0).min_h(0.0)).padding(8.0).child(body))
            .child(tab_bar);
    }
    panel
}

fn key_grid_panel(sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
    let sname = sess.zellij.active_session.clone().unwrap_or_else(|| "main".into());

    let btn = |label: &'static str, key: ExtraKey| {
        el().grow(1.0)
            .h(34.0)
            .radius(7.0)
            .fill(p.term_key_bg)
            .center()
            .on_press(move |st: &mut State| {
                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                    match key {
                        ExtraKey::Ctrl => t.mods.ctrl = !t.mods.ctrl,
                        ExtraKey::Alt => t.mods.alt = !t.mods.alt,
                        other => {
                            let bytes = encode_key_bytes(other, t.mods, t.term.app_cursor());
                            t.send_bytes(bytes);
                            t.mods.consume_oneshot();
                        }
                    }
                }
            })
            .child(text(label).font(mono(11.0, 600.0)).color(hex(0xE2E8F0)))
    };

    let zbtn = |label: &'static str, act: ZellijAction| {
        let sn = sname.clone();
        el().grow(1.0)
            .h(34.0)
            .radius(7.0)
            .fill(p.term_tab_bg)
            .center()
            .on_press(move |st: &mut State| {
                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                    t.exec_zellij(act.to_command(&sn));
                }
            })
            .child(text(label).font(mono(10.5, 700.0)).color(p.term_accent))
    };

    col()
        .w_full()
        .gap(5.0)
        .child(row().w_full().gap(5.0).child(btn("shift+tab", ExtraKey::ShiftTab)).child(btn("esc", ExtraKey::Esc)).child(btn("ctrl", ExtraKey::Ctrl)))
        .child(row().w_full().gap(5.0).child(btn("←", ExtraKey::Left)).child(btn("↑", ExtraKey::Up)).child(btn("↓", ExtraKey::Down)).child(btn("→", ExtraKey::Right)))
        .child(row().w_full().gap(5.0).child(zbtn("Z: split┃", ZellijAction::NewPaneRight)).child(zbtn("Z: split━", ZellijAction::NewPaneDown)))
        .child(row().w_full().gap(5.0).child(zbtn("Z: +tab", ZellijAction::NewTab { name: None })).child(zbtn("Z: float", ZellijAction::ToggleFloatingPanes)))
        .child(row().w_full().gap(5.0).child(btn("alt", ExtraKey::Alt)).child(btn("tab", ExtraKey::Tab)).child(btn("ins", ExtraKey::Insert)).child(btn("del", ExtraKey::Delete)))
        .child(row().w_full().gap(5.0).child(btn("home", ExtraKey::Home)).child(btn("pgUp", ExtraKey::PageUp)).child(btn("pgDn", ExtraKey::PageDown)).child(btn("end", ExtraKey::End)))
        .child(row().w_full().gap(5.0).child(btn("/", ExtraKey::Char('/'))).child(btn("\\", ExtraKey::Char('\\'))).child(btn("|", ExtraKey::Char('|'))).child(btn("-", ExtraKey::Char('-'))))
        .child(row().w_full().gap(5.0).child(btn("~", ExtraKey::Char('~'))).child(btn(";", ExtraKey::Char(';'))).child(btn(":", ExtraKey::Char(':'))).child(btn("$", ExtraKey::Char('$'))))
        .child(row().w_full().gap(5.0).child(btn("F1", ExtraKey::F(1))).child(btn("F2", ExtraKey::F(2))).child(btn("F3", ExtraKey::F(3))).child(btn("F4", ExtraKey::F(4))))
        .child(row().w_full().gap(5.0).child(btn("F5", ExtraKey::F(5))).child(btn("F6", ExtraKey::F(6))).child(btn("F7", ExtraKey::F(7))).child(btn("F8", ExtraKey::F(8))))
        .child(row().w_full().gap(5.0).child(btn("F9", ExtraKey::F(9))).child(btn("F10", ExtraKey::F(10))).child(btn("F11", ExtraKey::F(11))).child(btn("F12", ExtraKey::F(12))))
}
