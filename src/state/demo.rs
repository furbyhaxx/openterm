use chrono::Utc;
use openterm_core::{
    AppearanceMode, ForwardKind, Group, Host, HostOsIcon, KeyKind, PortForwardRule, SessionLog, SshKeyRecord,
    ZellijPolicy,
};
use openterm_ssh::{SftpEntry, TransferDirection, TransferProgress, TransferStatus};
use openterm_zellij::{ZellijInputMode, ZellijPane, ZellijSession, ZellijTab};
use uuid::Uuid;

use super::overlays::Prompt;
use super::terminal_demo;
use super::types::{ConnectionStatus, MainTab, SftpTab, TerminalSession, VaultSection};
use super::{State, VaultGate};

/// Screens for `--scene <name>`: sample data plus the view that is open. They follow `--theme`.
pub const SCENES: &[(&str, fn(&mut State))] = &[
    ("vault", sample),
    ("empty", |s| {
        s.demo_scene = true;
        s.vault.settings.appearance = AppearanceMode::System;
    }),
    ("terminal", |s| {
        sample(s);
        s.active_session = s.sessions.first().map(|x| x.id);
    }),
    ("terminal-connecting", terminal_demo::connecting),
    ("terminal-failed", terminal_demo::failed),
    ("terminal-closed", terminal_demo::closed),
    ("terminal-search", terminal_demo::search),
    ("terminal-newlines", terminal_demo::newlines),
    ("terminal-link", terminal_demo::link),
    ("terminal-zellij", terminal_demo::zellij),
    ("terminal-tools", terminal_demo::tools),
    ("connections", |s| tab(s, MainTab::Connections)),
    ("sftp", |s| tab(s, MainTab::Sftp)),
    ("settings", |s| tab(s, MainTab::Settings)),
    ("keychain", |s| section(s, VaultSection::Keychain)),
    ("snippets", |s| section(s, VaultSection::Snippets)),
    ("forwards", |s| section(s, VaultSection::PortForwards)),
    ("logs", |s| section(s, VaultSection::Logs)),
    ("lock", |s| {
        sample(s);
        s.gate = VaultGate::Locked(Some("Fingerprint not recognised.".into()));
    }),
    ("unreadable", |s| {
        sample(s);
        s.gate = VaultGate::Unreadable("The key for this vault is missing.".into());
    }),
    ("confirm", |s| {
        sample(s);
        s.ask_start_fresh();
    }),
    ("prompt", |s| {
        sample(s);
        let rename = Prompt::new("Rename group", "Name", "Rename", |_, _, _| {});
        s.ask_text(rename.initial("Homelab"));
    }),
    ("palette", |s| {
        sample(s);
        s.active_session = s.sessions.first().map(|x| x.id);
        s.open_palette();
    }),
    ("notices", |s| {
        sample(s);
        s.notify("Connect to a host first, then share the text again.");
        s.notify_error("The vault could not be saved: no space left on device");
    }),
];

#[cfg(test)]
pub fn apply_scene(state: &mut State, name: &str) {
    let scene = SCENES.iter().find(|(n, _)| *n == name).expect("a scene with this name");
    scene.1(state);
}

fn tab(s: &mut State, tab: MainTab) {
    sample(s);
    s.main_tab = tab;
}

fn section(s: &mut State, section: VaultSection) {
    sample(s);
    s.vault_section = section;
}

