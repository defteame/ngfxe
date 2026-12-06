// SPDX-License-Identifier: MPL-2.0

//! LLE mode's DMA transfers. The megacell's DMA (`ngfxe_ip_lead3::dma`, private page `0x1800`) holds the registers and
//! times each transfer; at its end the device phase moves the words through the DSP's memory view and completes it: the
//! done bit, and `HW_DSPDMAInt` through the CTSI (IIDR5 bit 4, the Lead3's vector 6) when enabled.
//!
//! The words move as a device's write \[S\]: through the stores, without the DSP's counts, stalls or observers. Each
//! write marks its store dirty ([`Stores::mark_dirty`]), dropping pre-decoded code there; a write to shared memory ends
//! the quiet window. A word the view does not map or may not write (the flash window) is refused and counted, and the
//! transfer still completes \[S: the DMA's error bits and the bus error are not modelled\].
//!
//! The due is in `Fab::tick_due`, which both the general step and the DSP-only batch reach.
//!
//! [`Stores::mark_dirty`]: ngfxe_emu_bus::Stores::mark_dirty

use ngfxe_emu_bus::words;

use crate::fabric::Fab;
use crate::lle::crates::megacell::dma::Transfer;
use crate::lle::one_fabric::MEM;

impl Fab {
    /// The device phase's DMA at machine tick `now` (after the codec path): completes every transfer that ended by
    /// `now`, earliest first.
    pub(crate) fn dma_tick(&mut self, now: u64) {
        if self.d.lle.as_deref().is_none_or(|l| l.dma_unfitted) {
            return;
        }
        while let Some(t) = self.d.lle.as_deref().and_then(|l| l.dma.next_due(now)) {
            let (moved, refused) = self.dma_move(&t);
            let raise = self
                .d
                .lle
                .as_deref_mut()
                .is_some_and(|l| l.dma.complete(t.channel, moved, refused));
            if raise {
                self.cx.fx.raise(crate::wiring::LEAD3_DMA);
            }
        }
    }

    /// Moves transfer `t`'s words: `(moved, refused)`.
    fn dma_move(&mut self, t: &Transfer) -> (u64, u64) {
        if t.src.is_none() || t.dst.is_none() {
            return (0, u64::from(t.count));
        }
        let (mut moved, mut refused) = (0u64, 0u64);
        for k in 0..u32::from(t.count) {
            let (s, d) = t.word(k);
            let ok = s
                .and_then(|s| self.dma_read(s))
                .is_some_and(|v| d.is_some_and(|d| self.dma_write(d, v)));
            if ok {
                moved += 1;
            } else {
                refused += 1;
            }
        }
        (moved, refused)
    }

    /// Reads data word `word` through the DSP's memory view.
    fn dma_read(&self, word: u32) -> Option<u16> {
        let d = self.dsp.as_deref()?;
        let b = words::byte_of(word);
        let view = &d.views[MEM];
        // the region the DSP's bus last found, tried first
        let r = view.region(d.mem_region_peek(b)?)?;
        let back = r.backing?;
        let at = back.offset.wrapping_add(b - r.base) as usize;
        match self.stores.bytes(back.store).get(at..at + 2) {
            Some(&[hi, lo]) => Some(u16::from_be_bytes([hi, lo])),
            _ => None,
        }
    }

    /// Writes data word `word` through the DSP's memory view; false when refused.
    fn dma_write(&mut self, word: u32, v: u16) -> bool {
        let Some(d) = self.dsp.as_deref_mut() else {
            return false;
        };
        let b = words::byte_of(word);
        // the region the DSP's bus last found, tried first, then remembered
        let Some(i) = d.mem_region(b) else {
            return false;
        };
        let view = &d.views[MEM];
        let Some(r) = view.region(i) else {
            return false;
        };
        let (Some(back), true) = (r.backing, r.writable) else {
            return false;
        };
        let shared = d.role(i).is_some_and(|x| x.shared());
        let off = back.offset.wrapping_add(b - r.base);
        let at = off as usize;
        let Some(dst) = self.stores.bytes_mut(back.store).get_mut(at..at + 2) else {
            return false;
        };
        dst.copy_from_slice(&v.to_be_bytes());
        self.stores.mark_dirty(back.store, off, 2);
        if shared {
            self.cx.fx.touch();
        }
        true
    }
}
