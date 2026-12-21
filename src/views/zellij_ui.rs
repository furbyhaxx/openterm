use hobel::{Color, El, TextEdit, col, el, row, text};
use openterm_zellij::{ZellijAction, ZellijPane, ZellijSession, ZellijTab, short_age};
use uuid::Uuid;

use crate::state::zellij_actions::ZellijDialog;
use crate::state::{State, TerminalSession};
use crate::theme::{Palette, hex};
use crate::views::modals::backdrop;
use crate::views::ui::{border_top, mono, single_input, ts, vscroll};

const TOUCH: f32 = 44.0;

fn press_action(sid: Uuid, action: ZellijAction) -> impl Fn(&mut State) + 'static {
    move |st: &mut State| st.zellij_run(sid, action.clone())
}

/// A touch button at least 44 pt tall and wide.
fn button(
    key: impl Into<String>,
    label: impl Into<String>,
    fill: Color,
    fg: Color,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let label = label.into();
    el().key(key)
        .h(TOUCH)
        .min_w(TOUCH)
        .px(14.0)
        .radius(10.0)
        .fill(fill)
        .center()
        .label(label.clone())
        .on_press(press)
        .child(text(label).font(ts(13.0, 600.0)).color(fg).nowrap())
}

fn session_chip(sess: &TerminalSession, p: &Palette) -> El {
    let z = &sess.zellij;
    let (label, color) = match (&z.active_session, &z.pending_session) {
        (Some(name), _) => (name.clone(), p.term_accent),
        (None, Some(name)) => (format!("{name}…"), p.warning),
        (None, None) => ("Attach".to_owned(), p.text_muted),
    };
    el().key("zj-session-chip")
        .h(TOUCH)
        .max_w(130.0)
        .px(12.0)
        .radius(10.0)
        .fill(p.term_tab_bg)
        .center()
        .label("Zellij sessions")
        .on_press(|st: &mut State| st.open_zellij_picker())
        .child(text(label).font(mono(13.0, 700.0)).color(color).truncate())
}

fn mode_pill(sess: &TerminalSession, p: &Palette) -> El {
    let mode = sess.zellij.mode;
    let color = match mode {
        openterm_zellij::ZellijInputMode::Normal => p.term_accent,
        openterm_zellij::ZellijInputMode::Locked => p.warning,
        _ => p.accent,
    };
    el().key("zj-mode-pill")
        .shrink()
        .px(8.0)
        .py(4.0)
        .radius(6.0)
        .fill(p.term_key_bg)
        .child(
            text(mode.label())
                .font(mono(12.0, 700.0))
                .color(color)
                .nowrap(),
        )
}

fn tab_pill(sid: Uuid, tab: &ZellijTab, p: &Palette) -> El {
    let tab_id = tab.tab_id;
    let active = tab.active;
    el().key(format!("zj-tab/{tab_id}"))
        .h(TOUCH)
        .min_w(TOUCH)
        .px(12.0)
        .radius(10.0)
        .fill(if active {
            p.term_accent
        } else {
            p.term_strip_bg
        })
        .center()
        .label(format!("Tab {}", tab.name))
        .on_press(move |st: &mut State| st.zellij_run(sid, ZellijAction::GoToTabById(tab_id)))
        .on_secondary_press(move |st: &mut State, _, _| {
            st.zellij_dialog = Some(ZellijDialog::TabMenu { tab_id });
        })
        .child(
            text(tab.name.clone())
                .font(ts(13.0, if active { 700.0 } else { 500.0 }))
                .color(if active { hex(0x052E16) } else { hex(0xCBD5E1) })
                .nowrap(),
        )
}

fn action_button(
    sid: Uuid,
    key: &'static str,
    label: &'static str,
    action: ZellijAction,
    on: bool,
    p: &Palette,
) -> El {
    button(
        key,
        label,
        if on { p.term_tab_bg } else { p.term_key_bg },
        if on { p.term_accent } else { hex(0xE2E8F0) },
        press_action(sid, action),
    )
}

