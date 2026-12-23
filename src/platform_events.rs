//! Process-level callbacks for the currently attached Hobel application.
use crate::state::State;
use hobel::{AppHandle, connectivity};
use std::sync::Mutex;
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::watch;

static NETWORK: Mutex<Option<connectivity::Subscription>> = Mutex::new(None);

/// Subscribe to settled online transitions and changes of the default network's transport.
pub fn on_network_available(
    runtime: &Handle,
    callback: impl Fn() + Send + 'static,
) -> connectivity::Subscription {
    let (send, mut changes) = watch::channel(connectivity::current());
    let listener = connectivity::subscribe(move || {
        send.send_replace(connectivity::current());
    });
    runtime.spawn(async move {
        while changes.changed().await.is_ok() {
            loop {
                tokio::select! {
                    result = changes.changed() => if result.is_err() { return; },
                    () = tokio::time::sleep(Duration::from_millis(400)) => break,
                }
            }
            if changes.borrow().online {
                callback();
            }
        }
    });
    listener
}

pub(crate) fn init(state: &State, handle: AppHandle<State>) {
    if let Some(rt) = &state.rt {
        let ui = handle.clone();
        let listener = on_network_available(rt.handle(), move || {
            ui.update_if(State::check_dropped_sessions);
        });
        *NETWORK.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
    }
    crate::session_service::on_disconnect_all(move || {
        handle.update_if(|state, _| {
            for session in &mut state.sessions {
                if session.host_id.is_some() {
                    session.user_closed = true;
                    session.auto_reconnect = false;
                }
            }
            for forward in &mut state.active_forwards {
                if let Some(handle) = forward.handle.take() {
                    handle.stop();
                }
                forward.active = false;
                forward.status = "Stopped".into();
            }
            state.sftp_clients.clear();
            true
        });
    });
}
