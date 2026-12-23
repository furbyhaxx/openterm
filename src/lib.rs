pub mod app_shortcuts;
#[cfg(target_os = "linux")]
mod local_shell;
pub mod platform;
pub mod platform_events;
pub mod session_service;
#[cfg(target_os = "android")]
mod session_service_jni;
pub mod state;
pub mod storage;
pub mod terminal_view;
pub mod theme;
pub mod updater;
pub mod views;

use hobel::{App, AppSpec, Tx};
use state::State;

pub fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((340.0, 520.0)),
        scenes: state::demo::SCENES,
        poll: Some(poll),
        ..AppSpec::new("OpenTerm", (420.0, 860.0), State::default, views::view)
    }
}

/// App-wide timer hook. Each feature with a timer chains its own poll here; the result says
/// whether any of them changed what the view shows.
fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    if let Some(text) = s.toast.take() {
        s.notify(text);
    }
    let notices = s.notices.poll(clock, tx);
    s.sync_system_bars(tx);
    let terminal = terminal_view::poll(s, clock, tx);
    views::joystick::poll(s, clock, tx) || notices || terminal
}

pub fn build_app() -> App<State> {
    let app = App::new(spec())
        .on_close(|s, _| s.on_close())
        .on_visibility(State::on_visibility)
        .on_open_url(State::receive_url)
        .on_receive_share(State::receive_share)
        .on_ime(terminal_view::on_ime)
        .on_focus(terminal_view::on_focus)
        .on_modifiers(terminal_view::on_modifiers)
        .on_key_capture(|s, ev, tx| {
            state::shortcuts::on_key_capture(s, ev, tx) || terminal_view::on_key_capture(s, ev, tx)
        });
    let handle = app.handle();
    app.on_ready(move |_| {
        let h = handle.clone();
        handle.clone().update_if(move |s, tx| {
            terminal_view::register_fonts(tx);
            s.on_ready(h, tx);
            true
        });
    })
}

pub fn start() {
    build_app().run();
}

#[cfg(target_os = "android")]
hobel::android_main!(start);
