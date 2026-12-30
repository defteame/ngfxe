// SPDX-License-Identifier: MPL-2.0

//! The interrupt fabric: a source raised and lowered, and the pending and active lines.

use super::*;

impl Ctsi {
    // --- the fabric --------------------------------------------------------------------------------------------------

    /// Sets a source's pending bit (counted).
    ///
    /// # Errors
    ///
    /// [`UnknownSource`] for an id in neither table, dropped and uncounted; the holder prints its line.
    pub fn raise_source(&mut self, source: u32) -> Result<(), UnknownSource> {
        let Some((g, b)) = src_lookup(source) else {
            return Err(UnknownSource(source));
        };
        self.n_raise = self.n_raise.wrapping_add(1);
        self.pending[g as usize] |= 1 << b;
        self.ever_raised[g as usize] |= 1 << b;
        Ok(())
    }

    /// Clears a source's pending bit (counted); an unknown id is dropped silently.
    pub fn lower_source(&mut self, source: u32) {
        if let Some((g, b)) = src_lookup(source) {
            self.n_lower = self.n_lower.wrapping_add(1);
            self.pending[g as usize] &= !(1 << b);
        }
    }

    // --- queries -----------------------------------------------------------------------------------------------------

    /// The raises and lowers that reached the controller: while neither counts on and the block is neither ticked nor
    /// accessed, no output of it moves.
    #[inline]
    #[must_use]
    pub const fn commands(&self) -> (u64, u64) {
        (self.n_raise, self.n_lower)
    }

    /// The pending word as the controller sees it: the latched bits, and group 2's four level-high software
    /// interrupts.
    #[must_use]
    pub fn pending_of(&self, g: usize) -> u16 {
        self.pending[g] | if g == 2 { SWINT_MASK } else { 0 }
    }

    /// The lowest pending and unmasked IRQ source (groups 2..6), or [`IRQ_NONE`].
    #[must_use]
    pub fn poll_irq(&self) -> u32 {
        for r in &SRC_RUNS {
            let g = usize::from(r.group);
            if g < FIQ_GROUPS {
                continue;
            }
            let live = self.pending_of(g) & !self.mask[g];
            if live == 0 {
                continue;
            }
            for n in 0..u32::from(r.count) {
                let bit = u32::from(r.first_bit) - n;
                if live & (1 << bit) != 0 {
                    return u32::from(r.first_id) + n;
                }
            }
        }
        IRQ_NONE
    }

    /// nIRQ as the CPU sees it: the IRQ depth 0 and an unmasked pending IRQ source.
    #[must_use]
    pub fn irq_active(&self) -> bool {
        if self.immcvr != 0 {
            return false;
        }
        (FIQ_GROUPS..GROUPS).any(|g| self.pending_of(g) & !self.mask[g] & IRQ_BITS[g] != 0)
    }

    /// nFIQ: the FIQ depth 0 and an unmasked pending source in groups 0..1 (the raw pending word).
    #[must_use]
    pub fn fiq_active(&self) -> bool {
        if self.fmmcvr != 0 {
            return false;
        }
        (0..FIQ_GROUPS).any(|g| self.pending[g] & !self.mask[g] != 0)
    }
}
