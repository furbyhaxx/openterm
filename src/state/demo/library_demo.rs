//! Sample keys, snippets, forwards and logs, and the scenes that open their pages.

use base64::Engine;
use chrono::{Duration, Utc};
use hobel::TextEdit;
use openterm_core::{
    ForwardKind, Host, Identity, KeyKind, KnownHostEntry, PortForwardRule, SessionLog, Snippet, SshKeyRecord,
};
use uuid::Uuid;

use super::section;
use crate::state::library_ui::{Deploy, KeyEditor, KeyMode, SnippetMode};
use crate::state::pages::Page;
use crate::state::types::VaultSection;
use crate::state::{ActiveForward, State};

const DEMO_PEM: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\n(demo)\n-----END OPENSSH PRIVATE KEY-----";

fn key(label: &str, kind: KeyKind, fp: &str, protected: bool, public_only: bool) -> SshKeyRecord {
    SshKeyRecord {
        id: Uuid::new_v4(),
        label: label.into(),
        kind,
        fingerprint_sha256: format!("SHA256:{fp}"),
        public_key_openssh: format!(
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{fp}Mock openterm@pixel"
        ),
        private_key_pem: (!public_only).then(|| DEMO_PEM.to_owned()),
        passphrase: protected.then(|| "demo".to_owned()),
        certificate_openssh: None,
        source_path: None,
        updated_at: Utc::now(),
    }
}

fn known(pattern: &str, algorithm: &str, fp: &str) -> KnownHostEntry {
    KnownHostEntry {
        id: Uuid::new_v4(),
        host_pattern: pattern.into(),
        algorithm: algorithm.into(),
        public_key_base64: "AAAAC3NzaC1lZDI1NTE5AAAAIDemo".into(),
        fingerprint_sha256: format!("SHA256:{fp}"),
        trusted_at: Utc::now(),
    }
}

fn snippet(label: &str, script: &str, folder: Option<&str>, tags: &[&str]) -> Snippet {
    Snippet {
        id: Uuid::new_v4(),
        label: label.into(),
        script: script.into(),
        folder: folder.map(str::to_owned),
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        updated_at: Utc::now(),
    }
}

fn rule(label: &str, host_id: Uuid, kind: ForwardKind, bind: (&str, u16), target: (&str, u16)) -> PortForwardRule {
    PortForwardRule {
        id: Uuid::new_v4(),
        label: label.into(),
        host_id,
        kind,
        bind_host: bind.0.into(),
        bind_port: bind.1,
        target_host: target.0.into(),
        target_port: target.1,
        auto_start: false,
        updated_at: Utc::now(),
    }
}

fn terminal_text(lines: usize) -> String {
    use std::fmt::Write as _;
    const PROMPT: &str = "\u{1b}[1;32mfurbyhaxx@devsrv01\u{1b}[0m:\u{1b}[1;34m~/openterm\u{1b}[0m$ ";
    let mut out = format!("{PROMPT}cargo build --release\r\n");
    for i in 0..lines {
        let _ = write!(
            out,
            "\u{1b}[32m   Compiling\u{1b}[0m crate-{i:02} v0.{}.{} (/mnt/Projects/openterm/crates/crate-{i:02})\r\n",
            i % 7,
            i % 3
        );
    }
    out.push_str("\u{1b}[1;32m    Finished\u{1b}[0m `release` profile [optimized] target(s) in 41.20s\r\n");
    let _ = write!(out, "{PROMPT}sudo systemctl restart kache-root\r\n{PROMPT}");
    out
}

fn log(host: &Host, hours_ago: i64, minutes: i64, marked: bool, comment: &str, content: String) -> SessionLog {
    let started_at = Utc::now() - Duration::hours(hours_ago);
    SessionLog {
        id: Uuid::new_v4(),
        host_id: Some(host.id),
        host_label: host.label.clone(),
        started_at,
        ended_at: Some(started_at + Duration::minutes(minutes)),
        bookmarked: marked,
        comment: comment.into(),
        content,
    }
}

