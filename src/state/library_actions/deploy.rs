//! Installing a public key on a server.

use hobel_icons as icons;
use openterm_ssh::{deploy_public_key_with_events, DeployOutcome, SshConnectSpec, SshError};
use uuid::Uuid;

use crate::state::library_ui::Deploy;
use crate::state::overlays::{PickItem, Picker};
use crate::state::State;

/// What installing a key on a server needs, ready to run on the runtime.
pub struct DeployJob {
    pub host_label: String,
    pub spec: SshConnectSpec,
    pub public_key: String,
}

impl State {
    pub fn ask_install_key(&mut self, key_id: Uuid) {
        if self.vault.hosts.is_empty() {
            self.notify("Add a host first, then install the key on it.");
            return;
        }
        let items = self
            .vault
            .hosts
            .iter()
            .map(|h| PickItem::new(h.id.to_string(), h.label.clone()).detail(h.display_address()).icon(&icons::SERVER))
            .collect();
        self.open_picker(
            Picker::new("Install on", items, move |s, id, _| {
                if let Ok(host_id) = id.parse() {
                    s.start_deploy(key_id, host_id);
                }
            })
            .searchable(),
        );
    }

    pub fn deploy_job(&mut self, key_id: Uuid, host_id: Uuid) -> Option<DeployJob> {
        let key = self.vault.keys.iter().find(|k| k.id == key_id)?;
        let host = self.vault.hosts.iter().find(|h| h.id == host_id)?.clone();
        let public_key = key.public_key_openssh.clone();
        let spec = self.build_connect_spec(&host, 80, 24);
        Some(DeployJob {
            host_label: host.label,
            spec,
            public_key,
        })
    }

    pub fn start_deploy(&mut self, key_id: Uuid, host_id: Uuid) {
        let Some(job) = self.deploy_job(key_id, host_id) else {
            return;
        };
        self.library.keys.detail.deploy = Deploy::Running {
            host: job.host_label.clone(),
        };
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            return;
        };
        let questions = self.connection_questions(host_id, key_id);
        rt.spawn(async move {
            let result = deploy_public_key_with_events(&job.spec, &job.public_key, questions.as_ref()).await;
            handle.update_if(move |s, tx| {
                s.finish_deploy(key_id, host_id, result);
                tx.instant();
                true
            });
        });
    }

    pub fn finish_deploy(&mut self, key_id: Uuid, host_id: Uuid, result: Result<DeployOutcome, SshError>) {
        let host = self
            .vault
            .hosts
            .iter()
            .find(|h| h.id == host_id)
            .map_or_else(|| "the server".to_owned(), |h| h.label.clone());
        if result.is_ok() {
            self.accept_submitted_password(key_id);
        }
        let outcome = match result {
            Ok(DeployOutcome::Added) => {
                self.notify_success(format!("Key installed on {host}."));
                Deploy::Added { host_id, host }
            }
            Ok(DeployOutcome::AlreadyPresent) => Deploy::AlreadyThere { host_id, host },
            Err(e) => Deploy::Failed {
                host,
                reason: e.to_string(),
            },
        };
        if self.library.keys.detail.id == key_id {
            self.library.keys.detail.deploy = outcome;
        }
    }
}
