use super::*;

const R: f32 = 60.0;

fn fx(effects: Effects<StickEffect>) -> Vec<StickEffect> {
    effects.into_iter().collect()
}

fn down(stick: &mut Stick, offset: (f32, f32), now: f64) -> Vec<StickEffect> {
    fx(stick.step(StickEvent::Down { offset, radius: R, now }))
}

fn mv(stick: &mut Stick, offset: (f32, f32), now: f64) -> Vec<StickEffect> {
    let travel = offset.0.hypot(offset.1);
    fx(stick.step(StickEvent::Move { offset, radius: R, travel, now }))
}

fn sent(effects: &[StickEffect]) -> Vec<Arrow> {
    effects
        .iter()
        .filter_map(|e| if let StickEffect::Send(a) = e { Some(*a) } else { None })
        .collect()
}

#[test]
fn drag_offset_maps_to_the_dominant_axis_arrow() {
    let arrow = |dx, dy| read_stick(None, dx, dy, R).map(|(a, _)| a);
    assert_eq!(arrow(40.0, 5.0), Some(Arrow::Right));
    assert_eq!(arrow(-40.0, 5.0), Some(Arrow::Left));
    assert_eq!(arrow(3.0, 45.0), Some(Arrow::Down));
    assert_eq!(arrow(-3.0, -45.0), Some(Arrow::Up));
    assert_eq!(arrow(10.0, 10.0), None, "inside the dead zone");
    assert_eq!(arrow(0.0, 0.0), None);
}

#[test]
fn a_held_direction_survives_the_diagonal_until_the_other_axis_clearly_wins() {
    let held_right = |dx, dy| read_stick(Some(Arrow::Right), dx, dy, R).map(|(a, _)| a);
    assert_eq!(held_right(30.0, 34.0), Some(Arrow::Right));
    assert_eq!(held_right(20.0, 40.0), Some(Arrow::Down));
    let held_down = |dx, dy| read_stick(Some(Arrow::Down), dx, dy, R).map(|(a, _)| a);
    assert_eq!(held_down(34.0, 30.0), Some(Arrow::Down));
    assert_eq!(held_down(50.0, 20.0), Some(Arrow::Right));
}

#[test]
fn strength_grows_from_the_dead_zone_edge_to_the_rim_and_speeds_up_repeats() {
    let strength = |d: f32| read_stick(None, d, 0.0, R).map(|(_, s)| s).unwrap();
    let dead = R * DEAD_ZONE;
    assert!(strength(dead + 0.5) < 0.05);
    assert!((strength(R) - 1.0).abs() < 1e-3);
    assert_eq!(strength(R * 3.0), 1.0, "pushing past the rim stays at full strength");
    assert!(strength(30.0) < strength(45.0));

    assert!((repeat_interval(0.0) - SLOW_REPEAT).abs() < 1e-9);
    assert!((repeat_interval(1.0) - FAST_REPEAT).abs() < 1e-9);
    let mut last = f64::MAX;
    for s in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let now = repeat_interval(s);
        assert!(now < last, "interval shrinks as strength grows");
        last = now;
    }
}

#[test]
fn pushing_fires_at_once_then_repeats_on_the_timer_faster_when_pushed_further() {
    let mut stick = Stick::default();
    let first = down(&mut stick, (45.0, 0.0), 10.0);
    assert_eq!(sent(&first), vec![Arrow::Right]);
    assert!(first.contains(&StickEffect::Haptic));
    let (attempt, due) = stick.next_due().expect("repeat armed");
    assert!(first.contains(&StickEffect::WakeAt(due)));

    let early = fx(stick.step(StickEvent::Due { attempt, now: due - 0.01 }));
    assert_eq!(sent(&early), Vec::<Arrow>::new(), "a timer before its time sends nothing");

    let again = fx(stick.step(StickEvent::Due { attempt, now: due }));
    assert_eq!(sent(&again), vec![Arrow::Right]);
    let (_, next) = stick.next_due().unwrap();
    let slow_gap = next - due;

    mv(&mut stick, (60.0, 0.0), due + 0.01);
    let (attempt, fast_due) = stick.next_due().unwrap();
    assert!(fast_due - due < slow_gap, "a harder push repeats sooner");
    let fired = fx(stick.step(StickEvent::Due { attempt, now: fast_due }));
    assert_eq!(sent(&fired), vec![Arrow::Right]);
    let (_, after) = stick.next_due().unwrap();
    assert!((after - fast_due - FAST_REPEAT).abs() < 1e-6);
}

