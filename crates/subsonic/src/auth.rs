//! Who may use the server: only someone with the password, and unless the
//! user says otherwise only from the network this computer is on.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::params::Params;
use crate::reply::Fail;

/// Wrong passwords one device may send before it has to wait.
const MAX_WRONG: u32 = 10;
const WAIT: Duration = Duration::from_secs(60);

/// Whether an address belongs to a local network rather than the internet:
/// private and link-local ranges, and this computer itself.
pub fn is_local(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            v6.is_loopback() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80
        }
    }
}

/// This computer's addresses that a phone on the same network can reach,
/// likeliest first. VPN links (a network of one) come last.
pub fn addresses() -> Vec<Ipv4Addr> {
    home(&interfaces())
}

/// This computer's addresses in a private VPN such as Tailscale, which a
/// phone in the same VPN reaches from anywhere.
pub fn vpn_addresses() -> Vec<Ipv4Addr> {
    vpn(&interfaces())
}

/// Every IPv4 address here, with its network's mask.
fn interfaces() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) => Some((a.ip, a.netmask)),
            _ => None,
        })
        .collect()
}

/// 100.64.0.0/10, which such VPNs use. The internet never does, though a
/// provider may inside its own network, so it doesn't count as home.
fn is_vpn(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && o[1] & 0xc0 == 64
}

fn vpn(all: &[(Ipv4Addr, Ipv4Addr)]) -> Vec<Ipv4Addr> {
    let mut v: Vec<_> = all.iter().map(|a| a.0).filter(|ip| is_vpn(*ip)).collect();
    v.sort();
    v.dedup();
    v
}

fn home(all: &[(Ipv4Addr, Ipv4Addr)]) -> Vec<Ipv4Addr> {
    let mut all: Vec<(u8, Ipv4Addr)> = all
        .iter()
        .filter(|(ip, _)| ip.is_private())
        .map(|&(ip, mask)| {
            let rank = match (mask == Ipv4Addr::BROADCAST, ip.octets()[0]) {
                (true, _) => 3,
                (_, 192) => 0,
                (_, 10) => 1,
                _ => 2,
            };
            (rank, ip)
        })
        .collect();
    all.sort();
    all.dedup();
    all.into_iter().map(|(_, ip)| ip).collect()
}

