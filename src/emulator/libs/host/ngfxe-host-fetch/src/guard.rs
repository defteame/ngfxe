// SPDX-License-Identifier: MPL-2.0

//! The hosted policy: what a server may reach for visitors' phones, through `ngfxe-gateway`'s client (which sends the
//! hops of [`crate::plan`]) and its relay. The host's own fetches have no policy ([`crate::Fetcher::new`]).
//!
//! - [`Guard`]: the public internet only ([`Guard::allows`]). Every address a name resolves to is checked before a
//!   connection, and only allowed addresses are connected to, so a name cannot be rebound past the check.
//! - [`Hosted`]: the guard and the rules every hop's URL must pass before it is asked ([`Hosted::hop`]); the headers a
//!   hosted fetch never sends ([`hosted_sendable`]); one *no such site* for every failed or refused lookup
//!   ([`crate::plan`]).
//! - [`Lookup`]: the resolver the guard asks (the system's by default; tests' fakes drive DNS rebinding).

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use ngfxe_host::url::Authority;

use crate::{NetFailed, NetFailure};

/// The ports a hosted fetch may ask \[S\]: HTTP's, HTTPS's and 8080, which WAP-era sites also served on.
pub const HOSTED_PORTS: [u16; 3] = [80, 443, 8080];

/// The addresses a hosted fetch or relay may reach: the public internet only, so a server's visitors cannot reach its
/// own network (SSRF).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Guard {
    /// The server's own (public) addresses, refused too.
    pub own: Vec<IpAddr>,
    /// Loopback allowed: tests' local servers, a local measurement; never in a hosted gateway.
    pub loopback: bool,
}

impl Guard {
    /// Whether `ip:port` may be reached, and if not, why.
    ///
    /// # Errors
    ///
    /// Why not: an address IANA's special-purpose registries mark not globally reachable (private, loopback,
    /// link-local, shared, multicast, reserved, documentation, benchmarking, translation and tunnelling ranges, also in
    /// an IPv4-mapped or NAT64 form), the server's own, or a privileged port other than HTTP's and HTTPS's.
    pub fn allows(&self, ip: IpAddr, port: u16) -> Result<(), &'static str> {
        if port != 80 && port != 443 && port < 1024 {
            return Err("a privileged port other than HTTP's and HTTPS's");
        }
        self.allows_address(ip)
    }

    /// Whether `ip` may be reached on some port, and if not, why: [`Guard::allows`] without the port rule, for the
    /// hosted relay, whose ports `ngfxe_emu_proto::relay::refusal` judges.
    ///
    /// # Errors
    ///
    /// Why not: an address IANA's special-purpose registries mark not globally reachable, or the server's own.
    pub fn allows_address(&self, ip: IpAddr) -> Result<(), &'static str> {
        if self.own.iter().any(|o| same(*o, ip)) {
            return Err("the server's own address");
        }
        if self.loopback && is_loopback(ip) {
            return Ok(());
        }
        match ip {
            IpAddr::V4(v4) => v4_refused(v4.octets()),
            IpAddr::V6(v6) => v6_refused(v6),
        }
    }
}

/// Two addresses the same, an IPv4 address and its IPv4-mapped form alike.
fn same(a: IpAddr, b: IpAddr) -> bool {
    let canon = |ip: IpAddr| match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        v4 => v4,
    };
    canon(a) == canon(b)
}

/// Loopback, in either family (an IPv4-mapped loopback too).
fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
    }
}

