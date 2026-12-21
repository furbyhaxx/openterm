use hobel::{col, el, row, text, El};
use openterm_zellij::ZellijAction;

use crate::state::{State, TerminalSession};
use crate::theme::{hex, Palette};
use crate::views::ui::{border_top, mono, ts};

pub fn zellij_bar(sess: &TerminalSession, p: &Palette) -> El {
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

pub fn zellij_panel(sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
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
