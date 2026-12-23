//! A SOCKS5 client: reaches an SSH server through a proxy that needs no login.

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// `host` and `port` of a proxy written as `host:port`, `[::1]:1080` or `socks5://host:port`.
pub fn parse_proxy_address(raw: &str) -> Option<(String, u16)> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix("socks5h://")
        .or_else(|| raw.strip_prefix("socks5://"))
        .unwrap_or(raw);
    let (host, port) = raw.rsplit_once(':')?;
    let host = host.trim_matches(['[', ']']);
    let port = port.parse::<u16>().ok().filter(|p| *p > 0)?;
    (!host.is_empty() && !host.contains(char::is_whitespace)).then(|| (host.to_owned(), port))
}

/// Asks the proxy behind `stream` to open a connection to `host:port`. The name is resolved by
/// the proxy, so a host only the proxy's network knows works. On success `stream` carries the
/// connection.
pub async fn connect<S>(stream: &mut S, host: &str, port: u16) -> io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    stream.write_all(&[0x05, 0x01, 0x00]).await?;
    let mut choice = [0u8; 2];
    stream.read_exact(&mut choice).await?;
    if choice[0] != 0x05 {
        return Err(refused("the proxy does not speak SOCKS5"));
    }
    if choice[1] != 0x00 {
        return Err(refused("the proxy asks for a login, which is not supported"));
    }

    let mut request = vec![0x05, 0x01, 0x00];
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        request.push(0x01);
        request.extend_from_slice(&ip.octets());
    } else if let Ok(ip) = host.parse::<Ipv6Addr>() {
        request.push(0x04);
        request.extend_from_slice(&ip.octets());
    } else {
        let name = host.as_bytes();
        let len = u8::try_from(name.len()).map_err(|_| refused("the host name is too long for SOCKS5"))?;
        request.push(0x03);
        request.push(len);
        request.extend_from_slice(name);
    }
    request.extend_from_slice(&port.to_be_bytes());
    stream.write_all(&request).await?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[0] != 0x05 {
        return Err(refused("the proxy does not speak SOCKS5"));
    }
    if head[1] != 0x00 {
        return Err(refused(reply_text(head[1])));
    }
    let skip = match head[3] {
        0x01 => 4,
        0x04 => 16,
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            usize::from(len[0])
        }
        _ => return Err(refused("the proxy sent an address that SOCKS5 does not define")),
    };
    let mut bound = vec![0u8; skip + 2];
    stream.read_exact(&mut bound).await?;
    Ok(())
}

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionRefused, why)
}

fn reply_text(code: u8) -> &'static str {
    match code {
        0x01 => "the proxy failed",
        0x02 => "the proxy's rules do not allow this connection",
        0x03 => "the proxy has no route to the network",
        0x04 => "the proxy could not reach the host",
        0x05 => "the host refused the connection",
        0x06 => "the connection timed out at the proxy",
        0x07 => "the proxy does not support this command",
        0x08 => "the proxy does not support this address type",
        _ => "the proxy refused the connection",
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{duplex, AsyncReadExt, AsyncWriteExt};

    use super::{connect, parse_proxy_address};

    #[test]
    fn a_proxy_address_may_carry_a_scheme_and_brackets() {
        assert_eq!(parse_proxy_address("127.0.0.1:1080"), Some(("127.0.0.1".into(), 1080)));
        assert_eq!(parse_proxy_address(" socks5://proxy.lan:9050 "), Some(("proxy.lan".into(), 9050)));
        assert_eq!(parse_proxy_address("socks5h://[::1]:1080"), Some(("::1".into(), 1080)));
        for bad in ["", "proxy", "proxy:0", "proxy:99999", "pro xy:1080", ":1080"] {
            assert_eq!(parse_proxy_address(bad), None, "{bad:?}");
        }
    }

    #[tokio::test]
    async fn the_proxy_is_asked_to_resolve_the_name_and_the_stream_then_carries_the_connection() {
        let (mut client, mut proxy) = duplex(256);
        let server = tokio::spawn(async move {
            let mut greeting = [0u8; 3];
            proxy.read_exact(&mut greeting).await.unwrap();
            assert_eq!(greeting, [5, 1, 0]);
            proxy.write_all(&[5, 0]).await.unwrap();
            let mut head = [0u8; 5];
            proxy.read_exact(&mut head).await.unwrap();
            assert_eq!(&head[..4], [5, 1, 0, 3]);
            let mut rest = vec![0u8; usize::from(head[4]) + 2];
            proxy.read_exact(&mut rest).await.unwrap();
            assert_eq!(&rest[..rest.len() - 2], b"build.example.com");
            assert_eq!(&rest[rest.len() - 2..], 2222u16.to_be_bytes());
            proxy.write_all(&[5, 0, 0, 1, 10, 0, 0, 1, 0x1f, 0x90]).await.unwrap();
            proxy.write_all(b"SSH-2.0-test").await.unwrap();
        });

        connect(&mut client, "build.example.com", 2222).await.unwrap();
        let mut banner = [0u8; 12];
        client.read_exact(&mut banner).await.unwrap();
        assert_eq!(&banner, b"SSH-2.0-test", "nothing of the proxy's answer is left in front of the SSH banner");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn a_refusal_names_what_the_proxy_said() {
        let (mut client, mut proxy) = duplex(256);
        tokio::spawn(async move {
            let mut buf = [0u8; 3];
            proxy.read_exact(&mut buf).await.unwrap();
            proxy.write_all(&[5, 0]).await.unwrap();
            let mut req = [0u8; 10];
            proxy.read_exact(&mut req).await.unwrap();
            proxy.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
        });
        let err = connect(&mut client, "10.0.0.5", 22).await.unwrap_err();
        assert_eq!(err.to_string(), "the host refused the connection");
    }

    #[tokio::test]
    async fn a_proxy_that_wants_a_login_is_refused_clearly() {
        let (mut client, mut proxy) = duplex(256);
        tokio::spawn(async move {
            let mut buf = [0u8; 3];
            proxy.read_exact(&mut buf).await.unwrap();
            proxy.write_all(&[5, 2]).await.unwrap();
        });
        let err = connect(&mut client, "10.0.0.5", 22).await.unwrap_err();
        assert!(err.to_string().contains("login"), "{err}");
    }
}