/// The Zellij bar above the keys: session chip, mode, tabs and quick actions.
pub fn zellij_bar(sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
    let z = &sess.zellij;
    let attached = z.active_session.is_some();
    let collapsed = sess.zellij_link.actions_collapsed;

    let mut top = row()
        .key("zellij-bar-top")
        .w_full()
        .h(52.0)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .child(session_chip(sess, p));
    if attached {
        top = top.child(mode_pill(sess, p));
        let mut tabs = row()
            .key("zj-tabs")
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .scroll_x()
            .items_center();
        if z.events_connected {
            for tab in &z.tabs {
                tabs = tabs.child(tab_pill(sid, tab, p));
            }
        } else {
            tabs = tabs.child(
                text("connecting…")
                    .font(ts(13.0, 500.0))
                    .color(p.text_muted),
            );
        }
        top = top
            .child(tabs)
            .child(button(
                "zj-new-tab",
                "+",
                p.term_key_bg,
                hex(0xE2E8F0),
                press_action(sid, ZellijAction::NewTab { name: None }),
            ))
            .child(button(
                "zj-actions-toggle",
                if collapsed { "···" } else { "–" },
                if collapsed {
                    p.term_key_bg
                } else {
                    p.term_tab_bg
                },
                if collapsed {
                    hex(0xE2E8F0)
                } else {
                    p.term_accent
                },
                move |st: &mut State| {
                    if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                        t.zellij_link.actions_collapsed = !t.zellij_link.actions_collapsed;
                    }
                },
            ));
    } else {
        top = top.child(
            el().grow(1.0).min_w(0.0).child(
                text("Not attached to a Zellij session")
                    .font(ts(13.0, 500.0))
                    .color(p.text_muted)
                    .truncate(),
            ),
        );
    }

    let mut bar = border_top(
        col().key("zellij-bar").w_full().fill(p.term_addon_bg),
        1.0,
        hex(0x232A40),
    )
    .child(top);

    if attached && !collapsed && z.events_connected {
        let floating = z.active_tab().is_some_and(|t| t.floating_visible);
        let zoomed = z.active_tab().is_some_and(|t| t.fullscreen);
        bar = bar.child(
            row()
                .key("zellij-bar-actions")
                .w_full()
                .h(52.0)
                .px(6.0)
                .pb(8.0)
                .gap(6.0)
                .items_center()
                .scroll_x()
                .child(action_button(
                    sid,
                    "zj-split-r",
                    "Split →",
                    ZellijAction::NewPaneRight,
                    false,
                    p,
                ))
                .child(action_button(
                    sid,
                    "zj-split-d",
                    "Split ↓",
                    ZellijAction::NewPaneDown,
                    false,
                    p,
                ))
                .child(action_button(
                    sid,
                    "zj-float-new",
                    "New float",
                    ZellijAction::NewFloatingPane,
                    false,
                    p,
                ))
                .child(action_button(
                    sid,
                    "zj-float",
                    "Floats",
                    ZellijAction::ToggleFloatingPanes,
                    floating,
                    p,
                ))
                .child(action_button(
                    sid,
                    "zj-zoom",
                    "Zoom",
                    ZellijAction::ToggleFullscreen,
                    zoomed,
                    p,
                ))
                .child(action_button(
                    sid,
                    "zj-next-pane",
                    "Next pane",
                    ZellijAction::FocusNextPane,
                    false,
                    p,
                ))
                .child(action_button(
                    sid,
                    "zj-close-pane",
                    "Close pane",
                    ZellijAction::ClosePane,
                    false,
                    p,
                )),
        );
    }
    bar
}

fn section_title(label: &str, p: &Palette) -> El {
    text(label.to_owned())
        .font(ts(13.0, 700.0))
        .color(p.text_muted)
}

