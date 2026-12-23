use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use chrono::Utc;
use openterm_core::{ForwardKind, PortForwardRule};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::time::timeout;
use uuid::Uuid;

use crate::{SshAuthMethod, SshConnectSpec, spawn_port_forward};

fn local_spec() -> SshConnectSpec {
    SshConnectSpec {
        host: Ipv4Addr::LOCALHOST.to_string(),
        port: std::env::var("OPENTERM_TEST_SSH_PORT")
            .unwrap()
            .parse()
            .unwrap(),
        user: std::env::var("USER").unwrap(),
        auth: vec![SshAuthMethod::KeyFile {
            path: std::env::var("OPENTERM_TEST_SSH_KEY").unwrap(),
            passphrase: None,
        }],
        auto_trust_unknown: true,
        ..SshConnectSpec::default()
    }
}

fn rule(kind: ForwardKind, target_port: u16) -> PortForwardRule {
    PortForwardRule {
        id: Uuid::new_v4(),
        label: "Loopback".into(),
        kind,
        host_id: Uuid::new_v4(),
        bind_host: Ipv4Addr::LOCALHOST.to_string(),
        bind_port: 0,
        target_host: Ipv4Addr::LOCALHOST.to_string(),
        target_port,
        auto_start: false,
        updated_at: Utc::now(),
    }
}

async fn roundtrip(client: &mut TcpStream, target: &TcpListener) -> TcpStream {
    client.write_all(b"request").await.unwrap();
    let (mut server, _) = target.accept().await.unwrap();
    let mut buf = [0; 7];
    server.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"request");
    server.write_all(b"respond").await.unwrap();
    client.read_exact(&mut buf).await.unwrap();
    assert_eq!(&buf, b"respond");
    server
}

#[tokio::test]
#[ignore = "requires loopback sshd with forwarding, OPENTERM_TEST_SSH_PORT and OPENTERM_TEST_SSH_KEY"]
async fn live_remote_forward_roundtrip_refused_bind_and_stop() {
    timeout(Duration::from_secs(10), async {
        let target = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let mut rule = rule(ForwardKind::Remote, target.local_addr().unwrap().port());
        let handle = spawn_port_forward(local_spec(), rule.clone(), None)
            .await
            .unwrap();
        let addr = (Ipv4Addr::LOCALHOST, handle.bound_port());
        let mut client = TcpStream::connect(addr).await.unwrap();
        let mut server = roundtrip(&mut client, &target).await;
        rule.bind_port = handle.bound_port();
        let Err(error) = spawn_port_forward(local_spec(), rule.clone(), None).await else {
            panic!("duplicate bind succeeded")
        };
        let message = error.to_string();
        assert!(
            message.contains("Server refused") && message.contains(&addr.1.to_string()),
            "{message}"
        );
        handle.stop();
        assert_eq!(server.read(&mut [0; 1]).await.unwrap(), 0);
        assert_eq!(client.read(&mut [0; 1]).await.unwrap(), 0);
        let rebound = spawn_port_forward(local_spec(), rule, None).await.unwrap();
        assert_eq!(rebound.bound_port(), addr.1);
        let mut client = TcpStream::connect(addr).await.unwrap();
        let _server = roundtrip(&mut client, &target).await;
        rebound.stop();
    })
    .await
    .expect("remote forwarding timed out");
}

async fn socks_connect(client: &mut TcpStream, port: u16, expected: u8) {
    client.write_all(&[5, 1, 0]).await.unwrap();
    let mut greeting = [0; 2];
    client.read_exact(&mut greeting).await.unwrap();
    assert_eq!(greeting, [5, 0]);
    let [hi, lo] = port.to_be_bytes();
    client
        .write_all(&[5, 1, 0, 1, 127, 0, 0, 1, hi, lo])
        .await
        .unwrap();
    let mut reply = [0; 10];
    client.read_exact(&mut reply).await.unwrap();
    assert_eq!(reply[1], expected);
}

#[tokio::test]
#[ignore = "requires loopback sshd with forwarding, OPENTERM_TEST_SSH_PORT and OPENTERM_TEST_SSH_KEY"]
async fn live_forward_survives_target_refusal() {
    timeout(Duration::from_secs(10), async {
        for kind in [
            ForwardKind::Local,
            ForwardKind::DynamicSocks5,
            ForwardKind::Remote,
        ] {
            let target = TcpSocket::new_v4().unwrap();
            target
                .bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
                .unwrap();
            let port = target.local_addr().unwrap().port();
            let handle = spawn_port_forward(local_spec(), rule(kind, port), None)
                .await
                .unwrap();
            let addr = (Ipv4Addr::LOCALHOST, handle.bound_port());
            let mut refused = TcpStream::connect(addr).await.unwrap();
            if kind == ForwardKind::DynamicSocks5 {
                socks_connect(&mut refused, port, 5).await;
            }
            assert_eq!(refused.read(&mut [0; 1]).await.unwrap(), 0);
            let target = target.listen(1).unwrap();
            let mut client = TcpStream::connect(addr).await.unwrap();
            if kind == ForwardKind::DynamicSocks5 {
                socks_connect(&mut client, port, 0).await;
            }
            let _server = roundtrip(&mut client, &target).await;
            handle.stop();
        }
    })
    .await
    .expect("forward recovery timed out");
}
