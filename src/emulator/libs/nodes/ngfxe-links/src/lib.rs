// SPDX-License-Identifier: MPL-2.0

//! The links between the nodes of a machine, by mechanism: a UART's characters and flow-control lines, a net's levels,
//! a PCM link's words, what an analogue line carries (`docs/architecture/machine.md#nodes-agents-and-links`). A link's
//! kind is its mechanism, and the board's name for it (Nokia's `XBUS`, `XABUS`) a field.
//!
//! [`BoardLinks`] is a board's set, the machine's [`Links`]. Each port it joins feeds one wire (one direction of one
//! link); an item sent at time `t` is due at the far end at `t` plus its latency, and arrives when the receiver's time
//! reaches that. What is in flight is state, saved in each link's section (`link.<id>`).
//!
//! | Kind | Wires | An item's latency | The link's least latency |
//! |---|---|---|---|
//! | [`LinkSpec::Uart`] | the characters both ways; each end's RTS to the other's CTS, where wired | a character: its own line time, start bit to stop bits; a level: the flow lines' latency | the least character time it is declared for |
//! | [`LinkSpec::Net`] | its driver to its receiver | the net's latency | the same |
//! | [`LinkSpec::Pcm`] | the words both ways | the words' latency | the same |
//! | [`LinkSpec::Line`] | the words of its driver to its receiver | the words' latency | the same |
//!
//! **Declared latencies.** Every latency is a declared value with its basis, at least [`MIN_LATENCY`] ticks: the least
//! latency from one node to another is how far the machine lets the other run ahead of it, so a zero or a one-tick
//! latency would let nothing run ahead. A latency the hardware does not fix, such as a wire's (the signal crosses in
//! nanoseconds), is a modelled one \[S\], which its basis says.
//!
//! **A character faster than the link's least latency is refused** ([`LinkFault`]): the receiver may already stand past
//! its due time, as the machine let it run that far. The firmware's fastest rate is what a UART link is declared from.
//!
//! **The rate check.** A UART's receiver tells its character time at its rate and frame ([`LinkItem::CharTime`]) when
//! either changes. A character whose line time differs from it by more than a twentieth arrives with
//! [`LinkItem::FRAMING`] \[S\]: its bits are sampled in the wrong places.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point.

#![no_std]

extern crate alloc;

mod wire;

use alloc::format;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::{
    LinkFault, LinkItem, Links, NodeId, Parts, PortId, ResultCode, SectionDecl, SectionName, Time, Visitor,
};

pub use wire::{End, MAX_FLIGHT};
use wire::{Takes, Wire};

/// The least latency a link may declare, in master ticks: 2. A latency of 0 would deliver into the receiver's present,
/// and one of 1 would hold every node within a tick of the others.
pub const MIN_LATENCY: u64 = 2;

/// The section version of a link's state.
pub const LINK_SECTION_VERSION: u32 = 1;

/// A declared latency: master ticks, and where the value comes from (a document, a firmware reading, a measurement, or
/// a modelling choice tagged `[S]`).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Latency {
    /// Master ticks.
    pub ticks: u64,
    /// Its basis.
    pub basis: &'static str,
}

/// One end of a UART link: its data port, and its flow-control lines where the board wires them.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct UartEnd {
    /// The node, by the machine's index.
    pub node: NodeId,
    /// The data port: characters out, characters and the receiver's character time in.
    pub data: PortId,
    /// The request-to-send output, which drives the far end's clear-to-send.
    pub rts: Option<PortId>,
    /// The clear-to-send input.
    pub cts: Option<PortId>,
}

/// A link as the board declares it. `id` names its section (`link.<id>`) and `name` is the board's name for it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum LinkSpec {
    /// A UART link: characters both ways, and each end's RTS to the other's CTS where both are wired.
    Uart {
        /// Its id.
        id: &'static str,
        /// The board's name (`XBUS`).
        name: &'static str,
        /// One end.
        a: UartEnd,
        /// The other.
        b: UartEnd,
        /// The least character time a character may have on it: the line time at the fastest rate it is declared for.
        least_char: Latency,
        /// The flow-control lines' latency.
        flow: Latency,
    },
    /// A net: one driver's level at one receiver.
    Net {
        /// Its id.
        id: &'static str,
        /// The board's name (`PURX`).
        name: &'static str,
        /// The driver's end.
        from: End,
        /// The receiver's end.
        to: End,
        /// The net's latency.
        latency: Latency,
    },
    /// A PCM link: words both ways.
    Pcm {
        /// Its id.
        id: &'static str,
        /// The board's name (`XABUS`).
        name: &'static str,
        /// One end.
        a: End,
        /// The other.
        b: End,
        /// The words' latency.
        latency: Latency,
    },
    /// An analogue line: what its driver puts on it, as a word at each change. The two nodes agree on the words; no
    /// sample crosses.
    Line {
        /// Its id.
        id: &'static str,
        /// The board's name for it.
        name: &'static str,
        /// The driver's end.
        from: End,
        /// The receiver's end.
        to: End,
        /// The words' latency.
        latency: Latency,
    },
}

