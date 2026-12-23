#[cfg(test)]
mod forward_live;

#[cfg(test)]
mod zellij_live;

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use openterm_core::{config_to_hosts, parse_known_hosts};
    use openterm_zellij::parse_list_sessions;
    use tokio::sync::mpsc;

    use crate::{
        connect_and_discover, connect_and_run_pty, discover, exec_once, DiscoverOptions, LocalFs,
        SftpClient, SshAuthMethod, SshCommand, SshConnectSpec, SshEvent,
    };

    pub(super) fn local_spec(auto_trust: bool) -> SshConnectSpec {
        let user = std::env::var("USER").unwrap_or_else(|_| "furbyhaxx".into());
        let known_hosts = std::env::var_os("HOME")
            .and_then(|h| {
                std::fs::read_to_string(std::path::PathBuf::from(h).join(".ssh/known_hosts")).ok()
            })
            .map(|raw| parse_known_hosts(&raw))
            .unwrap_or_default();
        SshConnectSpec {
            host: "127.0.0.1".into(),
            port: 22,
            user,
            auth: vec![SshAuthMethod::AutoLocalKeys],
            known_hosts,
            auto_trust_unknown: auto_trust,
            ..SshConnectSpec::default()
        }
    }

    #[tokio::test]
    #[ignore = "requires local sshd and user ~/.ssh/id_ed25519"]
    async fn live_remote_discovery_matches_the_account_files() {
        let bundle_dir = std::env::temp_dir().join(format!("openterm-live-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&bundle_dir).expect("scratch dir");
        let bundle = bundle_dir.join("live.openterm.enc");
        let vault = openterm_core::Vault::default();
        std::fs::write(&bundle, openterm_core::encrypt_vault(&vault, "live-test").unwrap()).unwrap();
        let options = DiscoverOptions {
            extra_vault_paths: vec![bundle.to_string_lossy().into_owned()],
        };
        let found = connect_and_discover(&local_spec(true), None, &options)
            .await
            .expect("remote discovery over SFTP should succeed");

        // The server is this machine, so its file system is the oracle.
        let oracle = discover(&LocalFs::from_env().expect("HOME set"), &options)
            .await
            .expect("local discovery");

        let config = found.config.as_ref().expect("~/.ssh/config on the server");
        let known = found.known_hosts.as_ref().expect("~/.ssh/known_hosts on the server");
        let key_names: Vec<&str> = found.keys.iter().map(|k| k.name.as_str()).collect();
        eprintln!(
            "remote discovery: home={} config_hosts={} included_files={} known_hosts={} (hashed {}) keys={:?} vaults={}",
            found.home,
            config.host_count,
            config.included_files.len(),
            known.entries,
            known.hashed,
            key_names,
            found.vaults.len()
        );

        let local_config = oracle.config.as_ref().expect("local config");
        assert!(config.host_count > 0, "expected hosts in ~/.ssh/config");
        assert_eq!(config.host_count, local_config.host_count);
        assert_eq!(config.included_files, local_config.included_files);
        assert_eq!(known.entries, oracle.known_hosts.as_ref().unwrap().entries);
        let mut oracle_keys: Vec<&str> = oracle.keys.iter().map(|k| k.name.as_str()).collect();
        let mut remote_keys = key_names.clone();
        oracle_keys.sort_unstable();
        remote_keys.sort_unstable();
        assert_eq!(remote_keys, oracle_keys);
        assert!(!remote_keys.is_empty(), "expected at least one private key in ~/.ssh");

        let found_bundle = found.vaults.iter().find(|v| v.name == "live.openterm.enc").expect("extra vault path is read");
        assert_eq!(
            openterm_core::decrypt_vault(&found_bundle.bytes, "live-test").unwrap().hosts.len(),
            vault.hosts.len()
        );
        let _ = std::fs::remove_dir_all(&bundle_dir);
    }

    #[tokio::test]
    #[ignore = "requires local sshd and user ~/.ssh/id_ed25519"]
    async fn live_ssh_connect_exec_and_zellij_detect() {
        let spec = local_spec(true);
        let out = exec_once(
            &spec,
            "uname -s && zellij --version && zellij list-sessions -n 2>/dev/null || true",
        )
        .await
        .expect("live ssh exec to localhost should succeed");
        assert!(out.contains("Linux"), "unexpected uname output: {out}");
        assert!(out.contains("zellij"), "expected zellij version in: {out}");
        let _sessions = parse_list_sessions(&out);
    }

    #[tokio::test]
    #[ignore = "requires local sshd and user ~/.ssh/id_ed25519"]
    async fn live_sftp_crud_streaming_and_capped_read() {
        let spec = local_spec(true);
        let client = SftpClient::connect(&spec)
            .await
            .expect("SFTP connect should succeed");
        let base = format!("/tmp/openterm-sftp-test-{}", uuid::Uuid::new_v4().simple());
        client.mkdir(&base).await.expect("mkdir should succeed");

        let payload = "openterm-live-sftp-payload-0123456789".repeat(200);
        let local_up = format!("{base}-up.txt");
        let local_dn = format!("{base}-dn.txt");
        std::fs::write(&local_up, payload.as_bytes()).expect("write local upload");

        let remote_a = format!("{base}/alpha.txt");
        let remote_b = format!("{base}/beta.txt");
        let up_bytes = Arc::new(AtomicU64::new(0));
        let up_cb = Arc::clone(&up_bytes);
        let written = client
            .upload_local_file(&local_up, &remote_a, move |done, _| {
                up_cb.store(done, Ordering::Relaxed);
            })
            .await
            .expect("upload should succeed");
        assert_eq!(written, payload.len() as u64);
        assert_eq!(up_bytes.load(Ordering::Relaxed), payload.len() as u64);

        let entries = client.list_dir(&base).await.expect("list_dir should succeed");
        assert!(entries.iter().any(|e| e.name == "alpha.txt"));

        let (head, truncated) = client
            .read_bytes_capped(&remote_a, 128)
            .await
            .expect("capped read should succeed");
        assert!(truncated, "expected truncated=true when reading 128 bytes of larger file");
        assert_eq!(head.len(), 128);

        client
            .rename(&remote_a, &remote_b)
            .await
            .expect("rename should succeed");

        let dl_bytes = Arc::new(AtomicU64::new(0));
        let dl_cb = Arc::clone(&dl_bytes);
        let got = client
            .download_to_local_file(&remote_b, &local_dn, move |done, _| {
                dl_cb.store(done, Ordering::Relaxed);
            })
            .await
            .expect("download should succeed");
        assert_eq!(got, payload.len() as u64);
        assert_eq!(std::fs::read_to_string(&local_dn).unwrap(), payload);

        client.remove_file(&remote_b).await.expect("remove_file");
        client.remove_dir(&base).await.expect("remove_dir");
        let _ = std::fs::remove_file(&local_up);
        let _ = std::fs::remove_file(&local_dn);
    }

    #[tokio::test]
    #[ignore = "requires local sshd and user ~/.ssh/id_ed25519"]
    async fn live_pty_roundtrip_and_user_close() {
        let spec = local_spec(true);
        let (cmd_tx, cmd_rx) = mpsc::channel(32);
        let (ev_tx, mut ev_rx) = mpsc::channel(128);
        let task = tokio::spawn(connect_and_run_pty(spec, cmd_rx, ev_tx));

        let mut saw_connected = false;
        let mut saw_marker = false;
        let mut closed_user = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_secs(3), ev_rx.recv()).await {
                Ok(Some(SshEvent::Connected { .. })) => {
                    saw_connected = true;
                    let _ = cmd_tx
                        .send(SshCommand::Input(b"echo OPENTERM_PTY_OK\n".to_vec()))
                        .await;
                }
                Ok(Some(SshEvent::Data(bytes))) => {
                    if String::from_utf8_lossy(&bytes).contains("OPENTERM_PTY_OK") {
                        saw_marker = true;
                        let _ = cmd_tx.send(SshCommand::Close).await;
                    }
                }
                Ok(Some(SshEvent::Closed { user_initiated, .. })) => {
                    closed_user = user_initiated;
                    break;
                }
                Ok(None) | Err(_) => break,
                _ => {}
            }
        }
        let _ = task.await;
        assert!(saw_connected, "expected SshEvent::Connected");
        assert!(saw_marker, "expected OPENTERM_PTY_OK echoed from PTY");
        assert!(closed_user, "expected Closed {{ user_initiated: true }}");
    }

    #[tokio::test]
    #[ignore = "requires local sshd"]
    async fn host_key_fails_closed_without_prompt_channel() {
        let mut spec = local_spec(false);
        spec.known_hosts.clear();
        let res = exec_once(&spec, "true").await;
        assert!(
            res.is_err(),
            "expected connection to fail closed when host key is unknown and no prompt channel exists"
        );
    }

    #[test]
    fn parses_user_ssh_config_if_present() {
        if let Some(home) = std::env::var_os("HOME") {
            let p = std::path::PathBuf::from(home).join(".ssh/config");
            if let Ok(raw) = std::fs::read_to_string(p) {
                let (hosts, _fwds) = config_to_hosts(&raw);
                assert!(!hosts.is_empty(), "expected at least one host in ~/.ssh/config");
            }
        }
    }
}
