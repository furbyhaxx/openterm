const MAX_SPECIAL_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DemuxChunk {
    /// Contiguous bytes that pass straight to `alacritty_terminal`.
    Ansi(Vec<u8>),
    /// Kitty graphics APC payload (after `ESC _ G`, before `ESC \`).
    KittyApc(String),
    /// Sixel DCS body (including leading params and `q`, without `ESC P` / `ESC \`).
    SixelDcs(Vec<u8>),
    /// OSC 1337 body (after `ESC ] 1337 ;`, before `BEL` or `ESC \`).
    Osc1337(String),
    /// OSC 52 clipboard command (`<selection>;<base64-or-?>`).
    Osc52(String),
    /// OSC 7 working directory URI (`file://host/path`).
    Osc7(String),
    /// OSC 133 shell integration mark (`A`, `B`, `C`, `D;<code>`).
    Osc133(String),
}

#[derive(Clone, Debug)]
enum State {
    Ground,
    Esc,
    ApcStart,
    KittyCollect { prev_esc: bool },
    DcsCollect { prev_esc: bool },
    OscPrefix,
    OscCollect { code: u16, prev_esc: bool },
}

/// Streaming zero-overhead escape demuxer that splits Kitty/Sixel/iTerm2/OSC52/OSC7/OSC133
/// out of a byte stream while leaving every other VT/xterm sequence untouched.
pub struct EscapeDemuxer {
    state: State,
    buf: Vec<u8>,
    prefix_buf: Vec<u8>,
}

impl Default for EscapeDemuxer {
    fn default() -> Self {
        Self::new()
    }
}

impl EscapeDemuxer {
    pub fn new() -> Self {
        Self {
            state: State::Ground,
            buf: Vec::new(),
            prefix_buf: Vec::new(),
        }
    }