/// Why an IPv4 address is refused, if it is: the blocks IANA's IPv4 Special-Purpose Address Registry (RFC 6890, as
/// updated) marks not globally reachable, multicast (RFC 5771) and the limited broadcast \[R\]. The registry's
/// globally reachable entries (192.31.196.0/24 AS112, 192.52.193.0/24 AMT, 192.175.48.0/24) pass.
///
/// The relay refuses the same addresses (`ngfxe_emu_proto::relay::refusal`) except 6to4's relays; a test holds the two
/// together (`the_hosted_guard_refuses_the_relays_addresses_and_6to4`).
fn v4_refused([a, b, c, _]: [u8; 4]) -> Result<(), &'static str> {
    match (a, b, c) {
        (0, _, _) => Err("this network (0.0.0.0/8, RFC 791)"),
        (10, _, _) => Err("a private address (10.0.0.0/8, RFC 1918)"),
        (100, 64..=127, _) => Err("a shared address (100.64.0.0/10, RFC 6598)"),
        (127, _, _) => Err("loopback (127.0.0.0/8, RFC 1122)"),
        (169, 254, _) => {
            Err("a link-local address (169.254.0.0/16, RFC 3927; the cloud's metadata service among them)")
        }
        (172, 16..=31, _) => Err("a private address (172.16.0.0/12, RFC 1918)"),
        (192, 0, 0) => Err("IETF protocol assignments (192.0.0.0/24, RFC 6890)"),
        (192, 0, 2) => Err("a documentation address (192.0.2.0/24, RFC 5737)"),
        (198, 51, 100) | (203, 0, 113) => Err("a documentation address (RFC 5737)"),
        (192, 88, 99) => Err("a 6to4 relay (192.88.99.0/24, RFC 7526)"),
        (192, 168, _) => Err("a private address (192.168.0.0/16, RFC 1918)"),
        (198, 18..=19, _) => Err("a benchmarking address (198.18.0.0/15, RFC 2544)"),
        (224..=239, _, _) => Err("a multicast address (224.0.0.0/4, RFC 5771)"),
        (240..=255, _, _) => Err(
            "a reserved or broadcast address (240.0.0.0/4, the registry's reserved block; 255.255.255.255, RFC 919)",
        ),
        _ => Ok(()),
    }
}

/// Why an IPv6 address is refused, if it is: the blocks IANA's IPv6 Special-Purpose Address Registry (RFC 6890, as
/// updated) marks not globally reachable, multicast and the deprecated site-local block \[R\]; a form that embeds an
/// IPv4 address is judged by that address.
fn v6_refused(v6: Ipv6Addr) -> Result<(), &'static str> {
    let s = v6.segments();
    let embedded = |hi: u16, lo: u16| {
        let [a, b] = hi.to_be_bytes();
        let [c, d] = lo.to_be_bytes();
        v4_refused([a, b, c, d])
    };
    if let Some(v4) = v6.to_ipv4_mapped() {
        // ::ffff:0:0/96 (RFC 4291): the IPv4 address's own rules
        return v4_refused(v4.octets());
    }
    if s[0] == 0x0064 && s[1] == 0xFF9B && s[2..6] == [0; 4] {
        // 64:ff9b::/96, NAT64's well-known prefix (RFC 6052): the embedded IPv4 address's rules
        return embedded(s[6], s[7]);
    }
    if s[0] == 0x0064 && s[1] == 0xFF9B && s[2] == 0x0001 {
        return Err("a local-use translation address (64:ff9b:1::/48, RFC 8215)");
    }
    if v6.is_unspecified() || v6.is_loopback() {
        return Err("loopback or unspecified (::1/128, ::/128, RFC 4291)");
    }
    if s[0..6] == [0; 6] {
        return Err("an IPv4-compatible address (::/96, RFC 4291, deprecated)");
    }
    if s[0] == 0x0100 && s[1..4] == [0; 3] {
        return Err("a discard address (100::/64, RFC 6666)");
    }
    if s[0] == 0x0100 && s[1..3] == [0; 2] && s[3] == 0x0001 {
        return Err("a dummy prefix (100:0:0:1::/64, RFC 9780)");
    }
    if s[0] == 0x2001 && s[1] < 0x0200 {
        // 2001::/23 (RFC 2928): Teredo, benchmarking and ORCHID among them; no page lives there
        return Err("IETF protocol assignments (2001::/23, RFC 2928)");
    }
    if s[0] == 0x2001 && s[1] == 0x0DB8 {
        return Err("a documentation address (2001:db8::/32, RFC 3849)");
    }
    if s[0] == 0x2002 {
        return Err("a 6to4 address (2002::/16, RFC 3056)");
    }
    if s[0] == 0x3FFF && s[1] < 0x1000 {
        return Err("a documentation address (3fff::/20, RFC 9637)");
    }
    if s[0] == 0x5F00 {
        return Err("a segment-routing identifier (5f00::/16, RFC 9602)");
    }
    if s[0] & 0xFE00 == 0xFC00 {
        return Err("a private address (unique local, fc00::/7, RFC 4193)");
    }
    if s[0] & 0xFFC0 == 0xFE80 {
        return Err("a link-local address (fe80::/10, RFC 4291)");
    }
    if s[0] & 0xFFC0 == 0xFEC0 {
        return Err("a site-local address (fec0::/10, RFC 3879, deprecated)");
    }
    if s[0] & 0xFF00 == 0xFF00 {
        return Err("a multicast address (ff00::/8, RFC 4291)");
    }
    if s[0] & 0xE000 != 0x2000 {
        // an allow-list beside the blocks above: outside global unicast (2000::/3), all is unassigned or reserved
        return Err("outside the global unicast space (2000::/3, RFC 4291)");
    }
    Ok(())
}

