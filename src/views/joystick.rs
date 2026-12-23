//! Floating joystick over the terminal: drag the thumb to send arrow keys that repeat faster the
//! further it is pushed, tap the middle for Enter, drag the grip to move the whole control.

use hobel::machine::{Attempt, Effects, Seq};
use hobel::{col, el, icon, row, Drag, El, Phase, Tx};
use hobel_kit::glyphs;
use openterm_core::BarKey;
use uuid::Uuid;

use crate::state::{State, TerminalSession};
use crate::theme::Palette;

/// Fraction of the stick's radius the thumb must leave before an arrow fires.
const DEAD_ZONE: f32 = 0.28;
/// Seconds between arrows right outside the dead zone.
const SLOW_REPEAT: f64 = 0.38;
/// Seconds between arrows at full deflection.
const FAST_REPEAT: f64 = 0.035;
/// No repeat setting makes arrows come faster than this, in seconds.
const MIN_REPEAT: f64 = 0.02;
/// A touch that moves less than this many points and ends within [`TAP_MAX_SECS`] is a tap.
const TAP_TRAVEL: f32 = 10.0;
const TAP_MAX_SECS: f64 = 0.6;
/// Share of the diameter the thumb takes.
const THUMB_SHARE: f32 = 0.42;
const HANDLE_W: f32 = 56.0;
const HANDLE_H: f32 = 20.0;
const HANDLE_GAP: f32 = 6.0;
/// Hit strips that approximate the round stick, so its square bounding box does not eat taps.
const STRIPS: usize = 14;
const MIN_DIAMETER: f32 = 72.0;
const EDGE_GAP: f32 = 6.0;

/// One of the four arrow keys a stick direction maps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

impl Arrow {
    /// The bar key this arrow sends.
    pub fn key(self) -> BarKey {
        match self {
            Self::Up => BarKey::Up,
            Self::Down => BarKey::Down,
            Self::Left => BarKey::Left,
            Self::Right => BarKey::Right,
        }
    }

    fn horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// The direction and strength (0 at the dead-zone edge, 1 at the rim) of a thumb `dx`, `dy`
/// points from the centre of a stick of `radius`. `prev` makes a direction sticky near the
/// diagonals so the stick does not flicker between two arrows.
pub fn read_stick(prev: Option<Arrow>, dx: f32, dy: f32, radius: f32) -> Option<(Arrow, f32)> {
    let dist = dx.hypot(dy);
    let dead = radius * DEAD_ZONE;
    if dist <= dead {
        return None;
    }
    let strength = ((dist - dead) / (radius - dead).max(1.0)).clamp(0.0, 1.0);
    let horizontal = match prev {
        Some(p) if p.horizontal() => dx.abs() >= dy.abs() * 0.7,
        Some(_) => dx.abs() > dy.abs() * 1.4,
        None => dx.abs() > dy.abs(),
    };
    let arrow = match (horizontal, dx >= 0.0, dy >= 0.0) {
        (true, true, _) => Arrow::Right,
        (true, false, _) => Arrow::Left,
        (false, _, true) => Arrow::Down,
        (false, _, false) => Arrow::Up,
    };
    Some((arrow, strength))
}

/// Seconds between repeated arrows at `strength` (0..=1): slow near the centre, fast at the rim.
pub fn repeat_interval(strength: f32) -> f64 {
    SLOW_REPEAT * (FAST_REPEAT / SLOW_REPEAT).powf(f64::from(strength.clamp(0.0, 1.0)))
}

/// The arrow a held thumb is currently repeating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Push {
    pub arrow: Arrow,
    pub strength: f32,
    pub last_fire: f64,
    /// Multiplier on the interval between repeats: below 1 is faster, above 1 slower.
    pub pace: f64,
}

impl Push {
    /// When the next repeat is due, in seconds on the window clock.
    pub fn due(&self) -> f64 {
        self.last_fire + (repeat_interval(self.strength) * self.pace).max(MIN_REPEAT)
    }
}

