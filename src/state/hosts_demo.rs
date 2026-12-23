//! Demo scenes of the Hosts screens and the Connections tab: plenty of hosts, long and short
//! names, groups inside groups, and every state of a connection.

use std::net::Ipv4Addr;

use chrono::{Duration, Utc};
use openterm_core::{Group, Host, HostOsIcon, Identity, PortForwardRule, ZellijPolicy};
use openterm_ssh::{LanHost, LanNet};
use uuid::Uuid;

use super::hosts_ui::{FormSection, GroupFilter, ScanPhase};
use openterm_ssh::sftp::SftpErrorKind;

use super::sftp_state::{Load, LoadFailure};
use super::types::{ActiveForward, ConnectionStatus, MainTab, TerminalSession};
use super::SftpTab;
use super::{demo, State};

pub fn hosts_group(s: &mut State) {
    many(s);
    let work = s.vault.groups.iter().find(|g| g.name == "Work").map(|g| g.id);
    s.hosts_ui.filter = work.map_or(GroupFilter::All, GroupFilter::Group);
}

pub fn hosts_search_address(s: &mut State) {
    many(s);
    s.hosts_ui.query = hobel::TextEdit::new("deploy@build.example.com:2222");
}

pub fn hosts_search(s: &mut State) {
    many(s);
    s.hosts_ui.query = hobel::TextEdit::new("pve");
}

pub fn host_new(s: &mut State) {
    many(s);
    s.new_host();
}

pub fn host_edit(s: &mut State) {
    many(s);
    edit_named(s, "devsrv01");
}

pub fn host_edit_open(s: &mut State) {
    many(s);
    edit_named(s, "build-runner");
    s.hosts_ui.host.open = vec![
        FormSection::Organise,
        FormSection::Connection,
        FormSection::Terminal,
        FormSection::Files,
        FormSection::Environment,
        FormSection::Notes,
    ];
}

pub fn host_edit_errors(s: &mut State) {
    many(s);
    s.new_host();
    s.hosts_ui.host.inputs.hostname = hobel::TextEdit::new("not a host");
    s.hosts_ui.host.inputs.port = hobel::TextEdit::new("99999");
    s.hosts_ui.host.open.push(FormSection::Connection);
    s.hosts_ui.host.inputs.socks5 = hobel::TextEdit::new("proxy");
    s.hosts_ui.host.tried_save = true;
}

pub fn group_edit(s: &mut State) {
    many(s);
    let id = s.vault.groups.iter().find(|g| g.name == "Homelab").map(|g| g.id);
    if let Some(id) = id {
        s.edit_group(id);
    }
}

pub fn discovery_scan(s: &mut State) {
    many(s);
    discovery(s, false);
}

pub fn discovery_found(s: &mut State) {
    many(s);
    discovery(s, true);
}

pub fn connections_empty(s: &mut State) {
    many(s);
    s.sessions.clear();
    s.sftp_tabs.clear();
    s.active_forwards.clear();
    s.main_tab = MainTab::Connections;
}

fn edit_named(s: &mut State, label: &str) {
    if let Some(id) = s.vault.hosts.iter().find(|h| h.label == label).map(|h| h.id) {
        s.edit_host(id);
    }
}

fn group(name: &str, parent: Option<Uuid>) -> Group {
    Group {
        id: Uuid::new_v4(),
        name: name.into(),
        parent_id: parent,
        default_identity_id: None,
        default_theme_id: None,
        default_zellij: None,
        updated_at: Utc::now(),
    }
}

fn host(label: &str, address: &str, user: &str, os: HostOsIcon, group: Option<Uuid>, minutes_ago: Option<i64>) -> Host {
    let mut h = Host::new(label, address);
    h.username = user.into();
    h.os_icon = os;
    h.group_id = group;
    h.last_connected_at = minutes_ago.map(|m| Utc::now() - Duration::minutes(m));
    h
}

/// Fourteen hosts in four groups, some pinned, some used recently.
pub fn many(s: &mut State) {
    demo::sample(s);
    let homelab = s.vault.groups.iter().find(|g| g.name == "Homelab").map(|g| g.id);
    let network = s.vault.groups.iter().find(|g| g.name == "Network").map(|g| g.id);
    let work = group("Work", None);
    let prod = group("Production", Some(work.id));
    let (work_id, prod_id) = (work.id, prod.id);
    s.vault.groups.extend([work, prod]);
    s.vault.identities.push(Identity {
        id: Uuid::new_v4(),
        label: "Work login".into(),
        username: "deploy".into(),
        password: None,
        key_id: s.vault.keys.first().map(|k| k.id),
        updated_at: Utc::now(),
    });
    let mut web = host("web-eu-central-1a.prod.example.com", "10.20.0.11", "deploy", HostOsIcon::Ubuntu, Some(prod_id), Some(12));
    web.tags = vec!["prod".into(), "nginx".into()];
    let mut db = host("db-primary", "10.20.0.31", "postgres", HostOsIcon::Debian, Some(prod_id), Some(45));
    db.pinned = true;
    db.zellij = ZellijPolicy::AutoAttach { session: "ops".into() };
    let mut runner = host("build-runner", "build.example.com", "ci", HostOsIcon::Fedora, Some(work_id), Some(300));
    runner.port = 2222;
    runner.tags = vec!["ci".into(), "arm64".into()];
    runner.notes = "Runs the nightly release builds.\nRestart the agent with systemctl --user restart runner.".into();
    runner.env_vars = vec![("CI".into(), "1".into()), ("LANG".into(), "C.UTF-8".into())];
    runner.socks5_proxy = Some("127.0.0.1:1080".into());
    runner.default_sftp_path = Some("/srv/builds".into());
    runner.startup_command = Some("tmux attach || tmux new".into());
    runner.theme_id = Some("tokyo-night".into());
    runner.font_size = Some(14);
    let mut hosts = vec![
        web,
        db,
        runner,
        host("staging", "10.20.1.5", "deploy", HostOsIcon::Ubuntu, Some(work_id), None),
        host("nas", "10.10.190.41", "admin", HostOsIcon::Freebsd, homelab, Some(5)),
        host("home-assistant", "10.0.55.60", "root", HostOsIcon::Docker, homelab, None),
        host("pi-hole", "10.0.55.2", "pi", HostOsIcon::Debian, homelab, Some(2000)),
        host("core-switch", "10.10.10.2", "admin", HostOsIcon::Router, network, None),
        host("mac-mini", "10.0.55.70", "furby", HostOsIcon::Macos, None, Some(900)),
        host("windows-vm", "10.0.55.81", "Administrator", HostOsIcon::Windows, None, None),
    ];
    hosts[3].tags = vec!["staging".into()];
    s.vault.hosts.extend(hosts);
    s.vault.hosts.sort_by(|a, b| a.label.cmp(&b.label));
    if let Some(h) = s.vault.hosts.iter_mut().find(|h| h.label == "pve01") {
        h.last_connected_at = Some(Utc::now() - Duration::minutes(25));
    }
}

