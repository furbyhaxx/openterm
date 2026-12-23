//! Launcher actions only identify saved hosts. No credentials or commands belong in a URL.
use uuid::Uuid;

/// OpenTerm-owned deep link.
#[derive(Debug, PartialEq, Eq)]
pub enum AppUrl {
    /// Open a terminal for a saved host.
    Connect(Uuid),
}

/// Parse only the canonical shortcut route, never extra path, query or credential fields.
pub fn parse_app_url(url: &str) -> Option<AppUrl> {
    let id = url.strip_prefix("openterm://connect/")?;
    if id.len() != 36 {
        return None;
    }
    Uuid::parse_str(id).ok().map(AppUrl::Connect)
}

pub(crate) fn handle(state: &mut crate::state::State, url: &str, tx: &mut hobel::Tx) -> bool {
    let Some(AppUrl::Connect(id)) = parse_app_url(url) else {
        return false;
    };
    if state.vault.hosts.iter().any(|host| host.id == id) {
        state.connect_host(id, tx);
    } else {
        state.notify_error("This shortcut points to a host that is no longer in the vault.");
    }
    true
}

/// Replace the launcher actions with at most four hosts, most recent first.
pub fn sync(recent: &[(Uuid, String)]) {
    #[cfg(target_os = "android")]
    {
        use hobel::app_shortcuts::{Action, publish};
        static LAST: std::sync::Mutex<Option<Vec<(Uuid, String)>>> = std::sync::Mutex::new(None);
        let recent = &recent[..recent.len().min(4)];
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_deref() == Some(recent) {
            return;
        }
        *last = Some(recent.to_vec());
        drop(last);
        let actions = recent
            .iter()
            .map(|(id, label)| {
                Action::new(id.to_string(), label, format!("openterm://connect/{id}"))
            })
            .collect();
        publish(actions, |result| {
            if let Err(error) = result {
                *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
                eprintln!("Could not publish recent hosts: {error:?}");
            }
        });
    }
    #[cfg(not(target_os = "android"))]
    let _ = recent;
}

pub(crate) fn refresh(vault: &openterm_core::Vault) {
    #[cfg(target_os = "android")]
    {
        let mut hosts = Vec::with_capacity(4);
        for host in &vault.hosts {
            let Some(date) = host.last_connected_at else {
                continue;
            };
            let index =
                hosts.partition_point(|h: &&openterm_core::Host| h.last_connected_at >= Some(date));
            if index < 4 {
                if hosts.len() == 4 {
                    hosts.pop();
                }
                hosts.insert(index, host);
            }
        }
        let recent: Vec<_> = hosts
            .into_iter()
            .map(|h| {
                (
                    h.id,
                    if h.label.trim().is_empty() {
                        h.hostname.clone()
                    } else {
                        h.label.clone()
                    },
                )
            })
            .collect();
        sync(&recent);
    }
    #[cfg(not(target_os = "android"))]
    let _ = vault;
}

#[cfg(test)]
#[test]
fn only_saved_host_routes_can_trigger_a_connection() {
    let id = Uuid::new_v4();
    let route = format!("openterm://connect/{id}");
    assert_eq!(parse_app_url(&route), Some(AppUrl::Connect(id)));
    for invalid in [
        format!("{route}?cmd=uptime"),
        format!("{route}/other"),
        format!("openterm://user@connect/{id}"),
        format!("ssh://connect/{id}"),
    ] {
        assert_eq!(parse_app_url(&invalid), None);
    }
}
