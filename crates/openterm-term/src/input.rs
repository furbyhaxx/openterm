#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyModState {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub locked_ctrl: bool,
    pub locked_alt: bool,
    pub locked_shift: bool,
}

impl KeyModState {
    pub fn ctrl_active(self) -> bool {
        self.ctrl || self.locked_ctrl
    }
    pub fn alt_active(self) -> bool {
        self.alt || self.locked_alt
    }
    pub fn shift_active(self) -> bool {
        self.shift || self.locked_shift
    }
    pub fn consume_oneshot(&mut self) {
        self.ctrl = false;
        self.alt = false;
        self.shift = false;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraKey {
    Esc,
    Tab,
    ShiftTab,
    Ctrl,
    Alt,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F(u8),
    Char(char),
    CtrlC,
    CtrlD,
    CtrlZ,
    CtrlL,
    CtrlR,
    CtrlA,
    CtrlE,
}

impl ExtraKey {
    pub fn label(self) -> String {
        match self {
            Self::Esc => "ESC".into(),
            Self::Tab => "TAB".into(),
            Self::ShiftTab => "S-TAB".into(),
            Self::Ctrl => "CTRL".into(),
            Self::Alt => "ALT".into(),
            Self::Up => "▲".into(),
            Self::Down => "▼".into(),
            Self::Left => "◄".into(),
            Self::Right => "►".into(),
            Self::Home => "HOME".into(),
            Self::End => "END".into(),
            Self::PageUp => "PGUP".into(),
            Self::PageDown => "PGDN".into(),
            Self::Insert => "INS".into(),
            Self::Delete => "DEL".into(),
            Self::F(n) => format!("F{n}"),
            Self::Char(c) => c.to_string(),
            Self::CtrlC => "^C".into(),
            Self::CtrlD => "^D".into(),
            Self::CtrlZ => "^Z".into(),
            Self::CtrlL => "^L".into(),
            Self::CtrlR => "^R".into(),
            Self::CtrlA => "^A".into(),
            Self::CtrlE => "^E".into(),
        }
    }
}

pub fn encode_key_bytes(key: ExtraKey, mods: KeyModState, app_cursor: bool) -> Vec<u8> {
    let mod_code = 1
        + u8::from(mods.shift_active())
        + 2 * u8::from(mods.alt_active())
        + 4 * u8::from(mods.ctrl_active());

    let cursor = |final_byte: char| -> Vec<u8> {
        if mod_code > 1 {
            format!("\x1b[1;{mod_code}{final_byte}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{final_byte}").into_bytes()
        } else {
            format!("\x1b[{final_byte}").into_bytes()
        }
    };

    let tilde = |code: u8| -> Vec<u8> {
        if mod_code > 1 {
            format!("\x1b[{code};{mod_code}~").into_bytes()
        } else {
            format!("\x1b[{code}~").into_bytes()
        }
    };

    match key {
        ExtraKey::Esc => b"\x1b".to_vec(),
        ExtraKey::Tab => {
            if mods.shift_active() {
                b"\x1b[Z".to_vec()
            } else if mods.alt_active() {
                b"\x1b\t".to_vec()
            } else {
                b"\t".to_vec()
            }
        }
        ExtraKey::ShiftTab => b"\x1b[Z".to_vec(),
        ExtraKey::Ctrl | ExtraKey::Alt => Vec::new(),
        ExtraKey::Up => cursor('A'),
        ExtraKey::Down => cursor('B'),
        ExtraKey::Right => cursor('C'),
        ExtraKey::Left => cursor('D'),
        ExtraKey::Home => cursor('H'),
        ExtraKey::End => cursor('F'),
        ExtraKey::Insert => tilde(2),
        ExtraKey::Delete => tilde(3),
        ExtraKey::PageUp => tilde(5),
        ExtraKey::PageDown => tilde(6),
        ExtraKey::F(1) => b"\x1bOP".to_vec(),
        ExtraKey::F(2) => b"\x1bOQ".to_vec(),
        ExtraKey::F(3) => b"\x1bOR".to_vec(),
        ExtraKey::F(4) => b"\x1bOS".to_vec(),
        ExtraKey::F(5) => tilde(15),
        ExtraKey::F(6) => tilde(17),
        ExtraKey::F(7) => tilde(18),
        ExtraKey::F(8) => tilde(19),
        ExtraKey::F(9) => tilde(20),
        ExtraKey::F(10) => tilde(21),
        ExtraKey::F(11) => tilde(23),
        ExtraKey::F(12) => tilde(24),
        ExtraKey::F(_) => Vec::new(),
        ExtraKey::CtrlC => vec![0x03],
        ExtraKey::CtrlD => vec![0x04],
        ExtraKey::CtrlZ => vec![0x1a],
        ExtraKey::CtrlL => vec![0x0c],
        ExtraKey::CtrlR => vec![0x12],
        ExtraKey::CtrlA => vec![0x01],
        ExtraKey::CtrlE => vec![0x05],
        ExtraKey::Char(ch) => encode_text_char(ch, mods),
    }
}

pub fn encode_text_char(ch: char, mods: KeyModState) -> Vec<u8> {
    let mut out = Vec::with_capacity(6);
    if mods.alt_active() {
        out.push(0x1b);
    }
    if mods.ctrl_active()
        && let Some(c) = ctrl_byte(ch) {
            out.push(c);
            return out;
        }
    let ch = if mods.shift_active() {
        ch.to_ascii_uppercase()
    } else {
        ch
    };
    let mut buf = [0u8; 4];
    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
    out
}

fn ctrl_byte(ch: char) -> Option<u8> {
    match ch.to_ascii_uppercase() {
        '@' | ' ' | '2' => Some(0),
        'A'..='Z' => Some((ch.to_ascii_uppercase() as u8) - b'A' + 1),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '7' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

/// Encodes clipboard paste safely: the bracketed-paste markers inside the text are removed in
/// both modes, and a bracketed paste also loses every escape character, so the text cannot end
/// the paste early and run what follows as typed commands.
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    let cleaned = text.replace("\x1b[200~", "").replace("\x1b[201~", "");
    if !bracketed {
        return cleaned.into_bytes();
    }
    let sanitized = cleaned.replace('\x1b', "");
    let mut out = Vec::with_capacity(sanitized.len() + 12);
    out.extend_from_slice(b"\x1b[200~");
    out.extend_from_slice(sanitized.as_bytes());
    out.extend_from_slice(b"\x1b[201~");
    out
}

pub fn encode_focus(focused: bool, focus_reporting: bool) -> Vec<u8> {
    if !focus_reporting {
        return Vec::new();
    }
    if focused {
        b"\x1b[I".to_vec()
    } else {
        b"\x1b[O".to_vec()
    }
}

/// Encodes an SGR 1006 mouse event (1-based `col`, `row`).
pub fn encode_mouse_sgr(button: u8, col_0: u16, row_0: u16, pressed: bool) -> Vec<u8> {
    let suffix = if pressed { 'M' } else { 'm' };
    format!("\x1b[<{button};{};{}{suffix}", col_0 + 1, row_0 + 1).into_bytes()
}
