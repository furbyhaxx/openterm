use hobel::{col, el, row, text, El};
use openterm_core::{AppearanceMode, BUILTIN_THEMES};

use crate::state::State;
use crate::theme::{hex, Palette};
use crate::updater::{UpdateStatus, CURRENT_VERSION, DEFAULT_GITHUB_REPO};
use crate::views::ui::{ts, vscroll};

/// Termius 8.1.0 Settings with 3-column miniature terminal theme preview grid!
pub fn settings_screen(s: &State, p: &Palette) -> El {
    if s.edits.kb_editor.open {
        return super::keyboard_settings::keyboard_page(s, p);
    }
    let mut list = vscroll(col().key("settings-screen").w_full().h_full().min_h(0.0))
        .padding(16.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .justify_center()
                .child(text("Settings").font(ts(18.0, 700.0)).color(p.text)),
        );

    list = list.child(super::sync::sync_section(s, p));

    // Appearance mode + font stepper + 3-column visual theme cards (matching 38-font-colours.png)
    let mut theme_grid = col().w_full().gap(10.0);
    for chunk in BUILTIN_THEMES.chunks(3) {
        let mut r = row().w_full().gap(8.0);
        for t in chunk {
            let tid = t.id;
            let active = s.vault.settings.terminal_theme_id == tid;
            r = r.child(
                col()
                    .key(format!("set-theme/{tid}"))
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(4.0)
                    .items_center()
                    .on_press(move |st: &mut State| {
                        st.vault.settings.terminal_theme_id = tid.to_owned();
                        st.persist_vault();
                    })
                    .child(
                        col()
                            .w_full()
                            .h(58.0)
                            .padding(8.0)
                            .gap(5.0)
                            .radius(10.0)
                            .fill(hex(t.background))
                            .border(
                                if active { 2.0 } else { 1.0 },
                                if active { p.accent } else { p.border_subtle },
                            )
                            .child(el().w_full().h(5.0).radius(2.5).fill(hex(t.ansi[2])))
                            .child(el().w(62.0).h(5.0).radius(2.5).fill(hex(t.foreground).alpha(0.7)))
                            .child(
                                row()
                                    .gap(4.0)
                                    .child(el().w(16.0).h(5.0).radius(2.5).fill(hex(t.ansi[4])))
                                    .child(el().w(14.0).h(5.0).radius(2.5).fill(hex(t.ansi[1])))
                                    .child(el().w(5.0).h(8.0).radius(1.5).fill(hex(t.cursor))),
                            ),
                    )
                    .child(
                        text(t.name)
                            .font(ts(10.5, if active { 700.0 } else { 500.0 }))
                            .color(if active { p.accent } else { p.text_muted }),
                    ),
            );
        }
        theme_grid = theme_grid.child(r);
    }

    list = list.child(
        card(p)
            .child(card_title("Terminal theme & font", p))
            .child(
                row()
                    .gap(6.0)
                    .child(mode_btn("Dark", AppearanceMode::Dark, s.vault.settings.appearance, p))
                    .child(mode_btn("Light", AppearanceMode::Light, s.vault.settings.appearance, p))
                    .child(mode_btn("System", AppearanceMode::System, s.vault.settings.appearance, p)),
            )
            .child(
                row()
                    .gap(8.0)
                    .items_center()
                    .child(step_btn("−", -1, p))
                    .child(
                        el().px(14.0)
                            .py(6.0)
                            .radius(8.0)
                            .fill(p.bg)
                            .border(1.0, p.border_subtle)
                            .child(
                                text(format!("{}", s.vault.settings.terminal_font_size))
                                    .font(ts(13.0, 600.0))
                                    .color(p.text),
                            ),
                    )
                    .child(step_btn("+", 1, p)),
            )
            .child(theme_grid),
    );

    list = list.child(
        card(p)
            .child(card_title("Zellij & Terminal Images", p))
            .child(toggle_row(
                "Zellij Overlay Bar",
                "Show session, tabs, mode & pane controls above keys",
                s.vault.settings.zellij_bar_enabled,
                p,
                |st| st.vault.settings.zellij_bar_enabled = !st.vault.settings.zellij_bar_enabled,
            ))
            .child(toggle_row(
                "Inline Images (Kitty / Sixel / iTerm2)",
                "Decode and render terminal images natively on GPU",
                s.vault.settings.image_protocols_enabled,
                p,
                |st| {
                    st.vault.settings.image_protocols_enabled =
                        !st.vault.settings.image_protocols_enabled;
                    let enabled = st.vault.settings.image_protocols_enabled;
                    for sess in &mut st.sessions {
                        sess.term.image_protocols_enabled = enabled;
                    }
                },
            )),
    );

    list = list.child(super::keyboard_settings::keyboard_card(s, p));

    list = list.child(
        card(p)
            .child(card_title("Security & Logging", p))
            .child(toggle_row(
                "Save Session Logs",
                "Capture closed terminal output locally",
                s.vault.settings.save_session_logs,
                p,
                |st| st.vault.settings.save_session_logs = !st.vault.settings.save_session_logs,
            ))
            .child(toggle_row(
                "Biometric Lock",
                "Require device unlock before viewing secrets",
                s.vault.settings.biometric_lock,
                p,
                |st| st.vault.settings.biometric_lock = !st.vault.settings.biometric_lock,
            )),
    );

    let update_label = match &s.updater.status {
        UpdateStatus::Idle => format!("Version {CURRENT_VERSION} ({DEFAULT_GITHUB_REPO})"),
        UpdateStatus::Checking => "Checking GitHub Releases...".into(),
        UpdateStatus::UpToDate => format!("Up to date ({CURRENT_VERSION})"),
        UpdateStatus::Downloading { version } => format!("Downloading v{version}..."),
        UpdateStatus::Ready { version } => format!("Update v{version} ready to install"),
        UpdateStatus::NoCompatibleBuild { version } => {
            format!("v{version} has no build for this ABI")
        }
        UpdateStatus::Failed(err) => err.clone(),
    };
    list = list.child(
        card(p)
            .child(card_title("Updates", p))
            .child(text(update_label).font(ts(12.5, 500.0)).color(p.text_muted).wrap())
            .child(
                row()
                    .gap(8.0)
                    .child(
                        el().key("check-updates-btn")
                            .px(14.0)
                            .py(9.0)
                            .radius(10.0)
                            .fill(p.surface_elevated)
                            .border(1.0, p.border_subtle)
                            .on_press_tx(|st: &mut State, tx| st.check_for_updates(true, tx))
                            .child(text("Check for Updates").font(ts(12.5, 600.0)).color(p.accent)),
                    )
                    .child(if s.updater.ready_release().is_some() {
                        el().key("install-update-btn")
                            .px(14.0)
                            .py(9.0)
                            .radius(10.0)
                            .fill(p.accent)
                            .on_press(|st: &mut State| st.install_staged_update())
                            .child(text("Install Update").font(ts(12.5, 700.0)).color(p.accent_text))
                    } else {
                        el()
                    }),
            ),
    );

    list.child(el().h(20.0))
}

