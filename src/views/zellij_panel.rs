//! The Zellij tab of the tools panel: the attached session, its tabs and panes, and every action
//! the bar has no room for.

use hobel::{col, row, text, El};
use hobel_icons as icons;
use openterm_zellij::{ZellijAction, ZellijPane, ZellijTab};
use uuid::Uuid;

use crate::state::{State, TerminalSession};
use crate::theme::Ui;
use crate::views::ui::{badge, icon_el, mono, chosen, pressable, pressable_on, section_label, ts, BadgeTone};
use crate::views::zellij_ui::{action_chip, mode_word, press_action};

const ROW_H: f32 = 48.0;

fn pane_row(sid: Uuid, pane: &ZellijPane, ui: &Ui) -> El {
    let id = pane.id.clone();
    let mut badges = row().gap(6.0).items_center().shrink();
    for (on, label, tone) in [
        (pane.floating, "Float", BadgeTone::Warning),
        (pane.fullscreen, "Zoom", BadgeTone::Accent),
        (pane.exited, "Exited", BadgeTone::Danger),
    ] {
        if on {
            badges = badges.child(badge(None, label, tone, ui));
        }
    }
    let mut r = row()
        .key(format!("zj-pane/{id}"))
        .w_full()
        .min_h(ROW_H)
        .px(12.0)
        .gap(8.0)
        .radius(10.0)
        .items_center()
        .label(format!("Focus pane {}", pane.display_title()));
    r = pressable(r, ui);
    if pane.focused {
        r = chosen(r, ui);
    }
    r
        .on_press(move |st: &mut State| st.zellij_focus_pane(sid, &id))
        .child(icon_el(&icons::TERMINAL, 16.0, if pane.focused { ui.accent } else { ui.text_muted }))
        .child(
            text(pane.display_title())
                .font(ts(13.5, if pane.focused { 700.0 } else { 500.0 }))
                .color(if pane.focused { ui.accent } else { ui.text })
                .grow(1.0)
                .truncate(),
        )
        .child(badges)
}

fn tab_row(sid: Uuid, tab: &ZellijTab, ui: &Ui) -> El {
    let tab_id = tab.tab_id;
    let panes = if tab.pane_count == 1 { "1 pane".to_owned() } else { format!("{} panes", tab.pane_count) };
    let mut r = row()
        .key(format!("zj-tab-row/{tab_id}"))
        .w_full()
        .min_h(ROW_H)
        .px(12.0)
        .gap(8.0)
        .radius(10.0)
        .items_center()
        .label(format!("Go to tab {}", tab.name));
    r = pressable(r, ui);
    if tab.active {
        r = chosen(r, ui);
    }
    r
        .on_press(move |st: &mut State| st.zellij_run(sid, ZellijAction::GoToTabById(tab_id)))
        .on_secondary_press(move |st: &mut State, _, _| st.open_zellij_tab_menu(sid, tab_id))
        .child(
            text(tab.name.clone())
                .font(ts(13.5, if tab.active { 700.0 } else { 500.0 }))
                .color(if tab.active { ui.accent } else { ui.text })
                .grow(1.0)
                .truncate(),
        )
        .child(text(panes).font(ts(12.0, 500.0)).color(ui.text_muted).nowrap())
}

fn chip_grid(chips: Vec<El>) -> El {
    let mut grid = col().w_full().gap(6.0);
    let mut it = chips.into_iter();
    while let Some(first) = it.next() {
        let mut line = row().w_full().gap(6.0).child(first.grow(1.0));
        if let Some(second) = it.next() {
            line = line.child(second.grow(1.0));
        }
        grid = grid.child(line);
    }
    grid
}

fn resize_row(sid: Uuid, grow: bool, ui: &Ui) -> El {
    let mut line = row().w_full().gap(6.0);
    for (glyph, label, direction) in [
        (&icons::ARROW_LEFT, "Left", "left"),
        (&icons::ARROW_UP, "Up", "up"),
        (&icons::ARROW_DOWN, "Down", "down"),
        (&icons::ARROW_RIGHT, "Right", "right"),
    ] {
        let chip = pressable_on(
            ui.surface_elevated,
            row()
                .key(format!("zjp-resize-{grow}-{direction}"))
                .grow(1.0)
                .h(44.0)
                .radius(10.0)
                .center()
                .label(format!("{} pane {label}", if grow { "Grow" } else { "Shrink" })),
            ui,
        )
        .on_press(press_action(sid, ZellijAction::Resize { grow, direction }))
        .child(icon_el(glyph, 18.0, ui.text));
        line = line.child(chip);
    }
    line
}

