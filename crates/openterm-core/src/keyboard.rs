//! Extra-key bar layout and floating joystick settings: the catalog of keys the bar can hold,
//! presets, list editing and macro escape decoding. Pure data, no UI and no terminal types.

use serde::{Deserialize, Serialize};

/// One key of the extra-key bar.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarKey {
    Esc,
    Tab,
    ShiftTab,
    Enter,
    Backspace,
    /// Sticky modifier: one-shot on tap, locked on double tap.
    Ctrl,
    /// Sticky modifier: one-shot on tap, locked on double tap.
    Alt,
    /// Sticky modifier: one-shot on tap, locked on double tap.
    Shift,
    Insert,
    Delete,
    Left,
    Up,
    Down,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    /// Function key `F1`..`F12`.
    F(u8),
    /// A literal printable character.
    Char(char),
    /// Ctrl+letter, sent as the matching control byte (`^C` is `0x03`).
    CtrlKey(char),
    /// Alt+letter, sent as `ESC` followed by the letter.
    AltKey(char),
    /// Sends `text` after decoding escapes like `\x1b`, `\e`, `\r` and `\n`.
    Macro { label: String, text: String },
    /// Shows or hides the soft keyboard.
    Keyboard,
    /// Shows or hides the floating joystick.
    Joystick,
    /// Copies the visible screen text.
    Copy,
    /// Pastes the clipboard.
    Paste,
}

impl BarKey {
    /// Short text shown on the key.
    pub fn label(&self) -> String {
        match self {
            Self::Esc => "esc".into(),
            Self::Tab => "tab".into(),
            Self::ShiftTab => "⇧tab".into(),
            Self::Enter => "enter".into(),
            Self::Backspace => "bksp".into(),
            Self::Ctrl => "ctrl".into(),
            Self::Alt => "alt".into(),
            Self::Shift => "shift".into(),
            Self::Insert => "ins".into(),
            Self::Delete => "del".into(),
            Self::Left => "←".into(),
            Self::Up => "↑".into(),
            Self::Down => "↓".into(),
            Self::Right => "→".into(),
            Self::Home => "home".into(),
            Self::End => "end".into(),
            Self::PageUp => "pgup".into(),
            Self::PageDown => "pgdn".into(),
            Self::F(n) => format!("F{n}"),
            Self::Char(c) => c.to_string(),
            Self::CtrlKey(c) => format!("^{}", c.to_ascii_uppercase()),
            Self::AltKey(c) => format!("alt+{c}"),
            Self::Macro { label, .. } => label.clone(),
            Self::Keyboard => "keyboard".into(),
            Self::Joystick => "joystick".into(),
            Self::Copy => "copy".into(),
            Self::Paste => "paste".into(),
        }
    }

    /// Longer name for settings lists and accessibility.
    pub fn description(&self) -> String {
        match self {
            Self::Esc => "Escape".into(),
            Self::Tab => "Tab".into(),
            Self::ShiftTab => "Shift+Tab".into(),
            Self::Enter => "Enter".into(),
            Self::Backspace => "Backspace".into(),
            Self::Ctrl => "Ctrl modifier".into(),
            Self::Alt => "Alt modifier".into(),
            Self::Shift => "Shift modifier".into(),
            Self::Insert => "Insert".into(),
            Self::Delete => "Delete".into(),
            Self::Left => "Arrow left".into(),
            Self::Up => "Arrow up".into(),
            Self::Down => "Arrow down".into(),
            Self::Right => "Arrow right".into(),
            Self::Home => "Home".into(),
            Self::End => "End".into(),
            Self::PageUp => "Page up".into(),
            Self::PageDown => "Page down".into(),
            Self::F(n) => format!("Function key F{n}"),
            Self::Char(c) => format!("Character {c}"),
            Self::CtrlKey(c) => format!("Ctrl+{}", c.to_ascii_uppercase()),
            Self::AltKey(c) => format!("Alt+{c}"),
            Self::Macro { text, .. } => format!("Macro: {text}"),
            Self::Keyboard => "Show/hide keyboard".into(),
            Self::Joystick => "Show/hide joystick".into(),
            Self::Copy => "Copy screen text".into(),
            Self::Paste => "Paste clipboard".into(),
        }
    }