/// Three hosts and no groups.
pub fn few(s: &mut State) {
    demo::sample(s);
    s.vault.groups.clear();
    s.vault.hosts.truncate(3);
    for h in &mut s.vault.hosts {
        h.group_id = None;
    }
    s.sessions.clear();
}

fn discovery(s: &mut State, done: bool) {
    let known = s.vault.hosts.first().map(|h| h.hostname.clone()).unwrap_or_default();
    let known_addr = known.parse::<Ipv4Addr>().unwrap_or(Ipv4Addr::new(10, 0, 55, 50));
    let mut found = vec![
        LanHost {
            addr: known_addr,
            name: Some("devsrv01.lan".into()),
            banner: Some("SSH-2.0-OpenSSH_9.9".into()),
        },
        LanHost {
            addr: Ipv4Addr::new(10, 0, 55, 2),
            name: Some("pihole.lan".into()),
            banner: Some("SSH-2.0-OpenSSH_9.2p1 Debian-2+deb12u3".into()),
        },
    ];
    if done {
        found.extend([
            LanHost {
                addr: Ipv4Addr::new(10, 0, 55, 14),
                name: None,
                banner: Some("SSH-2.0-dropbear_2022.83".into()),
            },
            LanHost {
                addr: Ipv4Addr::new(10, 0, 55, 33),
                name: Some("printer-office-3rd-floor-east-wing.lan".into()),
                banner: None,
            },
            LanHost {
                addr: Ipv4Addr::new(10, 0, 55, 81),
                name: Some("windows-vm.lan".into()),
                banner: Some("SSH-2.0-OpenSSH_for_Windows_9.5".into()),
            },
        ]);
    }
    found.sort_by_key(|f| f.addr);
    let scan = &mut s.hosts_ui.scan;
    scan.found = found;
    scan.nets = vec![LanNet { local: Ipv4Addr::new(10, 0, 55, 12), prefix_len: 24 }];
    scan.phase = if done { ScanPhase::Done { stopped: false } } else { ScanPhase::Scanning };
    s.open_page(super::pages::Page::Discovery);
}

/// Every state of a connection in one list.
pub fn connections(s: &mut State) {
    many(s);
    s.main_tab = MainTab::Connections;
    let ids: Vec<(Uuid, String, String)> = s
        .vault
        .hosts
        .iter()
        .map(|h| (h.id, h.label.clone(), s.host_address(h)))
        .collect();
    let pick = |name: &str| ids.iter().find(|(_, l, _)| l == name).cloned();
    let mut add = |name: &str, status: ConnectionStatus, text: &str, minutes: i64| {
        if let Some((id, label, address)) = pick(name) {
            let mut sess = TerminalSession::new(Uuid::new_v4(), Some(id), label, address, 80, 24, 100);
            sess.status = status;
            sess.status_text = text.into();
            sess.started_at = Utc::now() - Duration::minutes(minutes);
            s.sessions.push(sess);
        }
    };
    add("db-primary", ConnectionStatus::Connected, "Connected", 134);
    add("build-runner", ConnectionStatus::Connecting, "Reconnecting (attempt 2)...", 1);
    add("staging", ConnectionStatus::Error, "10.20.1.5:22 refused the connection. Is SSH running on that port?", 3);
    add("nas", ConnectionStatus::Closed, "The shell ended normally.", 60);
    if let Some(first) = s.sftp_tabs.first() {
        let mut failed = SftpTab::new(first.host_id, "build-runner".into(), "/srv/builds/releases/2026-12".into());
        failed.load = Load::Failed(LoadFailure {
            kind: SftpErrorKind::Other,
            words: "Permission denied (publickey)".into(),
        });
        s.sftp_tabs.push(failed);
    }
    s.active_forwards.push(ActiveForward {
        rule: PortForwardRule {
            id: Uuid::new_v4(),
            label: "Grafana UI".into(),
            host_id: s.vault.hosts.first().map_or_else(Uuid::new_v4, |h| h.id),
            kind: openterm_core::ForwardKind::Local,
            bind_host: "127.0.0.1".into(),
            bind_port: 3000,
            target_host: "127.0.0.1".into(),
            target_port: 3000,
            auto_start: false,
            updated_at: Utc::now(),
        },
        handle: None,
        status: "Active".into(),
        active: true,
    });
}