/// The resolver the guard asks: a name to its addresses (the system's when [`Hosted::lookup`] is `None`).
pub trait Lookup: Send + Sync + fmt::Debug {
    /// `host`'s addresses (no port; the URL's is added).
    ///
    /// # Errors
    ///
    /// The name does not resolve.
    fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>>;

    /// `host`'s answer when it is at hand without asking (a cache's: [`Cached`]), else `None` and [`Lookup::lookup`]
    /// asks. For a caller on an async runtime, which must not wait on the system's resolver in its own task.
    fn kept(&self, _host: &str) -> Option<std::io::Result<Vec<IpAddr>>> {
        None
    }
}

/// A name's addresses kept this long \[S\]: a page and its images ask one name many times in a few seconds.
#[cfg(not(target_arch = "wasm32"))]
const CACHED_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// A name that did not resolve kept this long \[S\]: shorter, so a site that comes back is soon found again.
#[cfg(not(target_arch = "wasm32"))]
const FAILED_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// Names kept at most \[S\].
#[cfg(not(target_arch = "wasm32"))]
const CACHED_MAX: usize = 4096;

/// A name's answer as kept: until when, and its addresses (none: it did not resolve).
#[cfg(not(target_arch = "wasm32"))]
type Kept = (std::time::Instant, Option<Vec<IpAddr>>);

/// A [`Lookup`] whose answers are kept a while (`CACHED_FOR`, `FAILED_FOR`, at most `CACHED_MAX` names): the gateway's
/// client's resolver, one lookup per name a minute instead of one per fetch. The guard is no weaker: every address of a
/// kept answer is checked on every connection, and a connection goes only to those, so a name rebound after its answer
/// was kept reaches nothing new.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub struct Cached {
    inner: Arc<dyn Lookup>,
    kept: std::sync::Mutex<std::collections::BTreeMap<String, Kept>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Cached {
    /// `inner`'s answers, kept.
    #[must_use]
    pub fn new(inner: Arc<dyn Lookup>) -> Cached {
        Cached {
            inner,
            kept: std::sync::Mutex::default(),
        }
    }

    /// The system's resolver, cached; each lookup runs on the calling thread (the fetch's).
    #[must_use]
    pub fn system() -> Cached {
        Cached::new(Arc::new(System))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Lookup for Cached {
    fn kept(&self, host: &str) -> Option<std::io::Result<Vec<IpAddr>>> {
        use std::sync::PoisonError;
        let now = std::time::Instant::now();
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.get(host).filter(|(until, _)| *until > now).map(|(_, a)| {
            a.clone()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such name"))
        })
    }

    fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        use std::sync::PoisonError;
        let now = std::time::Instant::now();
        let fresh = {
            let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            kept.get(host).filter(|(until, _)| *until > now).map(|(_, a)| a.clone())
        };
        let answer = match fresh {
            Some(a) => a,
            None => {
                let a = self.inner.lookup(host).ok().filter(|a| !a.is_empty());
                let until = now + if a.is_some() { CACHED_FOR } else { FAILED_FOR };
                let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
                if kept.len() >= CACHED_MAX {
                    kept.retain(|_, (u, _)| *u > now);
                    if kept.len() >= CACHED_MAX {
                        // full of fresh names: drop the one that expires soonest
                        if let Some(k) = kept.iter().min_by_key(|(_, (u, _))| *u).map(|(k, _)| k.clone()) {
                            kept.remove(&k);
                        }
                    }
                }
                kept.insert(host.to_owned(), (until, a.clone()));
                a
            }
        };
        answer.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such name"))
    }
}

/// The system's resolver (`getaddrinfo`), on the asking thread.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct System;

#[cfg(not(target_arch = "wasm32"))]
impl Lookup for System {
    fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        use std::net::ToSocketAddrs as _;
        Ok((host, 0).to_socket_addrs()?.map(|a| a.ip()).collect())
    }
}

