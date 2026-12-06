// SPDX-License-Identifier: MPL-2.0

//! Converts the relay's asks and answers between the framework's types (`ngfxe_emu_core::relay`, from a node's
//! `PhoneIo`) and the protocol's ([`RelayAsk`], [`RelayAnswer`]). Both conversions are pure, so a replay converts the
//! same. Both sides share the failure type (`ngfxe-net-vocab`'s `relay::Failure`); a host's trace prints them by the
//! protocol's `Display`.

use alloc::vec::Vec;

use ngfxe_emu_core::relay::{Answer, Ask};
use ngfxe_emu_proto::payload::{RelayAnswer, RelayAsk};

/// An ask for the host.
#[must_use]
pub(crate) fn ask(a: &Ask) -> RelayAsk {
    match a {
        Ask::Open { id, addr, port } => RelayAsk::Open {
            id: *id,
            addr: *addr,
            port: *port,
        },
        Ask::Send { id, data } => RelayAsk::Send {
            id: *id,
            data: data.clone(),
        },
        Ask::Close { id } => RelayAsk::Close { id: *id },
        Ask::Datagram { id, addr, port, data } => RelayAsk::Datagram {
            id: *id,
            addr: *addr,
            port: *port,
            data: data.clone(),
        },
    }
}

/// The host's answer, as the gateway takes it.
#[must_use]
pub(crate) fn answer(a: &RelayAnswer) -> Answer {
    match a {
        RelayAnswer::Opened { id } => Answer::Opened { id: *id },
        RelayAnswer::Failed { id, why, detail } => Answer::Failed {
            id: *id,
            why: *why,
            detail: Vec::from(detail.as_bytes()),
        },
        RelayAnswer::Data { id, data } => Answer::Data {
            id: *id,
            data: data.clone(),
        },
        RelayAnswer::Closed { id } => Answer::Closed { id: *id },
        RelayAnswer::Datagram { id, data } => Answer::Datagram {
            id: *id,
            data: data.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use ngfxe_emu_core::relay::Failure;
    use ngfxe_emu_proto::payload::RelayFailure;

    use super::*;

    /// The relay's idle and life limits are one rule in two clocks, the gateway's guest milliseconds and the host's
    /// seconds (copies by the copy rule). The time to open a connection differs on purpose: the host gives up first.
    #[test]
    fn the_limits_are_one_rule_in_two_clocks() {
        use ngfxe_emu_core::relay::{IDLE_MS, LIFE_MS, OPEN_WAIT_MS};
        use ngfxe_emu_proto::relay::{CONNECT_S, IDLE_S, LIFE_S};
        assert_eq!((IDLE_S * 1000, LIFE_S * 1000), (IDLE_MS, LIFE_MS));
        const _: () = assert!(
            CONNECT_S * 1000 < OPEN_WAIT_MS,
            "the host gives up before the gateway does"
        );
    }

    #[test]
    fn both_ways_and_back() {
        let a = Ask::Datagram {
            id: 3,
            addr: [1, 2, 3, 4],
            port: 9000,
            data: alloc::vec![1, 2],
        };
        assert_eq!(
            ask(&a),
            RelayAsk::Datagram {
                id: 3,
                addr: [1, 2, 3, 4],
                port: 9000,
                data: alloc::vec![1, 2]
            }
        );
        let r = RelayAnswer::Failed {
            id: 4,
            why: RelayFailure::Blocked,
            detail: String::from("no"),
        };
        assert_eq!(
            answer(&r),
            Answer::Failed {
                id: 4,
                why: Failure::Blocked,
                detail: alloc::vec![b'n', b'o']
            }
        );
    }
}
