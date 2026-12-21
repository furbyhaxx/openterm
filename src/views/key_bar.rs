//! The extra-key bar above the soft keyboard and the full key grid of the tools panel. Both send
//! keys through [`press_bar_key`] so sticky modifiers behave the same everywhere.

use hobel::{col, el, icon, row, text, El, Tx};
use hobel_kit::glyphs;
use openterm_core::BarKey;
use uuid::Uuid;

use crate::state::{modifier_phase, ModPhase, State, StickyMod, TerminalSession};
use crate::theme::{hex, Palette};
use crate::views::ui::mono;

/// Height of a key; the bar around it adds a little padding.
pub const KEY_H: f32 = 44.0;
/// Height of the extra-key bar.
pub const BAR_H: f32 = 48.0;
const KEY_MIN_W: f32 = 44.0;

/// How a key is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Normal,
    /// A one-shot modifier, or an on/off key that is on.
    Armed,
    /// A locked modifier.
    Locked,
}

fn modifier_of(key: &BarKey) -> Option<StickyMod> {
    match key {
        BarKey::Ctrl => Some(StickyMod::Ctrl),
        BarKey::Alt => Some(StickyMod::Alt),
        BarKey::Shift => Some(StickyMod::Shift),
        _ => None,
    }
}

/// How `key` is drawn in the current session state.
pub fn look_of(st: &State, sess: &TerminalSession, key: &BarKey) -> Look {
    if let Some(m) = modifier_of(key) {
        return match modifier_phase(sess.mods, m) {
            ModPhase::Off => Look::Normal,
            ModPhase::OneShot => Look::Armed,
            ModPhase::Locked => Look::Locked,
        };
    }
    let on = match key {
        BarKey::Keyboard => st.soft_keyboard,
        BarKey::Joystick => st.vault.settings.keyboard.joystick_enabled,
        _ => false,
    };
    if on { Look::Armed } else { Look::Normal }
}

/// Carries out a tap on `key` for session `sid`.
pub fn press_bar_key(st: &mut State, sid: Uuid, key: &BarKey, tx: &mut Tx) {
    if let Some(m) = modifier_of(key) {
        let now = tx.clock();
        if let Some(t) = st.sessions.iter_mut().find(|t| t.id == sid) {
            t.tap_modifier(m, now);
        }
        return;
    }
    match key {
        BarKey::Keyboard => st.toggle_soft_keyboard(),
        BarKey::Joystick => {
            let kb = &mut st.vault.settings.keyboard;
            kb.joystick_enabled = !kb.joystick_enabled;
            st.persist_vault();
        }
        BarKey::Copy => {
            if let Some(t) = st.sessions.iter().find(|t| t.id == sid) {
                let screen = t.term.dump_text();
                tx.copy(&screen);
                st.toast = Some("Screen text copied.".into());
            }
        }
        BarKey::Paste => {
            tx.read_clipboard(move |state: &mut State, clip, _| {
                let txt = clip.text();
                if txt.is_empty() {
                    return;
                }
                if let Some(t) = state.sessions.iter().find(|t| t.id == sid) {
                    t.send_bytes(openterm_term::encode_paste(txt, t.term.bracketed_paste()));
                }
            });
        }
        other => {
            if let Some(t) = st.sessions.iter_mut().find(|t| t.id == sid) {
                t.send_key(other);
            }
        }
    }
}

/// A tiny joystick pictogram: a ring with a dot.
fn joystick_glyph(color: hobel::Color) -> El {
    el().w(22.0)
        .h(22.0)
        .radius(11.0)
        .border(2.0, color)
        .center()
        .child(el().w(8.0).h(8.0).radius(4.0).fill(color))
}

fn face(key: &BarKey, color: hobel::Color) -> El {
    match key {
        BarKey::Keyboard => icon(&glyphs::KEYBOARD, 24.0).color(color),
        BarKey::Joystick => joystick_glyph(color),
        other => text(other.label()).font(mono(14.0, 600.0)).color(color),
    }
}