/// The hosted policy: the guard and the rules every hop must pass.
#[derive(Clone, Debug)]
pub struct Hosted {
    /// The addresses a connection may reach.
    pub guard: Guard,
    /// The ports a URL may name ([`HOSTED_PORTS`]; a test's local server's own).
    pub ports: Vec<u16>,
    /// Domains refused by name with every subdomain, lower case (the gateway's own, `ngfxe.com`).
    pub refused: Vec<String>,
    /// The resolver; `None`: the system's.
    pub lookup: Option<Arc<dyn Lookup>>,
}

impl Hosted {
    /// The rules with `guard`: [`HOSTED_PORTS`], no refused domain, the system's resolver.
    #[must_use]
    pub fn new(guard: Guard) -> Hosted {
        Hosted {
            guard,
            ports: HOSTED_PORTS.to_vec(),
            refused: Vec::new(),
            lookup: None,
        }
    }

    /// With `domains` refused by name, each with every subdomain.
    #[must_use]
    pub fn refusing(mut self, domains: &[&str]) -> Hosted {
        self.refused
            .extend(domains.iter().map(|d| d.trim_end_matches('.').to_ascii_lowercase()));
        self
    }

    /// Whether a URL may be asked on this hop, and if not, why. It must be `http` or `https`, on a port of
    /// [`HOSTED_PORTS`] (a local gateway's loopback on any port), and name no refused domain or a subdomain of one. An
    /// address passes only as four decimal numbers ([`dotted_v4`], as in `http://2.28.44.4/`), which no resolver is
    /// asked and the guard judges like a resolved address; any other notation is refused (an IPv6 literal, a host the
    /// URL standard reads as a number: `2130706433`, `0x7f.1`, `127.1`, an octal part).
    ///
    /// # Errors
    ///
    /// [`NetFailure::Blocked`], with why.
    pub fn hop(&self, url: &str) -> Result<(), NetFailed> {
        let blocked = |why: String| Err(NetFailed::new(NetFailure::Blocked, why));
        let a = Authority::of(url);
        let Some(scheme) = a.scheme else {
            return blocked(format!("{url}: not an http or https URL"));
        };
        let scheme = scheme.to_ascii_lowercase();
        let default = match scheme.as_str() {
            "http" => 80,
            "https" => 443,
            _ => return blocked(format!("{url}: only http and https are fetched")),
        };
        let (host, port) = if a.host_port.starts_with('[') {
            return blocked(format!("{url}: an address literal is not fetched"));
        } else {
            match split_port(a.host_port) {
                (h, Some(p)) => match p.parse::<u16>() {
                    Ok(p) => (h, p),
                    Err(_) if p.is_empty() => (h, default),
                    Err(_) => return blocked(format!("{url}: not a port")),
                },
                (h, None) => (h, default),
            }
        };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return blocked(format!("{url}: no host"));
        }
        // a dotted IPv4 address passes; any other notation is refused
        let address = dotted_v4(&host);
        if address.is_none() && is_literal(&host) {
            return blocked(format!(
                "{url}: an address is fetched only as four decimal numbers (an IPv4 address)"
            ));
        }
        if self.is_refused(&host) {
            return blocked(format!("{host}: ngfxe's own hosts are not fetched"));
        }
        // a local gateway's loopback (never on when hosted): its test servers, on any port
        let local = self.guard.loopback && address.is_some_and(|a| a.is_loopback());
        if !local && !self.ports.contains(&port) {
            return blocked(format!(
                "{url}: port {port} is not fetched (only {})",
                self.ports_words()
            ));
        }
        Ok(())
    }

    /// Whether `host` (lower case, no trailing dot) is a refused domain or under one.
    #[must_use]
    pub fn is_refused(&self, host: &str) -> bool {
        self.refused
            .iter()
            .any(|d| host == d || host.strip_suffix(d.as_str()).is_some_and(|h| h.ends_with('.')))
    }

    fn ports_words(&self) -> String {
        self.ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", ")
    }
}

