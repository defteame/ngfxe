// SPDX-License-Identifier: MPL-2.0

//! **The relay's rules** (`--net relay=on`): what a phone's own connection may reach and how much a link carries. The
//! machine's gateway (`ngfxe-ipnet`'s `relay`) applies them before it asks the host, and the host (`ngfxe-host-fetch`
//! natively, `ngfxe-gateway` for a web page) applies them again before it opens anything. Time limits stay with each
//! side's clock: guest milliseconds in `ngfxe-emu-core`'s `relay`, host seconds in `ngfxe-emu-proto`'s.

/// Links (TCP connections and UDP flows) open at once, at most \[S\].
pub const LINKS_MAX: usize = 4;
/// Octets a link carries each way, at most \[S\]; past them it is closed.
pub const OCTETS_MAX: u64 = 1024 * 1024;
/// One ask's or answer's octets at most \[S\]; a TCP read or write is cut into such pieces.
pub const CHUNK_MAX: usize = 16 * 1024;

/// The transport.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Proto {
    /// TCP.
    Tcp,
    /// UDP.
    Udp,
}

impl Proto {
    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Proto::Tcp => "TCP",
            Proto::Udp => "UDP",
        }
    }
}

/// Why an address or a port is not relayed, or `None` when it is. The public internet only: not this network nor any
/// private one (RFC 1918, RFC 6598's shared space), not the host (loopback) nor its link (RFC 3927), not "this network"
/// (0/8), not a documentation, benchmarking or reserved range (RFC 5737, RFC 2544, RFC 1112's class E), not multicast
/// or broadcast; and not TCP's mail port, 25 \[S\], nor port 0.
///
/// The hosted guard (`ngfxe-host-fetch`'s) refuses these addresses and 6to4's relays besides
/// (`the_hosted_guard_refuses_the_relays_addresses_and_6to4`).
#[must_use]
pub fn refusal(addr: [u8; 4], port: u16, proto: Proto) -> Option<&'static str> {
    let [a, b, c, _] = addr;
    let why = match (a, b, c) {
        (0, _, _) => "\"this network\" (0.0.0.0/8)",
        (10, _, _) => "a private address (10.0.0.0/8, the operator's own among them)",
        (100, 64..=127, _) => "the shared address space (100.64.0.0/10)",
        (127, _, _) => "this computer (127.0.0.0/8)",
        (169, 254, _) => "a link-local address (169.254.0.0/16)",
        (172, 16..=31, _) => "a private address (172.16.0.0/12)",
        (192, 0, 0) => "the protocol assignments (192.0.0.0/24)",
        (192, 0, 2) | (198, 51, 100) | (203, 0, 113) => "a documentation address (RFC 5737)",
        (192, 168, _) => "a private address (192.168.0.0/16)",
        (198, 18..=19, _) => "the benchmarking range (198.18.0.0/15)",
        (224..=239, _, _) => "a multicast address (224.0.0.0/4)",
        (240..=255, _, _) => "a reserved or broadcast address (240.0.0.0/4)",
        _ if port == 0 => "port 0",
        _ if port == 25 && proto == Proto::Tcp => "the mail port (25): no mail is sent through the relay",
        _ => return None,
    };
    Some(why)
}

/// Why a link ended or never opened, from the host or the gateway. The protocol writes it by variant index, so a
/// variant is only ever appended.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum Failure {
    /// The far end refused the connection, or no route reached it.
    Refused = 1,
    /// No answer in time.
    Timeout = 2,
    /// Not relayed ([`refusal`]).
    Blocked = 3,
    /// Past a limit (the octets each way, the life).
    Limit = 4,
    /// The host cannot relay (a frontend without a relay).
    Off = 5,
    /// The host has no such link (after a load, or closed on its side).
    Gone = 6,
    /// Anything else.
    Other = 7,
}

impl Failure {
    /// Its words, for the machine's trace and a host's.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Failure::Refused => "refused",
            Failure::Timeout => "timed out",
            Failure::Blocked => "not relayed",
            Failure::Limit => "past a limit",
            Failure::Off => "no relay",
            Failure::Gone => "gone",
            Failure::Other => "failed",
        }
    }
}

impl core::fmt::Display for Failure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_internet_only() {
        for (a, p) in [
            ([10, 64, 0, 1], 80),
            ([127, 0, 0, 1], 80),
            ([192, 168, 1, 1], 80),
            ([172, 20, 0, 1], 80),
            ([169, 254, 9, 9], 80),
            ([100, 100, 0, 1], 80),
            ([192, 0, 2, 10], 7000),
            ([224, 0, 0, 1], 9),
            ([255, 255, 255, 255], 9),
            ([0, 1, 2, 3], 9),
            ([93, 184, 215, 14], 25),
            ([93, 184, 215, 14], 0),
        ] {
            assert!(refusal(a, p, Proto::Tcp).is_some(), "{a:?}:{p}");
        }
        assert_eq!(refusal([93, 184, 215, 14], 80, Proto::Tcp), None);
        assert_eq!(refusal([93, 184, 215, 14], 25, Proto::Udp), None, "UDP 25 is not mail");
        assert_eq!(refusal([172, 32, 0, 1], 443, Proto::Tcp), None, "past 172.16/12");
        assert_eq!(refusal([100, 128, 0, 1], 443, Proto::Tcp), None, "past 100.64/10");
    }

    /// Each failure's words in a trace or a host's line.
    #[test]
    fn failures_say_themselves() {
        let words = [
            (Failure::Refused, "refused"),
            (Failure::Timeout, "timed out"),
            (Failure::Blocked, "not relayed"),
            (Failure::Limit, "past a limit"),
            (Failure::Off, "no relay"),
            (Failure::Gone, "gone"),
            (Failure::Other, "failed"),
        ];
        for (f, w) in words {
            assert_eq!(f.name(), w);
        }
    }
}
