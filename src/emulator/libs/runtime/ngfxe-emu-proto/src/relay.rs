// SPDX-License-Identifier: MPL-2.0

//! The relay's rules for a host: what a frontend's relay refuses, how far it carries a link, and the limits in the
//! host's clock. The refusals are the gateway's (`ngfxe-net-vocab`, which the machine takes through
//! `ngfxe_emu_core::relay`), so a host refuses again what the gateway would. Each ask and answer prints as one line in
//! a host's trace (`ngfxe run`'s stderr), a failure by its [`Failure`] name, never with the octets.

use core::fmt;

pub use ngfxe_net_vocab::relay::{CHUNK_MAX, Failure, LINKS_MAX, OCTETS_MAX, Proto, refusal};

use crate::payload::{RelayAnswer, RelayAsk};

/// A link idle this long, in seconds of the host's clock, is closed \[S\].
pub const IDLE_S: u64 = 60;
/// A link's longest life, in seconds of the host's clock \[S\].
pub const LIFE_S: u64 = 10 * 60;
/// The longest a TCP connection may take to open, in seconds \[S\] (the gateway waits 30 s of guest time).
pub const CONNECT_S: u64 = 8;

/// An address and its port, printed `a.b.c.d:port`.
struct Dotted<'a>(&'a [u8; 4], u16);

impl fmt::Display for Dotted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = core::net::SocketAddrV4::new(core::net::Ipv4Addr::from(*self.0), self.1);
        write!(f, "{at}")
    }
}

/// An ask as one line of a host's trace, without its octets.
impl fmt::Display for RelayAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RelayAsk::Open { id, addr, port } => write!(f, "link {id}: open TCP to {}", Dotted(addr, *port)),
            RelayAsk::Send { id, data } => write!(f, "link {id}: {} octets out", data.len()),
            RelayAsk::Close { id } => write!(f, "link {id}: close"),
            RelayAsk::Datagram { id, addr, port, data } => write!(
                f,
                "flow {id}: a datagram of {} octets to {}",
                data.len(),
                Dotted(addr, *port)
            ),
        }
    }
}

/// An answer as one line of a host's trace, without its octets.
impl fmt::Display for RelayAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RelayAnswer::Opened { id } => write!(f, "link {id}: open"),
            RelayAnswer::Failed { id, why, detail } => write!(f, "link {id}: {why}: {detail}"),
            RelayAnswer::Data { id, data } => write!(f, "link {id}: {} octets in", data.len()),
            RelayAnswer::Closed { id } => write!(f, "link {id}: closed by the far end"),
            RelayAnswer::Datagram { id, data } => write!(f, "flow {id}: a datagram of {} octets in", data.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::{String, ToString};
    use alloc::vec;

    use super::*;
    use crate::payload::RelayFailure;

    /// Each ask, answer and failure as a host's trace prints it: the octets counted, never shown.
    #[test]
    fn asks_and_answers_say_themselves() {
        let asks = [
            (
                RelayAsk::Open {
                    id: 1,
                    addr: [93, 184, 216, 34],
                    port: 80,
                },
                "link 1: open TCP to 93.184.216.34:80",
            ),
            (
                RelayAsk::Send {
                    id: 1,
                    data: vec![1, 2, 3],
                },
                "link 1: 3 octets out",
            ),
            (RelayAsk::Close { id: 2 }, "link 2: close"),
            (
                RelayAsk::Datagram {
                    id: 3,
                    addr: [1, 2, 3, 4],
                    port: 9000,
                    data: vec![1, 2],
                },
                "flow 3: a datagram of 2 octets to 1.2.3.4:9000",
            ),
        ];
        for (a, words) in asks {
            assert_eq!(a.to_string(), words);
        }
        let answers = [
            (RelayAnswer::Opened { id: 1 }, "link 1: open"),
            (
                RelayAnswer::Failed {
                    id: 4,
                    why: RelayFailure::Blocked,
                    detail: String::from("no"),
                },
                "link 4: not relayed: no",
            ),
            (
                RelayAnswer::Data {
                    id: 1,
                    data: vec![0; 5],
                },
                "link 1: 5 octets in",
            ),
            (RelayAnswer::Closed { id: 1 }, "link 1: closed by the far end"),
            (
                RelayAnswer::Datagram {
                    id: 3,
                    data: vec![0; 7],
                },
                "flow 3: a datagram of 7 octets in",
            ),
        ];
        for (a, words) in answers {
            assert_eq!(a.to_string(), words);
        }
        let failures = [
            (RelayFailure::Refused, "refused"),
            (RelayFailure::Timeout, "timed out"),
            (RelayFailure::Blocked, "not relayed"),
            (RelayFailure::Limit, "past a limit"),
            (RelayFailure::Off, "no relay"),
            (RelayFailure::Gone, "gone"),
            (RelayFailure::Other, "failed"),
        ];
        for (why, words) in failures {
            assert_eq!(why.to_string(), words);
        }
    }
}
