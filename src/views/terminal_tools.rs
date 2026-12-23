//! The tools panel of a terminal: all keys, snippets, command history, terminal themes and
//! Zellij. A sheet above the key bar on phones, a side panel on wide windows.

use hobel::{col, el, row, text, El, Icon};
use hobel_icons as icons;
use openterm_core::{Snippet, BUILTIN_THEMES};
use uuid::Uuid;

use crate::state::{KeyboardAddonTab, State, TerminalSession, VaultSection};
use crate::theme::{hex, Ui};
use crate::views::key_bar::key_grid_panel;
use crate::views::ui::{button, empty_state, group, icon_el, list_row, mono, pressable, ts, vscroll, Tone};

const PANEL_H: f32 = 292.0;
const SIDEBAR_W: f32 = 292.0;
const TAB_H: f32 = 52.0;
const COMMAND_ROW_H: f32 = 48.0;

fn tab(key: &'static str, glyph: &'static Icon, label: &'static str, active: bool, ui: &Ui) -> El {
    let ink = if active { ui.accent } else { ui.text_muted };
    let mut t = pressable(
        col()
            .key(key)
            .grow(1.0)
            .min_w(0.0)
            .h(TAB_H - 8.0)
            .radius(10.0)
            .center()
            .gap(2.0)
            .label(label)
            .checked(active),
        ui,
    );
    if active {
        t = t.fill(ui.accent_soft).hover_fill(ui.accent_soft.mix(ui.text, 0.05));
    }
    t.child(icon_el(glyph, 18.0, ink))
        .child(text(label).font(ts(11.0, 600.0)).color(ink))
}

fn tab_bar(sess: &TerminalSession, ui: &Ui) -> El {
    let sid = sess.id;
    let tabs: [(KeyboardAddonTab, &str, &'static Icon, &'static str); 5] = [
        (KeyboardAddonTab::Keys, "addon-tab/Keys", &icons::KEYBOARD, "Keys"),
        (KeyboardAddonTab::Snippets, "addon-tab/Snippets", &icons::CODE, "Snippets"),
        (KeyboardAddonTab::History, "addon-tab/History", &icons::HISTORY, "History"),
        (KeyboardAddonTab::Theme, "addon-tab/Themes", &icons::PALETTE, "Themes"),
        (KeyboardAddonTab::Zellij, "addon-tab/Zellij", &icons::LAYOUT_GRID, "Zellij"),
    ];
    let mut bar = row().key("addon-tabs").w_full().h(TAB_H).shrink().px(6.0).gap(4.0).items_center();
    for (which, key, glyph, label) in tabs {
        bar = bar.child(
            tab(key, glyph, label, sess.addon == which, ui).on_press(move |st: &mut State| {
                if let Some(t) = st.sessions.iter_mut().find(|x| x.id == sid) {
                    t.addon = which;
                }
            }),
        );
    }
    bar
}

fn first_line(script: &str) -> &str {
    script.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
}

fn snippets(s: &State, sid: Uuid, ui: &Ui) -> El {
    if s.vault.snippets.is_empty() {
        return empty_state(
            "addon-snippets-empty",
            &icons::CODE,
            "No snippets yet",
            "Save a command you run often, then run it here with one tap.",
            vec![button("addon-add-snippet", "Add a snippet", Tone::Primary, ui)
                .on_press(|st: &mut State| st.go_to_section(VaultSection::Snippets))],
            ui,
        );
    }
    let rows = s.vault.snippets.iter().map(|snip: &Snippet| {
        let id = snip.id;
        list_row(format!("addon-snip/{id}"), snip.label.clone(), ui)
            .mono_detail(first_line(&snip.script))
            .build()
            .on_press(move |st: &mut State| st.run_snippet_in_session(sid, id))
    });
    group(rows, ui)
}

fn history(s: &State, sid: Uuid, ui: &Ui) -> El {
    let commands: Vec<&String> = s.vault.shell_history.iter().take(30).collect();
    if commands.is_empty() {
        return empty_state(
            "addon-history-empty",
            &icons::HISTORY,
            "No commands yet",
            "Commands you run from snippets and here are kept for next time.",
            Vec::new(),
            ui,
        );
    }
    let rows = commands.into_iter().enumerate().map(|(i, cmd)| {
        let run = cmd.clone();
        pressable(
            row()
                .key(format!("addon-hist/{i}"))
                .w_full()
                .min_h(COMMAND_ROW_H)
                .px(14.0)
                .py(8.0)
                .items_center()
                .label(cmd.clone()),
            ui,
        )
        .on_press(move |st: &mut State| st.run_command_in_session(sid, &run))
        .child(text(cmd.clone()).font(mono(13.0, 400.0)).color(ui.text).truncate())
    });
    group(rows, ui)
}

fn themes(s: &State, sess: &TerminalSession, ui: &Ui) -> El {
    let sid = sess.id;
    let current = sess.theme_id.as_deref().unwrap_or(&s.vault.settings.terminal_theme_id);
    let mut list = col().w_full().gap(8.0);
    for t in BUILTIN_THEMES {
        let tid = t.id;
        let selected = current == tid;
        let mut dots = row().gap(4.0).items_center();
        for idx in [1, 2, 3, 4] {
            dots = dots.child(el().w(10.0).h(10.0).radius(5.0).fill(hex(t.ansi[idx])));
        }
        list = list.child(
            row()
                .key(format!("addon-theme/{tid}"))
                .w_full()
                .min_h(48.0)
                .px(14.0)
                .gap(10.0)
                .radius(12.0)
                .items_center()
                .fill(hex(t.background))
                .border(if selected { 2.0 } else { 1.0 }, if selected { ui.accent } else { ui.border })
                .cursor(hobel::Cursor::Pointer)
                .press_scale(0.99)
                .label(t.name)
                .checked(selected)
                .on_press(move |st: &mut State| {
                    if let Some(target) = st.sessions.iter_mut().find(|x| x.id == sid) {
                        target.theme_id = Some(tid.to_owned());
                    }
                })
                .child(text(t.name).font(ts(14.0, 600.0)).color(hex(t.foreground)).grow(1.0).truncate())
                .child(dots)
                .children(selected.then(|| icon_el(&icons::CHECK, 18.0, hex(t.foreground)))),
        );
    }
    list
}

/// The panel for `sess`. `sidebar` puts it at the right of a wide window instead of above the
/// key bar.
pub fn tools_panel(s: &State, sess: &TerminalSession, ui: &Ui, sidebar: bool) -> El {
    let sid = sess.id;
    let body = match sess.addon {
        KeyboardAddonTab::Keys => key_grid_panel(s, sess, ui),
        KeyboardAddonTab::Snippets => snippets(s, sid, ui),
        KeyboardAddonTab::History => history(s, sid, ui),
        KeyboardAddonTab::Theme => themes(s, sess, ui),
        KeyboardAddonTab::Zellij => crate::views::zellij_panel::zellij_panel(sess, ui),
        KeyboardAddonTab::None => el(),
    };
    let scroll = vscroll(col().w_full().grow(1.0).min_h(0.0)).padding(10.0).child(body);
    let panel = col().key("keyboard-addon-panel").fill(ui.surface).child(tab_bar(sess, ui)).child(scroll);
    if sidebar {
        panel.w(SIDEBAR_W).h_full().min_h(0.0).shrink().border_sides([0.0, 0.0, 0.0, 1.0], ui.border_subtle)
    } else {
        panel.w_full().h(PANEL_H).shrink().border_sides([1.0, 0.0, 0.0, 0.0], ui.border_subtle)
    }
}
