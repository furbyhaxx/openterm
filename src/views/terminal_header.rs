//! The bars around a terminal: its header (host and state), the search bar, and the notice that
//! says why a session is not connected and what to do about it.

use hobel::{col, el, row, text, Color, El, Tx};
use hobel_icons as icons;
use openterm_term::terminal::SearchStatus;

use crate::state::{ConnectionStatus, KeyboardAddonTab, State, TerminalSession};
use crate::theme::Ui;
use crate::views::shell::status_mark;
use crate::views::ui::{
    border_bottom, button, enabled, icon_el, pressable, single_input, spinner, ts, Tone, TOUCH,
};

/// Height of the bars on a pointer device, where a finger is not the one pressing.
const POINTER_BAR_H: f32 = 38.0;
const POINTER_BUTTON: f32 = 32.0;
/// The widest the notice grows.
const NOTICE_W: f32 = 420.0;
/// Key of the search field.
pub const SEARCH_INPUT_KEY: &str = "term-search-input";

/// Height of the header and the search bar.
pub fn bar_h(ui: &Ui) -> f32 {
    if ui.touch {
        TOUCH
    } else {
        POINTER_BAR_H
    }
}

/// A square icon button of a terminal bar: a finger-sized target on touch, smaller with a
/// pointer. `on` paints it as the active one.
pub fn tool_button(key: impl Into<String>, glyph: &'static hobel::Icon, label: &'static str, on: bool, ui: &Ui) -> El {
    let side = if ui.touch { TOUCH } else { POINTER_BUTTON };
    let mut b = pressable(
        el().key(key)
            .size(side, side)
            .shrink()
            .radius(10.0)
            .center()
            .label(label)
            .help(label),
        ui,
    );
    if on {
        b = b.fill(ui.accent_soft);
    }
    b.child(icon_el(glyph, 20.0, if on { ui.accent } else { ui.text_muted }))
}

/// The colour that reads as `status`.
pub fn state_ink(status: ConnectionStatus, ui: &Ui) -> Color {
    match status {
        ConnectionStatus::Connected => ui.success,
        ConnectionStatus::Connecting => ui.warning,
        ConnectionStatus::Closed => ui.text_muted,
        ConnectionStatus::Error => ui.danger,
    }
}

fn hairline_below(bar: El, ui: &Ui) -> El {
    border_bottom(bar, 1.0, ui.border_subtle)
}