#[test]
fn changing_direction_fires_the_new_arrow_immediately() {
    let mut stick = Stick::default();
    down(&mut stick, (45.0, 0.0), 1.0);
    let turned = mv(&mut stick, (0.0, 50.0), 1.05);
    assert_eq!(sent(&turned), vec![Arrow::Down]);
    assert_eq!(stick.next_due().map(|_| ()), Some(()));
    let back_to_centre = mv(&mut stick, (3.0, 2.0), 1.1);
    assert!(sent(&back_to_centre).is_empty());
    assert!(stick.next_due().is_none(), "no repeat while the thumb rests in the dead zone");
}

#[test]
fn releasing_stops_the_repeat_and_stale_timers_do_nothing() {
    let mut stick = Stick::default();
    down(&mut stick, (45.0, 0.0), 1.0);
    let (attempt, due) = stick.next_due().unwrap();
    assert!(fx(stick.step(StickEvent::Up { now: 1.2 })).is_empty(), "a push is not a tap");
    assert_eq!(stick.state, StickState::Idle);
    assert!(fx(stick.step(StickEvent::Due { attempt, now: due + 1.0 })).is_empty());

    down(&mut stick, (45.0, 0.0), 5.0);
    let (new_attempt, _) = stick.next_due().unwrap();
    assert_ne!(attempt, new_attempt);
    assert!(fx(stick.step(StickEvent::Due { attempt, now: 99.0 })).is_empty());
    fx(stick.step(StickEvent::Cancel));
    assert!(stick.next_due().is_none());
}

#[test]
fn a_short_stationary_touch_in_the_middle_is_a_tap() {
    let mut stick = Stick::default();
    assert!(down(&mut stick, (2.0, -3.0), 4.0).is_empty());
    assert_eq!(fx(stick.step(StickEvent::Up { now: 4.15 })), vec![StickEffect::Tap]);

    down(&mut stick, (0.0, 0.0), 6.0);
    assert!(fx(stick.step(StickEvent::Up { now: 6.0 + TAP_MAX_SECS + 0.2 })).is_empty(), "a long press is no tap");

    down(&mut stick, (0.0, 0.0), 8.0);
    let slid = fx(stick.step(StickEvent::Move {
        offset: (4.0, 0.0),
        radius: R,
        travel: TAP_TRAVEL + 3.0,
        now: 8.05,
    }));
    assert!(slid.is_empty());
    assert!(fx(stick.step(StickEvent::Up { now: 8.1 })).is_empty(), "a wandering touch is no tap");

    down(&mut stick, (45.0, 0.0), 9.0);
    mv(&mut stick, (2.0, 0.0), 9.05);
    assert!(fx(stick.step(StickEvent::Up { now: 9.1 })).is_empty(), "having pushed an arrow is no tap");
}

#[test]
fn thumb_follows_the_finger_but_stays_inside_the_rim() {
    let mut stick = Stick::default();
    down(&mut stick, (20.0, 0.0), 1.0);
    let StickState::Held { thumb, .. } = stick.state else { panic!("held") };
    assert_eq!(thumb, (20.0, 0.0));
    mv(&mut stick, (500.0, 0.0), 1.1);
    let StickState::Held { thumb, .. } = stick.state else { panic!("held") };
    assert!(thumb.0 < R && thumb.0 > R * 0.5, "{thumb:?}");
    assert_eq!(thumb.1, 0.0);
}

#[test]
fn dragging_the_grip_keeps_the_joystick_inside_the_terminal_area() {
    assert_eq!(moved_position((12, 12), -40.0, -30.0, (300.0, 400.0)), (52, 42));
    assert_eq!(moved_position((12, 12), 100.0, 100.0, (300.0, 400.0)), (0, 0));
    assert_eq!(moved_position((12, 12), -900.0, -900.0, (300.0, 400.0)), (300, 400));
    assert_eq!(moved_position((12, 12), -5.0, 0.0, (f32::MAX, f32::MAX)).0, 17);

    let mut stick = Stick::default();
    stick.step(StickEvent::GrabGrip { origin: (12, 12) });
    assert_eq!(stick.state, StickState::Moving { origin: (12, 12) });
    fx(stick.step(StickEvent::Up { now: 0.0 }));
    assert_eq!(stick.state, StickState::Idle);
}

#[test]
fn the_stick_shrinks_to_fit_a_short_terminal_area() {
    assert_eq!(fitted_diameter(128.0, [0.0, 0.0]), 128.0);
    assert_eq!(fitted_diameter(128.0, [360.0, 600.0]), 128.0);
    assert!(fitted_diameter(128.0, [360.0, 150.0]) < 128.0);
    assert!(fitted_diameter(128.0, [360.0, 90.0]) < MIN_DIAMETER);
}
