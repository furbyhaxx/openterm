use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use openterm_core::{ForwardKind, PortForwardRule};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::session::{open_authenticated_session, SshConnectSpec};
use crate::SshError;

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
        ForwardKind::Local => {
            let listener = TcpListener::bind((rule.bind_host.as_str(), rule.bind_port)).await?;
            let tx_c = Arc::clone(&tx_bytes);
            let rx_c = Arc::clone(&rx_bytes);
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = cancel_rx.changed() => break,
                        accepted = listener.accept() => {
                            let Ok((mut tcp, _)) = accepted else { break };
                            let sess = Arc::clone(&session);
                            let th = rule.target_host.clone();
                            let tp = u32::from(rule.target_port);
                            let txb = Arc::clone(&tx_c);
                            let rxb = Arc::clone(&rx_c);
                            tokio::spawn(async move {
                                if let Ok(ch) = sess.channel_open_direct_tcpip(&th, tp, "127.0.0.1", 0).await {
                                    let mut stream = ch.into_stream();
                                    if let Ok((tx, rx)) = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await {
                                        txb.fetch_add(tx, Ordering::Relaxed);
                                        rxb.fetch_add(rx, Ordering::Relaxed);
                                    }
                                }
                            });
                        }
                    }
                }
            });
        }
        ForwardKind::DynamicSocks5 => {
            let listener = TcpListener::bind((rule.bind_host.as_str(), rule.bind_port)).await?;
            let tx_c = Arc::clone(&tx_bytes);
            let rx_c = Arc::clone(&rx_bytes);
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = cancel_rx.changed() => break,
                        accepted = listener.accept() => {
                            let Ok((mut tcp, _)) = accepted else { break };
                            let sess = Arc::clone(&session);
                            let txb = Arc::clone(&tx_c);
                            let rxb = Arc::clone(&rx_c);
                            tokio::spawn(async move {
                                if let Ok((target_host, target_port)) = socks5_handshake(&mut tcp).await {
                                    if let Ok(ch) = sess.channel_open_direct_tcpip(&target_host, u32::from(target_port), "127.0.0.1", 0).await {
                                        let mut stream = ch.into_stream();
                                        if let Ok((tx, rx)) = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await {
                                            txb.fetch_add(tx, Ordering::Relaxed);
                                            rxb.fetch_add(rx, Ordering::Relaxed);
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
            });
        }
        ForwardKind::Remote => {
            let bind_host = rule.bind_host.clone();
            let bind_port = u32::from(rule.bind_port);
            let _ = session.tcpip_forward(&bind_host, bind_port).await;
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
        _ => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "unsupported atyp")),
    };
    let mut port_buf = [0u8; 2];
    tcp.read_exact(&mut port_buf).await?;
    let port = u16::from_be_bytes(port_buf);
    tcp.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
    Ok((host, port))
}
