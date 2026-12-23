//! Android foreground work is owned by the transports, not by the render loop.
use openterm_ssh::{ForwardHandle, SshEvent};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

/// Active work displayed in the ongoing Android notification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServiceSummary {
    /// SSH host names, one per open connection.
    pub sessions: Vec<String>,
    /// SSH host names being connected, or waiting for their next try.
    pub connecting: Vec<String>,
    /// Port forwards.
    pub forwards: usize,
    /// File transfers.
    pub transfers: usize,
}

/// Reconcile Android's ongoing service with the active work. Empty means stop.
pub fn sync(summary: &ServiceSummary) {
    #[cfg(target_os = "android")]
    crate::session_service_jni::sync(summary);
    #[cfg(not(target_os = "android"))]
    let _ = summary;
}

/// Install the UI cleanup callback, run after background cancellation has been signalled.
pub fn on_disconnect_all(callback: impl Fn() + Send + Sync + 'static) {
    #[cfg(target_os = "android")]
    registry::set_callback(callback);
    #[cfg(not(target_os = "android"))]
    drop(callback);
}

/// Keeps a transfer registered until its worker exits.
#[must_use]
pub struct Registration {
    #[cfg(any(test, target_os = "android"))]
    _entry: registry::Entry,
}

/// Register a transfer's cancellation signal. Keep the guard inside the transfer task.
pub fn transfer(cancel: impl FnOnce() + Send + 'static) -> Registration {
    #[cfg(not(any(test, target_os = "android")))]
    drop(cancel);
    Registration {
        #[cfg(any(test, target_os = "android"))]
        _entry: registry::register(registry::Work::Transfer, cancel),
    }
}

pub(crate) async fn during_transfer<T>(
    upload: impl Future<Output = Result<T, openterm_ssh::SshError>>,
) -> Result<T, openterm_ssh::SshError> {
    #[cfg(not(any(test, target_os = "android")))]
    {
        upload.await
    }
    #[cfg(any(test, target_os = "android"))]
    {
        let (cancel, cancelled) = oneshot::channel();
        let _entry = transfer(move || {
            let _ = cancel.send(());
        });
        tokio::select! {
            biased;
            _ = cancelled => Err(openterm_ssh::SshError::Closed),
            result = upload => result,
        }
    }
}

/// Forward whose notification registration follows the lifetime of the listener.
pub struct ManagedForward {
    handle: Arc<ForwardHandle>,
    #[cfg(target_os = "android")]
    _entry: registry::Entry,
}

impl ManagedForward {
    pub(crate) fn new(handle: ForwardHandle) -> Self {
        let handle = Arc::new(handle);
        #[cfg(target_os = "android")]
        let weak = Arc::downgrade(&handle);
        Self {
            handle,
            #[cfg(target_os = "android")]
            _entry: registry::register(registry::Work::Forward, move || {
                if let Some(handle) = weak.upgrade() {
                    handle.stop();
                }
            }),
        }
    }
}

impl std::ops::Deref for ManagedForward {
    type Target = ForwardHandle;
    fn deref(&self) -> &Self::Target {
        &self.handle
    }
}

/// Waits before the next try of a dropped connection and keeps the app alive meanwhile.
/// False when `keep` was dropped or everything was disconnected.
pub(crate) async fn wait_for_retry(host: String, delay: Duration, keep: oneshot::Receiver<()>) -> bool {
    #[cfg(not(any(test, target_os = "android")))]
    {
        drop(host);
        tokio::select! {
            _ = keep => false,
            () = tokio::time::sleep(delay) => true,
        }
    }
    #[cfg(any(test, target_os = "android"))]
    {
        let (cancel, cancelled) = oneshot::channel();
        let _entry = registry::register(registry::Work::connecting(None, host), move || {
            let _ = cancel.send(());
        });
        tokio::select! {
            biased;
            _ = cancelled => false,
            _ = keep => false,
            () = tokio::time::sleep(delay) => true,
        }
    }
}

/// Shows a session as connected in the notification.
pub(crate) fn session_connected(session: uuid::Uuid) {
    #[cfg(any(test, target_os = "android"))]
    registry::session_connected(session);
    #[cfg(not(any(test, target_os = "android")))]
    let _ = session;
}

pub(crate) async fn run_session(
    session: uuid::Uuid,
    host: String,
    close: mpsc::WeakSender<openterm_ssh::SshCommand>,
    events: mpsc::Sender<SshEvent>,
    transport: impl Future<Output = ()>,
) {
    #[cfg(not(any(test, target_os = "android")))]
    {
        drop((session, host, close, events));
        transport.await;
    }
    #[cfg(any(test, target_os = "android"))]
    {
        let (cancel, cancelled) = oneshot::channel();
        let _entry = registry::register(registry::Work::connecting(Some(session), host), move || {
            let _ = cancel.send(());
        });
        tokio::pin!(transport);
        tokio::select! {
            biased;
            _ = cancelled => {
                // Let the transport close its child channels; authentication prompts cannot consume Close.
                if let Some(commands) = close.upgrade() {
                    let _ = commands.try_send(openterm_ssh::SshCommand::Close);
                    if tokio::time::timeout(Duration::from_secs(1), &mut transport).await.is_ok() {
                        return;
                    }
                }
                let _ = events.send(SshEvent::Closed { reason: "Disconnected".into(), user_initiated: true }).await;
            }
            () = &mut transport => {}
        }
    }
}

