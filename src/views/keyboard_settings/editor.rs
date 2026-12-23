//! The page that adds, removes and reorders the keys of the extra-key bar.

use hobel::{col, el, row, text, El, TextEdit};
use hobel_icons as icons;
use openterm_core::{BarKey, KeyGroup, KeyPreset, KeyboardSettings};

use super::edit_keyboard;
use crate::state::State;
use crate::theme::Ui;
use crate::views::ui::{
    button, card, chip, enabled, form_field, group, icon_button, list_row, mono, page as page_frame, page_header, pressable,
    section_label, ts, Tone, GUTTER,
};

pub fn page(s: &State, ui: &Ui) -> El {
    let kb = &s.vault.settings.keyboard;
    let count = kb.keys.len();
    let reset = button("kb-reset", "Reset", Tone::Quiet, ui).on_press(reset_keys);
    let detail = match count {
        0 => "No keys".to_owned(),
        1 => "1 key".to_owned(),
        n => format!("{n} keys, left to right"),
    };
    page_frame(
        "key-bar",
        page_header("Extra keys", Some(detail), vec![reset], ui),
        [
            preview(kb, ui),
            presets(kb, ui),
            bar_rows(kb, ui),
            catalog(s, ui),
            custom_key(s, ui),
        ],
        ui,
    )
}

/// Puts the standard keys back and lets the user take that back.
fn reset_keys(st: &mut State) {
    let before = st.vault.settings.keyboard.keys.clone();
    edit_keyboard(st, |k| k.apply_preset(KeyPreset::Default));
    st.notify_action("Key bar reset to the standard keys.", "Undo", move |s, _| {
        let keys = before.clone();
        edit_keyboard(s, move |k| k.keys = keys);
    });
}

fn key_face(label: String, ui: &Ui) -> El {
    el().min_w(44.0)
        .h(36.0)
        .px(10.0)
        .radius(8.0)
        .center()
        .shrink()
        .fill(ui.term_key_bg)
        .a11y_hidden()
        .child(text(label).font(mono(14.0, 600.0)).color(ui.term_text))
}

/// The bar as the terminal shows it.
fn preview(kb: &KeyboardSettings, ui: &Ui) -> El {
    let mut keys = row().gap(6.0).items_center();
    for key in &kb.keys {
        keys = keys.child(key_face(key.label(), ui));
    }
    let strip = if kb.keys.is_empty() {
        text("The bar is empty. Pick keys below or choose a preset.")
            .font(ts(13.0, 400.0))
            .color(ui.term_text_muted)
            .wrap()
    } else {
        scroll_strip(keys)
    };
    col()
        .key("kb-preview")
        .w_full()
        .gap(8.0)
        .child(section_label("Preview", ui))
        .child(col().w_full().padding(10.0).radius(14.0).fill(ui.term_strip_bg).child(strip))
}

fn scroll_strip(keys: El) -> El {
    row().w_full().scroll_x().child(keys)
}

fn presets(kb: &KeyboardSettings, ui: &Ui) -> El {
    let active = kb.matching_preset();
    let mut chips = row().w_full().gap(8.0).scroll_x();
    for preset in KeyPreset::ALL {
        chips = chips.child(
            chip(format!("kb-preset/{}", preset.title()), None, preset.title(), active == Some(preset), ui)
                .on_press(move |s: &mut State| edit_keyboard(s, |k| k.apply_preset(preset))),
        );
    }
    col().w_full().gap(8.0).child(section_label("Presets", ui)).child(chips)
}

fn bar_rows(kb: &KeyboardSettings, ui: &Ui) -> El {
    let count = kb.keys.len();
    let rows: Vec<El> = kb
        .keys
        .iter()
        .enumerate()
        .map(|(i, key)| bar_row(i, key, count, ui))
        .collect();
    let mut c = col().w_full().gap(8.0).child(section_label("Keys on the bar", ui));
    if rows.is_empty() {
        c = c.child(card(ui).child(
            text("Nothing here yet. Tap keys in the list below to add them.")
                .font(ts(14.0, 400.0))
                .color(ui.text_muted)
                .wrap(),
        ));
    } else {
        c = c.child(group(rows, ui)).child(
            text("Ctrl, Alt and Shift: tap once for the next key, double-tap to lock, tap again to release.")
                .font(ts(12.5, 400.0))
                .color(ui.text_subtle)
                .wrap()
                .px(4.0),
        );
    }
    c
}