/// What the finger on the joystick is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum StickState {
    #[default]
    Idle,
    /// A finger is on the stick; `thumb` is its offset from the centre in points.
    Held {
        attempt: Attempt,
        down_at: f64,
        travelled: bool,
        thumb: (f32, f32),
        push: Option<Push>,
    },
    /// The grip is dragging the whole joystick; `origin` is its (right, bottom) gap at the start.
    Moving { origin: (u16, u16) },
}

/// Input to the joystick state machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StickEvent {
    /// Finger down `offset` points from the centre of a stick of `radius`.
    Down { offset: (f32, f32), radius: f32, now: f64 },
    /// Finger moved; `travel` is the distance from where it touched down.
    Move { offset: (f32, f32), radius: f32, travel: f32, now: f64 },
    Up { now: f64 },
    Cancel,
    /// A repeat timer came due.
    Due { attempt: Attempt, now: f64 },
    /// The grip was pressed.
    GrabGrip { origin: (u16, u16) },
}

/// What the app must do for a transition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StickEffect {
    Send(Arrow),
    /// The middle was tapped.
    Tap,
    WakeAt(f64),
    Haptic,
}

/// Where a stick's thumb stands: offset clamped so it stays inside the rim.
fn thumb_offset(offset: (f32, f32), radius: f32) -> (f32, f32) {
    let max = radius * (1.0 - THUMB_SHARE / 2.0) - 2.0;
    let len = offset.0.hypot(offset.1);
    if len <= max || len == 0.0 {
        offset
    } else {
        (offset.0 * max / len, offset.1 * max / len)
    }
}

fn engage(
    prev: Option<Push>,
    offset: (f32, f32),
    radius: f32,
    now: f64,
    pace: f64,
) -> (Option<Push>, Effects<StickEffect>) {
    let Some((arrow, strength)) = read_stick(prev.map(|p| p.arrow), offset.0, offset.1, radius)
    else {
        return (None, Effects::none());
    };
    match prev {
        Some(p) if p.arrow == arrow => {
            let push = Push { strength, pace, ..p };
            (Some(push), Effects::one(StickEffect::WakeAt(push.due())))
        }
        _ => {
            let push = Push { arrow, strength, last_fire: now, pace };
            let mut fx = Effects::two(StickEffect::Send(arrow), StickEffect::Haptic);
            fx.push(StickEffect::WakeAt(push.due()));
            (Some(push), fx)
        }
    }
}

/// The joystick transition: fires an arrow at once when the thumb leaves the dead zone or
/// changes direction, repeats it while held (`pace` stretches or shrinks the interval), and
/// turns a short stationary touch into a tap.
pub fn step(seq: &mut Seq, state: &mut StickState, pace: f64, event: StickEvent) -> Effects<StickEffect> {
    match (*state, event) {
        (_, StickEvent::Down { offset, radius, now }) => {
            let (push, fx) = engage(None, offset, radius, now, pace);
            *state = StickState::Held {
                attempt: seq.next(),
                down_at: now,
                travelled: push.is_some(),
                thumb: thumb_offset(offset, radius),
                push,
            };
            fx
        }
        (
            StickState::Held { attempt, down_at, travelled, push, .. },
            StickEvent::Move { offset, radius, travel, now },
        ) => {
            let (push, fx) = engage(push, offset, radius, now, pace);
            *state = StickState::Held {
                attempt,
                down_at,
                travelled: travelled || push.is_some() || travel > TAP_TRAVEL,
                thumb: thumb_offset(offset, radius),
                push,
            };
            fx
        }
        (
            StickState::Held { attempt, down_at, travelled, thumb, push: Some(mut push) },
            StickEvent::Due { attempt: due_for, now },
        ) if attempt == due_for => {
            if now < push.due() {
                return Effects::one(StickEffect::WakeAt(push.due()));
            }
            push.last_fire = now;
            *state = StickState::Held { attempt, down_at, travelled, thumb, push: Some(push) };
            Effects::two(StickEffect::Send(push.arrow), StickEffect::WakeAt(push.due()))
        }
        (StickState::Held { down_at, travelled, .. }, StickEvent::Up { now }) => {
            *state = StickState::Idle;
            if !travelled && now - down_at <= TAP_MAX_SECS {
                Effects::one(StickEffect::Tap)
            } else {
                Effects::none()
            }
        }
        (_, StickEvent::GrabGrip { origin }) => {
            *state = StickState::Moving { origin };
            Effects::none()
        }
        (_, StickEvent::Up { .. } | StickEvent::Cancel) => {
            *state = StickState::Idle;
            Effects::none()
        }
        _ => Effects::none(),
    }
}

