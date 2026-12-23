//! A connection through a SOCKS5 proxy and with the local agent forwarded, against a throwaway
//! `sshd`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use super::sshd::TestSshd;
use crate::{connect_and_run_pty, exec_once, SshCommand, SshEvent};

/// A SOCKS5 proxy for addresses that counts the connections it made.
async fn counting_proxy() -> (u16, Arc<AtomicU64>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let made = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&made);
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let counter = Arc::clone(&counter);
            tokio::spawn(async move {
                let mut greeting = [0u8; 3];
                client.read_exact(&mut greeting).await.unwrap();
                client.write_all(&[5, 0]).await.unwrap();
                let mut request = [0u8; 10];
                client.read_exact(&mut request).await.unwrap();
                assert_eq!(request[3], 1, "the test asks for an IPv4 address");
                let to = std::net::SocketAddr::from((
                    [request[4], request[5], request[6], request[7]],
                    u16::from_be_bytes([request[8], request[9]]),
                ));
                let Ok(mut server) = tokio::net::TcpStream::connect(to).await else { return };
                counter.fetch_add(1, Ordering::SeqCst);
                client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
                let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
            });
        }
    });
    (port, made)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd"]
async fn a_connection_goes_through_the_socks5_proxy_of_the_spec_and_never_around_it() {
    let sshd = TestSshd::start(false);
    let (port, made) = counting_proxy().await;
    let mut spec = sshd.spec();
    spec.socks5_proxy = Some(format!("127.0.0.1:{port}"));
    let out = exec_once(&spec, "echo through-proxy").await.expect("exec through the proxy");
    assert_eq!(out.trim(), "through-proxy");
    assert_eq!(made.load(Ordering::SeqCst), 1, "the proxy made the connection");

    spec.socks5_proxy = Some("127.0.0.1:1".into());
    assert!(
        exec_once(&spec, "true").await.is_err(),
        "a proxy that is down is an error, not a reason to connect directly"
    );
}

/// Runs `ssh-add -l` in the remote shell and returns its exit status as the remote prints it.
async fn remote_agent_status(forward_agent: bool) -> String {
    let sshd = TestSshd::start(false);
    let mut spec = sshd.spec();
    spec.forward_agent = forward_agent;
    let (cmd_tx, cmd_rx) = mpsc::channel(32);
    let (ev_tx, mut ev_rx) = mpsc::channel(128);
    let task = tokio::spawn(connect_and_run_pty(spec, cmd_rx, ev_tx));

    let mut seen = String::new();
    let mut answered_terminal_query = false;
    let mut typed = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while tokio::time::Instant::now() < deadline && !seen.contains("AGENT-0") && !seen.contains("AGENT-1") && !seen.contains("AGENT-2") {
        match tokio::time::timeout(Duration::from_secs(1), ev_rx.recv()).await {
            Ok(Some(SshEvent::Data(bytes))) => {
                seen.push_str(&String::from_utf8_lossy(&bytes));
                if !answered_terminal_query && seen.ends_with("\x1b[0c") {
                    answered_terminal_query = true;
                    let _ = cmd_tx.send(SshCommand::Input(b"\x1b[?62;c".to_vec())).await;
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => break,
            // The login shell has gone quiet: its start-up is over and it reads a line.
            Err(_) if !typed && (answered_terminal_query || !seen.is_empty()) => {
                typed = true;
                let line = br#"sh -c 'ssh-add -l >/dev/null 2>&1; printf "AGENT-%s\n" $?'"#;
                let _ = cmd_tx.send(SshCommand::Input(line.to_vec())).await;
                // Fish takes a line that arrives in one piece for a paste and does not run it.
                tokio::time::sleep(Duration::from_millis(400)).await;
                let _ = cmd_tx.send(SshCommand::Input(b"\r".to_vec())).await;
            }
            Err(_) => {}
        }
    }
    let _ = cmd_tx.send(SshCommand::Close).await;
    let _ = task.await;
    ["AGENT-0", "AGENT-1", "AGENT-2"]
        .into_iter()
        .find(|marker| seen.contains(marker))
        .unwrap_or("no answer")
        .to_owned()
}

/// `ssh-add -l` answers 0 or 1 when it reached an agent and 2 when it could not.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns a throwaway sshd and needs an agent in $SSH_AUTH_SOCK"]
async fn the_server_reaches_the_local_agent_only_when_forwarding_is_on() {
    let on = remote_agent_status(true).await;
    assert!(on == "AGENT-0" || on == "AGENT-1", "forwarding on: {on}");
    let off = remote_agent_status(false).await;
    assert_eq!(off, "AGENT-2", "forwarding off: the server has no agent to offer");
}
