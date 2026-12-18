// SPDX-License-Identifier: MPL-2.0

//! The core's state copied in memory ([`C55xSave`]), for a node that runs the core ahead of another master and may set
//! it back: the `lead3` section's fields ([`crate::state`]) as values, with no bytes made and nothing dropped.
//!
//! Not the pre-decode cache: the code there stays decoded from memory as it is. A node that puts back memory the core
//! wrote drops the code over it ([`Lead3::invalidate`]), as for any write the core did not make. Nor the breakpoints
//! (not state); a stop latched since is dropped, as a load drops one.

use ngfxe_emu_core::IrqInputs;

use crate::bus::C55xBus;
use crate::clock::Clock;
use crate::cpu::{Last, Lead3, Pending};
use crate::icache::ICache;
use crate::regs::Regs;
use crate::tripwire::Tripwires;

/// The core's state at one point ([`Lead3::save`]): the registers and the hidden state, the pending work, the lines
/// last given, the time and the counts, the instruction cache.
#[derive(Clone, Debug)]
pub struct C55xSave {
    regs: Regs,
    trips: Tripwires,
    instret: u64,
    cycles: u64,
    clock: Clock,
    pending: Pending,
    lines: IrqInputs,
    last: Last,
    nop_at: Option<(u64, u64)>,
    icache: ICache,
}

impl<B: C55xBus> Lead3<B> {
    /// The core's state now, for [`Lead3::restore`].
    #[must_use]
    pub fn save(&self) -> C55xSave {
        C55xSave {
            regs: self.core.regs,
            trips: self.core.trips,
            instret: self.core.instret,
            cycles: self.core.cycles,
            clock: self.clock,
            pending: self.run.pending,
            lines: self.run.lines,
            last: self.run.last,
            nop_at: self.run.nop_at,
            icache: (*self.icache).clone(),
        }
    }

    /// Puts the core back to `s`: the state [`Lead3::save`] copied, no stop latched, the poll wait's record dropped (the
    /// core goes round its loop again before it passes one, as after a load). The instruction cache, where it moved, is
    /// put back and marked changed for a translator's mirror. The pre-decoded code stays (the module's doc).
    pub fn restore(&mut self, s: &C55xSave) {
        self.core.regs = s.regs;
        self.core.trips = s.trips;
        self.core.instret = s.instret;
        self.core.cycles = s.cycles;
        self.core.cache_clear = false;
        self.clock = s.clock;
        self.run.pending = s.pending;
        self.run.lines = s.lines;
        self.run.last = s.last;
        self.run.nop_at = s.nop_at;
        self.run.stop = None;
        self.poll_forget();
        if *self.icache != s.icache {
            let ic = &mut *self.icache;
            ic.tags = s.icache.tags;
            ic.valid = s.icache.valid;
            ic.hits = s.icache.hits;
            ic.misses = s.icache.misses;
            ic.filled = s.icache.filled;
            ic.fill_ticks = s.icache.fill_ticks;
            ic.changed_all();
        }
    }
}
