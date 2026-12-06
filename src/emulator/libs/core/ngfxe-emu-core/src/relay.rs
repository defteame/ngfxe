// SPDX-License-Identifier: MPL-2.0

//! The relay's asks and answers, as plain data: what the operator's gateway asks the host when a phone's own
//! connections leave the operator's network (a Java suite's `socket://` and `datagram://`, which open TCP and UDP to
//! the far address themselves), and what the host answers. The gateway (`ngfxe-ipnet`'s `relay`) makes the asks, the
//! assembly's `World` passes them to and from the host, and the session carries them in its protocol, logging each
//! answer whole so a replay needs no network.
//!
//! **Both sides keep the same rules** ([`refusal`], the limits, [`Failure`]'s texts; `ngfxe-net-vocab`'s, which a host
//! takes through `ngfxe_emu_proto::relay`): the gateway refuses an address or a port before it asks, and the host
//! refuses it again before opening anything (the relay is opt-in, `--net relay=on`). The time limits here are guest
//! time; a host's are on its own clock.

use alloc::vec::Vec;

pub use ngfxe_net_vocab::relay::{CHUNK_MAX, Failure, LINKS_MAX, OCTETS_MAX, Proto, refusal};

/// A link with nothing either way this long, guest milliseconds, is closed \[S\].
pub const IDLE_MS: u64 = 60_000;
/// A link's life, guest milliseconds, at most \[S\].
pub const LIFE_MS: u64 = 10 * 60_000;
/// How long the gateway waits for the host to open a connection, guest milliseconds, before it refuses the phone
/// itself \[S\] (the host's own connect limit is shorter: 8 s).
pub const OPEN_WAIT_MS: u64 = 30_000;

/// What the gateway asks the host.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Ask {
    /// Open link `id`: TCP to `addr`:`port`.
    Open {
        /// The link's id.
        id: u32,
        /// The far address.
        addr: [u8; 4],
        /// The far port.
        port: u16,
    },
    /// Octets the phone sent on TCP link `id`, for the far end.
    Send {
        /// The link's id.
        id: u32,
        /// The octets (at most [`CHUNK_MAX`]).
        data: Vec<u8>,
    },
    /// Link `id` is done on the phone's side (its FIN, its reset, a limit): close it.
    Close {
        /// The link's id.
        id: u32,
    },
    /// A datagram the phone sent on UDP flow `id` (the phone's port with `addr`:`port`), for the far end.
    Datagram {
        /// The flow's id.
        id: u32,
        /// The far address.
        addr: [u8; 4],
        /// The far port.
        port: u16,
        /// The datagram.
        data: Vec<u8>,
    },
}

impl Ask {
    /// The link it is for.
    #[must_use]
    pub const fn id(&self) -> u32 {
        match self {
            Ask::Open { id, .. } | Ask::Send { id, .. } | Ask::Close { id } | Ask::Datagram { id, .. } => *id,
        }
    }
}

/// What the host answers.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Answer {
    /// TCP link `id` is open.
    Opened {
        /// The link's id.
        id: u32,
    },
    /// Link `id` failed or never opened: why, and the host's one-line message.
    Failed {
        /// The link's id.
        id: u32,
        /// Why.
        why: Failure,
        /// The host's message.
        detail: Vec<u8>,
    },
    /// Octets from the far end on TCP link `id`.
    Data {
        /// The link's id.
        id: u32,
        /// The octets (at most [`CHUNK_MAX`]).
        data: Vec<u8>,
    },
    /// The far end closed TCP link `id` (its FIN): what it sent is all there is.
    Closed {
        /// The link's id.
        id: u32,
    },
    /// A datagram from the far end on UDP flow `id`.
    Datagram {
        /// The flow's id.
        id: u32,
        /// The datagram.
        data: Vec<u8>,
    },
}

impl Answer {
    /// The link it is for.
    #[must_use]
    pub const fn id(&self) -> u32 {
        match self {
            Answer::Opened { id }
            | Answer::Failed { id, .. }
            | Answer::Data { id, .. }
            | Answer::Closed { id }
            | Answer::Datagram { id, .. } => *id,
        }
    }
}
