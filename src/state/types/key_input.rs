//! Key input for a terminal session: sticky modifiers (one-shot, locked) and the bytes each
//! extra-key bar key sends.

use openterm_core::{decode_macro_escapes, BarKey};
use openterm_term::input::encode_text_char;
use openterm_term::{encode_key_bytes, ExtraKey, KeyModState};

use super::TerminalSession;

/// Two taps on a modifier within this many seconds lock it.
pub const DOUBLE_TAP_SECS: f64 = 0.4;

/// A modifier of the extra-key bar that stays down until a key consumes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickyMod {
    Ctrl,
    Alt,
    Shift,
}

/// Where a sticky modifier is in its tap cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModPhase {
    Off,
    /// Applies to the next key only.
    OneShot,
    /// Applies to every key until tapped again.
    Locked,
}

/// When each sticky modifier was last tapped, in seconds on the window clock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModTaps {
    ctrl: Option<f64>,
    alt: Option<f64>,
    shift: Option<f64>,
}

impl ModTaps {
    fn slot(&mut self, which: StickyMod) -> &mut Option<f64> {
        match which {
            StickyMod::Ctrl => &mut self.ctrl,
            StickyMod::Alt => &mut self.alt,
            StickyMod::Shift => &mut self.shift,
        }
    }
}

/// The phase `which` is in.
pub fn modifier_phase(mods: KeyModState, which: StickyMod) -> ModPhase {
    let (one_shot, locked) = match which {
        StickyMod::Ctrl => (mods.ctrl, mods.locked_ctrl),
        StickyMod::Alt => (mods.alt, mods.locked_alt),
        StickyMod::Shift => (mods.shift, mods.locked_shift),
    };
    if locked {
        ModPhase::Locked
    } else if one_shot {
        ModPhase::OneShot
    } else {
        ModPhase::Off
    }
}

fn set_phase(mods: &mut KeyModState, which: StickyMod, phase: ModPhase) {
    let (one_shot, locked) = match which {
        StickyMod::Ctrl => (&mut mods.ctrl, &mut mods.locked_ctrl),
        StickyMod::Alt => (&mut mods.alt, &mut mods.locked_alt),
        StickyMod::Shift => (&mut mods.shift, &mut mods.locked_shift),
    };
    *one_shot = phase == ModPhase::OneShot;
    *locked = phase == ModPhase::Locked;
}

/// Advances `which` by one tap at `now`: off becomes one-shot, a second tap within
/// [`DOUBLE_TAP_SECS`] locks it, and any later tap switches it off.
pub fn tap_modifier(mods: &mut KeyModState, taps: &mut ModTaps, which: StickyMod, now: f64) {
    let last = taps.slot(which);
    let next = match modifier_phase(*mods, which) {
        ModPhase::Off => {
            *last = Some(now);
            ModPhase::OneShot
        }
        ModPhase::OneShot => {
            let double = last.is_some_and(|t| now - t <= DOUBLE_TAP_SECS);
            *last = None;
            if double { ModPhase::Locked } else { ModPhase::Off }
        }
        ModPhase::Locked => {
            *last = None;
            ModPhase::Off
        }
    };
    set_phase(mods, which, next);
}

/// The bytes `key` sends with `mods` held, or `None` for keys that are not input (sticky
/// modifiers and app actions).
pub fn bar_key_bytes(key: &BarKey, mods: KeyModState, app_cursor: bool) -> Option<Vec<u8>> {
    let extra = |k: ExtraKey| Some(encode_key_bytes(k, mods, app_cursor));
    let alt_prefixed = |byte: u8| {
        let mut out = Vec::with_capacity(2);
        if mods.alt_active() {
            out.push(0x1b);
        }
        out.push(byte);
        Some(out)
    };
    match key {
        BarKey::Esc => extra(ExtraKey::Esc),
        BarKey::Tab => extra(ExtraKey::Tab),
        BarKey::ShiftTab => extra(ExtraKey::ShiftTab),
        BarKey::Enter => alt_prefixed(b'\r'),
        BarKey::Backspace => alt_prefixed(0x7f),
        BarKey::Insert => extra(ExtraKey::Insert),
        BarKey::Delete => extra(ExtraKey::Delete),
        BarKey::Left => extra(ExtraKey::Left),
        BarKey::Up => extra(ExtraKey::Up),
        BarKey::Down => extra(ExtraKey::Down),
        BarKey::Right => extra(ExtraKey::Right),
        BarKey::Home => extra(ExtraKey::Home),
        BarKey::End => extra(ExtraKey::End),
        BarKey::PageUp => extra(ExtraKey::PageUp),
        BarKey::PageDown => extra(ExtraKey::PageDown),
        BarKey::F(n) => extra(ExtraKey::F(*n)),
        BarKey::Char(c) => Some(encode_text_char(*c, mods)),
        BarKey::CtrlKey(c) => Some(encode_text_char(*c, KeyModState { ctrl: true, ..mods })),
        BarKey::AltKey(c) => Some(encode_text_char(*c, KeyModState { alt: true, ..mods })),
        BarKey::Macro { text, .. } => Some(decode_macro_escapes(text)),
        BarKey::Ctrl
        | BarKey::Alt
        | BarKey::Shift
        | BarKey::Keyboard
        | BarKey::Joystick
        | BarKey::Copy
        | BarKey::Paste => None,
    }
}

impl TerminalSession {
    /// Taps a sticky modifier of the key bar.
    pub fn tap_modifier(&mut self, which: StickyMod, now: f64) {
        tap_modifier(&mut self.mods, &mut self.mod_taps, which, now);
    }

    /// Sends `key` to the shell with the current modifiers and spends the one-shot ones.
    /// Returns false for keys that send nothing (modifiers and app actions).
    pub fn send_key(&mut self, key: &BarKey) -> bool {
        let Some(bytes) = bar_key_bytes(key, self.mods, self.term.app_cursor()) else {
            return false;
        };
        self.send_bytes(bytes);
        self.mods.consume_oneshot();
        true
    }
}

#[cfg(test)]
#[path = "key_input_tests.rs"]
mod tests;
