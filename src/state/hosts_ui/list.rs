//! What the host list shows for the search text and the group filter.

use openterm_core::{parse_quick_connect, Host, QuickConnectTarget};
use uuid::Uuid;

use super::GroupFilter;
use crate::state::State;

/// With more hosts than this, the list starts with the ones used last.
const RECENT_FROM: usize = 8;
const RECENT_COUNT: usize = 4;

/// The first row when the search text is an address: connect to it.
#[derive(Clone, Debug)]
pub struct QuickConnect {
    pub target: QuickConnectTarget,
    /// "Connect to user@host:port".
    pub title: String,
    /// "Connect to" or "Browse files on".
    pub action: &'static str,
    /// `user@host:port`, leaving out what is the default.
    pub address: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionKind {
    Pinned,
    Recent,
    Group(Option<Uuid>),
    /// Everything that matched, in one list.
    Matches,
}

pub struct HostSection<'a> {
    pub kind: SectionKind,
    pub title: Option<String>,
    pub hosts: Vec<&'a Host>,
}

pub struct HostList<'a> {
    pub quick: Option<QuickConnect>,
    pub sections: Vec<HostSection<'a>>,
}

impl HostList<'_> {
    pub fn host_count(&self) -> usize {
        self.sections.iter().map(|s| s.hosts.len()).sum()
    }

    /// The host Enter would connect to when there is no address row.
    pub fn first_host(&self) -> Option<&Host> {
        self.sections.first().and_then(|s| s.hosts.first().copied())
    }
}

impl State {
    /// The rows for the current search text and group filter.
    pub fn host_list(&self) -> HostList<'_> {
        let query = self.hosts_ui.query.text.trim().to_owned();
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let filter = self.hosts_ui.filter;
        let in_filter: Vec<Uuid> = match filter {
            GroupFilter::Group(g) => self.group_subtree(g),
            _ => Vec::new(),
        };
        let mut hosts: Vec<&Host> = self
            .vault
            .hosts
            .iter()
            .filter(|h| match filter {
                GroupFilter::All => true,
                GroupFilter::Ungrouped => self.host_group(h).is_none(),
                GroupFilter::Group(_) => h.group_id.is_some_and(|g| in_filter.contains(&g)),
            })
            .filter(|h| words.iter().all(|w| self.host_haystack(h).contains(w)))
            .collect();
        hosts.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase()))
        });

        let quick = self.quick_connect_row(&query, hosts.is_empty());
        let searching = !words.is_empty();
        if searching || filter != GroupFilter::All {
            let sections = if hosts.is_empty() {
                Vec::new()
            } else {
                vec![HostSection {
                    kind: SectionKind::Matches,
                    title: None,
                    hosts,
                }]
            };
            return HostList { quick, sections };
        }
        HostList {
            quick,
            sections: self.all_sections(hosts),
        }
    }

    /// The whole list, in sections: pinned, recent, then one per group.
    fn all_sections<'a>(&'a self, hosts: Vec<&'a Host>) -> Vec<HostSection<'a>> {
        let mut sections: Vec<HostSection<'a>> = Vec::new();
        let mut rest: Vec<&Host> = Vec::new();
        let pinned: Vec<&Host> = hosts.iter().copied().filter(|h| h.pinned).collect();
        if !pinned.is_empty() {
            sections.push(HostSection {
                kind: SectionKind::Pinned,
                title: Some("Pinned".into()),
                hosts: pinned,
            });
        }
        for h in hosts.iter().copied().filter(|h| !h.pinned) {
            rest.push(h);
        }
        if hosts.len() > RECENT_FROM {
            let mut recent: Vec<&Host> = rest.iter().copied().filter(|h| h.last_connected_at.is_some()).collect();
            recent.sort_by_key(|h| std::cmp::Reverse(h.last_connected_at));
            recent.truncate(RECENT_COUNT);
            if !recent.is_empty() {
                rest.retain(|h| !recent.iter().any(|r| r.id == h.id));
                sections.push(HostSection {
                    kind: SectionKind::Recent,
                    title: Some("Recent".into()),
                    hosts: recent,
                });
            }
        }
        let mut groups: Vec<(String, Uuid)> = self
            .vault
            .groups
            .iter()
            .map(|g| (self.group_path(g.id), g.id))
            .collect();
        groups.sort_by_key(|(path, _)| path.to_lowercase());
        for (path, gid) in groups {
            let in_group: Vec<&Host> = rest.iter().copied().filter(|h| self.host_group(h) == Some(gid)).collect();
            if !in_group.is_empty() {
                sections.push(HostSection {
                    kind: SectionKind::Group(Some(gid)),
                    title: Some(path),
                    hosts: in_group,
                });
            }
        }
        let loose: Vec<&Host> = rest.iter().copied().filter(|h| self.host_group(h).is_none()).collect();
        if !loose.is_empty() {
            sections.push(HostSection {
                kind: SectionKind::Group(None),
                title: Some(if self.vault.groups.is_empty() { "Hosts" } else { "Ungrouped" }.into()),
                hosts: loose,
            });
        }
        if sections.len() == 1 {
            sections[0].title = None;
        }
        sections
    }

    /// Everything a search can match on, lower case.
    fn host_haystack(&self, h: &Host) -> String {
        let mut hay = format!(
            "{}\n{}\n{}\n{}\n{}",
            h.label,
            h.hostname,
            h.username,
            self.host_address(h),
            h.tags.join(" ")
        );
        if let Some(group) = self.host_group(h) {
            hay.push('\n');
            hay.push_str(&self.group_path(group));
        }
        hay.to_lowercase()
    }

    /// The group of `h`, `None` when it has none or the group is gone.
    pub fn host_group(&self, h: &Host) -> Option<Uuid> {
        h.group_id.filter(|g| self.vault.groups.iter().any(|x| x.id == *g))
    }

    /// The address row for search text that names a server, `None` for a plain word that
    /// matches a host.
    fn quick_connect_row(&self, query: &str, no_hosts: bool) -> Option<QuickConnect> {
        let target = parse_quick_connect(query).ok()?;
        let marked = query.contains(['@', ':'])
            || query.contains("://")
            || query.contains(char::is_whitespace)
            || is_dotted_address(&target.hostname);
        if !marked && !no_hosts {
            return None;
        }
        let plain = target.username.is_none() && !query.contains(char::is_whitespace) && target.path.is_none();
        if plain
            && self.vault.hosts.iter().any(|h| {
                h.hostname.eq_ignore_ascii_case(&target.hostname) && h.port == target.port
            })
        {
            return None;
        }
        let address = target_address(&target);
        let action = if target.protocol == "sftp" { "Browse files on" } else { "Connect to" };
        Some(QuickConnect {
            target,
            title: format!("{action} {address}"),
            action,
            address,
        })
    }
}

/// A complete dotted name or IPv4 address; `190.21` is a piece of one that a search may mean.
fn is_dotted_address(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() < 2 || parts.iter().any(|p| p.is_empty()) {
        return false;
    }
    if parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())) {
        return parts.len() == 4;
    }
    parts.last().is_some_and(|tld| tld.bytes().any(|b| b.is_ascii_alphabetic()))
}

/// `user@host:port`, leaving out what is the default.
pub fn target_address(t: &QuickConnectTarget) -> String {
    let user = t.username.as_deref().map(|u| format!("{u}@")).unwrap_or_default();
    let host = if t.hostname.contains(':') {
        format!("[{}]", t.hostname)
    } else {
        t.hostname.clone()
    };
    if t.port == 22 {
        format!("{user}{host}")
    } else {
        format!("{user}{host}:{}", t.port)
    }
}