/// A host and its port's text as the hop reads them: split at the last colon (the hop refuses a bracketed literal
/// before it splits).
fn split_port(host_port: &str) -> (&str, Option<&str>) {
    match host_port.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (host_port, None),
    }
}

/// The IPv4 address a URL names as its host ([`dotted_v4`]), read as [`Hosted::hop`] reads it (split at the last
/// colon, a trailing dot dropped); else `None`. It judges nothing else: a URL the hop refuses for its scheme or port
/// still names its address, since the gateway counts every address asked among a client's far addresses, refused or
/// not.
#[must_use]
pub fn literal(url: &str) -> Option<Ipv4Addr> {
    let (host, _) = split_port(Authority::of(url).host_port);
    dotted_v4(host.trim_end_matches('.'))
}

/// A URL's host and port, for a log line: no user information, path or query.
#[must_use]
pub fn host_of(url: &str) -> &str {
    Authority::of(url).host_port
}

/// The IPv4 address a host (lower case, no brackets) names when written as four decimal numbers of 0 to 255 with no
/// leading zeros (`2.28.44.4`, as the standard library reads it); else `None`, also for the numeric notations
/// [`Hosted::hop`] refuses (`2130706433`, `0x7f.1`, `127.1`, `010.0.0.1`).
#[must_use]
pub fn dotted_v4(host: &str) -> Option<Ipv4Addr> {
    host.parse::<Ipv4Addr>().ok()
}

/// Whether a host (lower case) is an address literal: an IPv4 or IPv6 address, or a name the URL standard reads as an
/// IPv4 number because its last label is a number (`2130706433`, `0x7f.1`, `127.1`; the system's resolver may take
/// these too, `inet_aton`).
#[must_use]
pub fn is_literal(host: &str) -> bool {
    let h = host.trim_start_matches('[').trim_end_matches(']');
    if h.parse::<IpAddr>().is_ok() || h.contains(':') {
        return true;
    }
    let last = h.rsplit('.').next().unwrap_or(h);
    !last.is_empty()
        && (last.bytes().all(|c| c.is_ascii_digit())
            || last
                .strip_prefix("0x")
                .is_some_and(|x| x.bytes().all(|c| c.is_ascii_hexdigit())))
}