/// A session's joystick: its transition state, the issuer of timer attempts, the repeat pace and
/// the size of the terminal area it floats in.
#[derive(Clone, Copy, Debug)]
pub struct Stick {
    pub state: StickState,
    seq: Seq,
    /// Width and height of the terminal area in points, as last laid out.
    pub area: [f32; 2],
    /// Interval multiplier for repeats, set from the repeat speed setting.
    pub pace: f64,
}

impl Default for Stick {
    fn default() -> Self {
        Self { state: StickState::Idle, seq: Seq::default(), area: [0.0; 2], pace: 1.0 }
    }
}

impl Stick {
    /// Runs one transition and returns what to carry out.
    pub fn step(&mut self, event: StickEvent) -> Effects<StickEffect> {
        step(&mut self.seq, &mut self.state, self.pace, event)
    }

    /// When the repeat timer next comes due, if an arrow is being repeated.
    pub fn next_due(&self) -> Option<(Attempt, f64)> {
        match self.state {
            StickState::Held { attempt, push: Some(push), .. } => Some((attempt, push.due())),
            _ => None,
        }
    }
}

/// The (right, bottom) gap after dragging the grip `dx`, `dy` points from `origin`, kept inside
/// `max` (the room left once the joystick's own size is taken out of the area).
pub fn moved_position(origin: (u16, u16), dx: f32, dy: f32, max: (f32, f32)) -> (u16, u16) {
    let right = (f32::from(origin.0) - dx).clamp(0.0, max.0.max(0.0));
    let bottom = (f32::from(origin.1) - dy).clamp(0.0, max.1.max(0.0));
    (right.round() as u16, bottom.round() as u16)
}

/// Width and height of the joystick including its grip, for a stick of `diameter`.
fn total_size(diameter: f32) -> (f32, f32) {
    (diameter.max(HANDLE_W), diameter + HANDLE_H + HANDLE_GAP)
}

/// The diameter that fits `area` (none known yet: the setting as is).
fn fitted_diameter(setting: f32, area: [f32; 2]) -> f32 {
    if area[0] <= 0.0 {
        return setting;
    }
    setting.min(area[1] - HANDLE_H - HANDLE_GAP - 2.0 * EDGE_GAP).min(area[0] - 2.0 * EDGE_GAP)
}

fn run_effects(st: &mut State, sid: Uuid, effects: Effects<StickEffect>, tx: &mut Tx) {
    let tap = st.vault.settings.keyboard.joystick_tap;
    let Some(sess) = st.sessions.iter_mut().find(|t| t.id == sid) else {
        return;
    };
    for effect in effects {
        match effect {
            StickEffect::Send(arrow) => {
                sess.send_key(&arrow.key());
            }
            StickEffect::Tap => {
                if let Some(key) = tap.key() {
                    tx.haptic(hobel::Haptic::Selection);
                    sess.send_key(&key);
                }
            }
            StickEffect::WakeAt(due) => tx.wake_at(due),
            StickEffect::Haptic => tx.haptic(hobel::Haptic::Selection),
        }
    }
}

/// Interval multiplier for repeat speed `level` (1 slowest .. 4 fastest); 2 is the base pace.
fn pace_for(level: u8) -> f64 {
    2.0 / f64::from(level.clamp(1, 4))
}