    /// Whether the key is one of the sticky modifiers.
    pub fn is_modifier(&self) -> bool {
        matches!(self, Self::Ctrl | Self::Alt | Self::Shift)
    }
}

/// Section of the key catalog shown in the keyboard settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyGroup {
    Special,
    Navigation,
    Symbols,
    Function,
    Ctrl,
    Alt,
    Actions,
}

const SYMBOLS: &str = "|/\\~-_:;$*&><=+#%^@!?.,'\"`()[]{}";

impl KeyGroup {
    /// Every group in display order.
    pub const ALL: [KeyGroup; 7] = [
        Self::Special,
        Self::Navigation,
        Self::Symbols,
        Self::Function,
        Self::Ctrl,
        Self::Alt,
        Self::Actions,
    ];

    /// Section heading.
    pub fn title(self) -> &'static str {
        match self {
            Self::Special => "Special keys",
            Self::Navigation => "Navigation",
            Self::Symbols => "Symbols",
            Self::Function => "Function keys",
            Self::Ctrl => "Ctrl combos",
            Self::Alt => "Alt combos",
            Self::Actions => "App actions",
        }
    }

    /// Every key of the group, in display order.
    pub fn keys(self) -> Vec<BarKey> {
        match self {
            Self::Special => vec![
                BarKey::Esc,
                BarKey::Tab,
                BarKey::ShiftTab,
                BarKey::Enter,
                BarKey::Backspace,
                BarKey::Ctrl,
                BarKey::Alt,
                BarKey::Shift,
                BarKey::Insert,
                BarKey::Delete,
            ],
            Self::Navigation => vec![
                BarKey::Left,
                BarKey::Up,
                BarKey::Down,
                BarKey::Right,
                BarKey::Home,
                BarKey::End,
                BarKey::PageUp,
                BarKey::PageDown,
            ],
            Self::Symbols => SYMBOLS.chars().map(BarKey::Char).collect(),
            Self::Function => (1..=12).map(BarKey::F).collect(),
            Self::Ctrl => ('a'..='z').map(BarKey::CtrlKey).collect(),
            Self::Alt => ('a'..='z').map(BarKey::AltKey).collect(),
            Self::Actions => vec![
                BarKey::Keyboard,
                BarKey::Joystick,
                BarKey::Copy,
                BarKey::Paste,
            ],
        }
    }
}

/// Built-in key layouts a user can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPreset {
    Default,
    Vim,
    Zellij,
    Minimal,
}

impl KeyPreset {
    /// Every preset in display order.
    pub const ALL: [KeyPreset; 4] = [Self::Default, Self::Vim, Self::Zellij, Self::Minimal];

