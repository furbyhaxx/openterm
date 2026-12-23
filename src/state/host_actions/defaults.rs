//! What a host takes from its group when it leaves a field at its default.

use openterm_core::{Group, Host, Identity, ZellijPolicy};
use uuid::Uuid;

use crate::state::State;

/// Groups can sit in each other; a chain longer than this is a loop.
const MAX_DEPTH: usize = 16;

impl State {
    /// The group `gid` and the groups above it, nearest first.
    pub fn group_chain(&self, gid: Option<Uuid>) -> Vec<&Group> {
        let mut chain: Vec<&Group> = Vec::new();
        let mut next = gid;
        while let Some(id) = next {
            let Some(group) = self.vault.groups.iter().find(|g| g.id == id) else {
                break;
            };
            if chain.len() >= MAX_DEPTH || chain.iter().any(|g| g.id == id) {
                break;
            }
            chain.push(group);
            next = group.parent_id;
        }
        chain
    }

    /// `Parent / Child`.
    pub fn group_path(&self, gid: Uuid) -> String {
        let mut names: Vec<&str> = self
            .group_chain(Some(gid))
            .into_iter()
            .map(|g| g.name.as_str())
            .collect();
        names.reverse();
        names.join(" / ")
    }

    /// `gid` and every group inside it.
    pub fn group_subtree(&self, gid: Uuid) -> Vec<Uuid> {
        let mut found = vec![gid];
        let mut at = 0;
        while let Some(&parent) = found.get(at) {
            for g in &self.vault.groups {
                if g.parent_id == Some(parent) && !found.contains(&g.id) {
                    found.push(g.id);
                }
            }
            at += 1;
        }
        found
    }

    /// How many hosts are in `gid` or in a group inside it.
    pub fn group_count(&self, gid: Uuid) -> usize {
        let tree = self.group_subtree(gid);
        self.vault
            .hosts
            .iter()
            .filter(|h| h.group_id.is_some_and(|g| tree.contains(&g)))
            .count()
    }

    /// The shared login the host uses: its own, or the nearest group's.
    pub fn effective_identity_id(&self, host: &Host) -> Option<Uuid> {
        host.identity_id.or_else(|| {
            self.group_chain(host.group_id)
                .into_iter()
                .find_map(|g| g.default_identity_id)
        })
    }

    pub fn effective_identity(&self, host: &Host) -> Option<&Identity> {
        let id = self.effective_identity_id(host)?;
        self.vault.identities.iter().find(|i| i.id == id)
    }

    /// The user the host signs in as: its own, the shared login's, or `root`.
    pub fn effective_username(&self, host: &Host) -> String {
        if !host.username.is_empty() {
            return host.username.clone();
        }
        self.effective_identity(host)
            .map(|i| i.username.clone())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| "root".into())
    }

    /// The terminal theme of the host: its own, the nearest group's, or `None` for the app's.
    pub fn effective_theme(&self, host: &Host) -> Option<String> {
        host.theme_id.clone().or_else(|| {
            self.group_chain(host.group_id)
                .into_iter()
                .find_map(|g| g.default_theme_id.clone())
        })
    }

    /// What the host does about Zellij. A host left at "detect" follows its group.
    pub fn effective_zellij(&self, host: &Host) -> ZellijPolicy {
        if host.zellij != ZellijPolicy::Detect {
            return host.zellij.clone();
        }
        self.group_chain(host.group_id)
            .into_iter()
            .find_map(|g| g.default_zellij.clone())
            .unwrap_or(ZellijPolicy::Detect)
    }
}
