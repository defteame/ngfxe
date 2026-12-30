// SPDX-License-Identifier: MPL-2.0

//! What joins the chip to the board's other node, as the machine's link ports ([`port`]): the inter-processor UART
//! (Nokia's XBUS), its flow lines, the two wake lines, the chip's reset, the voice bus (Nokia's XABUS) and the codec's
//! line inputs ([`crate::line`]).
//!
//! The lines, as the 9500's application software uses them \[C:fw: `XbusDma.pdd` of the kernel image, 05.22\]:
//!
//! - Characters: UART2, by the system DMA both ways.
//! - Request and clear to send: UART2's own pins, the request by its receive FIFO's levels.
//! - Wake out: GPIO8, pulsed low before a message.
//! - Wake in: MPUIO3, whose rise wakes the driver.
//!
//! Reset (Nokia's PURX): the other node's power chip holds this chip in reset while the line is low. Until it first
//! rises nothing of the chip runs, and its blocks start with it. When it falls again the chip stops, and the next rise
//! starts it from its boot device.
//!
//! The voice bus is MCSI2 as the slave \[C:fw: `_enable_MCSI2` of the DSP's program, 05.22\]: the other node's DSP makes
//! the frames, a word of 16 bits each way. A word that arrives is a frame's, and the port's own word of it goes back at
//! once. The bit clock is 12 MHz, which this chip gives to both ends when the other node asks for it \[C:doc: the
//! 7710's system module manual, p. 9\]; it is taken as given whenever frames come \[S\], for that line is not joined.
//!
//! What the node sends is what differs from what it last told the links ([`Links`]): the lines' levels, the time a
//! received character must take, the character that started, the voice port's word of a frame. In reset, and for a pin
//! the chip does not drive, the request and the wake line are high \[S\]: not ready, no pulse.
//!
//! State: the `links` section, on a board with another node only. Version 1 is from before the voice bus and lacks its
//! word (`Voice`); a snapshot of that version has no section of the voice ports, which are as after a reset then.

use alloc::vec::Vec;

use ngfxe_desc::{LinkKind, NetRole};
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::{Effects, LinkItem, PortId, Time};
use ngfxe_ip_omap::omap1::mcsi::{CHANNELS, Mcsi};

use crate::board::LinkPins;
use crate::devs::Devs;

/// The links' known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the voice bus' clock runs whenever its frames come, for the line that asks for it is not joined
    Fidelity {
        device: "xabus",
        rung: Rung::L1,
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
    /// The voice bus, a word a frame each way.
    pub const VOICE: PortId = PortId(6);
    /// What the far end's output at the codec's left line input carries.
    pub const LINE_LEFT: PortId = PortId(7);
    /// The same at its right one.
    pub const LINE_RIGHT: PortId = PortId(8);
}

/// The codec's line inputs, by the names of its pins, left and right.
pub(crate) const LINE_INPUTS: [&str; 2] = ["LLINEIN", "RLINEIN"];

/// The node's port at the end `pin` of a board link of `kind`: the one it drives (`out`) or the one the far end drives.
/// `None`: the node joins no such link.
#[must_use]
pub fn port_of(kind: LinkKind, out: bool, pin: &str) -> Option<PortId> {
    match (kind, out) {
        (LinkKind::Xbus { .. }, _) => Some(port::DATA),
        (LinkKind::Rts, true) => Some(port::RTS),
        (LinkKind::Rts, false) => Some(port::CTS),
        (LinkKind::Wake, true) => Some(port::WAKE_OUT),
        (LinkKind::Wake, false) => Some(port::WAKE_IN),
        (LinkKind::NetDelay { .. }, false) => Some(port::PURX),
        (LinkKind::Xabus, _) => Some(port::VOICE),
        (LinkKind::Net(NetRole::Signal), false) if pin == LINE_INPUTS[0] => Some(port::LINE_LEFT),
        (LinkKind::Net(NetRole::Signal), false) if pin == LINE_INPUTS[1] => Some(port::LINE_RIGHT),
        _ => None,
    }
}

/// The UART the inter-processor link is on: UART2.
pub(crate) const UART: usize = 1;
/// The voice port the voice bus is on: MCSI2.
pub(crate) const VOICE: usize = 1;

/// The section's version.
pub(crate) const STATE_VERSION: u32 = 2;
/// The section's leaf.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("links", STATE_VERSION).reading_from(1);

/// The voice port's word of the frame that began last.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct Voice {
    /// The word ...
    word: u16,
    /// ... which has not gone out yet.
    waits: bool,
}

impl ngfxe_emu_state::Visit for Voice {
    fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        // version 1 lacks them: no frame had begun
        if v.saved_version() == Some(1) {
            *self = Voice::default();
            return;
        }
        v.field("l->voice");
        v.u16(&mut self.word);
        v.field("l->voiced");
        v.bool(&mut self.waits);
    }
}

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
    /// The voice bus' word.
    #[state]
    voice: Voice,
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
            voice: Voice { word: 0, waits: false },
            pins,
        }
    }

    /// Whether the far end holds the chip in reset.
    #[must_use]
    pub const fn held(&self) -> bool {
        self.held
    }

    /// Whether a frame of the voice bus reaches the chip.
    pub(crate) const fn hears(&self) -> bool {
        self.pins.voice && !self.held
    }

    /// The pin the far end wakes the node by, on MPUIO.
    pub(crate) const fn wake_in(&self) -> u32 {
        self.pins.wake_in as u32
    }

    /// A frame of the voice bus begins at `now` with the far end's `word`: the voice port's own goes back, where it
    /// takes the frame.
    pub(crate) fn voice_frame(&mut self, port: &mut Mcsi, word: u32, now: Time, fx: &mut Effects) {
        if !self.pins.voice {
            return;
        }
        let mut words = [0; CHANNELS];
        words[0] = word as u16;
        if let Some(frame) = port.come(now, crate::REFERENCE, words, fx) {
            self.voice = Voice {
                word: frame.words[0],
                waits: true,
            };
        }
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
    !l.told || l.voice.waits || (l.rts, l.wake, l.char_time) != shown(d, l) || !l.held && d.uarts[UART].started()
}

/// What changed at the node's ports since the last call, into `out`.
pub(crate) fn sends(d: &mut Devs, out: &mut Vec<(PortId, LinkItem)>) {
    if pending(d) {
        // the UART's next character may start
        d.stirred = true;
    }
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
        if core::mem::take(&mut l.voice.waits) {
            out.push((port::VOICE, LinkItem::Word(l.voice.word.into())));
        }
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
            voice: false,
            line: false,
        });
        assert!(l.held());
        assert_eq!((l.purx(false), l.held()), (Purx::Same, true));
        assert_eq!((l.purx(true), l.held()), (Purx::Starts, false));
        assert_eq!((l.purx(true), l.held()), (Purx::Same, false));
        assert_eq!((l.purx(false), l.held()), (Purx::Stops, true));
        assert_eq!((l.purx(true), l.held()), (Purx::Again, false));
    }
}