fn pane_row(sid: Uuid, pane: &ZellijPane, p: &Palette) -> El {
    let id = pane.id.clone();
    let mut badges = row().gap(6.0).items_center();
    for (on, label) in [
        (pane.floating, "FLOAT"),
        (pane.fullscreen, "ZOOM"),
        (pane.exited, "EXITED"),
    ] {
        if on {
            badges = badges.child(
                text(label)
                    .font(mono(12.0, 700.0))
                    .color(p.warning)
                    .nowrap(),
            );
        }
    }
    row()
        .key(format!("zj-pane/{id}"))
        .w_full()
        .min_h(48.0)
        .px(12.0)
        .gap(8.0)
        .radius(10.0)
        .fill(if pane.focused {
            p.term_tab_bg
        } else {
            p.term_key_bg
        })
        .items_center()
        .label(format!("Focus pane {}", pane.display_title()))
        .on_press(move |st: &mut State| st.zellij_focus_pane(sid, &id))
        .child(
            text(pane.display_title())
                .font(ts(13.0, if pane.focused { 700.0 } else { 500.0 }))
                .color(if pane.focused {
                    p.term_accent
                } else {
                    hex(0xE2E8F0)
                })
                .truncate(),
        )
        .child(el().grow(1.0))
        .child(badges)
}

fn tab_row(sid: Uuid, tab: &ZellijTab, p: &Palette) -> El {
    let tab_id = tab.tab_id;
    let panes = if tab.pane_count == 1 {
        "1 pane".to_owned()
    } else {
        format!("{} panes", tab.pane_count)
    };
    row()
        .key(format!("zj-tab-row/{tab_id}"))
        .w_full()
        .min_h(48.0)
        .px(12.0)
        .gap(8.0)
        .radius(10.0)
        .fill(if tab.active {
            p.term_tab_bg
        } else {
            p.term_key_bg
        })
        .items_center()
        .label(format!("Go to tab {}", tab.name))
        .on_press(move |st: &mut State| st.zellij_run(sid, ZellijAction::GoToTabById(tab_id)))
        .on_secondary_press(move |st: &mut State, _, _| {
            st.zellij_dialog = Some(ZellijDialog::TabMenu { tab_id });
        })
        .child(
            text(tab.name.clone())
                .font(ts(13.0, if tab.active { 700.0 } else { 500.0 }))
                .color(if tab.active {
                    p.term_accent
                } else {
                    hex(0xE2E8F0)
                })
                .truncate(),
        )
        .child(el().grow(1.0))
        .child(
            text(panes)
                .font(ts(12.0, 500.0))
                .color(p.text_muted)
                .nowrap(),
        )
}

fn button_grid(buttons: Vec<El>) -> El {
    let mut grid = col().w_full().gap(6.0);
    let mut it = buttons.into_iter();
    while let Some(first) = it.next() {
        let mut line = row().w_full().gap(6.0).child(first.grow(1.0));
        if let Some(second) = it.next() {
            line = line.child(second.grow(1.0));
        }
        grid = grid.child(line);
    }
    grid
}

