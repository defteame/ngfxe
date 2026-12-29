// SPDX-License-Identifier: MPL-2.0

//! Links: wiring between two pins. Inside a node, a link joins the SoC and a companion (the board nets the self-tests
//! close); a board link joins two nodes (an XBUS UART with its flow and wake lines, an XABUS PCM link, a delayed reset
//! net).

use crate::digest::{DigestRecord, DigestWriter, Key, digest_fields, digest_keys, digest_record};
use crate::fact::{Ev, Fact, FactValue};
use crate::node::Node;

/// The job a board net does, when a model must know it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetRole {
    /// A plain signal.
    Signal,
    /// The MBUS transmit line.
    MbusTx,
    /// The MBUS receive line.
    MbusRx,
}

/// What a link carries. A kind comes with the first board that wires it.
#[derive(Clone, Copy, Debug)]
pub enum LinkKind {
    /// A board net: one copper connection.
    Net(NetRole),
    /// A general-purpose I/O line.
    GenIo,
    /// The inter-processor UART of a two-node board.
    Xbus {
        /// The fastest rate either end's software sets, in bits per second.
        baud: Fact<u32>,
        /// How long the node at `a` says nothing after each of its resets, its boot ROM at work, in ms: the far end
        /// tells a restart of `a` by it. `None`: its first instruction comes at once. In the machine digest only where
        /// it is set.
        start_ms: Option<Fact<u16>>,
    },
    /// The inter-processor PCM link of a two-node board.
    Xabus,
    /// A request-to-send line of the inter-processor UART: from `a`, whose receiver it speaks for, to `b`'s
    /// clear-to-send.
    Rts,
    /// A line by which the node at `a` wakes the one at `b`.
    Wake,
    /// A net whose far end sees the near end's edges late (the APE's delayed reset).
    NetDelay {
        /// The delay, in ns.
        ns: Fact<u64>,
    },
}

/// One end of a link. Node links use node-relative ends, so one wiring array serves every board whose node has the
/// same shape; board links name the node.
#[derive(Clone, Copy, Debug)]
pub enum Endpoint {
    /// A pin of the node's SoC, by its function name.
    Soc(&'static str),
    /// A pin of the node's companion at this index of [`Node::companions`](crate::node::Node::companions) (0: the
    /// PMIC), by its function name.
    Companion(u8, &'static str),
    /// A pin of a node of the board (board links).
    Node(&'static Node, &'static str),
}

impl FactValue for Endpoint {}

impl Endpoint {
    /// The pin's name.
    pub const fn pin(&self) -> &'static str {
        match *self {
            Endpoint::Soc(p) | Endpoint::Companion(_, p) | Endpoint::Node(_, p) => p,
        }
    }
}

/// A link.
#[derive(Clone, Copy, Debug)]
pub struct Link {
    /// What it carries.
    pub kind: LinkKind,
    /// One end.
    pub a: Endpoint,
    /// The other end.
    pub b: Endpoint,
    /// How the wiring is known.
    pub ev: Ev,
}

// The machine digest's entries (`crate::digest`).

digest_keys!(NetRole {
    Signal => "signal",
    MbusTx => "mbus-tx",
    MbusRx => "mbus-rx",
});

impl DigestRecord for LinkKind {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            LinkKind::Net(role) => {
                w.variant("net");
                role.entries(w);
            }
            LinkKind::GenIo => w.variant("genio"),
            LinkKind::Xbus { baud, start_ms } => {
                w.variant("xbus");
                w.field("baud", baud);
                w.field("start_ms", start_ms);
            }
            LinkKind::Xabus => w.variant("xabus"),
            LinkKind::Rts => w.variant("rts"),
            LinkKind::Wake => w.variant("wake"),
            LinkKind::NetDelay { ns } => {
                w.variant("net-delay");
                w.field("ns", ns);
            }
        }
    }
}

/// The pin, and on a board link the node's id.
impl DigestRecord for Endpoint {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            Endpoint::Soc(pin) => {
                w.variant("soc");
                w.field("pin", pin);
            }
            Endpoint::Companion(index, pin) => {
                w.variant("companion");
                w.field("index", index);
                w.field("pin", pin);
            }
            Endpoint::Node(node, pin) => {
                w.variant("node");
                w.text(Key::Name("node"), node.id);
                w.field("pin", pin);
            }
        }
    }
}

digest_fields!(Link { kind => "kind", a => "a", b => "b" } skip { ev });

digest_record!(LinkKind, Endpoint);
