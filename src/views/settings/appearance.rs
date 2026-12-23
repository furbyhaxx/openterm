//! Appearance: dark, light or the system's, with a small picture of each.

use hobel::{col, el, row, text, El};
use openterm_core::AppearanceMode;

use crate::state::State;
use crate::theme::{palette, Ui};
use crate::views::settings::block_with_note;
use crate::views::ui::{pressable, switch_row, ts};

const MODES: [(AppearanceMode, &str); 3] = [
    (AppearanceMode::Dark, "Dark"),
    (AppearanceMode::Light, "Light"),
    (AppearanceMode::System, "System"),
];

pub fn mode_name(mode: AppearanceMode) -> &'static str {
    MODES.iter().find(|(m, _)| *m == mode).map_or("Dark", |(_, name)| name)
}

pub fn body(s: &State, ui: &Ui) -> Vec<El> {
    let current = s.vault.settings.appearance;
    let mut picks = row().w_full().gap(12.0).px(GUTTER_IN).py(14.0);
    for (mode, name) in MODES {
        picks = picks.child(swatch(mode, name, mode == current, ui));
    }
    let mut rows = vec![picks];
    if cfg!(target_os = "android") {
        rows.push(switch_row(
            "set-dynamic",
            "Use wallpaper colours",
            Some("Takes the accent colour from your wallpaper. Needs Android 12 or newer."),
            s.vault.settings.dynamic_color,
            ui,
            |s: &mut State, _| s.edit_settings(|a| a.dynamic_color = !a.dynamic_color),
        ));
    }
    vec![block_with_note(
        "Colour mode",
        rows,
        "System follows the light or dark setting of this device.",
        ui,
    )]
}

const GUTTER_IN: f32 = 12.0;

/// A small picture of the app in one mode, with its name under it.
fn swatch(mode: AppearanceMode, name: &'static str, selected: bool, ui: &Ui) -> El {
    let picture = match mode {
        AppearanceMode::System => row()
            .w_full()
            .h(84.0)
            .gap(3.0)
            .child(mini(palette(AppearanceMode::Dark, true)).grow(1.0))
            .child(mini(palette(AppearanceMode::Light, false)).grow(1.0)),
        shown => row().w_full().h(84.0).child(mini(palette(shown, shown == AppearanceMode::Dark)).grow(1.0)),
    };
    // The ring stands around the picture; under it the picture would cover it.
    let frame = el()
        .w_full()
        .padding(4.0)
        .radius(14.0)
        .border(if selected { 2.0 } else { 1.0 }, if selected { ui.accent } else { ui.border })
        .a11y_hidden()
        .child(picture);
    pressable(
        col()
            .key(format!("set-appearance/{}", name.to_lowercase()))
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .items_center()
            .padding(4.0)
            .radius(14.0)
            .role("radio")
            .checked(selected)
            .label(name),
        ui,
    )
    .on_press(move |s: &mut State| s.edit_settings(|a| a.appearance = mode))
    .child(frame)
    .child(
        text(name)
            .font(ts(13.5, if selected { 700.0 } else { 500.0 }))
            .color(if selected { ui.text } else { ui.text_muted }),
    )
}

/// The look of one mode: a bar, two rows and an accent mark on its background.
fn mini(p: crate::theme::Palette) -> El {
    col()
        .h_full()
        .padding(8.0)
        .gap(5.0)
        .radius(9.0)
        .fill(p.bg)
        .child(el().w_full().h(10.0).radius(4.0).fill(p.nav_bg))
        .child(el().w_full().h(16.0).radius(5.0).fill(p.surface))
        .child(el().w_full().h(16.0).radius(5.0).fill(p.surface))
        .child(el().w(22.0).h(8.0).radius(4.0).fill(p.accent))
}