/// The panel behind the Zellij tab of the keyboard add-ons: state, tabs, panes and actions.
pub fn zellij_panel(sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
    let z = &sess.zellij;
    let mut panel = col().key("zellij-panel").w_full().gap(10.0);

    let header = match &z.active_session {
        Some(name) => {
            let tabs = z.tabs.len();
            let panes = z.panes.iter().filter(|p| p.is_user_pane()).count();
            let version = z.version.clone().unwrap_or_default();
            col()
                .w_full()
                .gap(2.0)
                .child(
                    text(name.clone())
                        .font(mono(15.0, 700.0))
                        .color(p.term_accent)
                        .truncate(),
                )
                .child(
                    text(format!(
                        "{version} · {tabs} tabs · {panes} panes · {}",
                        z.mode.label()
                    ))
                    .font(ts(12.0, 500.0))
                    .color(p.text_muted)
                    .truncate(),
                )
        }
        None => col()
            .w_full()
            .gap(2.0)
            .child(text("Not attached").font(ts(15.0, 700.0)).color(p.text))
            .child(
                text(z.pending_session.as_ref().map_or(
                    "Attach to a session to control its tabs and panes.".to_owned(),
                    |n| format!("Attaching to {n}…"),
                ))
                .font(ts(12.5, 500.0))
                .color(p.text_muted)
                .wrap(),
            ),
    };
    panel = panel.child(header);

    let mut top_buttons = vec![button(
        "zj-open-picker",
        "Sessions",
        p.term_tab_bg,
        p.term_accent,
        |st: &mut State| st.open_zellij_picker(),
    )];
    if z.active_session.is_some() {
        top_buttons.push(button(
            "zj-detach",
            "Detach",
            p.term_key_bg,
            hex(0xE2E8F0),
            move |st: &mut State| st.zellij_detach(sid),
        ));
        top_buttons.push(button(
            "zj-refresh",
            "Refresh",
            p.term_key_bg,
            hex(0xE2E8F0),
            move |st: &mut State| st.zellij_refresh(sid),
        ));
    }
    panel = panel.child(button_grid(top_buttons));

    if z.active_session.is_none() || !z.events_connected {
        return panel;
    }

    if let Some(tab) = z.active_tab() {
        panel = panel.child(section_title(&format!("Panes in {}", tab.name), p));
        let mut panes = col().w_full().gap(6.0);
        for pane in z.panes_in_tab(tab.tab_id) {
            panes = panes.child(pane_row(sid, pane, p));
        }
        panel = panel.child(panes);
    }

    panel = panel.child(section_title("Tabs", p));
    let mut tabs = col().w_full().gap(6.0);
    for tab in &z.tabs {
        tabs = tabs.child(tab_row(sid, tab, p));
    }
    panel = panel.child(tabs);

    let act = |key: &'static str, label: &'static str, action: ZellijAction| {
        action_button(sid, key, label, action, false, p)
    };
    panel = panel
        .child(section_title("Actions", p))
        .child(button_grid(vec![
            act(
                "zjp-new-tab",
                "New tab",
                ZellijAction::NewTab { name: None },
            ),
            act("zjp-split-r", "Split →", ZellijAction::NewPaneRight),
            act("zjp-split-d", "Split ↓", ZellijAction::NewPaneDown),
            act("zjp-float-new", "New float", ZellijAction::NewFloatingPane),
            act(
                "zjp-float",
                "Show/hide floats",
                ZellijAction::ToggleFloatingPanes,
            ),
            act(
                "zjp-embed",
                "Float/embed pane",
                ZellijAction::ToggleEmbedOrFloating,
            ),
            act("zjp-zoom", "Zoom pane", ZellijAction::ToggleFullscreen),
            act("zjp-sync", "Sync input", ZellijAction::ToggleSyncTab),
            act("zjp-next", "Next pane", ZellijAction::FocusNextPane),
            act("zjp-prev", "Previous pane", ZellijAction::FocusPrevPane),
            act("zjp-close", "Close pane", ZellijAction::ClosePane),
            act("zjp-close-tab", "Close tab", ZellijAction::CloseTab),
        ]))
        .child(section_title("Grow pane", p))
        .child(resize_row(sid, true, p))
        .child(section_title("Shrink pane", p))
        .child(resize_row(sid, false, p))
        .child(section_title("Scroll", p))
        .child(button_grid(vec![
            act("zjp-page-up", "Page ↑", ZellijAction::PageScrollUp),
            act("zjp-page-down", "Page ↓", ZellijAction::PageScrollDown),
            act("zjp-scroll-up", "Line ↑", ZellijAction::ScrollUp),
            act("zjp-scroll-down", "Line ↓", ZellijAction::ScrollDown),
        ]));
    panel
}