impl LinkSpec {
    /// Its id.
    #[must_use]
    pub const fn id(&self) -> &'static str {
        match *self {
            LinkSpec::Uart { id, .. }
            | LinkSpec::Net { id, .. }
            | LinkSpec::Pcm { id, .. }
            | LinkSpec::Line { id, .. } => id,
        }
    }

    /// The board's name for it.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match *self {
            LinkSpec::Uart { name, .. }
            | LinkSpec::Net { name, .. }
            | LinkSpec::Pcm { name, .. }
            | LinkSpec::Line { name, .. } => name,
        }
    }

    /// Its mechanism, as [`LinksError`] and a listing word it.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            LinkSpec::Uart { .. } => "UART",
            LinkSpec::Net { .. } => "net",
            LinkSpec::Pcm { .. } => "PCM",
            LinkSpec::Line { .. } => "line",
        }
    }

    /// Its wires, in order: for a UART the characters a to b and b to a, then a's RTS to b's CTS and b's to a's where
    /// wired; for a PCM link a to b and b to a.
    fn wires(&self, link: usize) -> Vec<Wire> {
        let at = |node, port| End { node, port };
        let wire = |from, to, takes, l: Latency| Wire::new(link, from, to, takes, Time(l.ticks), l.basis);
        match *self {
            LinkSpec::Uart {
                a, b, least_char, flow, ..
            } => {
                let mut l = Vec::new();
                for (x, y) in [(a, b), (b, a)] {
                    l.push(wire(at(x.node, x.data), at(y.node, y.data), Takes::Chars, least_char));
                }
                for (x, y) in [(a, b), (b, a)] {
                    if let (Some(rts), Some(cts)) = (x.rts, y.cts) {
                        l.push(wire(at(x.node, rts), at(y.node, cts), Takes::Levels, flow));
                    }
                }
                l
            }
            LinkSpec::Net { from, to, latency, .. } => alloc::vec![wire(from, to, Takes::Levels, latency)],
            LinkSpec::Line { from, to, latency, .. } => alloc::vec![wire(from, to, Takes::Words, latency)],
            LinkSpec::Pcm { a, b, latency, .. } => {
                alloc::vec![wire(a, b, Takes::Words, latency), wire(b, a, Takes::Words, latency),]
            }
        }
    }
}

/// Why a board's links could not be built.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum LinksError {
    /// A link's latency is below [`MIN_LATENCY`].
    Latency {
        /// The link's id.
        link: &'static str,
        /// The latency declared.
        ticks: u64,
    },
    /// An end names a node the machine does not have.
    Node {
        /// The link's id.
        link: &'static str,
        /// The node.
        node: NodeId,
    },
    /// A link joins a node to itself.
    Loop {
        /// The link's id.
        link: &'static str,
    },
    /// A port feeds two wires, or receives on two.
    Port {
        /// The link's id, the second to name it.
        link: &'static str,
        /// The port's end.
        end: End,
    },
    /// Two links have one id, or an id makes no section name.
    Id {
        /// The id.
        link: &'static str,
    },
}

impl fmt::Display for LinksError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinksError::Latency { link, ticks } => write!(
                f,
                "link {link}: a latency of {ticks} master ticks; a link declares at least {MIN_LATENCY}"
            ),
            LinksError::Node { link, node } => write!(f, "link {link}: the machine has no node {}", node.0),
            LinksError::Loop { link } => write!(f, "link {link} joins a node to itself"),
            LinksError::Port { link, end } => write!(
                f,
                "link {link}: node {}'s port {} is already joined",
                end.node.0, end.port.0
            ),
            LinksError::Id { link } => write!(
                f,
                "link id {link:?}: twice, or no section name (`link.` and 1 to 34 bytes)"
            ),
        }
    }
}

