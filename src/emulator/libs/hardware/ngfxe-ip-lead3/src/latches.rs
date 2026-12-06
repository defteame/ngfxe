// SPDX-License-Identifier: MPL-2.0

//! The megacell's two-sided latch blocks as one device: the RHEA bridge ([`crate::rhea`]), the timer
//! ([`crate::dsptimer`]) and the serial port ([`crate::dspsio`]). Each register is a halfword latch both masters reach;
//! each read and write is counted by side, and a reset clears the latches and keeps the counters.
//!
//! Each block is this type at its own [`kind`] and register count, so it keeps its own register table, fidelity row,
//! section and reports. The field order (the DSP's master as wiring, then `reg`, `n_rd` and `n_wr`) is the section's
//! layout.

use ngfxe_emu_bus::Side;
use ngfxe_emu_core::{Access, Effects, MasterId};
use ngfxe_emu_state::Visit;

/// Which block a [`SideLatches`] is; each number makes a distinct type.
pub mod kind {
    /// The RHEA bridge.
    pub const RHEA: u8 = 0;
    /// A DSP's timer.
    pub const DSPTIMER: u8 = 1;
    /// A DSP's serial port.
    pub const DSPSIO: u8 = 2;
}

/// `N` halfword latches both masters reach, counted by side; `K` is the block ([`kind`]).
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct SideLatches<const K: u8, const N: usize> {
    /// The DSP agent's bus master (wiring: the node's master table).
    #[skip(wiring)]
    pub dsp: MasterId,
    /// The latches, by offset / 2.
    #[state]
    pub reg: [u16; N],
    /// Reads per register: the MCU's, the DSP's.
    #[state]
    pub n_rd: [[u64; 2]; N],
    /// Writes per register: the MCU's, the DSP's.
    #[state]
    pub n_wr: [[u64; 2]; N],
}

impl<const K: u8, const N: usize> SideLatches<K, N> {
    /// The block at its reset, for a node whose DSP agent is bus master `dsp`.
    #[must_use]
    pub const fn new(dsp: MasterId) -> Self {
        SideLatches {
            dsp,
            reg: [0; N],
            n_rd: [[0; 2]; N],
            n_wr: [[0; 2]; N],
        }
    }

    /// The latch at `off`; 0 past the block.
    #[must_use]
    pub fn latch(&self, off: u32) -> u16 {
        self.reg.get((off >> 1) as usize).copied().unwrap_or(0)
    }

    /// A register's read: its latch, counted on `a`'s side.
    pub(crate) fn rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        let i = (a.off >> 1) as usize;
        self.n_rd[i][Side::of(a, self.dsp).index()] += 1;
        u32::from(self.reg[i])
    }

    /// A register's write: into its latch, counted on `a`'s side.
    pub(crate) fn wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        let i = (a.off >> 1) as usize;
        self.n_wr[i][Side::of(a, self.dsp).index()] += 1;
        self.reg[i] = v as u16;
    }

    /// The reset: the latches to 0 \[S\]; the counters stay.
    pub(crate) const fn clear(&mut self) {
        self.reg = [0; N];
    }
}