    pub fn feed(&mut self, input: &[u8]) -> Vec<DemuxChunk> {
        let mut out = Vec::new();
        let mut ansi = Vec::new();
        let mut i = 0;

        while i < input.len() {
            match self.state {
                State::Ground => {
                    match memchr::memchr(0x1b, &input[i..]) {
                        Some(rel) => {
                            if rel > 0 {
                                ansi.extend_from_slice(&input[i..i + rel]);
                            }
                            i += rel + 1;
                            self.state = State::Esc;
                        }
                        None => {
                            ansi.extend_from_slice(&input[i..]);
                            break;
                        }
                    }
                }
                State::Esc => {
                    let b = input[i];
                    i += 1;
                    match b {
                        b'_' => {
                            self.state = State::ApcStart;
                            self.buf.clear();
                        }
                        b'P' => {
                            self.state = State::DcsCollect { prev_esc: false };
                            self.buf.clear();
                        }
                        b']' => {
                            self.state = State::OscPrefix;
                            self.prefix_buf.clear();
                            self.buf.clear();
                        }
                        other => {
                            ansi.push(0x1b);
                            ansi.push(other);
                            self.state = State::Ground;
                        }
                    }
                }
                State::ApcStart => {
                    let b = input[i];
                    i += 1;
                    if b == b'G' {
                        if !ansi.is_empty() {
                            out.push(DemuxChunk::Ansi(std::mem::take(&mut ansi)));
                        }
                        self.state = State::KittyCollect { prev_esc: false };
                        self.buf.clear();
                    } else {
                        ansi.push(0x1b);
                        ansi.push(b'_');
                        ansi.push(b);
                        self.state = State::Ground;
                    }
                }
                State::KittyCollect { prev_esc } => {
                    let b = input[i];
                    i += 1;
                    if prev_esc && b == b'\\' {
                        let s = String::from_utf8_lossy(&self.buf).into_owned();
                        self.buf.clear();
                        self.state = State::Ground;
                        out.push(DemuxChunk::KittyApc(s));
                    } else if prev_esc {
                        if self.buf.len() + 2 <= MAX_SPECIAL_BYTES {
                            self.buf.push(0x1b);
                            self.buf.push(b);
                        }
                        self.state = State::KittyCollect { prev_esc: b == 0x1b };
                    } else if b == 0x1b {
                        self.state = State::KittyCollect { prev_esc: true };
                    } else if self.buf.len() < MAX_SPECIAL_BYTES {
                        self.buf.push(b);
                    }
                }
                State::DcsCollect { prev_esc } => {
                    let b = input[i];
                    i += 1;
                    if prev_esc && b == b'\\' {
                        let body = std::mem::take(&mut self.buf);
                        self.state = State::Ground;
                        if is_sixel_dcs(&body) {
                            if !ansi.is_empty() {
                                out.push(DemuxChunk::Ansi(std::mem::take(&mut ansi)));
                            }
                            out.push(DemuxChunk::SixelDcs(body));
                        } else {
                            ansi.extend_from_slice(b"\x1bP");
                            ansi.extend_from_slice(&body);
                            ansi.extend_from_slice(b"\x1b\\");
                        }
                    } else if prev_esc {
                        if self.buf.len() + 2 <= MAX_SPECIAL_BYTES {
                            self.buf.push(0x1b);
                            self.buf.push(b);
                        }
                        self.state = State::DcsCollect { prev_esc: b == 0x1b };
                    } else if b == 0x1b {
                        self.state = State::DcsCollect { prev_esc: true };
                    } else if self.buf.len() < MAX_SPECIAL_BYTES {
                        self.buf.push(b);
                    }
                }
                State::OscPrefix => {
                    let b = input[i];
                    i += 1;
                    if b.is_ascii_digit() && self.prefix_buf.len() < 6 {
                        self.prefix_buf.push(b);
                    } else if b == b';' {
                        let code = std::str::from_utf8(&self.prefix_buf)
                            .ok()
                            .and_then(|s| s.parse::<u16>().ok())
                            .unwrap_or(u16::MAX);
                        if matches!(code, 7 | 52 | 133 | 1337) {
                            if !ansi.is_empty() {
                                out.push(DemuxChunk::Ansi(std::mem::take(&mut ansi)));
                            }
                            self.buf.clear();
                            self.state = State::OscCollect {
                                code,
                                prev_esc: false,
                            };
                        } else {
                            ansi.extend_from_slice(b"\x1b]");
                            ansi.extend_from_slice(&self.prefix_buf);
                            ansi.push(b';');
                            self.state = State::Ground;
                        }
                    } else {
                        ansi.extend_from_slice(b"\x1b]");
                        ansi.extend_from_slice(&self.prefix_buf);
                        ansi.push(b);
                        self.state = State::Ground;
                    }
                }
                State::OscCollect { code, prev_esc } => {
                    let b = input[i];
                    i += 1;
                    let finished = b == 0x07 || (prev_esc && b == b'\\');
                    if finished {
                        let payload = String::from_utf8_lossy(&self.buf).into_owned();
                        self.buf.clear();
                        self.state = State::Ground;
                        match code {
                            7 => out.push(DemuxChunk::Osc7(payload)),
                            52 => out.push(DemuxChunk::Osc52(payload)),
                            133 => out.push(DemuxChunk::Osc133(payload)),
                            1337 => out.push(DemuxChunk::Osc1337(payload)),
                            _ => {}
                        }
                    } else if prev_esc {
                        if self.buf.len() + 2 <= MAX_SPECIAL_BYTES {
                            self.buf.push(0x1b);
                            self.buf.push(b);
                        }
                        self.state = State::OscCollect {
                            code,
                            prev_esc: b == 0x1b,
                        };
                    } else if b == 0x1b {
                        self.state = State::OscCollect {
                            code,
                            prev_esc: true,
                        };
                    } else if self.buf.len() < MAX_SPECIAL_BYTES {
                        self.buf.push(b);
                    }
                }
            }
        }

        if !ansi.is_empty() {
            out.push(DemuxChunk::Ansi(ansi));
        }
        out
    }
}

fn is_sixel_dcs(body: &[u8]) -> bool {
    let mut idx = 0;
    while idx < body.len() {
        let b = body[idx];
        if b.is_ascii_digit() || b == b';' {
            idx += 1;
            continue;
        }
        return b == b'q';
    }
    false
}
