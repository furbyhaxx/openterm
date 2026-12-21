pub mod platform;
pub mod state;
pub mod terminal_view;
pub mod theme;
pub mod updater;
pub mod views;

use hobel::{App, AppSpec, Tx};
use state::State;

pub fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((340.0, 520.0)),
        scenes: &[
            ("vault", |s| state::demo::apply_scene(s, "vault")),
            ("terminal", |s| state::demo::apply_scene(s, "terminal")),
            ("connections", |s| state::demo::apply_scene(s, "connections")),
            ("sftp", |s| state::demo::apply_scene(s, "sftp")),
            ("settings", |s| state::demo::apply_scene(s, "settings")),
            ("keychain", |s| state::demo::apply_scene(s, "keychain")),
            ("snippets", |s| state::demo::apply_scene(s, "snippets")),
            ("forwards", |s| state::demo::apply_scene(s, "forwards")),
        ],
        poll: Some(poll),
        ..AppSpec::new("OpenTerm", (420.0, 860.0), State::default, views::view)
    }
}

/// App-wide timer hook. Each feature with a timer chains its own poll here; the result says
/// whether any of them changed what the view shows.
fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    views::joystick::poll(s, clock, tx)
}

pub fn build_app() -> App<State> {
    let app = App::new(spec())
        .on_close(|s, _| {
            s.apply_update_on_close();
            s.persist_vault();
        })
        .on_visibility(|s, visible, tx| {
            if visible {
                s.check_dropped_sessions(tx);
            }
        })
        .on_open_url(|s, url, tx| {
            s.handle_open_url(url, tx);
        })
        .on_receive_share(|s, shared, tx| {
            s.handle_received_share(shared, tx);
        })
        .on_ime(terminal_view::on_ime)
        .on_key_capture(terminal_view::on_key_capture);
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
