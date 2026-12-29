// SPDX-License-Identifier: MPL-2.0

//! What crosses a link between two nodes of a machine: a node's [`PortId`] and the [`LinkItem`]s it sends and is
//! delivered (`docs/architecture/machine.md#nodes-agents-and-links`). The links themselves, a kind by mechanism with
//! its declared latency, are `ngfxe-links`'.
//!
//! **No time on an item** (the node contract's C1): the machine stamps what a node sends with the node's time when it
//! takes the sends ([`Node::take_sends`]), and a node returns from its run at a send, so that time is the send's. The
//! link adds its latency, and the machine delivers each item once, when the receiver's time reaches its due time
//! ([`Node::deliver`]). A send can therefore never land in the receiver's past: the machine lets no node run past
//! another node's earliest possible send plus the least latency of the links from that node.
//!
//! [`Links`] is the board's links as the machine runs them: it takes each send with its time, holds the items in flight
//! (their state, saved in the links' sections), and names when the next item reaches each node and the least latency
//! from one node to another, which bounds how far the machine lets a node run ahead of the others.
//!
//! [`Node::take_sends`]: crate::Node::take_sends
//! [`Node::deliver`]: crate::Node::deliver

use crate::node::NodeId;
use crate::section::SectionDecl;
use crate::time::Time;
use crate::visit::Visitor;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A node's link port: its index in the node's own list of ports, which the board's wiring names. A UART's data and
/// its flow-control line are two ports.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct PortId(pub u8);

/// One item on a link.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum LinkItem {
    /// A serial character, as the sending UART framed it.
    Char {
        /// Its data bits, the first sent in bit 0.
        data: u16,
        /// How long it lasts on the line, start bit to the end of its stop bits, in master ticks at the sender's rate
        /// and frame. The link's latency for it, and what the rate check compares.
        ticks: u32,
        /// [`LinkItem::FRAMING`], [`LinkItem::BREAK`]: as sent, a break; as delivered, also the rate check's verdict.
        flags: u8,
    },
    /// A receiving UART's character time at its own rate and frame, in master ticks: sent whenever its rate or frame
    /// changes (0: the receiver is off). The link checks each character against it; it is delivered to no one.
    CharTime(u32),
    /// A wire's new level (a wake line, a request-to-send reaching the far end's clear-to-send, a reset).
    Level(bool),
    /// One word of a synchronous serial frame (a PCM slot).
    Word(u32),
}

impl LinkItem {
    /// [`LinkItem::Char`]'s flag on delivery: the receiver's character time differs from the sender's by more than its
    /// tolerance, so it samples the wrong bits and sees a framing error.
    pub const FRAMING: u8 = 1;
    /// [`LinkItem::Char`]'s flag: the line was held at its break level for the whole character.
    pub const BREAK: u8 = 2;

    /// A character with no flags.
    #[must_use]
    pub const fn char(data: u16, ticks: u32) -> Self {
        LinkItem::Char { data, ticks, flags: 0 }
    }
}

/// Why a link refused an item: the item cannot cross within the link's declared least latency (a character faster than
/// the rate the latency was declared from), so the receiver may already have run past its due time. The run stops.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct LinkFault {
    /// What happened, naming the link and both times.
    pub why: String,
}

impl fmt::Display for LinkFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl core::error::Error for LinkFault {}

/// The board's links as the machine runs them (`ngfxe-links` builds them from the board): what is in flight between
/// the nodes is theirs, saved in their sections, as the machine keeps no simulation state.
///
/// Every latency is declared and more than zero, so a send at a node's time is due at another node strictly later, and
/// the least latency from a node bounds how far the others may run ahead of it.
pub trait Links {
    /// How many links there are. The `machine` section counts those whose section no snapshot may lack.
    fn count(&self) -> usize;

    /// The least latency of any link from node `from` to node `to`, as declared; [`Time::NEVER`] when none joins them.
    /// A board fact: it does not change while the machine runs.
    fn lookahead(&self, from: NodeId, to: NodeId) -> Time;

    /// Node `from` sent `item` at its port `port` at time `at` (its time when the machine took the send). An item a
    /// link only reads (a receiver's [`LinkItem::CharTime`]) goes nowhere; a port no link joins drops what it sends.
    ///
    /// # Errors
    ///
    /// The item would arrive sooner than the link's declared least latency ([`LinkFault`]).
    fn send(&mut self, from: NodeId, port: PortId, at: Time, item: LinkItem) -> Result<(), LinkFault>;

    /// When the next item in flight reaches node `to`; [`Time::NEVER`] when none is in flight to it.
    fn next_due(&self, to: NodeId) -> Time;

    /// Moves the items due at node `to` at `now` or before into `out`, each with the port it arrives at, by due time
    /// and then in the order they were sent. The machine calls it with `now` the node's time, which never passes a due
    /// time it has not taken.
    fn take_due(&mut self, to: NodeId, now: Time, out: &mut Vec<(PortId, LinkItem)>);

    /// Their snapshot sections (`link.<id>`: what is in flight and each end's state the link keeps), in load order.
    fn sections(&self) -> &[SectionDecl];

    /// Visits section `index` of [`Links::sections`].
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor);

    /// Called once every section is loaded: re-derive what is not state.
    fn loaded(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::{LinkItem, PortId};
    use core::mem::size_of;

    /// An item is small and copied, so a link's queue of items in flight is a plain ring of values.
    #[test]
    fn an_item_is_a_small_value() {
        assert!(size_of::<LinkItem>() <= 12, "{}", size_of::<LinkItem>());
        let c = LinkItem::char(0x41, 23_400);
        assert_eq!(
            c,
            LinkItem::Char {
                data: 0x41,
                ticks: 23_400,
                flags: 0
            }
        );
        assert_ne!(
            c,
            LinkItem::Char {
                data: 0x41,
                ticks: 23_400,
                flags: LinkItem::FRAMING
            }
        );
        assert!(PortId(0) < PortId(1));
    }
}