fn resize_row(sid: Uuid, grow: bool, p: &Palette) -> El {
    let mut line = row().w_full().gap(6.0);
    for (label, direction) in [("←", "left"), ("↑", "up"), ("↓", "down"), ("→", "right")] {
        line = line.child(
            button(
                format!("zjp-resize-{grow}-{direction}"),
                label,
                p.term_key_bg,
                hex(0xE2E8F0),
                press_action(sid, ZellijAction::Resize { grow, direction }),
            )
            .grow(1.0),
        );
    }
    line
}

fn modal_card(p: &Palette) -> El {
    col()
        .w_full()
        .max_w(440.0)
        .padding(18.0)
        .radius(18.0)
        .fill(p.surface)
        .border(1.0, p.border)
        .gap(12.0)
}

fn input_box(
    key: &'static str,
    edit: &TextEdit,
    placeholder: &'static str,
    p: &Palette,
    access: fn(&mut State) -> &mut TextEdit,
) -> El {
    el().w_full()
        .min_h(TOUCH)
        .px(12.0)
        .radius(10.0)
        .fill(p.bg)
        .border(1.0, p.border)
        .items_center()
        .child(single_input(key, edit, placeholder, p, false, access))
}

fn session_row(sid: Uuid, zs: &ZellijSession, attached_here: bool, p: &Palette) -> El {
    let name = zs.name.clone();
    let mut meta = Vec::new();
    if let Some(created) = &zs.created {
        meta.push(format!("created {} ago", short_age(created)));
    }
    if let Some(clients) = zs.clients {
        meta.push(format!("{clients} attached"));
    }
    if zs.exited {
        meta.push("exited".to_owned());
    }
    let (primary_label, primary_fill, primary_fg) = if attached_here {
        ("Attached", p.term_tab_bg, p.term_accent)
    } else if zs.exited {
        ("Resurrect", p.accent, p.accent_text)
    } else {
        ("Attach", p.accent, p.accent_text)
    };
    let (n_attach, n_rename, n_kill) = (name.clone(), name.clone(), name.clone());
    let exited = zs.exited;
    col()
        .key(format!("zj-session/{name}"))
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(12.0)
        .fill(p.bg)
        .border(
            1.0,
            if attached_here {
                p.term_accent
            } else {
                p.border_subtle
            },
        )
        .child(
            text(name.clone())
                .font(mono(15.0, 700.0))
                .color(p.text)
                .truncate(),
        )
        .child(
            text(meta.join(" · "))
                .font(ts(12.5, 500.0))
                .color(p.text_muted)
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(
                    button(
                        format!("zj-attach/{name}"),
                        primary_label,
                        primary_fill,
                        primary_fg,
                        move |st: &mut State| {
                            if !attached_here {
                                st.zellij_attach(sid, &n_attach, false);
                            }
                            st.zellij_picker_open = false;
                        },
                    )
                    .grow(1.0),
                )
                .child(button(
                    format!("zj-rename/{name}"),
                    "Rename",
                    p.surface_elevated,
                    p.text,
                    move |st: &mut State| {
                        st.edits.zellij_rename = TextEdit::new(&n_rename);
                        st.zellij_dialog = Some(ZellijDialog::RenameSession {
                            name: n_rename.clone(),
                        });
                    },
                ))
                .child(button(
                    format!("zj-kill/{name}"),
                    if exited { "Delete" } else { "Kill" },
                    p.surface_elevated,
                    p.danger,
                    move |st: &mut State| {
                        st.zellij_dialog = Some(ZellijDialog::ConfirmKill {
                            name: n_kill.clone(),
                            exited,
                        });
                    },
                )),
        )
}