/// A header a hosted fetch may send (beyond the plan's own rule): never a hop-by-hop header (RFC 9110 §7.6.1), a
/// proxy's (`Proxy-*`, `Forwarded`, `Via`, `X-Forwarded-*`, `X-Real-IP`, `True-Client-IP`) or a CDN's (`CF-*`,
/// `CDN-Loop`).
#[must_use]
pub fn hosted_sendable(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    !(matches!(
        n.as_str(),
        "connection"
            | "keep-alive"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "forwarded"
            | "via"
            | "x-real-ip"
            | "true-client-ip"
            | "cdn-loop"
    ) || n.starts_with("proxy-")
        || n.starts_with("x-forwarded-")
        || n.starts_with("cf-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(a, b, c, d))
    }

    fn v6(s: &str) -> IpAddr {
        IpAddr::V6(s.parse().unwrap())
    }

    #[test]
    fn the_guard_refuses_what_is_not_the_public_internet() {
        let g = Guard::default();
        for (ip, port) in [
            (v4(127, 0, 0, 1), 80),
            (v4(10, 1, 2, 3), 80),
            (v4(172, 16, 0, 1), 443),
            (v4(192, 168, 1, 1), 80),
            (v4(169, 254, 169, 254), 80),
            (v4(100, 64, 0, 1), 80),
            (v4(0, 0, 0, 0), 80),
            (v4(192, 0, 0, 8), 80),
            (v4(192, 0, 2, 1), 80),
            (v4(198, 51, 100, 1), 80),
            (v4(203, 0, 113, 1), 80),
            (v4(192, 88, 99, 1), 80),
            (v4(224, 0, 0, 1), 80),
            (v4(255, 255, 255, 255), 80),
            (v4(198, 18, 0, 1), 80),
            (IpAddr::V6(Ipv6Addr::LOCALHOST), 80),
            (IpAddr::V6(Ipv6Addr::UNSPECIFIED), 80),
            (v6("fe80::1"), 80),
            (v6("fd00::1"), 80),
            (v6("fec0::1"), 80),
            (v6("ff02::1"), 80),
            (IpAddr::V6(Ipv4Addr::new(192, 168, 0, 1).to_ipv6_mapped()), 80),
            (IpAddr::V6(Ipv4Addr::new(127, 0, 0, 1).to_ipv6_mapped()), 80),
            (v6("64:ff9b::a00:1"), 80),
            (v6("64:ff9b::a9fe:a9fe"), 80),
            (v6("64:ff9b:1::1"), 80),
            (v6("::10.0.0.1"), 80),
            (v6("100::1"), 80),
            (v6("100:0:0:1::1"), 80),
            (v6("2001::1"), 80),
            (v6("2001:2::1"), 80),
            (v6("2001:db8::1"), 80),
            (v6("2002:c0a8:101::1"), 80),
            (v6("3fff::1"), 80),
            (v6("5f00::1"), 80),
            // outside 2000::/3: unassigned or reserved (the SIIT form of 127.0.0.1 among them)
            (v6("4000::1"), 80),
            (v6("8000::1"), 443),
            (v6("e000::1"), 443),
            (v6("::ffff:0:7f00:1"), 80),
            (v4(93, 184, 215, 14), 25),
            (v4(93, 184, 215, 14), 22),
        ] {
            assert!(g.allows(ip, port).is_err(), "{ip}:{port} allowed");
        }
        for (ip, port) in [
            (v4(93, 184, 215, 14), 80),
            (v4(93, 184, 215, 14), 443),
            (v4(93, 184, 215, 14), 8080),
            (v4(192, 31, 196, 1), 80),
            (v4(192, 175, 48, 1), 80),
            (v6("64:ff9b::5db8:d70e"), 80),
            (v6("2a01:4f8::1"), 443),
        ] {
            assert_eq!(g.allows(ip, port), Ok(()), "{ip}:{port} refused");
        }
        let own = Guard {
            own: vec![v4(93, 184, 215, 14)],
            loopback: false,
        };
        assert!(own.allows(v4(93, 184, 215, 14), 443).is_err());
        assert!(
            own.allows(IpAddr::V6(Ipv4Addr::new(93, 184, 215, 14).to_ipv6_mapped()), 443)
                .is_err(),
            "the mapped form of the server's own address"
        );
        let local = Guard {
            own: Vec::new(),
            loopback: true,
        };
        assert_eq!(local.allows(v4(127, 0, 0, 1), 8080), Ok(()));
        assert!(local.allows(v4(10, 0, 0, 1), 8080).is_err(), "loopback alone");
    }

    /// The hosted guard refuses every /24 the relay refuses (`ngfxe_emu_proto::relay::refusal`), and beyond them only
    /// 6to4's relays.
    #[test]
    fn the_hosted_guard_refuses_the_relays_addresses_and_6to4() {
        use ngfxe_emu_proto::relay::{Proto, refusal};
        for a in 0..=255u8 {
            for b in 0..=255u8 {
                for c in 0..=255u8 {
                    let relay = refusal([a, b, c, 1], 80, Proto::Tcp).is_some();
                    let hosted = v4_refused([a, b, c, 1]).is_err();
                    let six_to_four = (a, b, c) == (192, 88, 99);
                    assert_eq!(hosted, relay || six_to_four, "{a}.{b}.{c}.0/24");
                }
            }
        }
    }

    /// A lookup that counts its questions and answers a fixed table.
    #[derive(Debug, Default)]
    struct Counting(std::sync::atomic::AtomicUsize);

    impl Lookup for Counting {
        fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if host.starts_with("no.") {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no"));
            }
            Ok(vec![v4(93, 184, 215, 14)])
        }
    }

    /// The cache asks a name once while its answer is fresh, a failure too; it keeps its bound.
    #[test]
    fn the_cache_asks_a_name_once_while_its_answer_is_fresh() {
        let inner = Arc::new(Counting::default());
        let c = Cached::new(Arc::clone(&inner) as Arc<dyn Lookup>);
        let asked = || inner.0.load(std::sync::atomic::Ordering::SeqCst);
        assert!(c.kept("wap.example").is_none(), "nothing at hand before it is asked");
        for _ in 0..10 {
            assert_eq!(c.lookup("wap.example").unwrap(), [v4(93, 184, 215, 14)]);
            assert!(c.lookup("no.example").is_err());
        }
        assert_eq!(asked(), 2, "one question a name");
        // at hand without asking, the failure too
        assert_eq!(c.kept("wap.example").unwrap().unwrap(), [v4(93, 184, 215, 14)]);
        assert!(c.kept("no.example").unwrap().is_err());
        assert_eq!(asked(), 2);
        for n in 0..(CACHED_MAX + 10) {
            let _ = c.lookup(&format!("n{n}.example"));
        }
        assert!(c.kept.lock().unwrap().len() <= CACHED_MAX);
    }

    #[test]
    fn literals_are_told_apart_from_names() {
        for h in [
            "127.0.0.1",
            "2130706433",
            "0x7f000001",
            "0x7f.1",
            "127.1",
            "::1",
            "[::1]",
            "10.0.0.1.",
            "a.b.0x1",
            "x.123",
        ] {
            assert!(is_literal(h.trim_end_matches('.')), "{h}");
        }
        for h in ["wap.example", "1a.example", "x0x1.example", "123.example", "localhost"] {
            assert!(!is_literal(h), "{h}");
        }
    }

    #[test]
    fn every_hop_meets_the_rules() {
        let h = Hosted::new(Guard::default()).refusing(&["ngfxe.com"]);
        assert_eq!(h.hop("http://wap.example/"), Ok(()));
        assert_eq!(h.hop("https://wap.example:443/a?b"), Ok(()));
        assert_eq!(h.hop("HTTP://wap.example:8080"), Ok(()));
        assert_eq!(h.hop("http://user@wap.example:80/"), Ok(()));
        // a dotted IPv4 address passes: the guard judges it where it connects
        assert_eq!(h.hop("http://2.28.44.4/"), Ok(()));
        assert_eq!(h.hop("http://2.28.44.4:8080/a"), Ok(()));
        assert_eq!(
            h.hop("http://127.0.0.1/"),
            Ok(()),
            "the guard's to refuse, at the connection"
        );
        for url in [
            "ftp://wap.example/",
            "wap.example/",
            "http://wap.example:22/",
            "http://wap.example:8443/",
            "http://wap.example:x/",
            "http://2.28.44.4:22/",
            "http://127.0.0.1:18080/",
            "http://[::1]:80/",
            "http://[2a00:1450::1]/",
            "http://2130706433/",
            "http://0x7f.1/",
            "http://127.1/",
            "http://010.0.0.1/",
            "http://2.28.044.4/",
            "http://ngfxe.com/",
            "https://GW.ngfxe.com./api",
            "http://a.b.ngfxe.com:8080/",
            "http:///path",
        ] {
            assert!(
                matches!(
                    h.hop(url),
                    Err(NetFailed {
                        why: NetFailure::Blocked,
                        ..
                    })
                ),
                "{url}"
            );
        }
        assert_eq!(
            h.hop("http://notngfxe.com/"),
            Ok(()),
            "a name ending so is not a subdomain"
        );
        // a local gateway's loopback passes on any port; a public address still needs a policy port
        let local = Hosted::new(Guard {
            own: Vec::new(),
            loopback: true,
        });
        assert_eq!(local.hop("http://127.0.0.1:18080/page"), Ok(()));
        assert!(matches!(
            local.hop("http://2.28.44.4:18080/"),
            Err(NetFailed {
                why: NetFailure::Blocked,
                ..
            })
        ));
        assert!(matches!(
            local.hop("http://localhost:18080/"),
            Err(NetFailed {
                why: NetFailure::Blocked,
                ..
            })
        ));
    }

    /// `literal` names the address of every URL the hop passes to the guard as one, read as the hop reads the host
    /// (user information, a trailing dot, an empty port), and none the hop refuses as a literal. A URL the hop refuses
    /// for its scheme or port still names its address (the gateway counts it as asked).
    #[test]
    fn a_literal_is_the_address_the_hop_lets_through() {
        let h = Hosted::new(Guard::default()).refusing(&["ngfxe.com"]);
        let a = Some(Ipv4Addr::new(2, 28, 44, 4));
        for url in [
            "http://2.28.44.4/",
            "http://2.28.44.4.:8080/a",
            "https://user@2.28.44.4:443/x?y",
            "http://a@b@2.28.44.4/",
            "http://2.28.44.4:/",
            "HTTP://2.28.44.4#f",
        ] {
            assert_eq!(h.hop(url), Ok(()), "{url}");
            assert_eq!(literal(url), a, "{url}");
        }
        for url in [
            "http://[2.28.44.4]/",
            "http://[::1]:80/",
            "http://2130706433/",
            "http://127.1/",
            "http://2.28.044.4/",
        ] {
            assert!(
                matches!(
                    h.hop(url),
                    Err(NetFailed {
                        why: NetFailure::Blocked,
                        ..
                    })
                ),
                "{url}"
            );
            assert_eq!(literal(url), None, "{url}");
        }
        // a name, the address in the user information or the path: no literal
        for url in ["http://2.28.44.4@wap.example/", "http://wap.example/2.28.44.4"] {
            assert_eq!(h.hop(url), Ok(()), "{url}");
            assert_eq!(literal(url), None, "{url}");
        }
        for url in [
            "ftp://2.28.44.4/",
            "2.28.44.4/",
            "http://2.28.44.4:22/",
            "http://2.28.44.4:x/",
        ] {
            assert!(
                matches!(
                    h.hop(url),
                    Err(NetFailed {
                        why: NetFailure::Blocked,
                        ..
                    })
                ),
                "{url}"
            );
            assert_eq!(literal(url), a, "{url}");
        }
    }

    #[test]
    fn a_log_names_the_authoritys_host_and_port() {
        assert_eq!(
            host_of("http://User:pw@WAP.Example:8080/secret?q=token#f"),
            "WAP.Example:8080"
        );
        assert_eq!(host_of("http://[::1]:80/"), "[::1]:80");
        assert_eq!(host_of("wap.example/a"), "wap.example");
        assert_eq!(host_of("http:///path"), "");
    }

    #[test]
    fn an_address_is_read_only_as_a_person_writes_it() {
        assert_eq!(dotted_v4("2.28.44.4"), Some(Ipv4Addr::new(2, 28, 44, 4)));
        assert_eq!(dotted_v4("255.255.255.255"), Some(Ipv4Addr::BROADCAST));
        for h in [
            "2130706433",
            "0x7f000001",
            "0x7f.1",
            "127.1",
            "010.0.0.1",
            "1.2.3.04",
            "1.2.3.256",
            "1.2.3.4.5",
            "::1",
            "wap.example",
            "",
        ] {
            assert_eq!(dotted_v4(h), None, "{h}");
        }
    }

    #[test]
    fn proxies_and_hop_by_hop_headers_are_never_sent() {
        for n in [
            "Connection",
            "Keep-Alive",
            "TE",
            "Upgrade",
            "Transfer-Encoding",
            "Proxy-Authorization",
            "Forwarded",
            "Via",
            "X-Forwarded-For",
            "X-Real-IP",
            "CF-Connecting-IP",
            "cf-ray",
            "True-Client-IP",
        ] {
            assert!(!hosted_sendable(n), "{n}");
        }
        for n in [
            "User-Agent",
            "Accept",
            "Cookie",
            "Content-Type",
            "X-Wap-Profile",
            "Accept-Charset",
        ] {
            assert!(hosted_sendable(n), "{n}");
        }
    }
}
