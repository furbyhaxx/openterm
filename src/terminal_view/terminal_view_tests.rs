use hobel::test::TestApp;
use hobel::{Color, Ime, Key, TouchPhase};
use openterm_ssh::SshCommand;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::box_drawing::{is_vector_glyph, paint};
use super::input::edit_bytes;
use super::view_state::Selection;
use crate::state::{ConnectionStatus, State, TerminalSession};
use openterm_term::KeyModState;

struct Rig {
    app: TestApp<State>,
    sent: mpsc::Receiver<SshCommand>,
    id: Uuid,
}

fn rig() -> Rig {
    let mut app = TestApp::from_app(crate::build_app());
    app.runtime_mut().set_touch_controls(true);
    let id = Uuid::new_v4();
    let (tx, sent) = mpsc::channel(256);
    let mut sess = TerminalSession::new(id, None, "box".into(), "box:22".into(), 80, 24, 500);
    sess.status = ConnectionStatus::Connected;
    sess.cmd_tx = Some(tx);
    let state = app.state_mut();
    state.demo_scene = true;
    state.sessions.push(sess);
    state.active_session = Some(id);
    app.settle();
    Rig { app, sent, id }
}

impl Rig {
    fn session(&self) -> &TerminalSession {
        self.app.state().sessions.iter().find(|s| s.id == self.id).unwrap()
    }

