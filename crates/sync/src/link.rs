//! Der Link im QR-Code: wer der Computer ist, wo er zu finden ist und eine Zufallszahl, die nur einmal gilt.
use std::net::IpAddr;

use iroh::{EndpointAddr, EndpointId, TransportAddr};

pub const START: &str = "swissecho://verbinden/1/";
/// So viele Adressen passen in einen Code, den jede Kamera liest.
const PLACES: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub to: EndpointAddr,
    pub secret: String,
}

/// Adressen als Text: das Relay zuerst, dann die des Heimnetzes, denn nicht alle haben Platz.
pub fn places(addr: &EndpointAddr) -> Vec<String> {
    let relays = addr.relay_urls().map(|url| url.to_string());
    let mut own: Vec<_> = addr.ip_addrs().collect();
    own.sort_by_key(|at| match at.ip() {
        IpAddr::V4(ip) if ip.octets()[0] == 192 => 0,
        IpAddr::V4(ip) if ip.is_private() => 1,
        IpAddr::V4(_) => 2,
        IpAddr::V6(_) => 3,
    });
    relays.chain(own.into_iter().map(|ip| ip.to_string())).take(PLACES).collect()
}

/// Unlesbares zählt nicht; vielleicht stammt es von einer neueren App.
pub fn address(id: EndpointId, places: &[String]) -> EndpointAddr {
    let read = |place: &String| {
        if place.starts_with("https://") { place.parse().ok().map(TransportAddr::Relay) } else { place.parse().ok().map(TransportAddr::Ip) }
    };
    EndpointAddr::from_parts(id, places.iter().take(PLACES).filter_map(read))
}

impl Link {
    pub fn write(&self) -> String {
        let places: String = places(&self.to).iter().map(|place| format!("/{}", place.replace("https://", "~").replace('/', ""))).collect();
        format!("{START}{}/{}{places}", self.to.id, self.secret)
    }

    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.trim().strip_prefix(START)?.split('/');
        let id = parts.next()?.parse().ok()?;
        let secret = parts.next().filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))?.to_owned();
        let places: Vec<String> = parts.map(|place| place.replace('~', "https://")).collect();
        Some(Link { to: address(id, &places), secret })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    #[test]
    fn a_link_survives_the_camera() {
        let id = SecretKey::from_bytes(&[7; 32]).public();
        let to = address(id, &["https://euc1-1.relay.n0.iroh.link./".into(), "192.168.1.20:4711".into(), "[2001:db8::1]:4711".into(), "?".into()]);
        assert_eq!(3, to.addrs.len());
        let link = Link { to, secret: "0123456789abcdef0123456789abcdef".into() };
        assert!(link.write().len() < 260, "{}", link.write());
        assert_eq!(Some(link.clone()), Link::read(&format!(" {}\n", link.write())));
        for bad in ["", "https://swissecho.ch", "swissecho://verbinden/2/x/y", "swissecho://verbinden/1/", &link.write()[..100]] {
            assert_eq!(None, Link::read(bad), "{bad}");
        }
    }
}
