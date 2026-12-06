// SPDX-License-Identifier: MPL-2.0

//! The interrupt controller: the latches `UEMID1R`/`UEMID2R` under their masks, UEMINT, the inputs' events.

use super::*;

impl Uem {
    /// What the ISR reads, `(UEMID2R << 16) | UEMID1R`: the latched events that are not masked. UEMINT is high exactly
    /// while it is non-zero.
    #[must_use]
    pub fn int_pending(&self) -> u32 {
        let lo = u32::from(self.int_raw1 & !self.reg[0x16]);
        let hi = u32::from(self.int_raw2 & !(self.reg[0x06] as u8));
        (hi << 16) | lo
    }

    /// UEMINT as last driven.
    #[must_use]
    pub const fn int_line(&self) -> bool {
        self.int_line
    }

    fn int_net(&self) -> NetId {
        // connect_int takes a NetId, so a live source always fits; a loaded snapshot must agree (a build fact).
        NetId(self.int_source as u16)
    }

    /// Recomputes UEMINT and moves the fabric on a change: a raise on the rising edge, a lower on the falling one.
    /// Inside a bracket they are deferred and counted; outside one, queued for the context's holder.
    pub(super) fn int_update(&mut self, fx: &mut Effects) {
        let hi = self.int_pending() != 0;
        if hi == self.int_line {
            return;
        }
        self.int_line = hi;
        if !self.int_wired {
            return;
        }
        let net = self.int_net();
        if hi {
            self.n_int_raise = self.n_int_raise.wrapping_add(1);
            fx.raise(net);
        } else {
            self.n_int_lower = self.n_int_lower.wrapping_add(1);
            fx.lower(net);
        }
    }

    /// One or more sources had an event: latch `bits` (the 24-bit composite, [`int`]) and move UEMINT. For sources the
    /// model does not generate itself, and for tests.
    pub fn int_event(&mut self, fx: &mut Effects, bits: u32) {
        let bits = bits & int::ALL;
        for (b, n) in self.n_int_events.iter_mut().enumerate() {
            if bits & (1 << b) != 0 {
                *n = n.wrapping_add(1);
            }
        }
        self.int_raw1 |= bits as u16;
        self.int_raw2 |= (bits >> 16) as u8;
        self.int_update(fx);
    }

    /// An input the world moved: its event on the change, latched only while the UEM is on.
    pub(super) fn input_event(&mut self, fx: &mut Effects, changed: bool, bit: u32) {
        if changed && self.power_mode == mode::PWR_ON {
            self.int_event(fx, bit);
        }
    }
}
