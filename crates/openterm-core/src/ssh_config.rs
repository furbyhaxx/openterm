use base64::Engine as _;
use chrono::Utc;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{ForwardKind, Host, KnownHostEntry, PortForwardRule};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SshConfigEntry {
    pub patterns: Vec<String>,
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_files: Vec<String>,
    pub identities_only: bool,
    pub proxy_jump: Option<String>,
    pub forward_agent: Option<bool>,
    pub server_alive_interval: Option<u16>,
    pub local_forwards: Vec<(String, u16, String, u16)>,
    pub remote_forwards: Vec<(String, u16, String, u16)>,
    pub dynamic_forwards: Vec<(String, u16)>,
    pub set_env: Vec<(String, String)>,
}

pub(crate) fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let idx = trimmed.find(|c: char| c.is_whitespace() || c == '=')?;
    let key = &trimmed[..idx];
    let rest = trimmed[idx..].trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    Some((key, rest))
}

fn strip_quotes(val: &str) -> String {
    let t = val.trim();
    if ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
        && t.len() >= 2
    {
        t[1..t.len() - 1].to_owned()
    } else {
        t.to_owned()
    }
}

fn parse_bind_and_target(spec: &str) -> Option<(String, u16, String, u16)> {
    let mut parts = spec.split_whitespace();
    let bind = parts.next()?;
    let target = parts.next()?;
    let (bh, bp) = parse_host_port(bind, "127.0.0.1")?;
    let (th, tp) = parse_host_port(target, "127.0.0.1")?;
    Some((bh, bp, th, tp))
}

fn parse_host_port(raw: &str, default_host: &str) -> Option<(String, u16)> {
    if let Ok(port) = raw.parse::<u16>() {
        return Some((default_host.to_owned(), port));
    }
    if let Some((h, p)) = raw.rsplit_once(':') {
        let port = p.parse::<u16>().ok()?;
        let host = if h.is_empty() {
            default_host
        } else {
            h.trim_matches(['[', ']'])
        };
        return Some((host.to_owned(), port));
    }
    None
}

/// Parses an OpenSSH `config` file into structured host blocks and wildcard defaults.
pub fn parse_ssh_config(input: &str) -> (SshConfigEntry, Vec<SshConfigEntry>) {
    let mut defaults = SshConfigEntry::default();
    let mut blocks: Vec<SshConfigEntry> = Vec::new();
    let mut current: Option<SshConfigEntry> = None;

    for raw_line in input.lines() {
        let Some((key, raw_val)) = split_key_value(raw_line) else {
            continue;
        };
        let lower = key.to_ascii_lowercase();
        let val = strip_quotes(raw_val);

        if lower == "host" {
            if let Some(block) = current.take() {
                if block.patterns.iter().any(|p| p == "*") {
                    merge_defaults(&mut defaults, &block);
                } else {
                    blocks.push(block);
                }
            }
            let patterns = raw_val
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            current = Some(SshConfigEntry {
                patterns,
                ..SshConfigEntry::default()
            });
            continue;
        }
        if lower == "match" {
            if let Some(block) = current.take() {
                if block.patterns.iter().any(|p| p == "*") {
                    merge_defaults(&mut defaults, &block);
                } else {
                    blocks.push(block);
                }
            }
            current = None;
            continue;
        }

        let target = current.as_mut().unwrap_or(&mut defaults);
        match lower.as_str() {
            "hostname" => target.hostname = Some(val),
            "user" => target.user = Some(val),
            "port" => target.port = val.parse::<u16>().ok(),
            "identityfile" => {
                if !target.identity_files.contains(&val) {
                    target.identity_files.push(val);
                }
            }
            "identitiesonly" => target.identities_only = val.eq_ignore_ascii_case("yes"),
            "proxyjump" => {
                if !val.eq_ignore_ascii_case("none") {
                    target.proxy_jump = Some(val);
                }
            }
            "forwardagent" => target.forward_agent = Some(val.eq_ignore_ascii_case("yes")),
            "serveraliveinterval" => target.server_alive_interval = val.parse::<u16>().ok(),
            "localforward" => {
                if let Some(fwd) = parse_bind_and_target(&val) {
                    target.local_forwards.push(fwd);
                }
            }
            "remoteforward" => {
                if let Some(fwd) = parse_bind_and_target(&val) {
                    target.remote_forwards.push(fwd);
                }
            }
            "dynamicforward" => {
                if let Some(fwd) = parse_host_port(&val, "127.0.0.1") {
                    target.dynamic_forwards.push(fwd);
                }
            }
            "setenv" => {
                if let Some((k, v)) = val.split_once('=') {
                    target.set_env.push((k.to_owned(), v.to_owned()));
                }
            }
            _ => {}
        }
    }

    if let Some(block) = current {
        if block.patterns.iter().any(|p| p == "*") {
            merge_defaults(&mut defaults, &block);
        } else {
            blocks.push(block);
        }
    }
    (defaults, blocks)
}