/// One tappable key. `grow` stretches it to fill a grid cell instead of sizing to its label.
pub fn key_cell(
    id: String,
    key: &BarKey,
    look: Look,
    grow: bool,
    p: &Palette,
    sid: Uuid,
) -> El {
    let (fill, border, fg) = match look {
        Look::Normal => (p.term_key_bg, p.term_key_bg, hex(0xE2E8F0)),
        Look::Armed => (p.term_tab_bg, p.term_accent, p.term_accent),
        Look::Locked => (p.term_accent, p.term_accent, hex(0x052E16)),
    };
    let tap = key.clone();
    let mut cell = col()
        .key(id)
        .h(KEY_H)
        .min_w(KEY_MIN_W)
        .px(12.0)
        .radius(10.0)
        .fill(fill)
        .border(2.0, border)
        .center()
        .label(key.description())
        .press_fill(p.surface_pressed)
        .press_scale(0.94)
        .preserve_focus_on_press(true)
        .on_press_tx(move |st: &mut State, tx: &mut Tx| {
            tx.haptic(hobel::Haptic::Selection);
            press_bar_key(st, sid, &tap, tx);
        })
        .child(face(key, fg));
    if grow {
        cell = cell.grow(1.0).min_w(0.0).px(4.0);
    }
    if look == Look::Locked {
        cell = cell.child(
            el().pin(Some(14.0), None, Some(14.0), Some(5.0))
                .h(3.0)
                .radius(1.5)
                .fill(fg),
        );
    }
    cell
}

fn customize_button(p: &Palette, label: &'static str) -> El {
    el().key("ek/customize")
        .h(KEY_H)
        .px(14.0)
        .radius(10.0)
        .center()
        .fill(p.term_tab_bg)
        .label("Customize keyboard")
        .preserve_focus_on_press(true)
        .on_press(crate::views::keyboard_settings::open)
        .child(text(label).font(mono(13.0, 600.0)).color(p.term_accent))
}

/// The scrolling bar of the user's keys, sitting right above the soft keyboard.
pub fn extra_key_bar(s: &State, sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
    let mut bar = row()
        .key("extra-key-bar")
        .w_full()
        .h(BAR_H)
        .px(6.0)
        .gap(6.0)
        .items_center()
        .fill(p.term_strip_bg)
        .scroll_x();
    let keys = &s.vault.settings.keyboard.keys;
    if keys.is_empty() {
        return bar.child(customize_button(p, "Add keys"));
    }
    for (i, key) in keys.iter().enumerate() {
        let look = look_of(s, sess, key);
        bar = bar.child(key_cell(format!("ek/{i}"), key, look, false, p, sid));
    }
    bar
}

const GRID_COLUMNS: usize = 4;

fn grid_keys() -> Vec<BarKey> {
    use BarKey::{
        Alt, Backspace, CtrlKey, Delete, Down, End, Enter, Esc, Home, Insert, Left, PageDown,
        PageUp, Right, Shift, ShiftTab, Tab, Up, F,
    };
    let mut keys = vec![
        Esc,
        Tab,
        ShiftTab,
        Enter,
        BarKey::Ctrl,
        Alt,
        Shift,
        Backspace,
        Left,
        Up,
        Down,
        Right,
        Home,
        End,
        PageUp,
        PageDown,
        Insert,
        Delete,
        BarKey::Char('/'),
        BarKey::Char('\\'),
        BarKey::Char('|'),
        BarKey::Char('-'),
        BarKey::Char('~'),
        BarKey::Char('_'),
        BarKey::Char(':'),
        BarKey::Char(';'),
        BarKey::Char('$'),
        BarKey::Char('*'),
        BarKey::Char('&'),
        BarKey::Char('>'),
        BarKey::Char('<'),
        BarKey::Char('='),
        CtrlKey('c'),
        CtrlKey('d'),
        CtrlKey('z'),
        CtrlKey('l'),
    ];
    keys.extend((1..=12).map(F));
    keys
}

/// The tools panel's key grid: every common key in rows of four, with a way into the settings
/// that shape the bar.
pub fn key_grid_panel(s: &State, sess: &TerminalSession, p: &Palette) -> El {
    let sid = sess.id;
    let keys = grid_keys();
    let mut grid = col().key("key-grid").w_full().gap(6.0);
    for (r, chunk) in keys.chunks(GRID_COLUMNS).enumerate() {
        let mut line = row().w_full().gap(6.0);
        for (c, key) in chunk.iter().enumerate() {
            let id = format!("kg/{}", r * GRID_COLUMNS + c);
            line = line.child(key_cell(id, key, look_of(s, sess, key), true, p, sid));
        }
        grid = grid.child(line);
    }
    grid.child(customize_button(p, "Customize keyboard bar").w_full())
}

#[cfg(test)]
#[path = "key_bar_tests.rs"]
mod tests;