/// Host and state of the session, and what can be done with it.
pub fn header(s: &State, sess: &TerminalSession, ui: &Ui) -> El {
    let id = sess.id;
    let h = bar_h(ui);
    let ink = state_ink(sess.status, ui);
    let down = sess.status != ConnectionStatus::Connected;

    // The tab already names the host; the program's own title says what runs there.
    let program = Some(sess.term.title.trim()).filter(|t| !t.is_empty() && !down);

    let mut title = row()
        .key("term-title")
        .grow(1.0)
        .min_w(0.0)
        .h(h)
        .px(8.0)
        .gap(10.0)
        .items_center()
        .radius(10.0)
        .label(format!("{}, {}", sess.title, sess.status.word()))
        .child(status_mark(sess.status, 18.0, ui));
    if ui.wide {
        title = title
            .children(program.map(|p| text(p).font(ts(14.0, 600.0)).color(ui.text).truncate()))
            .child(text(sess.address.clone()).font(ts(13.0, 400.0)).color(ui.text_muted).truncate());
        if down {
            title = title.child(text(sess.status.word()).font(ts(13.0, 600.0)).color(ink));
        }
    } else {
        let detail = row()
            .gap(6.0)
            .items_center()
            .min_w(0.0)
            .child(text(sess.status.word()).font(ts(12.0, 600.0)).color(ink))
            .child(text("·").font(ts(12.0, 400.0)).color(ui.text_subtle))
            .child(
                text(program.unwrap_or(&sess.address).to_owned())
                    .font(ts(12.0, 400.0))
                    .color(ui.text_muted)
                    .truncate(),
            );
        title = title.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(sess.title.clone()).font(ts(15.0, 600.0)).color(ui.text).truncate())
                .child(detail),
        );
        if s.sessions.len() > 1 {
            title = pressable(title, ui)
                .on_press(|s: &mut State| s.open_session_picker())
                .child(icon_el(&icons::CHEVRONS_UP_DOWN, 16.0, ui.text_subtle));
        }
    }

    let mut bar = row()
        .key("term-header")
        .w_full()
        .h(h)
        .shrink()
        .px(4.0)
        .gap(2.0)
        .items_center()
        .fill(ui.nav_bg);
    if !ui.wide {
        bar = bar.child(
            tool_button("term-back", &icons::ARROW_LEFT, "Back to vaults", false, ui)
                .on_press(|s: &mut State| s.active_session = None),
        );
    }
    bar = bar.child(title).child(
        tool_button("term-search", &icons::SEARCH, "Search output", sess.search_open, ui)
            .on_press_tx(move |s: &mut State, tx: &mut Tx| s.toggle_terminal_search(id, tx)),
    );
    if ui.wide && sess.host_id.is_some() {
        bar = bar.child(
            tool_button("term-files", &icons::FOLDER_OPEN, "Files on this host", false, ui)
                .on_press_tx(move |s: &mut State, tx: &mut Tx| s.open_terminal_files(id, tx)),
        );
    }
    if !ui.wide {
        bar = bar.child(
            tool_button("term-tools", &icons::PANEL_BOTTOM, "Keys and tools", sess.addon != KeyboardAddonTab::None, ui)
                .on_press(move |s: &mut State| s.toggle_terminal_tools(id)),
        );
    }
    hairline_below(
        bar.child(
            tool_button("term-more", &icons::MORE_VERTICAL, "Terminal menu", false, ui)
                .on_press(move |s: &mut State| s.open_terminal_menu(id)),
        ),
        ui,
    )
}

/// "3 of 12", "No matches" or nothing before a query is typed.
fn search_count(status: SearchStatus, query: &str) -> String {
    if query.is_empty() {
        return String::new();
    }
    match status.current {
        Some(current) => format!("{} of {}{}", current + 1, status.total, if status.capped { "+" } else { "" }),
        None => "No matches".into(),
    }
}

