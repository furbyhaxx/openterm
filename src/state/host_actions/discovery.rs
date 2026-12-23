//! Finding SSH servers on the local network and adding them as hosts.

use std::net::Ipv4Addr;

use hobel::Tx;
use openterm_core::Host;
use openterm_ssh::{discover_lan, lan_prefixes, CancellationToken, LanHost};
use tokio::sync::mpsc;

use crate::state::hosts_ui::ScanPhase;
use crate::state::pages::Page;
use crate::state::State;

impl State {
    /// Opens the scan page. A first visit starts the scan.
    pub fn open_discovery(&mut self) {
        self.open_page(Page::Discovery);
        if self.hosts_ui.scan.phase == ScanPhase::Idle {
            self.start_scan();
        }
    }

    /// Scans the networks this device is on, replacing earlier results.
    pub fn start_scan(&mut self) {
        let scan = &mut self.hosts_ui.scan;
        if let Some(old) = scan.cancel.take() {
            old.cancel();
        }
        scan.run += 1;
        scan.found.clear();
        scan.nets = lan_prefixes();
        if scan.nets.is_empty() {
            scan.phase = ScanPhase::NoNetwork;
            return;
        }
        let (Some(rt), Some(handle)) = (self.rt.clone(), self.handle.clone()) else {
            scan.phase = ScanPhase::Failed("Scanning is not available right now.".into());
            return;
        };
        scan.phase = ScanPhase::Scanning;
        let token = CancellationToken::new();
        scan.cancel = Some(token.clone());
        let run = scan.run;
        let (tx, mut rx) = mpsc::channel::<LanHost>(32);
        let feed = handle.clone();
        rt.spawn(async move {
            while let Some(host) = rx.recv().await {
                feed.update_if(move |s, _| s.scan_found(run, host));
            }
        });
        rt.spawn(async move {
            let probed = discover_lan(tx, token).await;
            handle.update_if(move |s, _| s.scan_finished(run, probed));
        });
    }

    /// Stops a running scan; what it found stays.
    pub fn cancel_scan(&mut self) {
        let scan = &mut self.hosts_ui.scan;
        if let Some(token) = scan.cancel.take() {
            token.cancel();
        }
        if scan.phase == ScanPhase::Scanning {
            scan.phase = ScanPhase::Done { stopped: true };
        }
    }

    /// A server answered. Results of an older scan are ignored.
    pub fn scan_found(&mut self, run: u64, host: LanHost) -> bool {
        let scan = &mut self.hosts_ui.scan;
        if scan.run != run || scan.found.iter().any(|f| f.addr == host.addr) {
            return false;
        }
        let at = scan.found.partition_point(|f| f.addr < host.addr);
        scan.found.insert(at, host);
        true
    }

    /// The scan has probed everything it will. `probed` is `0` when the device has no network.
    pub fn scan_finished(&mut self, run: u64, probed: usize) -> bool {
        let scan = &mut self.hosts_ui.scan;
        if scan.run != run || scan.phase != ScanPhase::Scanning {
            return false;
        }
        scan.cancel = None;
        scan.phase = if probed == 0 {
            ScanPhase::NoNetwork
        } else {
            ScanPhase::Done { stopped: false }
        };
        true
    }

    /// The saved host a scan result is, by address or by the name the network gave it.
    pub fn saved_host_for(&self, found: &LanHost) -> Option<&Host> {
        let addr = found.addr.to_string();
        let short = found.name.as_deref().map(short_name);
        self.vault.hosts.iter().find(|h| {
            h.hostname == addr
                || found
                    .name
                    .as_deref()
                    .is_some_and(|n| h.hostname.eq_ignore_ascii_case(n))
                || short.is_some_and(|s| h.hostname.eq_ignore_ascii_case(s))
        })
    }

    /// Saves a scan result as a host. The notice leads to its editor.
    pub fn add_found_host(&mut self, addr: Ipv4Addr) {
        let Some(found) = self.hosts_ui.scan.found.iter().find(|f| f.addr == addr).cloned() else {
            return;
        };
        if self.saved_host_for(&found).is_some() {
            return;
        }
        let id = self.save_found_host(&found);
        let label = found_label(&found);
        self.notify_action(format!("Added {label}"), "Edit", move |s, _| s.edit_host(id));
    }

    /// Connects to a scan result, saving it first when it is new.
    pub fn connect_found_host(&mut self, addr: Ipv4Addr, tx: &mut Tx) {
        let Some(found) = self.hosts_ui.scan.found.iter().find(|f| f.addr == addr).cloned() else {
            return;
        };
        let id = match self.saved_host_for(&found) {
            Some(h) => h.id,
            None => self.save_found_host(&found),
        };
        self.connect_or_show(id, tx);
    }

    fn save_found_host(&mut self, found: &LanHost) -> uuid::Uuid {
        let mut host = Host::new(found_label(found), found.addr.to_string());
        host.username = String::new();
        let id = host.id;
        self.vault.hosts.push(host);
        self.persist_vault();
        id
    }
}

/// The name a found server gets as a host: its network name, else its address.
pub fn found_label(found: &LanHost) -> String {
    found
        .name
        .as_deref()
        .map_or_else(|| found.addr.to_string(), |n| short_name(n).to_owned())
}

/// `devsrv01` out of `devsrv01.lan`.
fn short_name(name: &str) -> &str {
    name.split('.').next().filter(|s| !s.is_empty()).unwrap_or(name)
}
