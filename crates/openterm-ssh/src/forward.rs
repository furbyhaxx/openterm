use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use openterm_core::{ForwardKind, PortForwardRule};
use russh::client::{ChannelOpenHandle, Handle, Msg};
use russh::{Channel, ChannelOpenFailure, Disconnect};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::time::{Duration, timeout};

use crate::SshError;
use crate::auth::HostKeyChecker;
use crate::session::{SshConnectSpec, SshEvent, open_authenticated_session, open_session};

/// How often a forward looks whether its connection still stands.
const LOST_CHECK: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default)]
pub struct ForwardStats {
    pub active_connections: u64,
    pub bytes_tx: u64,
    pub bytes_rx: u64,
}

pub struct ForwardHandle {
    bound_port: u16,
    cancel_tx: watch::Sender<bool>,
    /// Closes when the forward no longer runs.
    alive: watch::Receiver<()>,
    pub tx_bytes: Arc<AtomicU64>,
    pub rx_bytes: Arc<AtomicU64>,
}

impl ForwardHandle {
    /// The actual listening port, including an automatically assigned port when zero was requested.
    pub fn bound_port(&self) -> u16 {
        self.bound_port
    }

    pub fn stop(&self) {
        let _ = self.cancel_tx.send(true);
    }

    /// Resolves once the forward no longer runs: it was stopped, or its connection was lost.
    pub fn ended(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut alive = self.alive.clone();
        async move { while alive.changed().await.is_ok() {} }
    }

    pub fn stats(&self) -> ForwardStats {
        ForwardStats {
            active_connections: 0,
            bytes_tx: self.tx_bytes.load(Ordering::Relaxed),
            bytes_rx: self.rx_bytes.load(Ordering::Relaxed),
        }
    }
}

pub async fn spawn_port_forward(
    spec: SshConnectSpec,
    rule: PortForwardRule,
    questions: Option<&mpsc::Sender<SshEvent>>,
) -> Result<ForwardHandle, SshError> {
    let bound_port;
    let (cancel_tx, mut cancel_rx) = watch::channel(false);
    let (alive_tx, alive) = watch::channel(());
    let tx_bytes = Arc::new(AtomicU64::new(0));
    let rx_bytes = Arc::new(AtomicU64::new(0));

    match rule.kind {
        ForwardKind::Local | ForwardKind::DynamicSocks5 => {
            let listener = TcpListener::bind((rule.bind_host.as_str(), rule.bind_port))
                .await
                .map_err(|e| SshError::Ssh(cannot_listen(&rule, &e)))?;
            let session = Arc::new(open_authenticated_session(&spec, questions).await?);
            bound_port = listener.local_addr()?.port();
            let tx_c = Arc::clone(&tx_bytes);
            let rx_c = Arc::clone(&rx_bytes);
            let fixed =
                (rule.kind == ForwardKind::Local).then_some((rule.target_host, rule.target_port));
            let connection = Arc::clone(&session);
            let running = serve(listener, cancel_rx, move |mut tcp| {
                let session = Arc::clone(&session);
                let target = fixed.clone();
                let tx_bytes = Arc::clone(&tx_c);
                let rx_bytes = Arc::clone(&rx_c);
                async move {
                    let dynamic = target.is_none();
                    let (host, port) = match target {
                        Some(target) => target,
                        None => match socks5_handshake(&mut tcp).await {
                            Ok(target) => target,
                            Err(_) => return,
                        },
                    };
                    let opened = session
                        .channel_open_direct_tcpip(&host, u32::from(port), "127.0.0.1", 0)
                        .await;
                    if dynamic {
                        let code = if opened.is_ok() { 0 } else { 5 };
                        if socks_reply(&mut tcp, code).await.is_err() {
                            return;
                        }
                    }
                    if let Ok(channel) = opened {
                        relay(tcp, channel, &tx_bytes, &rx_bytes).await;
                    }
                }
            });
            tokio::spawn(async move {
                let _alive = alive_tx;
                tokio::select! {
                    () = running => {}
                    () = lost(&connection) => {}
                }
            });
        }
        ForwardKind::Remote => {
            let (send, mut incoming) = mpsc::channel(32);
            let remote = RemoteListener {
                bind: rule.bind_host.clone(),
                send,
            };
            let session = open_session(&spec, questions, Some(remote)).await?;
            let assigned = session.tcpip_forward(&rule.bind_host, u32::from(rule.bind_port))
                .await.map_err(|error| SshError::Ssh(match error {
                    russh::Error::RequestDenied => format!(
                        "Server refused {}:{}. Check whether the port is in use or remote forwarding is allowed.",
                        rule.bind_host, rule.bind_port
                    ),
                    _ => format!("Could not listen on {}:{}: {error}", rule.bind_host, rule.bind_port),
                }))?;
            bound_port = if rule.bind_port == 0 {
                u16::try_from(assigned)
                    .ok()
                    .filter(|port| *port != 0)
                    .ok_or_else(|| {
                        SshError::Ssh("Server did not return a valid listening port.".into())
                    })?
            } else {
                rule.bind_port
            };
            let tx = Arc::clone(&tx_bytes);
            let rx = Arc::clone(&rx_bytes);
            tokio::spawn(async move {
                let _alive = alive_tx;
                let mut streams = tokio::task::JoinSet::new();
                let target = Arc::<str>::from(rule.target_host);
                loop {
                    tokio::select! {
                        biased;
                        _ = cancel_rx.changed() => break,
                        _ = streams.join_next(), if !streams.is_empty() => {}
                        request = incoming.recv() => {
                            let Some((port, channel, reply)) = request else { return };
                            if port != u32::from(bound_port) { continue; }
                            let (target, tx, rx) = (target.clone(), tx.clone(), rx.clone());
                            streams.spawn(async move {
                                match timeout(Duration::from_secs(12), TcpStream::connect((&*target, rule.target_port))).await {
                                    Ok(Ok(tcp)) => {
                                        reply.accept().await;
                                        relay(tcp, channel, &tx, &rx).await;
                                    }
                                    _ => reply.reject(ChannelOpenFailure::ConnectFailed).await,
                                }
                            });
                        }
                    }
                }
                drop(incoming);
                streams.shutdown().await;
                let _ = timeout(
                    Duration::from_secs(3),
                    session.cancel_tcpip_forward(rule.bind_host, u32::from(bound_port)),
                )
                .await;
                let _ = session
                    .disconnect(Disconnect::ByApplication, "", "en")
                    .await;
            });
        }
    }

    Ok(ForwardHandle {
        bound_port,
        cancel_tx,
        alive,
        tx_bytes,
        rx_bytes,
    })
}