/// A realistic set of hosts, keys, sessions and transfers.
fn sample(state: &mut State) {
    state.demo_scene = true;
    state.vault.settings.appearance = AppearanceMode::System;
    let prod_id = Uuid::new_v4();
    let lab_id = Uuid::new_v4();
    state.vault.groups = vec![
        Group {
            id: prod_id,
            name: "Homelab".into(),
            parent_id: None,
            default_identity_id: None,
            default_theme_id: None,
            default_zellij: Some(ZellijPolicy::Detect),
            updated_at: Utc::now(),
        },
        Group {
            id: lab_id,
            name: "Network".into(),
            parent_id: None,
            default_identity_id: None,
            default_theme_id: None,
            default_zellij: Some(ZellijPolicy::Off),
            updated_at: Utc::now(),
        },
    ];

    let mut h1 = Host::new("devsrv01", "10.0.55.50");
    h1.username = "furbyhaxx".into();
    h1.os_icon = HostOsIcon::Arch;
    h1.group_id = Some(prod_id);
    h1.tags = vec!["rust".into(), "zellij".into()];
    h1.pinned = true;
    h1.zellij = ZellijPolicy::AutoAttach {
        session: "main".into(),
    };
    h1.last_connected_at = Some(Utc::now());

    let mut h2 = Host::new("stor01", "10.10.190.41");
    h2.username = "iagent".into();
    h2.os_icon = HostOsIcon::Freebsd;
    h2.group_id = Some(prod_id);
    h2.tags = vec!["nas".into(), "zfs".into()];

    let mut h3 = Host::new("fw01", "10.10.10.10");
    h3.username = "vyos".into();
    h3.port = 10022;
    h3.os_icon = HostOsIcon::Router;
    h3.group_id = Some(lab_id);
    h3.tags = vec!["gateway".into()];
    h3.zellij = ZellijPolicy::Off;

    let mut h4 = Host::new("pve01", "10.10.190.21");
    h4.username = "root".into();
    h4.os_icon = HostOsIcon::Debian;
    h4.group_id = Some(prod_id);
    h4.tags = vec!["proxmox".into()];

    state.vault.port_forwards = vec![
        PortForwardRule {
            id: Uuid::new_v4(),
            label: "Grafana UI".into(),
            host_id: h1.id,
            kind: ForwardKind::Local,
            bind_host: "127.0.0.1".into(),
            bind_port: 3000,
            target_host: "127.0.0.1".into(),
            target_port: 3000,
            auto_start: false,
            updated_at: Utc::now(),
        },
        PortForwardRule {
            id: Uuid::new_v4(),
            label: "Lab SOCKS5".into(),
            host_id: h3.id,
            kind: ForwardKind::DynamicSocks5,
            bind_host: "127.0.0.1".into(),
            bind_port: 1080,
            target_host: String::new(),
            target_port: 0,
            auto_start: false,
            updated_at: Utc::now(),
        },
    ];

    state.vault.keys.push(SshKeyRecord {
        id: Uuid::new_v4(),
        label: "~/.ssh/id_ed25519".into(),
        kind: KeyKind::Ed25519,
        fingerprint_sha256: "SHA256:k9xJ2f3pQ7mR8sT1uV4wX6yZ0aB2cD5eF8gH1iJ4kL0".into(),
        public_key_openssh: "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMockKeyForPreviewOnly openterm".into(),
        private_key_pem: None,
        passphrase: None,
        certificate_openssh: None,
        source_path: Some("~/.ssh/id_ed25519".into()),
        updated_at: Utc::now(),
    });

    state.vault.session_logs.push(SessionLog {
        id: Uuid::new_v4(),
        host_id: Some(h1.id),
        host_label: "devsrv01".into(),
        started_at: Utc::now(),
        ended_at: Some(Utc::now()),
        bookmarked: true,
        comment: "Deployed kache update".into(),
        content: "cargo build --release\nsudo systemctl restart kache-root".into(),
    });

    let h1_id = h1.id;
    let h2_id = h2.id;
    state.vault.hosts = vec![h1, h2, h3, h4];

    // Pre-create a rich terminal session with ANSI colors + Zellij tabs + inline Kitty image!
    let mut sess = TerminalSession::new(
        Uuid::new_v4(),
        Some(h1_id),
        "devsrv01".into(),
        "furbyhaxx@10.0.55.50".into(),
        60,
        24,
        2000,
    );
    sess.status = ConnectionStatus::Connected;
    sess.status_text = "Connected".into();
    sess.zellij.detected = true;
    sess.zellij.version = Some("zellij 0.46.1".into());
    sess.zellij.active_session = Some("main".into());
    sess.zellij.events_connected = true;
    sess.zellij.mode = ZellijInputMode::Normal;
    sess.zellij.sessions = vec![
        ZellijSession {
            name: "main".into(),
            exited: false,
            created: Some("18m 4s ago".into()),
            clients: Some(1),
        },
        ZellijSession {
            name: "deploy".into(),
            exited: false,
            created: Some("2h 5m 1s ago".into()),
            clients: Some(0),
        },
        ZellijSession {
            name: "old-build".into(),
            exited: true,
            created: Some("3days 1h 2m 9s ago".into()),
            clients: None,
        },
    ];
    sess.zellij.tabs = vec![
        ZellijTab {
            tab_id: 1,
            position: 0,
            name: "code".into(),
            active: true,
            fullscreen: false,
            sync_input: false,
            floating_visible: false,
            pane_count: 2,
        },
        ZellijTab {
            tab_id: 2,
            position: 1,
            name: "logs".into(),
            active: false,
            fullscreen: false,
            sync_input: false,
            floating_visible: false,
            pane_count: 1,
        },
        ZellijTab {
            tab_id: 3,
            position: 2,
            name: "monitor".into(),
            active: false,
            fullscreen: false,
            sync_input: false,
            floating_visible: true,
            pane_count: 3,
        },
    ];
    sess.zellij.panes = vec![
        demo_pane("terminal_1", 1, "fish", "fish", true, false),
        demo_pane("terminal_2", 1, "cargo watch", "cargo", false, false),
        demo_pane("terminal_3", 2, "journalctl", "journalctl", false, false),
        demo_pane("terminal_4", 3, "htop", "htop", false, false),
        demo_pane("terminal_5", 3, "scratch", "fish", false, true),
    ];
    sess.term.feed(
        b"\x1b[1;32mfurbyhaxx@devsrv01\x1b[0m:\x1b[1;34m~/openterm\x1b[0m$ zellij attach --create main\r\n\
\x1b[36m[zellij 0.46.1]\x1b[0m Attached to session \x1b[1mmain\x1b[0m (3 tabs, 6 panes)\r\n\
\x1b[1;32m>\x1b[0m uname -srm && uptime -p\r\n\
Linux 7.3.9-1-cachyos x86_64\r\n\
up 4 days, 11 hours, 23 minutes\r\n\
\x1b[1;32m>\x1b[0m kitty +kitten icat preview.png\r\n",
    );
    // Insert a crisp synthetic 64x40 RGBA gradient image to verify inline image overlay!
    let (w, h) = (96u32, 48u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 255) / w) as u8;
            let g = ((y * 255) / h) as u8;
            let b = (180u32.saturating_sub((x * 120) / w)) as u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    if let Ok(id) = sess.term.images.insert(Some(1), w, h, rgba) {
        let (abs_line, col) = sess.term.cursor_abs_pos();
        sess.term.images.place(openterm_term::ImagePlacement {
            placement_id: 1,
            image_id: id,
            abs_line,
            col,
            cols: 22,
            rows: 5,
            width_spec: openterm_term::graphics::ImageSizeSpec::Cells(22),
            height_spec: openterm_term::graphics::ImageSizeSpec::Cells(5),
            preserve_aspect: true,
            z_index: 1,
        });
        let px = hobel::Pixels::new();
        if let Some(img) = sess.term.images.get(id) {
            px.set_shared(img.width, img.height, std::sync::Arc::clone(&img.rgba));
            sess.pixel_cache.insert(id, (img.generation, px));
        }
        sess.term.feed(b"\r\n\r\n\r\n\r\n\r\n\r\n\x1b[1;32m>\x1b[0m cargo check --workspace\r\n\x1b[32m    Finished\x1b[0m `dev` profile in 3.24s\r\n\x1b[1;32m>\x1b[0m ");
    }
    state.sessions.push(sess);

    state.sftp_tabs.push(SftpTab {
        id: Uuid::new_v4(),
        host_id: h2_id,
        title: "stor01".into(),
        current_path: "/mnt/pool1/data".into(),
        entries: vec![
            SftpEntry {
                name: "backups".into(),
                path: "/mnt/pool1/data/backups".into(),
                is_dir: true,
                is_symlink: false,
                size: 4096,
                permissions: 0o755,
                modified: Some(Utc::now()),
            },
            SftpEntry {
                name: "openterm".into(),
                path: "/mnt/pool1/data/openterm".into(),
                is_dir: true,
                is_symlink: false,
                size: 4096,
                permissions: 0o755,
                modified: Some(Utc::now()),
            },
            SftpEntry {
                name: "vault.openterm.enc".into(),
                path: "/mnt/pool1/data/vault.openterm.enc".into(),
                is_dir: false,
                is_symlink: false,
                size: 4820,
                permissions: 0o600,
                modified: Some(Utc::now()),
            },
            SftpEntry {
                name: "nginx.conf".into(),
                path: "/mnt/pool1/data/nginx.conf".into(),
                is_dir: false,
                is_symlink: false,
                size: 1924,
                permissions: 0o644,
                modified: Some(Utc::now()),
            },
        ],
        loading: false,
        error: None,
        preview_path: None,
        preview_text: String::new(),
        preview_truncated: false,
        editing: false,
        filter: String::new(),
        new_dir_open: false,
        new_dir_name: String::new(),
        rename_target: None,
    });
    state.transfers.push(TransferProgress {
        id: Uuid::new_v4(),
        direction: TransferDirection::Upload,
        host_label: "stor01".into(),
        file_name: "vault.openterm.enc".into(),
        local_path: "vault.openterm.enc".into(),
        remote_path: "/mnt/pool1/data/vault.openterm.enc".into(),
        bytes_done: 4820,
        total_bytes: 4820,
        status: TransferStatus::Done,
    });
}

fn demo_pane(id: &str, tab_id: u64, title: &str, command: &str, focused: bool, floating: bool) -> ZellijPane {
    ZellijPane {
        id: id.into(),
        tab_id: Some(tab_id),
        title: title.into(),
        command: Some(command.into()),
        cwd: Some("/mnt/Projects/openterm".into()),
        focused,
        floating,
        fullscreen: false,
        exited: false,
        is_plugin: false,
        selectable: true,
        suppressed: false,
    }
}