    /// Name shown on the preset chip.
    pub fn title(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Vim => "Vim",
            Self::Zellij => "Zellij",
            Self::Minimal => "Minimal",
        }
    }

    /// The keys of the preset, in bar order.
    pub fn keys(self) -> Vec<BarKey> {
        use BarKey::{
            Alt, AltKey, Char, Copy, CtrlKey, Down, End, Enter, Esc, Home, Joystick, Keyboard,
            Left, PageDown, PageUp, Paste, Right, Shift, Tab, Up,
        };
        let chars = |s: &str| s.chars().map(Char).collect::<Vec<_>>();
        match self {
            Self::Default => {
                let mut keys = vec![
                    Keyboard,
                    Esc,
                    Tab,
                    BarKey::Ctrl,
                    Alt,
                    Shift,
                    Left,
                    Up,
                    Down,
                    Right,
                    Home,
                    End,
                    PageUp,
                    PageDown,
                    CtrlKey('c'),
                    CtrlKey('d'),
                    CtrlKey('z'),
                    CtrlKey('l'),
                    CtrlKey('r'),
                    CtrlKey('a'),
                ];
                keys.extend(chars("|/~-_:;$*&><\\"));
                keys.extend([Joystick, Copy, Paste]);
                keys
            }
            Self::Vim => {
                let mut keys = vec![Keyboard, Esc, Char(':'), Char('/'), BarKey::Ctrl];
                keys.extend(chars("hjkl"));
                keys.extend(chars("$^0"));
                keys.extend([CtrlKey('r'), CtrlKey('w'), CtrlKey('d'), CtrlKey('u')]);
                keys.extend([
                    BarKey::Macro { label: ":w".into(), text: ":w\\r".into() },
                    BarKey::Macro { label: ":q".into(), text: ":q\\r".into() },
                    BarKey::Macro { label: ":wq".into(), text: ":wq\\r".into() },
                ]);
                keys.extend([Tab, Joystick]);
                keys
            }
            Self::Zellij => vec![
                Keyboard,
                Esc,
                Enter,
                CtrlKey('g'),
                CtrlKey('p'),
                CtrlKey('t'),
                CtrlKey('n'),
                CtrlKey('s'),
                CtrlKey('o'),
                CtrlKey('q'),
                AltKey('n'),
                AltKey('h'),
                AltKey('j'),
                AltKey('k'),
                AltKey('l'),
                Left,
                Up,
                Down,
                Right,
                Tab,
                Joystick,
            ],
            Self::Minimal => vec![Keyboard, Esc, Tab, BarKey::Ctrl, Left, Down, Up, Right],
        }
    }
}

/// What a tap on the middle of the joystick sends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoystickTap {
    #[default]
    Enter,
    Tab,
    Escape,
    Nothing,
}

impl JoystickTap {
    /// Every choice in display order.
    pub const ALL: [JoystickTap; 4] = [Self::Enter, Self::Tab, Self::Escape, Self::Nothing];

    /// Name shown on the settings chip.
    pub fn title(self) -> &'static str {
        match self {
            Self::Enter => "Enter",
            Self::Tab => "Tab",
            Self::Escape => "Esc",
            Self::Nothing => "Nothing",
        }
    }

    /// The key a centre tap sends, if any.
    pub fn key(self) -> Option<BarKey> {
        match self {
            Self::Enter => Some(BarKey::Enter),
            Self::Tab => Some(BarKey::Tab),
            Self::Escape => Some(BarKey::Esc),
            Self::Nothing => None,
        }
    }
}

/// Smallest joystick diameter in points.
pub const JOYSTICK_MIN_SIZE: u16 = 88;
/// Largest joystick diameter in points.
pub const JOYSTICK_MAX_SIZE: u16 = 200;

/// Extra-key bar layout and floating joystick, persisted in the vault settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyboardSettings {
    /// Keys of the extra-key bar, left to right.
    pub keys: Vec<BarKey>,
    /// Whether the joystick floats over the terminal. On by default only where a finger drives it.
    pub joystick_enabled: bool,
    /// Joystick diameter in points.
    pub joystick_size: u16,
    /// Gap between the joystick and the right edge of the terminal area, in points.
    pub joystick_right: u16,
    /// Gap between the joystick and the bottom edge of the terminal area, in points.
    pub joystick_bottom: u16,
    /// What tapping the joystick's centre sends.
    pub joystick_tap: JoystickTap,
}

impl Default for KeyboardSettings {
    fn default() -> Self {
        Self {
            keys: KeyPreset::Default.keys(),
            joystick_enabled: cfg!(any(target_os = "android", target_os = "ios")),
            joystick_size: 128,
            joystick_right: 12,
            joystick_bottom: 12,
            joystick_tap: JoystickTap::Enter,
        }
    }
}

