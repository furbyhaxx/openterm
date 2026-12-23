//! The Zellij bar under the terminal: the session, the mode, one chip per tab and the quick
//! actions. The panel with everything else is in `zellij_panel`.

use hobel::{col, row, text, El, Icon};
use hobel_icons as icons;
use openterm_zellij::{ZellijAction, ZellijInputMode, ZellijTab};
use uuid::Uuid;

use crate::state::{State, TerminalSession};
use crate::theme::Ui;
use crate::views::terminal_header::{bar_h, tool_button};
use crate::views::ui::{badge, border_top, icon_el, mono, chosen, pressable, pressable_on, ts, BadgeTone};

pub fn press_action(sid: Uuid, action: ZellijAction) -> impl Fn(&mut State) + 'static {
    move |st: &mut State| st.zellij_run(sid, action.clone())
}

/// A chip of glyph and word for one Zellij action, as tall as the bar. `on` marks a state that
/// is switched on, `danger` an action that closes something.
pub fn action_chip(
    key: impl Into<String>,
    glyph: &'static Icon,
    label: &'static str,
    on: bool,
    danger: bool,
    ui: &Ui,
) -> El {
    let ink = if on {
        ui.accent
    } else if danger {
        ui.danger
    } else {
        ui.text
    };
    pressable_on(
            if on { ui.accent_soft } else { ui.surface_elevated },
        row()
            .key(key)
            .shrink()
            .h(bar_h(ui))
            .px(12.0)
            .gap(6.0)
            .radius(10.0)
            .items_center()
            .justify_center()
            .label(label),
        ui,
    )
    .child(icon_el(glyph, 16.0, ink))
    .child(text(label).font(ts(13.0, 600.0)).color(ink).nowrap())
}

fn session_chip(sess: &TerminalSession, ui: &Ui) -> El {
    let sid = sess.id;
    let z = &sess.zellij;
    let (label, ink) = match (&z.active_session, &z.pending_session) {
        (Some(name), _) => (name.clone(), ui.accent),
        (None, Some(name)) => (format!("{name}…"), ui.warning),
        (None, None) => ("Attach".to_owned(), ui.text_muted),
    };
    pressable_on(
            ui.surface_elevated,
        row()
            .key("zj-session-chip")
            .shrink()
            .h(bar_h(ui))
            .max_w(168.0)
            .px(10.0)
            .gap(6.0)
            .radius(10.0)
            .items_center()
            .label("Zellij sessions"),
        ui,
    )
    .on_press(move |st: &mut State| st.open_zellij_picker(sid))
    .child(icon_el(&icons::LAYOUT_GRID, 16.0, ink))
    .child(text(label).font(mono(13.0, 600.0)).color(ink).truncate())
}

/// "Normal", "Locked", "Rename tab": how the mode reads aloud.
pub fn mode_word(mode: ZellijInputMode) -> String {
    let upper = mode.label();
    let mut chars = upper.chars();
    let first = chars.next().map(|c| c.to_string()).unwrap_or_default();
    format!("{first}{}", chars.as_str().to_lowercase())
}

fn mode_badge(sess: &TerminalSession, ui: &Ui) -> El {
    let mode = sess.zellij.mode;
    let (glyph, tone) = match mode {
        ZellijInputMode::Normal => (None, BadgeTone::Neutral),
        ZellijInputMode::Locked => (Some(&icons::LOCK), BadgeTone::Warning),
        _ => (None, BadgeTone::Accent),
    };
    let word = mode_word(mode);
    badge(glyph, word.clone(), tone, ui)
        .key("zj-mode-pill")
        .label(format!("Zellij mode {word}"))
}

fn tab_chip(sid: Uuid, tab: &ZellijTab, ui: &Ui) -> El {
    let tab_id = tab.tab_id;
    let active = tab.active;
    let mut chip = row()
        .key(format!("zj-tab/{tab_id}"))
        .shrink()
        .h(bar_h(ui))
        .min_w(bar_h(ui))
        .px(12.0)
        .radius(10.0)
        .items_center()
        .justify_center()
        .label(format!("Tab {}", tab.name))
        .checked(active);
    chip = pressable(chip, ui);
    if active {
        chip = chosen(chip, ui);
    }
    chip
        .on_press(move |st: &mut State| st.zellij_run(sid, ZellijAction::GoToTabById(tab_id)))
        .on_secondary_press(move |st: &mut State, _, _| st.open_zellij_tab_menu(sid, tab_id))
        .child(
            text(tab.name.clone())
                .font(ts(13.0, if active { 700.0 } else { 500.0 }))
                .color(if active { ui.accent } else { ui.text_muted })
                .nowrap(),
        )
}