/// The session picker: attached state, every session on the host and a field to create one.
pub fn zellij_picker_modal(s: &State, p: &Palette) -> Option<El> {
    if !s.zellij_picker_open {
        return None;
    }
    let sess = s.active_session_ref()?;
    let sid = sess.id;
    let z = &sess.zellij;

    let mut list = col().w_full().gap(8.0);
    if z.sessions.is_empty() {
        list = list.child(
            text("No sessions on this host yet. Create one below.")
                .font(ts(13.0, 500.0))
                .color(p.text_muted)
                .wrap(),
        );
    }
    for zs in &z.sessions {
        let here = z.active_session.as_deref() == Some(zs.name.as_str());
        list = list.child(session_row(sid, zs, here, p));
    }

    let mut card = modal_card(p).child(
        row()
            .w_full()
            .items_center()
            .child(text("Zellij sessions").font(ts(18.0, 700.0)).color(p.text))
            .child(el().grow(1.0))
            .child(button(
                "zj-picker-refresh",
                "Refresh",
                p.surface_elevated,
                p.text,
                move |st: &mut State| st.zellij_refresh(sid),
            )),
    );
    if let Some(name) = &z.active_session {
        card = card.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    text(format!("Attached to {name}"))
                        .font(ts(13.0, 600.0))
                        .color(p.term_accent)
                        .truncate(),
                )
                .child(el().grow(1.0))
                .child(button(
                    "zj-picker-detach",
                    "Detach",
                    p.surface_elevated,
                    p.text,
                    move |st: &mut State| {
                        st.zellij_detach(sid);
                        st.zellij_picker_open = false;
                    },
                )),
        );
    }
    card = card
        .child(vscroll(col().w_full().max_h(340.0)).child(list))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    input_box(
                        "zellij-new-session",
                        &s.edits.zellij_new_name,
                        "New session name",
                        p,
                        |st| &mut st.edits.zellij_new_name,
                    )
                    .grow(1.0),
                )
                .child(button(
                    "zj-create",
                    "Create",
                    p.accent,
                    p.accent_text,
                    move |st: &mut State| {
                        let name = st.edits.zellij_new_name.text.trim().to_owned();
                        st.zellij_attach(sid, &name, true);
                        if st.toast.is_none() {
                            st.edits.zellij_new_name = TextEdit::default();
                            st.zellij_picker_open = false;
                        }
                    },
                )),
        )
        .child(
            button(
                "zj-picker-close",
                "Close",
                p.surface_elevated,
                p.text_muted,
                |st: &mut State| st.zellij_picker_open = false,
            )
            .w_full(),
        );
    Some(backdrop(card))
}

fn menu_row(
    key: &'static str,
    label: &'static str,
    color: Color,
    p: &Palette,
    press: impl Fn(&mut State) + 'static,
) -> El {
    button(key, label, p.surface_elevated, color, press).w_full()
}

