//! Keyboard settings: the joystick card in Settings and the page that edits the extra-key bar.

use hobel::{col, el, icon, row, text, El, TextEdit, Tx};
use hobel_kit::glyphs;
use openterm_core::{BarKey, JoystickTap, KeyGroup, KeyPreset, KeyboardSettings};

use crate::state::{MainTab, State};
use crate::theme::{hex, Palette};
use crate::views::key_bar::KEY_H;
use crate::views::settings::{card, card_title, toggle_row};
use crate::views::ui::{mono, single_input, ts, vscroll};

const JOYSTICK_SIZES: [(&str, u16); 3] = [("Small", 104), ("Medium", 128), ("Large", 160)];
const ROW_H: f32 = 56.0;

/// What the keyboard settings page is showing and the draft of the macro being typed.
#[derive(Clone, Debug)]
pub struct KeyboardEditor {
    /// Whether the editor page replaces the settings list.
    pub open: bool,
    pub label: TextEdit,
    pub text: TextEdit,
    /// Catalog sections the user folded away, indexed like [`KeyGroup::ALL`].
    pub collapsed: [bool; 7],
}

impl Default for KeyboardEditor {
    fn default() -> Self {
        Self {
            open: false,
            label: TextEdit::default(),
            text: TextEdit::default(),
            collapsed: [false, false, false, false, true, true, false],
        }
    }
}

/// Opens the keyboard editor page in Settings.
pub fn open(st: &mut State) {
    st.active_session = None;
    st.main_tab = MainTab::Settings;
    st.edits.kb_editor.open = true;
}

fn edit_keyboard(st: &mut State, change: impl FnOnce(&mut KeyboardSettings)) {
    change(&mut st.vault.settings.keyboard);
    st.persist_vault();
}

fn chip(key: String, label: &str, active: bool, p: &Palette) -> El {
    el().key(key)
        .grow(1.0)
        .h(KEY_H)
        .px(8.0)
        .radius(10.0)
        .center()
        .fill(if active { p.accent } else { p.bg })
        .border(1.0, if active { p.accent } else { p.border_subtle })
        .press_fill(p.surface_pressed)
        .child(
            text(label.to_owned())
                .font(ts(13.5, 600.0))
                .color(if active { p.accent_text } else { p.text }),
        )
}

fn icon_button(key: String, label: &'static str, enabled: bool, p: &Palette, face: El) -> El {
    el().key(key)
        .w(KEY_H)
        .h(KEY_H)
        .radius(10.0)
        .center()
        .fill(p.surface_elevated)
        .opacity(if enabled { 1.0 } else { 0.35 })
        .label(label)
        .press_fill(p.surface_pressed)
        .child(face)
}

/// The joystick and keyboard entry in the Settings list.
pub fn keyboard_card(s: &State, p: &Palette) -> El {
    let kb = &s.vault.settings.keyboard;
    let mut sizes = row().w_full().gap(6.0);
    for (label, size) in JOYSTICK_SIZES {
        sizes = sizes.child(
            chip(format!("joy-size/{size}"), label, kb.joystick_diameter() == size, p)
                .on_press(move |st: &mut State| edit_keyboard(st, |k| k.joystick_size = size)),
        );
    }
    let mut taps = row().w_full().gap(6.0);
    for choice in JoystickTap::ALL {
        taps = taps.child(
            chip(format!("joy-tap/{choice:?}"), choice.title(), kb.joystick_tap == choice, p)
                .on_press(move |st: &mut State| edit_keyboard(st, |k| k.joystick_tap = choice)),
        );
    }
    let defaults = KeyboardSettings::default();
    card(p)
        .child(card_title("Keyboard & joystick", p))
        .child(toggle_row(
            "Floating joystick",
            "Arrow keys under your thumb: drag to send, hold further to repeat faster",
            kb.joystick_enabled,
            p,
            |st| st.vault.settings.keyboard.joystick_enabled = !st.vault.settings.keyboard.joystick_enabled,
        ))
        .child(text("Joystick size").font(ts(12.5, 600.0)).color(p.text_muted))
        .child(sizes)
        .child(text("Tap in the middle sends").font(ts(12.5, 600.0)).color(p.text_muted))
        .child(taps)
        .child(
            el().key("joy-reset")
                .w_full()
                .h(KEY_H)
                .radius(10.0)
                .center()
                .fill(p.surface_elevated)
                .border(1.0, p.border_subtle)
                .press_fill(p.surface_pressed)
                .on_press(move |st: &mut State| {
                    edit_keyboard(st, |k| {
                        k.joystick_right = defaults.joystick_right;
                        k.joystick_bottom = defaults.joystick_bottom;
                    });
                })
                .child(text("Reset joystick position").font(ts(13.5, 600.0)).color(p.accent)),
        )
        .child(
            row()
                .key("kb-customize")
                .w_full()
                .min_h(KEY_H + 8.0)
                .px(14.0)
                .radius(10.0)
                .items_center()
                .justify_between()
                .fill(p.accent)
                .press_fill(p.accent_soft)
                .on_press(|st: &mut State| st.edits.kb_editor.open = true)
                .child(
                    col()
                        .gap(2.0)
                        .child(text("Customize extra keys").font(ts(14.0, 700.0)).color(p.accent_text))
                        .child(
                            text(format!("{} keys on the bar", kb.keys.len()))
                                .font(ts(12.0, 500.0))
                                .color(p.accent_text),
                        ),
                )
                .child(icon(&glyphs::CHEVRON_RIGHT, 22.0).color(p.accent_text)),
        )
}