fn step_session(st: &mut State, sid: Uuid, event: StickEvent, tx: &mut Tx) {
    let pace = pace_for(st.vault.settings.arrow_gesture_speed);
    let Some(sess) = st.sessions.iter_mut().find(|t| t.id == sid) else {
        return;
    };
    sess.stick.pace = pace;
    let effects = sess.stick.step(event);
    run_effects(st, sid, effects, tx);
}

/// App-level timer hook: sends the next repeat of a held stick. Asks for no wake while no
/// stick is held, so the app stays idle at rest.
pub fn poll(st: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let Some(sid) = st.active_session else {
        return false;
    };
    let due = st
        .sessions
        .iter()
        .find(|t| t.id == sid)
        .and_then(|t| t.stick.next_due());
    if let Some((attempt, at)) = due
        && clock >= at
    {
        step_session(st, sid, StickEvent::Due { attempt, now: clock }, tx);
    }
    false
}

fn stick_drag(st: &mut State, sid: Uuid, origin: (f32, f32), diameter: f32, d: &Drag, tx: &mut Tx) {
    let radius = diameter / 2.0;
    let offset = (d.x + origin.0 - radius, d.y + origin.1 - radius);
    let now = tx.clock();
    let event = match d.phase {
        Phase::Down => StickEvent::Down { offset, radius, now },
        Phase::Move => StickEvent::Move { offset, radius, travel: d.dx.hypot(d.dy), now },
        Phase::Up if d.cancelled() => StickEvent::Cancel,
        Phase::Up => StickEvent::Up { now },
    };
    step_session(st, sid, event, tx);
}

fn grip_drag(st: &mut State, sid: Uuid, diameter: f32, d: &Drag, tx: &mut Tx) {
    let kb = &st.vault.settings.keyboard;
    let origin = (kb.joystick_right, kb.joystick_bottom);
    let Some(sess) = st.sessions.iter_mut().find(|t| t.id == sid) else {
        return;
    };
    match d.phase {
        Phase::Down => {
            sess.stick.step(StickEvent::GrabGrip { origin });
            tx.haptic(hobel::Haptic::Selection);
        }
        Phase::Move => {
            let StickState::Moving { origin } = sess.stick.state else {
                return;
            };
            let (w, h) = total_size(diameter);
            let [aw, ah] = sess.stick.area;
            let max = if ah > 0.0 { (aw - w, ah - h) } else { (f32::MAX, f32::MAX) };
            let (right, bottom) = moved_position(origin, d.dx, d.dy, max);
            let kb = &mut st.vault.settings.keyboard;
            kb.joystick_right = right;
            kb.joystick_bottom = bottom;
        }
        Phase::Up => {
            let moved = matches!(sess.stick.state, StickState::Moving { .. });
            sess.stick.step(StickEvent::Cancel);
            if moved {
                st.persist_vault();
            }
        }
    }
}

fn keep_focus(e: El) -> El {
    e.preserve_focus_on_press(true)
}

fn dot(color: hobel::Color) -> El {
    el().w(4.0).h(4.0).radius(2.0).fill(color)
}