/// The field, the count and the way through the matches of the output search.
pub fn search_bar(s: &State, sess: &TerminalSession, ui: &Ui) -> El {
    let id = sess.id;
    let h = bar_h(ui);
    let status = sess.term.search_status();
    let query = &s.edits.term_search.text;
    let count = search_count(status, query);
    let has_hits = status.total > 0;
    let input = single_input(
        SEARCH_INPUT_KEY,
        &s.edits.term_search,
        "Search the output",
        ui,
        false,
        |st| &mut st.edits.term_search,
    )
    .on_input_change(move |s: &mut State, _tx: &mut Tx| s.terminal_search_changed(id))
    .on_submit(move |s: &mut State, _tx: &mut Tx| s.terminal_search_step(id, true));
    let field = row()
        .grow(1.0)
        .min_w(0.0)
        .h(h - 6.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(10.0)
        .fill(ui.surface_elevated)
        .child(icon_el(&icons::SEARCH, 16.0, ui.text_subtle))
        .child(col().grow(1.0).min_w(0.0).child(input))
        .child(text(count).font(ts(12.0, 600.0)).color(if !query.is_empty() && !has_hits { ui.danger } else { ui.text_muted }));
    hairline_below(
        row()
            .key("term-search-bar")
            .w_full()
            .h(h)
            .shrink()
            .px(4.0)
            .gap(2.0)
            .items_center()
            .fill(ui.nav_bg)
            .on_escape(move |s: &mut State, tx: &mut Tx| s.terminal_search_close(id, tx))
            .on_mount(move |s: &mut State, tx: &mut Tx| {
                tx.focus_when_shown(SEARCH_INPUT_KEY, false);
                s.terminal_search_changed(id);
            })
            .child(field)
            .child(enabled(
                tool_button("term-search-prev", &icons::CHEVRON_UP, "Previous match", false, ui)
                    .on_press(move |s: &mut State| s.terminal_search_step(id, false)),
                has_hits,
            ))
            .child(enabled(
                tool_button("term-search-next", &icons::CHEVRON_DOWN, "Next match", false, ui)
                    .on_press(move |s: &mut State| s.terminal_search_step(id, true)),
                has_hits,
            ))
            .child(
                tool_button("term-search-close", &icons::X, "Close search", false, ui)
                    .on_press_tx(move |s: &mut State, tx: &mut Tx| s.terminal_search_close(id, tx)),
            ),
        ui,
    )
}

/// What the reason a session closed reads as.
fn closed_reason(status_text: &str) -> String {
    let inner = status_text
        .strip_prefix("Closed (")
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or(status_text);
    match inner {
        "exit 0" => "The shell ended normally.".into(),
        other => match other.strip_prefix("exit ") {
            Some(code) => format!("The shell ended with code {code}."),
            None => {
                let mut chars = other.chars();
                chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
            }
        },
    }
}

/// Whether nothing has been drawn on the screen yet, so a notice has the canvas to itself.
fn is_blank(sess: &TerminalSession) -> bool {
    let cursor = sess.term.cursor();
    sess.term.history_size() == 0 && cursor.col == 0 && cursor.row == 0
}

/// Says that the session is connecting, failed or closed, why, and what can be done; it
/// floats over the canvas, in the middle while nothing has been shown yet and at the top once
/// there is output to read. Nothing while connected.
pub fn connection_notice(sess: &TerminalSession, ui: &Ui) -> Option<El> {
    let id = sess.id;
    let reconnect = |label: &'static str| {
        button("term-reconnect", label, Tone::Primary, ui)
            .grow(1.0)
            .on_press_tx(move |s: &mut State, tx: &mut Tx| s.reconnect_session(id, tx))
    };
    let close = || {
        button("term-notice-close", "Close", Tone::Neutral, ui)
            .grow(1.0)
            .on_press(move |s: &mut State| s.close_session(id))
    };
    let (mark, title, detail, actions): (El, String, String, Vec<El>) = match sess.status {
        ConnectionStatus::Connected => return None,
        ConnectionStatus::Connecting => {
            let again = sess.reconnect_attempt > 0;
            (
                spinner(22.0, ui),
                if again { format!("Reconnecting to {}", sess.title) } else { format!("Connecting to {}", sess.title) },
                sess.status_text.clone(),
                vec![button("term-cancel", "Cancel", Tone::Neutral, ui)
                    .grow(1.0)
                    .on_press(move |s: &mut State| s.close_session(id))],
            )
        }
        ConnectionStatus::Error => (
            icon_el(&icons::ALERT_CIRCLE, 22.0, ui.danger),
            "Connection failed".into(),
            sess.status_text.clone(),
            vec![reconnect("Reconnect"), close()],
        ),
        ConnectionStatus::Closed => (
            icon_el(&icons::UNLINK, 22.0, ui.text_muted),
            "Session closed".into(),
            closed_reason(&sess.status_text),
            vec![reconnect("Reconnect"), close()],
        ),
    };
    let mut copy = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(text(title).font(ts(16.0, 700.0)).color(ui.text))
        .child(text(detail).font(ts(13.0, 400.0)).color(ui.text_muted));
    if sess.status != ConnectionStatus::Connecting {
        copy = copy.child(text("Keys you type are not sent until it is connected again.").font(ts(12.0, 400.0)).color(ui.text_subtle));
    }
    let card = col()
        .key("term-notice")
        .w_full()
        .max_w(NOTICE_W)
        .padding(16.0)
        .gap(14.0)
        .radius(16.0)
        .fill(ui.surface)
        .border(1.0, ui.border)
        .role("status")
        .label(format!("{}: {}", sess.title, sess.status.word()))
        .child(row().gap(12.0).items_start().child(mark.mt(1.0)).child(copy))
        .child(row().w_full().gap(8.0).children(actions));
    let dock = col()
        .key("term-notice-dock")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .padding(12.0)
        .items_center();
    let dock = if is_blank(sess) { dock.justify_center() } else { dock };
    Some(dock.child(card))
}
