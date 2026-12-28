// SPDX-License-Identifier: MPL-2.0

//! What joins the chip to the board's other node, as the machine's link ports ([`port`]): the inter-processor UART
//! (Nokia's XBUS), its flow lines, the two wake lines and the chip's reset.
//!
//! The lines, as the 9500's application software uses them \[C:fw: `XbusDma.pdd` of the kernel image, 05.22\]:
//!
//! - Characters: UART2, by the system DMA both ways.
//! - Request and clear to send: UART2's own pins, the request by its receive FIFO's levels.
//! - Wake out: GPIO8, pulsed low before a message.
//! - Wake in: MPUIO3, whose rise wakes the driver.
//!
//! Reset (Nokia's PURX): the other node's power chip holds this chip in reset while the line is low. Until it first
//! rises nothing of the chip runs, and its blocks start with it. When it falls again the chip stops, and a second rise
//! stops the run in words, as the chip would start from its boot device then.
//!
//! What the node sends is what differs from what it last told the links ([`Links`]): the lines' levels, the time a
//! received character must take, the character that started. In reset, and for a pin the chip does not drive, the
//! request and the wake line are high \[S\]: not ready, no pulse.
//!
//! State: the `links` section, on a board with another node only.

use alloc::vec::Vec;

use ngfxe_desc::LinkKind;
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{LinkItem, PortId};

use crate::board::LinkPins;
use crate::devs::Devs;

/// The links' known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the voice bus has no port, nor has the line that asks the far end for the clock
    Fidelity {
        device: "xabus",
        rung: Rung::L0,
        target: Rung::L2,
    },
];

/// The node's link ports.
pub mod port {
    use ngfxe_emu_core::PortId;

    /// The UART's characters, both ways, and the time a received one must take.
    pub const DATA: PortId = PortId(0);
    /// Its request to send.
    pub const RTS: PortId = PortId(1);
    /// Its clear to send.
    pub const CTS: PortId = PortId(2);
    /// The line that wakes the far end.
    pub const WAKE_OUT: PortId = PortId(3);
    /// The line the far end wakes the node by.
    pub const WAKE_IN: PortId = PortId(4);
    /// The chip's reset, low while it is held.
    pub const PURX: PortId = PortId(5);
}

/// The node's port at a board link of `kind`: the one it drives (`out`) or the one the far end drives. `None`: the
/// node joins no such link.
#[must_use]
pub const fn port_of(kind: LinkKind, out: bool) -> Option<PortId> {
    match (kind, out) {
        (LinkKind::Xbus { .. }, _) => Some(port::DATA),
        (LinkKind::Rts, true) => Some(port::RTS),
        (LinkKind::Rts, false) => Some(port::CTS),
        (LinkKind::Wake, true) => Some(port::WAKE_OUT),
        (LinkKind::Wake, false) => Some(port::WAKE_IN),
        (LinkKind::NetDelay { .. }, false) => Some(port::PURX),
        _ => None,
    }
}

/// The UART the inter-processor link is on: UART2.
pub(crate) const UART: usize = 1;

/// The section's version.
pub(crate) const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("links", STATE_VERSION);

/// What the node last told the links, and the chip's reset.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "l->")]
pub struct Links {
    /// The lines' pins.
    #[skip(wiring)]
    pins: LinkPins,
    /// It has told them anything.
    #[state]
    told: bool,
    /// The request to send's level.
    #[state]
    rts: bool,
    /// The wake line's.
    #[state]
    wake: bool,
    /// The time a received character must take, in master ticks.
    #[state]
    char_time: u32,
    /// The far end holds the chip in reset.
    #[state]
    held: bool,
    /// The chip has left its reset once.
    #[state]
    started: bool,
}

/// What a change of the reset line asks of the node.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Purx {
    /// Nothing: the line stands as it stood.
    Same,
    /// The chip starts.
    Starts,
    /// The chip stops.
    Stops,
    /// The chip leaves its reset a second time.
    Again,
}

impl Links {
    /// Nothing told yet; the chip held where the board wires its reset.
    pub(crate) const fn new(pins: LinkPins) -> Links {
        Links {
            told: false,
            rts: true,
            wake: true,
            char_time: 0,
            held: pins.purx,
            started: !pins.purx,
            pins,
        }
    }

    /// Whether the far end holds the chip in reset.
    #[must_use]
    pub const fn held(&self) -> bool {
        self.held
    }

    /// The pin the far end wakes the node by, on MPUIO.
    pub(crate) const fn wake_in(&self) -> u32 {
        self.pins.wake_in as u32
    }

    /// The reset line at `level`.
    pub(crate) const fn purx(&mut self, level: bool) -> Purx {
        if self.held != level {
            return Purx::Same;
        }
        self.held = !level;
        if !level {
            Purx::Stops
        } else if self.started {
            Purx::Again
        } else {
            self.started = true;
            Purx::Starts
        }
    }
}

/// The request to send, the wake line and the character time as the chip stands now.
fn shown(d: &Devs, l: &Links) -> (bool, bool, u32) {
    if l.held {
        return (true, true, 0);
    }
    let uart = &d.uarts[UART];
    let wake = d.gpio.driven(u32::from(l.pins.wake_out)) != Some(false);
    (uart.rts, wake, uart.char_ticks())
}

/// Whether the node has anything to tell the links: its run ends there, so that the machine stamps it with its time.
pub(crate) fn pending(d: &Devs) -> bool {
    let Some(l) = d.links.as_deref() else { return false };
    !l.told || (l.rts, l.wake, l.char_time) != shown(d, l) || !l.held && d.uarts[UART].started()
}

/// What changed at the node's ports since the last call, into `out`.
pub(crate) fn sends(d: &mut Devs, out: &mut Vec<(PortId, LinkItem)>) {
    let Some(l) = d.links.as_deref() else { return };
    let (rts, wake, char_time) = shown(d, l);
    if !l.told || l.rts != rts {
        out.push((port::RTS, LinkItem::Level(rts)));
    }
    if !l.told || l.wake != wake {
        out.push((port::WAKE_OUT, LinkItem::Level(wake)));
    }
    if !l.told || l.char_time != char_time {
        out.push((port::DATA, LinkItem::CharTime(char_time)));
    }
    if let Some(l) = d.links.as_deref_mut() {
        (l.told, l.rts, l.wake, l.char_time) = (true, rts, wake, char_time);
    }
    if let Some(c) = d.uarts[UART].take_out() {
        out.push((port::DATA, c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reset line: held from power-on, its first rise starts the chip, a fall stops it, the next rise is said to be
    /// another start.
    #[test]
    fn the_reset_line_starts_the_chip_once() {
        let mut l = Links::new(LinkPins {
            wake_out: 8,
            wake_in: 3,
            purx: true,
        });
        assert!(l.held());
        assert_eq!((l.purx(false), l.held()), (Purx::Same, true));
        assert_eq!((l.purx(true), l.held()), (Purx::Starts, false));
        assert_eq!((l.purx(true), l.held()), (Purx::Same, false));
        assert_eq!((l.purx(false), l.held()), (Purx::Stops, true));
        assert_eq!((l.purx(true), l.held()), (Purx::Again, false));
    }
}