/// The joystick to float over the terminal area of `sess`, when it is enabled and fits.
pub fn overlay(st: &State, sess: &TerminalSession, ui: &Palette) -> Option<El> {
    let kb = &st.vault.settings.keyboard;
    if !kb.joystick_enabled {
        return None;
    }
    let sid = sess.id;
    let diameter = fitted_diameter(f32::from(kb.joystick_diameter()), sess.stick.area);
    if diameter < MIN_DIAMETER {
        return None;
    }
    let radius = diameter / 2.0;
    let (w, h) = total_size(diameter);
    let [aw, ah] = sess.stick.area;
    let max_right = if aw > 0.0 { (aw - w).max(0.0) } else { f32::MAX };
    let max_bottom = if aw > 0.0 { (ah - h).max(0.0) } else { f32::MAX };
    let right = f32::from(kb.joystick_right).min(max_right);
    let bottom = f32::from(kb.joystick_bottom).min(max_bottom);

    let (thumb, push, held) = match sess.stick.state {
        StickState::Held { thumb, push, .. } => (thumb, push.map(|x| x.arrow), true),
        _ => ((0.0, 0.0), None, false),
    };
    let moving = matches!(sess.stick.state, StickState::Moving { .. });

    let rim = if held || moving { ui.accent } else { ui.border };
    let mut stick = el()
        .key(format!("joystick-stick/{sid}"))
        .w(diameter)
        .h(diameter)
        .child(
            el().absolute(0.0, 0.0)
                .w(diameter)
                .h(diameter)
                .radius(radius)
                .fill(ui.surface.alpha(0.86))
                .border(2.0, rim),
        );

    let chevron = |glyph: &'static hobel::Icon, arrow: Arrow, x: f32, y: f32| {
        let active = push == Some(arrow);
        icon(glyph, 18.0)
            .absolute(x, y)
            .color(if active { ui.accent } else { ui.text_muted })
    };
    let edge = 7.0;
    stick = stick
        .child(chevron(&glyphs::CHEVRON_UP, Arrow::Up, radius - 9.0, edge))
        .child(chevron(&glyphs::CHEVRON_DOWN, Arrow::Down, radius - 9.0, diameter - 18.0 - edge))
        .child(chevron(&glyphs::CHEVRON_LEFT, Arrow::Left, edge, radius - 9.0))
        .child(chevron(&glyphs::CHEVRON_RIGHT, Arrow::Right, diameter - 18.0 - edge, radius - 9.0));

    let thumb_d = diameter * THUMB_SHARE;
    stick = stick.child(
        el().key(format!("joystick-thumb/{sid}"))
            .absolute(radius - thumb_d / 2.0 + thumb.0, radius - thumb_d / 2.0 + thumb.1)
            .w(thumb_d)
            .h(thumb_d)
            .radius(thumb_d / 2.0)
            .fill(if held { ui.accent_fill } else { ui.surface_elevated })
            .border(1.5, if held { ui.accent } else { ui.border }),
    );

    let strip_h = diameter / STRIPS as f32;
    for i in 0..STRIPS {
        let top = i as f32 * strip_h;
        let far_edge_dy = if top + strip_h / 2.0 < radius { radius - top } else { top + strip_h - radius };
        let half = (radius * radius - far_edge_dy * far_edge_dy).max(0.0).sqrt();
        let left = radius - half;
        let strip = keep_focus(
            el().key(format!("joystick-hit/{sid}/{i}"))
                .absolute(left, top)
                .w(half * 2.0)
                .h(strip_h)
                .drag_threshold(0.0)
                .touch_drags_at_once()
                .on_drag(move |st: &mut State, d: &mut Drag, tx: &mut Tx| {
                    stick_drag(st, sid, (left, top), diameter, d, tx);
                }),
        );
        stick = stick.child(if i == STRIPS / 2 { strip.label("Joystick") } else { strip });
    }

    let grip = keep_focus(
        row()
            .key(format!("joystick-grip/{sid}"))
            .w(HANDLE_W)
            .h(HANDLE_H)
            .radius(HANDLE_H / 2.0)
            .gap(4.0)
            .center()
            .fill(ui.surface.alpha(0.9))
            .border(1.5, if moving { ui.accent } else { ui.border })
            .hit_outset_sides(8.0, 12.0, 8.0, 12.0)
            .label("Move joystick")
            .drag_threshold(0.0)
            .touch_drags_at_once()
            .on_drag(move |st: &mut State, d: &mut Drag, tx: &mut Tx| {
                grip_drag(st, sid, diameter, d, tx);
            })
            .child(dot(ui.text_subtle))
            .child(dot(ui.text_subtle))
            .child(dot(ui.text_subtle)),
    );

    Some(
        col()
            .key(format!("joystick/{sid}"))
            .w(w)
            .h(h)
            .gap(HANDLE_GAP)
            .items_center()
            .pin(None, None, Some(right), Some(bottom))
            .child(grip)
            .child(stick),
    )
}

#[cfg(test)]
#[path = "joystick_tests.rs"]
mod tests;
