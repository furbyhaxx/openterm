//! Finding SSH servers on the networks this device is on.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// How many addresses are probed at once. Well below the 1024 descriptors of a phone app.
const CONCURRENCY: usize = 64;
/// How long a host gets to accept the TCP connection.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
/// How long an accepted connection gets to send its `SSH-2.0-...` line.
const BANNER_TIMEOUT: Duration = Duration::from_millis(900);
/// How long the reverse DNS name of a found host may take.
const NAME_TIMEOUT: Duration = Duration::from_millis(600);
/// The longest network scanned. A larger one (a `/16`, a `/8`) is cut down to the `/24`
/// around this device, so a scan stays a matter of seconds.
const MIN_PREFIX: u8 = 22;
/// Addresses used only to ask the kernel which local address leads towards the network. A UDP
/// connect sends nothing.
const ROUTE_PROBES: [&str; 4] = ["192.168.1.1:9", "10.0.0.1:9", "172.16.0.1:9", "8.8.8.8:9"];

/// An SSH server found on the local network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanHost {
    /// Its address.
    pub addr: Ipv4Addr,
    /// The name reverse DNS gave, when it answered in time.
    pub name: Option<String>,
    /// What the server said first, such as `SSH-2.0-OpenSSH_9.9 Ubuntu`.
    pub banner: Option<String>,
}

/// A network this device has an address on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LanNet {
    /// This device's address on the network.
    pub local: Ipv4Addr,
    /// How many leading bits name the network.
    pub prefix_len: u8,
}

impl LanNet {
    /// Every address a host could have on this network, not counting this device, the network
    /// address and the broadcast address.
    pub fn hosts(&self) -> impl Iterator<Item = Ipv4Addr> + use<> {
        let mask = u32::MAX.checked_shl(32 - u32::from(self.prefix_len)).unwrap_or(0);
        let network = u32::from(self.local) & mask;
        let broadcast = network | !mask;
        let local = self.local;
        (network + 1..broadcast).map(Ipv4Addr::from).filter(move |a| *a != local)
    }
}

fn is_scannable(addr: Ipv4Addr) -> bool {
    addr.is_private() && !addr.is_link_local() && !addr.is_loopback()
}

/// The private IPv4 networks this device is on. Asks the interface list first; where that is
/// restricted or incomplete (Android blocks parts of it) a UDP connect reveals the address
/// used for the default route and its `/24` is assumed.
pub fn lan_prefixes() -> Vec<LanNet> {
    let mut nets: Vec<LanNet> = Vec::new();
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        for iface in interfaces {
            if let if_addrs::IfAddr::V4(v4) = iface.addr
                && is_scannable(v4.ip)
                && v4.prefixlen < 31
                && !nets.iter().any(|n| n.local == v4.ip)
            {
                let prefix_len = if v4.prefixlen < MIN_PREFIX { 24 } else { v4.prefixlen };
                nets.push(LanNet { local: v4.ip, prefix_len });
            }
        }
    }
    for target in ROUTE_PROBES {
        if let Some(local) = routed_source(target)
            && is_scannable(local)
            && !nets.iter().any(|n| same_net(n, local))
        {
            nets.push(LanNet { local, prefix_len: 24 });
        }
    }
    nets
}

fn routed_source(target: &str) -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(target).ok()?;
    match socket.local_addr().ok()? {
        SocketAddr::V4(v4) if !v4.ip().is_unspecified() => Some(*v4.ip()),
        _ => None,
    }
}

fn same_net(net: &LanNet, addr: Ipv4Addr) -> bool {
    let mask = u32::MAX.checked_shl(32 - u32::from(net.prefix_len)).unwrap_or(0);
    u32::from(net.local) & mask == u32::from(addr) & mask
}