fn bar_row(i: usize, key: &BarKey, count: usize, ui: &Ui) -> El {
    let up = enabled(
        icon_button(format!("kb-up/{i}"), &icons::CHEVRON_UP, "Move key left", ui)
            .on_press(move |s: &mut State| edit_keyboard(s, |k| k.move_up(i))),
        i > 0,
    );
    let down = enabled(
        icon_button(format!("kb-down/{i}"), &icons::CHEVRON_DOWN, "Move key right", ui)
            .on_press(move |s: &mut State| edit_keyboard(s, |k| k.move_down(i))),
        i + 1 < count,
    );
    let remove = icon_button(format!("kb-remove/{i}"), &icons::X, "Remove key", ui)
        .on_press(move |s: &mut State| edit_keyboard(s, |k| k.remove(i)));
    list_row(format!("kb-row/{i}"), key.description(), ui)
        .leading(key_face(key.label(), ui))
        .trailing(up)
        .trailing(down)
        .trailing(remove)
        .build_static()
}

fn catalog(s: &State, ui: &Ui) -> El {
    let kb = &s.vault.settings.keyboard;
    let mut rows = Vec::new();
    for (gi, group) in KeyGroup::ALL.into_iter().enumerate() {
        let keys = group.keys();
        let on_bar = keys.iter().filter(|k| kb.keys.contains(k)).count();
        let folded = s.settings_ui.keyboard.collapsed[gi];
        rows.push(
            list_row(format!("kb-group/{gi}"), group.title(), ui)
                .detail(format!("{on_bar} of {} on the bar", keys.len()))
                .trailing(crate::views::ui::icon_el(
                    if folded { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_UP },
                    20.0,
                    ui.text_muted,
                ))
                .build()
                .on_press(move |s: &mut State| {
                    let c = &mut s.settings_ui.keyboard.collapsed[gi];
                    *c = !*c;
                }),
        );
        if folded {
            continue;
        }
        let mut chips = row().w_full().gap(8.0).flex_wrap().px(GUTTER).pb(12.0);
        for (ki, key) in keys.into_iter().enumerate() {
            chips = chips.child(key_chip(gi, ki, key.clone(), kb.keys.contains(&key), ui));
        }
        rows.push(chips);
    }
    col()
        .w_full()
        .gap(8.0)
        .child(section_label("Add or remove keys", ui))
        .child(group(rows, ui))
}

fn key_chip(gi: usize, ki: usize, key: BarKey, on_bar: bool, ui: &Ui) -> El {
    let (toggled, label) = (key.clone(), key.label());
    let mut chip = pressable(
        el().key(format!("kb-add/{gi}/{ki}"))
            .min_w(44.0)
            .min_h(44.0)
            .px(12.0)
            .radius(10.0)
            .center()
            .fill(if on_bar { ui.term_tab_bg } else { ui.term_key_bg })
            .label(format!("{} ({})", key.description(), if on_bar { "on the bar" } else { "off the bar" })),
        ui,
    )
    .on_press(move |s: &mut State| edit_keyboard(s, |k| k.toggle(&toggled)))
    .child(
        text(label)
            .font(mono(14.0, 600.0))
            .color(if on_bar { ui.term_accent } else { ui.term_text }),
    );
    if on_bar {
        chip = chip.border(2.0, ui.term_accent);
    }
    chip
}

fn add_macro(st: &mut State) {
    let text = st.settings_ui.keyboard.text.text.clone();
    if text.is_empty() {
        st.settings_ui.keyboard.error = Some("Type the text to send.".into());
        return;
    }
    let typed = st.settings_ui.keyboard.label.text.trim().to_owned();
    let label = if typed.is_empty() { text.chars().take(6).collect() } else { typed };
    edit_keyboard(st, |k| k.add(BarKey::Macro { label, text }));
    st.settings_ui.keyboard.label = TextEdit::default();
    st.settings_ui.keyboard.text = TextEdit::default();
    st.settings_ui.keyboard.error = None;
}

fn custom_key(s: &State, ui: &Ui) -> El {
    let ed = &s.settings_ui.keyboard;
    col()
        .w_full()
        .gap(8.0)
        .child(section_label("Custom key", ui))
        .child(
            card(ui)
                .gap(16.0)
                .child(
                    form_field("kb-macro-label", "Label on the key", &ed.label, ui, |s| {
                        &mut s.settings_ui.keyboard.label
                    })
                    .placeholder(":wq")
                    .build(),
                )
                .child(
                    form_field("kb-macro-text", "Text to send", &ed.text, ui, |s| &mut s.settings_ui.keyboard.text)
                        .placeholder("\\e:wq\\r")
                        .mono()
                        .help("Escapes: \\e or \\x1b is Esc, \\r is Enter, \\n is a new line, \\t is Tab, \\\\ is a backslash.")
                        .error(ed.error.clone())
                        .build(),
                )
                .child(button("kb-macro-add", "Add custom key", Tone::Primary, ui).w_full().on_press(add_macro)),
        )
}