impl core::error::Error for LinksError {}

/// What a listing shows of a link ([`BoardLinks::rows`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct LinkRow {
    /// Its id.
    pub id: &'static str,
    /// The board's name.
    pub name: &'static str,
    /// Its mechanism ([`LinkSpec::kind`]).
    pub kind: &'static str,
    /// Its least latency, master ticks.
    pub least: Time,
    /// That latency's basis.
    pub basis: &'static str,
}

/// A board's links: the machine's [`Links`].
#[derive(Clone, Debug)]
pub struct BoardLinks {
    rows: Vec<LinkRow>,
    wires: Vec<Wire>,
    /// Each link's wires, by index into `wires`.
    of_link: Vec<Vec<usize>>,
    /// Each node's incoming wires.
    into: Vec<Vec<usize>>,
    /// The least latency from node `i` to node `j` at `i * nodes + j`.
    ahead: Vec<Time>,
    nodes: usize,
    sections: Vec<SectionDecl>,
    /// Which links the load under way has brought.
    came: Vec<bool>,
}

impl BoardLinks {
    /// The links of a machine of `nodes` nodes, in the board's order.
    ///
    /// # Errors
    ///
    /// A latency below [`MIN_LATENCY`], an end on no node or on the link's other node, a port joined twice, an id twice
    /// or too long ([`LinksError`]).
    pub fn new(nodes: usize, specs: &[LinkSpec]) -> Result<BoardLinks, LinksError> {
        let mut b = BoardLinks {
            rows: Vec::new(),
            wires: Vec::new(),
            of_link: Vec::new(),
            into: alloc::vec![Vec::new(); nodes],
            ahead: alloc::vec![Time::NEVER; nodes * nodes],
            nodes,
            sections: Vec::new(),
            came: alloc::vec![false; specs.len()],
        };
        for (k, s) in specs.iter().enumerate() {
            let link = s.id();
            let section = format!("link.{link}");
            let name = SectionName::try_new(&section).ok_or(LinksError::Id { link })?;
            if link.is_empty() || b.rows.iter().any(|r| r.id == link) {
                return Err(LinksError::Id { link });
            }
            let mut least = Time::NEVER;
            let mut basis = "";
            let mut mine = Vec::new();
            for wire in s.wires(k) {
                if wire.latency.0 < MIN_LATENCY {
                    return Err(LinksError::Latency {
                        link,
                        ticks: wire.latency.0,
                    });
                }
                for end in [wire.from, wire.to] {
                    if usize::from(end.node.0) >= nodes {
                        return Err(LinksError::Node { link, node: end.node });
                    }
                }
                if wire.from.node == wire.to.node {
                    return Err(LinksError::Loop { link });
                }
                // a port feeds one wire and receives on one; a UART's data port does both, on its two wires
                if let Some(l) = b.wires.iter().find(|l| l.from == wire.from || l.to == wire.to) {
                    let end = if l.from == wire.from { wire.from } else { wire.to };
                    return Err(LinksError::Port { link, end });
                }
                if wire.latency < least {
                    least = wire.latency;
                    basis = wire.basis;
                }
                let at = usize::from(wire.from.node.0) * nodes + usize::from(wire.to.node.0);
                b.ahead[at] = b.ahead[at].min(wire.latency);
                b.into[usize::from(wire.to.node.0)].push(b.wires.len());
                mine.push(b.wires.len());
                b.wires.push(wire);
            }
            b.of_link.push(mine);
            b.rows.push(LinkRow {
                id: link,
                name: s.name(),
                kind: s.kind(),
                least,
                basis,
            });
            b.sections.push(SectionDecl {
                name,
                version: LINK_SECTION_VERSION,
                reads_from: LINK_SECTION_VERSION,
                // a snapshot from before a board's voice bus or analogue lines were joined: nothing is on its way
                optional: matches!(s, LinkSpec::Pcm { .. } | LinkSpec::Line { .. }),
                owner: module_path!(),
                parts: Parts {
                    agent: "",
                    leaf: "link",
                    instance: link,
                    sub: "",
                },
            });
        }
        Ok(b)
    }

    /// The links, in the board's order: what `ngfxe board show` lists.
    #[must_use]
    pub fn rows(&self) -> &[LinkRow] {
        &self.rows
    }

