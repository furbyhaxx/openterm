use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use openterm_core::{ForwardKind, PortForwardRule};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::SshError;
use crate::session::{SshConnectSpec, open_authenticated_session};

#[derive(Clone, Debug, Default)]
pub struct ForwardStats {
    pub active_connections: u64,
    pub bytes_tx: u64,
    pub bytes_rx: u64,
}

pub struct ForwardHandle {
    cancel_tx: watch::Sender<bool>,
    pub tx_bytes: Arc<AtomicU64>,
    pub rx_bytes: Arc<AtomicU64>,
}

impl ForwardHandle {
    pub fn stop(&self) {
        let _ = self.cancel_tx.send(true);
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
) -> Result<ForwardHandle, SshError> {
    let session = Arc::new(open_authenticated_session(&spec, None).await?);
    let (cancel_tx, mut cancel_rx) = watch::channel(false);
    let tx_bytes = Arc::new(AtomicU64::new(0));
    let rx_bytes = Arc::new(AtomicU64::new(0));

    match rule.kind {
        ForwardKind::Local | ForwardKind::DynamicSocks5 => {
            let listener = TcpListener::bind((rule.bind_host.as_str(), rule.bind_port)).await?;
            let tx_c = Arc::clone(&tx_bytes);
            let rx_c = Arc::clone(&rx_bytes);
            let fixed =
                (rule.kind == ForwardKind::Local).then_some((rule.target_host, rule.target_port));
            tokio::spawn(serve(listener, cancel_rx, move |mut tcp| {
                let session = Arc::clone(&session);
                let target = fixed.clone();
                let tx_bytes = Arc::clone(&tx_c);
                let rx_bytes = Arc::clone(&rx_c);
                async move {
                    let (host, port) = match target {
                        Some(target) => target,
                        None => match socks5_handshake(&mut tcp).await {
                            Ok(target) => target,
                            Err(_) => return,
                        },
                    };
                    if let Ok(ch) = session
                        .channel_open_direct_tcpip(&host, u32::from(port), "127.0.0.1", 0)
                        .await
                    {
                        let mut stream = ch.into_stream();
                        if let Ok((tx, rx)) =
                            tokio::io::copy_bidirectional(&mut tcp, &mut stream).await
                        {
                            tx_bytes.fetch_add(tx, Ordering::Relaxed);
                            rx_bytes.fetch_add(rx, Ordering::Relaxed);
                        }
                    }
                }
            }));
        }
        ForwardKind::Remote => {
            let bind_host = rule.bind_host.clone();
            let bind_port = u32::from(rule.bind_port);
            session
                .tcpip_forward(&bind_host, bind_port)
                .await
                .map_err(|e| SshError::Ssh(e.to_string()))?;
            tokio::spawn(async move {
                let _ = cancel_rx.changed().await;
                let _ = session.cancel_tcpip_forward(&bind_host, bind_port).await;
            });
        }
    }

    Ok(ForwardHandle {
        cancel_tx,
        tx_bytes,
        rx_bytes,
    })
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
        cancel_tx,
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
    let nmethods = usize::from(header[1]);
    let mut methods = vec![0u8; nmethods];
    tcp.read_exact(&mut methods).await?;
    tcp.write_all(&[0x05, 0x00]).await?;

    let mut req = [0u8; 4];
    tcp.read_exact(&mut req).await?;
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
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "unsupported atyp",
            ));
        }
    };
    let mut port_buf = [0u8; 2];
    tcp.read_exact(&mut port_buf).await?;
    let port = u16::from_be_bytes(port_buf);
    tcp.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await?;
    Ok((host, port))
}
