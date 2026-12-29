// SPDX-License-Identifier: MPL-2.0

//! The board's infrared transceiver on UART3, whose own output is its shutdown line
//! ([`ngfxe_ip_omap::omap1::uart::sir`]).
//!
//! The light is a host port ([`crate::IR_PORT`]): the characters of IrPHY's SIR frames, between the UART and another
//! device's. One the UART sends is there as it starts \[D\]; the other device's take the UART's own time each, one
//! after another, whatever rate it sends at \[D\].
//!
//! The transceiver sees its own light too: each character the UART sends comes back to it as it ends \[C:fw: 05.22's
//! `Euart3.pdd` leaves its receiver on, asks for no interrupt of a frame sent, for UART3 has none, and takes the end of
//! the frame it hears while it sends as the end of its own\]. The other device's wait meanwhile \[D\].
//!
//! While the transceiver is off, or the UART in another mode, nothing is sent and what comes is lost.
//!
//! State: the two rings and the characters under way.

use alloc::boxed::Box;

use ngfxe_emu_core::{Effects, LinkItem, Time};
use ngfxe_ip_omap::omap1::uart::Uart;
use ngfxe_part_wireless::Ring;

/// The UART the transceiver is on: UART3.
pub(crate) const UART: usize = 2;
/// The characters a ring holds: a sixth of a second of the light at 115,200 bit/s, its fastest.
const RING: usize = 2048;

/// The section's version.
pub(crate) const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub(crate) const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("infrared", STATE_VERSION);

/// The transceiver as the board has it.
#[derive(ngfxe_emu_state::Visit, Clone, PartialEq, Eq, Debug)]
#[schema(prefix = "ir->")]
pub struct Infrared {
    /// What the phone sent and the host has not taken.
    #[state]
    out: Ring<RING>,
    /// What the host sent and the phone has not heard.
    #[state]
    coming: Ring<RING>,
    /// The phone's own character on the light ...
    #[state]
    own: u8,
    /// ... and when it ends, 0 for none.
    #[state]
    own_end: u64,
    /// The host's character on its way to the UART ...
    #[state]
    heard: u8,
    /// ... and when it ends, 0 for none.
    #[state]
    heard_end: u64,
}

/// Whether the phone listens for another device, `uart` the transceiver's: the light is on and its UART at it.
pub(crate) const fn hears(uart: &Uart) -> bool {
    uart.in_sir() && uart.runs() && uart.sir.lit()
}

impl Infrared {
    /// The transceiver, nothing on the light.
    pub(crate) const fn new() -> Infrared {
        Infrared {
            out: Ring::new(),
            coming: Ring::new(),
            own: 0,
            own_end: 0,
            heard: 0,
            heard_end: 0,
        }
    }

    /// The same in a box, built out of the builder's frame.
    pub(crate) fn boxed() -> Box<Infrared> {
        Box::new(Infrared::new())
    }

    /// The phone's own character ended at `end`, if one was on the light: its UART hears it.
    fn own_ends(&mut self, uart: &mut Uart, end: Time, fx: &mut Effects) {
        if core::mem::take(&mut self.own_end) != 0 && hears(uart) {
            uart.receive(u16::from(self.own), 0, end, fx);
        }
    }

    /// The light and the UART brought to `now`. Whether anything passed.
    pub(crate) fn turn(&mut self, uart: &mut Uart, now: Time, fx: &mut Effects) -> bool {
        let mut moved = false;
        if self.own_end != 0 && self.own_end <= now.0 {
            moved = true;
            self.own_ends(uart, Time(self.own_end), fx);
        }
        if self.heard_end != 0 && self.heard_end <= now.0 {
            let end = Time(self.heard_end);
            self.heard_end = 0;
            moved = true;
            if hears(uart) {
                uart.receive(u16::from(self.heard), 0, end, fx);
            }
        }
        while uart.in_sir()
            && let Some(LinkItem::Char { data, ticks, .. }) = uart.take_out()
        {
            moved = true;
            // the one before ended as this one started
            self.own_ends(uart, now, fx);
            if !uart.sir.lit() {
                continue;
            }
            self.own = data as u8;
            self.own_end = now.0 + u64::from(ticks.max(1));
            if !self.out.put(&[data as u8]) {
                // nobody takes it: the oldest is gone
                self.out.take(&mut [0]);
                self.out.put(&[data as u8]);
            }
        }
        if !hears(uart) {
            self.coming.clear();
        } else if self.heard_end == 0 && self.own_end == 0 {
            let mut b = [0];
            if self.coming.take(&mut b) != 0 {
                self.heard = b[0];
                self.heard_end = now.0 + u64::from(uart.char_ticks().max(1));
                moved = true;
            }
        }
        moved
    }

    /// When the next of the characters under way ends.
    pub(crate) fn next_due(&self) -> Time {
        [self.own_end, self.heard_end]
            .into_iter()
            .filter(|&t| t != 0)
            .min()
            .map_or(Time::NEVER, Time)
    }

    /// The host's `bytes` onto the light; how many it took.
    pub(crate) fn send(&mut self, bytes: &[u8]) -> usize {
        let n = bytes.len().min(self.coming.room());
        self.coming.put(&bytes[..n]);
        n
    }

    /// What the phone sent, into `out`; how many.
    pub(crate) fn recv(&mut self, out: &mut [u8]) -> usize {
        self.out.take(out)
    }

    /// The host's bytes the phone has yet to hear.
    pub(crate) const fn pending(&self) -> u32 {
        self.coming.len() as u32 + (self.heard_end != 0) as u32
    }

    /// The machine's own reset: nothing is on the light.
    pub(crate) const fn reset(&mut self) {
        self.coming.clear();
        self.own_end = 0;
        self.heard_end = 0;
    }
}
