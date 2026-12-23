//! Keyboard settings: the entry to the key bar editor, the floating joystick, and on desktop the
//! list of shortcuts. The editor itself is in `editor`.

pub mod editor;

use hobel::{El, TextEdit};
use hobel_icons as icons;
use openterm_core::{JoystickTap, KeyboardSettings};

use crate::state::pages::{Page, SettingsPage};
use crate::state::shortcuts::commands;
use crate::state::{MainTab, State};
use crate::theme::Ui;
use crate::views::settings::{block, choice, nearest};
use crate::views::ui::{badge, list_row, switch_row, BadgeTone};

const JOYSTICK_SIZES: [(&str, u16); 3] = [("Small", 104), ("Medium", 128), ("Large", 160)];
const JOYSTICK_SPEEDS: [&str; 4] = ["Slow", "Normal", "Fast", "Fastest"];

/// What the key bar editor is showing and the draft of the custom key being typed.
#[derive(Clone, Debug)]
pub struct KeyboardEditor {
    pub label: TextEdit,
    pub text: TextEdit,
    /// What is wrong with the draft, shown under its field.
    pub error: Option<String>,
    /// Catalog sections the user folded away, indexed like [`openterm_core::KeyGroup::ALL`].
    pub collapsed: [bool; 7],
}

impl Default for KeyboardEditor {
    fn default() -> Self {
        Self {
            label: TextEdit::default(),
            text: TextEdit::default(),
            error: None,
            collapsed: [false, false, false, false, true, true, false],
        }
    }
}

/// Opens the key bar editor from anywhere, such as the empty key bar in a terminal.
pub fn open(st: &mut State) {
    st.go_to_tab(MainTab::Settings);
    st.open_page(Page::Settings(SettingsPage::KeyBar));
}

fn edit_keyboard(st: &mut State, change: impl FnOnce(&mut KeyboardSettings)) {
    st.edit_settings(|a| change(&mut a.keyboard));
}

pub fn section(s: &State, ui: &Ui) -> Vec<El> {
    let kb = &s.vault.settings.keyboard;
    let mut out = vec![block(
        "Extra keys",
        vec![list_row("kb-customize", "Key bar", ui)
            .icon(&icons::KEYBOARD)
            .wrapped_detail("Choose and order the keys above the keyboard")
            .value(format!("{} keys", kb.keys.len()))
            .chevron()
            .build()
            .on_press(|s: &mut State| s.open_page(Page::Settings(SettingsPage::KeyBar)))],
        ui,
    )];

    if ui.touch || kb.joystick_enabled {
        out.push(block("Joystick", joystick_rows(s, ui), ui));
    }
    if !ui.touch {
        out.push(block("Shortcuts", shortcut_rows(ui), ui));
    }
    out
}

fn joystick_rows(s: &State, ui: &Ui) -> Vec<El> {
    let kb = &s.vault.settings.keyboard;
    let mut rows = vec![switch_row(
        "joy-enabled",
        "Floating joystick",
        Some("Arrow keys under your thumb: drag to send, hold further to repeat faster."),
        kb.joystick_enabled,
        ui,
        |s: &mut State, _| edit_keyboard(s, |k| k.joystick_enabled = !k.joystick_enabled),
    )];
    if !kb.joystick_enabled {
        return rows;
    }
    let sizes: Vec<u32> = JOYSTICK_SIZES.iter().map(|(_, d)| u32::from(*d)).collect();
    let labels: Vec<&str> = JOYSTICK_SIZES.iter().map(|(l, _)| *l).collect();
    rows.push(choice(
        "joy-size",
        "Size",
        None,
        &labels,
        nearest(&sizes, u32::from(kb.joystick_diameter())),
        ui,
        |s: &mut State, i, _| edit_keyboard(s, |k| k.joystick_size = JOYSTICK_SIZES[i].1),
    ));
    let taps: Vec<&str> = JoystickTap::ALL.iter().map(|t| t.title()).collect();
    rows.push(choice(
        "joy-tap",
        "Tap in the middle sends",
        None,
        &taps,
        JoystickTap::ALL.iter().position(|t| *t == kb.joystick_tap).unwrap_or(0),
        ui,
        |s: &mut State, i, _| edit_keyboard(s, |k| k.joystick_tap = JoystickTap::ALL[i]),
    ));
    rows.push(choice(
        "joy-speed",
        "Repeat speed",
        Some("How fast a held direction repeats."),
        &JOYSTICK_SPEEDS,
        usize::from(s.vault.settings.arrow_gesture_speed.clamp(1, 4)) - 1,
        ui,
        |s: &mut State, i, _| s.edit_settings(|a| a.arrow_gesture_speed = i as u8 + 1),
    ));
    let defaults = KeyboardSettings::default();
    rows.push(
        list_row("joy-reset", "Reset joystick position", ui)
            .icon(&icons::ROTATE_CCW)
            .detail("Moves it back to the corner")
            .build()
            .on_press(move |s: &mut State| {
                edit_keyboard(s, |k| {
                    k.joystick_right = defaults.joystick_right;
                    k.joystick_bottom = defaults.joystick_bottom;
                });
            }),
    );
    rows
}

fn shortcut_rows(ui: &Ui) -> Vec<El> {
    commands()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            list_row(format!("shortcut/{i}"), c.label, ui)
                .icon(c.icon)
                .trailing(badge(None, c.keys.label(), BadgeTone::Neutral, ui))
                .build_static()
        })
        .collect()
}

#[cfg(test)]
#[path = "keyboard_settings_tests.rs"]
mod tests;