    fn grid_center(&self) -> (f32, f32) {
        let r = self.app.key(&format!("term-grid/{}", self.id)).rect;
        (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
    }

    /// Everything the session wrote to its PTY so far: typed bytes and the last resize.
    fn drain(&mut self) -> (Vec<u8>, Option<(u32, u32)>) {
        let (mut typed, mut size) = (Vec::new(), None);
        while let Ok(cmd) = self.sent.try_recv() {
            match cmd {
                SshCommand::Input(bytes) => typed.extend(bytes),
                SshCommand::Resize { cols, rows } => size = Some((cols, rows)),
                _ => {}
            }
        }
        (typed, size)
    }

    fn has_ime_caret(&self) -> bool {
        self.app.find_key(&format!("term-ime/{}", self.id)).is_some()
    }
}

#[test]
fn tapping_the_terminal_raises_the_keyboard_caret() {
    let mut rig = rig();
    assert!(!rig.has_ime_caret(), "no keyboard before a tap");
    let (x, y) = rig.grid_center();
    rig.app.tap_point(x, y);
    rig.app.settle();
    assert!(rig.app.state().soft_keyboard);
    assert!(rig.has_ime_caret(), "the drawn cursor carries the input method");
    let (typed, _) = rig.drain();
    assert!(typed.is_empty(), "a tap is not a mouse click unless the program asked for the mouse");
}

#[test]
fn soft_keyboard_text_reaches_the_pty_once() {
    let mut rig = rig();
    let (x, y) = rig.grid_center();
    rig.app.tap_point(x, y);
    rig.app.settle();
    rig.drain();

    rig.app.press_key(Key::Text("l".into()));
    let rt = rig.app.runtime_mut();
    rt.ime(Ime::Preedit("s".into(), None, Vec::new()));
    rt.ime(Ime::Preedit("sh".into(), None, Vec::new()));
    rt.ime(Ime::Commit("sh".into()));
    rig.app.press_key(Key::Enter);
    let (typed, _) = rig.drain();
    assert_eq!(String::from_utf8_lossy(&typed), "lsh\r");
}

#[test]
fn typing_reaches_the_terminal_after_a_click_on_a_button_around_it() {
    let mut rig = rig();
    rig.app.runtime_mut().set_touch_controls(false);
    rig.app.settle();
    for button in ["term-tools", "term-tools"] {
        rig.app.tap_key(button);
        rig.app.settle();
        rig.drain();
        rig.app.type_text("ls ");
        rig.app.press_key(Key::Enter);
        assert_eq!(rig.drain().0, b"ls \r");
    }
}

#[test]
fn escape_belongs_to_the_program_and_back_to_the_app() {
    let mut rig = rig();
    rig.app.settle();
    rig.drain();
    rig.app.press_key(Key::Escape);
    assert_eq!(rig.drain().0, b"\x1b", "also at a plain prompt, where it clears or edits the line");
    rig.app.press_back();
    assert!(rig.drain().0.is_empty());
}

#[test]
fn closing_the_keyboard_drops_the_caret() {
    let mut rig = rig();
    let (x, y) = rig.grid_center();
    rig.app.tap_point(x, y);
    rig.app.settle();
    rig.app.set_keyboard_inset(300.0);
    rig.app.settle();
    assert!(rig.app.state().soft_keyboard, "the keyboard is up");
    rig.app.set_keyboard_inset(0.0);
    rig.app.settle();
    assert!(!rig.app.state().soft_keyboard, "the inset fell back to zero: the user closed it");
    assert!(!rig.has_ime_caret());
}

#[test]
fn pinch_changes_the_font_size_and_the_pty_columns() {
    let mut rig = rig();
    let before = rig.session().term.cols();
    rig.drain();
    let (x, y) = rig.grid_center();
    let rt = rig.app.runtime_mut();
    rt.touch(1, TouchPhase::Started, x - 40.0, y, 0.0);
    rt.touch(2, TouchPhase::Started, x + 40.0, y, 0.01);
    for step in 1..=10 {
        let spread = 40.0 + 12.0 * step as f32;
        let t = 0.02 + 0.01 * step as f64;
        rt.touch(1, TouchPhase::Moved, x - spread, y, t);
        rt.touch(2, TouchPhase::Moved, x + spread, y, t);
    }
    rt.touch(2, TouchPhase::Ended, x + 160.0, y, 0.2);
    rt.touch(1, TouchPhase::Ended, x - 160.0, y, 0.21);
    rig.app.settle();

    let size = rig.session().font_size.expect("the pinch sets the session font size");
    assert!(size > 13, "spreading fingers zooms in: {size}");
    assert!(rig.session().term.cols() < before, "bigger cells, fewer columns");
    rig.app.advance(0.2);
    let (_, resized) = rig.drain();
    assert_eq!(resized.map(|r| r.0 as u16), Some(rig.session().term.cols()), "the PTY heard the new width");
}

#[test]
fn pinch_respects_the_setting() {
    let mut rig = rig();
    rig.app.state_mut().vault.settings.pinch_zoom = false;
    rig.app.settle();
    let (x, y) = rig.grid_center();
    let rt = rig.app.runtime_mut();
    rt.touch(1, TouchPhase::Started, x - 40.0, y, 0.0);
    rt.touch(2, TouchPhase::Started, x + 40.0, y, 0.01);
    rt.touch(1, TouchPhase::Moved, x - 150.0, y, 0.1);
    rt.touch(2, TouchPhase::Moved, x + 150.0, y, 0.1);
    rt.touch(2, TouchPhase::Ended, x + 150.0, y, 0.2);
    rt.touch(1, TouchPhase::Ended, x - 150.0, y, 0.21);
    rig.app.settle();
    assert_eq!(rig.session().font_size, None);
}

fn swipe_down(rig: &mut Rig, travel: f32) {
    let (x, y) = rig.grid_center();
    let rt = rig.app.runtime_mut();
    rt.touch(1, TouchPhase::Started, x, y - travel / 2.0, 0.0);
    for step in 1..=10 {
        rt.touch(1, TouchPhase::Moved, x, y - travel / 2.0 + travel * step as f32 / 10.0, 0.01 * step as f64);
    }
    rt.touch(1, TouchPhase::Ended, x, y + travel / 2.0, 0.11);
    rig.app.settle();
}

#[test]
fn a_finger_drag_scrolls_the_scrollback() {
    let mut rig = rig();
    let lines: String = (0..200).map(|n| format!("line {n}\r\n")).collect();
    rig.app.state_mut().sessions[0].term.feed(lines.as_bytes());
    rig.app.settle();
    rig.drain();
    assert_eq!(rig.session().term.display_offset(), 0);
    swipe_down(&mut rig, 200.0);
    assert!(rig.session().term.display_offset() > 5, "dragging down shows older lines");
    let (typed, _) = rig.drain();
    assert!(typed.is_empty(), "scrolling the scrollback sends nothing to the shell");
    assert!(rig.session().view.selection.is_none(), "a finger drag scrolls, it does not select");
}

#[test]
fn a_finger_drag_in_a_full_screen_program_sends_arrow_keys() {
    let mut rig = rig();
    rig.app.state_mut().sessions[0].term.feed(b"\x1b[?1049h\x1b[?1007h");
    rig.app.settle();
    rig.drain();
    swipe_down(&mut rig, 120.0);
    let (typed, _) = rig.drain();
    assert!(!typed.is_empty() && typed.chunks(3).all(|c| c == b"\x1b[A"), "wheel up is Up arrow: {typed:?}");
}

#[test]
fn programs_that_read_the_mouse_get_wheel_events_and_clicks_not_scrolling() {
    let mut rig = rig();
    rig.app.state_mut().sessions[0].term.feed(b"\x1b[?1000h\x1b[?1006h");
    rig.app.settle();
    rig.drain();
    swipe_down(&mut rig, 120.0);
    let (typed, _) = rig.drain();
    assert!(String::from_utf8_lossy(&typed).contains("\x1b[<64;"), "wheel up reported: {typed:?}");
    assert_eq!(rig.session().term.display_offset(), 0);

    let (x, y) = rig.grid_center();
    rig.app.tap_point(x, y);
    let (typed, _) = rig.drain();
    let text = String::from_utf8_lossy(&typed).into_owned();
    assert!(text.contains("\x1b[<0;") && text.contains('M') && text.contains('m'), "a tap clicks: {text:?}");
}

#[test]
fn double_tap_types_tab_when_enabled() {
    let mut rig = rig();
    let (x, y) = rig.grid_center();
    rig.app.tap_point(x, y);
    rig.app.tap_point(x, y);
    let (typed, _) = rig.drain();
    assert_eq!(typed, b"\t");
}

#[test]
fn long_press_selects_a_word_and_offers_copy() {
    let mut rig = rig();
    let id = rig.id;
    rig.app.state_mut().sessions[0].term.feed(b"alpha beta");
    rig.app.settle();
    let r = rig.app.key(&format!("term-grid/{id}")).rect;
    let cell_w = r[2] / f32::from(rig.session().term.cols());
    let (x, y) = (r[0] + cell_w * 7.5, r[1] + 4.0);
    let rt = rig.app.runtime_mut();
    rt.touch(1, TouchPhase::Started, x, y, 0.0);
    rig.app.advance(0.8);
    rig.app.runtime_mut().touch(1, TouchPhase::Ended, x, y, 0.8);
    rig.app.settle();
    let sel = rig.session().view.selection.expect("a long press selects the word under it");
    assert_eq!(super::selection::selected_text(&rig.session().term, sel), "beta");
    assert!(rig.app.find_key(&format!("term-copy/{id}")).is_some(), "the Copy popup shows");
}

#[test]
fn keyboard_edits_turn_what_the_shell_has_into_what_the_keyboard_wants() {
    let none = KeyModState::default();
    assert_eq!(edit_bytes("", "ls", none, false).0, b"ls");
    assert_eq!(edit_bytes("teh", "the ", none, false).0, b"\x7f\x7fhe ");
    assert_eq!(edit_bytes("ls", "", none, false).0, b"\x7f\x7f");
    assert_eq!(edit_bytes("", "a\nb", none, false).0, b"a\rb");
    let ctrl = KeyModState { ctrl: true, ..none };
    assert_eq!(edit_bytes("", "c", ctrl, false), (vec![0x03], true));
    let shift = KeyModState { shift: true, ..none };
    assert_eq!(edit_bytes("", "c", shift, false), (b"C".to_vec(), true));
    assert_eq!(edit_bytes("", "cd", ctrl, false), (b"cd".to_vec(), false), "only a lone character takes a modifier");
}

#[test]
fn selection_reports_the_columns_on_each_row() {
    let sel = Selection { anchor: (5, 10), head: (3, 4) };
    assert_eq!(sel.columns_on(2, 80), None);
    assert_eq!(sel.columns_on(3, 80), Some((4, 79)));
    assert_eq!(sel.columns_on(4, 80), Some((0, 79)));
    assert_eq!(sel.columns_on(5, 80), Some((0, 10)));
}

const CELL_H: f32 = 17.0;
const INK: Color = Color::WHITE;

fn rects(ch: char, x0: f32, x1: f32) -> Vec<[f32; 4]> {
    let shape = paint(hobel::Shape::new(), ch, x0, x1, CELL_H, INK);
    shape
        .ops
        .iter()
        .filter_map(|op| match op {
            hobel::shape::Op::Rect { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn box_lines_span_the_cell_so_neighbours_join_without_gaps() {
    let (a, b) = (rects('─', 0.0, 7.8), rects('─', 7.8, 15.6));
    assert_eq!(a.len(), 1);
    assert_eq!((a[0][0], a[0][0] + a[0][2]), (0.0, 7.8), "reaches both cell edges exactly");
    assert_eq!(b[0][0], a[0][0] + a[0][2], "the next cell starts where this one ends");
    assert_eq!(a[0][1], b[0][1], "the line sits at the same height in both");

    let v = rects('│', 0.0, 7.8);
    assert!(v[0][1] <= 0.0 && v[0][1] + v[0][3] >= CELL_H, "vertical lines reach the row edges and overlap the next row");
}

#[test]
fn box_corners_and_crosses_meet_at_the_cell_centre() {
    let corner = rects('┌', 0.0, 8.0);
    assert_eq!(corner.len(), 2, "one arm right, one down");
    let cross = rects('┼', 0.0, 8.0);
    assert_eq!(cross.len(), 2, "four light arms draw as one horizontal and one vertical bar");
    let heavy = rects('╋', 0.0, 8.0);
    assert!(heavy.iter().all(|r| r[2].min(r[3]) > cross[0][2].min(cross[0][3])), "heavy arms are thicker");
    assert_eq!(rects('═', 0.0, 8.0).len(), 2, "double lines are two strokes");
    assert_eq!(rects('╬', 0.0, 8.0).len(), 8, "a double cross is eight half strokes");
}

#[test]
fn every_box_block_and_powerline_glyph_draws_something() {
    for code in (0x2500u32..=0x259F).chain(0xE0B0..=0xE0B7) {
        let ch = char::from_u32(code).unwrap();
        assert!(is_vector_glyph(ch));
        let shape = paint(hobel::Shape::new(), ch, 0.0, 8.0, CELL_H, INK);
        assert!(!shape.is_empty(), "U+{code:04X} drew nothing");
    }
    assert!(!is_vector_glyph('a') && !is_vector_glyph('\u{E0A0}'));
}

#[test]
fn block_elements_cover_exactly_their_fraction_of_the_cell() {
    let full = rects('█', 0.0, 8.0)[0];
    assert!(full[1] <= 0.0 && full[1] + full[3] >= CELL_H && (full[0], full[2]) == (0.0, 8.0));
    let upper = rects('▀', 0.0, 8.0)[0];
    assert_eq!(upper[1] + upper[3], (CELL_H / 2.0).round(), "the upper half ends at the middle");
    let lower = rects('▄', 0.0, 8.0)[0];
    assert_eq!(lower[1], (CELL_H / 2.0).round(), "the lower half starts at the middle");
    assert!(lower[1] + lower[3] >= CELL_H, "and reaches the row's bottom edge");
    assert_eq!(rects('▙', 0.0, 8.0).len(), 3, "three quadrants");
}

#[test]
fn opening_the_tools_fits_the_screen_at_once_and_tells_the_program_once() {
    let mut rig = rig();
    rig.drain();
    let before = rig.session().term.rows();
    rig.app.tap_key("term-tools");
    for _ in 0..3 {
        rig.app.tick();
    }
    let rows = rig.session().term.rows();
    assert!(rows < before - 10, "{rows} rows still do not fit above the panel");
    let mut told = Vec::new();
    rig.app.advance(0.5);
    while let Ok(cmd) = rig.sent.try_recv() {
        if let SshCommand::Resize { rows, .. } = cmd {
            told.push(rows);
        }
    }
    assert_eq!(told, [u32::from(rows)]);
}
