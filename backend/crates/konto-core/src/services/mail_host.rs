//! Whoever hosts Konto for others can allow only public mail servers. Otherwise
//! the server name somebody enters would be a way into the host's own network.
//! Off by default: at home or in an office, a mail server nearby is normal.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::mail_provider::Problem;

static ONLY_PUBLIC: AtomicBool = AtomicBool::new(false);
const LIMIT: Duration = Duration::from_secs(10);
const PORTS: [u16; 6] = [25, 465, 587, 2465, 2525, 2587];

/// From now on, for this whole program.
pub fn only_public() {
    ONLY_PUBLIC.store(true, Ordering::Relaxed);
}

pub fn is_only_public() -> bool {
    ONLY_PUBLIC.load(Ordering::Relaxed)
}

/// The address to connect to, so the name cannot lead elsewhere a moment later.
/// `None`: any server is allowed.
pub async fn checked(host: &str, port: u16) -> Result<Option<IpAddr>, Problem> {
    if !is_only_public() {
        return Ok(None);
    }
    public(host, port).await.map(Some)
}

async fn public(host: &str, port: u16) -> Result<IpAddr, Problem> {
    if !PORTS.contains(&port) {
        return Err(Problem::Host);
    }
    for address in public_addresses(host, port).await.ok_or(Problem::Host)? {
        let tried = tokio::time::timeout(LIMIT, tokio::net::TcpStream::connect(address)).await;
        if matches!(tried, Ok(Ok(_))) {
            return Ok(address.ip());
        }
    }
    Err(Problem::Unreachable)
}

/// `None` if the name leads into the own network or nowhere.
async fn public_addresses(host: &str, port: u16) -> Option<Vec<SocketAddr>> {
    let found = tokio::time::timeout(LIMIT, tokio::net::lookup_host((host, port))).await;
    let found: Vec<_> = found.ok()?.ok()?.collect();
    // One internal address among public ones is no accident.
    let good = !found.is_empty() && found.iter().all(|a| is_public(a.ip()) && !is_ours(a.ip()));
    good.then_some(found)
}

/// For other addresses strangers may name, whatever is allowed for mail.
pub async fn public_address(host: &str, port: u16) -> Option<IpAddr> {
    public_addresses(host, port).await?.first().map(SocketAddr::ip)
}

/// Services on this machine may trust its own public address.
fn is_ours(ip: IpAddr) -> bool {
    UdpSocket::bind((ip, 0)).is_ok()
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19)))
}

/// Only the range given out to the internet, without its parts that are special
/// or lead to IPv4 addresses.
fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    let special = (a == 0x2001 && (b < 0x0200 || b == 0x0db8)) || a == 0x2002 || a == 0x3fff;
    (0x2000..0x4000).contains(&a) && !special
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn internal_addresses_are_recognised() {
        for ip in [
            "127.0.0.1", "10.0.0.1", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1",
            "0.0.0.0", "198.18.0.1", "192.0.0.1", "224.0.0.1", "255.255.255.255", "::1", "::",
            "fe80::1", "fd00::1", "::ffff:127.0.0.1", "::ffff:8.8.8.8", "64:ff9b::7f00:1",
            "2002:7f00:1::", "2001::1", "2001:db8::1", "ff02::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.15.0.1", "172.32.0.1", "100.128.0.1", "2a01:4f8::1", "2606:4700::1"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_ours("127.0.0.1".parse().unwrap()));
    }

    #[tokio::test]
    async fn names_and_odd_spellings_are_resolved_first() {
        for host in ["localhost", "127.0.0.1", "127.1", "2130706433", "0x7f000001", "::1", ""] {
            assert_eq!(public(host, 587).await, Err(Problem::Host), "{host}");
        }
        assert_eq!(public("8.8.8.8", 22).await, Err(Problem::Host));
        assert_eq!(checked("localhost", 22).await, Ok(None));
    }
}