/// Scans every network of this device for SSH servers on port 22 and sends each one to `tx` as
/// soon as it answers. Returns how many addresses were probed, `0` when the device is on no
/// private network. Stops early when `cancel` fires or the receiver is dropped.
pub async fn discover_lan(tx: mpsc::Sender<LanHost>, cancel: CancellationToken) -> usize {
    let mut addrs: Vec<Ipv4Addr> = lan_prefixes().iter().flat_map(LanNet::hosts).collect();
    addrs.sort_unstable();
    addrs.dedup();
    let total = addrs.len();
    let mut probes = stream::iter(addrs).map(|addr| probe(addr, 22)).buffer_unordered(CONCURRENCY);
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            next = probes.next() => match next {
                None => break,
                Some(None) => {}
                Some(Some(host)) => {
                    if tx.send(host).await.is_err() {
                        break;
                    }
                }
            },
        }
    }
    total
}

/// Scans `<prefix>.1`..`<prefix>.254` on TCP port `port` (for example `10.0.55`) and returns the
/// addresses that run an SSH server.
pub async fn scan_subnet_ssh(prefix: &str, port: u16) -> Vec<String> {
    let addrs: Vec<Ipv4Addr> = (1u8..=254).filter_map(|n| format!("{prefix}.{n}").parse().ok()).collect();
    let mut found: Vec<Ipv4Addr> = stream::iter(addrs)
        .map(|addr| probe(addr, port))
        .buffer_unordered(CONCURRENCY)
        .filter_map(|host| async move { host.map(|h| h.addr) })
        .collect()
        .await;
    found.sort_unstable();
    found.into_iter().map(|a| a.to_string()).collect()
}

/// A host counts when it accepts the connection and greets with an SSH banner, which keeps a
/// router that accepts every port from filling the list.
async fn probe(addr: Ipv4Addr, port: u16) -> Option<LanHost> {
    let mut stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((addr, port)))
        .await
        .ok()?
        .ok()?;
    let banner = tokio::time::timeout(BANNER_TIMEOUT, read_banner(&mut stream)).await.ok().flatten()?;
    let name = reverse_name(addr).await;
    Some(LanHost { addr, name, banner: Some(banner) })
}

async fn read_banner(stream: &mut TcpStream) -> Option<String> {
    let mut line = Vec::with_capacity(96);
    let mut byte = [0u8; 1];
    while line.len() < 255 {
        if stream.read(&mut byte).await.ok()? == 0 {
            break;
        }
        if byte[0] == b'\n' {
            break;
        }
        line.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&line).trim_end_matches('\r').to_owned();
    text.starts_with("SSH-").then_some(text)
}

async fn reverse_name(addr: Ipv4Addr) -> Option<String> {
    let lookup = tokio::task::spawn_blocking(move || dns_lookup::lookup_addr(&IpAddr::V4(addr)));
    let name = tokio::time::timeout(NAME_TIMEOUT, lookup).await.ok()?.ok()?.ok()?;
    (name.parse::<IpAddr>().is_err() && !name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_net_lists_its_hosts_without_itself_the_network_or_the_broadcast_address() {
        let net = LanNet { local: Ipv4Addr::new(192, 168, 1, 7), prefix_len: 24 };
        let hosts: Vec<_> = net.hosts().collect();
        assert_eq!(hosts.len(), 253);
        assert!(!hosts.contains(&Ipv4Addr::new(192, 168, 1, 0)));
        assert!(!hosts.contains(&Ipv4Addr::new(192, 168, 1, 255)));
        assert!(!hosts.contains(&Ipv4Addr::new(192, 168, 1, 7)));
        let small = LanNet { local: Ipv4Addr::new(10, 0, 0, 9), prefix_len: 29 };
        assert_eq!(small.hosts().count(), 5);
    }

    #[tokio::test]
    async fn a_listener_with_an_ssh_banner_is_found_and_one_without_is_not() {
        let ssh = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let ssh_port = ssh.local_addr().unwrap().port();
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            while let Ok((mut s, _)) = ssh.accept().await {
                let _ = s.write_all(b"SSH-2.0-OpenSSH_9.9 Test\r\n").await;
            }
        });
        let silent = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let silent_port = silent.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((s, _)) = silent.accept().await {
                held.push(s);
            }
        });
        let host = probe(Ipv4Addr::LOCALHOST, ssh_port).await.expect("ssh banner");
        assert_eq!(host.banner.as_deref(), Some("SSH-2.0-OpenSSH_9.9 Test"));
        assert!(probe(Ipv4Addr::LOCALHOST, silent_port).await.is_none());
    }
}
