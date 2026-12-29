// SPDX-License-Identifier: MPL-2.0

//! The run's waits ([`Port`]): asked of the core's own caches, in the program's order.
//!
//! The arena is lent to the blocks for the run, so the core cannot walk the tables through the fabric. It walks in a run
//! for a page of code alone, which it comes to without a fetch of its own; a page of data has its entry in the core's TLB
//! already, as the blocks' TLB is filled from that. The words that map the code's pages are those the last look at the
//! tables kept, and none has changed since: [`Tables`] answers with them.

use ngfxe_cpu_arm::{Ack, ArmBus, Cost, CpReg, Data, FetchRegion, Outside};
use ngfxe_emu_bus::{Le, View};
use ngfxe_emu_core::{Origin, StepCrossing};
use ngfxe_xlat_arm::cached::{Ports, Ready, Use};

use super::look::place;
use crate::code::CodePages;
use crate::node::Mpu;
use crate::sdram::{Rows, Sdram};

/// The core's bus during a run: what the SDRAM takes, and the tables' words that map the code.
pub(super) struct Tables<'a> {
    pub(super) sdram: Sdram,
    pub(super) rows: &'a mut Rows,
    pub(super) view: &'a View<Le>,
    pub(super) code: &'a CodePages,
    /// Their places in the arena and their values, in order.
    pub(super) words: &'a [(u32, u32)],
    /// The words asked for that are none of these.
    pub(super) lost: u64,
}

impl StepCrossing for Tables<'_> {}

impl ArmBus for Tables<'_> {
    fn table_read(&mut self, pa: u32) -> Data {
        let known = place(self.view, self.code, pa)
            .and_then(|at| self.words.binary_search_by_key(&at, |w| w.0).ok())
            .and_then(|i| self.words.get(i));
        match known {
            Some(w) => Data::ok(w.1),
            None => {
                self.lost += 1;
                Data::aborted(0)
            }
        }
    }

    #[inline]
    fn outside(&mut self, pa: u32, access: Outside) -> Cost {
        crate::fabric::outside(&self.sdram, self.rows, pa, access)
    }

    // a run's own accesses are the blocks'

    fn fetch_region(&mut self, _: u32) -> Option<FetchRegion> {
        None
    }

    fn fetch32(&mut self, _: u32, _: u32) -> [u8; 4] {
        [0; 4]
    }

    fn fetch16(&mut self, _: u32, _: u32) -> [u8; 2] {
        [0; 2]
    }

    fn read32(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }

    fn read16(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }

    fn read8(&mut self, _: u32, _: &Origin) -> Data {
        Data::aborted(0)
    }

    fn write32(&mut self, _: u32, _: u32, _: &Origin) -> Ack {
        Ack::ABORT
    }

    fn write16(&mut self, _: u32, _: u16, _: &Origin) -> Ack {
        Ack::ABORT
    }

    fn write8(&mut self, _: u32, _: u8, _: &Origin) -> Ack {
        Ack::ABORT
    }
}

/// The blocks' port to the core that they run in the place of.
pub(super) struct Port<'a> {
    pub(super) cpu: &'a mut Mpu,
    pub(super) bus: Tables<'a>,
    /// The eighths of the run's first block before the point it began at.
    pub(super) before: u64,
    /// The words of what is ready that the run changed, by place.
    pub(super) moved: &'a mut alloc::vec::Vec<u16>,
    /// The waits asked for.
    pub(super) asked: u64,
}

impl Ports for Port<'_> {
    fn starts(&mut self, before: u64) {
        self.before = before;
    }

    fn waits(&mut self, what: Use, va: u32, n: u32, now: u64, ready: &mut Ready) -> u32 {
        let what = match what {
            Use::Fetch => ngfxe_cpu_arm::Use::Fetch,
            Use::Load => ngfxe_cpu_arm::Use::Load,
            Use::Store => ngfxe_cpu_arm::Use::Store,
        };
        let now = now.wrapping_sub(self.before);
        let wait = self.cpu.waits_in_run(&mut self.bus, what, va, n, now);
        self.moves(ready);
        wait
    }

    fn orders(&mut self, (crm, opc2): (u8, u8), value: u32, now: u64, ready: &mut Ready) -> u32 {
        let now = now.wrapping_sub(self.before);
        let reg = CpReg::p15(0, 7, crm, opc2);
        let wait = self.cpu.order_in_run(&mut self.bus, reg, value, now);
        self.moves(ready);
        wait
    }
}

impl Port<'_> {
    /// The core was asked: the words of what is ready that moved, into the frame's copy.
    #[inline]
    fn moves(&mut self, ready: &mut Ready) {
        self.asked += 1;
        let moved = &mut *self.moved;
        self.cpu.ready_changes(&mut |at, word| {
            if let Some(w) = ready.words.get_mut(at) {
                *w = word;
            }
            moved.push(at as u16);
        });
    }
}