fn section_title(t: String, p: &Palette) -> El {
    text(t).font(ts(13.0, 700.0)).color(p.text_muted)
}

fn key_face(label: String, p: &Palette) -> El {
    el().min_w(56.0)
        .h(36.0)
        .px(10.0)
        .radius(8.0)
        .center()
        .fill(p.term_key_bg)
        .child(text(label).font(mono(14.0, 600.0)).color(hex(0xE2E8F0)))
}

fn bar_row(i: usize, key: &BarKey, count: usize, p: &Palette) -> El {
    row()
        .key(format!("kb-row/{i}"))
        .w_full()
        .h(ROW_H)
        .gap(6.0)
        .items_center()
        .child(key_face(key.label(), p))
        .child(
            text(key.description())
                .font(ts(12.0, 500.0))
                .color(p.text_muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            icon_button(
                format!("kb-up/{i}"),
                "Move key left",
                i > 0,
                p,
                icon(&glyphs::CHEVRON_UP, 24.0).color(p.text),
            )
            .on_press(move |st: &mut State| edit_keyboard(st, |k| k.move_up(i))),
        )
        .child(
            icon_button(
                format!("kb-down/{i}"),
                "Move key right",
                i + 1 < count,
                p,
                icon(&glyphs::CHEVRON_DOWN, 24.0).color(p.text),
            )
            .on_press(move |st: &mut State| edit_keyboard(st, |k| k.move_down(i))),
        )
        .child(
            icon_button(
                format!("kb-remove/{i}"),
                "Remove key",
                true,
                p,
                icon(&glyphs::CLOSE, 18.0).color(p.danger),
            )
            .on_press(move |st: &mut State| edit_keyboard(st, |k| k.remove(i))),
        )
}

fn catalog_section(gi: usize, group: KeyGroup, kb: &KeyboardSettings, collapsed: bool, p: &Palette) -> El {
    let keys = group.keys();
    let on_bar = keys.iter().filter(|k| kb.keys.contains(k)).count();
    let mut section = col().w_full().gap(8.0).child(
        row()
            .key(format!("kb-group/{gi}"))
            .w_full()
            .h(KEY_H)
            .items_center()
            .justify_between()
            .label(group.title())
            .on_press(move |st: &mut State| {
                let c = &mut st.edits.kb_editor.collapsed[gi];
                *c = !*c;
            })
            .child(
                text(format!("{}  ·  {on_bar}/{} on bar", group.title(), keys.len()))
                    .font(ts(13.5, 700.0))
                    .color(p.text),
            )
            .child(
                icon(if collapsed { &glyphs::CHEVRON_DOWN } else { &glyphs::CHEVRON_UP }, 22.0)
                    .color(p.text_muted),
            ),
    );
    if collapsed {
        return section;
    }
    let mut chips = row().w_full().gap(6.0).flex_wrap();
    for (ki, key) in keys.into_iter().enumerate() {
        let active = kb.keys.contains(&key);
        let label = key.label();
        chips = chips.child(
            el().key(format!("kb-add/{gi}/{ki}"))
                .h(KEY_H)
                .min_w(KEY_H + 8.0)
                .px(12.0)
                .radius(10.0)
                .center()
                .fill(if active { p.term_tab_bg } else { p.term_key_bg })
                .border(2.0, if active { p.term_accent } else { p.term_key_bg })
                .press_fill(p.surface_pressed)
                .label(format!("{} ({})", key.description(), if active { "on the bar" } else { "off the bar" }))
                .on_press(move |st: &mut State| edit_keyboard(st, |k| k.toggle(&key)))
                .child(
                    text(label)
                        .font(mono(14.0, 600.0))
                        .color(if active { p.term_accent } else { hex(0xE2E8F0) }),
                ),
        );
    }
    section = section.child(chips);
    section
}

fn add_macro(st: &mut State) {
    let text = st.edits.kb_editor.text.text.clone();
    if text.is_empty() {
        st.toast = Some("Type the text to send first.".into());
        return;
    }
    let typed = st.edits.kb_editor.label.text.trim().to_owned();
    let label = if typed.is_empty() {
        text.chars().take(6).collect()
    } else {
        typed
    };
    edit_keyboard(st, |k| k.add(BarKey::Macro { label, text }));
    st.edits.kb_editor.label = TextEdit::default();
    st.edits.kb_editor.text = TextEdit::default();
}

fn macro_input(
    key: &'static str,
    edit: &TextEdit,
    placeholder: &'static str,
    p: &Palette,
    access: impl for<'a> Fn(&'a mut State) -> &'a mut TextEdit + 'static,
) -> El {
    row()
        .w_full()
        .h(KEY_H)
        .px(12.0)
        .radius(10.0)
        .items_center()
        .fill(p.bg)
        .border(1.0, p.border_subtle)
        .child(single_input(key, edit, placeholder, p, false, access).hit_outset_sides(0.0, 14.0, 0.0, 14.0))
}

