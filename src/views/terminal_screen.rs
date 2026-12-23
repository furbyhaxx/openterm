//! The screen of the front terminal: header, search, the canvas with its joystick and
//! connection notice, the Zellij bar, the tools panel and the key bar. Phones stack them;
//! wide windows put the tools panel at the side and leave the soft keyboard's keys out.

use hobel::{col, el, row, Cx, El, Tx};
use openterm_core::AppearanceMode;

use crate::state::{ConnectionStatus, KeyboardAddonTab, State, TerminalSession};
use crate::theme::{palette, Ui};
use crate::views::key_bar::extra_key_bar;
use crate::views::terminal_header::{connection_notice, header, search_bar};
use crate::views::terminal_tools::tools_panel;
use crate::views::zellij_ui::zellij_bar;

pub fn phone_terminal_screen(s: &State, cx: &Cx<State>, ui: &Ui) -> El {
    let Some(sess) = s.active_session_ref() else {
        return el().w_full().h_full().fill(ui.nav_bg);
    };
    let mut root = screen_frame(col(), ui);
    root = root.children(main_column(s, sess, cx, ui));
    if sess.addon != KeyboardAddonTab::None {
        root = root.child(tools_panel(s, sess, ui, false));
    }
    if key_bar_shown(s, cx, ui) {
        root = root.child(extra_key_bar(s, sess, ui));
    }
    root
}

pub fn tablet_terminal_screen(s: &State, cx: &Cx<State>, ui: &Ui) -> El {
    let Some(sess) = s.active_session_ref() else {
        return el().w_full().h_full().fill(ui.nav_bg);
    };
    let mut left = col().grow(1.0).min_w(0.0).h_full().min_h(0.0).children(main_column(s, sess, cx, ui));
    if key_bar_shown(s, cx, ui) {
        left = left.child(extra_key_bar(s, sess, ui));
    }
    let mut screen = screen_frame(row(), ui).child(left);
    if sess.addon != KeyboardAddonTab::None {
        screen = screen.child(tools_panel(s, sess, ui, true));
    }
    screen
}

/// The canvas takes a new size only when it stops moving, so nothing around it glides.
fn screen_frame(e: El, ui: &Ui) -> El {
    e.key("terminal-screen").w_full().h_full().min_h(0.0).fill(ui.nav_bg).instant_changes()
}

/// The extra keys belong to touch devices. A hardware keyboard has them already, unless the soft
/// keyboard is up all the same.
fn key_bar_shown(s: &State, cx: &Cx<State>, ui: &Ui) -> bool {
    ui.touch && (!cx.has_hardware_keyboard() || (s.soft_keyboard && s.soft_keyboard_seen))
}

/// Header, search, canvas and Zellij bar: what both layouts share.
fn main_column(s: &State, sess: &TerminalSession, cx: &Cx<State>, ui: &Ui) -> Vec<El> {
    let mut parts = Vec::new();
    if !ui.tight {
        parts.push(header(s, sess, ui));
    }
    if sess.search_open {
        parts.push(search_bar(s, sess, ui));
    }
    parts.push(terminal_area(s, sess, cx, ui));
    let connected = sess.status == ConnectionStatus::Connected;
    let attached = sess.zellij.active_session.is_some();
    // The offer to attach gives its place to the output while the user types or uses the tools.
    let typing = s.soft_keyboard && s.soft_keyboard_seen;
    let offered = sess.zellij.detected && !typing && sess.addon == KeyboardAddonTab::None;
    if s.vault.settings.zellij_bar_enabled && !ui.tight && connected && (attached || offered) {
        parts.push(zellij_bar(sess, ui));
    }
    parts
}

/// The canvas with the connection notice and the floating joystick on top. The area reports its
/// size so the joystick can stay inside it.
fn terminal_area(s: &State, sess: &TerminalSession, cx: &Cx<State>, ui: &Ui) -> El {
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
    // The open panel of a phone has the arrows too and leaves little room.
    if ui.touch
        && (ui.wide || sess.addon == KeyboardAddonTab::None)
        && sess.status == ConnectionStatus::Connected
        && let Some(stick) = crate::views::joystick::overlay(s, sess, &palette(AppearanceMode::Dark, true))
    {
        area = area.child(stick);
    }
    area.children(connection_notice(sess, ui))
}