fn merge_defaults(dst: &mut SshConfigEntry, src: &SshConfigEntry) {
    if dst.user.is_none() {
        dst.user = src.user.clone();
    }
    if dst.port.is_none() {
        dst.port = src.port;
    }
    for f in &src.identity_files {
        if !dst.identity_files.contains(f) {
            dst.identity_files.push(f.clone());
        }
    }
    if dst.proxy_jump.is_none() {
        dst.proxy_jump = src.proxy_jump.clone();
    }
    if dst.forward_agent.is_none() {
        dst.forward_agent = src.forward_agent;
    }
    if dst.server_alive_interval.is_none() {
        dst.server_alive_interval = src.server_alive_interval;
    }
}

/// Materializes OpenSSH config entries into OpenTerm hosts and port-forwarding rules.
pub fn config_to_hosts(
    input: &str,
) -> (Vec<Host>, Vec<PortForwardRule>) {
    let (defaults, blocks) = parse_ssh_config(input);
    let mut hosts = Vec::new();
    let mut forwards = Vec::new();

    for block in blocks {
        let Some(label) = block
            .patterns
            .iter()
            .find(|p| !p.contains('*') && !p.contains('?') && !p.starts_with('!'))
        else {
            continue;
        };
        let hostname = block
            .hostname
            .clone()
            .unwrap_or_else(|| label.clone());
        let mut host = Host::new(label.clone(), hostname);
        host.username = block
            .user
            .clone()
            .or_else(|| defaults.user.clone())
            .unwrap_or_default();
        host.port = block.port.or(defaults.port).unwrap_or(22);
        host.identity_file_path = block
            .identity_files
            .first()
            .cloned()
            .or_else(|| defaults.identity_files.first().cloned());
        host.proxy_jump_spec = block.proxy_jump.clone().or_else(|| defaults.proxy_jump.clone());
        host.forward_agent = block
            .forward_agent
            .or(defaults.forward_agent)
            .unwrap_or(false);
        host.keepalive_secs = block
            .server_alive_interval
            .or(defaults.server_alive_interval)
            .unwrap_or(30);
        host.env_vars = block.set_env.clone();

        let alias_tags: Vec<String> = block
            .patterns
            .iter()
            .skip(1)
            .filter(|p| !p.contains('*') && !p.contains('?') && *p != label)
            .cloned()
            .collect();
        if !alias_tags.is_empty() {
            host.notes = format!("Aliases: {}", alias_tags.join(", "));
        }
        let now = Utc::now();
        for (bh, bp, th, tp) in &block.local_forwards {
            forwards.push(PortForwardRule {
                id: Uuid::new_v4(),
                label: format!("{} -L {bp}", host.label),
                host_id: host.id,
                kind: ForwardKind::Local,
                bind_host: bh.clone(),
                bind_port: *bp,
                target_host: th.clone(),
                target_port: *tp,
                auto_start: false,
                updated_at: now,
            });
        }
        for (bh, bp, th, tp) in &block.remote_forwards {
            forwards.push(PortForwardRule {
                id: Uuid::new_v4(),
                label: format!("{} -R {bp}", host.label),
                host_id: host.id,
                kind: ForwardKind::Remote,
                bind_host: bh.clone(),
                bind_port: *bp,
                target_host: th.clone(),
                target_port: *tp,
                auto_start: false,
                updated_at: now,
            });
        }
        for (bh, bp) in &block.dynamic_forwards {
            forwards.push(PortForwardRule {
                id: Uuid::new_v4(),
                label: format!("{} -D {bp}", host.label),
                host_id: host.id,
                kind: ForwardKind::DynamicSocks5,
                bind_host: bh.clone(),
                bind_port: *bp,
                target_host: String::new(),
                target_port: 0,
                auto_start: false,
                updated_at: now,
            });
        }

        hosts.push(host);
    }

    (hosts, forwards)
}

pub fn sha256_fingerprint_b64(key_blob_b64: &str) -> String {
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(key_blob_b64.trim()) else {
        return String::new();
    };
    let digest = Sha256::digest(&bytes);
    let encoded = base64::engine::general_purpose::STANDARD_NO_PAD.encode(digest);
    format!("SHA256:{encoded}")
}

/// Parses OpenSSH `known_hosts` lines (unhashed patterns; hashed entries stay verbatim).
pub fn parse_known_hosts(input: &str) -> Vec<KnownHostEntry> {
    let mut entries = Vec::new();
    let now = Utc::now();
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('@') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(pattern) = parts.next() else {
            continue;
        };
        let Some(alg) = parts.next() else {
            continue;
        };
        let Some(key_b64) = parts.next() else {
            continue;
        };
        let fingerprint_sha256 = sha256_fingerprint_b64(key_b64);
        entries.push(KnownHostEntry {
            id: Uuid::new_v4(),
            host_pattern: pattern.to_owned(),
            algorithm: alg.to_owned(),
            public_key_base64: key_b64.to_owned(),
            fingerprint_sha256,
            trusted_at: now,
        });
    }
    entries
}

pub fn format_known_host_line(entry: &KnownHostEntry) -> String {
    format!(
        "{} {} {}",
        entry.host_pattern, entry.algorithm, entry.public_key_base64
    )
}
