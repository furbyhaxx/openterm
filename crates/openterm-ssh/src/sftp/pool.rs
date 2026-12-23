//! One SFTP connection per host, shared by every tab and transfer of that host and opened again
//! on demand after it drops.

use std::sync::Arc;

use tokio::sync::{Mutex, mpsc};

use super::SftpClient;
use crate::SshError;
use crate::session::{SshConnectSpec, SshEvent};

/// The SFTP connection of one host. Callers ask for a client; a dead one is replaced by a new
/// connection, and callers that arrive during the reconnect wait for it instead of opening
/// their own.
#[derive(Default)]
pub struct SftpPool {
    slot: Mutex<Option<Arc<SftpClient>>>,
}

impl SftpPool {
    /// An empty pool; the first [`SftpPool::get`] connects.
    pub fn new() -> Self {
        Self::default()
    }

    /// The live client, connecting first when there is none or it has closed. `events` receives
    /// host key and password questions of a new connection.
    pub async fn get(
        &self,
        spec: &SshConnectSpec,
        events: Option<&mpsc::Sender<SshEvent>>,
    ) -> Result<Arc<SftpClient>, SshError> {
        let mut slot = self.slot.lock().await;
        if let Some(client) = slot.as_ref().filter(|c| !c.is_closed()) {
            return Ok(Arc::clone(client));
        }
        *slot = None;
        let client = Arc::new(SftpClient::connect_with_events(spec, events).await?);
        *slot = Some(Arc::clone(&client));
        Ok(client)
    }

    /// Forgets `stale` after an operation found its connection dead, so the next
    /// [`SftpPool::get`] connects again. A newer client that already replaced it stays.
    pub async fn invalidate(&self, stale: &Arc<SftpClient>) {
        let mut slot = self.slot.lock().await;
        if slot.as_ref().is_some_and(|c| Arc::ptr_eq(c, stale)) {
            *slot = None;
        }
    }

    /// Drops the connection.
    pub async fn close(&self) {
        *self.slot.lock().await = None;
    }
}