impl KeyboardSettings {
    /// Appends `key` unless a non-macro key is already on the bar.
    pub fn add(&mut self, key: BarKey) {
        if matches!(key, BarKey::Macro { .. }) || !self.keys.contains(&key) {
            self.keys.push(key);
        }
    }

    /// Removes the key at `index`.
    pub fn remove(&mut self, index: usize) {
        if index < self.keys.len() {
            self.keys.remove(index);
        }
    }

    /// Adds `key` when absent and removes it when present.
    pub fn toggle(&mut self, key: &BarKey) {
        match self.keys.iter().position(|k| k == key) {
            Some(i) => {
                self.keys.remove(i);
            }
            None => self.keys.push(key.clone()),
        }
    }

    /// Moves the key at `index` one place towards the start.
    pub fn move_up(&mut self, index: usize) {
        if index > 0 && index < self.keys.len() {
            self.keys.swap(index, index - 1);
        }
    }

    /// Moves the key at `index` one place towards the end.
    pub fn move_down(&mut self, index: usize) {
        if index + 1 < self.keys.len() {
            self.keys.swap(index, index + 1);
        }
    }

    /// Moves the key at `from` so it ends up at `to`.
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from < self.keys.len() && to < self.keys.len() && from != to {
            let key = self.keys.remove(from);
            self.keys.insert(to, key);
        }
    }

    /// Replaces the bar with a preset's keys.
    pub fn apply_preset(&mut self, preset: KeyPreset) {
        self.keys = preset.keys();
    }

    /// The preset the bar currently equals, if any.
    pub fn matching_preset(&self) -> Option<KeyPreset> {
        KeyPreset::ALL
            .into_iter()
            .find(|p| p.keys() == self.keys)
    }

    /// Joystick diameter kept inside the supported range.
    pub fn joystick_diameter(&self) -> u16 {
        self.joystick_size.clamp(JOYSTICK_MIN_SIZE, JOYSTICK_MAX_SIZE)
    }
}

/// Decodes the escapes of a macro key into the bytes it sends.
///
/// Supported: `\\`, `\n`, `\r`, `\t`, `\e` (escape), `\a`, `\b`, `\f`, `\v`, `\0`, `\xHH` and
/// `\u{H..}`. An unknown or malformed escape is kept as typed.
pub fn decode_macro_escapes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let push_char = |out: &mut Vec<u8>, c: char| {
        let mut buf = [0u8; 4];
        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    };
    while let Some(c) = chars.next() {
        if c != '\\' {
            push_char(&mut out, c);
            continue;
        }
        let Some(next) = chars.next() else {
            out.push(b'\\');
            break;
        };
        match next {
            '\\' => out.push(b'\\'),
            'n' => out.push(b'\n'),
            'r' => out.push(b'\r'),
            't' => out.push(b'\t'),
            'e' => out.push(0x1b),
            'a' => out.push(0x07),
            'b' => out.push(0x08),
            'f' => out.push(0x0c),
            'v' => out.push(0x0b),
            '0' => out.push(0),
            'x' => {
                let hex: String = chars.clone().take(2).collect();
                match u8::from_str_radix(&hex, 16) {
                    Ok(byte) if hex.len() == 2 => {
                        out.push(byte);
                        chars.next();
                        chars.next();
                    }
                    _ => out.extend_from_slice(b"\\x"),
                }
            }
            'u' if chars.peek() == Some(&'{') => {
                let body: String = chars.clone().skip(1).take_while(|c| *c != '}').collect();
                let decoded = u32::from_str_radix(&body, 16)
                    .ok()
                    .filter(|_| !body.is_empty())
                    .and_then(char::from_u32);
                let closed = chars.clone().nth(1 + body.chars().count()) == Some('}');
                match decoded {
                    Some(ch) if closed => {
                        push_char(&mut out, ch);
                        for _ in 0..body.chars().count() + 2 {
                            chars.next();
                        }
                    }
                    _ => out.extend_from_slice(b"\\u"),
                }
            }
            other => {
                out.push(b'\\');
                push_char(&mut out, other);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod tests;