/// The Zellij bar above the keys: session chip, mode, tabs and quick actions.
pub fn zellij_bar(sess: &TerminalSession, ui: &Ui) -> El {
    let sid = sess.id;
    let z = &sess.zellij;
    let attached = z.active_session.is_some();
    let collapsed = sess.zellij_link.actions_collapsed;
    let line_h = bar_h(ui) + 8.0;

    let mut top = row()
        .key("zellij-bar-top")
        .w_full()
        .h(line_h)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .child(session_chip(sess, ui));
    if attached {
        top = top.child(mode_badge(sess, ui));
        let mut tabs = row().key("zj-tabs").grow(1.0).min_w(0.0).gap(4.0).scroll_x().items_center();
        if z.events_connected {
            for tab in &z.tabs {
                tabs = tabs.child(tab_chip(sid, tab, ui));
            }
        } else {
            tabs = tabs.child(text("Connecting…").font(ts(13.0, 500.0)).color(ui.text_muted));
        }
        top = top
            .child(tabs)
            .child(
                tool_button("zj-new-tab", &icons::PLUS, "New tab", false, ui)
                    .on_press(press_action(sid, ZellijAction::NewTab { name: None })),
            )
            .child(
                tool_button(
                    "zj-actions-toggle",
                    if collapsed { &icons::MORE_VERTICAL } else { &icons::CHEVRON_DOWN },
                    if collapsed { "Show pane actions" } else { "Hide pane actions" },
                    !collapsed,
                    ui,
                )
                .on_press(move |st: &mut State| {
                    if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                        t.zellij_link.actions_collapsed = !t.zellij_link.actions_collapsed;
                    }
                }),
            );
    } else {
        top = top.child(
            col().grow(1.0).min_w(0.0).child(
                text("Not attached to a Zellij session")
                    .font(ts(13.0, 500.0))
                    .color(ui.text_muted)
                    .truncate(),
            ),
        );
    }

    let mut bar = border_top(col().key("zellij-bar").w_full().shrink().fill(ui.nav_bg), 1.0, ui.border_subtle)
        .child(top);

    if attached && !collapsed && z.events_connected {
        let tab = z.active_tab();
        let floating = tab.is_some_and(|t| t.floating_visible);
        let zoomed = tab.is_some_and(|t| t.fullscreen);
        let act = |key: &'static str, glyph, label, on, danger, action| {
            action_chip(key, glyph, label, on, danger, ui).on_press(press_action(sid, action))
        };
        bar = bar.child(
            row()
                .key("zellij-bar-actions")
                .w_full()
                .h(line_h)
                .px(6.0)
                .gap(6.0)
                .items_center()
                .scroll_x()
                .child(act("zj-split-r", &icons::PANEL_RIGHT, "Split right", false, false, ZellijAction::NewPaneRight))
                .child(act("zj-split-d", &icons::PANEL_BOTTOM, "Split down", false, false, ZellijAction::NewPaneDown))
                .child(act("zj-float-new", &icons::SQUARE, "New float", false, false, ZellijAction::NewFloatingPane))
                .child(act("zj-float", &icons::EYE, "Floats", floating, false, ZellijAction::ToggleFloatingPanes))
                .child(act(
                    "zj-zoom",
                    if zoomed { &icons::MINIMIZE_2 } else { &icons::MAXIMIZE_2 },
                    "Zoom",
                    zoomed,
                    false,
                    ZellijAction::ToggleFullscreen,
                ))
                .child(act("zj-next-pane", &icons::CHEVRONS_RIGHT, "Next pane", false, false, ZellijAction::FocusNextPane))
                .child(act("zj-close-pane", &icons::X, "Close pane", false, true, ZellijAction::ClosePane)),
        );
    }
    bar
}

#[cfg(test)]
#[path = "zellij_ui_tests.rs"]
mod tests;