    /// The wire fed by `from`'s port `port`, if any, and whether it carries `item`; a wire into that port for a
    /// receiver's character time.
    fn route(&self, from: NodeId, port: PortId, item: &LinkItem) -> Route {
        let end = End { node: from, port };
        if let LinkItem::CharTime(_) = item {
            return match self.wires.iter().position(|l| l.to == end && l.takes == Takes::Chars) {
                Some(i) => Route::Rx(i),
                None => Route::Nowhere,
            };
        }
        match self.wires.iter().position(|l| l.from == end) {
            Some(i) if self.wires[i].takes.carries(item) => Route::Wire(i),
            Some(i) => Route::Wrong(i),
            None => Route::Nowhere,
        }
    }
}

/// Where a send goes.
enum Route {
    /// Into wire `.0`.
    Wire(usize),
    /// A receiver's character time, for wire `.0` into it.
    Rx(usize),
    /// Wire `.0` is fed by the port but carries other items.
    Wrong(usize),
    /// No link joins the port.
    Nowhere,
}

impl Links for BoardLinks {
    fn count(&self) -> usize {
        self.rows.len()
    }

    fn lookahead(&self, from: NodeId, to: NodeId) -> Time {
        let (i, j) = (usize::from(from.0), usize::from(to.0));
        if i >= self.nodes || j >= self.nodes {
            return Time::NEVER;
        }
        self.ahead[i * self.nodes + j]
    }

    fn send(&mut self, from: NodeId, port: PortId, at: Time, item: LinkItem) -> Result<(), LinkFault> {
        match self.route(from, port, &item) {
            Route::Nowhere => Ok(()),
            Route::Rx(i) => {
                if let LinkItem::CharTime(t) = item {
                    self.wires[i].rx = t;
                }
                Ok(())
            }
            Route::Wrong(i) => {
                let l = &self.wires[i];
                Err(LinkFault {
                    why: format!(
                        "{} carries {} from node {}'s port {}, which sent {item:?}",
                        self.rows[l.link].name,
                        l.takes.items(),
                        from.0,
                        port.0
                    ),
                })
            }
            Route::Wire(i) => {
                let l = &mut self.wires[i];
                let delay = match item {
                    LinkItem::Char { ticks, .. } => {
                        if u64::from(ticks) < l.latency.0 {
                            return Err(LinkFault {
                                why: format!(
                                    "{}: a character of {ticks} master ticks, sent at master tick {}; the link is \
                                     declared for characters of at least {} ({})",
                                    self.rows[l.link].name, at.0, l.latency.0, l.basis
                                ),
                            });
                        }
                        u64::from(ticks)
                    }
                    _ => l.latency.0,
                };
                l.put(at, at.saturating_add(delay), item);
                Ok(())
            }
        }
    }

    fn next_due(&self, to: NodeId) -> Time {
        let Some(into) = self.into.get(usize::from(to.0)) else {
            return Time::NEVER;
        };
        into.iter()
            .filter_map(|&i| self.wires[i].head())
            .map(|(due, _)| due)
            .min()
            .unwrap_or(Time::NEVER)
    }

    fn take_due(&mut self, to: NodeId, now: Time, out: &mut Vec<(PortId, LinkItem)>) {
        let Some(into) = self.into.get(usize::from(to.0)) else {
            return;
        };
        loop {
            // the earliest due, then the earliest sent, then the board's order of the wires
            let next = into
                .iter()
                .filter_map(|&i| self.wires[i].head().map(|(due, at)| (due, at, i)))
                .filter(|&(due, _, _)| due <= now)
                .min();
            let Some((_, _, i)) = next else { return };
            let item = self.wires[i].take();
            out.push((self.wires[i].to.port, item));
        }
    }

    fn sections(&self) -> &[SectionDecl] {
        &self.sections
    }

    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        let Some(wires) = self.of_link.get(index) else {
            v.fail(ResultCode::ErrInval, format!("the links have no section {index}"));
            return;
        };
        if v.loading() {
            self.came[index] = true;
        }
        for &i in wires {
            self.wires[i].visit(v);
            if !v.ok() {
                return;
            }
        }
    }

    /// A link the snapshot has nothing of carries nothing.
    fn loaded(&mut self) {
        for (wires, came) in self.of_link.iter().zip(&mut self.came) {
            if !core::mem::take(came) {
                for &i in wires {
                    self.wires[i].flight.clear();
                }
            }
        }
    }
}