/// Compares without stopping at the first difference, so timing tells nothing.
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn unhex(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let out: Option<Vec<u8>> = bytes
        .chunks(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
        .collect();
    String::from_utf8(out?).ok()
}

/// Checks the name and password a request carries: the password itself,
/// hex-coded ("enc:"), or as md5(password + salt), which most apps send.
pub fn check(p: &Params, username: &str, password: &str) -> Result<(), Fail> {
    if p.get("apiKey").is_some() {
        return Err(Fail::new(
            42,
            "Murmur doesn't use API keys. Sign in with the username and password from its Settings.",
        ));
    }
    let user = p.get("u").ok_or_else(|| Fail::missing("u"))?;
    let right = match (p.get("t"), p.get("s"), p.get("p")) {
        (Some(t), Some(s), _) => {
            let want = format!("{:x}", md5::compute(format!("{password}{s}")));
            same(&t.to_ascii_lowercase(), &want)
        }
        (_, _, Some(given)) => match given.strip_prefix("enc:") {
            Some(hex) => unhex(hex).is_some_and(|g| same(&g, password)),
            None => same(given, password),
        },
        _ => return Err(Fail::missing("t and s, or p")),
    };
    if right && !password.is_empty() && user.trim().eq_ignore_ascii_case(username) {
        Ok(())
    } else {
        Err(Fail::new(40, "Wrong username or password"))
    }
}

/// Slows down guessing: after a run of wrong passwords, an address has to
/// wait a minute.
#[derive(Default)]
pub struct Guesses(Mutex<HashMap<IpAddr, (u32, Instant)>>);

impl Guesses {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<IpAddr, (u32, Instant)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn blocked(&self, ip: IpAddr) -> bool {
        let mut m = self.map();
        m.retain(|_, (_, at)| at.elapsed() < WAIT);
        m.get(&ip).is_some_and(|(n, _)| *n >= MAX_WRONG)
    }

    pub fn wrong(&self, ip: IpAddr) {
        let mut m = self.map();
        let e = m.entry(ip).or_insert((0, Instant::now()));
        *e = (e.0 + 1, Instant::now());
    }

    pub fn right(&self, ip: IpAddr) {
        self.map().remove(&ip);
    }
}

/// Easy to read off a screen and type on a phone: no 0/o, 1/l/i.
const LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

/// A new password: four groups of four, about 79 bits.
pub fn new_password() -> anyhow::Result<String> {
    let mut out = String::new();
    while out.len() < 19 {
        let mut b = [0u8; 1];
        getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
        // Bytes past the last full round would favour some letters.
        if usize::from(b[0]) >= 256 - 256 % LETTERS.len() {
            continue;
        }
        if matches!(out.len(), 4 | 9 | 14) {
            out.push('-');
        }
        out.push(char::from(LETTERS[usize::from(b[0]) % LETTERS.len()]));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(q: &str) -> Params {
        Params::parse(Some(q), None)
    }

    #[test]
    fn sorts_out_home_and_vpn_addresses() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        let (lan, one) = (ip("255.255.255.0"), Ipv4Addr::BROADCAST);
        let all = [
            (ip("127.0.0.1"), ip("255.0.0.0")),
            (ip("100.101.7.9"), one),
            (ip("10.2.0.2"), one),
            (ip("172.20.0.1"), lan),
            (ip("192.168.1.20"), lan),
            (ip("100.20.0.1"), lan),
        ];
        assert_eq!(
            home(&all),
            [ip("192.168.1.20"), ip("172.20.0.1"), ip("10.2.0.2")]
        );
        assert_eq!(vpn(&all), [ip("100.101.7.9")]);
    }

    #[test]
    fn every_way_to_send_the_password() {
        let ok = |q: &str| check(&p(q), "joe", "sesame").is_ok();
        // The documentation's own example.
        assert!(ok("u=joe&s=c19b2d&t=26719a1196d2a940705a59634eb18eab"));
        assert!(ok("u=Joe&p=sesame"));
        assert!(ok("u=joe&p=enc:736573616d65"));
        assert!(!ok("u=joe&p=enc:73657361"));
        assert!(!ok("u=joe&p=enc:zz"));
        assert!(!ok("u=joe&p=wrong"));
        assert!(!ok("u=ann&p=sesame"));
        assert!(!ok("u=joe&s=c19b2e&t=26719a1196d2a940705a59634eb18eab"));
        assert_eq!(check(&p("u=joe"), "joe", "x").unwrap_err().code, 10);
        assert_eq!(check(&p("apiKey=1"), "joe", "x").unwrap_err().code, 42);
        assert_eq!(check(&p("u=joe&p="), "joe", "").unwrap_err().code, 40);
    }

    #[test]
    fn local_networks_only() {
        let l = |s: &str| is_local(s.parse().unwrap());
        for ip in [
            "192.168.1.20",
            "10.0.0.4",
            "172.16.3.3",
            "127.0.0.1",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.1.5",
        ] {
            assert!(l(ip), "{ip}");
        }
        for ip in [
            "8.8.8.8",
            "172.32.0.1",
            "100.64.0.1",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ] {
            assert!(!l(ip), "{ip}");
        }
    }

    #[test]
    fn guessing_is_slowed_down() {
        let g = Guesses::default();
        let ip: IpAddr = "192.168.1.9".parse().unwrap();
        for _ in 0..MAX_WRONG {
            assert!(!g.blocked(ip));
            g.wrong(ip);
        }
        assert!(g.blocked(ip));
        assert!(!g.blocked("192.168.1.10".parse().unwrap()));
        g.right(ip);
        assert!(!g.blocked(ip));
    }

    #[test]
    fn made_passwords_are_long_and_differ() {
        let (a, b) = (new_password().unwrap(), new_password().unwrap());
        assert_eq!(a.len(), 19, "{a}");
        assert_eq!(a.matches('-').count(), 3);
        assert_ne!(a, b);
    }
}
