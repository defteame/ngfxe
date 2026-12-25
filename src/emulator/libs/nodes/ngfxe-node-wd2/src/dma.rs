// SPDX-License-Identifier: MPL-2.0

//! The DSP's own DMA in LLE mode: the megacell's (`ngfxe_ip_lead3::dma`), four channels at the DSP's ports
//! `0x1800`-`0x184F`, at the UPP's place in its private pages. The model holds the registers and times each transfer;
//! at its end the device phase moves the words through the DSP's memory view (`ngfxe_subsys_lead3::dma`, the UPP node's
//! too) and completes it: the done bit, and the CTSI's group 4 bit 4 ([`wiring::LEAD3_DMA`]), the DSP's vector 6.
//!
//! | The DSP's program \[C:fw\] | 4.0421.4 | 5.53.0 |
//! |---|---|---|
//! | starts a request: a free channel of the four, its count, its addresses, its control last | `0x800202` | the same |
//! | takes the end: reads the done bits twice, frees the channel, writes 3 to the request's word | `0x01AB3C` | `0x01B068` |
//! | sets the DMA up: reads the done and the error bits away, lets both raise their interrupts | `0x8202C3` | `0x8202B9` |
//! | gives a request up: stops its channel | `0x8003B3` | not there |
//! | rests in `IDLE` only while no channel runs a request | `0x01B92C` | `0x01BD8C` |
//!
//! What it moves \[C:fw\]: on both the enhanced full rate's code and tables, 5,379 words and more, from the flash. On
//! 4.0421.4 also a table of 447 words, as the radio's channel becomes one for packet data, by which the check of a
//! coding scheme 4 block finds the one wrong bit it may put right (5.53.0's core copies that table itself), and the
//! tables of the adaptive multi-rate coder's modes, up to 4,964 words, for which the coder waits with a limit and then
//! goes on without them. On 5.53.0 also blocks the MCU lists, into buffers of 351 words.
//!
//! The local port reaches the CPU's data words `0x8000`-`0xFFFF`, the map of the UPP8M v2.2: the driver takes `0x8000`
//! from an address inside \[C:fw, the same on both\]. The words written there are code for the DSP's core too (its
//! interrupt handlers run at program byte `0x019EAC` on), so the core is owed every one of them.
//!
//! Its due is in `Fab::tick_due`. After the MCU's lead a transfer that reads or writes the SDRAM is one more device's
//! block (`crate::lead`).

use ngfxe_emu_bus::words;
use ngfxe_subsys_lead3::dma::{Moved, carry};

use crate::dsp_views::{SDRAM_WINDOW, SDRAM_WINDOW_BYTES, in_sdram, owe_write};
use crate::fabric::Fab;
use crate::wiring;

impl Fab {
    /// The device phase's DMA at node tick `now`: completes every transfer that ended by then, the earliest first.
    pub(crate) fn dma_tick(&mut self, now: u64) {
        while let Some(t) = self.d.lle.as_deref().and_then(|l| l.dma.next_due(now)) {
            let m = match self.dsp.as_deref_mut() {
                Some(d) => {
                    let (at, _, bytes) = d.flash;
                    let le = |b: u32| in_sdram(b) || b.wrapping_sub(at) < bytes;
                    carry(d, &mut self.mem.stores, &t, le, owe_write)
                }
                None => Moved {
                    refused: u64::from(t.count),
                    ..Moved::default()
                },
            };
            let raise = self
                .d
                .lle
                .as_deref_mut()
                .is_some_and(|l| l.dma.complete(t.channel, m.moved, m.refused));
            if raise {
                self.cx.fx.raise(wiring::LEAD3_DMA);
            }
        }
    }

    /// Whether a transfer that ends by node tick `now` reads or writes the MCU's SDRAM.
    pub(crate) fn dma_meets_sdram(&self, now: u64) -> bool {
        let (lo, hi) = (
            u64::from(SDRAM_WINDOW),
            u64::from(SDRAM_WINDOW) + u64::from(SDRAM_WINDOW_BYTES),
        );
        let met = |w: u32, n: u16| {
            let b = 2 * u64::from(w);
            b < hi && lo < b + u64::from(words::byte_of(u32::from(n)))
        };
        self.d.lle.as_deref().is_some_and(|l| {
            l.dma
                .run
                .iter()
                .any(|r| r.busy && r.due <= now && (met(r.src, r.count) || met(r.dst, r.count)))
        })
    }
}