/// Fills the vault's library: keys, logins, known hosts, snippets, forwards and logs. Hosts
/// are linked to keys and logins so the "used by" lists have something to show.
pub(super) fn fill(state: &mut State, hosts: [&mut Host; 4]) {
    let [h1, h2, h3, h4] = hosts;
    let ed = key("~/.ssh/id_ed25519", KeyKind::Ed25519, "k9xJ2f3pQ7mR8sT1uV4wX6yZ0aB2cD5eF8gH1iJ4kL0", false, false);
    let pixel = key("Pixel 10", KeyKind::Ed25519, "Qm4vN8pLx2Zr7TgYb1cHd9Ke5WsUa3JfX6oVi0AtP2E", true, false);
    let farm = key(
        "Deploy key for the build farm and the staging network",
        KeyKind::Rsa,
        "Wd7Rb3NyKs9LhVt1ZcQx5MgJe2UoAf8PiXl4Hn6YrT0",
        false,
        false,
    );
    let colleague = key("colleague-laptop", KeyKind::EcdsaP256, "Bn2Fk8TzQe5XyCj1LdVh7WaRm3SgUo9NpI4Yt6KxA0E", false, true);
    h1.key_id = Some(pixel.id);
    h2.key_id = Some(ed.id);
    h4.key_id = Some(ed.id);
    let work = Identity {
        id: Uuid::new_v4(),
        label: "Work login".into(),
        username: "furbyhaxx".into(),
        password: None,
        key_id: Some(pixel.id),
        updated_at: Utc::now(),
    };
    let router = Identity {
        id: Uuid::new_v4(),
        label: "Router admin".into(),
        username: "vyos".into(),
        password: Some("demo".into()),
        key_id: None,
        updated_at: Utc::now(),
    };
    h3.identity_id = Some(router.id);
    state.vault.keys = vec![ed, pixel, farm, colleague];
    state.vault.identities = vec![work, router];
    state.vault.known_hosts = vec![
        known("10.0.55.50", "ssh-ed25519", "k9xJ2f3pQ7mR8sT1uV4wX6yZ0aB2cD5eF8gH1iJ4kL0"),
        known("stor01.lan", "ssh-ed25519", "Hp3Zt8WqLk1Rv6NxCy4Bj9MaEs2UdFo7GiTl5KnYe0A"),
        known("10.10.190.21", "ecdsa-sha2-nistp256", "Vc9Xr2JmPb5NtLk8ZyHd1QeWs4UaFo7GiTn3KlYa6R0"),
        known("[10.10.10.10]:10022", "ssh-ed25519", "Rj5Ky1NvTb8ZxLm3CqHd7WaEs2UoFg9PiTn4KlYe6A0"),
        known("github.com", "ssh-ed25519", "+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU"),
        known("git.viitrium.io", "rsa-sha2-512", "Tl8Qe4NzRb1XyKm6CjHd3WaVs9UoFg2PiTn7KlYr5A0"),
        known("backup.example.org", "ssh-ed25519", "Mx2Zk7TvLb4NqRy9CjHd1WaEs6UoFg3PiTn8KlYe5A0"),
        known("[2001:db8::21]:2222", "ssh-ed25519", "Ya6Jr3NxTb9ZvLm2CqHd5WkEs8UoFg1PiTn4KlYe7A0"),
    ];
    state.vault.snippets = vec![
        snippet("Restart service", "sudo systemctl restart {{service}}", Some("System"), &["systemd"]),
        snippet("Follow journal", "journalctl -fu {{service}} -n 100", Some("System"), &["systemd", "logs"]),
        snippet("Disk usage", "df -h", Some("System"), &[]),
        snippet(
            "Update everything",
            "sudo pacman -Syu\nsudo pacman -Rns $(pacman -Qtdq)\nflatpak update -y",
            Some("System"),
            &["pacman"],
        ),
        snippet("List containers", "docker ps --format 'table {{.Names}}\\t{{.Status}}'", Some("Docker"), &[]),
        snippet("Prune images", "docker image prune -af", Some("Docker"), &[]),
        snippet("Compose up", "docker compose -f {{file}} up -d", Some("Docker"), &["compose"]),
        snippet("Tail nginx errors", "sudo tail -f /var/log/nginx/error.log", None, &[]),
        snippet("Pull every repo", "for d in */; do (cd \"$d\" && git pull --ff-only); done", None, &["git"]),
        snippet(
            "Sync a folder to a server",
            "rsync -avz --progress --delete -e \"ssh -p {{port}}\" {{source}} {{user}}@{{host}}:{{destination}}",
            None,
            &["rsync"],
        ),
    ];
    let grafana = rule("Grafana UI", h1.id, ForwardKind::Local, ("127.0.0.1", 3000), ("localhost", 3000));
    let socks = rule("Lab SOCKS5", h3.id, ForwardKind::DynamicSocks5, ("127.0.0.1", 1080), ("", 0));
    let mut postgres = rule("Postgres on prod", h4.id, ForwardKind::Local, ("0.0.0.0", 5432), ("db.internal", 5432));
    postgres.auto_start = true;
    let hook = rule("Webhook receiver", h1.id, ForwardKind::Remote, ("127.0.0.1", 8080), ("localhost", 9000));
    state.active_forwards = vec![
        ActiveForward {
            rule: grafana.clone(),
            handle: None,
            status: "Active".into(),
            active: true,
        },
        ActiveForward {
            rule: socks.clone(),
            handle: None,
            status: "Another program on this device already uses port 1080.".into(),
            active: false,
        },
    ];
    state.vault.port_forwards = vec![grafana, socks, postgres, hook];
    state.vault.session_logs = vec![
        log(h1, 1, 48, true, "Deployed kache update", terminal_text(60)),
        log(h2, 3, 6, false, "", "zpool status\r\n  pool: pool1\r\n state: ONLINE\r\n".into()),
        log(h3, 27, 12, false, "Checked the firewall rules", "show firewall\r\n".into()),
        log(h4, 96, 95, true, "", terminal_text(8)),
        log(h1, 24 * 400, 4, false, "", "uptime\r\n".into()),
    ];
}