fn macro_form(s: &State, p: &Palette) -> El {
    col()
        .w_full()
        .gap(8.0)
        .child(macro_input(
            "kb-macro-label",
            &s.edits.kb_editor.label,
            "Label on the key, e.g. :wq",
            p,
            |st| &mut st.edits.kb_editor.label,
        ))
        .child(macro_input(
            "kb-macro-text",
            &s.edits.kb_editor.text,
            "Text to send, e.g. \\e:wq\\r",
            p,
            |st| &mut st.edits.kb_editor.text,
        ))
        .child(
            text("Escapes: \\e or \\x1b is Esc, \\r is Enter, \\n is a new line, \\t is Tab, \\\\ is a backslash.")
                .font(ts(12.0, 400.0))
                .color(p.text_muted)
                .wrap(),
        )
        .child(
            el().key("kb-macro-add")
                .w_full()
                .h(KEY_H)
                .radius(10.0)
                .center()
                .fill(p.accent)
                .press_fill(p.accent_soft)
                .label("Add custom key")
                .on_press_tx(|st: &mut State, _tx: &mut Tx| add_macro(st))
                .child(text("Add custom key").font(ts(14.0, 700.0)).color(p.accent_text)),
        )
}

/// The page that adds, removes and reorders the keys of the extra-key bar.
pub fn keyboard_page(s: &State, p: &Palette) -> El {
    let kb = &s.vault.settings.keyboard;
    let count = kb.keys.len();
    let active_preset = kb.matching_preset();

    let header = row()
        .w_full()
        .h(56.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .child(
            icon_button(
                "kb-back".into(),
                "Back to settings",
                true,
                p,
                icon(&glyphs::CHEVRON_LEFT, 26.0).color(p.text),
            )
            .on_press(|st: &mut State| st.edits.kb_editor.open = false),
        )
        .child(
            text("Customize keyboard")
                .font(ts(17.0, 700.0))
                .color(p.text)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            el().key("kb-reset")
                .h(KEY_H)
                .px(14.0)
                .radius(10.0)
                .center()
                .label("Reset keys to default")
                .press_fill(p.surface_pressed)
                .on_press(|st: &mut State| edit_keyboard(st, |k| k.apply_preset(KeyPreset::Default)))
                .child(text("Reset").font(ts(14.0, 700.0)).color(p.accent)),
        );

    let mut presets = row().w_full().gap(6.0);
    for preset in KeyPreset::ALL {
        presets = presets.child(
            chip(format!("kb-preset/{}", preset.title()), preset.title(), active_preset == Some(preset), p)
                .on_press(move |st: &mut State| edit_keyboard(st, |k| k.apply_preset(preset))),
        );
    }

    let mut keys = col().w_full().gap(2.0);
    if count == 0 {
        keys = keys.child(
            text("The bar is empty. Pick keys below or choose a preset.")
                .font(ts(13.0, 500.0))
                .color(p.text_muted)
                .wrap(),
        );
    }
    for (i, key) in kb.keys.iter().enumerate() {
        keys = keys.child(bar_row(i, key, count, p));
    }

    let mut catalog = col().w_full().gap(10.0);
    for (gi, group) in KeyGroup::ALL.into_iter().enumerate() {
        catalog = catalog.child(catalog_section(gi, group, kb, s.edits.kb_editor.collapsed[gi], p));
    }

    let body = vscroll(col().w_full().grow(1.0).min_h(0.0))
        .padding(16.0)
        .gap(16.0)
        .child(
            col()
                .w_full()
                .gap(8.0)
                .child(section_title("Presets".into(), p))
                .child(presets),
        )
        .child(
            card(p)
                .child(section_title(format!("Keys on the bar ({count}), left to right"), p))
                .child(
                    text("ctrl, alt and shift: tap once for the next key, double-tap to lock, tap again to release.")
                        .font(ts(12.0, 400.0))
                        .color(p.text_muted)
                        .wrap(),
                )
                .child(keys),
        )
        .child(
            card(p)
                .child(section_title("Add or remove keys".into(), p))
                .child(text("Tap a key to put it on the bar or take it off.").font(ts(12.0, 400.0)).color(p.text_muted))
                .child(catalog),
        )
        .child(
            card(p)
                .child(section_title("Custom key".into(), p))
                .child(macro_form(s, p)),
        )
        .child(el().h(24.0));

    col()
        .key("keyboard-settings")
        .w_full()
        .h_full()
        .min_h(0.0)
        .on_escape(|st: &mut State, _tx: &mut Tx| st.edits.kb_editor.open = false)
        .child(header)
        .child(body)
}

#[cfg(test)]
#[path = "keyboard_settings_tests.rs"]
mod tests;
