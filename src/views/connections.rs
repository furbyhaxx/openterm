//! The Connections tab: everything that is open, and a quick way to open more.

use hobel::{col, row, text, El};
use hobel_icons as icons;

use crate::state::library_ui::ForwardState;
use crate::state::host_actions::uptime;
use crate::state::sftp_state::Load;
use crate::state::{ActiveForward, ConnectionStatus, MainTab, SftpTab, State, TerminalSession, VaultSection};
use crate::theme::Ui;
use crate::views::ui::{
    badge, button, empty_state, group, icon_button, icon_tile, list_row, screen_header, section_label, ts,
    vscroll, BadgeTone, Tone, GUTTER,
};
use crate::views::vault::host_row::{host_row, quick_row, status_color, status_label};
use crate::views::vault::search::search_field;

/// Hosts offered for a one-tap connect.
const RECENT_HOSTS: usize = 5;

pub fn connections_screen(s: &State, ui: &Ui) -> El {
    let detail = match s.open_connections() {
        0 => None,
        n => Some(format!("{n} open")),
    };
    let mut actions = Vec::new();
    if cfg!(target_os = "linux") {
        actions.push(
            icon_button("conn-local-shell", &icons::TERMINAL, "Local shell", ui)
                .on_press_tx(|s: &mut State, tx| s.open_local_shell(tx)),
        );
    }
    col()
        .key("connections-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(screen_header("Connections", detail, actions, ui))
        .child(
            vscroll(col().key("connections-scroll").w_full().grow(1.0).min_h(0.0)).child(
                col()
                    .w_full()
                    .px(GUTTER)
                    .pt(8.0)
                    .pb(32.0)
                    .gap(16.0)
                    .child(search_field(s, "conn-search", ui))
                    .children(content(s, ui)),
            ),
        )
}

fn content(s: &State, ui: &Ui) -> Vec<El> {
    let list = s.host_list();
    let searching = !s.hosts_ui.query.text.trim().is_empty();
    let mut out = Vec::new();
    if searching {
        if let Some(quick) = &list.quick {
            out.push(group([quick_row(quick, ui)], ui));
        }
        let hosts: Vec<El> = list
            .sections
            .iter()
            .flat_map(|sec| sec.hosts.iter().map(|h| host_row(s, h, ui)))
            .collect();
        if !hosts.is_empty() {
            out.push(group(hosts, ui));
        } else if list.quick.is_none() {
            out.push(empty_state(
                "conn-no-match",
                &icons::SEARCH,
                "No hosts match",
                "Type user@host to connect to a server that is not saved.",
                Vec::new(),
                ui,
            ));
        }
        return out;
    }

    let rows = open_rows(s, ui);
    if rows.is_empty() {
        out.push(empty_state(
            "conn-empty",
            &icons::TERMINAL,
            "Nothing open",
            "Connect to a host and its terminal shows up here.",
            vec![button("conn-go-hosts", "Go to hosts", Tone::Primary, ui)
                .on_press(|s: &mut State| s.go_to_section(VaultSection::Hosts))],
            ui,
        ));
    } else {
        out.push(
            col()
                .w_full()
                .gap(8.0)
                .child(section_label("Open", ui))
                .child(group(rows, ui)),
        );
    }
    let recent = s.recent_hosts(RECENT_HOSTS);
    if !recent.is_empty() {
        out.push(
            col()
                .w_full()
                .gap(8.0)
                .child(section_label("Recent hosts", ui))
                .child(group(recent.iter().map(|h| host_row(s, h, ui)), ui)),
        );
    }
    out
}

/// Terminals, file tabs and port forwards in one list.
fn open_rows(s: &State, ui: &Ui) -> Vec<El> {
    let mut rows: Vec<El> = s.sessions.iter().map(|sess| session_row(sess, ui)).collect();
    rows.extend(s.sftp_tabs.iter().map(|tab| files_row(s, tab, ui)));
    rows.extend(s.active_forwards.iter().map(|f| forward_row(s, f, ui)));
    rows
}

/// Glyph and word, then how long it has been open, or what went wrong on lines of its own.
fn status_line(status: ConnectionStatus, note: String, ui: &Ui) -> El {
    let failed = status == ConnectionStatus::Error;
    let label = status_label(status, ui);
    if note.is_empty() {
        return label;
    }
    let note = text(note)
        .font(ts(12.5, 400.0))
        .color(if failed { status_color(status, ui) } else { ui.text_muted })
        .wrap()
        .min_w(0.0);
    if failed {
        col().w_full().gap(3.0).child(label).child(note.w_full())
    } else {
        row().w_full().gap(8.0).items_start().child(label).child(note.grow(1.0))
    }
}

fn session_row(sess: &TerminalSession, ui: &Ui) -> El {
    let id = sess.id;
    let note = match sess.status {
        ConnectionStatus::Connected => format!("open for {}", uptime(sess.started_at)),
        _ => sess.status_text.clone(),
    };
    let mut r = list_row(format!("conn-ssh/{id}"), sess.title.clone(), ui)
        .leading(icon_tile(&icons::TERMINAL, ui.accent, ui))
        .detail_el(
            col()
                .w_full()
                .gap(3.0)
                .child(
                    text(sess.address.clone())
                        .font(crate::views::ui::mono(12.5, 400.0))
                        .color(ui.text_muted)
                        .truncate(),
                )
                .child(status_line(sess.status, note, ui)),
        );
    if let Some(name) = &sess.zellij.active_session {
        r = r.badge(badge(Some(&icons::LAYOUT_GRID), name.clone(), BadgeTone::Neutral, ui));
    }
    if matches!(sess.status, ConnectionStatus::Closed | ConnectionStatus::Error) {
        r = r.trailing(
            icon_button(format!("conn-reconnect/{id}"), &icons::REFRESH_CW, "Reconnect", ui)
                .on_press_tx(move |s: &mut State, tx| {
                    s.reconnect_session(id, tx);
                    s.show_session(id);
                }),
        );
    }
    r.trailing(
        icon_button(format!("conn-close/{id}"), &icons::X, format!("Close {}", sess.title), ui)
            .on_press(move |s: &mut State| s.ask_close_session(id)),
    )
    .build()
    .on_press(move |s: &mut State| s.show_session(id))
}

fn files_row(s: &State, tab: &SftpTab, ui: &Ui) -> El {
    let id = tab.id;
    let (status, note) = match &tab.load {
        Load::Failed(failure) => (ConnectionStatus::Error, failure.words.clone()),
        Load::Loading => (ConnectionStatus::Connecting, "opening the folder".to_owned()),
        Load::Ready => (ConnectionStatus::Connected, "browsing files".to_owned()),
    };
    let at = s.sftp_tabs.iter().position(|t| t.id == id).unwrap_or(0);
    let mut r = list_row(format!("conn-sftp/{id}"), format!("{} files", tab.title), ui)
        .leading(icon_tile(&icons::FOLDER, ui.accent, ui))
        .detail_el(
            col()
                .w_full()
                .gap(3.0)
                .child(
                    text(tab.current_path.clone())
                        .font(crate::views::ui::mono(12.5, 400.0))
                        .color(ui.text_muted)
                        .truncate(),
                )
                .child(status_line(status, note, ui)),
        );
    if status == ConnectionStatus::Error {
        r = r.trailing(
            icon_button(format!("conn-reconnect/{id}"), &icons::REFRESH_CW, "Reconnect", ui)
                .on_press(move |s: &mut State| s.reopen_files_tab(id)),
        );
    }
    r.trailing(
        icon_button(format!("conn-close/{id}"), &icons::X, format!("Close files of {}", tab.title), ui)
            .on_press(move |s: &mut State| s.ask_close_files_tab(id)),
    )
    .build()
    .on_press(move |s: &mut State| {
        s.go_to_tab(MainTab::Sftp);
        s.sftp_activate(at);
    })
}

fn forward_row(s: &State, f: &ActiveForward, ui: &Ui) -> El {
    let rid = f.rule.id;
    let (status, note) = match s.forward_state(rid) {
        ForwardState::Running => (ConnectionStatus::Connected, String::new()),
        ForwardState::Starting => (ConnectionStatus::Connecting, String::new()),
        ForwardState::Stopped => (ConnectionStatus::Closed, String::new()),
        ForwardState::Failed(why) => (ConnectionStatus::Error, why),
    };
    let mut r = list_row(format!("conn-fwd/{rid}"), f.rule.label.clone(), ui)
        .leading(icon_tile(&icons::ARROW_UP_DOWN, ui.accent, ui))
        .detail_el(
            col()
                .w_full()
                .gap(3.0)
                .child(
                    text(f.rule.summary())
                        .font(crate::views::ui::mono(12.5, 400.0))
                        .color(ui.text_muted)
                        .truncate(),
                )
                .child(status_line(status, note, ui)),
        );
    if f.active {
        r = r.trailing(
            button(format!("conn-fwd-stop/{rid}"), "Stop", Tone::Quiet, ui)
                .on_press(move |s: &mut State| s.stop_port_forward(rid)),
        );
    }
    r.build_static()
}
