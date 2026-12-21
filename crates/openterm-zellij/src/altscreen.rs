/// Longest partial escape sequence kept between two chunks of PTY output.
const MAX_CARRY: usize = 24;

/// Spots alternate-screen switches (`ESC [ ? 1049 h` and its `l` twin) in PTY output.
///
/// A full-screen client such as Zellij enters the alternate screen when it starts and leaves
/// it when it detaches or exits, which is the cheapest signal that the attached session may
/// have changed.
#[derive(Clone, Debug, Default)]
pub struct AltScreenScanner {
    carry: Vec<u8>,
}

impl AltScreenScanner {
    /// Scans one chunk and returns the last switch in it: `Some(true)` entered, `Some(false)` left.
    pub fn scan(&mut self, chunk: &[u8]) -> Option<bool> {
        let mut joined;
        let bytes: &[u8] = if self.carry.is_empty() {
            chunk
        } else {
            joined = std::mem::take(&mut self.carry);
            joined.extend_from_slice(chunk);
            &joined
        };

        let mut result = None;
        let mut at = 0;
        while let Some(esc) = bytes[at..].iter().position(|&b| b == 0x1b) {
            let start = at + esc;
            match csi_private_mode(&bytes[start..]) {
                Csi::Mode { enable, alt, len } => {
                    if alt {
                        result = Some(enable);
                    }
                    at = start + len;
                }
                Csi::Incomplete => {
                    if bytes.len() - start <= MAX_CARRY {
                        self.carry = bytes[start..].to_vec();
                    }
                    break;
                }
                Csi::Other => at = start + 1,
            }
        }
        result
    }
}

enum Csi {
    Mode { enable: bool, alt: bool, len: usize },
    Incomplete,
    Other,
}

/// Reads `ESC [ ? <params> h|l` at the start of `bytes`.
fn csi_private_mode(bytes: &[u8]) -> Csi {
    const PREFIX: &[u8] = b"\x1b[?";
    let have = bytes.len().min(PREFIX.len());
    if bytes[..have] != PREFIX[..have] {
        return Csi::Other;
    }
    if bytes.len() < PREFIX.len() {
        return Csi::Incomplete;
    }
    let mut alt = false;
    let mut param = 0u32;
    for (i, &b) in bytes.iter().enumerate().skip(PREFIX.len()) {
        match b {
            b'0'..=b'9' => param = param.saturating_mul(10).saturating_add(u32::from(b - b'0')),
            b';' => {
                alt |= is_alt_screen(param);
                param = 0;
            }
            b'h' | b'l' => {
                alt |= is_alt_screen(param);
                return Csi::Mode {
                    enable: b == b'h',
                    alt,
                    len: i + 1,
                };
            }
            _ => return Csi::Other,
        }
    }
    Csi::Incomplete
}

fn is_alt_screen(mode: u32) -> bool {
    matches!(mode, 47 | 1047 | 1049)
}