pub(super) fn keychain_empty(s: &mut State) {
    section(s, VaultSection::Keychain);
    s.vault.keys.clear();
    s.vault.identities.clear();
    s.vault.known_hosts.clear();
}

pub(super) fn key_detail(s: &mut State) {
    section(s, VaultSection::Keychain);
    let id = s.vault.keys[1].id;
    s.open_key_detail(id);
}

pub(super) fn key_deploy(s: &mut State) {
    key_detail(s);
    let host = s.vault.hosts[1].clone();
    s.library.keys.detail.deploy = Deploy::Added {
        host_id: host.id,
        host: host.label,
    };
}

pub(super) fn key_deploy_failed(s: &mut State) {
    key_detail(s);
    s.library.keys.detail.deploy = Deploy::Failed {
        host: "pve01".into(),
        reason: "authentication failed for root@10.10.190.21".into(),
    };
}

pub(super) fn key_editor(s: &mut State) {
    section(s, VaultSection::Keychain);
    s.open_key_editor(KeyMode::Generate);
}

pub(super) fn key_import(s: &mut State) {
    section(s, VaultSection::Keychain);
    let mut header = b"openssh-key-v1\0".to_vec();
    header.extend_from_slice(&10u32.to_be_bytes());
    header.extend_from_slice(b"aes256-ctr");
    header.extend_from_slice(&[0; 60]);
    let body = base64::engine::general_purpose::STANDARD.encode(header);
    let mut editor = KeyEditor::new(KeyMode::Import);
    editor.label = TextEdit::new("id_ed25519");
    editor.pem = TextEdit::new(format!(
        "-----BEGIN OPENSSH PRIVATE KEY-----\n{body}\n-----END OPENSSH PRIVATE KEY-----"
    ));
    editor.passphrase_error = Some("That passphrase does not open the key.".into());
    s.library.keys.editor = editor;
    s.open_page(Page::KeyEditor);
}

pub(super) fn login_editor(s: &mut State) {
    section(s, VaultSection::Keychain);
    let id = s.vault.identities[0].id;
    s.open_login_editor(Some(id));
}

pub(super) fn known_hosts(s: &mut State) {
    section(s, VaultSection::Keychain);
    s.open_page(Page::KnownHosts);
}

pub(super) fn known_hosts_empty(s: &mut State) {
    known_hosts(s);
    s.vault.known_hosts.clear();
}

pub(super) fn snippets_empty(s: &mut State) {
    section(s, VaultSection::Snippets);
    s.vault.snippets.clear();
}

pub(super) fn snippet_editor(s: &mut State) {
    section(s, VaultSection::Snippets);
    let id = s.vault.snippets[9].id;
    s.open_snippet_editor(Some(id));
}

pub(super) fn snippet_prompt(s: &mut State) {
    section(s, VaultSection::Snippets);
    let (id, session) = (s.vault.snippets[9].id, s.sessions[0].id);
    s.run_snippet(id, session, SnippetMode::Run);
}

pub(super) fn snippet_actions(s: &mut State) {
    section(s, VaultSection::Snippets);
    let id = s.vault.snippets[0].id;
    s.snippet_actions(id);
}

pub(super) fn forwards_empty(s: &mut State) {
    section(s, VaultSection::PortForwards);
    s.vault.port_forwards.clear();
    s.active_forwards.clear();
}

pub(super) fn forward_editor(s: &mut State) {
    section(s, VaultSection::PortForwards);
    let id = s.vault.port_forwards[0].id;
    s.open_forward_editor(Some(id));
}

pub(super) fn forward_errors(s: &mut State) {
    section(s, VaultSection::PortForwards);
    s.open_forward_editor(None);
    let editor = &mut s.library.forwards.editor;
    editor.host_id = None;
    editor.bind_port = TextEdit::new("3000");
    editor.target_host = TextEdit::new("");
    editor.target_port = TextEdit::new("99999");
    editor.tried = true;
}

pub(super) fn forward_actions(s: &mut State) {
    section(s, VaultSection::PortForwards);
    let id = s.vault.port_forwards[0].id;
    s.forward_actions(id);
}

pub(super) fn logs_empty(s: &mut State) {
    section(s, VaultSection::Logs);
    s.vault.session_logs.clear();
}

pub(super) fn logs_off(s: &mut State) {
    logs_empty(s);
    s.vault.settings.save_session_logs = false;
}

pub(super) fn log_detail(s: &mut State) {
    section(s, VaultSection::Logs);
    let id = s.vault.session_logs[0].id;
    s.open_log(id);
}

pub(super) fn log_search(s: &mut State) {
    log_detail(s);
    s.library.logs.view.search = TextEdit::new("crate-1");
    s.library.logs.view.refilter();
}