pub(crate) fn card(p: &Palette) -> El {
    col()
        .w_full()
        .padding(16.0)
        .radius(16.0)
        .fill(p.surface)
        .border(1.0, p.border_subtle)
        .gap(10.0)
}

pub(crate) fn card_title(t: &'static str, p: &Palette) -> El {
    text(t).font(ts(15.0, 700.0)).color(p.text)
}

fn mode_btn(lbl: &'static str, mode: AppearanceMode, cur: AppearanceMode, p: &Palette) -> El {
    let active = mode == cur;
    el().px(12.0)
        .py(7.0)
        .radius(8.0)
        .fill(if active { p.accent } else { p.bg })
        .border(1.0, if active { p.accent } else { p.border_subtle })
        .on_press_tx(move |st: &mut State, tx| {
            st.vault.settings.appearance = mode;
            let bar_icons = if matches!(mode, AppearanceMode::Light) {
                hobel::SystemBarIcons::Dark
            } else {
                hobel::SystemBarIcons::Light
            };
            tx.set_system_bars_appearance(hobel::SystemBarsAppearance::both(bar_icons));
            st.persist_vault();
        })
        .child(
            text(lbl)
                .font(ts(12.0, 600.0))
                .color(if active { p.accent_text } else { p.text_muted }),
        )
}

fn step_btn(lbl: &'static str, delta: i8, p: &Palette) -> El {
    el().px(12.0)
        .py(6.0)
        .radius(8.0)
        .fill(p.surface_elevated)
        .border(1.0, p.border_subtle)
        .on_press(move |st: &mut State| {
            let next = (i16::from(st.vault.settings.terminal_font_size) + i16::from(delta))
                .clamp(9, 24) as u8;
            st.vault.settings.terminal_font_size = next;
            st.persist_vault();
        })
        .child(text(lbl).font(ts(14.0, 700.0)).color(p.text))
}

pub(crate) fn toggle_row(
    title: &'static str,
    subtitle: &'static str,
    on: bool,
    p: &Palette,
    flip: fn(&mut State),
) -> El {
    row()
        .w_full()
        .justify_between()
        .items_center()
        .gap(12.0)
        .on_press(move |st: &mut State| {
            flip(st);
            st.persist_vault();
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title).font(ts(13.5, 600.0)).color(p.text).wrap())
                .child(text(subtitle).font(ts(11.5, 400.0)).color(p.text_muted).wrap()),
        )
        .child(
            el().shrink()
                .px(12.0)
                .py(6.0)
                .radius(14.0)
                .fill(if on { p.accent } else { p.surface_elevated })
                .child(
                    text(if on { "ON" } else { "OFF" })
                        .font(ts(11.0, 700.0))
                        .color(if on { p.accent_text } else { p.text_muted }),
                ),
        )
}

/// The pages this feature owns.
pub fn page(_s: &State, _page: crate::state::pages::Page, _ui: &crate::theme::Ui) -> El {
    el()
}