fn state_header(sess: &TerminalSession, ui: &Ui) -> El {
    let z = &sess.zellij;
    match &z.active_session {
        Some(name) => {
            let tabs = z.tabs.len();
            let panes = z.panes.iter().filter(|p| p.is_user_pane()).count();
            let mut facts = Vec::new();
            if let Some(version) = &z.version {
                facts.push(version.clone());
            }
            facts.push(if tabs == 1 { "1 tab".to_owned() } else { format!("{tabs} tabs") });
            facts.push(if panes == 1 { "1 pane".to_owned() } else { format!("{panes} panes") });
            facts.push(format!("{} mode", mode_word(z.mode)));
            col()
                .w_full()
                .gap(2.0)
                .child(text(name.clone()).font(mono(15.0, 700.0)).color(ui.accent).truncate())
                .child(text(facts.join(" · ")).font(ts(12.0, 500.0)).color(ui.text_muted).truncate())
        }
        None => col()
            .w_full()
            .gap(2.0)
            .child(text("Not attached").font(ts(15.0, 700.0)).color(ui.text))
            .child(
                text(z.pending_session.as_ref().map_or(
                    "Attach to a session to control its tabs and panes.".to_owned(),
                    |n| format!("Attaching to {n}…"),
                ))
                .font(ts(12.5, 500.0))
                .color(ui.text_muted)
                .wrap(),
            ),
    }
}

/// The panel behind the Zellij tab of the tools: state, tabs, panes and actions.
pub fn zellij_panel(sess: &TerminalSession, ui: &Ui) -> El {
    let sid = sess.id;
    let z = &sess.zellij;
    let mut panel = col().key("zellij-panel").w_full().gap(10.0).child(state_header(sess, ui));

    let mut top = vec![action_chip("zj-open-picker", &icons::LAYOUT_GRID, "Sessions", false, false, ui)
        .on_press(move |st: &mut State| st.open_zellij_picker(sid))];
    if z.active_session.is_some() {
        top.push(
            action_chip("zj-detach", &icons::LOG_OUT, "Detach", false, false, ui)
                .on_press(move |st: &mut State| st.zellij_detach(sid)),
        );
        top.push(
            action_chip("zj-refresh", &icons::REFRESH_CW, "Refresh", false, false, ui)
                .on_press(move |st: &mut State| st.zellij_refresh(sid)),
        );
    }
    panel = panel.child(row().w_full().gap(6.0).children(top.into_iter().map(|chip| chip.grow(1.0))));

    if z.active_session.is_none() || !z.events_connected {
        return panel;
    }

    if let Some(tab) = z.active_tab() {
        panel = panel.child(section_label(format!("Panes in {}", tab.name), ui));
        let mut panes = col().w_full().gap(4.0);
        for pane in z.panes_in_tab(tab.tab_id) {
            panes = panes.child(pane_row(sid, pane, ui));
        }
        panel = panel.child(panes);
    }

    panel = panel.child(section_label("Tabs", ui));
    let mut tabs = col().w_full().gap(4.0);
    for tab in &z.tabs {
        tabs = tabs.child(tab_row(sid, tab, ui));
    }
    panel = panel.child(tabs);

    let act = |key: &'static str, glyph, label, action: ZellijAction| {
        action_chip(key, glyph, label, false, false, ui).on_press(press_action(sid, action))
    };
    panel
        .child(section_label("Actions", ui))
        .child(chip_grid(vec![
            act("zjp-new-tab", &icons::PLUS, "New tab", ZellijAction::NewTab { name: None }),
            act("zjp-split-r", &icons::PANEL_RIGHT, "Split right", ZellijAction::NewPaneRight),
            act("zjp-split-d", &icons::PANEL_BOTTOM, "Split down", ZellijAction::NewPaneDown),
            act("zjp-float-new", &icons::SQUARE, "New float", ZellijAction::NewFloatingPane),
            act("zjp-float", &icons::EYE, "Show floats", ZellijAction::ToggleFloatingPanes),
            act("zjp-embed", &icons::MINIMIZE_2, "Float or embed", ZellijAction::ToggleEmbedOrFloating),
            act("zjp-zoom", &icons::MAXIMIZE_2, "Zoom pane", ZellijAction::ToggleFullscreen),
            act("zjp-sync", &icons::REPEAT, "Sync input", ZellijAction::ToggleSyncTab),
            act("zjp-next", &icons::CHEVRONS_RIGHT, "Next pane", ZellijAction::FocusNextPane),
            act("zjp-prev", &icons::CHEVRONS_LEFT, "Previous pane", ZellijAction::FocusPrevPane),
            action_chip("zjp-close", &icons::X, "Close pane", false, true, ui)
                .on_press(press_action(sid, ZellijAction::ClosePane)),
            action_chip("zjp-close-tab", &icons::X, "Close tab", false, true, ui)
                .on_press(press_action(sid, ZellijAction::CloseTab)),
        ]))
        .child(section_label("Grow pane", ui))
        .child(resize_row(sid, true, ui))
        .child(section_label("Shrink pane", ui))
        .child(resize_row(sid, false, ui))
        .child(section_label("Scroll", ui))
        .child(chip_grid(vec![
            act("zjp-page-up", &icons::ARROW_UP, "Page up", ZellijAction::PageScrollUp),
            act("zjp-page-down", &icons::ARROW_DOWN, "Page down", ZellijAction::PageScrollDown),
            act("zjp-scroll-up", &icons::CHEVRON_UP, "Line up", ZellijAction::ScrollUp),
            act("zjp-scroll-down", &icons::CHEVRON_DOWN, "Line down", ZellijAction::ScrollDown),
        ]))
}