#[cfg(any(test, target_os = "android"))]
pub(crate) mod registry {
    use super::ServiceSummary;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    pub(super) enum Work {
        Session {
            id: Option<uuid::Uuid>,
            host: String,
            connected: bool,
        },
        #[cfg(target_os = "android")]
        Forward,
        Transfer,
    }

    impl Work {
        pub(super) fn connecting(id: Option<uuid::Uuid>, host: String) -> Self {
            Self::Session { id, host, connected: false }
        }
    }

    struct Active {
        work: Work,
        cancel: Box<dyn FnOnce() + Send>,
    }

    static ACTIVE: Mutex<BTreeMap<uuid::Uuid, Active>> = Mutex::new(BTreeMap::new());
    static CALLBACK: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

    pub(super) struct Entry(uuid::Uuid);
    impl Drop for Entry {
        fn drop(&mut self) {
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            let removed = active.remove(&self.0);
            if removed.is_some() {
                publish(&active);
            }
            drop(active);
            drop(removed);
        }
    }

    fn publish(active: &BTreeMap<uuid::Uuid, Active>) {
        let mut summary = ServiceSummary::default();
        for entry in active.values() {
            match &entry.work {
                Work::Session { host, connected: true, .. } => summary.sessions.push(host.clone()),
                Work::Session { host, .. } => summary.connecting.push(host.clone()),
                #[cfg(target_os = "android")]
                Work::Forward => summary.forwards += 1,
                Work::Transfer => summary.transfers += 1,
            }
        }
        super::sync(&summary);
    }

    pub(super) fn session_connected(session: uuid::Uuid) {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        for entry in active.values_mut() {
            if let Work::Session { id, connected, .. } = &mut entry.work
                && *id == Some(session)
            {
                *connected = true;
            }
        }
        publish(&active);
    }

    pub(super) fn register(work: Work, cancel: impl FnOnce() + Send + 'static) -> Entry {
        let id = uuid::Uuid::new_v4();
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        active.insert(
            id,
            Active {
                work,
                cancel: Box::new(cancel),
            },
        );
        publish(&active);
        Entry(id)
    }

    #[cfg(target_os = "android")]
    pub(super) fn set_callback(callback: impl Fn() + Send + Sync + 'static) {
        *CALLBACK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(callback));
    }

    pub(crate) fn disconnect_all() {
        let entries = {
            let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
            let entries = std::mem::take(&mut *active);
            publish(&active);
            entries
        };
        for entry in entries.into_values() {
            (entry.cancel)();
        }
        let callback = CALLBACK.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(callback) = callback {
            callback();
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn notification_cancels_without_a_ui_frame_and_prevents_reconnect() {
    let (tx, mut rx) = mpsc::channel(1);
    let (ready, started) = oneshot::channel();
    let (commands, mut input) = mpsc::channel(1);
    let closed = tx.clone();
    let task = tokio::spawn(run_session(
        uuid::Uuid::new_v4(),
        "host".into(),
        commands.downgrade(),
        tx,
        async move {
            ready.send(()).unwrap();
            std::assert_matches!(input.recv().await, Some(openterm_ssh::SshCommand::Close));
            closed
                .send(SshEvent::Closed {
                    reason: "closed".into(),
                    user_initiated: true,
                })
                .await
                .unwrap();
        },
    ));
    started.await.unwrap();
    let (sending, uploading) = oneshot::channel();
    let upload = tokio::spawn(during_transfer::<()>(async move {
        sending.send(()).unwrap();
        std::future::pending().await
    }));
    uploading.await.unwrap();
    let (_keep, kept) = oneshot::channel();
    let retry = tokio::spawn(wait_for_retry("host".into(), Duration::from_secs(600), kept));
    let (closed_terminal, kept) = oneshot::channel();
    let closed_retry = tokio::spawn(wait_for_retry("host".into(), Duration::from_secs(600), kept));
    drop(closed_terminal);
    assert!(!closed_retry.await.unwrap());
    registry::disconnect_all();
    assert!(!retry.await.unwrap());
    std::assert_matches!(upload.await.unwrap(), Err(openterm_ssh::SshError::Closed));
    std::assert_matches!(
        rx.recv().await,
        Some(SshEvent::Closed {
            user_initiated: true,
            ..
        })
    );
    task.await.unwrap();
}
