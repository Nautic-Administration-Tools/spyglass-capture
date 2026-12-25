//! Which servers a destination may talk to.
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

/// What the user agreed to for one server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    /// As shown to the user: `api.example.com`, or `nas.test:8443` for an unusual port.
    pub host: String,
    /// The user accepted a connection without encryption.
    #[serde(default)]
    pub plain_http: bool,
    /// The user accepted a server on this computer or in the local network.
    #[serde(default)]
    pub private_network: bool,
}

/// The real server of an address. International names stay in their encoded form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub https: bool,
    pub host: String,
    /// The name or number means this computer itself.
    pub loopback: bool,
    /// The address is a number inside a private network. A name is only known after a lookup.
    pub private: bool,
}

impl Server {
    pub(crate) fn of(url: &Url) -> Result<Self, String> {
        let https = match url.scheme() {
            "https" => true,
            "http" => false,
            _ => return Err("must start with https://".into()),
        };
        if !url.username().is_empty() || url.password().is_some() {
            return Err("must not contain a user name or password before the server name".into());
        }
        let (loopback, private) = match url.host().ok_or("has no server name")? {
            Host::Ipv4(ip) => (ip.is_loopback(), !is_public(ip.into())),
            Host::Ipv6(ip) => (ip.is_loopback(), !is_public(ip.into())),
            Host::Domain(name) => {
                let name = name.trim_end_matches('.');
                let local = name == "localhost" || name.ends_with(".localhost");
                (local, local)
            }
        };
        let name = url.host_str().unwrap_or_default();
        let host = match url.port() {
            Some(port) => format!("{name}:{port}"),
            None => name.to_string(),
        };
        Ok(Self {
            https,
            host,
            loopback,
            private,
        })
    }

    /// Plain HTTP that needs its own warning.
    pub fn needs_http_approval(&self) -> bool {
        !self.https && !self.loopback
    }
}

/// True only for addresses on the open internet. Everything unusual counts as private.
pub(crate) fn is_public(ip: IpAddr) -> bool {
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
        // Shared address space of internet providers, also used by VPNs.
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        // Multicast, reserved and broadcast.
        || a >= 224)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // Forms that carry an IPv4 address inside.
    let inner = |high: u16, low: u16| Ipv4Addr::from((u32::from(high) << 16) | u32::from(low));
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return is_public_v4(inner(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return is_public_v4(inner(s[1], s[2]));
    }
    // Only 2000::/3 is in public use. Leave out Teredo, special-purpose and documentation blocks.
    s[0] & 0xe000 == 0x2000
        && !(s[0] == 0x2001 && s[1] < 0x0200)
        && !(s[0] == 0x2001 && s[1] == 0x0db8)
        && !(s[0] == 0x3fff && s[1] < 0x1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_private_addresses() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "198.18.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12::1",
            "ff02::1",
            "::ffff:10.0.0.1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
            "2001:db8::1",
            "2001::1",
            "::127.0.0.1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "8.8.8.8",
            "172.32.0.1",
            "2606:4700::1111",
            "::ffff:8.8.8.8",
            "2001:4860::1",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn shows_the_real_server() {
        let server = |s: &str| Server::of(&Url::parse(s).unwrap());
        assert_eq!(server("https://A.test/x").unwrap().host, "a.test");
        assert_eq!(server("https://a.test:8443/x").unwrap().host, "a.test:8443");
        // A Cyrillic letter that looks like a Latin one stays visible.
        assert_eq!(
            server("https://ex\u{430}mple.test/").unwrap().host,
            "xn--exmple-4nf.test"
        );
        // Unusual spellings of 127.0.0.1.
        for address in ["http://2130706433/", "http://0x7f.1/", "http://127.1/"] {
            assert!(server(address).unwrap().loopback, "{address}");
        }
        assert!(server("https://good.test@evil.test/").is_err());
        assert!(server("ftp://a.test/").is_err());
        assert!(server("http://a.test/").unwrap().needs_http_approval());
        assert!(!server("http://localhost:9/").unwrap().needs_http_approval());
    }
}