/// Long-press menu, rename entry and kill confirmation.
pub fn zellij_dialog_modal(s: &State, p: &Palette) -> Option<El> {
    let dialog = s.zellij_dialog.as_ref()?;
    let sess = s.active_session_ref()?;
    let sid = sess.id;
    let close = |st: &mut State| st.zellij_dialog = None;
    let cancel = || menu_row("zj-dialog-cancel", "Cancel", p.text_muted, p, close);

    let card = match dialog {
        ZellijDialog::TabMenu { tab_id } => {
            let tab_id = *tab_id;
            let name = sess
                .zellij
                .tabs
                .iter()
                .find(|t| t.tab_id == tab_id)
                .map_or_else(|| "tab".to_owned(), |t| t.name.clone());
            let rename_name = name.clone();
            modal_card(p)
                .child(
                    text(format!("Tab {name}"))
                        .font(ts(18.0, 700.0))
                        .color(p.text)
                        .truncate(),
                )
                .child(menu_row(
                    "zj-tab-rename",
                    "Rename",
                    p.text,
                    p,
                    move |st: &mut State| {
                        st.edits.zellij_rename = TextEdit::new(&rename_name);
                        st.zellij_dialog = Some(ZellijDialog::RenameTab { tab_id });
                    },
                ))
                .child(menu_row(
                    "zj-tab-left",
                    "Move left",
                    p.text,
                    p,
                    move |st: &mut State| {
                        st.zellij_move_tab(sid, tab_id, false);
                        st.zellij_dialog = None;
                    },
                ))
                .child(menu_row(
                    "zj-tab-right",
                    "Move right",
                    p.text,
                    p,
                    move |st: &mut State| {
                        st.zellij_move_tab(sid, tab_id, true);
                        st.zellij_dialog = None;
                    },
                ))
                .child(menu_row(
                    "zj-tab-close",
                    "Close tab",
                    p.danger,
                    p,
                    move |st: &mut State| {
                        st.zellij_run(sid, ZellijAction::CloseTabById(tab_id));
                        st.zellij_dialog = None;
                    },
                ))
                .child(cancel())
        }
        ZellijDialog::RenameTab { tab_id } => {
            let tab_id = *tab_id;
            modal_card(p)
                .child(text("Rename tab").font(ts(18.0, 700.0)).color(p.text))
                .child(input_box(
                    "zellij-rename",
                    &s.edits.zellij_rename,
                    "Tab name",
                    p,
                    |st| &mut st.edits.zellij_rename,
                ))
                .child(
                    row().w_full().gap(8.0).child(cancel().grow(1.0)).child(
                        button(
                            "zj-rename-save",
                            "Save",
                            p.accent,
                            p.accent_text,
                            move |st: &mut State| {
                                let name = st.edits.zellij_rename.text.clone();
                                st.zellij_rename_tab(sid, tab_id, &name);
                                st.zellij_dialog = None;
                            },
                        )
                        .grow(1.0),
                    ),
                )
        }
        ZellijDialog::RenameSession { name } => {
            let old = name.clone();
            modal_card(p)
                .child(
                    text(format!("Rename {name}"))
                        .font(ts(18.0, 700.0))
                        .color(p.text)
                        .truncate(),
                )
                .child(input_box(
                    "zellij-rename",
                    &s.edits.zellij_rename,
                    "Session name",
                    p,
                    |st| &mut st.edits.zellij_rename,
                ))
                .child(
                    row().w_full().gap(8.0).child(cancel().grow(1.0)).child(
                        button(
                            "zj-rename-save",
                            "Save",
                            p.accent,
                            p.accent_text,
                            move |st: &mut State| {
                                let new = st.edits.zellij_rename.text.clone();
                                st.zellij_rename_session(sid, &old, &new);
                                st.zellij_dialog = None;
                            },
                        )
                        .grow(1.0),
                    ),
                )
        }
        ZellijDialog::ConfirmKill { name, exited } => {
            let (target, exited) = (name.clone(), *exited);
            let (verb, detail) = if exited {
                ("Delete", "The saved session is removed for good.")
            } else {
                ("Kill", "Everything running inside it stops.")
            };
            modal_card(p)
                .child(
                    text(format!("{verb} {name}?"))
                        .font(ts(18.0, 700.0))
                        .color(p.text)
                        .truncate(),
                )
                .child(
                    text(detail)
                        .font(ts(13.0, 500.0))
                        .color(p.text_muted)
                        .wrap(),
                )
                .child(
                    row().w_full().gap(8.0).child(cancel().grow(1.0)).child(
                        button(
                            "zj-kill-confirm",
                            verb,
                            p.danger,
                            hex(0xFFFFFF),
                            move |st: &mut State| {
                                st.zellij_kill_session(sid, &target, exited);
                                st.zellij_dialog = None;
                            },
                        )
                        .grow(1.0),
                    ),
                )
        }
    };
    Some(backdrop(card))
}

#[cfg(test)]
#[path = "zellij_ui_tests.rs"]
mod tests;
