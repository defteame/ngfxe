// SPDX-License-Identifier: MPL-2.0

//! LLE mode's DMA transfers. The megacell's DMA (`ngfxe_ip_lead3::dma`, private page `0x1800`) holds the registers and
//! times each transfer; at its end the device phase moves the words through the DSP's memory view and completes it: the
//! done bit, and `HW_DSPDMAInt` through the CTSI (IIDR5 bit 4, the Lead3's vector 6) when enabled.
//!
//! The words move as the subsystem's `ngfxe_subsys_lead3::dma` says, every store here the DSP's big-endian words. A
//! write drops pre-decoded code there (the stores watch the DSP's), and one to shared memory ends the quiet window.
//!
//! The due is in `Fab::tick_due`, which both the general step and the DSP-only batch reach.

use crate::fabric::Fab;
use crate::lle::crates::dma::{Moved, carry};
use crate::lle::crates::megacell::dma::Transfer;

impl Fab {
    /// The device phase's DMA at machine tick `now` (after the codec path): completes every transfer that ended by
    /// `now`, earliest first.
    pub(crate) fn dma_tick(&mut self, now: u64) {
        if self.d.lle.as_deref().is_none_or(|l| l.dma_unfitted) {
            return;
        }
        while let Some(t) = self.d.lle.as_deref().and_then(|l| l.dma.next_due(now)) {
            let m = self.dma_move(&t);
            let raise = self
                .d
                .lle
                .as_deref_mut()
                .is_some_and(|l| l.dma.complete(t.channel, m.moved, m.refused));
            if raise {
                self.cx.fx.raise(crate::wiring::LEAD3_DMA);
            }
        }
    }

    /// Moves transfer `t`'s words.
    fn dma_move(&mut self, t: &Transfer) -> Moved {
        let Some(d) = self.dsp.as_deref_mut() else {
            return Moved {
                refused: u64::from(t.count),
                ..Moved::default()
            };
        };
        let m = carry(d, &mut self.stores, t, |_| false, |_, _| ());
        if m.shared {
            self.cx.fx.touch();
        }
        m
    }
}
