//! The network scan page's state.

use openterm_ssh::{CancellationToken, LanHost, LanNet};

/// Where the scan is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ScanPhase {
    /// Nothing scanned yet.
    #[default]
    Idle,
    Scanning,
    /// Finished or stopped by the user.
    Done {
        stopped: bool,
    },
    /// This device is on no private network.
    NoNetwork,
    Failed(String),
}

/// Servers found on the local networks, filling in while the scan runs.
#[derive(Clone, Debug, Default)]
pub struct Discovery {
    pub phase: ScanPhase,
    pub found: Vec<LanHost>,
    /// The networks being scanned or last scanned.
    pub nets: Vec<LanNet>,
    /// Tells results of an older scan from the current one.
    pub run: u64,
    pub(crate) cancel: Option<CancellationToken>,
}

impl Discovery {
    pub fn scanning(&self) -> bool {
        self.phase == ScanPhase::Scanning
    }

    /// `192.168.1.0/24, 10.0.0.0/24` for the networks of this scan.
    pub fn nets_label(&self) -> String {
        self.nets
            .iter()
            .map(|n| {
                let mask = u32::MAX.checked_shl(32 - u32::from(n.prefix_len)).unwrap_or(0);
                let base = std::net::Ipv4Addr::from(u32::from(n.local) & mask);
                format!("{base}/{}", n.prefix_len)
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}