fn cannot_listen(rule: &PortForwardRule, err: &std::io::Error) -> String {
    let (host, port) = (&rule.bind_host, rule.bind_port);
    match err.kind() {
        std::io::ErrorKind::AddrInUse => format!("Another program on this device already uses port {port}."),
        std::io::ErrorKind::PermissionDenied => {
            format!("This device does not let OpenTerm open port {port}. Choose a port from 1024 up.")
        }
        std::io::ErrorKind::AddrNotAvailable => format!("This device has no address {host}."),
        _ => format!("Could not listen on {host}:{port}: {err}"),
    }
}

async fn lost(session: &Handle<HostKeyChecker>) {
    while !session.is_closed() {
        tokio::time::sleep(LOST_CHECK).await;
    }
}

pub(crate) struct RemoteListener {
    bind: String,
    send: mpsc::Sender<(u32, Channel<Msg>, ChannelOpenHandle)>,
}

impl RemoteListener {
    pub(crate) fn offer(
        &self,
        bind: &str,
        port: u32,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
    ) {
        if bind == self.bind {
            let _ = self.send.try_send((port, channel, reply));
        }
    }
}

async fn relay(mut tcp: TcpStream, channel: Channel<Msg>, tx: &AtomicU64, rx: &AtomicU64) {
    let mut stream = channel.into_stream();
    if let Ok((sent, received)) = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await {
        tx.fetch_add(sent, Ordering::Relaxed);
        rx.fetch_add(received, Ordering::Relaxed);
    }
}

async fn serve<F: Future<Output = ()> + Send + 'static>(
    listener: TcpListener,
    mut cancel: watch::Receiver<bool>,
    connection: impl Fn(tokio::net::TcpStream) -> F,
) {
    // JoinSet aborts active tunnels and unfinished SOCKS handshakes when the listener stops.
    let mut streams = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = cancel.changed() => break,
            _ = streams.join_next(), if !streams.is_empty() => {}
            accepted = listener.accept() => {
                let Ok((tcp, _)) = accepted else { break };
                streams.spawn(connection(tcp));
            }
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn stopping_forward_closes_established_streams() {
    use tokio::time::{Duration, timeout};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let handle = ForwardHandle {
        bound_port: address.port(),
        cancel_tx,
        alive: watch::channel(()).1,
        tx_bytes: Arc::default(),
        rx_bytes: Arc::default(),
    };
    let server = tokio::spawn(serve(listener, cancel_rx, |mut tcp| async move {
        tcp.write_all(b"ready").await.unwrap();
        let _ = tcp.read_u8().await;
    }));
    let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
    let mut buf = [0; 5];
    client.read_exact(&mut buf).await.unwrap();
    handle.stop();
    server.await.unwrap();
    assert_eq!(
        timeout(Duration::from_secs(1), client.read(&mut buf))
            .await
            .unwrap()
            .unwrap(),
        0
    );
}

async fn socks5_handshake(tcp: &mut tokio::net::TcpStream) -> std::io::Result<(String, u16)> {
    let mut header = [0u8; 2];
    tcp.read_exact(&mut header).await?;
    let mut methods = [0; 255];
    let methods = &mut methods[..usize::from(header[1])];
    tcp.read_exact(methods).await?;
    if header[0] != 5 || !methods.contains(&0) {
        tcp.write_all(&[5, 255]).await?;
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    tcp.write_all(&[0x05, 0x00]).await?;

    let mut req = [0u8; 4];
    tcp.read_exact(&mut req).await?;
    if req[..3] != [5, 1, 0] {
        socks_reply(tcp, 7).await?;
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            tcp.read_exact(&mut ip).await?;
            std::net::Ipv4Addr::from(ip).to_string()
        }
        0x03 => {
            let mut len = [0u8; 1];
            tcp.read_exact(&mut len).await?;
            let mut dom = vec![0u8; usize::from(len[0])];
            tcp.read_exact(&mut dom).await?;
            String::from_utf8_lossy(&dom).into_owned()
        }
        0x04 => {
            let mut ip = [0u8; 16];
            tcp.read_exact(&mut ip).await?;
            std::net::Ipv6Addr::from(ip).to_string()
        }
        _ => {
            socks_reply(tcp, 8).await?;
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "unsupported atyp",
            ));
        }
    };
    let mut port_buf = [0u8; 2];
    tcp.read_exact(&mut port_buf).await?;
    let port = u16::from_be_bytes(port_buf);
    Ok((host, port))
}

async fn socks_reply(tcp: &mut TcpStream, code: u8) -> std::io::Result<()> {
    tcp.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0]).await
}
